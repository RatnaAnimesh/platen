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
| Make another | Cmd D (Ctrl D on Windows and Linux), or **More**, then **Duplicate** |
| Put it on another side as well | **More**, then for example **Also on the back** |
| Turn it to face the other way | **More**, then **Mirror** |
| Remove it | Delete |
| Turn the product | Drag the background, or bare cloth |
| Slide the view | Hold Shift and drag, or use the right button |
| Zoom | Scroll or pinch |
| Straighten up again | Double-click |
| Undo, redo | Cmd Z, Shift Cmd Z (Ctrl on Windows and Linux) |
| Switch view | Cmd 1 to Cmd 6 |
| Add artwork, export | Cmd O, Cmd E |
| See all of this in Platen | ? |

### Words

Press **Write words…** and type. They land on the side you are looking at, below what is there already if there is room. In the tag:

- **Font**: every font on your computer that has the letters you typed, each shown in itself. Barlow comes with Platen.
- **Look**: plain, with an outline, hollow, or with a shadow, in any colour.
- **Shape**: bend them into an arch, a smile or a full circle, and set the room between letters and lines. With more than one line you
  can line them up left, centred or right, or make every line as wide as the others.

You can change words at any time. They are saved as outlines, so a print shop or a friend does not need the font. **More**, then
**Turn into a drawing** ends the typing and leaves an SVG file for your editor. Check that a font’s licence allows what you sell.

### Pictures with a plain background

A logo with white around it prints as a white box. Platen says so in the tag. **Remove it** clears the background up to the edge
of the drawing, and **Holes too** also clears it inside, as in the middle of an O. The result is a new file next to the original, just
as large. It works on backgrounds of one colour, not on photographs of rooms or streets.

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

## Have one designed for you

Press **Design one for me…** in the tag, or the **Designer** tab. It works on T-shirts, long sleeves, sweatshirts and hoodies.
Platen draws six at a time, on the garment you have in front of you. Each is one strong picture on plain cloth, in one
ink and one deep colour, sometimes with a small sewn-on patch or two. What is on the back may be solid, or printed in dots or
in squares.

On the right you say what you would like, or leave it open:

- **About**: hills, a mountain, the sea, a map, wind, reeds, the moon, a branch, peonies, koi, a moth, a snake, cranes, a
  lily, a swallow, planets, a garland, a lotus, irises, butterflies, a flock, wings, eyes, the sun or a face.
- **Cloth**: dark, faded or pale.
- **Patches**: with or without.

Point at one to see its other side. **Show me others** draws six more. Press the one you like and it goes on your garment,
in place of the artwork and colour that were there; Undo brings those back. From then on it is artwork like any other. Every part is a
file of its own in the project’s `art` folder, drawn in lines and shapes, so you can move it, resize it or open it in an
editor.

It draws on your computer, without a connection. [How it works](designer.md).

### Show it what you like

With the Designer open, drop pictures you like on the window, or a whole folder of them. **Choose a folder…** and **Choose pictures…** under
**Your taste** do the same. Photos of clothes, art, posters and flowers are all fine, and so are screenshots of a page full of
pictures: each picture on it is cut out and looked at by itself. PNG, JPEG, WebP, TIFF and GIF work everywhere, and on a Mac HEIC and AVIF as well.

The first time, Platen fetches what it looks with. That is 50 MB, once. After that it needs no connection, and your pictures never leave your
computer. You can go on working while it looks. **Stop** keeps what it has seen so far.

Then it draws six hoodies to your taste, and the tag says what you lean to. What you ask for under **About**, **Cloth** and **Patches** still counts.

- **Mine** and **Anybody’s** switch between your taste and none in particular.
- **See or add pictures…** shows them all. Press one if you would never wear it, and again to leave it out. What was not clothes or art,
  such as a screenshot of an app, is left out already.
- Pictures in a folder called `no`, `never`, `dislike` or `hate` count as what you would never wear.
- Give it the same folder again when there is more in it. Only what is new is looked at.
- **Forget them all…** forgets them. Your own files stay where they are.

Your taste goes with you and not with a project. It is one file, `~/Platen/taste.json`, with a small copy of each picture in it.

## Working with an editor

### Inside Platen

