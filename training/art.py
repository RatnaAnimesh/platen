"""Artwork by rule: scenery, creatures, flowers and patches of cloth, as large and as fine as asked.

Everything is worked out for each point of the cloth, in centimetres, so the same drawing serves for a glance and for print.
"""

import base64
import io
import math

import numpy as np
import torch
from PIL import Image

DEV = "mps" if torch.backends.mps.is_available() else "cpu"
WIDE, HIGH = 200.0, 140.0  # what an all-over print covers; the neck is at (100, 50) and the hem at about y = 115
TAU = 2 * math.pi


def ink(light, much, hue):
    """OKLCH to RGB: equal steps look equal, whatever the hue."""
    a, b = much * math.cos(hue * TAU), much * math.sin(hue * TAU)
    l, m, s = ((light + x * a + y * b) ** 3 for x, y in ((0.3963, 0.2158), (-0.1056, -0.0639), (-0.0894, -1.2915)))
    rgb = (4.0767 * l - 3.3077 * m + 0.2310 * s, -1.2684 * l + 2.6098 * m - 0.3413 * s, -0.0042 * l - 0.7034 * m + 1.7076 * s)
    return [12.92 * c if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055 for c in (min(max(c, 0.0), 1.0) for c in rgb)]


def mix(a, b, t):
    return [x + (y - x) * t for x, y in zip(a, b)]


class Noise:
    """Smooth random hills between about -1 and 1, one bump a unit."""

    def __init__(self, rng):
        turn = torch.tensor(rng.random((256, 256)) * TAU, dtype=torch.float32, device=DEV)
        self.dx, self.dy = turn.cos().flatten(), turn.sin().flatten()

    def __call__(self, x, y, octaves=1):
        out = 0.0
        for o in range(octaves):
            u, v = x * 2**o + 17.3 * o, y * 2**o + 9.1 * o
            i, j = u.floor(), v.floor()
            f, g = u - i, v - j
            i, j = i.long(), j.long()

            def corner(a, b):
                k = ((j + b) % 256) * 256 + (i + a) % 256
                return self.dx[k] * (f - a) + self.dy[k] * (g - b)

            s, t = f * f * f * (f * (f * 6 - 15) + 10), g * g * g * (g * (g * 6 - 15) + 10)
            top, low = torch.lerp(corner(0, 0), corner(1, 0), s), torch.lerp(corner(0, 1), corner(1, 1), s)
            out = out + torch.lerp(top, low, t) * 1.5 / 2**o
        return out


class Sheet:
    """A piece of film to draw on. `res` is dots a centimetre."""

    def __init__(self, wide, high, res, rng, ground=None):
        self.wide, self.high, self.res, self.rng, self.noise = wide, high, res, rng, Noise(rng)
        n, m = round(high * res), round(wide * res)
        self.y, self.x = torch.meshgrid((torch.arange(n, device=DEV) + 0.5) / res, (torch.arange(m, device=DEV) + 0.5) / res, indexing="ij")
        self.dots = torch.zeros(n, m, 4, device=DEV)
        if ground is not None:
            self.dots[..., :3], self.dots[..., 3] = torch.tensor(ground, device=DEV), 1.0

    def near(self, x, y, reach):
        """The part within `reach` of a point: which dots, and how far they are from it. None if it is off the film.

        That must not depend on `res`, or the same seed would draw something else when it is drawn larger.
        """
        if x + reach <= 0 or y + reach <= 0 or x - reach >= self.wide or y - reach >= self.high:
            return None
        n, m = self.x.shape
        a, c = (min(max(int((v - reach) * self.res), 0), most - 3) for v, most in ((x, m), (y, n)))
        b, d = max(min(int((x + reach) * self.res) + 2, m), a + 3), max(min(int((y + reach) * self.res) + 2, n), c + 3)
        at = (slice(c, d), slice(a, b))
        return at, self.x[at] - x, self.y[at] - y

    def lay(self, mask, colour, at=(slice(None), slice(None))):
        """Ink over what is there. The colour is one for all or one for each dot."""
        colour = torch.tensor(colour, device=DEV) if isinstance(colour, list) else colour
        old, a = self.dots[at], mask.clamp(0, 1)[..., None]
        whole = a + old[..., 3:] * (1 - a)
        rgb = (colour * a + old[..., :3] * old[..., 3:] * (1 - a)) / whole.clamp(min=1e-6)
        self.dots[at] = torch.cat([rgb, whole], -1)

    def fill(self, d):
        """How much of each dot lies inside, where `d` is the distance to the edge and negative inside."""
        return (0.5 - d * self.res).clamp(0, 1)

    def line(self, d, w):
        w = max(w, 0.75 / self.res)  # thinner than a dot would only flicker
        return (0.5 + (w / 2 - d.abs()) * self.res).clamp(0, 1)

    def even(self, f):
        """A field made into a distance: by how fast it changes there."""
        g = torch.gradient(f)
        return f / ((g[0] ** 2 + g[1] ** 2).sqrt() * self.res).clamp(min=1e-4)

    def levels(self, f, w):
        """A line wherever the field passes a whole number."""
        g = torch.gradient(f)
        return self.line((f - f.round()) / ((g[0] ** 2 + g[1] ** 2).sqrt() * self.res).clamp(min=1e-4), w)

    def rgb(self):
        return (self.dots.clamp(0, 1) * 255).round().byte().cpu().numpy()


# ---- Patterns, as they are printed, quilted and stitched all over the world. Each gives the lines of itself.


def arcs(s, x, y, p, w):
    """Seigaiha, the sea as rows of rings, each row in front of the one above."""
    n = 4 if p > 24 * w else 2  # fewer rings where they would run together
    out = torch.zeros_like(x)
    done = torch.zeros_like(x, dtype=torch.bool)
    row = (y / (p / 2)).floor()
    for k in (2, 1, 0, -1):  # the lowest row that reaches this dot is in front
        r = row + k
        cx = ((x / p - r % 2 / 2).round() + r % 2 / 2) * p
        d = ((x - cx) ** 2 + (y - r * p / 2 - p / 2) ** 2).sqrt()
        here = (d < p / 2) & ~done
        rings = (d / (p / 2) * n).fmod(1.0)
        out = torch.where(here, torch.maximum(s.line((rings - 1) * p / 2 / n, w), s.line(rings * p / 2 / n, w)), out)
        done |= here
    return out


def hemp(s, x, y, p, w):
    """Asanoha, the hemp leaf."""
    h = p * math.sqrt(3) / 2
    b = y / h
    a = x / p - b / 2
    f, g = a - a.floor(), b - b.floor()
    up = f + g < 1
    t = torch.stack([torch.where(up, f, 1 - f), torch.where(up, g, 1 - g)])
    t = torch.cat([t, 1 - t.sum(0, keepdim=True)]).sort(0).values
    return torch.maximum(s.line(t[0] * h, w), s.line((t[1] - t[0]) * h / math.sqrt(3), w))


def rings(s, x, y, p, w):
    """Shippo, circles that share their edges."""
    out = torch.zeros_like(x)
    for k in (0.0, 0.5):
        u, v = x - ((x / p - k).round() + k) * p, y - ((y / p - k).round() + k) * p
        out = torch.maximum(out, s.line((u * u + v * v).sqrt() - p / 2, w))
        out = torch.maximum(out, s.line((((u.abs() - p / 2) ** 2 + (v.abs() - p / 2) ** 2)).sqrt() - p / 2, w))
    return out


