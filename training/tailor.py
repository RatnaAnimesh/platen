"""Teach a small robotics model to sew: it looks at a garment and cuts a pattern that hangs the same.

The eyes are DeFM (ETH Zurich, Apache 2.0, 3 million weights), which was made to see depth for robots.
The hands are a small network on top. The world is Platen's own cloth, in `examples/gym`.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

ROOT = Path(__file__).resolve().parent.parent
MEASURES, VIEWS, SIZE = 12, 3, 128
DEV = "mps" if torch.backends.mps.is_available() else "cuda" if torch.cuda.is_available() else "cpu"


class Room:
    """The fitting room: styles and measurements in, garments on a body out."""

    def __init__(self, spacing=4.0, exe=ROOT / "target/release/examples/gym"):
        lines = subprocess.run([exe, "--styles"], capture_output=True, text=True, check=True).stdout.splitlines()
        self.styles = [line.split("|")[0] for line in lines]
        self.names = [[m.split(":")[0] for m in line.split("|")[1:]] for line in lines]
        n = len(lines)
        self.lo, self.hi = np.zeros((n, MEASURES), "f4"), np.ones((n, MEASURES), "f4")
        self.used = np.zeros((n, MEASURES), "f4")  # what makes a difference to the garment
        for i, line in enumerate(lines):
            for k, m in enumerate(line.split("|")[1:]):
                name, lo, hi = m.split(":")
                self.lo[i, k], self.hi[i, k] = float(lo), float(hi)
                parts = self.styles[i].split(", ")
                without = (
                    (name in ("sleeve", "bicep", "wrist") and "sleeveless" in parts)
                    or (name == "band" and "bands" not in parts)
                    or (name == "collar" and "hood" in parts)
                    or (name == "cuff" and "cuffs" not in parts)
                    or (name == "pleats" and "pleats" not in parts)
                )
                self.used[i, k] = not without
        self.p = subprocess.Popen([exe, str(spacing)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def cm(self, style, u):
        """Measurements from numbers between -1 and 1."""
        lo, hi = self.lo[style], self.hi[style]
        return lo + (np.clip(u, -1, 1) + 1) / 2 * (hi - lo)

    def fit(self, style, u, who=None):
        """Sew them all and look. Returns whether it could be done, the mean stretch, and depth in metres.

        `who` is to wear them, as in `people`; otherwise the mannequin is. Either way they are seen as on the mannequin.
        """
        n = len(style)
        who = np.zeros((n, len(BASE)), "f4") if who is None else who
        order = np.concatenate([np.asarray(style, "f4")[:, None], self.cm(style, u).astype("f4"), who], 1)
        self.p.stdin.write(np.uint32(n).tobytes() + order.tobytes())
        self.p.stdin.flush()
        want = n * (2 + VIEWS * SIZE * SIZE) * 4
        raw = self.p.stdout.read(want)
        if len(raw) != want:
            raise RuntimeError("the fitting room closed")
        a = np.frombuffer(raw, "f4").reshape(n, -1)
        return a[:, 0] > 0, a[:, 1], a[:, 2:].reshape(n, VIEWS, SIZE, SIZE)

    def some(self, rng, n):
        """Garments nobody has seen."""
        return rng.integers(len(self.styles), size=n), rng.uniform(-1, 1, (n, MEASURES)).astype("f4")


BASE = np.array([178, 99, 88, 100, 0], "f4")  # the mannequin's height, chest, waist, hips and bust, cm


def people(rng, n):
    """Grown-ups who are no particular size."""
    sizes = np.array([[[173, 91, 78, 93, 0], [176, 96, 83, 97, 0], [178, 99, 88, 100, 0], [181, 109, 99, 108, 0], [182, 120, 112, 117, 0]],
                      [[164, 82, 66, 91, 3.5], [167, 87, 71, 96, 4], [169, 95, 79, 103, 4.5], [170, 106, 92, 113, 5], [171, 114, 101, 120, 5.5]]])  # fmt: skip
    k, t = rng.integers(2, size=n), rng.uniform(0, 3.999, n)
    i, t = t.astype(int), (t % 1)[:, None]
    some = sizes[k, i] * (1 - t) + sizes[k, i + 1] * t + rng.normal(0, [6, 2, 3, 2, 0], (n, 5))
    return some.astype("f4")


def by_tape(room, style, u, who):
    """What someone with a tape measure would do: let the pattern out by as much as the wearer is wider, and lengthen it by
    as much as they are taller. Knows the pattern, which the model does not."""
    cm, up = room.cm(style, u).copy(), who[:, 0]
    for i, s in enumerate(style):
        skirt = room.styles[s].startswith("skirt")
        mine = np.array([169, 95, 79, 103, 4.5]) if skirt else BASE
        tall, (chest, waist, hips) = up[i] / mine[0], (who[i] - mine)[1:4]
        for k, name in enumerate(room.names[s]):
            if name in ("length", "shoulder drop", "armhole", "neck front", "sleeve", "rise", "inseam"):
                cm[i, k] *= tall
            cm[i, k] += {"chest": chest / 2, "shoulder": chest / 5, "bicep": chest / 10, "waist": waist, "hips": hips, "hem": hips / 4}.get(name, 0)
    lo, hi = room.lo[style], room.hi[style]
    return ((cm - lo) / (hi - lo) * 2 - 1).clip(-1, 1).astype("f4")


def own(name, exe=ROOT / "target/release/examples/gym"):
    """How one of the app's own patterns hangs, in each of its sizes."""
    return np.frombuffer(subprocess.check_output([exe, "--look", name]), "f4").reshape(-1, VIEWS, SIZE, SIZE)