On macOS and Windows, **VectorCraft** (shapes and lettering) and **PhotoCraft** (painting and photos) are tabs at the top. They are
ArtCraft’s free editors. The first time, Platen fetches the one you open from its makers (88 and 35 MB). After that it works
without a connection, and nothing you draw is sent anywhere.

The garment stands beside the page. In VectorCraft, changes show on it as you make them; in PhotoCraft, when you save. Saving
puts the file into the project, next to your other artwork. If you close Platen with unsaved work in an editor, it asks first. Quitting from
the menu of the Mac’s Dock is the one way round that question, so save before you do.

VectorCraft needs macOS 13.3 or later for this. If an editor cannot run inside Platen on your computer, its tab says so, and
Platen uses the editor’s own app instead, if you have it.

On Linux the editors open in windows of their own, as described next.

### In a window of its own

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

### The PhotoCraft and VectorCraft apps

Changes usually show within half a second. If the editor was already open when you pressed Edit, Platen leaves it alone and
follows your saves instead. Quit the editor and press Edit again for the live view.

On Linux, install them from their `.deb`, `.rpm` or `.tar.gz`. The AppImage does not include the command-line tools that
Platen needs to read their formats.

## Sewing a garment

Press **Add your own…** under the list of products and choose what to start from: one of twelve patterns, an empty table, or a pattern
file. Or open a T-shirt, long sleeve, sweatshirt, hoodie or tote and press **Change its pattern…** in the tag.

The **Pattern** tab has the cutting table on the left, the garment on a body in the middle, and the settings on the right. Whatever
you change on the table, the cloth follows within moments. When you stop, the garment is put on afresh, so how it hangs depends on
its pattern and never on what you tried before.

| On the table | |
| --- | --- |
| Change a shape | Press a piece, then drag its points, edges and the handles of its curves |
| Add a point, round one | Double-click an edge, double-click a point |
| Level something | Hold Shift while you drag. Alt lets go of what it snaps to, and bends a handle by itself |
| New piece, or a line on one | **Draw**: click for corners, drag for curves, and click the first point to close it |
| Sew | **Sew**: press an edge, then the edge it is sewn to. With Shift, only as far as the shorter one goes. Edges can be pressed on the garment too |
| Sew several edges to one, or to several | Hold Cmd (Ctrl on Windows and Linux) while you press all but the last of one side, then do the same with the other |
| Button | **Buttons**: press where the hole goes, then where the button is sewn on |
| Measure | **Measure**: drag from one spot to another. It holds on to points |
| Take something away | Choose it and press Delete |
| Move around | Drag the empty table, scroll to zoom. **Fit** shows everything |

Both halves of a piece change together, and so do a left and a right sleeve, until you tell them not to. Nothing needs a seam allowance: you
draw where it is sewn, and the thin line outside is where it is cut.

| On the body | |
| --- | --- |
| **Turn**, **Pull**, **Pin** | What a drag on the garment does: turn it, tug at the cloth, or hold a spot in place. A tug lasts until the pattern changes, a pin stays |
| **Tape** | Drag from one spot to another to see how far apart they are |
| **Show: Stretch** | How much longer the cloth is than it was cut, up to 20% |
| **Show: Tightness** | The same, against what this cloth can take |
| **Show: Room** | How far it is from the body, up to 8 cm |
| **Show: Pressure** | How hard it is held against the body |
| **Walk**, **Wind** | Sets the wearer walking, and blows at them from the front |
| **Cut open** | Takes away the cloth in front of a line that you move back through the body |

With nothing chosen, the tag has what concerns the whole garment:

- **Cloth**: eleven to start from, each with its weight, thickness, stretch both ways, firmness and stiffness. A garment can use several, each with
  a colour of its own. The numbers are typical ones. For a cloth you have, set its weight and stretch from the supplier’s sheet.
- **Sewing**: **Sew up what fits together** finds the seams of a pattern that came without them. Look them over: it goes by how long edges are and how close
  they lie on the body. **Put on again** sews the garment afresh from flat pieces, after you pulled at it for instance.
  **Wear another garment over it…** puts a second one on top.
- **Worn by**: ten bodies, or measurements of your own, in one of several poses or your own. Below that is how far it is round the garment,
  and how much more than the body.