def crosses(s, x, y, p, w):
    """Sashiko, little crosses that never touch."""
    r = (y / p).round()
    u, v = (x / p - r % 2 / 2 - (x / p - r % 2 / 2).round()) * p, y - r * p
    return torch.maximum(s.line(u, w) * (v.abs() < p * 0.3), s.line(v, w) * (u.abs() < p * 0.3))


def steps(s, x, y, p, w):
    """Running stitches in stepped rows."""
    r = (y / (p / 4)).round()
    dash = ((x / p + (r % 4) / 4) % 1.0 - 0.5).abs() < 0.32
    return s.line(y - r * p / 4, w) * dash


def beads(s, x, y, p, w):
    r = (y / (p / 2)).round()
    u, v = ((x / (p / 2) - r % 2 / 2) - (x / (p / 2) - r % 2 / 2).round()) * p / 2, y - r * p / 2
    return s.fill((u * u + v * v).sqrt() - p * 0.07 - w / 2)


def ripples(s, x, y, p, w):
    return s.levels((y + torch.sin(x / p * 2.4) * p * 0.22 + torch.sin(x / p * 0.9 + 1) * p * 0.3) / (p / 4), w)


def bars(s, x, y, p, w):
    """Herringbone."""
    zig = ((x / p) % 2.0 - 1).abs() * p
    return s.levels((y + zig) / (p / 3.5), w)


PATTERNS = [arcs, hemp, rings, crosses, steps, beads, ripples, bars]

# ---- Single things. Each is drawn in front of what is there.


def peony(s, x, y, r, c, w):
    """Rings of ruffled petals, the outer ones first."""
    got = s.near(x, y, r * 1.12)
    if not got:
        return
    at, u, v = got
    d, a = (u * u + v * v).sqrt(), torch.atan2(v, u)
    n = 8
    for k in range(6):
        size, turn = r * (1 - 0.155 * k), s.rng.random() * TAU
        petals = n - k // 2
        lobe = (petals / 2 * (a + turn)).cos().abs()
        ruffle = 0.045 * torch.sin(a * petals * 3 + turn * 5) + 0.03 * s.noise(a.cos() * 5 + k * 9 + x, a.sin() * 5 + y)
        edge = d - size * (0.7 + 0.3 * lobe**0.55 + ruffle * lobe)
        deep = (d / size).clamp(0, 1)
        shade = torch.lerp(torch.tensor(c["dark"], device=DEV), torch.tensor(c["fill"], device=DEV), (deep**2.2)[..., None])
        away = s.even(edge)
        s.lay(s.fill(away), shade, at)
        # Creases run in from the edge and stop at different depths.
        crease = s.line((((a + turn) * petals * 1.5 / math.pi) % 1.0 - 0.5) * d * math.pi / petals / 1.5, w * 0.6)
        s.lay(crease * s.fill(away) * (deep > 0.80 + 0.1 * torch.sin(a * 23 + k)) * (lobe > 0.35), c["line"], at)
        s.lay(s.line(away, w), c["line"], at)
    heart = beads(s, u, v, r * 0.09, w) * s.fill(d - r * 0.13)
    s.lay(heart, c["accent"], at)


def leaf(s, x, y, long, turn, c, w):
    got = s.near(x + math.cos(turn) * long / 2, y + math.sin(turn) * long / 2, long * 0.56)
    if not got:
        return
    at, u, v = got
    along = (u * math.cos(turn) + v * math.sin(turn)) / long + 0.5
    across = -u * math.sin(turn) + v * math.cos(turn) + long * 0.07 * torch.sin(along * 3)
    t = along.clamp(0, 1)
    edge = across.abs() - long * 0.17 * torch.sin(math.pi * t**0.75).clamp(min=0) ** 0.9 * (1 + 0.06 * torch.sin(t * 40))
    edge = torch.maximum(edge, (along - 0.5).abs() * long - long / 2)
    s.lay(s.fill(edge), torch.lerp(torch.tensor(c["leaf"], device=DEV), torch.tensor(c["dark"], device=DEV), ((across > 0) * 0.45)[..., None]), at)
    veins = s.line((((along * 7 - across.abs() / long * 9) % 1.0) - 0.5) * long / 9, w * 0.6)
    s.lay(torch.maximum(veins, s.line(across, w)) * s.fill(edge), c["line"], at)
    s.lay(s.line(edge, w), c["line"], at)


def blossom(s, x, y, r, c, w):
    got = s.near(x, y, r * 1.1)
    if not got:
        return
    at, u, v = got
    d, a = (u * u + v * v).sqrt(), torch.atan2(v, u) + s.rng.random() * TAU
    lobe = (2.5 * a).cos().abs()
    edge = s.even(d - r * (0.45 + 0.55 * lobe**0.5 - 0.12 * lobe**12))
    deep = (d / r).clamp(0, 1)[..., None]
    s.lay(s.fill(edge), torch.lerp(torch.tensor(c["accent"], device=DEV), torch.tensor(c["fill"], device=DEV), deep**0.7), at)
    s.lay(s.line(edge, w), c["line"], at)
    stamens = s.line(((a * 15 / TAU) % 1.0 - 0.5) * d * TAU / 15, w * 0.6) * (d < r * 0.42)
    s.lay(torch.maximum(stamens, s.fill(d - r * 0.1)), c["line"], at)


def curl(s, x, y, r, c, w, way=1, body="sea"):
    """A scroll of cloud or of spray."""
    got = s.near(x, y, r * 1.05)
    if not got:
        return
    at, u, v = got
    d, a = (u * u + v * v).sqrt(), torch.atan2(v, u) * way
    s.lay(s.fill(d - r), c[body], at)
    s.lay(s.line(((d / r * 3.2 - a / TAU) % 1.0 - 0.5) * r / 3.2, w * 1.3) * s.fill(d - r), c["line"], at)
    s.lay(s.line(d - r, w * 1.3), c["line"], at)


def star(s, x, y, r, c, w):
    got = s.near(x, y, r)
    if not got:
        return
    at, u, v = got
    d = (u.abs() + 1e-3) ** 0.5 + (v.abs() + 1e-3) ** 0.5 - r**0.5
    s.lay(s.fill(s.even(d)), c["line"], at)


def spine(points):
    """A smooth line through the points, finely cut."""
    p = np.array(points, float)
    p = np.concatenate([[2 * p[0] - p[1]], p, [2 * p[-1] - p[-2]]])
    out = []
    for a, b, c, d in zip(p, p[1:], p[2:], p[3:]):
        t = np.linspace(0, 1, 14, endpoint=False)[:, None]
        out.append(0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t**2 + (3 * b - a - 3 * c + d) * t**3))
    return np.concatenate([*out, p[-2:-1]])


def follow(s, line, reach):
    """For each dot near a line: how far along it is, and how far to the side."""
    lo, hi = line.min(0) - reach, line.max(0) + reach
    r = s.res
    at = (slice(max(int(lo[1] * r), 0), max(int(hi[1] * r) + 1, 0)), slice(max(int(lo[0] * r), 0), max(int(hi[0] * r) + 1, 0)))
    x, y = s.x[at], s.y[at]
    if min(x.shape) < 3:
        return None
    best, along, side = torch.full_like(x, 1e9), torch.zeros_like(x), torch.zeros_like(x)
    gone = 0.0
    for (ax, ay), (bx, by) in zip(line, line[1:]):
        dx, dy = bx - ax, by - ay
        long = math.hypot(dx, dy) + 1e-9
        t = (((x - ax) * dx + (y - ay) * dy) / long**2).clamp(0, 1)
        px, py = x - ax - t * dx, y - ay - t * dy
        d = (px * px + py * py).sqrt()
        near = d < best
        best = torch.where(near, d, best)
        along = torch.where(near, gone + t * long, along)
        side = torch.where(near, d * torch.sign(dx * (y - ay) - dy * (x - ax)), side)
        gone += long
    return at, along, side, gone


