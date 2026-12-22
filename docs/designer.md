# A designer that learns what you like

Give it a folder of pictures of clothes you like. It designs hoodies in that spirit, covers them in its own artwork, and
practises until its work suits the pictures better. It is an experiment and not in the app yet, but what it makes opens in
the app.

There is no language model in it and nothing is sent anywhere. It never copies from the pictures: they are only used to
give marks.

## Its parts

- **A drawing kit** ([`training/art.py`](../training/art.py)). Seven kinds of scenery that cover a whole hoodie and run on
  over the seams: hills in patterned cloth, maps, marbled paint, rolling surf, engraved mountains, clouds over peaks, and
  patchwork. Seven subjects for the front and the back: peonies, koi, a snake, a moth, the moon, the sun, and flowering
  branches. A moon can have a whole landscape in it. And patches: scraps of other cloth with frayed edges and a picture on
  them, stitched on as a few in a corner, a row or a whole panel. A row or a panel never covers a picture. All of it is worked
  out by rule, so nobody else's picture is in it, and it can be drawn at any size.
- **A judge** ([`training/taste.py`](../training/taste.py)).
  [Marqo-FashionSigLIP](https://huggingface.co/Marqo/marqo-fashionSigLIP) (Apache 2.0), a small picture-and-words model
  trained on fashion, used as published. It gives three marks: how much a hoodie is like the pictures, whatever its
  colours; how much work it looks like; and how good it looks.
- **A designer** ([`training/design.py`](../training/design.py)), a small network of 77,000 weights, trained here. It is
  asked for some scenery, light or dark, and patches or none, and decides the rest: subjects, size, which colours go
  together, what is stitched, which cut.

## How it practises

Platen draws every design on a hoodie, front and back, and the judge marks it. The designer becomes more likely to do again
whatever came out better than its other answers to the same request ([advantage-weighted
regression](https://arxiv.org/abs/1910.00177)). Looking like work counts double: practising without that, it left out
patches and detail, because a clean picture is easy to like. Doing what it has done before costs marks, or it would draw one
hoodie for ever.

## Can the judge be trusted?

Seven of the first pictures show a kind of scenery that the kit can draw too. Shown the photo, the judge picked the right
one of eight kinds of our own hoodies six times out of seven. Without colours the right one came 1.7th of eight on average,
where guessing gives 4.5th. It puts plain hoodies last for effort, and muddled ones last for looks.

It is still a small model with fifteen pictures to go by. It knows nothing of what you dislike, and it marks its own pupil,
so good marks are a reason to look at a hoodie and no more than that.

## How well it does

![Six hoodies it designed, front and back](images/designer.jpg)

These are six of the sixteen it put forward after its last practice, chosen by eye. It was asked for 288 hoodies, three for
every kind of scenery, lightness and use of patches, and as many were drawn by chance for the same requests. Marks are in
standard deviations above chance.

| | Like the pictures | Looks like work | Looks good | Better than the one by chance |
| --- | --- | --- | --- | --- |
| By chance | 0.00 | 0.00 | 0.00 | |
| After practice | +0.48 | +0.46 | +0.50 | 82% |
| With patches moved off the pictures, not practised again | +0.36 | +0.43 | +0.37 | 76% |

The last row is how it is now. The judge liked it better when rows of patches lay across the pictures; to a person that looked
like a mistake. An earlier designer, for which work did not count double and patches were not asked for, beat chance 90% of
the time by leaving patches out.

Practice was 2,688 hoodies and took half an hour on a base M3 MacBook. What it learned is in `training/designer.pt`; copy it
into `work` to use it without practising.

What to know before relying on it:

- All of this is its own judge's opinion. Nobody has been asked yet which they would wear.
- Fine lines on a few designs run together from a distance, most of all in the engraved mountains.
- It was run once, with one set of pictures. Nothing has been printed.

## Try it

```bash
cargo build --release --example gym --config profile.release.panic='"unwind"'
cd training
python design.py practise --model path/to/marqo-fashionSigLIP --liked path/to/pictures --cuts path/to/hoodies --work work
python design.py show     --model path/to/marqo-fashionSigLIP --liked path/to/pictures --cuts path/to/hoodies --work work --out out
python design.py keep     --out out --which 1,4 --projects ~/Platen
```

`hoodies` holds the cuts: `cropped.json` and `oversized.json` from `gym --make`, and the app's own is found by its name.
Crop screenshots to the clothes first. `show` leaves the best of its work in `out`, and `keep` turns the ones you name into
projects that open in Platen, with artwork at 100 dots an inch.
