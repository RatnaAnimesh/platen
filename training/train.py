"""python train.py gather|copy|rl|test --defm CODE --weights FILE --work DIR

gather  sew garments at random and keep how they look
copy    warm up: look at them and guess what they were cut to
rl      cut, sew, look, alter; the only teacher is how alike the result hangs
test    garments nobody has seen, with and without things in the way
"""

import argparse
import json
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from tailor import DEV, MEASURES, SIZE, VIEWS, Hands, Room, eyes, hide, match, see

BLANK = torch.zeros(1, VIEWS, 64, 16, 16)


def gather(a, room):
    rng = np.random.default_rng(a.seed)
    a.work.mkdir(parents=True, exist_ok=True)
    seen = np.lib.format.open_memmap(a.work / "seen.npy", "w+", "u2", (a.n, VIEWS, SIZE, SIZE))
    styles, us, n, began = [], [], 0, time.time()
    while n < a.n:
        style, u = room.some(rng, min(64, (a.n - n) * 2))
        ok, stretch, d = room.fit(style, u)
        ok &= (d > 0).any((1, 2, 3))
        d, style, u = (x[ok][: a.n - n] for x in (d, style, u))
        seen[n : n + len(d)] = np.round(d * 1e4)  # tenths of a millimetre
        styles.append(style)
        us.append(u)
        n += len(d)
        if n % 1024 < 64:
            print(f"{n} garments, {n / (time.time() - began):.1f} a second", flush=True)
    np.savez(a.work / "cut.npz", style=np.concatenate(styles), u=np.concatenate(us))


def load(a, name="hands.pt"):
    h = Hands(12).to(DEV)
    if (a.work / name).exists():
        h.load_state_dict(torch.load(a.work / name, map_location=DEV, weights_only=True))
    return h


def aim(out, style, u, now, first):
    """The measurements it means: altered from its attempt if that was the same style, or from the middle."""
    base = u * ((now == style) & (first == 0)).float()[:, None]
    return base + out[torch.arange(len(style), device=out.device), style]


def copy(a, room):
    m = eyes(a.defm, a.weights)
    cut = np.load(a.work / "cut.npz")
    seen = np.load(a.work / "seen.npy", mmap_mode="r")
    n, rng = len(seen), np.random.default_rng(1)
    feats = [[], []]
    for i in range(0, n, 32):
        d = seen[i : i + 32].astype("f4") / 1e4
        feats[0].append(see(m, d).cpu())
        feats[1].append(see(m, hide(rng, d)).cpu())
    feats = [torch.cat(f) for f in feats]
    print("looked at", n, flush=True)
    style, u = torch.from_numpy(cut["style"]).long(), torch.from_numpy(cut["u"])
    used, hands = torch.from_numpy(room.used), Hands(12).to(DEV)
    opt = torch.optim.AdamW(hands.parameters(), 1e-3, weight_decay=0.05)
    held, best, began = n // 20, 9e9, time.time()
    plan = torch.optim.lr_scheduler.OneCycleLR(opt, 1e-3, total_steps=a.steps)

    def batch(who, clean):
        k = len(who)
        first = (torch.rand(k) < 0.4).float()
        other = torch.randint(held, n, (k,))
        # Half the time an attempt that is the right style already.
        for s in range(12):
            here = ((style[who] == s) & (torch.rand(k) < 0.7)).nonzero()[:, 0]
            pool = (style[held:] == s).nonzero()[:, 0] + held
            other[here] = pool[torch.randint(len(pool), (len(here),))]
        goal = feats[0][who] if clean else torch.where((torch.rand(k) < 0.5)[:, None, None, None, None], feats[0][who], feats[1][who])
        now = feats[0][other] * (1 - first)[:, None, None, None, None].half()
        x = [t.to(DEV) for t in (goal, now, style[other], u[other], first, style[who], u[who], used[style[who]])]
        kind, out, _ = hands(*x[:5])
        got = aim(out, x[5], x[3], x[2], x[4])
        off = ((got - x[6]).abs() * x[7]).sum(1) / x[7].sum(1)
        return F.cross_entropy(kind, x[5]), off, (kind.argmax(1) == x[5]).float().mean()

    for step in range(a.steps):
        ce, off, _ = batch(torch.randint(held, n, (256,)), False)
        opt.zero_grad()
        (ce + 4 * off.mean()).backward()
        torch.nn.utils.clip_grad_norm_(hands.parameters(), 1.0)
        opt.step()
        plan.step()
        if step % 250 == 249:
            with torch.no_grad():
                hands.eval()
                _, off, right = batch(torch.arange(held), True)
                hands.train()
            print(f"{step + 1}: style right {right:.3f}, off by {off.mean():.3f} of half the range, {time.time() - began:.0f} s", flush=True)
    torch.save(hands.state_dict(), a.work / a.out)


