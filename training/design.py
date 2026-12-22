"""A designer that learns whose taste it works for.

python design.py practise --model EYE --liked PICTURES --cuts HOODIES --work DIR
python design.py show     (the same) --out DIR
python design.py keep     --out DIR --which 1,4 --projects ~/Platen

It is asked for a hoodie with some scenery, light or dark, and patches or none, and decides everything else: what the
front and the back are about, how large, which colours go together and what is stitched. Platen draws it, `taste.Taste` marks
it, and the designer becomes more likely to do again whatever came out better than its other answers to the same request
(advantage-weighted regression, Peng 2019, over everything it has drawn so far).
"""

import argparse
import json
import multiprocessing
import subprocess
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from PIL import Image
from torch import nn

import art

BINS = 8  # the amounts are decided in steps, and are anywhere within them
FIELDS = {k: art.CHOICES[k] for k in ("world", "tone", "patches", "front", "back", "stitched", "harmony", "cut")} | {k: BINS for k in art.AMOUNTS}
ASKED = 3  # the first three are the request
SIZES = list(FIELDS.values())
STARTS = np.cumsum([0, *SIZES])
GYM = Path(__file__).resolve().parent.parent / "target/release/examples/gym"
TURNED = "0.2,3.35"  # from the front and from the back, a little to the side


class Designer(nn.Module):
    """Decides one thing after another, each knowing what was decided before."""

    def __init__(self):
        super().__init__()
        self.net = nn.Sequential(nn.Linear(STARTS[-1] + len(SIZES), 192), nn.SiLU(), nn.Linear(192, 192), nn.SiLU(), nn.Linear(192, STARTS[-1]))
        nn.init.zeros_(self.net[-1].weight)
        nn.init.zeros_(self.net[-1].bias)

    def ahead(self, known, k):
        x = torch.zeros(len(known), STARTS[-1] + len(SIZES))
        for j in range(k):
            x[torch.arange(len(known)), STARTS[j] + known[:, j]] = 1
        x[:, STARTS[-1] + k] = 1
        return self.net(x)[:, STARTS[k] : STARTS[k + 1]].log_softmax(-1)

    def decide(self, asked, free=0.1):
        """`free` is how often it tries something at random."""
        known = torch.cat([asked, torch.zeros(len(asked), len(SIZES) - ASKED, dtype=torch.long)], 1)
        for k in range(ASKED, len(SIZES)):
            odds = self.ahead(known, k).exp() * (1 - free) + free / SIZES[k]
            known[:, k] = torch.multinomial(odds, 1)[:, 0]
        return known

    def odds(self, known):
        return sum(self.ahead(known, k)[torch.arange(len(known)), known[:, k]] for k in range(ASKED, len(SIZES)))


def request(n):
    return torch.stack([torch.randint(SIZES[k], (n,)) for k in range(ASKED)], 1)


def plan(known, rng):
    """From decisions to what `art.hoodie` takes."""
    return {k: (int(v) + rng.random()) / BINS if k in art.AMOUNTS else int(v) for k, v in zip(FIELDS, known)}


def make(job):
    g, seed, res = job
    art.DEV = "cpu"
    torch.set_num_threads(1)
    return art.hoodie(g, seed, res)