- **Sizes**: add them, name them, and choose one to see it worn. How a point moves from one size to the next is set on the point.
- **Before you cut** lists what is not sewn and where two sides of a seam differ in length, and how much cloth it takes.

Choose a part and the tag has what can be done with it:

- **A piece**: where it is worn, which layer it is in, its cloth, grain and print areas. It can be filled like a quilted jacket, made stiffer, turned,
  widened, given a lining, left out for a while, or held as it hangs while you change the rest.
- **An edge**: its length, elastic, tape and hem; thread, binding or cord along it; darts, pleats, and more cloth let in where you pressed it.
- **A line on a piece**: a fold, or a place to cut the piece in two. A closed line can be cut out, or become a patch or a pocket.
- **A seam**: turn it, fold it, make a zip of it, leave it open for now, or make one piece of the two.
- **A button**: its size and colour, or a snap instead.

To draw after a photo or a scan, press **Draw** and then **Put a picture underneath…** in the tag.

**Print on it** goes back to the artwork: the garment is a product like any other, in every view and every export. Platen then
sews it once more, finely, which takes a few seconds.

### Taking the pattern along

**Export the pattern**, or tick **Patterns** when you export everything. There is

- a **DXF** with all sizes, in the AAMA way that cutting machines and pattern programs read,
- a **PDF** to print at home in the size you are looking at. Print it at 100%, measure the square on the first page, and glue the sheets,
- a cutting layout for every cloth, 150 cm wide, as an **SVG** at true size,
- the garment as a 3D model in metres, as **GLB**, **USD** and **OBJ**, for Blender and other 3D programs.

**Export it walking** writes a GLB in which the garment moves through one round of steps, over and over.

Platen also opens DXF patterns: press **Open a pattern file…**, or drop one on the window. Pieces come in with their names, grain, inner
lines and seam allowance. Of a file with many sizes it takes the middle one, and the seams are yours to sew, since DXF has no place for
them.

A pattern that looks right here is not yet a garment that fits. Sew one before you cut a hundred.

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

- **Pattern**: for garments you sew yourself, see [above](#sewing-a-garment).
- **3D**: the product as worn.
- **Flat**: the sewing pattern, for judging the design without folds. You can edit here too.
- **Colours**: every garment colour you sell. **Colour wheel** at the bottom left chooses which those are.
- **Sizes**: every size at one scale. The print stays the same size on all of them, as it will when printed.

- **Designer**: designs made for you, see [above](#have-one-designed-for-you).

Press any picture in Colours, Sizes or Designer to continue with that one.

## Colours

Press **Colour wheel** at the bottom left to change the colour of the product. At the top are the colours blanks are commonly sold
in. Press each one you will sell.

Under them is the wheel, to mix your own: drag on the ring for the hue and in the square for how pale or dark it is. The
garment changes as you drag. Or type or paste a code such as `#1D3557` in the field below. **Mix another** adds a second
colour of your own, **Remove** takes the current one away. Ask your supplier whether they can dye cloth in a mixed colour, or use
the All-over method, which prints the garment colour too.

The same wheel is under **Backdrop**, and behind every ink of a screen print.

## Orders

Press **Order…**, next to the sizes, and type how many you want of each colour and size. Put in what your shop asks for a blank garment, for printing one, and
once for the whole run (screens, setting up, delivery), and Platen says what it comes to, what each one costs you, and, if you
sell them, after how many it has paid for itself. The numbers of pieces go on the spec sheet for the shop. The money does not.

## Exporting

Press **Export** and tick what you need. Everything goes to a new folder under `Exports`, so nothing is overwritten.

- **Mockups**: each product, colour and printed side, plus one at an angle and a sheet comparing the colours. Square,
  or taller for a post or a story. “Like a photo” lights them as a studio would, with soft shadows and the weave of the cloth, which
  takes a second or two for each; without it they look as they do on screen. “Worn by someone” adds a picture of
  every garment and colour on a person of its size. The garment is sewn and put on for that, which takes a while.
  “No background” makes transparent PNGs.
- **To share**: for each product, a page that anyone can open in a browser to turn it round and try its colours, and a moving picture for chats and
  posts. The page is one file and works without a connection. Some phones show attached pages as a still picture; there, send the
  moving one.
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