def play(room, m, hands, goal_seen, goal, tries, rng=None, sure=False):
    """Cut, sew, look and alter, `tries` times over. `goal_seen` is what it gets to see, `goal` what it is judged by."""
    n, used = len(goal), torch.from_numpy(room.used).to(DEV)
    g, now = see(m, goal_seen), BLANK.to(DEV).half().expand(n, -1, -1, -1, -1)
    style, u, first = torch.zeros(n, dtype=torch.long, device=DEV), torch.zeros(n, MEASURES, device=DEV), torch.ones(n, device=DEV)
    said, before = [], np.zeros(n)
    for _ in range(tries):
        with torch.no_grad():
            kind, out, worth = hands(g, now, style, u, first)
            pick = kind.argmax(1) if sure else torch.distributions.Categorical(logits=kind).sample()
            mean = aim(out, pick, u, style, first)
            act = mean if sure else mean + torch.randn_like(mean) * hands.loose.exp()
            say = chance(hands, kind, mean, pick, act, used)
        ok, stretch, d = room.fit(pick.cpu().numpy(), act.cpu().numpy())
        score = np.where(ok, match(goal, d), 0)
        said.append(dict(goal=g, now=now, style=style, u=u, first=first, pick=pick, act=act, say=say, worth=worth,
                         gain=torch.tensor(score - before, dtype=torch.float32, device=DEV), score=score, depth=d))  # fmt: skip
        before = score
        style, u, first, now = pick, act.clamp(-1, 1), torch.zeros(n, device=DEV), see(m, d)
    return said


def chance(hands, kind, mean, pick, act, used):
    each = -((act - mean) ** 2) / (2 * (2 * hands.loose).exp()) - hands.loose
    return torch.log_softmax(kind, 1).gather(1, pick[:, None])[:, 0] + (each * used[pick]).sum(1)


