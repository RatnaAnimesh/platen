# Platen

Design merch, see it on real cloth, send it to print. Free and open source, for macOS, Windows and Linux.

![Artwork being moved and resized on a T-shirt, the shirt unfolding into its sewing pattern, the same design on other colours and products, and the shirt walking beside its pattern on the cutting table](docs/images/film.webp)

Platen is the board a shirt is pulled over to be printed. This one connects your editor to a 3D viewer built for
merch: draw in Photoshop, Illustrator or the free [PhotoCraft and VectorCraft](https://getartcraft.com/apps), and the
unsaved drawing is already on the shirt. And if no blank is quite right, cut and sew your own.

**[Download the latest release](https://github.com/RatnaAnimesh/platen/releases/latest)** ([how to open it the first time](#install))

## What it does

- **Shows your design on real garments.** The T-shirt, long sleeve, sweatshirt, hoodie and tote were cut from
  patterns and sewn in a cloth simulation, so a print wrinkles with the fabric and 30 cm on screen is 30 cm of
  cloth. There is also a cap, a mug, a framed poster and a die-cut sticker.
- **Sews your own garments.** Start from one of twelve patterns, open a DXF, or draw from nothing, and watch the cloth fall
  on a body as you go. Add darts, pleats, zips and buttons, wear one garment over another, choose a pose, and let it walk.
  See where it is tight and grade it into sizes. Then take the pattern along: DXF for cutting machines, pages to print at
  home, cutting layouts, and a 3D model as GLB, USD or OBJ. [What it can and cannot do](docs/garments.md).
- **Designs one for you.** Say what it should be about, or nothing at all, and Platen draws six pieces on your
  garment: cranes on a rust sun, a snowy peak, a peony in gold. One strong picture on plain cloth, some with a sewn-on patch. Drop a folder of pictures you like
  on it, screenshots and all, and it designs to your taste. It works on your computer, with no AI service behind it, and your pictures stay there.
  [How it learned](docs/designer.md).
- **Writes words.** Type them on the garment in any font you have, bend them into an arch or a circle, outline them or give them a shadow. They stay
  words until you say otherwise, and print shops never need the font.
- **Tidies your artwork.** One button takes the plain background off a logo, so it does not print as a box. Duplicate a piece, mirror it, or
  put it on the other side as well.
- **Takes products of your own.** Drop a 3D model of a bottle, a phone case or a box on the window, measure one side of the
  real thing, and press where the print goes. Platen lays that surface flat, so the print file comes out true to size.
  No model? Describe the product to an AI chat you already use, and paste its answer.
- **Prints the whole garment.** One button takes a design past the print area and over everything: sleeves, cuffs,
  hood, pocket and back, carrying on across the seams. It exports every piece of cloth, ready to cut.
- **Has room for an editor.** On macOS and Windows, VectorCraft (drawing) and PhotoCraft (photos and painting) open as tabs
  of Platen’s own window, with the garment beside them (VectorCraft from macOS 13.3 on). Photoshop and Illustrator stay in
  windows of their own.
- **Follows your editor live.** Press “Edit in Illustrator” or “Edit in Photoshop” and what you change there appears on
  the garment, before you save. The same goes for the VectorCraft and PhotoCraft apps.
- **Tells you what would go wrong.** Low resolution, lines too thin to print, faint edges that would turn into
  a white halo, ink outside the printable area, a font this computer lacks, a navy design on a navy shirt. Most warnings
  have a button that fixes them.
- **Compares colours and sizes.** Every garment colour you sell side by side, with a note on those where the
  design is hard to see. Sizes are drawn to one scale, because a print does not grow with the shirt.
- **Exports what a print shop asks for.** Mockups up to 4000 px, transparent 300 DPI print files at true size,
  screen-print films with a white underbase and registration marks, and a spec sheet with placements and inks. With
  PhotoCraft or Photoshop, it also fills PSD mockups you already own.
- **Shows it to your friends.** One file they open in any browser to turn the garment round and try its colours, and a moving picture for chats.
- **Counts the order.** How many of each colour and size, what the run costs, and after how many it has paid for itself.

![One design covering a whole T-shirt, hoodie, long sleeve, tote bag and sweatshirt, running across their seams](docs/images/allover.jpg)

![The Pattern tab: the flat pieces of a hoodie on the left, the hoodie on somebody in the middle, its cloth, wearer and sizes on the right](docs/images/pattern.jpg)

| Every colour you sell | What to fix before printing |
| --- | --- |
| ![Five shirt colours side by side, each with a note on how well the design reads](docs/images/colours.jpg) | ![A low-resolution glow on a navy shirt, with two problems and buttons that fix them](docs/images/warn.jpg) |

![Mockups exported by Platen: hoodie, T-shirt back, tote bag, cap, mug and framed poster](docs/images/range.jpg)

## It is small and quick

Platen is one native program written in Rust, about 21 MB. Only the two editors in tabs are web pages: ArtCraft’s own builds (88
and 35 MB), fetched when you first open one, and shown by the web view macOS and Windows already have. On a base M3 MacBook:

| | |
| --- | --- |
| Window on screen | 0.23 s |
| Artwork on the shirt | 0.29 s |
| Memory with a project open | 160 MB |
| Processor use when you are not touching it | none |

Those are medians of 12 starts of the release build, opening a T-shirt with one design on it. Measure your own computer with
`platen --bench`. The very first start after installing takes longer, while the system prepares the graphics code.

## Install

Get the file for your system from the [latest release](https://github.com/RatnaAnimesh/platen/releases/latest).
The builds are not signed with a paid Apple or Microsoft certificate, so the system asks once whether you trust them.

- **macOS 11 or later** (`.dmg`): drag Platen to Applications and open it. macOS will refuse the first time. Go to
  System Settings, Privacy & Security, scroll down and press **Open Anyway**.
- **Windows 10 or later** (`.zip`): unpack it and run `platen.exe`. If SmartScreen appears, press **More info**, then
  **Run anyway**.
- **Linux** (`.tar.gz`): unpack it and run `./install.sh`, or just `./platen`. It needs a graphics driver with Vulkan, which
  current distributions include.

From then on Platen updates itself: when you open it and there is a new release, it asks whether you want it now.

Or build it yourself, which avoids the question, but then updating is up to you as well. You need [Rust](https://rustup.rs):

```bash
cargo install --locked --git https://github.com/RatnaAnimesh/platen
```

The editors are optional. Without any, Platen opens PNG, JPEG, WebP, TIFF, SVG, PSD, AI and PDF files from
any program, and updates whenever you save. With Photoshop, Illustrator, PhotoCraft or VectorCraft you also get live editing and
blank documents at the exact print size. The last two are free, and add about 30 more formats.

## From the command line

Checking, exporting and mockups work without the window too, for scripts or before a design ships:

```bash
platen check my-project
```

```bash
platen export my-project --out dist
```

```bash
platen mockup logo.svg --product hoodie --color Navy --out hoodie.png
```

```bash
platen mockup pattern.png --product hoodie --all-over --out hoodie.png
```

```bash
platen add bottle.glb my-project --height 24 --art logo.svg
```

`check` exits with an error if anything would ruin a print. `platen help` lists the rest.

## More

- [User guide](docs/guide.md)
- [How it works](docs/how-it-works.md), including how to add a garment
- [Sewing garments](docs/garments.md): what is covered, what is not, and where it comes from
- [A tailor that learns by sewing](docs/tailor.md): an experiment, not in the app yet
- [How the designer works, and how it learns your taste](docs/designer.md)
- [Give feedback or report a problem](https://github.com/RatnaAnimesh/platen/issues/new?template=feedback.yml)
- [Take part](CONTRIBUTING.md)

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer. The typeface is
[Barlow](https://github.com/jpt/barlow), under the [SIL Open Font License](assets/fonts/OFL.txt). The people who wear the
garments are made from [MakeHuman](https://github.com/makehumancommunity/makehuman)’s shapes, which are in the public domain (CC0).

Platen is an independent project. It is not affiliated with ArtCraft, the makers of PhotoCraft and VectorCraft, or
with Adobe, CLO Virtual Fashion, Bella+Canvas or any printer. Garment sizes follow published size charts. Ask your printer
about their own limits before a large run, and sew a garment of your own once before you cut a hundred.
