# The designer

Press **Designer** in Platen and it draws six pieces for the garment in front of you. This page is about how it does that, how well,
and how to teach it your own taste. How to use it is in the [guide](guide.md#have-one-designed-for-you).

There is no language model in it, and nothing is sent anywhere. It runs on your computer, and all it has learned is 100 kB.

![Six hoodies it designed, front and back](images/designer.jpg)

## Its parts

- **A drawing kit** ([`src/designer/kit.rs`](../src/designer/kit.rs)). Six scenes that can run all the way round a garment and on
  over the seams: hills, a mountain, the sea, a map, wind and reeds. Eleven subjects that stand by themselves: the moon, a
  branch, peonies, koi, a moth, a snake, cranes, a lily, a swallow, planets and a garland. All of it is worked out by rule, so nobody else’s picture is in it. It draws lines
  and shapes, so it is sharp at any size and every part can be opened in an editor.
- **Rules that make it stand out without shouting** ([`src/designer.rs`](../src/designer.rs)). One idea on a garment, in solid shapes, with plain cloth
  around it. One ink, bone or coal, whichever shows, and at most one more colour: rust, old gold, blood, verdigris, ink blue, dried
  rose or cobalt. Backs are bolder than fronts: a subject may stand on a disc or a tall panel, or be cut out of one so that the cloth
  draws it. Eighteen quiet cloths. Patches are one or two small scraps, and never on top of the picture.
- **A network** of 26,000 weights, in `assets/designer.bin`. You say what it is about, how light the cloth is, and whether there are patches.
  It decides the rest, one thing after another: the cloth, the ink, front or back, what is behind it, how large, how fine and how
  heavy.
- **A judge** ([`training/taste.py`](../training/taste.py)), needed only for practice and not part of the app.
  [Marqo-FashionSigLIP](https://huggingface.co/Marqo/marqo-fashionSigLIP) (Apache 2.0) is a small picture-and-words model trained on fashion, used as
  published. It marks how much a hoodie is like a folder of pictures you like, whatever its colours; whether it is over the top; how
  much it looks like art and not a blank; and how good it looks. A fifth mark is measured without it: how far the art is from the
  colour of the cloth when the picture is too small to see lines, as from across a room. The model cannot be asked that. It called
  faint drawings striking.

## How it practises

Platen draws every design on a hoodie, front and back, and the judge marks it. The network becomes more likely to do again
whatever came out better than its other answers to the same request ([advantage-weighted
regression](https://arxiv.org/abs/1910.00177)). Doing what it has done before costs marks, or it would draw one hoodie for ever.
The pictures are only used to give marks. Nothing is copied from them, and they are not in the app.

## How well it does

The app was asked for 306 hoodies, three for every subject, lightness and use of patches. As many were drawn by chance, with the
same kit and the same rules, for the same requests. Marks are in standard deviations above chance.

| Like the pictures | Calm | Art | Looks good | Stands out | Better than the one by chance |
| --- | --- | --- | --- | --- | --- |
| +0.18 | +0.18 | +0.56 | +0.53 | +0.65 | 85% |

Practice was 3,168 hoodies on a base M3 MacBook. The pictures above are six of the twelve it put forward, chosen by eye. An
earlier one was calmer (+0.50) and too quiet for the person whose pictures it learned from, so this one is marked more for standing out.

A test draws every subject on dark, faded and pale cloth, with and without patches, and puts each on all four garments. Platen’s own
check for printing must find nothing that would ruin it.

What to know before relying on it:

- Much of the calm comes from the rules, and all the marks are its own judge’s opinion. Nobody has been asked yet which they would wear.
- The judge went by forty cuttings from the pictures of one person. It knows what they like and not what they dislike.
- It practised on hoodies only. T-shirts, long sleeves and sweatshirts get the same designs, fitted to them.
- Nothing has been printed yet.

## Teach it your own taste

You need Python with `torch`, `timm`, `tokenizers`, `safetensors` and `pillow`, the judge from the link above, and a folder of pictures of
clothes you like. Crop screenshots to the clothes first.

```bash
cargo build --release --example gym --config profile.release.panic='"unwind"'
cd training
python design.py practise --model path/to/marqo-fashionSigLIP --liked path/to/pictures --work work
cp work/designer.bin ../assets/designer.bin
cd .. && cargo build --release --example gym --config profile.release.panic='"unwind"' && cd training
python design.py show --model path/to/marqo-fashionSigLIP --liked path/to/pictures --out out
```

`show` prints the marks and leaves pictures of the best in `out`. Then build Platen as usual, and the Designer tab has your taste.
