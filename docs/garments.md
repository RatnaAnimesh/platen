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
| [MakeHuman’s shapes](https://github.com/makehumancommunity/makehuman) (commit a8bc2d5): the base mesh, its rig, adult targets and the eyes, which are CC0, © 2020 Data Collection AB, Joel Palmius, Jonas Hauquier. None of its program, which is under the AGPL | What people look like |

Besides those shapes, the garments, bodies, cloths, words and pictures are Platen’s own. Anyone who adds to this part should keep to the same rule, and add what they
read to the table. Programs under the GPL that do similar things (Seamly, Valentina, Patro) may be used, but not copied from.

## What it covers

Counted against twelve sections of that manual, those on patterns, sewing, fitting and files. A topic counts when its main job can be done
in Platen, in whatever way.

| Section | Covered | Topics | |
| --- | --- | --- | --- |
| Edit 2D pattern | 27 | 51 | Points, edges, curves, holes, copies, mirrored and linked pieces, cutting in two, joining, opening up, widening, folds. Not: steam, aligning rows of pieces, trimming lines to each other |
| 2D pattern shape | 12 | 17 | Polygons, curves, rectangles, circles, inner lines, darts, pleats, slash and spread, patches from a shape. Not: spirals, many copies at set distances |
| Sewing | 18 | 26 | Edge to edge, many to many, part of an edge, on the garment itself, all at once by what fits, turning, folding, leaving open. Not: hiding seams, choosing everything that is sewn together |
| 3D window | 9 | 28 | Camera, stretch, tightness, room and pressure, wind, a cut through the garment, a picture under the table. Not: pinching, skiving, showing the net |
| Import and export | 4 | 22 | GLB, OBJ and USD, out only, besides DXF, PDF and SVG, and a walk as GLB. Not: FBX, Alembic, Collada, LXO, VRM |
| Edit 3D garment | 4 | 24 | Simulation, pulling, leaving a piece out, holding one still. Not: pressing, sculpting, lacing, knots, fraying |
| Garment properties | 7 | 9 | Elastic, tape, layers, shrinking, air pressure, interfacing, folds |
| Arrangement | 3 | 19 | Places on the body with an offset, starting again. Not: placing by hand in 3D, places of your own |
| Avatar | 4 | 31 | Measurements, hiding it, poses, a walk. Not: other faces and hair, shoes, motions from a file, avatars of your own |
| Measure | 3 | 16 | The body and the garment round chest, waist and hips, and a tape between any two spots. Not: tapes that stay |
| Graphic | 4 | 11 | Artwork is what the rest of Platen is for |
| Select mesh, pin | 3 | 8 | Pins |
| **Together** | **98** | **262** | **A bit more than a third** |

Of the other sections there is something from five: rows of thread in a colour of their own, buttons and snaps, zips that open, binding and cord along
an edge, and spots tacked together. There is nothing from those on puckering, retopology, UV editing, scripts, modular garments and AI, and of
animation only the walk.

## What to know before you rely on it

- The cloth is a good likeness, not a measurement. Its numbers are typical for the kind of cloth, nobody has put a swatch on a testing machine for them.
  “Tightness” compares with the stretch you set, not with a person’s comfort.
- Under a heavy garment, woven cloth gives more than it would in reality. The band of the pleated skirt ends up 9% longer than it was cut.
- One garment can be worn over another. The cloth is kept apart point by point, so where a wide garment is pressed into folds under a narrow
  one, a corner of it can still show through.
- The walk is drawn from the lengths of the legs, not recorded from a person. Walking and wind show how a cloth moves, not how fast.
- Buttons, zips, thread and cord are drawn on the finished cloth. They hold it together and do not weigh it down.
- The OBJ and USD files have been opened in Blender and with Apple’s USD tools, and the walk in Blender. Other programs have not been tried.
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
