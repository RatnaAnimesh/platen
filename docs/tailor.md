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
3. **Practise.** It is shown a garment on the mannequin and has to make it for someone who is not the mannequin. How to cut
   it for them is written down nowhere, so the simulator has to teach it:
   - It cuts and sews its best guess for that person.
   - A solver goes on from there. It sews 24 small variations, sees what every measurement does to the whole picture, and
     works out the change that brings the garment closest to the one that was shown (Gauss-Newton).
   - It learns that answer. Next time its guess is better, so the solver starts nearer and its answers get better too.

   Half the time parts of the picture are covered up, or a whole view is missing. The solver always sees everything.

This way of practising comes from people with the same problem elsewhere. Refitting patterns by solving for them is from
[Wang 2018](https://wanghmin.github.io/publication/wang-2018-rfs/Wang-2018-RFS.pdf) and [Dress
Anyone](https://arxiv.org/abs/2405.19148), which need minutes for a garment. Letting a slow solver teach a fast network is how robots
learn in [guided policy search](https://arxiv.org/abs/1504.00702), and a teacher who sees more than the pupil is how
[walking robots](https://arxiv.org/abs/2010.11251) learn to cope with bad eyesight.

`train.py rl` is the plain way, by score alone (reinforcement learning, PPO): four attempts at every fitting, two of them the
opposite of the other two, learning from which came out better. It works and is slower, see below.

The score is 1 when both garments hang the same and falls as they come apart; ten centimetres apart everywhere is 0.
The same garment cut a few millimetres differently folds differently and scores about 0.87 on the mannequin, so that is as
good as it gets there. On someone else nothing can hang quite the same, and the solver stops getting better at about 0.82.

## How good it is

Tested on 256 garments it had never seen, for 20 people it had never met:

| | Score |
| --- | --- |
| The same pattern, not altered | 0.733 |
| After copying only, best of three fittings | 0.743 |
| Practised by score alone (35,000 garments sewn), best of three | 0.768 |
| Practised with the solver (89,000 garments sewn), first go | 0.761 |
| The same, best of three | 0.778 |
| The same with parts of the picture covered, best of three | 0.761 |
| Let out by tape measure, by someone who knows the real pattern | 0.780 |

So from pictures alone it cuts about as well as a tape measure does with the pattern in hand. It names the right one of
the twelve styles every time, and 96% of the time when parts are covered.

![Seven garments on the mannequin, the same cut on another person, and what the tailor cut for that person](images/tailor.jpg)

*Seven garments and seven people it had not met, not picked by hand: five came closer, the T-shirt and the joggers did not.*

The solver can also go on from its best fitting. On the first 48 of those garments, where the tape measure gets 0.771:

| Sewn for each garment | 3 | 33 | 63 | 93 |
| --- | --- | --- | --- | --- |
| Score | 0.770 | 0.802 | 0.813 | 0.821 |

At 35 garments a second, 30 more take about a second. After 90 it hardly matters where the solver started, so the network
saves time rather than finding something the solver would not.

What is not good yet:

- It learned to cut well at the first go, not to correct itself: its second and third fittings are no better on average.
- Practising for other people cost it a little at what it knew. For the mannequin it went from 0.868 to 0.849, and on the
  app's own patterns, which it never practised on, from 0.870 to 0.849.
- This is one training run with one seed, scored by the same simulator it practised in. Nothing has been sewn for real.

## Train it yourself

You need a Mac or a PC with a graphics card, Python with `torch`, `torchvision`, `timm`, `omegaconf` and `numpy`, the
[code](https://github.com/leggedrobotics/defm) of DeFM and its `defm_efficientnet_b0.pth`.

```bash
cargo build --release --example gym --config profile.release.panic='"unwind"'
cd training
python train.py gather --work work --n 16000
python train.py copy  --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth
python train.py learn --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth --n 64 --turns 45
python train.py test  --work work --defm path/to/defm --weights path/to/defm_efficientnet_b0.pth --n 512
```

What it knows after all this is in `training/hands.pt`. Copy it into `work` and give `--which hands.pt` to test it.

`target/release/examples/gym --make NAME STYLE CM…` sews one garment as finely as the app does. After the twelve
measurements it takes the wearer's five, if it is not for the mannequin. It writes `NAME.json`,
which the Pattern tab opens, and `NAME.png`, a picture of it. `--styles` lists the styles and their measurements.

One thing to know about the published weights: the layers behind two of DeFM's three detail maps, P3 and P5, are all
zero, so those maps are the same for every picture. `eyes` in `training/tailor.py` takes what goes into P3's layer
instead, which is trained, and refuses to start if the model gives the same answer to two different pictures.
