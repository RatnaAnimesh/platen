"""An eye for clothes: what a picture looks like, in numbers that words and other pictures can be compared with.

The eye is Marqo-FashionSigLIP (huggingface.co/Marqo/marqo-fashionSigLIP, Apache 2.0), a small picture-and-words model
trained on fashion. It is used as it is. What is learned here is whose taste it should have.
"""

import re
from pathlib import Path

import numpy as np
import timm
import torch
import torch.nn.functional as F
from PIL import Image
from safetensors import safe_open
from tokenizers import Tokenizer
from torch import nn

DEV = "mps" if torch.backends.mps.is_available() else "cpu"
SIDE, WIDE, LONG = 224, 768, 64


class Block(nn.Module):
    def __init__(self):
        super().__init__()
        self.ln_1, self.ln_2 = nn.LayerNorm(WIDE, 1e-6), nn.LayerNorm(WIDE, 1e-6)
        self.attn = nn.MultiheadAttention(WIDE, 12, batch_first=True)
        self.mlp = nn.Sequential()
        self.mlp.c_fc, self.mlp.gelu, self.mlp.c_proj = nn.Linear(WIDE, 4 * WIDE), nn.GELU(), nn.Linear(4 * WIDE, WIDE)

    def forward(self, x):
        y = self.ln_1(x)
        x = x + self.attn(y, y, y, need_weights=False)[0]
        return x + self.mlp(self.ln_2(x))


class Words(nn.Module):
    """The half that reads, laid out as in OpenCLIP, whose names the weights go by."""

    def __init__(self):
        super().__init__()
        self.token_embedding = nn.Embedding(32000, WIDE)
        self.positional_embedding = nn.Parameter(torch.zeros(LONG, WIDE))
        self.transformer = nn.Module()
        self.transformer.resblocks = nn.Sequential(*[Block() for _ in range(12)])
        self.ln_final, self.text_projection = nn.LayerNorm(WIDE, 1e-6), nn.Linear(WIDE, WIDE)

    def forward(self, t):
        x = self.transformer.resblocks(self.token_embedding(t) + self.positional_embedding)
        return self.text_projection(self.ln_final(x)[:, -1])


class Eye:
    def __init__(self, folder):
        self.folder = Path(folder)
        self.sight = self.wake(timm.create_model("vit_base_patch16_siglip_224", pretrained=False, num_classes=0), "visual.trunk.")

    def wake(self, model, part):
        """Straight from the file to where it runs, in half precision: a laptop has better uses for its memory."""
        with safe_open(self.folder / "model.safetensors", "pt", device=DEV) as f:
            names = [k for k in f.keys() if k.startswith(f"model.{part}")]
            model.load_state_dict({k.removeprefix(f"model.{part}"): f.get_tensor(k).half() for k in names}, assign=True)
        return model.eval().requires_grad_(False)

    @torch.no_grad()
    def see(self, pictures):
        """Pictures as RGB bytes, n x height x width x 3."""
        x = torch.as_tensor(pictures).to(DEV).permute(0, 3, 1, 2).float() / 127.5 - 1
        if x.shape[-2:] != (SIDE, SIDE):
            x = F.interpolate(x, (SIDE, SIDE), mode="bicubic", antialias=True, align_corners=False).clamp(-1, 1)
        return torch.cat([F.normalize(self.sight(p.half()).float(), dim=1) for p in x.split(64)])

    @torch.no_grad()
    def read(self, texts):
        """What words look like. The half that reads is large and seldom needed, so it does not stay."""
        tokens = Tokenizer.from_file(str(self.folder / "tokenizer.json"))
        tokens.enable_truncation(LONG)
        tokens.enable_padding(length=LONG, pad_id=1, pad_token="</s>")
        plain = [" ".join(re.sub(r"[^\w\s]", "", t.lower()).split()) for t in texts]
        t = torch.tensor([e.ids for e in tokens.encode_batch(plain)], device=DEV)
        with torch.device("meta"):
            words = Words()
        return F.normalize(self.wake(words, "text.")(t).float(), dim=1)