def rl(a, room):
    m, hands, rng = eyes(a.defm, a.weights), load(a, a.start), np.random.default_rng(a.seed + 7)
    with torch.no_grad():
        hands.loose.fill_(np.log(a.loose))
    opt = torch.optim.AdamW(hands.parameters(), a.lr, weight_decay=0.0)
    used, began, log = torch.from_numpy(room.used).to(DEV), time.time(), []
    seen, cut = np.load(a.work / "seen.npy", mmap_mode="r"), np.load(a.work / "cut.npz")
    for turn in range(a.turns):
        who = np.sort(rng.integers(len(seen), size=a.n))
        goal = seen[who].astype("f4") / 1e4
        shown = np.concatenate([goal[: a.n // 2], hide(rng, goal[a.n // 2 :])])
        said = play(room, m, hands, shown, goal, a.tries)
        # What each try was worth in the end, against what it expected.
        adv, last = [], 0
        for t in reversed(range(a.tries)):
            after = said[t + 1]["worth"] if t + 1 < a.tries else 0
            last = said[t]["gain"] + after - said[t]["worth"] + 0.9 * last
            adv.insert(0, last)
        x = {k: torch.cat([s[k] for s in said]) for k in ("goal", "now", "style", "u", "first", "pick", "act", "say", "worth")}
        adv = torch.cat(adv)
        back, adv = adv + x["worth"], (adv - adv.mean()) / (adv.std() + 1e-6)
        for _ in range(a.epochs):
            stop = False
            for i in torch.randperm(len(adv), device=DEV).split(128):
                kind, out, worth = hands(*(x[k][i] for k in ("goal", "now", "style", "u", "first")))
                mean = aim(out, x["pick"][i], x["u"][i], x["style"][i], x["first"][i])
                ratio = (chance(hands, kind, mean, x["pick"][i], x["act"][i], used) - x["say"][i]).clamp(-10, 10)
                stop |= bool((ratio.exp() - 1 - ratio).mean() > 0.03)
                r = ratio.exp()
                gain = torch.min(r * adv[i], r.clamp(0.8, 1.2) * adv[i]).mean()
                loss = 0.5 * F.mse_loss(worth, back[i]) - gain * (turn >= a.wait)
                opt.zero_grad()
                loss.backward()
                torch.nn.utils.clip_grad_norm_(hands.parameters(), 0.5)
                opt.step()
            if stop:
                break
        log.append(dict(turn=turn, garments=(turn + 1) * a.n * a.tries, seconds=round(time.time() - began),
                        scores=[round(float(s["score"].mean()), 4) for s in said], loose=round(float(hands.loose.exp().mean()), 3)))  # fmt: skip
        if turn % 5 == 4:
            some = log[-5:]
            print(f"{turn + 1}: {np.mean([l['scores'] for l in some], 0).round(4)} loose {log[-1]['loose']} {log[-1]['garments']} garments {log[-1]['seconds']} s", flush=True)
            torch.save(hands.state_dict(), a.work / a.out)
            (a.work / f"{a.out}.json").write_text(json.dumps(log))


def test(a, room):
    m, rng = eyes(a.defm, a.weights), np.random.default_rng(10_000)  # gather and rl never use this one
    style, u = room.some(rng, a.n)
    ok, _, goal = room.fit(style, u)
    ok &= (goal > 0).any((1, 2, 3))
    style, u, goal = style[ok], u[ok], goal[ok]
    s2, u2 = room.some(rng, len(goal))
    print(f"{len(goal)} garments. Any other garment: {match(goal, room.fit(s2, u2)[2]).mean():.3f}, "
          f"the right style in the middle of its range: {match(goal, room.fit(style, u * 0)[2]).mean():.3f}, "
          f"cut half a centimetre off or so: {match(goal, room.fit(style, u + rng.normal(0, 0.03, u.shape).astype('f4'))[2]).mean():.3f}")  # fmt: skip
    hidden = hide(np.random.default_rng(3), goal, 0.5, 1.0)
    for name in a.which.split(","):
        hands = load(a, name)
        for what, shown in (("all to see", goal), ("things in the way", hidden)):
            said = play(room, m, hands, shown, goal, a.tries, sure=True)
            right = float((said[-1]["pick"].cpu().numpy() == style).mean())
            print(f"{name}, {what}: {[round(float(s['score'].mean()), 4) for s in said]}, style right {right:.3f}", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    p.add_argument("what", choices=["gather", "copy", "rl", "test"])
    p.add_argument("--defm", type=Path)
    p.add_argument("--weights", type=Path)
    p.add_argument("--work", type=Path, required=True)
    p.add_argument("--spacing", type=float, default=3.0)
    for name, kind, value in (("n", int, 128), ("seed", int, 0), ("steps", int, 3000), ("turns", int, 200), ("tries", int, 3),
                              ("epochs", int, 4), ("lr", float, 1e-4), ("loose", float, 0.12), ("wait", int, 5), ("start", str, "copied.pt"),
                              ("out", str, "hands.pt"), ("which", str, "copied.pt,hands.pt")):  # fmt: skip
        p.add_argument(f"--{name}", type=kind, default=value)
    a = p.parse_args()
    globals()[a.what](a, Room(a.spacing))
