"""Pack the eye into a file small enough to fetch: 370 MB become 50, and it still sees the same.

python shrink.py --model EYE --pictures FOLDER --out eye.bin [--unseen FOLDER]

Every weight becomes a whole number of steps, and what is left has few enough kinds of numbers for zlib to halve it. Two
things keep it seeing well. The matrices it can least afford to blur get smaller steps. And rounding a weight changes the
ones after it to make up for that, going by what really passes through the matrix (GPTQ, Frantar 2022). `src/eye.rs` reads
the file. `--unseen` are other pictures, to see how well it did on something it was not made with.
"""

import argparse
import struct
import zlib
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from PIL import Image

from taste import DEV, Eye, grey, picture


def packed(v, size, step=None):
    """A matrix as whole steps, of one or two bytes each, the way `src/eye.rs` reads it. Also what it has become."""
    v = v.detach().cpu().double().reshape(-1, v.shape[-1])
    step = step or float(v.abs().max()) / (127 if size == 1 else 32767)
    q = (v / step).round()
    return struct.pack("<IIIf", size, *v.shape, step) + q.numpy().astype(f"<i{size}").tobytes(), (q * step).float()


def pictures(folder):
    files = [p for p in sorted(Path(folder).iterdir()) if p.suffix in (".png", ".jpg")]
    p = np.stack([picture(Image.open(f)) for f in files])
    return np.concatenate([p, grey(p)])


@torch.no_grad()
def see(m, x):
    return torch.cat([m(p.to(DEV).permute(0, 3, 1, 2).float() / 127.5 - 1) for p in torch.as_tensor(x).split(48)])


def matters(m, linear, x):
    """The step each matrix would get if all of them were to do the same harm for the room they save."""
    right, out = see(m, x), {}
    for n, l in linear.items():
        w = l.weight.data
        step = w.std() * 0.6
        l.weight.data = (w / step).round() * step
        harm = ((see(m, x) - right) ** 2).sum()
        l.weight.data = w
        out[n] = float((harm / step**2 / w.numel()) ** -0.5)
    middle = np.exp(np.mean(np.log(list(out.values()))))
    size = np.mean([l.weight.std().item() for l in linear.values()])
    return {n: v / middle * size for n, v in out.items()}


def goes_in(linear, m, x):
    """What passes through each matrix: how its numbers go together, and what they are on average."""
    seen = {n: [0, 0, 0] for n in linear}

    def watch(n):
        def hook(_, given, __):
            z = given[0].reshape(-1, given[0].shape[-1])
            for i, v in enumerate(((z.T @ z).cpu().double(), z.sum(0).cpu().double(), len(z))):
                seen[n][i] = seen[n][i] + v

        return hook

    hooks = [l.register_forward_hook(watch(n)) for n, l in linear.items()]
    see(m, x)
    for h in hooks:
        h.remove()
    return {n: (h, s / k) for n, (h, s, k) in seen.items()}


def rounded(w, h, step, block=128):
    """Column by column, the most used first, and what comes later makes up for it."""
    n = w.shape[1]
    order = h.diagonal().argsort(descending=True)
    w, h = w[:, order].clone(), h[order][:, order] + torch.eye(n, dtype=h.dtype) * h.diagonal().mean() * 0.01
    u = torch.linalg.cholesky(torch.cholesky_inverse(torch.linalg.cholesky(h)), upper=True)
    q = torch.zeros_like(w)
    for a in range(0, n, block):
        b = min(a + block, n)
        left = torch.zeros(len(w), b - a, dtype=w.dtype)
        for i in range(a, b):
            q[:, i] = (w[:, i] / step).round().clamp(-127, 127)
            left[:, i - a] = (w[:, i] - q[:, i] * step) / u[i, i]
            w[:, i:b] -= left[:, i - a, None] * u[i, i:b]
        w[:, b:] -= left @ u[a:b, b:]
    return q[:, order.argsort()]


def main(a):
    m = Eye(a.model).sight.float()
    x = pictures(a.pictures)
    linear = {n: l for n, l in m.named_modules() if isinstance(l, torch.nn.Linear)}
    tests = {"these": x[::5]} | ({"unseen": pictures(a.unseen)} if a.unseen else {})
    right = {k: see(m, v) for k, v in tests.items()}
    steps, passes = matters(m, linear, x[:: max(1, len(x) // 48)]), goes_in(linear, m, x)
    out = bytearray()

    def put(p, size, step=None):
        data, now = packed(p.data, size, step)
        p.data = now.reshape(p.shape).to(DEV)
        out.extend(data)

    def matrix(name):
        l = linear[name]
        w, step, (h, usual) = l.weight.data.cpu().double(), steps[name] * a.step, passes[name]
        l.weight.data = rounded(w, h, step) * step
        # What rounding does to its answers on average can simply be added back.
        l.bias.data += ((w - l.weight.data) @ usual).float().to(DEV)
        put(l.weight, 1, step), put(l.bias, 2)

    def norm(n):
        put(n.weight, 2), put(n.bias, 2)

    def dense(norm_, name):
        norm(norm_), matrix(f"{name}.mlp.fc1"), matrix(f"{name}.mlp.fc2")

    # The first matrix sees the picture itself, so it is left nearly as it is.
    first = m.patch_embed.proj
    shape, first.weight.data = first.weight.shape, first.weight.data.flatten(1)
    put(first.weight, 1), put(first.bias, 2), put(m.pos_embed, 2)
    first.weight.data = first.weight.data.reshape(shape)
    for i, b in enumerate(m.blocks):
        norm(b.norm1), matrix(f"blocks.{i}.attn.qkv"), matrix(f"blocks.{i}.attn.proj"), dense(b.norm2, f"blocks.{i}")
    p = m.attn_pool
    norm(m.norm), put(p.latent, 2), matrix("attn_pool.q"), matrix("attn_pool.kv"), matrix("attn_pool.proj"), dense(p.norm, "attn_pool")
    Path(a.out).write_bytes(zlib.compress(bytes(out), 9))
    print(f"{Path(a.out).stat().st_size / 1e6:.1f} MB")
    for k, v in tests.items():
        alike = F.cosine_similarity(see(m, v), right[k])
        print(f"  {k}: {alike.mean():.2%} the same, the worst of {len(v)} {alike.min():.2%}")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--model", required=True)
    p.add_argument("--pictures", required=True)
    p.add_argument("--unseen")
    p.add_argument("--out", required=True)
    p.add_argument("--step", type=float, default=0.34, help="larger is smaller, and blurs more")
    main(p.parse_args())
