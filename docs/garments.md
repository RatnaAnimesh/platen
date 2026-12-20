# Sewing garments

Platen’s Pattern tab does the core of what [CLO 3D](https://www.clo3d.com/en/clo/features) and its sibling Marvelous Designer are used for: change a flat pattern, sew
it, and see the garment on a body. [The guide](guide.md#sewing-a-garment) explains how to use it. This page says how it was made, what it
covers and what it does not.

## How it was made

In a clean room, the way ArtCraft makes its editors: from what a program is publicly said to do, never from the program itself
([their description](https://github.com/storytold/craft-libs/blob/main/docs/clean-room.md)). Nobody opened, ran, traced or decompiled CLO or Marvelous Designer for
this, and no file of theirs was looked into. Their names appear here only to say what is being compared.

What was read:

| Source | For |
| --- | --- |
| [Marvelous Designer’s public manual](https://www.marvelousdesigner.com/manuals) and [CLO’s list of features](https://www.clo3d.com/en/clo/features) | What people expect to be able to do, and in which order |
| [What is inside a pattern file](https://minervapatterns.com/blog/dxf-layers-and-entities-what-is-inside-a-pattern-file), [AAMA and ASTM compared](https://minervapatterns.com/blog/dxf-aama-vs-dxf-astm), [NISTIR 5969](https://nvlpubs.nist.gov/nistpubs/Legacy/IR/nistir5969.pdf) | DXF as the apparel industry writes it |
| Macklin and others, *XPBD* (2016) and *Small Steps in Physics Simulation* (2019) | Moving the cloth |

The garments, bodies, cloths, words and pictures are Platen’s own. Anyone who adds to this part should keep to the same rule, and add what they
read to the table. Programs under the GPL that do similar things (Seamly, Valentina, Patro) may be used, but not copied from.

## What it covers

Counted against twelve sections of that manual, those on patterns, sewing, fitting and files. A topic counts when its main job can be done
in Platen, in whatever way.

| Section | Covered | Topics | |
| --- | --- | --- | --- |
| Edit 2D pattern | 16 | 51 | Points, edges, curves, copies, mirrored and linked pieces, holes. Not: cutting a piece in two, merging, offsets, steam |
| 2D pattern shape | 5 | 17 | Polygons, curves, rectangles, circles, inner lines. Not: darts, pleats, tracing |
| Sewing | 6 | 26 | Edge to edge, several to one, turning, unpicking, checking lengths. Not: sewing in 3D, automatic sewing, fold angles |
| 3D window | 5 | 28 | Camera, stretch and tightness. Not: wind, cross sections, pinching |
| Import and export | 1 | 22 | GLB, besides DXF, PDF and SVG. Not: FBX, OBJ, Alembic, USD, animation |
| Edit 3D garment | 2 | 24 | Simulation, pulling. Not: freezing, pressing, sculpting, lacing |
| Garment properties | 1 | 9 | Elastic. Not: layers, bonding, air pressure |
| Arrangement | 3 | 19 | Places on the body with an offset, starting again. Not: placing by hand in 3D |
| Avatar | 2 | 31 | Measurements, hiding it. Not: poses other than the arms, faces, walking, avatars of your own |
| Measure | 0 | 16 | |
| Graphic | 4 | 11 | Artwork is what the rest of Platen is for |
| Select mesh, pin | 3 | 8 | Pins |
| **Together** | **48** | **262** | **About a fifth** |

Nothing is there yet from the sections on topstitching, puckering, buttons, zips, piping, tacks, retopology, UV editing, animation, scripts,
modular garments and AI.

## What to know before you rely on it

- The cloth is a good likeness, not a measurement. Its numbers are typical for the kind of cloth, nobody has put a swatch on a testing machine for them.
  “Tightness” compares with the stretch you set, not with a person’s comfort.
- Layers work for what is sewn on, such as a pocket. There is one garment at a time: no shirt under a jacket.
- The DXF files follow the published layers and come back into Platen unchanged. They have not been tried in CLO, Optitex, Gerber, Lectra or on a cutting
  machine. If one of them objects, please [tell us](https://github.com/RatnaAnimesh/platen/issues/new?template=feedback.yml) and attach the file.
- Of a DXF with many sizes only the middle one is read.
- A cutting layout packs pieces by the boxes around them. A marker made by hand, or by a program for it, wastes less.

## Adding to it

| To add | Go to |
| --- | --- |
| A pattern to start from | [`blocks.rs`](../src/sew/blocks.rs): its test checks that every seam’s two sides are equally long |
| A cloth, or what a point, seam or piece can do | [`design.rs`](../src/sew/design.rs) |
| A body | `PEOPLE` in [`body.rs`](../src/sew/body.rs) |
| A tool on the table | [`pattern.rs`](../src/app/pattern.rs); the settings beside it are in [`trims.rs`](../src/app/trims.rs) |

```bash
cargo run --release --example sew joggers --preview /tmp
```

draws a garment from the front, the side and the back.
