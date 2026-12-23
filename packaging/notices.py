"""Prints the licences of everything built into Platen, which their terms ask to travel with it."""

import json
import pathlib
import subprocess
import sys

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"]))
texts = {}
print("Platen is built with these projects. Thank you.\n")
for p in meta["packages"]:
    if p["name"] == "platen":
        continue
    print(f"{p['name']} {p['version']}, {p['license']}, {p['repository'] or 'https://crates.io/crates/' + p['name']}")
    root = pathlib.Path(p["manifest_path"]).parent
    for f in sorted([*root.iterdir(), *root.glob("assets/*")]):  # some carry fonts with terms of their own
        if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")):
            texts.setdefault(f.read_text("utf-8", "replace").strip(), []).append(p["name"])
font = pathlib.Path("assets/fonts/OFL.txt").read_text("utf-8")
eye = pathlib.Path("assets/eye-1.txt").read_text("utf-8") + "\n" + pathlib.Path("LICENSE-APACHE").read_text("utf-8")
for text, names in [(font, ["Barlow, the typeface"]), (eye, ["Marqo-FashionSigLIP, what Platen looks at pictures with"]), *texts.items()]:
    print(f"\n{'=' * 80}\n{', '.join(dict.fromkeys(names))}\n{'=' * 80}\n\n{text}")
