# A tailor that learns by sewing

Show it a garment and tell it who is to wear it, and it works out the pattern for that person: which of twelve styles to
cut, and up to twelve measurements in centimetres. It cuts, sews and hangs its attempt on them in Platen's own cloth
simulator, looks at how that differs from what it was shown, and alters it, as a tailor does between fittings.

There is no language model in it and nothing is sent anywhere. It has two parts:

- **Eyes**: [DeFM](https://huggingface.co/leggedrobotics/defm) from ETH Zurich's Robotic Systems Lab, a model that
  legged robots use to make sense of depth. This is its smallest version, 3 million weights in 12 MB, under Apache 2.0.
  It is used as published and is not trained further.
- **Hands**: a small network, trained here, 2.7 million weights. It looks at the garment to make and at its own attempt, is
  told the wearer's height, chest, waist, hips and bust, and says what to cut or what to alter.

What it sees is depth, as from a robot's camera: three pictures of 128 × 128 points, from the front, the back and the
wearer's left. Each point is a distance and has no colour.

## How it learns

1. **Gather.** The simulator sews garments at random, about 35 a second on an M3, and keeps how they look.
2. **Copy.** It looks at those and guesses what they were cut to. The simulator cut them, so the answers are free. After
   this it can copy a garment for the mannequin it was made on, and knows nothing about anyone else.
3. **Practise** (reinforcement learning, PPO). It is shown a garment on the mannequin and has three goes at making it for
   someone who is not the mannequin. How to cut it for them is written down nowhere. Its only teacher is how alike the
   garment hangs on both, once the simulator has carried it from one body to the other. Half the time parts of the
   picture are covered up, or a whole view is missing.

At every fitting it makes four attempts, two of them the opposite of the other two, and learns only from which came out
better. Comparing with attempts at other garments does not work: some garments are far harder than others, and that
drowns out everything else.

The score is 1 when both garments hang the same and falls as they come apart; ten centimetres apart everywhere is 0.
The same garment cut a few millimetres differently folds differently and scores about 0.87, so that is as good as it gets.

## Train it yourself

You need a Mac or a PC with a graphics card, Python with `torch`, `torchvision`, `timm`, `omegaconf` and `numpy`, the
[code](https://github.com/leggedrobotics/defm) of DeFM and its `defm_efficientnet_b0.pth`.

```bash
cargo build --release --example gym --config profile.release.panic='"unwind"'
cd training
python train.py gather --work work --n 16000
python train.py copy --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth
python train.py rl   --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth
python train.py test --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth --n 512
```

`target/release/examples/gym --make NAME STYLE CM…` sews one garment as finely as the app does. After the twelve
measurements it takes the wearer's five, if it is not for the mannequin. It writes `NAME.json`,
which the Pattern tab opens, and `NAME.png`, a picture of it. `--styles` lists the styles and their measurements.

One thing to know about the published weights: the layers behind two of DeFM's three detail maps, P3 and P5, are all
zero, so those maps are the same for every picture. `eyes` in `training/tailor.py` takes what goes into P3's layer
instead, which is trained, and refuses to start if the model gives the same answer to two different pictures.