def scales(s, along, side, p, w):
    """Overlapping scales, laid from the tail to the head."""
    return arcs(s, side, along, p, w) if p > 3 / s.res else torch.zeros_like(along)


def snake(s, points, wide, c, w):
    line = spine(points)
    got = follow(s, line, wide * 1.6)
    if not got:
        return
    at, along, side, long = got
    t = along / long
    # Thin tail, thick middle, a neck, and the head at the end.
    half = wide / 2 * ((t * 5).clamp(0, 1) ** 0.6 * (1 - 0.35 * ((t - 0.9) / 0.05).clamp(0, 1)))
    head = ((long - along) / (wide * 1.7)).clamp(0, 1)
    half = torch.where(head < 1, wide * 0.62 * (head**0.5) * (1 - 0.28 * head**2), half)
    edge = side.abs() - half
    s.lay(s.fill(edge - w * 2.5), c["ground"], at)  # room between it and what it lies on
    band = 0.5 + 0.5 * torch.sin(along / wide * 2.2)
    diamond = ((side / wide).abs() * 2.4 + (((along / wide * 0.55) % 1.0) - 0.5).abs() * 2 - 0.9)
    s.lay(s.fill(edge), torch.lerp(torch.tensor(c["leaf"], device=DEV), torch.tensor(c["dark"], device=DEV), (0.6 * band * (side.abs() / half.clamp(min=0.1)))[..., None]), at)
    s.lay(s.fill(diamond * wide * 0.4) * s.fill(edge) * (head >= 1), c["accent"], at)
    s.lay(s.line(diamond * wide * 0.4, w) * s.fill(edge) * (head >= 1), c["line"], at)
    s.lay(scales(s, along, side, wide * 0.21, w * 0.55) * s.fill(edge) * (head >= 1) * 0.85, c["line"], at)
    s.lay(s.line(edge, w * 1.3), c["line"], at)
    eye = ((along - long + wide * 0.75) ** 2 + (side.abs() - wide * 0.3) ** 2).sqrt()
    s.lay(s.fill(eye - wide * 0.1), c["accent"], at)
    s.lay(s.line(eye - wide * 0.1, w), c["line"], at)
    (bx, by), (ax, ay) = line[-1], line[-4]
    turn = math.atan2(by - ay, bx - ax)
    for fork in (-0.35, 0.35):
        mid = (bx + math.cos(turn) * wide * 0.7, by + math.sin(turn) * wide * 0.7)
        stroke(s, [(bx, by), mid, (mid[0] + math.cos(turn + fork) * wide * 0.5, mid[1] + math.sin(turn + fork) * wide * 0.5)], w * 2, c["accent"])


def stroke(s, points, w, colour, taper=False):
    got = follow(s, np.array(points, float) if len(points) < 3 else spine(points), w + 0.5)
    if got:
        at, along, side, long = got
        s.lay(s.fill(side.abs() - w / 2 * (1 - 0.85 * along / long if taper else 1.0)), colour, at)


def fin(s, x, y, long, turn, spread, c, w):
    """A fan of rays."""
    got = s.near(x, y, long * 1.1)
    if not got:
        return
    at, u, v = got
    d, a = (u * u + v * v).sqrt(), torch.atan2(-u * math.sin(turn) + v * math.cos(turn), u * math.cos(turn) + v * math.sin(turn))
    edge = torch.maximum(d - long * (0.86 + 0.1 * torch.cos(a * 9) - 0.25 * (a / spread) ** 2), (a.abs() - spread) * d)
    s.lay(s.fill(edge), torch.lerp(torch.tensor(c["accent"], device=DEV), torch.tensor(c["fill"], device=DEV), (d / long).clamp(0, 1)[..., None]), at)
    rays = s.line(((a / spread * 6) % 1.0 - 0.5) * d * spread / 6, w * 0.7) * (d > long * 0.12)
    s.lay(torch.maximum(rays * s.fill(edge), s.line(edge, w)), c["line"], at)


def koi(s, x, y, long, turn, c, w):
    """A carp from above, bent as it swims."""
    bend = (0.5 + 0.5 * s.rng.random()) * s.rng.choice([-1, 1])
    line, at, t = [], np.array([x, y], float), turn
    for _ in range(7):
        line.append(at.copy())
        at += np.array([math.cos(t), math.sin(t)]) * long / 7
        t += bend * 0.28
        bend *= 0.82
    line = line[::-1]  # from the tail to the head; it swims towards where it started
    cut = spine(line)
    way = [math.atan2(*(cut[i + 1] - cut[i])[::-1]) for i in range(len(cut) - 1)]
    wide = long * 0.21
    fin(s, *cut[2], long * 0.3, way[0] + math.pi, 0.62, c, w)
    for share, size in ((0.74, 0.22), (0.4, 0.13)):
        k = int(share * len(way))
        for side in (-1, 1):
            n = way[k] + side * math.pi / 2
            fin(s, cut[k][0] + math.cos(n) * wide * 0.33, cut[k][1] + math.sin(n) * wide * 0.33, long * size, n + side * 0.65, 0.5, c, w)
    at, along, side, whole = follow(s, cut, wide)
    if min(along.shape) < 3:
        return
    t = along / whole
    half = wide / 2 * torch.sin(math.pi * (0.1 + 0.9 * t) ** 1.5).clamp(min=0) ** 0.62 * (0.45 + 0.75 * t).clamp(max=1.0)
    half = torch.maximum(half, wide * 0.13 * (1 - t) * (t < 0.3))
    half = torch.where(t > 0.8, wide * 0.43 * (1 - ((t - 0.8) / 0.2) ** 2.6).clamp(min=0) ** 0.5, half)
    edge = side.abs() - half
    body = s.fill(edge)
    s.lay(body, c["fill"], at)
    spots = s.noise(along / wide * 0.9 + x, side / wide * 0.9 + y, 2) + 0.12
    s.lay(s.fill(-s.even(spots)) * body, c["accent"], at)
    s.lay(scales(s, along, side, wide * 0.3, w * 0.6) * body * (t < 0.76), c["line"], at)
    s.lay(s.line((t - 0.77 + 0.5 * (side / whole) ** 2 * 8) * whole, w) * body, c["line"], at)
    s.lay(s.line(side, w * 1.4) * (t > 0.2) * (t < 0.7), c["line"], at)
    s.lay(s.line(edge, w * 1.3), c["line"], at)
    eye = ((t - 0.88) ** 2 * whole**2 + (side.abs() - wide * 0.25) ** 2).sqrt()
    s.lay(s.fill(eye - wide * 0.055), c["line"], at)


