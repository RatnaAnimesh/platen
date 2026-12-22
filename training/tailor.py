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

    def __init__(self, spacing=3.0, exe=ROOT / "target/release/examples/gym"):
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

    def fit(self, style, u):
        """Sew them all and look. Returns whether it could be done, the mean stretch, and depth in metres."""
        n = len(style)
        order = np.concatenate([np.asarray(style, "f4")[:, None], self.cm(style, u).astype("f4")], 1)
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


def match(a, b):
    """How alike two garments hang, 0 to 1: where either has cloth, how far off the other is, 10 cm being all wrong."""
    on, both = (a > 0) | (b > 0), (a > 0) & (b > 0)
    off = np.where(both, np.minimum(np.abs(a - b) * 10, 1), 1) * on
    return 1 - off.sum((1, 2, 3)) / np.maximum(on.sum((1, 2, 3)), 1)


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
    # Half the digits change what it sees by 0.03% and are three times as quick.
    return m.eval().requires_grad_(False).to(DEV, torch.float32 if DEV == "cpu" else torch.float16)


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
            out.append(m(three.to(next(m.parameters()).dtype))["dense_bifpn"]["P3"].half())
    return torch.cat(out).reshape(-1, VIEWS, 64, 16, 16)


class Hands(nn.Module):
    """Sees the garment to make and its own attempt so far; says which style to cut and what to alter."""

    def __init__(self, styles, wide=384):
        super().__init__()
        self.styles = styles
        self.near = nn.Sequential(nn.Conv2d(128, 64, 3, 2, 1), nn.GELU(), nn.Conv2d(64, 32, 3, 1, 1), nn.GELU())
        self.mind = nn.Sequential(
            nn.Linear(32 * 64 * VIEWS + MEASURES + styles + 1, wide), nn.LayerNorm(wide), nn.GELU(),
            nn.Linear(wide, wide), nn.GELU(),
        )  # fmt: skip
        self.style, self.alter = nn.Linear(wide, styles), nn.Linear(wide, styles * MEASURES)
        self.worth = nn.Sequential(nn.Linear(wide, 128), nn.GELU(), nn.Linear(128, 1))
        self.loose = nn.Parameter(torch.full((MEASURES,), -1.5))  # log of how much it tries things out
        for head in (self.style, self.alter):
            nn.init.normal_(head.weight, std=0.01)
            nn.init.zeros_(head.bias)

    def forward(self, goal, now, style, u, first):
        """`style` and `u` are the attempt so far, `first` is 1 when there is none."""
        n = len(goal)
        x = self.near(torch.cat([goal, now], 2).float().flatten(0, 1)).reshape(n, -1)
        one = F.one_hot(style, self.styles).float() * (1 - first)[:, None]
        h = self.mind(torch.cat([x, u * (1 - first)[:, None], one, first[:, None]], 1))
        return self.style(h) + 4 * one, self.alter(h).reshape(n, self.styles, MEASURES), self.worth(h.detach())[:, 0]
