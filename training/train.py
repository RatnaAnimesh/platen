"""python train.py gather|copy|rl|test --defm CODE --weights FILE --work DIR

gather  sew garments at random and keep how they look
copy    warm up: look at them and guess what they were cut to
rl      cut, sew, look, alter; the only teacher is how alike the result hangs
test    garments nobody has seen, with and without things in the way
"""

import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from tailor import BASE, DEV, MEASURES, SIZE, VIEWS, Hands, Room, by_tape, eyes, hide, match, own, people, see, solve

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


def load(a, name):
    h = Hands(12).to(DEV)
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
        kind, out = hands(*x[:5], torch.zeros(k, len(BASE), device=DEV))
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


def play(room, m, hands, shown, goal, who, tries, among=1):
    """Cut, sew, look and alter, `tries` times over. `shown` is what it gets to see, `goal` what it is judged by,
    `who` is to wear it.

    With `among` it makes that many attempts at every fitting, half of them the opposite of the other half, and goes on
    from one of them. Otherwise it does what it thinks best.
    """
    n, used = len(goal), torch.from_numpy(room.used).to(DEV)
    look = [see(m, shown), BLANK.to(DEV).half().expand(n, -1, -1, -1, -1), torch.zeros(n, dtype=torch.long, device=DEV),
            torch.zeros(n, MEASURES, device=DEV), torch.ones(n, device=DEV), torch.from_numpy(who).to(DEV)]  # fmt: skip
    said = []
    for _ in range(tries):
        with torch.no_grad():
            kind, out = hands(*look)
            if among == 1:
                pick, off = kind.argmax(1), 0
            else:
                pick = torch.distributions.Categorical(logits=kind).sample((among // 2,)).repeat(2, 1).flatten()
                off = torch.randn(among // 2 * n, MEASURES, device=DEV) * hands.loose.exp()
                off = torch.cat([off, -off])
            look, kind, out = [torch.cat([t] * among) for t in look], torch.cat([kind] * among), torch.cat([out] * among)
            mean = aim(out, pick, look[3], look[2], look[4])
            act = mean + off
            say = chance(hands, kind, mean, pick, act, used)
        ok, _, d = room.fit(pick.cpu().numpy(), act.cpu().numpy(), np.concatenate([who] * among))
        score = np.where(ok, match(np.concatenate([goal] * among), d), 0).reshape(among, n)
        # Only against other attempts at the same garment: garments differ far more than attempts at one do.
        better = torch.tensor(score - score.mean(0), dtype=torch.float32, device=DEV).flatten()
        said.append(dict(look=look, pick=pick, act=act, say=say, better=better, score=score, depth=d))
        look = [look[0][:n], see(m, d[:n]), pick[:n], act[:n].clamp(-1, 1), torch.zeros(n, device=DEV), look[5][:n]]
    return said


def chance(hands, kind, mean, pick, act, used):
    each = -((act - mean) ** 2) / (2 * (2 * hands.loose).exp()) - hands.loose
    return torch.log_softmax(kind, 1).gather(1, pick[:, None])[:, 0] + (each * used[pick]).sum(1)


def rl(a, room):
    m, hands, rng = eyes(a.defm, a.weights), load(a, a.start), np.random.default_rng(a.seed + 7)
    with torch.no_grad():
        hands.loose.fill_(np.log(a.loose))
    # What it makes of the wearer starts from nothing, so that has farther to go.
    rest = [p for n, p in hands.named_parameters() if not n.startswith("knows")]
    opt = torch.optim.Adam([dict(params=rest), dict(params=hands.knows.parameters(), lr=a.lr * 10)], a.lr)
    pace, base = 1.0, [g["lr"] for g in opt.param_groups]
    used, began, log, best = torch.from_numpy(room.used).to(DEV), time.time(), [], 0
    seen = np.load(a.work / "seen.npy", mmap_mode="r")
    held = len(seen) // 20  # as in copy: what it is checked on, it never practises on
    check = seen[: min(held, 96)].astype("f4") / 1e4
    strangers = people(np.random.default_rng(2), 12)[np.arange(len(check)) % 12]
    folk = people(np.random.default_rng(1), 60)
    for turn in range(a.turns + 1):
        if turn % 10 == 0:
            shown = np.concatenate([check[::2], hide(np.random.default_rng(1), check[1::2])])
            now = [float(s["score"].mean()) for s in play(room, m, hands, shown, np.concatenate([check[::2], check[1::2]]), strangers, a.tries)]
            if np.mean(now) > best:
                best = np.mean(now)
                torch.save(hands.state_dict(), a.work / a.out)
            log.append(dict(turn=turn, garments=turn * a.n * a.tries * a.among, seconds=round(time.time() - began), scores=now))
            (a.work / f"{a.out}.json").write_text(json.dumps(log))
            print(f"{turn}: {np.round(now, 4)} on garments and people held back, {log[-1]['garments']} sewn, {log[-1]['seconds']} s, "
                  f"moved {far if turn else 0:.4f} at pace {pace:.2f}", flush=True)
        if turn == a.turns:
            break
        goal = seen[np.sort(rng.integers(held, len(seen), a.n))].astype("f4") / 1e4
        who = folk[rng.integers(len(folk), size=a.n)]
        who[rng.random(a.n) < 0.1] = 0  # the mannequin, so as not to forget how
        said = play(room, m, hands, np.concatenate([goal[: a.n // 2], hide(rng, goal[a.n // 2 :])]), goal, who, a.tries, a.among)
        look = [torch.cat(t) for t in zip(*(s["look"] for s in said))]
        pick, act, say, better = (torch.cat([s[k] for s in said]) for k in ("pick", "act", "say", "better"))
        better = better / (better.std() + 1e-6)
        for i in (i for _ in range(a.epochs) for i in torch.randperm(len(pick), device=DEV).split(256)):
            kind, out = hands(*(t[i] for t in look))
            mean = aim(out, pick[i], look[3][i], look[2][i], look[4][i])
            ratio = (chance(hands, kind, mean, pick[i], act[i], used) - say[i]).clamp(-10, 10)
            r = ratio.exp()
            # As those who teach robots to walk do: slower when it has moved far from what it tried, quicker when hardly.
            far = float((r - 1 - ratio).mean().detach())
            pace = float(np.clip(pace * (1 / 1.5 if far > 0.02 else 1.5 if far < 0.005 else 1), 0.05, 10))
            for g, lr in zip(opt.param_groups, base):
                g["lr"] = lr * pace
            loss = -torch.min(r * better[i], r.clamp(0.8, 1.2) * better[i]).mean()
            opt.zero_grad()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(hands.parameters(), 0.5)
            opt.step()


def learn(a, room):
    m, hands, rng = eyes(a.defm, a.weights), load(a, a.start), np.random.default_rng(a.seed + 7)
    rest = [p for n, p in hands.named_parameters() if not n.startswith("knows")]
    # What it makes of the wearer starts from nothing, so that has farther to go.
    opt = torch.optim.Adam([dict(params=rest), dict(params=hands.knows.parameters(), lr=a.lr * 10)], a.lr)
    used, began, log, best = torch.from_numpy(room.used).to(DEV), time.time(), [], 0
    seen, cut = np.load(a.work / "seen.npy", mmap_mode="r"), np.load(a.work / "cut.npz")
    held = len(seen) // 20  # as in copy: what it is checked on, it never practises on
    check = seen[: min(held, 96)].astype("f4") / 1e4
    check = np.concatenate([check[::2], check[1::2]])
    shown = np.concatenate([check[: len(check) // 2], hide(np.random.default_rng(1), check[len(check) // 2 :])])
    strangers, folk = people(np.random.default_rng(2), 12)[np.arange(len(check)) % 12], people(np.random.default_rng(1), 60)
    past, sewn = [], 0
    for turn in range(a.turns + 1):
        if turn % 3 == 0:
            now = [float(s["score"].mean()) for s in play(room, m, hands, shown, check, strangers, a.tries)]
            if np.mean(now) > best:
                best = np.mean(now)
                torch.save(hands.state_dict(), a.work / a.out)
            log.append(dict(turn=turn, garments=sewn, seconds=round(time.time() - began), scores=now))
            (a.work / f"{a.out}.json").write_text(json.dumps(log))
            print(f"{turn}: {np.round(now, 4)} on garments and people held back, {sewn} sewn, {log[-1]['seconds']} s"
                  + (f"; its own {start.mean():.3f}, solved {score.mean():.3f}, still off by {np.mean(gone):.3f}" if turn else ""), flush=True)  # fmt: skip
        if turn == a.turns:
            break
        which = np.sort(rng.integers(held, len(seen), a.n))
        goal, style = seen[which].astype("f4") / 1e4, cut["style"][which]
        who = folk[rng.integers(len(folk), size=a.n)]
        who[rng.random(a.n) < 0.1] = 0  # the mannequin, so as not to forget how
        partly = np.concatenate([goal[::2], hide(rng, goal[1::2])])[np.argsort(np.r_[0 : a.n : 2, 1 : a.n : 2])]
        # It cuts, a teacher who sees everything solves it from there, and it learns the solution. What the teacher sewed
        # on the way is what an attempt that needs altering looks like.
        own = play(room, m, hands, partly, goal, who, 1)[0]
        start, u = own["score"][0], own["act"].cpu().numpy()
        x, score, (tried, d) = solve(room, goal, style, u, who, rng)
        sewn += a.n * 31
        some = rng.integers(len(tried), size=(3, a.n))
        nows = [(own["pick"].cpu().numpy(), u.clip(-1, 1), own["depth"])] + [(style, tried[k, np.arange(a.n)], d[k, np.arange(a.n)]) for k in some]
        past.append((see(m, partly).cpu(), [(torch.from_numpy(s), torch.from_numpy(v), see(m, p).cpu()) for s, v, p in nows],
                     torch.from_numpy(style).long(), torch.from_numpy(x), torch.from_numpy(who)))  # fmt: skip
        past, gone = past[-a.keep :], []
        for _ in range(a.epochs * len(past[-20:])):
            goals, now, had, v, first, kind_, x_, who_ = [], [], [], [], [], [], [], []
            for t in rng.integers(len(past), size=8):
                g, nows, s, want, w = past[t]
                k, j = torch.from_numpy(rng.integers(a.n, size=32)), rng.integers(-2, 4)  # a third of the time, no attempt yet
                h, b, f = nows[max(j, 0)]
                goals, now, had, v = [*goals, g[k]], [*now, f[k] * (j >= 0)], [*had, h[k].long()], [*v, b[k]]
                first, kind_, x_, who_ = [*first, torch.full((32,), float(j < 0))], [*kind_, s[k]], [*x_, want[k]], [*who_, w[k]]
            look = [torch.cat(t).to(DEV) for t in (goals, now, had, v, first, who_)]
            kind_, x_ = torch.cat(kind_).to(DEV), torch.cat(x_).to(DEV)
            kind, out = hands(*look)
            off = ((aim(out, kind_, look[3], look[2], look[4]) - x_).abs() * used[kind_]).sum(1) / used[kind_].sum(1)
            opt.zero_grad()
            (F.cross_entropy(kind, kind_) + 4 * off.mean()).backward()
            torch.nn.utils.clip_grad_norm_(hands.parameters(), 1.0)
            opt.step()
            gone.append(off.mean().item())


def test(a, room):
    m, rng = eyes(a.defm, a.weights), np.random.default_rng(10_000)  # gather and rl never use this one
    style, u = room.some(rng, a.n)
    ok, _, goal = room.fit(style, u)
    ok &= (goal > 0).any((1, 2, 3))
    style, u, goal = style[ok], u[ok], goal[ok]
    others = people(rng, 20)[rng.integers(20, size=len(goal))]
    near = room.fit(style, u + rng.normal(0, 0.03, u.shape).astype("f4"))[2]
    print(f"{len(goal)} garments. Cut half a centimetre off or so, for the mannequin: {match(goal, near).mean():.4f}. For other people: "
          f"cut the same {match(goal, room.fit(style, u, others)[2]).mean():.4f}, "
          f"let out by tape measure {match(goal, room.fit(style, by_tape(room, style, u, others), others)[2]).mean():.4f}", flush=True)  # fmt: skip
    hidden = hide(np.random.default_rng(3), goal, 0.5, 1.0)
    for name in a.which.split(","):
        hands = load(a, name)
        for what, shown, who in (("the mannequin", goal, others * 0), ("other people", goal, others), ("other people, things in the way", hidden, others)):
            said = play(room, m, hands, shown, goal, who, a.tries)
            # It can hold each attempt against what it was shown, and keep the best.
            kept = np.stack([match(shown, s["depth"]) for s in said]).argmax(0)
            kept = np.stack([s["score"][0] for s in said])[kept, np.arange(len(goal))].mean()
            right = float((said[-1]["pick"].cpu().numpy() == style).mean())
            print(f"{name}, {what}: {[round(float(s['score'].mean()), 4) for s in said]}, the best kept {kept:.4f}, style right {right:.3f}", flush=True)
            if what == "other people":  # and altered from its best as the solver does, a few at most as that sews 30 each
                k = np.arange(min(len(goal), 48))
                go = np.stack([match(goal[k], s["depth"][k]) for s in said]).argmax(0)
                x, pick = (np.stack([s[f].cpu().numpy()[k] for s in said])[go, k] for f in ("act", "pick"))
                start = np.stack([s["score"][0][k] for s in said])[go, k].mean()
                line = [round(float(start), 4)]
                for again in range(3):
                    x, score, _ = solve(room, goal[k], pick, x, others[k], rng, wide=0.15 * 0.6**again)
                    line.append(round(float(score.mean()), 4))
                taped = match(goal[k], room.fit(style[k], by_tape(room, style[k], u[k], others[k]), others[k])[2]).mean()
                print(f"   the first {len(k)}, by tape measure {taped:.4f}; its best, then solved once, twice, three times: {line}", flush=True)
    # The app's own patterns: other numbers, other cloths, and a zip, which none of the styles has.
    names = ["T-shirt", "Boxy T-shirt", "Long sleeve", "Tank top", "Crewneck", "Hoodie", "Zip hoodie", "Joggers", "Shorts", "Skirt", "Pleated skirt"]
    goals = list(ThreadPoolExecutor(4).map(own, names))
    for name in a.which.split(","):
        score = np.stack([s["score"][0] for s in play(room, m, load(a, name), *[np.concatenate(goals)] * 2, np.zeros((sum(map(len, goals)), 5), "f4"), a.tries)]).max(0)
        each = np.split(score, np.cumsum([len(g) for g in goals])[:-1])
        print(f"{name}, the app's own: {score.mean():.4f}. " + ", ".join(f"{n} {e.mean():.2f}" for n, e in zip(names, each)), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    p.add_argument("what", choices=["gather", "copy", "rl", "learn", "test"])
    p.add_argument("--defm", type=Path)
    p.add_argument("--weights", type=Path)
    p.add_argument("--work", type=Path, required=True)
    p.add_argument("--spacing", type=float, default=4.0)
    for name, kind, value in (("n", int, 96), ("seed", int, 0), ("steps", int, 3000), ("turns", int, 100), ("tries", int, 3),
                              ("among", int, 4), ("keep", int, 60), ("epochs", int, 3), ("lr", float, 1e-4), ("loose", float, 0.15),
                              ("start", str, "copied.pt"), ("out", str, "hands.pt"), ("which", str, "copied.pt,hands.pt")):  # fmt: skip
        p.add_argument(f"--{name}", type=kind, default=value)
    a = p.parse_args()
    globals()[a.what](a, Room(a.spacing))