def moth(s, x, y, r, c, w):
    """Wings alike on both sides, with bands, veins and an eye on each."""
    got = s.near(x, y, r * 1.1)
    if not got:
        return
    at, u, v = got
    u = u.abs()
    kind = s.rng.random(6)
    for ox, oy, turn, size, spread in ((0.02, 0.05, 0.75 + 0.2 * kind[0], 0.72, 0.62), (0.02, -0.02, -0.42 - 0.15 * kind[1], 1.0, 0.55)):
        px, py = u - ox * r, v - oy * r
        d, a = (px * px + py * py).sqrt() / (r * size), (torch.atan2(py, px) - turn) / spread
        rim = 0.93 * (1 - a.abs().clamp(0, 1) ** 2.6) ** 0.6 * (1 + 0.035 * torch.cos(a * 17)) * (1 - 0.12 * a)
        edge = s.even(d - rim)
        inside = s.fill(edge) * (a.abs() < 1)
        q = d / rim.clamp(min=0.05)
        s.lay(inside, torch.lerp(torch.tensor(c["dark"], device=DEV), torch.tensor(c["fill"], device=DEV), (0.5 + 0.5 * torch.sin(q * 7 + kind[2] * 6))[..., None]), at)
        s.lay(inside * (q > 0.86), c["accent"], at)
        s.lay(inside * s.line(((a * 4.5) % 1.0 - 0.5) * d * r * size * spread / 4.5, w * 0.7) * (q > 0.25), c["line"], at)
        for band in (0.35, 0.62, 0.86):
            s.lay(inside * s.line((q - band - 0.02 * torch.cos(a * 17)) * r * size * 0.9, w), c["line"], at)
        eye = ((d - 0.6) ** 2 + (a * spread * 0.6) ** 2).sqrt() * r * size
        for size_, colour in ((0.105, "line"), (0.085, "accent"), (0.055, "dark"), (0.022, "line")):
            s.lay(inside * s.fill(eye - r * size_), c[colour], at)
        s.lay(s.line(edge, w * 1.3) * (a.abs() < 1.02), c["line"], at)
    body = ((u / 0.055) ** 2 + ((v - 0.06 * r) / 0.3) ** 2).sqrt() - r
    body = body * 0.055
    s.lay(s.fill(body), c["dark"], at)
    s.lay(s.fill(body) * s.levels(v / (r * 0.05), w * 0.8), c["line"], at)
    s.lay(s.line(body, w), c["line"], at)
    for side in (-1, 1):
        stroke(s, [(x, y - r * 0.22), (x + side * r * 0.1, y - r * 0.42), (x + side * r * 0.3, y - r * 0.52)], w * 1.6, c["line"], True)


def disc(s, x, y, r, c, w, rays):
    """The moon with its seas, or the sun with its rays."""
    got = s.near(x, y, r * (2.6 if rays else 1.1))
    if not got:
        return
    at, u, v = got
    d, a = (u * u + v * v).sqrt(), torch.atan2(v, u)
    if rays:
        n = 24
        beam = ((a * n / TAU) % 1.0 - 0.5).abs() * 2
        far = torch.where(((a * n / TAU).floor() % 2) == 0, 2.45, 1.8) * r
        s.lay(s.fill((beam - (1 - (d - r) / (far - r)).clamp(0, 1) * 0.8) * d * math.pi / n) * (d > r * 1.12) * (d < far), c["accent"], at)
    s.lay(s.fill(d - r), c["fill"], at)
    seas = s.noise(u / r * 2.2 + x, v / r * 2.2 + y, 4)
    s.lay(s.fill(d - r) * ((seas + 0.1) * 3).clamp(0, 1) * 0.7, c["accent"] if not rays else c["dark"], at)
    if r > 5 and not rays and s.rng.random() < 0.7:  # another place seen through it
        there = c | {"ground": c["accent"], "sea": mix(c["accent"], c["fill"], 0.35), "dark": mix(c["accent"], c["dark"], 0.55), "leaf": mix(c["accent"], c["line"], 0.6), "accent": c["leaf"]}
        far = Sheet(WIDE, HIGH, s.res * 2 * r / 64, s.rng, there["ground"])
        s.rng.choice([ranges, surf, heights, graven])(far, there, {"rise": 0.15, "scale": 0.35, "fine": 1.0, "dense": 0.6})
        shift = 20 + 90 * s.rng.random()
        i = ((v + r) * s.res + 54 * far.res).long().clamp(0, far.x.shape[0] - 1)
        j = ((u + r) * s.res + shift * far.res).long().clamp(0, far.x.shape[1] - 1)
        s.lay(s.fill(d - r), far.dots[i, j, :3], at)
    elif r > 5:  # its seas as on a chart, and a ring of rays round the rim
        s.lay(s.levels(seas * 5, w * 0.7) * s.fill(d - r * 0.9), c["line"] if not rays else c["dark"], at)
    if r > 5:
        s.lay((d > r * 0.92) * s.fill(d - r), c["fill"], at)
        s.lay(s.line(((a * 90 / TAU) % 1.0 - 0.5) * d * TAU / 90, w * 0.8) * (d > r * 0.92) * (d < r), c["line"], at)
        s.lay(s.line(d - r * 0.92, w * 0.8), c["line"], at)
    s.lay(s.line(d - r, w * 1.5), c["line"], at)
    s.lay(s.line(d - r * 1.08, w), c["line"], at)


def bough(s, x, y, long, turn, c, w):
    """A flowering branch: twigs first, blossoms on top."""
    ends, todo = [], [(x, y, long, turn, 0)]
    while todo:
        x, y, long, turn, deep = todo.pop()
        line = [(x, y)]
        for k in range(4):
            turn += s.rng.normal() * 0.28
            x, y = x + math.cos(turn) * long / 4, y + math.sin(turn) * long / 4
            line.append((x, y))
            if deep < 2 and (k or not deep):
                todo.append((x, y, long * (0.35 + 0.25 * s.rng.random()), turn + s.rng.choice([-1, 1]) * (0.5 + 0.5 * s.rng.random()), deep + 1))
            if deep:
                ends += [(x, y)] * (1 + (deep == 2))
        stroke(s, line, (1.5 - 0.5 * deep) * (0.5 + long / 60) + w * 2, c["line"], True)
        stroke(s, line, (1.5 - 0.5 * deep) * (0.5 + long / 60), c["bark"], True)
    for x, y in ends:
        blossom(s, x + 1.3 * s.rng.normal(), y + 1.3 * s.rng.normal(), 1.1 + 1.9 * s.rng.random() ** 2, c, w)


# ---- Colours. A few that belong together; which hue it starts from is anyone's guess.


def colours(tone, harmony, hue, strong):
    other = hue + (0.0, 0.09, 0.5, 0.36)[harmony]
    third = hue + (0.5, -0.12, 0.42, 0.68)[harmony]
    dark, pale = ink(0.2, 0.03 + 0.04 * strong, hue), ink(0.95, 0.03, other)
    ground = (dark, ink(0.42, 0.06 + 0.09 * strong, hue), ink(0.93, 0.035, other))[tone]
    line = dark if tone == 2 else pale
    return {
        "ground": ground,
        "line": line,
        "dark": ink((0.27, 0.27, 0.62)[tone], 0.05 + 0.07 * strong, hue + 0.02),
        "sea": ink((0.36, 0.30, 0.80)[tone], 0.05 + 0.09 * strong, hue - 0.03),
        "leaf": ink((0.55, 0.62, 0.66)[tone], 0.05 + 0.08 * strong, third),
        "fill": ink((0.86, 0.88, 0.88)[tone], 0.05 + 0.06 * strong, other),
        "accent": ink((0.68, 0.72, 0.60)[tone], 0.13 + 0.09 * strong, other + (0.0, 0.0, 0.0, 0.04)[harmony]),
        "bark": ink((0.42, 0.3, 0.35)[tone], 0.05, third),
    }


