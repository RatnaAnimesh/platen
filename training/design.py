"""Practice for the designer in Platen: it learns whose taste it works for.

python design.py practise --model EYE --liked PICTURES --work DIR
python design.py show     --model EYE --liked PICTURES --out DIR

It is asked for a hoodie about something, dark or faded or pale, with patches or none, and decides everything else. Platen
draws it, `taste.Taste` marks it, and the designer becomes more likely to do again whatever came out better than its other
answers to the same request (advantage-weighted regression, Peng 2019, over everything it has drawn so far). What it
learned goes to `assets/designer.bin`, which is built into the app. `show` asks the app, as anybody using it would.
"""

import argparse
import json
import subprocess
import time
from pathlib import Path

import numpy as np
import torch
from PIL import Image
from torch import nn

ASKED = 3  # the first three things to decide are for the person to say
HOME = Path(__file__).resolve().parent.parent
TURNED = "0.2,3.35"  # from the front and from the back, a little to the side


class Studio:
    """Platen, drawing designs on hoodies. It says what there is to decide."""

    def __init__(self, size=448):
        self.size, gym = size, HOME / "target/release/examples/gym"
        self.app = subprocess.Popen([gym, "--design", str(size), TURNED], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.names, self.sizes = zip(*json.loads(self.app.stdout.readline()))

    def __call__(self, plans, seeds):
        orders, out = [(list(map(int, p)), int(s)) for p, s in zip(plans, seeds)], []
        for k in range(0, len(orders), 32):
            self.app.stdin.write((json.dumps(orders[k : k + 32]) + "\n").encode())
            self.app.stdin.flush()
            want = (len(orders[k : k + 32]), 2, self.size, self.size, 3)
            got = self.app.stdout.read(int(np.prod(want)))
            if len(got) < np.prod(want):
                raise SystemExit("the app stopped drawing")
            out.append(np.frombuffer(got, "u1").reshape(want))
        return np.concatenate(out)


class Designer(nn.Module):
    """Decides one thing after another, each knowing what was decided before. `src/designer.rs` has the same."""

    def __init__(self, sizes):
        super().__init__()
        self.sizes, self.starts = sizes, np.cumsum([0, *sizes])
        end = int(self.starts[-1])
        self.net = nn.Sequential(nn.Linear(end + len(sizes), 96), nn.SiLU(), nn.Linear(96, 96), nn.SiLU(), nn.Linear(96, end))
        nn.init.zeros_(self.net[-1].weight)
        nn.init.zeros_(self.net[-1].bias)

    def ahead(self, known, k):
        x = torch.zeros(len(known), self.net[0].in_features)
        for j in range(k):
            x[torch.arange(len(known)), self.starts[j] + known[:, j]] = 1
        x[:, self.starts[-1] + k] = 1
        return self.net(x)[:, self.starts[k] : self.starts[k + 1]].log_softmax(-1)

    @torch.no_grad()
    def decide(self, asked, free):
        """`free` is how often it tries something at random."""
        known = torch.cat([asked, torch.zeros(len(asked), len(self.sizes) - ASKED, dtype=torch.long)], 1)
        for k in range(ASKED, len(self.sizes)):
            odds = self.ahead(known, k).exp() * (1 - free) + free / self.sizes[k]
            known[:, k] = torch.multinomial(odds, 1)[:, 0]
        return known

    def odds(self, known):
        return sum(self.ahead(known, k)[torch.arange(len(known)), known[:, k]] for k in range(ASKED, len(self.sizes)))

    def keep(self, to):
        with torch.no_grad():
            Path(to).write_bytes(b"".join(p.numpy().astype("<f4").tobytes() for p in self.net.parameters()))


def total(marks):
    return sum(marks.values())


def practise(a):
    from taste import Taste

    torch.manual_seed(a.seed)
    work = Path(a.work)
    work.mkdir(parents=True, exist_ok=True)
    studio, taste = Studio(), Taste(a.model, a.liked, a.others)
    sizes = studio.sizes
    designer = Designer(sizes)
    known, looks, apart = [], [], []
    marks, t0 = torch.zeros(0), time.time()
    opt = torch.optim.Adam(designer.parameters(), 1e-3, weight_decay=1e-5)
    for turn in range(a.turns + 1):
        asked = torch.stack([torch.randint(sizes[k], (a.n * (1 if turn else 3),)) for k in range(ASKED)], 1)
        new = designer.decide(asked, 0.12 if turn else 1.0)
        got, look = taste(studio(new, range(len(marks), len(marks) + len(new))))
        score = total(got)
        # Something new counts for a little, or it would draw the same hoodie for ever.
        others = torch.cat([*looks, look])[-600:]
        close = (look @ others.T).topk(6, 1).values[:, 1:].mean(1)
        known.append(new), looks.append(look), apart.append(torch.stack(list(got.values()), 1))
        every, marks = torch.cat(known), torch.cat([marks, score - 1.5 * close])
        # What is usual for the same subject and the same lightness, leaning on what is usual for either.
        base = torch.zeros_like(marks)
        for k in range(ASKED):
            for v in range(sizes[k]):
                same = every[:, k] == v
                if same.any():
                    base[same] += (marks[same].sum() + 4 * marks.mean()) / (same.sum() + 4)
        better = marks - (base - (ASKED - 1) * marks.mean())
        weight = (better / better.std() / 0.6).clamp(max=3).exp()
        for _ in range(150):
            pick = torch.randint(len(every), (256,))
            loss = -(weight[pick] * designer.odds(every[pick])).mean() / weight.mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
        designer.keep(work / "designer.bin")
        print(f"{turn:3} {len(every):5} drawn  {score.mean():+.2f} " + " ".join(f"{k} {v.mean():+.2f}" for k, v in got.items()) + f"  alike {close.mean():.2f}  {time.time() - t0:.0f} s", flush=True)
    np.savez_compressed(work / "drawn.npz", known=every.numpy(), marks=torch.cat(apart).numpy(), names=list(got))


def show(a):
    """What the app answers to every request, against chance, and pictures of the best of it, no two alike."""
    from taste import Taste

    studio, taste, out = Studio(), Taste(a.model, a.liked, a.others), Path(a.out)
    rng = np.random.default_rng(a.seed)
    asked = np.stack(np.meshgrid(*map(range, studio.sizes[:ASKED]), indexing="ij"), -1).reshape(-1, ASKED).repeat(a.each, 0)
    seeds = 10**6 * a.seed + np.arange(len(asked))
    chance = np.concatenate([asked, np.stack([rng.integers(n, size=len(asked)) for n in studio.sizes[ASKED:]], 1)], 1)
    guessed, _ = taste(studio(chance, seeds))
    marks, looks = taste(studio(asked, seeds))
    print(f"{len(asked)} hoodies it was asked for, and as many at random for the same requests")
    for k in marks:
        print(f"  {k}: {marks[k].mean():+.2f} against {guessed[k].mean():+.2f}")
    print(f"  better than the one at random: {(total(marks) > total(guessed)).float().mean():.0%}")
    left, best = total(marks).clone(), []
    while len(best) < a.pick:
        k = int(left.argmax())
        best.append(k)
        left -= 3 * (looks @ looks[k]).clamp(min=0) + torch.tensor(asked[:, 0] == asked[k, 0]) * 1.5
        left[k] = -1e9
    out.mkdir(parents=True, exist_ok=True)
    for i, (k, shots) in enumerate(zip(best, Studio(1100)(asked[best], seeds[best])), 1):
        Image.fromarray(np.concatenate(list(shots), 1)).save(out / f"{i:02}.png")
        print(f"  {i:02}: {asked[k].tolist()} seed {seeds[k]}")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("do", choices=["practise", "show"])
    p.add_argument("--model", required=True)
    p.add_argument("--liked", required=True)
    p.add_argument("--others")
    p.add_argument("--work", default="work")
    p.add_argument("--out", default="out")
    p.add_argument("--each", type=int, default=3, help="how often `show` makes every request")
    p.add_argument("--pick", type=int, default=12)
    p.add_argument("--n", type=int, default=96)
    p.add_argument("--turns", type=int, default=30)
    p.add_argument("--seed", type=int, default=1)
    a = p.parse_args()
    {"practise": practise, "show": show}[a.do](a)
