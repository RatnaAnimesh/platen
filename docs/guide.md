# User guide

The first time, Platen opens with a blank hoodie. After that it opens what you worked on last. Every new project starts with a
blank hoodie too; pick another product on the left.

## Projects

A project is an ordinary folder in `~/Platen`:

```
High Tide/
  project.json    products, colours and placements
  art/            your artwork, copied in when you add it
  products/       products you have added yourself
  Exports/        everything you have exported
```

Press the project’s name at the top left to rename it, start a new one, open another, or show the folder. Everything
is saved as you work. To share a project, send the folder.

## Artwork

Drop files on the product, paste a picture, or press **Add artwork…**. A file lands where you drop it. Platen
copies it into the project, so your original is never touched.

PNG, JPEG, WebP, TIFF, SVG, PSD, PSB, AI and PDF always work. With PhotoCraft installed you can also add Krita, GIMP, RAW,
HEIC and more. With VectorCraft you can add EPS, Affinity, CorelDRAW and DXF.

Two settings in Adobe’s apps matter, and both are normally on. Photoshop files need **Maximize Compatibility**, which
Photoshop asks about when you save, and Illustrator files need **Create PDF Compatible File**. Without them the file does not
contain the picture Platen shows.

On the product:

| To | Do this |
| --- | --- |
| Move artwork | Drag it. It snaps to the centre line; hold Alt to stop that |
| Resize it | Drag a corner |
| Turn it | Drag just outside a corner |
| Nudge it | Arrow keys for 1 mm, with Shift for 1 cm |
| Remove it | Delete |
| Turn the product | Drag the background, or bare cloth |
| Slide the view | Hold Shift and drag, or use the right button |
| Zoom | Scroll or pinch |
| Straighten up again | Double-click |
| Undo, redo | Cmd Z, Shift Cmd Z (Ctrl on Windows and Linux) |
| Switch view | Cmd 1 to Cmd 4 |
| Open a project, export | Cmd O, Cmd E |

### Covering the whole garment

Press **Whole garment** in the tag, or choose **All-over** under “Printed with”. The design leaves the print area and
covers the T-shirt, long sleeve, sweatshirt, hoodie or tote bag on both sides, sized to cover the largest size it comes in.
From there, drag and resize it like any other artwork, on any part of the garment. The front and the back are separate
pieces of artwork, so each can have its own picture.

The design carries on across the seams wherever the cloth allows. A few places cannot line up, on screen or in a
factory: a collar is a straight strip sewn to a curve, and gathered cuffs and hems are shorter than the cloth above them.
Keep words and faces away from seams, because pieces can shift by a few centimetres when they are sewn.

Caps cannot be printed this way. Mugs, posters and stickers print to the edge already.

The tag on the right has exact numbers for all of it. Width and height are those of the ink, without empty margins in
the file. “Below the collar” is measured from the collar seam, the way print shops do it. Press the project’s name
to change between centimetres and inches.

## Working with an editor