# ---- Worlds: what covers the whole hoodie. `g` says how: rise, scale, fine, dense, each from 0 to 1.


def width(g):
    return 0.10 + 0.14 * g["fine"]


def ranges(s, c, g):
    """Hills behind hills, each in a cloth of its own."""
    w, n = width(g), 6 + round(5 * g["dense"])
    top, kinds = 52 + 40 * g["rise"], s.rng.permutation(len(PATTERNS))
    for _ in range(round(200 * g["dense"])):
        star(s, s.rng.random() * WIDE, s.rng.random() * top, 0.3 + s.rng.random() ** 2, c, w)
    for k in range(n):
        base = top + (128 - top) * k / (n - 1)
        long = (16 + 16 * g["scale"]) * (0.8 + 0.5 * s.rng.random())
        crest = base - 13 * (0.5 + s.noise(s.x / long + 31 * k, s.x * 0 + 7.7 * k)) - 2 * s.noise(s.x / long * 3, s.x * 0 + 3.3 * k)
        away = s.even(crest - s.y)
        inside = s.fill(away)
        body = mix(c[("sea", "dark", "leaf", "sea", "dark", "accent")[k % 6]], c["ground"], 0.25 * (1 - k / n))
        s.lay(inside, body)
        p = (3.2 + 4.5 * g["scale"]) * (0.8 + 0.5 * s.rng.random())
        if s.rng.random() < 0.3:  # terraces: lines that follow the hill
            lines = s.levels((s.y - crest) / (p / 3), w)
        else:
            lines = PATTERNS[kinds[k % len(kinds)]](s, s.x + 13.7 * k, s.y - crest * 0.25, p, w)
        s.lay(lines * s.fill(away + 0.7), c["line"])
        s.lay(s.line(away, w * 2.2), c["line"])
        for _ in range(round(5 * g["dense"])):
            x = s.rng.random() * WIDE
            y = float(crest[0, min(int(x * s.res), crest.shape[1] - 1)])
            if s.rng.random() < 0.5:
                pine(s, x, y + 1.5, 6 + 5 * s.rng.random(), c, w)
            else:
                blossom(s, x, y + 1, 1.2 + 1.8 * s.rng.random(), c, w)


def pine(s, x, y, high, c, w):
    got = s.near(x, y - high / 2, high * 0.6)
    if got:
        at, u, v = got
        t = v / high + 0.5
        half = 0.3 * high * t * (0.55 + 0.45 * ((t * 6) % 1.0))
        edge = torch.maximum(u.abs() - half, (t - 0.5).abs() * high - high / 2)
        s.lay(s.fill(edge), c["dark"], at)
        s.lay(s.line(edge, w), c["line"], at)
        s.lay(s.line(u, w) * (t < 1) * (t > 0), c["line"], at)


def heights(s, c, g):
    """A map of a place that is not there."""
    w, long = width(g), 22 + 30 * g["scale"]
    f = s.noise(s.x / long, s.y / long, 3) * (4 + 7 * g["dense"])
    low = torch.tensor(c["ground"], device=DEV)
    step = ((f.floor() + 6) / 14).clamp(0, 1)[..., None]
    s.lay(torch.ones_like(f), torch.lerp(torch.lerp(low, torch.tensor(c["sea"], device=DEV), (step * 2).clamp(0, 1)), torch.tensor(c["leaf"], device=DEV), (step * 2 - 1).clamp(0, 1)))
    s.lay(s.levels(f, w), c["line"])
    s.lay(s.levels(f / 5, w * 2.6), c["accent"])
    dash = (torch.sin((s.x + s.y) * 2.2) > -0.2).float()
    s.lay(s.levels(f + 0.5, w * 0.7) * dash, mix(c["line"], c["ground"], 0.35))


def flow(s, c, g):
    """Paint dragged round and round."""
    x, y = s.x, s.y
    f = 0.35 * y + 6 * s.noise(x / 60, y / 60, 2)
    for _ in range(9 + round(8 * g["dense"])):
        a, b = s.rng.random() * WIDE, 45 + s.rng.random() * 85
        d = (x - a) ** 2 + (y - b) ** 2
        size = (7 + 12 * s.rng.random()) * (0.7 + 0.8 * g["scale"])
        f = f + s.rng.choice([-1, 1]) * size * 1.1 * torch.exp(-d / (2 * size * size))
    f = f * 0.55
    ramp = [torch.tensor(c[k], device=DEV) for k in ("dark", "sea", "leaf", "fill", "accent", "sea")]
    q = (f + 0.25 * s.noise(x / 5, y / 5, 2)) % len(ramp)
    i = q.floor().long().clamp(0, len(ramp) - 1)
    table = torch.stack(ramp)
    paint = torch.lerp(table[i], table[(i + 1) % len(ramp)], (((q - i) - 0.55) / 0.45).clamp(0, 1)[..., None])
    s.lay(torch.ones_like(f), paint)
    hair = s.noise(f * 9, (x + y) / 40, 2)
    s.lay((hair * 1.8).clamp(0, 1) * 0.55, c["line"])
    s.lay((-hair * 1.8).clamp(0, 1) * 0.5, c["dark"])
    s.lay(s.levels(f, width(g) * 1.2) * 0.9, c["line"])


def surf(s, c, g):
    """Rows of rolling curls, as on old prints of the sea."""
    w, r = width(g), 4.5 + 5 * g["scale"]
    top = 50 + 45 * g["rise"]
    y, row, bands = top, 0, ["sea", "dark", "leaf", "sea", "accent", "dark"]
    while y < HIGH + r:
        s_, row = 0.85 + 0.3 * s.rng.random(), row + 1
        for x in np.arange(-r + s.rng.random() * r, WIDE + r, r * 1.35):
            rise = 5 * math.sin(x / 17 + y / 9) + 3 * math.sin(x / 7.3)
            curl(s, x, y + rise, r * s_ * (0.75 + 0.5 * s.rng.random()), c, w, s.rng.choice([-1, 1]), bands[(row + round(1.2 * math.sin(x / 25))) % len(bands)])
        y += r * 0.95
    for _ in range(round(120 * g["dense"])):
        star(s, s.rng.random() * WIDE, top - 6 - 30 * s.rng.random() ** 2, 0.5 + 0.9 * s.rng.random(), c, w)


def graven(s, c, g):
    """An engraving: lines that swell where it is dark, over hills under a rolling sky."""
    long, pitch = 26 + 22 * g["scale"], 0.5 + 0.45 * g["fine"]

    def cut(form, tone, slant):
        f = (s.y + s.x * slant + form) / pitch
        g_ = torch.gradient(f)
        thick = ((g_[0] ** 2 + g_[1] ** 2).sqrt() * s.res).clamp(min=0.3 / pitch, max=4 / pitch)
        return s.fill(((f - f.round()).abs() - 0.5 * tone.clamp(0.05, 0.93)) / thick)

    roll = s.noise(s.x / long + 2 * s.noise(s.x / 50, s.y / 40), s.y / long * 1.7, 2)
    s.lay(cut(16 * roll, 0.45 + 0.75 * roll, 0.0), c["line"])
    top, n = 58 + 30 * g["rise"], 4 + round(3 * g["dense"])
    for k in range(n):
        crest = top + (120 - top) * k / n - 15 * (0.5 + s.noise(s.x / long * 1.3 + 9 * k, s.x * 0 + 5.5 * k, 3))
        land = s.noise(s.x / 15 + 7 * k, s.y / 26, 3)
        inside, down = s.fill(crest - s.y), ((s.y - crest) / 22).clamp(0, 1)
        s.lay(inside, c["ground"] if k % 2 else mix(c["ground"], c["sea"], 0.5))
        shade = 0.72 - 0.75 * down + 0.9 * torch.gradient(land)[1] * s.res * 6
        s.lay(cut(11 * land + s.x * 0, shade, 0.5 if k % 2 else -0.4) * inside, c["line"])
        s.lay(cut(-9 * land, (shade - 0.45) * 0.9, -1.1 if k % 2 else 1.0) * inside * (shade > 0.5), c["line"])
        s.lay(s.line(s.even(crest - s.y), 0.35), c["line"])


