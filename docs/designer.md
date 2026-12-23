# The designer

Press **Designer** in Platen and it draws six pieces for the garment in front of you. This page is about how it does that, how well,
and how it learns your taste. How to use it is in the [guide](guide.md#have-one-designed-for-you).

There is no language model in it, and nothing is sent anywhere. It runs on your computer. What it has learned about designing is
120 kB, and what it needs to foresee what you will like is 180 kB. Only looking at your pictures takes more: 50 MB, fetched the first time you show it some.

![Six hoodies it designed, front and back](images/designer.jpg)

## Its parts

- **A drawing kit** ([`src/designer/kit.rs`](../src/designer/kit.rs)). Six scenes that can run all the way round a garment and on
  over the seams: hills, a mountain, the sea, a map, wind and reeds. Nineteen subjects that stand by themselves: the moon, a
  branch, peonies, koi, a moth, a snake, cranes, a lily, a swallow, planets, a garland, a lotus, irises, butterflies, a flock, wings,
  eyes, the sun and a face. All of it is worked out by rule, so nobody else’s picture is in it. It draws lines
  and shapes, so it is sharp at any size and every part can be opened in an editor.
- **A face that is nobody’s** ([`src/designer/face.rs`](../src/designer/face.rs)). Some thirty round shapes that run into each other, lit from one side like a statue.
  The sun has the same one.
- **Dots and squares.** What is large on a back can be printed solid, in dots that are as large as the ink is strong, or in even squares.
- **Rules that make it stand out without shouting** ([`src/designer.rs`](../src/designer.rs)). One idea on a garment, in solid shapes, with plain cloth
  around it. One ink, bone or coal, whichever shows, and at most one more colour: rust, old gold, blood, verdigris, ink blue, dried
  rose or cobalt. Backs are bolder than fronts: a subject may stand on a disc or a tall panel, or be cut out of one so that the cloth
  draws it. Eighteen quiet cloths. Patches are one or two small scraps, and never on top of the picture.
- **A network** of 29,000 weights, in `assets/designer.bin`. You say what it is about, how light the cloth is, and whether there are patches.
  It decides the rest, one thing after another: the cloth, the ink, front or back, what is behind it, how large, how fine, how
  heavy, and solid or in dots.
- **A judge** ([`training/taste.py`](../training/taste.py)), needed only for practice.
  [Marqo-FashionSigLIP](https://huggingface.co/Marqo/marqo-fashionSigLIP) (Apache 2.0) is a small picture-and-words model trained on fashion, used as
  published. It marks how much a hoodie is like a folder of pictures you like, whatever its colours; whether it is over the top; how
  much it looks like art and not a blank; and how good it looks. A fifth mark is measured without it: how far the art is from the
  colour of the cloth when the picture is too small to see lines, as from across a room. The model cannot be asked that. It called
  faint drawings striking.

## Your taste

Show it pictures you like ([how](guide.md#show-it-what-you-like)) and it designs for you instead of for anybody.

1. **Cutting out.** A screenshot of a page is taken apart into the pictures on it. What the page itself is made of, text and buttons, is left behind.
2. **Looking.** The seeing half of the judge below turns each picture into 768 numbers, without its colours. Clothes are looked at twice: all of them, and the part
   with the print. It also tells clothes and art from anything else, and leaves that out.
3. **Foreseeing.** Comparing a design with your pictures would mean drawing it and looking at it, which takes some two tenths of a second. For hundreds that is far too
   slow, so it was done beforehand: 4,096 hoodies were drawn and looked at once, and a small network learned to tell from the decisions behind
   a design what it will look like. On hoodies it had not met, it gets 72% of what tells them apart.
4. **Choosing.** For six hoodies it thinks of 384, and foresees them all. Each of the six is chosen with one of your pictures in mind, on top of how
   well it suits the rest. So what you have many of comes up often, and nothing comes up every time.

**Does it work?** Six made-up people like one thing each: flowers, faces, birds, mountains, butterflies or the sea. Each showed the app about ten pictures. The
full judge then marked what it chose, on the finished drawings, by ten other pictures of theirs that the app never saw.

| Designed for | Better than what anybody gets | Marks above anybody’s |
| --- | --- | --- |
| Flowers | 88% | +1.55 |
| Faces | 86% | +1.58 |
| Birds | 86% | +1.72 |
| Mountains | 92% | +2.21 |
| Butterflies | 80% | +1.57 |
| The sea | 84% | +1.46 |

All six liked their own hoodies best, more than those made for any of the others. The people are made up, though, and the same judge sorted their pictures and gave the marks.

### Why it is quick

People who run large models for a living agree on a few things, and they hold for a small one on a laptop:

- **Do the slow part before anybody waits.** The techniques that last
  [move work from running a model into training it](https://ai.engineer/talks/75ckHC2LU_0-whats-new-in-inference-engineering). Hence the foreseeing.
- **Make it smaller, and measure what that costs.** The eye was 372 MB. Each weight is now a whole number of steps, rounded so that the errors
  cancel out ([GPTQ](https://arxiv.org/abs/2210.17323)), with steps of its own for each matrix. What it sees is still 99.4% the same on pictures it was not tuned to, and
  98.1% at worst. [The rule of thumb](https://www.baseten.co/inference-engineering/book/06-modalities/embedding-models/) is 99%. Leaving out whole layers ruined it.
- **Run it where it runs well everywhere.** Fast code for one graphics chip
  [is often slow on another](https://arxiv.org/abs/2610.17321). So it runs on the processor: with Apple’s own library on a Mac, and a Rust one elsewhere, which took 2.6 times as long on the same Mac.
- **Look at each picture once.** What was seen is kept.
- **Measure what a person notices.** It uses half of the processor, on threads of its own, so the window stays free.

| On a base M3 MacBook | |
| --- | --- |
| 53 screenshots with some 300 pictures on them, in the background | 20 s |
| The longest the window took over a frame meanwhile | 8 ms, and once 21 ms as it finished |
| Opening a taste of 300 pictures | 14 ms |
| Thinking of 384 designs and choosing six | 8 ms |
| After that, until the first of them is drawn, and the sixth | 6 ms, 58 ms |

`training/shrink.py` packs the eye and `training/foresee.py` teaches the foreseeing.

## How it practises

Platen draws every design on a hoodie, front and back, and the judge marks it. The network becomes more likely to do again
whatever came out better than its other answers to the same request ([advantage-weighted
regression](https://arxiv.org/abs/1910.00177)). Doing what it has done before costs marks, or it would draw one hoodie for ever.
The pictures are only used to give marks. Nothing is copied from them, and they are not in the app.

## How well it does

The app was asked for 300 hoodies, two for every subject, lightness and use of patches. As many were drawn by chance, with the
same kit and the same rules, for the same requests. Marks are in standard deviations above chance.

| Like the pictures | Calm | Art | Looks good | Stands out | Better than the one by chance |
| --- | --- | --- | --- | --- | --- |
| +0.35 | +0.29 | +0.74 | +0.72 | +0.58 | 86% |

Practice was 4,480 hoodies, 17 minutes on a base M3 MacBook. The pictures above were chosen by eye.

More pictures did not make it choose better by themselves. The one before this learned from 40 pictures and this one from 162. On the
17 subjects that both know, the new judge prefers this one 51% of the time, which is a draw: it is calmer (+0.21 against +0.12) and
stands out less (+0.56 against +0.74). What the pictures did show is what it could not draw. The eight newest subjects, and the dots, come from that.

A test draws every subject on dark, faded and pale cloth, with and without patches, and puts each on all four garments. Platen’s own
check for printing must find nothing that would ruin it.

What to know before relying on it:

- Much of the calm comes from the rules, and all the marks are its own judge’s opinion. Nobody has been asked yet which they would wear.
- The judge went by 162 pictures that one person likes, most of them from pages of suggestions rather than picked one by one. It knows what they like and not what they dislike.
- It practised on hoodies only. T-shirts, long sleeves and sweatshirts get the same designs, fitted to them.
- Nothing has been printed yet.

## Teach it to design differently

Showing it pictures changes what it chooses. To change how it designs in the first place, let it practise again. You need Python with `torch`, `timm`, `tokenizers`, `safetensors` and `pillow`, the judge from the link above, and a folder of pictures of
clothes you like. Crop screenshots to the clothes first. Posters, paintings and other art you like can go in as well: begin their names with
`art`, so that they are compared with what is on a hoodie and not with the whole of it.

```bash
cargo build --release --example gym --config profile.release.panic='"unwind"'
cd training
python design.py practise --model path/to/marqo-fashionSigLIP --liked path/to/pictures --work work
cp work/designer.bin ../assets/designer.bin
cd .. && cargo build --release --example gym --config profile.release.panic='"unwind"' && cd training
python design.py show --model path/to/marqo-fashionSigLIP --liked path/to/pictures --out out
```

`show` prints the marks and leaves pictures of the best in `out`. Then let `training/foresee.py` look at what it designs now, and build Platen as usual.