def picture(img):
    """As it would look on white, square, without stretching it."""
    img = img.convert("RGBA")
    page = Image.new("RGBA", (max(img.size),) * 2, "white")
    page.alpha_composite(img, tuple((page.width - s) // 2 for s in img.size))
    return np.asarray(page.convert("RGB").resize((SIDE, SIDE), Image.BICUBIC))


def grey(pictures):
    """Without colour, and all as light and as dark as each other."""
    g = pictures.astype("f4") @ np.array([0.299, 0.587, 0.114], "f4")
    lo, hi = (np.percentile(g, q, axis=(1, 2), keepdims=True) for q in (2, 98))
    return np.repeat((((g - lo) / (hi - lo + 1e-3)).clip(0, 1) * 255)[..., None], 3, -1).astype("u1")


def middle(im):
    """The part of a photo of clothes where the print is."""
    k = min(im.size) * 0.31
    x, y = im.width / 2, im.height * 0.52
    return im.crop((int(x - k), int(y - k), int(x + k), int(y + k)))


def across_a_room(shots):
    """How far the art is from the colour of its cloth when a hoodie is too far away to see lines, on the side with more of it.

    n × 2 × 448 × 448 × 3. Asking the eye does not work: it calls a faint drawing striking if it is a drawing.
    """
    n = len(shots)
    x = torch.as_tensor(shots.reshape(-1, 448, 448, 3)).permute(0, 3, 1, 2).float() / 255
    # The body alone, without arms or what is behind them. Light adds up, and the codes for it do not.
    x = F.avg_pool2d(x[:, :, 180:356, 168:288] ** 2.2, 8).flatten(2).transpose(1, 2)
    lms = x @ torch.tensor([[0.4122, 0.5363, 0.0515], [0.2119, 0.6807, 0.1074], [0.0883, 0.2817, 0.6300]]).T
    lab = lms ** (1 / 3) @ torch.tensor([[0.2105, 0.7936, -0.0041], [1.9780, -2.4286, 0.4506], [0.0259, 0.7828, -0.8087]]).T
    away = (lab - lab.median(1, keepdim=True).values).norm(dim=-1)
    # Enough is enough: past this it would only be louder.
    return away.quantile(0.9, dim=1).view(n, 2).amax(1).clamp(max=0.3)


class Taste:
    """How good a hoodie looks to someone who likes what is in a folder of pictures, and wants it to stand out without shouting.

    Five things count: that it is like the pictures, whatever its colours; that it stands out; that it is not over the top;
    that there is art on it; and that it looks good. The first is measured from the pictures, the second from the colours, and
    the others from what words mean to the eye.
    """

    WORDS = {
        "calm": [
            ("one strong picture in deep, solemn colours with plain cloth around it", "a loud, busy, garish, colourful hoodie"),
            ("a restrained, well judged print", "a cluttered, over the top print in bright clashing colours"),
        ],
        "art": [
            ("a beautiful work of art on a hoodie", "a plain blank hoodie"),
            ("a finely drawn illustration", "a hoodie with nothing on it"),
        ],
        "cool": [
            ("a cool streetwear hoodie by a famous designer", "an ugly hoodie"),
            ("good design", "bad design"),
            ("a clear, well composed print", "a messy, confusing print"),
        ],
    }

    def __init__(self, model, liked, others=None):
        """`liked` are photos of clothes, and pictures that are not of clothes if their names begin with "art".

        `others` are more photos of clothes. They only show what a photo looks like, not what is liked.
        """
        self.eye = Eye(model)
        mine, rest = (sorted(p for p in Path(d).iterdir() if p.suffix in (".png", ".jpg")) if d else [] for d in (liked, others))
        photos = [Image.open(p).convert("RGB") for p in mine + rest]
        art = torch.tensor([p.name.startswith("art") for p in mine + rest], device=DEV)
        is_liked = torch.arange(len(photos), device=DEV) < len(mine)
        self.liked = []
        for close in (False, True):
            shots = [middle(p) if close and not a else p for p, a in zip(photos, art)]
            v = self.look(grey(np.stack([picture(p) for p in shots])))
            # Each sort against its own kind, or all it would learn is which of them are photos of clothes.
            for sort in (art, ~art):
                v[sort] -= v[sort].mean(0)
            # What is not clothes says nothing about how a whole hoodie should look, only about what is on it.
            self.liked.append(F.normalize(v, dim=-1)[is_liked & (~art | close)])
        unit = lambda t: F.normalize(self.eye.read([t]).float(), dim=-1)[0]
        self.words = {k: sum(unit(a) - unit(b) for a, b in v) for k, v in self.WORDS.items()}
        self.usual = None

    def look(self, pictures):
        return torch.cat([self.eye.see(pictures[i : i + 64]).float() for i in range(0, len(pictures), 64)])

    def __call__(self, shots):
        """Of n hoodies from the front and the back (n × 2 × 448 × 448 × 3): the marks for each, and what they look like.

        The first lot it is shown sets what is usual. Marks say how far above that something is, in standard deviations.
        """
        n, flat = len(shots), shots.reshape(-1, 448, 448, 3)
        small = np.stack([np.asarray(Image.fromarray(a).resize((SIDE, SIDE), Image.LANCZOS)) for a in flat])
        seen = [self.look(grey(small)), self.look(grey(flat[:, 132:356, 112:336])), self.look(small)]
        if fresh := self.usual is None:
            self.usual = [v.mean(0) for v in seen]
        away = [F.normalize(v - m, dim=-1) for v, m in zip(seen, self.usual)]
        marks = {"taste": sum((v @ m.T).topk(3, 1).values.mean(1) for v, m in zip(away, self.liked))}
        for k, w in self.words.items():
            marks[k] = sum(F.normalize(v, dim=-1) @ w for v in seen)
        marks = {k: v.view(n, 2).mean(1).cpu() for k, v in marks.items()} | {"bold": across_a_room(shots)}
        if fresh:
            self.scale = {k: (v.mean(), v.std()) for k, v in marks.items()}
        marks = {k: (v - self.scale[k][0]) / self.scale[k][1] for k, v in marks.items()}
        return marks, F.normalize(torch.cat(away[:2], 1).view(n, -1), dim=-1).cpu()


if __name__ == "__main__":  # python taste.py FOLDER_OF_THE_MODEL: a quick check that it can see and read
    import sys

    eye = Eye(sys.argv[1])
    red, blue = np.zeros((2, SIDE, SIDE, 3), "u1") + 255
    red[60:160, 60:160], blue[60:160, 60:160] = (200, 20, 30), (20, 40, 200)
    alike = eye.see(np.stack([red, blue])) @ eye.read(["a red square", "a blue square"]).T
    assert (alike.argmax(1).cpu() == torch.tensor([0, 1])).all(), alike
    print("fine")