def sky(s, c, g):
    """Clouds over rocks, from dusk above to light below."""
    x, y = s.x, s.y
    deep = ((y - 20) / 95).clamp(0, 1)[..., None]
    s.lay(torch.ones_like(x), torch.lerp(torch.tensor(c["dark"], device=DEV), torch.tensor(c["accent"], device=DEV), deep**1.6))
    for _ in range(round(60 + 160 * g["dense"])):
        star(s, s.rng.random() * WIDE, s.rng.random() ** 1.5 * 80, 0.25 + 0.8 * s.rng.random() ** 3, c, 0.1)
    long = 20 + 20 * g["scale"]
    bank = (y - (60 + 30 * g["rise"])) / 45

    def cloud(dx, dy):
        warp = s.noise(x / long + 3, y / long * 1.5, 2) * 0.35
        return s.noise((x + dx) / long + warp, (y + dy) / long * 1.6 + warp, 6)

    thick = cloud(0, 0) + bank
    lit = ((thick - cloud(-2.5, -3) - bank) * 1.7 + 0.55).clamp(0, 1)[..., None]
    s.lay((thick * 3.2).clamp(0, 1), torch.lerp(torch.tensor(c["sea"], device=DEV), torch.tensor(mix(c["fill"], [1.0, 1.0, 1.0], 0.5), device=DEV), lit))
    for k in range(3):
        for a in np.linspace(-10, WIDE + 10, 9 + 2 * k) + s.rng.normal(size=9 + 2 * k) * 6:
            high = (44 - 9 * k) * (0.65 + 0.6 * s.rng.random())
            peak(s, a, 128 - high * (1 - 0.0 * k) + 2 * k, high + 8, c, width(g) * (1 + 0.3 * k), 0.45 - 0.2 * k)


def peak(s, x, y, high, c, w, haze=0.0):
    """A mountain in light and shadow, with snow coming down its gullies."""
    got = s.near(x, y + high / 2, high * 1.05)
    if not got:
        return
    at, u, v = got
    v = v + high / 2  # from the summit down
    jag = s.noise(u / 7 + x, v / 7 + y, 4)
    q = u / (v.clamp(min=0.05) * 0.95 + 0.3) + jag * 0.22
    edge = s.even(torch.maximum(q.abs() - 1, -v / 3))
    inside = s.fill(edge)
    spine_ = q + 0.5 * s.noise(v / (high * 0.16) + x * 3, v * 0 + y) * (v / high + 0.3)
    gully = s.noise(q * 5.5 + x * 7, v / (high * 0.42) + y, 3)
    snow = gully + 0.55 - 1.15 * v / high
    rock, shade, light = mix(c["dark"], c["sea"], 0.5 + haze), mix(c["dark"], c["sea"], haze), mix(c["fill"], c["sea"], haze * 0.6)
    s.lay(inside, rock, at)
    s.lay(inside * s.fill(-s.even(spine_)), shade, at)
    s.lay(inside * s.fill(-s.even(snow + 0.3 * (spine_ < 0) - 0.12)), light, at)
    s.lay(inside * s.fill(-s.even(spine_)) * s.fill(-s.even(snow + 0.18)), mix(light, shade, 0.45), at)
    s.lay(s.line(edge, w), c["line"], at)


def quilt(s, c, g):
    """Scraps of cloth pieced together, with the seams showing."""
    w, p = width(g), 7 + 8 * g["scale"]
    y, row = -5.0, 0
    while y < HIGH:
        high = p * (0.7 + 0.6 * s.rng.random())
        x = -p * s.rng.random()
        while x < WIDE:
            wide = p * (0.7 + 1.1 * s.rng.random())
            scrap(s, x, y, wide, high, c, w)
            x += wide
        y += high
        row += 1


def scrap(s, x, y, wide, high, c, w):
    got = s.near(x + wide / 2, y + high / 2, max(wide, high) / 2)
    if not got:
        return
    at, u, v = got
    edge = torch.maximum(u.abs() - wide / 2, v.abs() - high / 2)
    inside = s.fill(edge)
    names = ["ground", "sea", "dark", "leaf", "fill", "accent", "sea", "dark"]
    k = s.rng.integers(len(names))
    base, pale = c[names[k]], names[k] == "fill"
    s.lay(inside * 1.0, base, at)
    thread = c["dark"] if pale else c["line"]
    kind = s.rng.integers(len(PATTERNS) + 3)
    if kind < len(PATTERNS):
        s.lay(PATTERNS[kind](s, u + 50, v + 50, 2.2 + 2.6 * s.rng.random(), w) * inside, thread, at)
    elif kind == len(PATTERNS):
        blossom(s, x + wide / 2, y + high / 2, min(wide, high) * 0.4, c, w)
    elif kind == len(PATTERNS) + 1:
        curl(s, x + wide / 2, y + high / 2, min(wide, high) * 0.4, c, w)
    s.lay(s.fill(edge) * (1 - s.fill(edge + 0.5)) * 0.35, c["dark"], at)
    # Whip stitches over the seam.
    along = torch.where(u.abs() - wide / 2 > v.abs() - high / 2, v, u)
    s.lay(s.line(edge + 0.55, 0.16) * ((along / 0.9) % 1.0 < 0.6), c["line"], at)


WORLDS = [ranges, heights, flow, surf, graven, sky, quilt]

# ---- Heroes: what the front or the back is about, in the middle of a sheet and `size` cm across.


def garden(s, x, y, size, c, w):
    r = size * 0.27
    side = s.rng.choice([-1, 1])
    beds = (
        [(-0.22, 0.2, 0.9), (0.27, 0.05, 0.8), (-0.05, -0.24, 1.0)],
        [(-0.3, 0.3, 0.55), (0.31, -0.27, 0.6), (0.0, 0.0, 1.45)],
        [(0.36, -0.42, 0.6), (-0.34, 0.4, 0.7), (0.2, -0.14, 0.85), (-0.12, 0.16, 1.05)],
    )
    spots = [(side * px, py, big) for px, py, big in beds[s.rng.integers(len(beds))]]
    for px, py, big in spots:
        for _ in range(6):
            leaf(s, x + px * size, y + py * size, size * (0.32 + 0.14 * s.rng.random()), s.rng.random() * TAU, c, w)
    for px, py, big in spots:
        peony(s, x + px * size, y + py * size, r * big, c, w)
    for _ in range(9):
        a, d = s.rng.random() * TAU, size * (0.38 + 0.12 * s.rng.random())
        blossom(s, x + math.cos(a) * d, y + math.sin(a) * d, size * 0.035 * (1 + s.rng.random()), c, w)


