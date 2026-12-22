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


def picture(path):
    """A picture file as it would look on white, square, without stretching it."""
    img = Image.open(path).convert("RGBA")
    page = Image.new("RGBA", (max(img.size),) * 2, "white")
    page.alpha_composite(img, tuple((page.width - s) // 2 for s in img.size))
    return np.asarray(page.convert("RGB").resize((SIDE, SIDE), Image.BICUBIC))


if __name__ == "__main__":  # python taste.py FOLDER_OF_THE_MODEL: a quick check that it can see and read
    import sys

    eye = Eye(sys.argv[1])
    red, blue = np.zeros((2, SIDE, SIDE, 3), "u1") + 255
    red[60:160, 60:160], blue[60:160, 60:160] = (200, 20, 30), (20, 40, 200)
    alike = eye.see(np.stack([red, blue])) @ eye.read(["a red square", "a blue square"]).T
    assert (alike.argmax(1).cpu() == torch.tensor([0, 1])).all(), alike
    print("fine")
