"""Teach Platen to foresee what a design will look like to the eye, without drawing it or looking at it.

python foresee.py look  --model EYE --work DIR                 draws thousands of designs and looks at each: some 10 minutes
python foresee.py learn --model EYE --work DIR --pictures DIR  learns to tell from the decisions alone, and writes it down

The pictures are any 100 or so, of clothes (named `worn-…`) and of other things (`art-…`). Only what they look like on
average is kept: a taste is what is different about somebody's pictures, not what they have in common with everybody's.

Which of hundreds of designs somebody would like best is asked every time they press a button, so it has to take no time. The
slow part, drawing and looking, is done here once and for everybody. `src/taste.rs` has the other half.
"""

import argparse
import zlib
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from PIL import Image
from torch import nn

from design import ASKED, HOME, Designer, Studio
from shrink import packed
from taste import SIDE, Eye, grey, middle, picture

LOT = 128
SEEN = 4  # the whole front and back, and their middles where the print is
HIDDEN = 192
KEPT = 64  # directions in which designs differ most
WIDE = 768
# How the eye tells what somebody meant to show it. `WORDS` in `src/taste.rs` has how many there are of each.
CLOTHES = [
    "a photo of a hoodie",
    "a person wearing a jacket",
    "a t-shirt with a print on it",
    "a sweatshirt on a hanger",
    "an embroidered shirt",
    "a pair of trousers",
    "a close-up of printed fabric on a garment",
]
ART = [
    "an illustration",
    "a painting",
    "a poster",
    "a drawing of flowers",
    "a pattern",
    "a photo of the sky",
    "a photo of a flower",
    "a digital artwork",
    "a sculpture",
    "a photo of a landscape",
]
NEITHER = [
    "a screenshot of a website with text",
    "a screenshot of an app with buttons",
    "a dark page with lines of text",
    "a list of names with profile pictures",
    "a blank grey rectangle",
    "a computer screen",
    "an advertisement for software",
    "a pair of shoes",
    "sneakers",
    "a handbag",
    "a kitchen",
    "an empty room",
    "a subway train",
]


def look(a):
    work, eye, studio = Path(a.work), Eye(a.model), Studio()
    work.mkdir(parents=True, exist_ok=True)
    designer = Designer(studio.sizes)
    learned = torch.from_numpy(np.fromfile(HOME / "assets/designer.bin", "<f4").copy())
    nn.utils.vector_to_parameters(learned, designer.parameters())
    for lot in range(a.lots):
        if (to := work / f"{lot:03}.npz").exists():
            continue
        torch.manual_seed(lot)
        asked = torch.stack([torch.randint(studio.sizes[k], (LOT,)) for k in range(ASKED)], 1)
        # Mostly what the app would think of, and some it would not, to know the difference.
        plans = designer.decide(asked, 1.0 if lot % 5 == 4 else 0.15).numpy()
        shots = studio(plans, 10**8 + lot * LOT + np.arange(LOT))
        flat = shots.reshape(-1, 448, 448, 3)
        small = np.stack([np.asarray(Image.fromarray(s).resize((SIDE, SIDE), Image.LANCZOS)) for s in flat])
        seen = torch.cat([eye.see(grey(small)), eye.see(grey(flat[:, 132:356, 112:336]))])
        np.savez(to, plans=plans, seen=seen.cpu().view(2, LOT, 2, WIDE).permute(1, 0, 2, 3).reshape(LOT, SEEN, WIDE).half().numpy())
        print(lot, flush=True)


def learn(a):
    lots = [np.load(f) for f in sorted(Path(a.work).glob("*.npz"))]
    plans = torch.from_numpy(np.concatenate([l["plans"] for l in lots])).long()
    seen = torch.from_numpy(np.concatenate([l["seen"] for l in lots])).float()
    sizes = Studio().sizes
    n, held = len(plans), torch.arange(len(plans)) % 8 == 7
    # Away from what designs usually look like, as the judge has it, and in the directions that tell them apart.
    away = seen.view(n, 2, 2, WIDE)
    away = F.normalize(away - away[~held].mean((0, 2), keepdim=True), dim=-1)
    axes = torch.stack([torch.linalg.svd(away[~held, k].reshape(-1, WIDE), full_matrices=False).Vh[:KEPT] for k in range(2)])
    right = torch.einsum("nksw,kdw->nskd", away, axes)
    starts = np.cumsum([0, *sizes])
    x = torch.cat([F.one_hot(plans[:, i], k) for i, k in enumerate(sizes)], 1).float()
    torch.manual_seed(1)
    net = nn.Sequential(nn.Linear(int(starts[-1]), HIDDEN), nn.SiLU(), nn.Linear(HIDDEN, HIDDEN), nn.SiLU(), nn.Linear(HIDDEN, SEEN * KEPT))
    opt = torch.optim.AdamW(net.parameters(), 2e-3, weight_decay=0.03)
    turns = 4000
    plan = torch.optim.lr_scheduler.CosineAnnealingLR(opt, turns)
    mine = torch.nonzero(~held)[:, 0]
    for turn in range(turns):
        pick = mine[torch.randint(len(mine), (256,))]
        loss = F.mse_loss(net(x[pick]), right[pick].reshape(256, -1))
        opt.zero_grad(), loss.backward(), opt.step(), plan.step()
    out = bytearray()

    def keep(v, size):
        data, now = packed(v, size)
        out.extend(data)
        return now.reshape(v.shape)

    for l in net[::2]:
        l.weight.data, l.bias.data = keep(l.weight, 1), keep(l.bias, 2)
    axes = torch.stack([keep(v, 1) for v in axes])
    eye = Eye(a.model)
    kinds = {k: [Image.open(f).convert("RGB") for f in sorted(Path(a.pictures).glob(f"{k}-*"))] for k in ("worn", "art")}
    groups = [kinds["worn"], [middle(p) for p in kinds["worn"]], kinds["art"]]
    keep(torch.stack([eye.see(grey(np.stack([picture(p) for p in g]))).mean(0) for g in groups]), 2)
    keep(eye.read(CLOTHES + ART + NEITHER), 1)
    (HOME / "assets/foresight.bin").write_bytes(zlib.compress(bytes(out), 9))

    # What Platen will make of it, in the directions as they were rounded.
    right = torch.einsum("nksw,kdw->nskd", away, axes)[held]
    with torch.no_grad():
        got = net(x[held]).view(-1, 2, 2, KEPT)
    print(f"{n} designs; the directions kept hold {right.square().sum(-1).mean():.1%} of what tells them apart")
    print(f"foreseen of that, on designs held back: {1 - (got - right).square().sum() / right.square().sum():.1%}")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("do", choices=["look", "learn"])
    p.add_argument("--model", required=True)
    p.add_argument("--work", required=True)
    p.add_argument("--pictures")
    p.add_argument("--lots", type=int, default=32)
    a = p.parse_args()
    {"look": look, "learn": learn}[a.do](a)