def pond(s, x, y, size, c, w):
    for k in range(3):
        a = s.rng.random() * TAU
        blossom(s, x + math.cos(a) * size * 0.42, y + math.sin(a) * size * 0.42, size * 0.06, c, w)
    turn = 0.9 * (s.rng.random() - 0.5)
    if s.rng.random() < 0.5:  # one great carp leaping from the spray
        for k in range(12):
            curl(s, x + (k / 11 - 0.5) * size, y + size * (0.42 + 0.05 * math.sin(k * 2.3)), size * (0.06 + 0.05 * s.rng.random()), c, w, s.rng.choice([-1, 1]))
        a = math.pi / 2 + turn
        koi(s, x - math.cos(a) * size * 0.45, y - math.sin(a) * size * 0.45, size, a, c, w)
        return
    for k in range(2):
        a = turn + k * math.pi  # side by side, so that they swim up and down the body
        koi(s, x + math.cos(a) * size * 0.17, y + math.sin(a) * size * 0.17 - math.cos(a) * size * 0.3, size * 0.72, a + math.pi / 2, c, w)
    for k in range(7):
        a, d = s.rng.random() * TAU, size * (0.4 + 0.12 * s.rng.random())
        blossom(s, x + math.cos(a) * d, y + math.sin(a) * d, size * 0.03 * (1 + s.rng.random()), c, w)


def serpent(s, x, y, size, c, w):
    side = s.rng.choice([-1, 1])
    for px, py in ((-0.3, 0.32), (0.32, -0.1), (-0.28, -0.3)):
        for _ in range(4):
            leaf(s, x + px * size * side, y + py * size, size * 0.3, s.rng.random() * TAU, c, w)
        peony(s, x + px * size * side, y + py * size, size * 0.17, c, w)
    way = [(0.52, 0.46), (0.2, 0.5), (-0.16, 0.38), (-0.3, 0.1), (-0.02, -0.02), (0.26, 0.12), (0.4, -0.12), (0.18, -0.34), (-0.1, -0.3), (-0.2, -0.46)]
    way = [(x + side * a * size + s.rng.normal() * size * 0.02, y + b * size + s.rng.normal() * size * 0.02) for a, b in way]
    snake(s, way, size * 0.105, c, w)


def night(s, x, y, size, c, w):
    moth(s, x, y, size * 0.46, c, w)
    for k in range(7):
        a = math.pi * (1.12 + 0.76 * k / 6)
        disc(s, x + math.cos(a) * size * 0.5, y + math.sin(a) * size * 0.43, size * (0.04 - 0.006 * abs(k - 3)), c, w * 0.7, False)
    for _ in range(12):
        star(s, x + s.rng.normal() * size * 0.35, y + s.rng.normal() * size * 0.35, size * 0.02 * (1 + s.rng.random()), c, w)


def moon(s, x, y, size, c, w):
    disc(s, x, y - size * 0.04, size * 0.36, c, w, False)
    for k in range(9):
        a = math.pi * (0.05 + 0.9 * k / 8)
        curl(s, x + math.cos(a) * size * 0.38, y + math.sin(a) * size * 0.32, size * (0.07 + 0.05 * s.rng.random()), c, w, s.rng.choice([-1, 1]))
    side = s.rng.choice([-1, 1])
    bough(s, x + side * size * 0.55, y + size * 0.15, size * 0.85, math.pi * (1.1 if side > 0 else -0.1), c, w)


def sun(s, x, y, size, c, w):
    disc(s, x, y, size * 0.2, c, w, True)
    for k in range(11):
        curl(s, x + (k / 10 - 0.5) * size * 0.95, y + size * (0.34 + 0.05 * math.sin(k * 2.1)), size * (0.06 + 0.05 * s.rng.random()), c, w, s.rng.choice([-1, 1]))


def branches(s, x, y, size, c, w):
    side = s.rng.choice([-1, 1])
    bough(s, x + side * size * 0.6, y + size * 0.35, size * 1.0, math.pi * (1.17 if side > 0 else -0.17), c, w * 0.9)
    bough(s, x + side * size * 0.6, y - size * 0.1, size * 0.7, math.pi * (1.05 if side > 0 else -0.05), c, w * 0.9)


HEROES = [None, garden, pond, serpent, night, moon, sun, branches]


# ---- Patches: scraps of other cloth with a picture on them, stitched on by hand.


def patch(wide, high, res, c, rng):
    """The cloth, and the stitches that hold it, as two films."""
    s = Sheet(wide + 1.6, high + 1.6, res, rng)
    x, y, w = (wide + 1.6) / 2, (high + 1.6) / 2, 0.09
    edge = torch.maximum((s.x - x).abs() - wide / 2, (s.y - y).abs() - high / 2) + 0.13 * s.noise(s.x * 2.3, s.y * 2.3, 2)
    base = c[rng.choice(["ground", "sea", "fill", "accent", "leaf", "dark"])]
    pale = sum(base) > 1.7
    kind, size = rng.random(), min(wide, high)
    if kind < 0.45:  # a piece cut out of a whole other picture
        far = Sheet(WIDE, HIGH, res * wide / 62, rng, c["ground"])
        rng.choice(WORLDS[:6])(far, c, {k: rng.random() for k in ("scale", "dense")} | {"rise": 0.2, "fine": 1.0})
        a, b = round((20 + 90 * rng.random()) * far.res), round(60 * far.res)
        n, m = s.x.shape
        a, b = min(a, far.x.shape[1] - m), min(b, far.x.shape[0] - n)
        s.dots[..., :3], s.dots[..., 3] = far.dots[b : b + n, a : a + m, :3], 1.0
    else:
        s.lay(torch.ones_like(s.x), base)
        ink_ = c | {"line": c["dark"] if pale else [0.97, 0.95, 0.9]}
        s.lay(PATTERNS[rng.integers(len(PATTERNS))](s, s.x + 60, s.y + 60, 1.4 + 1.8 * rng.random(), w * 0.8), ink_["line"])
        if kind < 0.8:
            single = (lambda: peony(s, x, y, size * 0.42, ink_, w), lambda: moth(s, x, y, size * 0.42, ink_, w), lambda: koi(s, x - size * 0.3, y + size * 0.2, size * 0.8, -0.5, ink_, w),
                      lambda: disc(s, x, y, size * (0.2 if rays else 0.38), ink_, w, rays), lambda: blossom(s, x, y, size * 0.4, ink_, w))
            rays = rng.random() < 0.5
            single[rng.integers(len(single))]()
    knit = 0.94 + 0.06 * torch.sin(s.x * TAU / 0.16) * torch.sin(s.y * TAU / 0.16) if res > 14 else 1.0
    s.dots[..., :3] *= (knit[..., None] if torch.is_tensor(knit) else 1.0)
    s.dots[..., 3] *= s.fill(edge)
    thread = Sheet(wide + 1.6, high + 1.6, res, rng)
    flat = torch.maximum((s.x - x).abs() - wide / 2, (s.y - y).abs() - high / 2)
    along = torch.where((s.x - x).abs() - wide / 2 > (s.y - y).abs() - high / 2, s.y, s.x)
    colour = c["accent"] if rng.random() < 0.6 else c["fill"]
    if rng.random() < 0.5:  # whipped over the edge, or a running stitch inside it
        thread.lay(s.fill(((along + 0.35 * flat) / 0.55 % 1.0 - 0.5).abs() * 0.55 - 0.13) * (flat.abs() < 0.42), colour)
    else:
        thread.lay(s.line(flat + 0.55, 0.22) * ((along / 0.8) % 1.0 < 0.62), colour)
    return s.rgb(), thread.rgb()


# ---- A whole hoodie.