Platen works with Adobe’s Photoshop and Illustrator, and with PhotoCraft and VectorCraft, which are free from
[getartcraft.com/apps](https://getartcraft.com/apps). It finds the ones you have and offers those. If yours is somewhere
unusual, press **Locate** in the project menu.

**Edit in Photoshop**, or whichever you choose, opens the artwork there. From then on, what you change shows on the product
before you save it. Saving keeps it. Closing without saving puts the product back to the last saved version.

**Shapes and lettering in…** and **Painting and photos in…** start a blank page exactly the size of the print area you are
looking at, and put it on the product.

The editors can be opened together, and Platen follows all of them.

Any other editor works too: save over the file in the project’s `art` folder and the product updates.

### Photoshop and Illustrator

Changes show about two seconds after you pause. It makes no difference whether the app was already open.

- **On a Mac**, macOS asks once whether Platen may control Photoshop or Illustrator. Press **OK** (or **Allow**). If you pressed
  Don’t Allow, turn it on in System Settings, Privacy & Security, Automation. Without it, changes show when you save. macOS may
  ask again after Platen has updated.
- **In Photoshop**, unsaved work shows for RGB and greyscale documents. CMYK ones show when you save.
- **In Illustrator**, Platen notices changes to what you have selected, to words and to layers. Anything it misses shows with your
  next change, or when you save.

### PhotoCraft and VectorCraft

Changes usually show within half a second. If the editor was already open when you pressed Edit, Platen leaves it alone and
follows your saves instead. Quit the editor and press Edit again for the live view.

On Linux, install them from their `.deb`, `.rpm` or `.tar.gz`. The AppImage does not include the command-line tools that
Platen needs to read their formats.

## Products of your own

Anything solid can be a product: a water bottle, a phone case, a box, a candle. Platen needs a 3D model of it, as a **GLB or
glTF** file. Drawing programs such as Blender save these, libraries of 3D models offer them, and so do most of the AI tools that
make a model from a sentence or a photo. Without one, you can [describe the product](#without-a-3d-model) instead. Check that the model’s licence allows what you want to do with it.

Drop the file on the window, or press **Add your own…** under the list of products. After a few seconds the product is
there with your artwork on it, and the tag on the right asks for what the file cannot say:

- **How large is it really?** Files are often wrong about this. Measure one side of the real thing and type it in; the others
  follow. Everything printed depends on this number, so measure rather than guess.
- **Stand it another way** turns a model that came in lying down or on its head.
- **Surface**: glossy, satin, matte or fabric. This changes how it looks, not how it prints.
- **Where it is printed**: press the product where the middle of the print goes, and set how wide and high the print can be. Ask
  your printer for those numbers. There can be up to eight print areas.
- **Sizes**, if it comes in several. Each is the same shape, larger. The artwork keeps its size, as it does on garments.

Press **Done** and it behaves like any other product, in every view and every export. **Size and print areas…** brings these
questions back.

Platen lays the surface around each print area flat, the way a label is peeled off, so a centimetre on the print file is a
centimetre on the product. That works exactly on flat things and on round ones such as bottles. On a surface that curves both ways,
like a ball, nothing flat lies without stretching: the product’s warnings say by how much, and a smaller area helps.

### Without a 3D model

Any AI chat can write a recipe for a product, and [Sculta](https://github.com/wrong-nebula/sculta) builds it: a free modelling
program by others, which Platen fetches when you press **Get Sculta** (3 MB). You need no key and no new account, only a chat you
already use.

1. Press **Add your own…** and say what it is and how large: “a steel water bottle, 24 cm tall and 7 cm wide”. Leave out
   a size and the chat uses a common one.
2. **Copy what to ask** and paste it into the chat. A photo of the real thing helps, if your chat takes pictures.
3. Copy the chat’s whole answer and press **Paste its answer**. The product is there a moment later, as large as the recipe says.
   Check that against the real thing all the same.

If the recipe has a mistake in it, **Copy what to tell the chat** has the words that let the chat correct it. To change the shape later,
tell the chat what is wrong (“the neck is too narrow”), copy its answer, and press **Paste its new recipe** in the product’s tag. Your artwork,
print areas and settings stay.

This suits shapes with clear lines: bottles, cases, boxes, tins, candles. For soft or natural shapes, such as a plush toy, use a 3D
model.

### Where it is kept

The product is kept in the project’s `products` folder, so whoever you send the folder to has it too. The colours and pictures of
the model itself are left out: you choose the colour as with any other product. All-over prints are for garments only.

## How it is printed

The choice of method changes how the print looks on screen, and which problems Platen looks for.

| Method | Good for | Thinnest line |
| --- | --- | --- |
| DTG | Full colour, soft feel, on cotton | 0.35 mm |
| DTF | Full colour on any fabric and colour | 0.5 mm |
| Screen print | Larger runs of one design, few inks | 0.35 mm |
| Embroidery | Caps and chest logos, bold shapes | 1.2 mm |
| All-over | The whole garment, garment colour included | 0.5 mm |

- **Inks** (screen print): Platen picks the fewest that keep the design looking right. Press an ink to change its colour.
  “Blend inks with dots” mixes neighbouring inks, so gradients survive.
- **Let the garment show through** leaves ink out wherever the art is the garment’s own colour. The print is softer
  and cheaper, and black art on a black shirt stops being a stiff patch. Platen then makes one file per
  garment colour.
- **Fades and soft edges**: garment printers cannot lay down half-transparent ink. “Dots” turns fades
  into halftones, as band shirts do. “Crisp” cuts them to a hard edge.

## Views

- **3D**: the product as worn.
- **Flat**: the sewing pattern, for judging the design without folds. You can edit here too.
- **Colours**: every garment colour you sell. **Colour wheel** at the bottom left chooses which those are.
- **Sizes**: every size at one scale. The print stays the same size on all of them, as it will when printed.

Press any picture in Colours or Sizes to continue with that one.

## Colours

Press **Colour wheel** at the bottom left to change the colour of the product. At the top are the colours blanks are commonly sold
in. Press each one you will sell.

Under them is the wheel, to mix your own: drag on the ring for the hue and in the square for how pale or dark it is. The
garment changes as you drag. Or type or paste a code such as `#1D3557` in the field below. **Mix another** adds a second
colour of your own, **Remove** takes the current one away. Ask your supplier whether they can dye cloth in a mixed colour, or use
the All-over method, which prints the garment colour too.

The same wheel is under **Backdrop**, and behind every ink of a screen print.

## Exporting

Press **Export** and tick what you need. Everything goes to a new folder under `Exports`, so nothing is overwritten.

- **Mockups**: each product, colour and printed side, plus one at an angle and a sheet comparing the colours. “No background” makes transparent PNGs.
- **Print files**: transparent PNGs at the true size of the print area, 300 DPI. This is what Printful,
  Printify, Gelato and most shops ask for. For Merch by Amazon (4500 × 5400 px), tick “Printer takes oversize
  prints” on a T-shirt first.
- **Print files for all-over designs**: one PNG for each piece of cloth, 150 DPI, with the garment colour filled in and
  1.5 cm extra all round for cutting. Pieces differ by size, so Platen exports the size you are looking at and puts it in
  the file name; switch size and export again for the next. They are for a shop that cuts and sews from Platen’s
  patterns. Print-on-demand services have templates of their own: use the mockups here and place the artwork on their template.
- **Screen-print films**: a PDF with one page per ink in solid black at true size, with registration marks, and a white
  underbase for dark shirts. Print it at 100%.
- **Spec sheet**: a PDF for the shop with sizes, distances and inks.
- **Fill a PSD mockup…** puts your print into the smart object of a Photoshop mockup you already own. This needs PhotoCraft, or
  Photoshop, which opens the mockup for a moment and closes it without changing it.

Platen shows nearest RGB colours. If an ink has to match exactly, agree on a Pantone number with your printer.

## Updates

When you open Platen and there is a new version, a box says so. **Update now** saves your work, closes Platen and opens it
again as the new version. With **Later** you get it the next time you open Platen. What changed is listed on the
[releases page](https://github.com/RatnaAnimesh/platen/releases).

Platen goes on looking every ten minutes. What comes out while you work does not interrupt you: **Restart to update** appears
at the top, for whenever it suits you.

For this, Platen must be in a folder you may change, such as Applications on a Mac. It does not update while it runs from the
disk image it came in.

## Command line

On macOS the command is inside the app; a link makes it available everywhere:

```bash
sudo ln -s /Applications/Platen.app/Contents/MacOS/platen /usr/local/bin/platen
```

On Windows, PowerShell does not wait for windowed programs. Add `| Out-Default` when a script needs the result.

`platen help` lists the commands. This one adds a product of your own to a project, or starts a new project with it:

```bash
platen add bottle.glb my-project --height 24 --side Front,Back --art logo.svg
```

Coding assistants can write the model themselves. The first of these gets [Sculta](#without-a-3d-model) if it is not there yet, and prints
what a recipe should be like; the second builds the recipe, or says what is wrong with it:

```bash
platen sculta "a steel water bottle, 24 cm tall"
```

```bash
platen add bottle.sculta my-project --art logo.svg
```

## If something looks wrong

- **The window is empty or will not open.** Platen needs working graphics drivers. Run `platen` in a terminal to see
  the reason.
- **“Changes show here when you save.”** The editor was already open (see above), or it could not hand over a picture of
  the unsaved document. Nothing is lost: save, and the product updates.
- **A file is missing.** The last good picture stays on the product. Put the file back in `art` and it reconnects.
- **The lettering looks different.** The file uses live text in a font this computer lacks. Platen names the font. Turn
  the text into outlines in your editor; print shops ask for that anyway.
- Anything else: press **Feedback** at the top. It opens a form on GitHub with your version and system filled in, which you can
  read before you post it. Without an account there, **Copy to send in a chat** puts the same text on the clipboard. Platen sends
  nothing by itself.