class Studio:
    """Draws designs on hoodies, several at a time."""

    def __init__(self, a, size=448, hands=5):
        self.size, self.pool = size, multiprocessing.get_context("spawn").Pool(hands)
        cuts = [str(Path(a.cuts) / n) for n in ("Hoodie.json", "cropped.json", "oversized.json")]
        self.app = subprocess.Popen([GYM, "--draw", str(size), TURNED, *cuts], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def __call__(self, plans, seeds, res=3):
        out, held = [], []
        for order in self.pool.imap(make, [(g, s, res) for g, s in zip(plans, seeds)]):
            held.append(order)
            if len(held) == 12:
                out.append(self.draw(held))
                held = []
        return np.concatenate(out + ([self.draw(held)] if held else []))

    def draw(self, orders):
        self.app.stdin.write((json.dumps(orders) + "\n").encode())
        self.app.stdin.flush()
        want = len(orders) * 2 * self.size**2 * 3
        got = self.app.stdout.read(want)
        if len(got) < want:
            raise SystemExit("the app stopped drawing")
        return np.frombuffer(got, "u1").reshape(len(orders), 2, self.size, self.size, 3)


def total(marks):
    """Work counts double: a clear picture looks good to the judge when there is little of it, and that is not what is asked."""
    return marks["taste"] + 2 * marks["effort"] + marks["cool"]


def practise(a):
    from taste import Taste

    torch.manual_seed(a.seed)
    rng, work = np.random.default_rng(a.seed), Path(a.work)
    studio, taste, designer = Studio(a), Taste(a.model, a.liked, a.others), Designer()
    apart = []
    known, marks, looks, seed, t0 = torch.zeros(0, len(SIZES), dtype=torch.long), torch.zeros(0), torch.zeros(0, 1), 10**6, time.time()
    opt = torch.optim.Adam(designer.parameters(), 1e-3, weight_decay=1e-5)
    for turn in range(a.turns + 1):
        new = designer.decide(request(a.n * (1 if turn else 2)), 1.0 if turn == 0 else 0.12)
        seeds = range(seed, seed := seed + len(new))
        got, look = taste(studio([plan(k, rng) for k in new], seeds))
        score = total(got)
        apart.append(torch.stack(list(got.values()), 1))
        # Something new counts for a little, or it would draw the same hoodie for ever.
        others = torch.cat([looks, look])[-600:] if len(looks) else look
        close = (look @ others.T).topk(6, 1).values[:, 1:].mean(1)
        known, marks = torch.cat([known, new]), torch.cat([marks, score - 1.5 * close])
        looks = torch.cat([looks, look]) if len(looks) else look
        # What is usual for the same scenery and the same lightness, leaning on what is usual for either.
        base = torch.zeros_like(marks)
        for k in range(ASKED):
            for v in range(SIZES[k]):
                same = known[:, k] == v
                if same.any():
                    base[same] += (marks[same].sum() + 4 * marks.mean()) / (same.sum() + 4)
        better = marks - (base - (ASKED - 1) * marks.mean())
        weight = (better / better.std() / 0.6).clamp(max=3).exp()
        for _ in range(150):
            pick = torch.randint(len(known), (256,))
            loss = -(weight[pick] * designer.odds(known[pick])).mean() / weight.mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
        torch.save(designer.state_dict(), work / "designer.pt")
        print(f"{turn:3} {len(known):5} drawn  {score.mean():+.2f} " + " ".join(f"{k} {v.mean():+.2f}" for k, v in got.items()) + f"  alike {close.mean():.2f}  {time.time() - t0:.0f} s", flush=True)
    np.savez_compressed(work / "drawn.npz", known=known.numpy(), marks=torch.cat(apart).numpy(), looks=looks.half().numpy())


def show(a):
    """Its best work, no two alike, as pictures and as projects that open in Platen."""
    from taste import Taste

    torch.manual_seed(a.seed)
    rng, out, designer = np.random.default_rng(a.seed), Path(a.out), Designer()
    designer.load_state_dict(torch.load(Path(a.work) / "designer.pt", weights_only=True))
    studio, taste = Studio(a), Taste(a.model, a.liked, a.others)
    asked = torch.cartesian_prod(*(torch.arange(SIZES[k]) for k in range(ASKED)))
    asked = asked.repeat(-(-a.n // len(asked)), 1)
    seeds = range(2 * 10**6, 2 * 10**6 + len(asked))
    guessed, _ = taste(studio([plan(k, rng) for k in designer.decide(asked, 1.0)], seeds))
    plans = [plan(k, rng) for k in designer.decide(asked, 0.0)]
    marks, looks = taste(studio(plans, seeds))
    print(f"{len(asked)} hoodies it was asked for, and as many at random for the same requests")
    for k in marks:
        print(f"  {k}: {marks[k].mean():+.2f} against {guessed[k].mean():+.2f}")
    print(f"  better than the one at random: {(total(marks) > total(guessed)).float().mean():.0%}")
    left, best = total(marks).clone(), []
    while len(best) < a.pick:
        k = int(left.argmax())
        best.append(k)
        left -= 3 * (looks @ looks[k]).clamp(min=0)
        for same in ("world", "front", "back"):
            left[[p[same] == plans[k][same] for p in plans]] -= 0.7
        left[k] = -1e9
    out.mkdir(parents=True, exist_ok=True)
    large = Studio(a, 1100, 3)([plans[k] for k in best], [seeds[k] for k in best], 11)
    for i, (k, shots) in enumerate(zip(best, large), 1):
        Image.fromarray(np.concatenate(list(shots), 1)).save(out / f"{i:02}.png")
    chosen = [{"plan": plans[k], "seed": seeds[k], "marks": {m: round(float(v[k]), 2) for m, v in marks.items()}} for k in best]
    (out / "chosen.json").write_text(json.dumps(chosen, indent=1))


def keep(a):
    """One of those as a project, with artwork fit for print."""
    for i in a.which.split(","):
        one = json.loads((Path(a.out) / "chosen.json").read_text())[int(i) - 1]
        to = Path(a.projects) / f"{a.name} {int(i):02}"
        (to / "art").mkdir(parents=True)  # never over something that is there
        count = iter(range(1, 1000))

        def film(rgba):
            name = f"art/film-{next(count):02}.png"
            Image.fromarray(rgba).save(to / name, compress_level=6)
            return name

        art.DEV = "cpu"  # the graphics card has no room for films this large
        with torch.no_grad():
            order = art.hoodie(one["plan"], one["seed"], a.res, film)
        subprocess.run([GYM, "--keep", to, to.name], input=json.dumps(order).encode(), check=True)
        print(to, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("do", choices=["practise", "show", "keep"])
    for k in ("model", "liked", "others", "cuts", "work"):
        p.add_argument("--" + k)
    p.add_argument("--which", default="1")
    p.add_argument("--projects", default=".")
    p.add_argument("--name", default="Hoodie")
    p.add_argument("--res", type=float, default=40, help="dots a centimetre")
    p.add_argument("--pick", type=int, default=12)
    p.add_argument("--out", default="out")
    p.add_argument("--n", type=int, default=96)
    p.add_argument("--turns", type=int, default=30)
    p.add_argument("--seed", type=int, default=1)
    a = p.parse_args()
    {"practise": practise, "show": show, "keep": keep}[a.do](a)