CHOICES = {"world": len(WORLDS) + 1, "front": len(HEROES), "back": len(HEROES), "tone": 3, "harmony": 4, "cut": 3, "patches": 4, "stitched": 2}
AMOUNTS = ("rise", "scale", "fine", "dense", "hue", "strong", "big")
def spots(kind, area, room, hero, rng):
    """Where patches go: a few in a corner, or a row across, or a whole panel. A row or a panel never covers a picture. They
    stay inside what can be printed there: 30.5 cm across on the body and 7.6 on a sleeve."""
    if "sleeve" in area:
        many = (0, 1, 4, 2)[kind]
        for k in range(many):
            high = 5 + 1.4 * rng.random()
            yield 0.3 * rng.normal(), (room - 9) * ((k + 0.6 * rng.random()) / many if kind < 2 else k / 4), 5.3, high, 3 * rng.normal()
    elif kind == 1 and hero:
        side = rng.choice([-1, 1])
        for x, up in ((9.2, 16), (5.2, 10), (10, 9)):
            yield side * (x - rng.random()), room - up, 6 + 1.2 * rng.random(), 6 + 1.2 * rng.random(), 6 * rng.normal()
    elif kind == 1:
        for x, y in ((8.2, 1.0), (5.5, 7.5), (9.6, 9.5)):
            yield x - rng.random(), y, 6 + 1.5 * rng.random(), 6 + 1.5 * rng.random(), 6 * rng.normal()
    elif kind == 2 and not hero:
        x = -14.2
        while x < 9:
            wide, high = 5 + 3 * rng.random(), 6 + 2 * rng.random()
            yield min(x + wide / 2, 13.6 - wide / 2), room - high - 2.4 + rng.random(), wide, high, 2.5 * rng.normal()
            x += wide + 0.2
    elif kind == 3 and not hero:
        rows = int((room - 1) // 9)
        for k in rng.permutation(rows * 3):
            wide, high = 8.2 + 1.2 * rng.random(), 8.2 + 1.2 * rng.random()
            yield (k % 3 - 1) * 9.4, k // 3 * 8.8, wide, high, 2.5 * rng.normal()


def hoodie(g, seed, res, form=None):
    """What to cut and print. The same seed gives the same drawing at any size. `form` is what becomes of each film."""
    form = form or picture
    rng = np.random.default_rng(seed)
    c = colours(g["tone"], g["harmony"], g["hue"], g["strong"])
    w = width(g) * 1.15
    other = colours((g["tone"] + 1) % 3, g["harmony"], g["hue"] + 0.45, 0.8)  # scraps of something else, so that they stand out
    base = Sheet(WIDE, HIGH, res, rng, c["ground"])
    if g["world"] < len(WORLDS):
        WORLDS[g["world"]](base, c, g)
    rooms = {"Front": 27, "Back": 24 if g["cut"] == 1 else 38, "Left sleeve": 34, "Right sleeve": 34}
    prints, kept = [], {"Front": g["front"] and not (g["patches"] > 1 and g["back"]), "Back": g["back"]}
    for area, name in (("Front", "front"), ("Back", "back")):
        s = Sheet(1, 1, res, rng)
        s.wide, s.high, s.x, s.y = WIDE, HIGH, base.x, base.y
        # The back is the front seen in a mirror, so that they meet at the side seams.
        s.dots = base.dots.clone() if name == "front" else base.dots.flip(1)
        hero, size = HEROES[g[name] if kept[area] else 0], 50 + 30 * g["big"]
        sewn = g["stitched"] and hero in (garden, pond, serpent, night)  # the others run off any hoop
        if hero and not sewn:
            film = Sheet(1, 1, res, rng)
            film.wide, film.high, film.x, film.y = WIDE, HIGH, base.x, base.y
            film.dots = torch.zeros_like(base.dots)
            hero(film, 100, 84 if name == "front" else 82, size, c, w)
            put(s, film, c["ground"], 0.7)
        prints.append({"svg": form(s.rgb()), "area": area, "method": "allover"})
        if sewn:
            wide, high = 30, rooms[area]
            film = Sheet(wide, high, res * 1.6, rng)
            hero(film, wide / 2, high / 2, min(wide, high) * 0.92, c, w * 0.8)
            prints.append({"svg": form(film.rgb()), "area": area, "x": 0, "y": 0, "width": wide, "method": "embroidery"})
    for area in rooms:
        for x, y, wide, high, turn in spots(g["patches"], area, rooms[area], bool(kept.get(area)), rng):
            for film, method in zip(patch(wide, high, res * 1.8, other if rng.random() < 0.6 else c, rng), ("dtf", "embroidery")):
                prints.append({"svg": form(film), "area": area, "x": x, "y": y, "width": wide + 1.6, "angle": turn, "method": method})
    return {"cut": int(g["cut"]), "color": [round(v * 255) for v in c["ground"]], "prints": prints}


def put(s, film, colour, gap):
    """One film over another, with a gap round it so that it stands out from whatever is behind."""
    over, k = film.dots[..., 3], max(round(gap * s.res), 1) * 2 + 1
    wide = over[None, None]
    for across in ((k, 1), (1, k)):  # one way and then the other, or it takes minutes at the size of a print
        wide = torch.nn.functional.max_pool2d(wide, across, 1, (across[0] // 2, across[1] // 2))
    wide = wide[0, 0]
    s.lay(wide, colour)
    s.lay(over, film.dots[..., :3])


def chance(rng):
    return {k: int(rng.integers(n)) for k, n in CHOICES.items()} | {k: float(rng.random()) for k in AMOUNTS}


def picture(rgba):
    """As an SVG that holds the dots, which is what the app takes."""
    out = io.BytesIO()
    Image.fromarray(rgba).save(out, "PNG", compress_level=1)
    h, w = rgba.shape[:2]
    data = base64.b64encode(out.getvalue()).decode()
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><image width="{w}" height="{h}" href="data:image/png;base64,{data}"/></svg>'


if __name__ == "__main__":  # a quick check: everything can be drawn, says the same twice, and leaves no holes
    for k in range(24):
        g = chance(np.random.default_rng(k)) | {"world": k % (len(WORLDS) + 1), "front": k % len(HEROES), "patches": 3 - k % 4}
        a, b = hoodie(g, k, 2), hoodie(g, k, 2)
        assert a == b, "the same seed gave another drawing"
        if k % 6 == 0:
            small, large = (hoodie(g, k, res, lambda film: film)["prints"] for res in (3, 9))
            # Every place and angle is chance, so they only agree if nothing before them went another way.
            assert [p | {"svg": 0} for p in small] == [p | {"svg": 0} for p in large], "drawn larger, it is another design"
            for p, q in zip(small[:1], large):
                n, m = p["svg"].shape[:2]
                q = np.asarray(Image.fromarray(q["svg"]).resize((m, n), Image.BOX)).astype(float)
                off = np.abs(p["svg"] - q).mean() / 255
                assert off < 0.08, f"it looks different when it is drawn larger: {off:.2f}"
    for draw in WORLDS:
        s = Sheet(WIDE, HIGH, 2, np.random.default_rng(1), [0.1, 0.2, 0.3])
        draw(s, colours(0, 1, 0.3, 0.5), {"rise": 0.4, "scale": 0.4, "fine": 0.4, "dense": 0.4})
        assert s.dots.isfinite().all() and (s.dots[..., 3] == 1).all() and s.dots[..., :3].std() > 0.03, draw
    print("fine")