def match(a, b):
    """How alike two garments hang, 0 to 1: where either has cloth, how far off the other is, 10 cm being all wrong."""
    on, both = (a > 0) | (b > 0), (a > 0) & (b > 0)
    off = np.where(both, np.minimum(np.abs(a - b) * 10, 1), 1) * on
    return 1 - off.sum((1, 2, 3)) / np.maximum(on.sum((1, 2, 3)), 1)


def solve(room, goal, style, u, who, rng, times=1, wide=0.15):
    """Alter `u` by how the whole picture answers to each measurement, not by one score.

    Each time it sews 24 small variations, works out from them what every measurement does to the picture, and solves for
    the change that brings it closest to the goal: Gauss-Newton, as in fitting a pose. Returns the best of all it has
    sewn, their scores, and the first variations with their pictures, which are good to learn from.
    """
    n, used = len(goal), room.used[style]

    def picture(d):
        # Cloth where there should be none counts as 10 cm. In blocks of 4 x 4, so that an edge moves smoothly.
        parts = np.stack([(d > 0) * 0.1, np.where(d > 0, d - 2.5, 0)], 1).astype("f4")
        return parts.reshape(len(d), 2 * VIEWS, SIZE // 4, 4, SIZE // 4, 4).mean((3, 5)).reshape(len(d), -1)

    def sew(x):
        k = len(x)
        ok, _, d = room.fit(np.tile(style, k), x.reshape(-1, MEASURES), np.tile(who, (k, 1)))
        score = np.where(ok, match(np.tile(goal, (k, 1, 1, 1)), d), 0)
        return score.reshape(k, n), d.reshape(k, n, VIEWS, SIZE, SIZE)

    want, x, best, first = picture(goal), u.clip(-1, 1).astype("f4"), np.zeros(n), None
    for _ in range(times):
        off = rng.standard_normal((12, n, MEASURES)) * used * wide
        tried = (x + np.concatenate([off, -off])).clip(-1, 1).astype("f4")
        score, d = sew(tried)
        first = first or (tried, d)
        solved = np.repeat(x[None], 5, 0)
        for i in range(n):
            p, mid = picture(d[:, i]), tried[:, i].mean(0)
            e = tried[:, i] - mid
            does = np.linalg.solve(e.T @ e + 0.5 * wide**2 * np.eye(MEASURES), e.T @ (p - p.mean(0)))
            h, back = does @ does.T, does @ (p.mean(0) - want[i])
            size = np.trace(h) / max(used[i].sum(), 1)
            for j, hold in enumerate((0.01, 0.04, 0.15, 0.6, 2.5)):  # how reluctant it is to alter anything
                solved[j, i] = mid - np.linalg.solve(h + (hold * size + 1e-9) * np.eye(MEASURES), back) * used[i]
        solved = np.concatenate([solved.clip(-1, 1), x[None]])
        every, scores = np.concatenate([tried, solved]), np.concatenate([score, sew(solved)[0]])
        x, best, wide = every[scores.argmax(0), np.arange(n)], scores.max(0), wide * 0.6
    return x, best, first


def hide(rng, d, views=0.3, things=0.5):
    """What a camera would miss: some views, and whatever an arm, hair or a bag is in front of."""
    d = d.copy()
    for g in d:
        if rng.random() < views:
            g[1:] = 0
        for v in g:
            if rng.random() < things:
                h, w = rng.integers(8, 44, 2)
                y, x = rng.integers(0, SIZE - h), rng.integers(0, SIZE - w)
                v[y : y + h, x : x + w] = 0
    return d


def eyes(code, weights):
    """DeFM's smallest. Without weights it has the same shape and knows nothing, to compare with."""
    sys.path.insert(0, str(code))
    from defm.model_factory import create_defm_model

    torch.manual_seed(0)
    m = create_defm_model("defm_efficientnet_b0", pretrained=weights is not None, pretrained_path=weights and str(weights))
    # The published weights of the layer behind P3 are all zero (only P4's was trained), so it sees nothing. What goes
    # into that layer is trained, as P4 is made from it.
    m.fpn.blocks[0].convs[0] = nn.Identity()
    m = m.eval().requires_grad_(False).to(DEV)
    near, far = see(m, np.stack([np.full((VIEWS, SIZE, SIZE), 2.0, "f4"), np.tri(SIZE, dtype="f4")[None].repeat(VIEWS, 0)]))
    assert (near - far).abs().mean() > 0.01, "it says the same whatever it is shown"
    return m


MEAN, STD = [0.248880, 0.495620, 0.492858], [0.139357, 0.271314, 0.297177]


def see(m, depth, batch=96):
    """Depth in metres, any number of garments, to what DeFM makes of it: views x 64 x 16 x 16 for each."""
    x = torch.from_numpy(np.ascontiguousarray(depth)).reshape(-1, 1, SIZE, SIZE)
    out = []
    with torch.no_grad():
        for part in x.split(batch):
            log = torch.log1p(part.to(DEV).clamp(0, 100))
            lo, hi = log.amin((1, 2, 3), True), log.amax((1, 2, 3), True)
            three = [log / np.log1p(100.0), (log / np.log1p(9.0)).clamp(0, 1), (log - lo) / (hi - lo).clamp(min=1e-6)]
            three = torch.cat([(c - a) / s for c, a, s in zip(three, MEAN, STD)], 1)
            out.append(m(three)["dense_bifpn"]["P3"].half())
    return torch.cat(out).reshape(-1, VIEWS, 64, 16, 16)


class Hands(nn.Module):
    """Sees the garment to make, its own attempt so far and the wearer; says which style to cut and what to alter."""

    def __init__(self, styles, wide=384):
        super().__init__()
        self.styles = styles
        self.near = nn.Sequential(nn.Conv2d(128, 64, 3, 2, 1), nn.GELU(), nn.Conv2d(64, 32, 3, 1, 1), nn.GELU())
        self.sees = nn.Linear(32 * 64 * VIEWS + MEASURES + styles + 1, wide)
        self.knows = nn.Linear(len(BASE), wide, bias=False)
        self.mind = nn.Sequential(nn.LayerNorm(wide), nn.GELU(), nn.Linear(wide, wide), nn.GELU())
        nn.init.zeros_(self.knows.weight)  # the warm-up is all on the mannequin
        self.style, self.alter = nn.Linear(wide, styles), nn.Linear(wide, styles * MEASURES)
        self.loose = nn.Parameter(torch.full((MEASURES,), -1.5))  # log of how much it tries things out
        for head in (self.style, self.alter):
            nn.init.normal_(head.weight, std=0.01)
            nn.init.zeros_(head.bias)

    def forward(self, goal, now, style, u, first, who):
        """`style` and `u` are the attempt so far, `first` is 1 when there is none, `who` is as in `people` or all 0."""
        n = len(goal)
        x = self.near(torch.cat([goal, now], 2).float().flatten(0, 1)).reshape(n, -1)
        one = F.one_hot(style, self.styles).float() * (1 - first)[:, None]
        who = (who - torch.from_numpy(BASE).to(who.device)) * (who[:, :1] > 0) / 10
        h = self.mind(self.sees(torch.cat([x, u * (1 - first)[:, None], one, first[:, None]], 1)) + self.knows(who))
        return self.style(h) + 4 * one, self.alter(h).reshape(n, self.styles, MEASURES)


if __name__ == "__main__":  # a quick check of everything that needs no model
    room, rng = Room(), np.random.default_rng(0)
    style, u = np.arange(12), rng.uniform(-0.7, 0.7, (12, MEASURES)).astype("f4")
    ok, _, d = room.fit(style, u)
    assert ok.all() and np.allclose(match(d, d), 1)
    tops, base = style < 10, np.tile(BASE, (12, 1))
    assert np.array_equal(room.fit(style, u, base)[2][tops], d[tops]), "the mannequin by its numbers is the mannequin"
    assert np.allclose(by_tape(room, style, u, base)[tops], u[tops], atol=1e-5), "and needs nothing let out"
    large = people(rng, 200)
    large = np.tile(large[large[:, 1].argmax()], (12, 1))
    same, taped = (match(d, room.fit(style, x, large)[2]).mean() for x in (u, by_tape(room, style, u, large)))
    assert same < taped < 1, "letting it out for someone large helps"
    assert (match(d, hide(rng, d, 1, 1)) < 1).all() and (match(d, d[::-1]) < 0.7).all()
    solved = solve(room, d, style, u, large, rng, 2)[1].mean()
    assert solved > taped, "solving beats the tape measure"
    print(f"fine. For someone large: cut the same {same:.3f}, let out {taped:.3f}, solved {solved:.3f}")
