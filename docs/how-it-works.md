# How it works

One Rust crate: a library that does the work, and a program with a window and a command line over it.

| Where | What |
| --- | --- |
| [`src/products.rs`](../src/products.rs) | Products, sizes, colours, print areas, and what each print method can hold |
| [`src/mesh.rs`](../src/mesh.rs) | The garment format: a 3D surface whose texture coordinates are centimetres on the sewing pattern |
| [`src/model.rs`](../src/model.rs), [`src/shade.rs`](../src/shade.rs) | Reading a glTF or GLB file and making a clean, shaded solid of it |
| [`src/own.rs`](../src/own.rs) | Products people add themselves: their size, and laying their surface flat where the print goes |
| [`src/sculta.rs`](../src/sculta.rs) | Products from words: asking a chat for a recipe, and having Sculta build it |
| [`src/sew/`](../src/sew) | The tailor: patterns, cloth, bodies, and the thread that keeps a garment moving while it is changed |
| [`src/dxf.rs`](../src/dxf.rs), [`src/paper.rs`](../src/paper.rs) | Patterns in and out: DXF, cutting layouts, pages to print at home |
| [`src/craft.rs`](../src/craft.rs), [`src/desk.rs`](../src/desk.rs) | PhotoCraft and VectorCraft inside the window |
| [`src/seams.rs`](../src/seams.rs) | Laying the pieces of a garment against each other, so that a design can cross the seams |
| [`src/project.rs`](../src/project.rs) | The saved project, placements, undo |
| [`src/art.rs`](../src/art.rs), [`src/shelf.rs`](../src/shelf.rs) | Reading and resizing artwork, in linear light; remembering what has been opened |
| [`src/study.rs`](../src/study.rs) | Looking at artwork once, then answering “will this print?” instantly |
| [`src/prep.rs`](../src/prep.rs) | Ink separation, halftones, knockout, die-cut outlines |
| [`src/words.rs`](../src/words.rs) | Words set in a font, bent and outlined, as a drawing that needs no font |
| [`src/cutout.rs`](../src/cutout.rs) | Taking a plain background off a picture |
| [`src/order.rs`](../src/order.rs) | How many to have made, and what it comes to |
| [`src/spin.rs`](../src/spin.rs) | A garment to turn round, as one page and as a moving picture |
| [`src/print.rs`](../src/print.rs), [`src/pdf.rs`](../src/pdf.rs), [`src/export.rs`](../src/export.rs) | Print files, films, spec sheets, mockups |
| [`src/render/`](../src/render) | The renderer: [wgpu](https://wgpu.rs) and one [shader](../src/render/cloth.wgsl) |
| [`src/psd.rs`](../src/psd.rs) | Reading the finished picture out of a Photoshop file |
| [`src/link.rs`](../src/link.rs) | The link to the editors |
| [`src/adobe.rs`](../src/adobe.rs) | The same link, for Photoshop and Illustrator |
| [`src/designer.rs`](../src/designer.rs), [`src/designer/`](../src/designer) | [The designer](designer.md): a small network that decides what to draw, and the kit that draws it |
| [`src/taste.rs`](../src/taste.rs), [`src/eye.rs`](../src/eye.rs) | [Whose taste it goes by](designer.md#your-taste): cutting pictures out of screenshots, looking at them, and choosing designs that suit |
| [`src/update.rs`](../src/update.rs) | Replacing an installed Platen with the newest release |
| [`src/app/`](../src/app) | The window, in [egui](https://github.com/emilk/egui) |
| [`examples/sew/`](../examples/sew) | Sews the garments Platen comes with. Not part of the program |
| [`examples/people.rs`](../examples/people.rs) | Packs the shapes of people into `assets/people.bin`. Not part of the program |

## Garments

Most mockups bend a picture over a photo. Here the garment is made the way a garment is made:

1. [`blocks.rs`](../src/sew/blocks.rs) drafts the flat pieces from measurements and lists which edges are sewn together. [`design.rs`](../src/sew/design.rs) is the same garment as plain data that a person can change.
2. [`cloth.rs`](../src/sew/cloth.rs) fills the pieces with triangles, pulls the seams shut around a body and lets the cloth settle under gravity (extended position-based dynamics, with stretch, bending and self-collision).
3. [`bake.rs`](../src/sew/bake.rs) adds contact shading and makes a mesh of it. For the garments Platen comes with it is written to `assets/garments/NAME.mesh`.

Every vertex keeps its place on the flat pattern. So artwork is placed in centimetres on the pattern, stays true to size
however the cloth falls, and the Flat view is only the same mesh moved back to where its pieces were cut.

```bash
cargo run --release --example sew tee --preview /tmp/tee
```

### Printing over the seams

The pattern has no left sleeve next to the chest: the pieces lie apart, each with its own coordinates. An all-over design
needs them side by side. Seams are not stored in the garment, but they can be seen in it: where two pieces are sewn, their
edges share the same places in 3D. Platen walks from the front (or back) to its neighbours and on to theirs, and for every
pair finds the turn and shift that best brings the two sides of the seam together on the flat pattern. Pieces are never
stretched, since cloth is not, so a centimetre stays a centimetre. Where no rigid move can match, as with a collar, the best one
is used. Sleeves, cuffs, hood and waistband are shared between front and back along the middle.

### Adding a garment

1. Describe it in [`blocks.rs`](../src/sew/blocks.rs), and name it in [`examples/sew/main.rs`](../examples/sew/main.rs). Another cut of top is one `Top { … }` with other measurements. Rigid things are in [`rigid.rs`](../examples/sew/rigid.rs).
2. Run the command above with its name, and look at the previews.
3. Add an entry to `PRODUCTS` in [`src/products.rs`](../src/products.rs) with its sizes, colours and print areas.
4. Run `cargo test`. The tests check every product: that print areas lie on their panels, that the cloth is not tangled, and that a centimetre of print is a centimetre of cloth.

Please take measurements from a published size chart and name it in the pull request.

### Sewing while you watch

At the Pattern tab the tailor works on a thread of its own ([`live.rs`](../src/sew/live.rs)), with points 2 cm apart. When the pattern changes it is cut
again, and every point starts where that spot of the old cloth hung, so the garment moves on from where it was instead of being put on
afresh. At rest it waits and uses nothing. Once you leave the table the garment is sewn again with points 1 cm apart, and that mesh becomes the
product. A garment in a project is its pattern: without its mesh, it is simply sewn again.

[`tools.rs`](../src/sew/tools.rs) has what a tailor does with scissors: cutting, joining, darts, pleats. Each takes a design and gives a changed one, and carries
the seams along. [`trim.rs`](../src/sew/trim.rs) lays buttons, zips, thread and cord on the finished cloth.

A pose bends the limbs of the body, and the cloth goes along with the skin it lies on. Something worn over something else is kept outside of
it; while both are put on, the lower one is held close to the body, so that it is not caught in the seams of the upper one.

[Sewing garments](garments.md) says what this covers, what it does not, and which sources it was written from.

## Photographs

What you turn round on screen has one lamp and has to be ready sixty times a second. A mockup has a second or two, so it is lit the way a
studio is ([`photo.rs`](../src/render/photo.rs)): by a softbox, and by walls and a floor that throw light back. That is up to 256 lamps, one after
the other, each with its shadows, and all of it added up. Every picture is moved by a part of a pixel, so edges come out smooth. A fold
is dark because most of those lamps cannot see into it; nothing is painted on. Very large pictures get fewer lamps with wider shadows.

- **The cloth is rounded off** first ([`fine.rs`](../src/render/fine.rs)): sixteen triangles for every one (Loop’s subdivision), while seams and
  hems stay the lines they are. Then it gets the shallow creases of something that was folded and worn. The pattern stays as it
  is, so prints do not move.
- **Colours are kept.** The light is measured so that paper of the backdrop’s colour, and cloth that faces the camera, come out as the colour that was
  picked. Only highlights roll off.
- **Without a graphics card** it would take minutes, so mockups are then drawn as on screen. `--quick` does that anywhere.

### Whoever wears it

Cloth meets a figure that is plain enough to work out ([`body.rs`](../src/sew/body.rs)). What you see is a person laid over that figure
([`person.rs`](../src/sew/person.rs)), so how a garment hangs does not depend on how anybody looks:

- The head, hands and feet are shapes from [MakeHuman](garments.md#how-it-was-made), one of a man and one of a woman, and whoever is asked for lies
  between them. The trunk, arms and legs are drawn onto the figure and never come out of it, so skin does not show through cloth.
- Hands and feet are wider than the figure’s. For a picture, what would come through the cloth is put back under it.
- The shader draws lips, brows, hair and the plain clothes underneath, by where on the body a point is.
- Children wear their clothes on a mannequin, because there are no shapes of children.

## Products people add

A 3D model from somewhere else has no sewing pattern, and its own texture coordinates say nothing about centimetres. So Platen makes
the pattern.

**Once, when the model comes in** ([`model.rs`](../src/model.rs)): corners that the file splits are joined again, crowded models are
thinned out to 100,000 triangles by taking away the edges that matter least (Garland and Heckbert), solids that are inside out are
turned, flat faces are cut into well-shaped triangles, and contact shading is added. The result goes to `products/NAME.mesh` in the
project, in the same format as the garments. `project.json` has the rest: the name, the real size, and for each print area a point on
the surface with a width and a height.

**Whenever the project opens** ([`own.rs`](../src/own.rs)): from the middle of each print area Platen folds one triangle after another
down into the plane, nearest first, each around the edge it shares with the last. Flat and round things unroll exactly that way. What curves
both ways cannot, so the error is shared out until every triangle is as close to its true shape as its neighbours allow (as rigid as
possible, after Sorkine and Alexa). The sheet stops at sharp edges beyond the print and before it would come to lie on itself. What is left of the error is
what the “Bends out of shape” warning reports.

The little bumps of a generated model would make the sheet larger than a real label, so on crowded models it is measured on a
smoothed copy of the surface. Only the print lies on that copy; what you see is the model itself.

Each print area is a panel like the pieces of a garment, with coordinates in centimetres, so placing, checking, drawing and exporting
need to know nothing about where the product came from.

A model file is untrusted: the reader checks every offset and count, never opens files beyond the model’s own folder, and gives up with a
sentence in words on anything that does not add up.

### From words

A general AI model can write a short, exact description of a bottle, and the person often has one open already. So Platen asks for no key and
talks to no AI service. It only writes the question ([`sculta.rs`](../src/sculta.rs)): what the person wants, what makes a good blank, and the language
as Sculta itself describes it. The answer comes back over the clipboard, is built by Sculta, and from there on is a model like any
other, except that its size is known. The recipe stays next to the product, as `products/NAME.sculta`.

- Sculta is under the GPL and stays a program of its own. None of it is in Platen; it is fetched from its makers when someone
  asks for it, kept in `~/Platen/tools`, and run on this computer. Delete that folder to be rid of it.
- Platen names one version and its checksums in its own source, so a file that was swapped on the way, or later, is not installed.
- A recipe may come from anywhere. It is built in an empty temporary folder, may not open files (`--no-fs`), and is stopped after a minute.

## The editors inside the window

ArtCraft publishes PhotoCraft and VectorCraft as web pages too, under MIT or Apache 2.0. Platen does not contain them: it names one version of
each and its checksum ([`craft.rs`](../src/craft.rs)), fetches it from ArtCraft’s releases when somebody first opens that tab, and keeps it in
`~/Platen/tools`. The web view that macOS and Windows come with shows it inside Platen’s window ([`desk.rs`](../src/desk.rs)).

- The page is served from disk and its rules allow no connection to anywhere else.
- A [small script](../assets/craft.js) stands in for the parts of a browser the editors save files with, and passes pictures of the open document on.
  It may only write the files Platen gave it, or new ones in the project’s `art` folder.
- Their makers do not offer a live picture of an unsaved PhotoCraft document there, so that one shows on saving.
- Linux has no web view one can count on, so the apps open in windows of their own.

The web view starts only when one of these tabs is opened. Everything else is drawn by Platen itself.

## The link to the editors

PhotoCraft and VectorCraft can be controlled by other programs through a local connection. When Platen opens one, it
starts it with `--control`, a random port on this computer and a one-time token, and limits it to the project’s `art` folder.
Platen then asks a few times a second whether the document has changed. If it has, Platen asks for a picture of it, without
saving over anything.

- The token is in a file only the current user can read, and is deleted as soon as the editor has started.
- Platen never changes the settings of ArtCraft’s programs and never controls a copy it did not start. If the editor is
  already running, Platen opens the file in it and watches for saves.
- Formats Platen does not read itself are read with the editors’ own `photocraft-cli` and `vectorcraft-cli`.

### Photoshop and Illustrator

Adobe’s apps have no such connection, but they run scripts sent from outside: through Apple events on a Mac and COM on Windows.
A helper that comes with the system (`osascript`, or `cscript`) carries [one script](../src/adobe/inside.jsx) in, which
answers the same questions in the same form as the ArtCraft editors. Everything after that is shared.

- Platen asks once a second, and asks for a picture only after the document has changed and then stayed the same until the
  next question. The picture is saved as a copy, so the document keeps its name, its history and its unsaved mark.
- Photoshop numbers the steps of its history, which tells whether something changed. Illustrator has nothing like that, so the script
  describes what is selected, the words and the layers, and compares.
- While the app is in a menu or a transformation it does not answer. Platen keeps showing the last picture and asks again.

Photoshop files are read without Photoshop. They end with one flat copy of the document, drawn by Photoshop itself, so effects
and text look exactly as they did there. Half-clear pixels in it lie on white, which Platen takes out again. Illustrator files are PDFs inside, and are drawn with
[hayro](https://github.com/LaurenzV/hayro). Colours in other profiles, such as Display P3, Adobe RGB or CMYK, are converted to sRGB.

## Updates

The one thing Platen uses the internet for by itself is looking for a new version, on GitHub and nowhere else. It sends
nothing about you or your projects. (Pressing **Get Sculta** downloads that, from the same place.)

It reads `SHA256SUMS` of the latest release, which names the files and with them the version. If that is newer, Platen downloads
the file for this system, compares its checksum, unpacks it next to the installed copy, starts it once to see that it runs here,
and swaps the two. Any step that fails leaves the old version where it was. Downloading and unpacking are done by `curl`, `tar`
and, on a Mac, `hdiutil`, which the systems include.

On a Mac, the new version is opened only after the old one has closed. Two copies open at once would leave a second icon in the
Dock.

Releases are not signed with a key of their own: whoever can merge into `main` decides what every installed copy becomes. Copies
built from source have no release number and never update themselves.

## Speed

- Artwork is read and studied on other threads while the system is still opening the window.
- Garments are in the program, already sewn. The window draws only when something changes, and nothing at rest.
- Products people add are laid flat again when a project with them opens, all at once on separate threads. That adds 0.05 to 0.2 seconds.
- Multisampled buffers live in the graphics card’s tile memory, where there is any.
- Buffers over a megabyte go back to the system as soon as they are freed ([`alloc.rs`](../src/alloc.rs)). The standard allocators on macOS and Linux keep them, which was 300 MB for nothing.

`platen --bench` opens the window, prints how long it took, and quits.

## Halftones

Dots are screened rationally: the pattern is turned and stretched until its dots are whole pixels apart, so that all of them are
identical. Otherwise some come out a pixel larger at regular distances, which shows on the shirt as faint plaid.

## Tests

```bash
cargo test
```

The tests open the real window without a screen, then click, drag, drop files and export through it. They need a graphics
adapter; on Linux a software one will do (`mesa-vulkan-drivers`). They run one at a time, because Linux’s Vulkan loader can
crash when one test closes its driver while another opens one. Some are skipped unless asked for:

```bash
EDITOR=VectorCraft SHOT=/path/to/pictures cargo test --bin platen real_editor -- --ignored
```

presses the button that opens the real editor, then waits for you to change something, save and quit. `EDITOR` can also be
PhotoCraft, Photoshop or Illustrator. GitHub has none of them, so there the script for Adobe’s apps runs against
[a stand-in](../src/adobe/fake.js), through the real helpers of macOS and Windows. `cargo test sculta -- --ignored` downloads the real Sculta and builds a bottle with it, as GitHub does for every
pull request. `cargo test craft -- --ignored` does the same for the editors, and `cargo run --example editors` opens both for a moment and
draws in them. `shot` and `film` draw the pictures in this documentation; see the comments above `shot` and
`film` in [`src/app/tests.rs`](../src/app/tests.rs).

## Releasing

Merge a pull request into `main`. If it changes the program, GitHub tests it again, builds it for every system, tries each
package, and publishes it. Installed copies pick it up within ten minutes, or when they are next opened. The titles of the
merged pull requests become the release notes,
so write them for the people who use Platen.

The last number of the version counts up by itself. For a bigger step, change `version` in `Cargo.toml` in the same pull request.
