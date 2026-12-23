//! What the designer can draw: one thing at a time in solid shapes, with one ink and one other colour. It stands out because
//! nothing around it does.

use super::face::Head;
use super::pen::{Grid, Noise, Pen, Rng, brush, circle, polar, sharp, through, ways};
use crate::print::hex;
use glam::{Vec2, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub type Rgb = [u8; 3];

pub struct Inks {
    pub cloth: Rgb,
    pub line: Rgb,
    /// The sun, and other places to look at first.
    pub accent: Rgb,
    /// What a subject is filled with.
    pub body: Rgb,
    /// What shows on that.
    pub mark: Rgb,
    /// A disc or panel behind a subject.
    pub ground: Rgb,
}

/// How something is to be drawn, each from 0 to 1.
#[derive(Clone, Copy)]
pub struct Manner {
    pub rise: f32,
    pub scale: f32,
    pub fine: f32,
}

/// Where a scene goes: the part of the sheet it may fill, how high it comes up, where its ground is, and how large its hills
/// and waves are.
#[derive(Clone, Copy)]
pub struct Place {
    pub lo: Vec2,
    pub hi: Vec2,
    pub top: f32,
    pub low: f32,
    pub unit: f32,
}

pub struct Kit {
    pub pen: Pen,
    pub rng: Rng,
    pub inks: Inks,
    pub how: Manner,
    /// A plain line, cm.
    pub wide: f32,
    /// In how many tones to paint what has light and shade.
    pub tones: usize,
    noise: Noise,
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Numbers from one to another in even steps, both ends included.
fn along(from: f32, to: f32, step: f32) -> impl Iterator<Item = f32> + Clone {
    let n = ((to - from).abs() / step).ceil().max(1.0) as usize;
    (0..=n).map(move |i| lerp(from, to, i as f32 / n as f32))
}

/// The same outline, ending where it began.
fn shut(line: &[Vec2]) -> Vec<Vec2> {
    line.iter().copied().chain([line[0]]).collect()
}

pub fn block(lo: Vec2, hi: Vec2) -> Vec<Vec2> {
    sharp(&[lo, vec2(hi.x, lo.y), hi, vec2(lo.x, hi.y)])
}

impl Kit {
    pub fn new(pen: Pen, mut rng: Rng, inks: Inks, how: Manner, wide: f32) -> Self {
        Self { pen, noise: Noise::new(&mut rng), rng, inks, how, wide, tones: 3 }
    }

    /// From the cloth, at 0, to the ink, at 1.
    fn shade(&self, t: f32) -> Rgb {
        mix(self.inks.cloth, self.inks.line, t)
    }

    fn tone(&self, t: f32) -> String {
        hex(self.shade(t))
    }

    /// Whether the ink is darker than the cloth, so that it has to stand for shade and not for light.
    fn pale(&self) -> bool {
        self.inks.line[1] < self.inks.cloth[1]
    }

    fn body(&self, t: f32) -> Rgb {
        mix(self.inks.cloth, self.inks.body, t)
    }

    /// Low enough on the cloth, and near enough to its middle, to look round.
    fn sun(&mut self, at: Place, y: f32, r: f32) -> Vec2 {
        let p = vec2(self.rng.within(-9.0, 9.0) * at.unit, y);
        self.pen.fill(&[circle(p, r)], &hex(self.inks.accent));
        p
    }

    fn at(&self, x: f32, y: f32, octaves: u32) -> f32 {
        self.noise.at(vec2(x, y), octaves)
    }

    /// Outlines for a line as thick as it is dark there, broken where there is nothing to show.
    fn engrave(&self, line: &[Vec2], most: f32, dark: impl Fn(Vec2) -> f32) -> Vec<Vec<Vec2>> {
        let thick: Vec<f32> = line.iter().map(|p| dark(*p).min(1.0) * most).collect();
        let mut out = vec![];
        let mut from = 0;
        for i in 0..=line.len() {
            if i == line.len() || thick[i] < self.wide * 0.4 {
                if i > from + 3 {
                    let n = (i - from - 1) as f32;
                    let here = &thick[from..i];
                    out.push(brush(&line[from..i], |t| {
                        // It comes to a point at both ends.
                        here[(t * n).round() as usize] * ((t.min(1.0 - t) * n) / 2.0).clamp(0.25, 1.0)
                    }));
                }
                from = i + 1;
            }
        }
        out
    }

    // --- Scenes --------------------------------------------------------------------------------

    /// Hills behind hills, a few of them in patterned cloth.
    pub fn hills(&mut self, at: Place) {
        let (n, u, w) = (4 + (self.how.fine * 2.9) as usize, at.unit, self.wide);
        let long = (20.0 + 20.0 * self.how.scale) * u;
        let first = self.rng.below(6);
        let kinds = [first, (first + 1 + self.rng.below(5)) % 6];
        let plain = self.rng.below(2);
        let r = (4.5 + 3.0 * self.how.scale) * u;
        self.sun(at, at.top + r, r);
        for k in 0..n {
            let near = k as f32 / (n - 1) as f32;
            let base = lerp(at.top + 14.0 * u, at.low - 6.0 * u, near);
            let ridge: Vec<Vec2> = along(at.lo.x - 2.0, at.hi.x + 2.0, 0.9 * u)
                .map(|x| {
                    let rough = self.at(x / long * 3.0, 3.3 * k as f32 + 50.0, 2);
                    vec2(x, base - (13.0 * self.at(x / long, 7.7 * k as f32, 1) + 2.0 * rough) * u)
                })
                .collect();
            let mut land = ridge.clone();
            land.extend(sharp(&[vec2(at.hi.x + 2.0, at.hi.y + 2.0), vec2(at.lo.x - 2.0, at.hi.y + 2.0)]));
            let body = hex(self.body(0.06 + 0.3 * near));
            self.pen.fill(std::slice::from_ref(&land), &body);
            let (high, low) = ridge.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
            let paint = self.tone(0.55 + 0.4 * near);
            self.pen.within(std::slice::from_ref(&land));
            if k % 2 == plain {
                let p = (0.9 + 0.7 * self.how.scale) * u.max(0.6);
                let rows = ((low - high + 16.0 * u) / p) as usize;
                let rows: Vec<_> = (1..rows.min(24))
                    .map(|j| ridge.iter().map(|q| vec2(q.x, lerp(q.y, base, 0.02 * j as f32) + j as f32 * p)).collect())
                    .collect();
                self.pen.lines(&rows, w * 0.9, &paint);
            } else {
                let p = (3.0 + 2.2 * self.how.scale) * u.max(0.5);
                let to = vec2(at.hi.x, (low + 15.0 * u).min(at.hi.y));
                self.pattern(kinds[k / 2 % 2], vec2(at.lo.x, high), to, p, w * 0.9, &paint);
            }
            self.pen.free();
            let edge = self.tone(0.8 + 0.2 * near);
            self.pen.lines(&[ridge], w * 2.4, &edge);
        }
    }

    /// Patterns as they are printed, quilted and stitched all over the world.
    fn pattern(&mut self, kind: usize, lo: Vec2, hi: Vec2, p: f32, w: f32, paint: &str) {
        let mut out: Vec<Vec<Vec2>> = vec![];
        let rows = |step: f32| along(lo.y, hi.y, step).enumerate();
        match kind {
            // Seigaiha, the sea as rows of rings, each row in front of the one above.
            0 => {
                for (j, y) in rows(p / 4.0) {
                    let shift = if j % 2 == 0 { 0.0 } else { p / 2.0 };
                    for x in along(lo.x, hi.x, p).map(|x| x + shift) {
                        for r in [1.0_f32, 0.68, 0.36] {
                            // The two rings below it, half their size lower, hide the rest.
                            let from = ((r * r + 0.25) / (1.25_f32.sqrt() * 2.0 * r)).acos() - 0.5_f32.atan();
                            out.push(
                                along(PI + from, TAU - from, 0.5).map(|a| vec2(x, y) + polar(a, r * p / 2.0)).collect(),
                            );
                        }
                    }
                }
            }
            1 => {
                let dots = rows(p / 2.0).flat_map(|(j, y)| {
                    let shift = if j % 2 == 0 { 0.0 } else { p / 4.0 };
                    along(lo.x, hi.x, p / 2.0).map(move |x| circle(vec2(x + shift, y), w * 1.1))
                });
                return self.pen.strokes(&dots.collect::<Vec<_>>(), paint);
            }
            2 => {
                for (_, y) in rows(p / 3.0) {
                    out.push(along(lo.x, hi.x, p / 5.0).map(|x| vec2(x, y + (x / p * 2.6).sin() * p * 0.2)).collect());
                }
            }
            // Sashiko, little crosses that never touch.
            3 => {
                for (j, y) in rows(p * 0.7) {
                    let shift = if j % 2 == 0 { 0.0 } else { p * 0.35 };
                    for x in along(lo.x, hi.x, p * 0.7).map(|x| x + shift) {
                        let r = p * 0.16;
                        out.push(vec![vec2(x - r, y), vec2(x + r, y)]);
                        out.push(vec![vec2(x, y - r), vec2(x, y + r)]);
                    }
                }
            }
            // Rain.
            4 => {
                for x in along(lo.x, hi.x, p / 3.0) {
                    let mut y = lo.y + self.rng.part() * p;
                    while y < hi.y {
                        let long = p * self.rng.within(0.3, 1.1);
                        out.push(vec![vec2(x, y), vec2(x, y + long)]);
                        y += long + p * 0.35;
                    }
                }
            }
            // Running stitches in stepped rows.
            _ => {
                for (j, y) in rows(p / 3.0) {
                    for x in along(lo.x, hi.x, p).map(|x| x + (j % 4) as f32 * p / 4.0) {
                        out.push(vec![vec2(x, y), vec2(x + p * 0.55, y)]);
                    }
                }
            }
        }
        self.pen.lines(&out, w, paint);
    }

    /// One great mountain with snow in its gullies, and lesser ones beside it.
    pub fn mountain(&mut self, at: Place) {
        let u = at.unit;
        let high = at.low - at.top;
        let r = (high * 0.17).clamp(3.0 * u, 7.5 * u);
        let y = at.top + high * self.rng.within(0.05, 0.25);
        self.sun(at, y.max(at.top + r * 0.4), r);
        for (side, share) in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
            let less = if share == 1.0 { 1.0 } else { self.rng.within(0.42, 0.6) };
            let x =
                side * high * self.rng.within(0.85, 1.1) + if share == 1.0 { self.rng.about() * 2.0 * u } else { 0.0 };
            self.peak(vec2(x, at.top + high * (1.0 - less)), high * less, if share == 1.0 { 1.0 } else { 0.55 });
        }
        // Trees at its foot.
        let near = self.tone(0.85);
        let mut trees = vec![];
        for x in along(at.lo.x, at.hi.x, 2.6 * u) {
            let stand = self.at(x / (17.0 * u), 91.0, 2);
            if stand > -0.12 {
                let foot = at.low + (3.0 + 3.0 * self.at(x / (30.0 * u), 12.0, 1)) * u;
                let tall = (4.0 + 9.0 * (stand + 0.12)) * self.rng.within(0.7, 1.2) * u;
                let x = x + self.rng.about() * u;
                trees.push(self.pine(vec2(x, foot), tall));
            }
        }
        self.pen.strokes(&trees, &near);
    }

    fn peak(&mut self, top: Vec2, high: f32, strong: f32) {
        let odd = self.rng.part() * 90.0;
        let (lo, hi) = (top + vec2(-1.25 * high, -1.0), top + vec2(1.25 * high, high));
        let noise = &self.noise;
        let slope = |p: Vec2| {
            let d = p - top;
            let jag = noise.at(d / (high * 0.17) + odd, 4) * 0.2 * (0.4 + d.y / high);
            d.x / (d.y.max(0.05) * 1.12 + 0.35) + jag
        };
        let inside = |p: Vec2| (1.0 - slope(p).abs()).min((p.y - top.y) / 3.0);
        let snow = |p: Vec2| {
            let (q, v) = (slope(p), (p.y - top.y) / high);
            let rib = q + 0.5 * noise.at(vec2(v * 6.0 + odd, odd), 2) * (v + 0.3);
            let gully = noise.at(vec2(q * 5.5 + odd, v * 2.4 + odd), 3);
            (gully + 0.62 - 1.05 * v - if rib < 0.0 { 0.34 } else { 0.0 }).min(inside(p) * 4.0)
        };
        let step = (high / 130.0).max(0.12);
        let (body, white) = (Grid::new(lo, hi, step, inside).shapes(), Grid::new(lo, hi, step, snow).shapes());
        let foot = top + vec2(0.0, high);
        let (rock, ink) = (self.body(0.26 * strong), self.shade(strong));
        let paint = self.pen.fade(top, foot, &[(0.0, rock, 1.0), (0.55, rock, 1.0), (1.0, self.inks.cloth, 0.0)]);
        self.pen.fill(&body, &paint);
        let paint = self.pen.fade(top, foot, &[(0.0, ink, 1.0), (0.6, ink, 0.9), (0.95, ink, 0.0)]);
        self.pen.fill(&white, &paint);
    }

    fn pine(&mut self, foot: Vec2, tall: f32) -> Vec<Vec2> {
        let tiers = 5;
        let mut half = vec![vec2(0.0, -tall)];
        for k in 1..=tiers {
            let (y, r) = (k as f32 / tiers as f32, 0.2 * k as f32 / tiers as f32 * self.rng.within(0.85, 1.2));
            half.push(vec2(r, y - 1.0) * tall);
            half.push(vec2(r * 0.45, y - 1.03) * tall);
        }
        half.push(vec2(0.02, -0.05) * tall);
        half.push(vec2(0.02, 0.0) * tall);
        let left = half.iter().rev().map(|p| vec2(-p.x, p.y));
        sharp(&half.iter().copied().chain(left).map(|p| p + foot).collect::<Vec<_>>())
    }

    /// The sea in cut lines, as calm or as rough as it likes, with the moon lying on it.
    pub fn sea(&mut self, at: Place) {
        let (u, w) = (at.unit, self.wide);
        let r = (3.6 + 3.0 * self.how.scale) * u;
        let moon = self.sun(at, at.top + r, r);
        let far = at.top + 2.0 * r + self.rng.within(1.0, 4.0) * u;
        let deep = at.hi.y - far;
        let rows = (deep / (0.95 * u)) as usize;
        let paint = hex(self.inks.accent);
        let (mut faint, mut near, mut lit) = (vec![], vec![], vec![]);
        for j in 0..rows {
            let t = (j as f32 + 0.5) / rows as f32;
            let y = far + deep * t.powf(1.35);
            let swell = (0.5 + 4.6 * t) * u;
            let line: Vec<Vec2> = along(at.lo.x, at.hi.x, 0.7 * u)
                .map(|x| {
                    let p = vec2(x / ((9.0 + 24.0 * t) * u), y / (7.0 * u));
                    let roll = self.noise.at(p, 2);
                    // Peaks are sharper than troughs.
                    vec2(x, y - swell * (1.0 - (1.0 - roll).abs().powf(1.4)))
                })
                .collect();
            let wet = |p: Vec2| {
                let patch = self.at(p.x / (26.0 * u) + 5.0, p.y / (5.0 * u) + j as f32 * 0.31, 2);
                0.5 + 1.1 * patch + 0.12 * t
            };
            let glint = |p: Vec2| (1.0 - (p.x - moon.x).abs() / ((2.4 + 13.0 * t) * u)).max(0.0);
            let most = w * (1.0 + 2.4 * t);
            lit.extend(self.engrave(&line, most * 1.3, |p| {
                if glint(p) > (0.25 + 0.5 * self.at(p.x / (2.2 * u), j as f32 * 1.7, 1)).max(0.08) { 1.0 } else { 0.0 }
            }));
            let to = if t < 0.4 { &mut faint } else { &mut near };
            to.extend(self.engrave(&line, most, |p| wet(p) - 1.6 * glint(p)));
        }
        let (a, b) = (self.tone(0.62), self.tone(0.92));
        self.pen.strokes(&faint, &a);
        self.pen.strokes(&near, &b);
        self.pen.strokes(&lit, &paint);
    }

    /// A map of a place that is not there.
    pub fn map(&mut self, at: Place) {
        let (u, w) = (at.unit, self.wide);
        let long = (24.0 + 26.0 * self.how.scale) * u;
        let steps = 5.0 + 5.0 * self.how.fine;
        let noise = &self.noise;
        let land = Grid::new(at.lo, at.hi, 0.55 * u, |p| noise.at(p / long, 2) * steps);
        // It fades out towards the shoulders, or covers everything.
        let fades = self.how.rise < 0.6;
        let top = if fades { at.top - 14.0 * u } else { at.lo.y - 400.0 };
        let mut paint =
            |c: Rgb| self.pen.fade(vec2(0.0, top), vec2(0.0, top + 34.0 * u), &[(0.0, c, 0.0), (1.0, c, 1.0)]);
        let (thin, bold, high) =
            (paint(mix(self.inks.cloth, self.inks.line, 0.62)), paint(self.inks.line), paint(self.inks.accent));
        // The high ground is in colour.
        let hills = Grid::new(at.lo, at.hi, 0.55 * u, |p| noise.at(p / long, 2) - 0.44).shapes();
        self.pen.fill(&hills, &high);
        let levels = || (-12_i32..=12).filter(|l| (*l as f32).abs() < steps * 1.4);
        let find = |bold: bool| -> Vec<Vec<Vec2>> {
            let lines = levels().filter(|l| (l.rem_euclid(4) == 0) == bold).flat_map(|l| land.level(l as f32 + 0.013));
            // Specks say nothing.
            lines.filter(|l| l.len() > 14).collect()
        };
        self.pen.lines(&find(false), w, &thin);
        self.pen.lines(&find(true), w * 2.2, &bold);
        // Where the summits are.
        let mark = hex(self.inks.line);
        for _ in 0..90 {
            let p = vec2(self.rng.within(at.lo.x, at.hi.x), self.rng.within(at.top + 6.0 * u, at.hi.y));
            let here = |d: Vec2| self.noise.at((p + d * u) / long, 2) * steps;
            if here(Vec2::ZERO) > steps * 0.62
                && [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].iter().all(|d| here(*d * 3.0) < here(Vec2::ZERO))
            {
                let r = 1.0 * u.max(0.6);
                self.pen.fill(&[sharp(&[p + vec2(0.0, -r), p + vec2(r, r * 0.8), p + vec2(-r, r * 0.8)])], &mark);
            }
        }
    }

    /// Wind, or water, or hair: long strokes that never cross.
    pub fn wind(&mut self, at: Place) {
        let u = at.unit;
        let (apart, step) = ((0.72 + 0.4 * self.how.scale) * u, 0.6 * u);
        let long = (26.0 + 26.0 * self.how.scale) * u;
        let cell = apart * 0.72;
        let size = ((at.hi - at.lo) / cell).ceil() + 1.0;
        let mut taken = vec![0_u32; (size.x * size.y) as usize];
        let which = |p: Vec2| {
            let c = ((p - at.lo) / cell).floor();
            (c.cmpge(Vec2::ZERO).all() && c.cmplt(size).all()).then_some((c.y * size.x + c.x) as usize)
        };
        let flow = |k: &Self, p: Vec2| {
            let h = |p: Vec2| k.noise.at(p / long, 1) * long * 0.6 + p.y * 0.8;
            let e = 0.4 * u;
            let (x, y) = (h(p + vec2(e, 0.0)) - h(p - vec2(e, 0.0)), h(p + vec2(0.0, e)) - h(p - vec2(0.0, e)));
            vec2(y, -x).normalize_or(Vec2::X)
        };
        let mut bands: [Vec<Vec<Vec2>>; 5] = Default::default();
        // One streak of it is in colour.
        let streak = vec2(self.rng.within(-10.0, 10.0) * u, lerp(at.top, at.low, self.rng.within(0.35, 0.65)));
        let tries = ((at.hi.x - at.lo.x) * (at.hi.y - at.lo.y) / (apart * apart) * 0.22) as usize;
        for n in 1..=tries as u32 {
            let from = vec2(self.rng.within(at.lo.x, at.hi.x), self.rng.within(at.lo.y, at.hi.y));
            let calm =
                self.at(from.x / (46.0 * u) + 3.0, from.y / (30.0 * u), 1) + (at.top + 12.0 * u - from.y) / (30.0 * u);
            if calm > 0.0 || which(from).is_none_or(|c| taken[c] != 0) {
                continue;
            }
            let mut half = |sign: f32| {
                let (mut p, mut out) = (from, vec![]);
                for _ in 0..(38.0 * u / step) as usize {
                    p += flow(self, p) * step * sign;
                    match which(p) {
                        Some(c) if taken[c] == 0 || taken[c] == n => taken[c] = n,
                        _ => break,
                    }
                    out.push(p);
                }
                out
            };
            let (ahead, behind) = (half(1.0), half(-1.0));
            let line: Vec<Vec2> = behind.into_iter().rev().chain([from]).chain(ahead).collect();
            if line.len() > 9 {
                let most = apart * self.rng.within(0.34, 0.7);
                let band = (1.6
                    + 2.0 * self.at(from.x / (20.0 * u) + 9.0, from.y / (12.0 * u), 2)
                    + 0.4 * self.rng.about()) as usize;
                let band = if ((from - streak) / vec2(30.0, 5.0)).length() < u { 4 } else { band.min(3) };
                bands[band].push(brush(&line, |t| (most * (t * (1.0 - t) * 4.0).powf(0.6)).max(self.wide)));
            }
        }
        let [a, b, c, d] = [0.28, 0.5, 0.72, 1.0].map(|t| self.shade(t));
        for (band, paint) in bands.iter().zip([a, b, c, d, self.inks.accent]) {
            self.pen.strokes(band, &hex(paint));
        }
    }

    /// Tall grass at the hem, bent by one wind.
    pub fn reeds(&mut self, at: Place) {
        let (u, w) = (at.unit, self.wide);
        let lean = self.rng.sign() * self.rng.within(0.10, 0.34);
        let tall = (at.low - at.top) * 1.25;
        let r = (4.5 + 3.0 * self.how.scale) * u;
        self.sun(at, at.top + r, r);
        for near in [0.0, 0.5, 1.0] {
            let (mut blades, mut grains) = (vec![], vec![]);
            for x in along(at.lo.x - 8.0 * u, at.hi.x + 8.0 * u, (2.4 - 0.5 * near) * u) {
                let clump = self.at(x / (15.0 * u) + 20.0 * near, 40.0, 2);
                if clump < -0.32 {
                    continue;
                }
                let foot = vec2(x + self.rng.about() * 0.9 * u, at.low + 7.0 * u);
                let long = tall * (0.62 + 0.5 * clump - 0.16 * near) * self.rng.within(0.72, 1.12);
                let bend = lean * self.rng.within(0.5, 1.5);
                let line: Vec<Vec2> = along(0.0, 1.0, 0.05)
                    .map(|t| foot + vec2(bend * long * t * t, -long * t * (1.0 - 0.16 * bend * bend * t)))
                    .collect();
                blades.push(brush(&line, |t| (0.36 * u + w) * (1.0 - t).powf(0.7) + w * 0.6));
                if self.rng.part() < 0.45 {
                    // An ear of seeds that hangs the way the wind goes.
                    let tip = line.len() - 1;
                    let way = ways(&line);
                    for k in 0..11 {
                        let s = k as f32 / 10.0;
                        let i = tip as f32 - s * 5.0;
                        let p = line[i as usize].lerp(line[(i as usize + 1).min(tip)], i.fract());
                        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                        let out = way[i as usize].rotate(Vec2::from_angle(side * 0.5));
                        let seed = (1.5 - 0.5 * (s - 0.4).abs()) * u;
                        grains.push(self.drop(p, out, seed, seed * 0.3));
                    }
                } else if self.rng.part() < 0.6 {
                    // A leaf half-way up.
                    let i = 4 + self.rng.below(10);
                    let far = long * self.rng.within(0.22, 0.42);
                    let side = if self.rng.part() < 0.75 { bend.signum() } else { -bend.signum() };
                    let leaf: Vec<Vec2> = along(0.0, 1.0, 0.1)
                        .map(|t| line[i] + vec2(side * far * t * 0.62, far * (0.75 * t * t - 1.05 * t)))
                        .collect();
                    blades.push(brush(&leaf, |t| 0.62 * u * (t * (1.0 - t) * 4.0).powf(0.7) + w * 0.5));
                }
            }
            let paint = self.tone(0.35 + 0.65 * near);
            self.pen.strokes(&blades, &paint);
            self.pen.strokes(&grains, &paint);
        }
    }

    /// Pointed at both ends.
    fn drop(&self, from: Vec2, way: Vec2, long: f32, wide: f32) -> Vec<Vec2> {
        let side = way.perp() * wide / 2.0;
        let (a, b) = (from + way * long * 0.4, from + way * long);
        vec![from, from, a + side, b, b, a - side]
    }

    // --- Subjects, in the middle of a place and so many cm across -------------------------------

    /// The moon, cut in lines, with bars of cloud across it.
    pub fn moon(&mut self, at: Vec2, size: f32) {
        let (r, w) = (size * 0.4, self.wide);
        let odd = self.rng.part() * 50.0;
        let pale = hex(self.inks.body);
        let bars: Vec<(f32, f32, f32)> = (0..3)
            .map(|k| (r * (0.28 + 0.24 * k as f32), r * self.rng.within(-0.5, 0.5), r * self.rng.within(0.7, 1.15)))
            .collect();
        let pitch = (r / (34.0 + 22.0 * self.how.fine)).max(w * 1.7);
        let mut lines = vec![];
        for y in along(-r, r, pitch) {
            let half = (r * r - y * y).max(0.0).sqrt();
            let line: Vec<Vec2> = along(-half, half, r / 60.0).map(|x| at + vec2(x, y)).collect();
            lines.extend(self.engrave(&line, pitch * 0.92, |p| {
                let d = (p - at) / r;
                let seas = self.noise.at(d * 1.7 + odd, 4);
                let cloud = bars.iter().any(|(by, bx, bw)| {
                    let t = ((d.x * r - bx) / bw).abs();
                    t < 1.0 && (d.y * r - by).abs() < r * 0.055 * (1.0 - t * t).sqrt()
                });
                if cloud { 0.0 } else { 0.95 - 0.9 * (seas + 0.05).max(0.0) - 0.4 * d.length().powi(6) }
            }));
        }
        self.pen.strokes(&lines, &pale);
        let ring = shut(&circle(at, r + pitch * 1.6));
        self.pen.lines(&[ring], w * 1.4, &self.tone(0.85));
        // The bars go on past its edge.
        let mut clouds = vec![];
        for (by, bx, bw) in bars {
            for s in [-1.0, 0.0, 1.0] {
                let y = by + s * r * 0.055;
                let edge = (r * r - y * y).max(0.0).sqrt() + pitch * 3.0;
                for side in [-1.0, 1.0] {
                    let far = bx + side * bw * (1.25 - 0.2 * s.abs());
                    if far * side > edge {
                        let line: Vec<Vec2> = along(edge, far * side, 0.5).map(|x| at + vec2(x * side, y)).collect();
                        clouds.push(brush(&line, |t| w * (1.6 - 1.2 * t)));
                    }
                }
            }
        }
        self.pen.strokes(&clouds, &self.tone(0.85));
    }

    /// A flowering branch that comes in from one side.
    pub fn branch(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let (mut grown, mut ends) = (vec![], vec![]);
        let mut todo = vec![(Vec2::ZERO, size * 0.98, if side > 0.0 { PI * 1.09 } else { -PI * 0.09 }, 0)];
        while let Some((start, long, mut turn, deep)) = todo.pop() {
            let mut points = vec![start];
            let mut p = start;
            for k in 0..5 {
                turn += self.rng.about() * [0.34, 0.3, 0.3][deep] - if deep == 0 { 0.03 * side } else { 0.0 };
                p += polar(turn, long / 5.0);
                points.push(p);
                if deep < 2 && k < 4 && self.rng.part() < [1.0, 0.75][deep] {
                    let out = if (k + deep) % 2 == 0 { 1.0 } else { -1.0 };
                    let far = long * self.rng.within(0.3, 0.52) * (1.0 - 0.1 * k as f32);
                    todo.push((p, far, turn + out * self.rng.within(0.45, 0.95), deep + 1));
                }
                if deep > 0 && k > 0 || k > 3 {
                    ends.push((p, turn));
                }
            }
            grown.push((through(&points), deep));
        }
        // It wanders as it grows, so it is hung in the middle afterwards.
        let (lo, hi) = grown.iter().flat_map(|g| &g.0).fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(*p), a.1.max(*p)));
        let shift = at - vec2(0.0, size * 0.04) - (lo + hi) / 2.0;
        let wood: Vec<_> = grown
            .iter()
            .map(|(line, deep)| {
                let line: Vec<Vec2> = line.iter().map(|p| *p + shift).collect();
                let thick = size * [0.021, 0.0095, 0.005][*deep];
                // Knots, or it would look like wire.
                let knots: Vec<f32> =
                    line.iter().map(|q| 1.0 + 0.35 * self.at(q.x / size * 33.0, q.y / size * 33.0, 1)).collect();
                let n = line.len() as f32 - 1.0;
                brush(&line, |t| thick * (1.0 - 0.75 * t) * knots[(t * n) as usize] + self.wide * 0.8)
            })
            .collect();
        let (bark, bloom) = (self.tone(0.75), size * 0.043);
        self.pen.strokes(&wood, &bark);
        for (p, turn) in ends {
            let p = p + shift;
            match self.rng.part() {
                v if v < 0.6 => {
                    let r = bloom * self.rng.within(0.75, 1.35);
                    let off = vec2(self.rng.about(), self.rng.about()) * bloom * 0.5;
                    self.blossom(p + off, r);
                }
                v if v < 0.86 => {
                    let r = bloom * 0.27;
                    let bud = p + polar(turn + self.rng.about() * 0.5, r);
                    let paint = hex(self.inks.accent);
                    self.pen.fill(&[circle(bud, r)], &paint);
                }
                _ => {}
            }
        }
        // A few petals on their way down.
        for _ in 0..5 {
            let p = at + vec2(self.rng.within(-0.42, 0.42), self.rng.within(0.22, 0.6)) * size;
            let way = polar(self.rng.part() * TAU, 1.0);
            let petal = self.drop(p, way, bloom * 0.8, bloom * 0.45);
            let paint = hex(self.body(0.9));
            self.pen.fill(&[petal], &paint);
        }
    }

    fn blossom(&mut self, at: Vec2, r: f32) {
        let turn = self.rng.part() * TAU;
        let (body, edge, heart) = (hex(self.inks.body), hex(self.inks.cloth), hex(self.inks.mark));
        for i in 0..5 {
            let a = turn + i as f32 * TAU / 5.0;
            // Widest two thirds of the way out, with a nick at the tip.
            let side = |s: f32| {
                let wide = |d: f32| 0.4 * (PI * 0.93 * d.powf(1.25)).sin().max(0.0).powf(0.75);
                along(0.0, 1.0, 0.1).map(move |d| at + Vec2::from_angle(a).rotate(vec2(d, s * wide(d))) * r)
            };
            let right: Vec<Vec2> = side(1.0).collect();
            let petal: Vec<Vec2> = side(-1.0).chain([at + polar(a, r * 0.9)]).chain(right.into_iter().rev()).collect();
            self.pen.fill(std::slice::from_ref(&petal), &body);
            self.pen.lines(&[shut(&petal)], self.wide * 0.55, &edge);
        }
        let threads: Vec<_> = (0..10)
            .map(|i| (turn + i as f32 * TAU / 10.0, if i % 2 == 0 { 0.5 } else { 0.36 }))
            .map(|(a, far)| vec![at, at + polar(a, r * far)])
            .collect();
        self.pen.lines(&threads, self.wide * 0.5, &edge);
        self.pen.fill(&[circle(at, r * 0.19)], &heart);
    }

    /// One great peony, or a few, drawn in line.
    pub fn peonies(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let beds: [&[(f32, f32, f32)]; 3] = [
            &[(0.0, -0.04, 0.36)],
            &[(0.24, 0.24, 0.2), (-0.1, -0.12, 0.31)],
            &[(-0.28, 0.3, 0.17), (0.3, 0.1, 0.2), (-0.06, -0.14, 0.27)],
        ];
        let bed = beds[self.rng.below(3)];
        for (x, y, r) in bed {
            let p = at + vec2(x * side, *y) * size;
            for k in 0..4 {
                let turn = FRAC_PI_2 + (k as f32 - 1.5) * 0.95 + self.rng.about() * 0.2;
                let long = r * size * self.rng.within(1.0, 1.35);
                self.leaf(p + polar(turn, r * size * 0.6), turn, long);
            }
        }
        for (x, y, r) in bed {
            self.peony(at + vec2(x * side, *y) * size, r * size);
        }
    }

    fn peony(&mut self, at: Vec2, r: f32) {
        // Solid petals, with the cloth itself for the lines between them.
        let edge = hex(self.inks.cloth);
        for k in 0..6 {
            let out = r * (1.0 - 0.165 * k as f32);
            let n = 9 - k;
            let turn = self.rng.part() * TAU;
            for i in 0..n {
                let a = turn + (i as f32 + 0.1 * self.rng.about()) * TAU / n as f32;
                let (half, far) = (PI / n as f32 * 1.42, out * self.rng.within(0.93, 1.05));
                let odd = self.rng.part() * 90.0;
                let rim: Vec<Vec2> = along(-1.0, 1.0, 0.05)
                    .map(|s| {
                        let ruffle = 0.05 * self.at(s * 3.2 + odd, odd, 2);
                        let notch = 0.07 * (-(s / 0.13).powi(2)).exp();
                        at + polar(
                            a + s * half * (1.0 - 0.1 * s * s),
                            far * (1.0 - 0.2 * s.abs().powi(3) - notch + ruffle),
                        )
                    })
                    .collect();
                let base = [(0.8, 0.62), (0.32, 0.24), (-0.32, 0.24), (-0.8, 0.62)];
                let mut petal = rim.clone();
                petal.extend(base.iter().map(|(s, d)| at + polar(a + s * half, far * d)));
                let (deep, lit) = (self.body(0.42), self.body(1.0));
                let body = self.pen.glow(at, far, &[(0.3, deep, 1.0), (1.0, lit, 1.0)]);
                self.pen.fill(std::slice::from_ref(&petal), &body);
                petal.push(petal[0]);
                self.pen.lines(&[petal], self.wide * 1.3, &edge);
                // Creases run in from the rim and stop at different depths.
                let creases: Vec<_> = (0..5)
                    .map(|j| {
                        let s = (j as f32 - 2.0) * 0.36 + 0.06 * self.rng.about();
                        let deep = self.rng.within(0.58, 0.8);
                        let line: Vec<Vec2> = along(0.93 - 0.12 * s.abs(), deep, 0.04)
                            .map(|d| at + polar(a + s * half * (0.55 + 0.45 * d), far * d))
                            .collect();
                        brush(&line, |t| self.wide * (0.95 - 0.7 * t))
                    })
                    .collect();
                self.pen.strokes(&creases, &edge);
            }
        }
        let paint = hex(self.inks.mark);
        let dots: Vec<_> = (0..14)
            .map(|i| {
                circle(at + polar(i as f32 * 2.4, r * 0.026 * (i as f32).sqrt()), (r * 0.016).max(self.wide * 0.8))
            })
            .collect();
        self.pen.strokes(&dots, &paint);
    }

    fn leaf(&mut self, from: Vec2, turn: f32, long: f32) {
        let bend = self.rng.about() * 0.16;
        let spine: Vec<Vec2> = along(0.0, 1.0, 0.05).map(|t| from + polar(turn + bend * t, long * t)).collect();
        let half = |t: f32| long * 0.17 * (PI * t.powf(0.8)).sin().max(0.0);
        let way = ways(&spine);
        let edge = |s: f32| -> Vec<Vec2> {
            spine.iter().zip(&way).enumerate().map(|(i, (p, w))| *p + w.perp() * s * half(i as f32 / 20.0)).collect()
        };
        let (left, right) = (edge(1.0), edge(-1.0));
        let mut outline = sharp(&left[..1]);
        outline.extend(&left[1..20]);
        outline.extend(sharp(&spine[20..]));
        outline.extend(right[1..20].iter().rev());
        let (body, line) = (self.tone(0.4), hex(self.inks.cloth));
        self.pen.fill(std::slice::from_ref(&outline), &body);
        outline.push(outline[0]);
        self.pen.lines(&[outline], self.wide, &line);
        let mut veins = vec![brush(&spine, |t| self.wide * (1.4 - 0.9 * t))];
        for i in (3..17).step_by(2) {
            for side in [&left, &right] {
                let to = spine[i + 2].lerp(side[i + 2], 0.82);
                let mid = spine[i].lerp(to, 0.5) - way[i] * long * 0.008;
                veins.push(brush(&[spine[i], mid, to], |t| self.wide * (0.9 - 0.5 * t)));
            }
        }
        self.pen.strokes(&veins, &line);
    }

    /// A carp, or two that circle each other, and the rings they leave.
    pub fn koi(&mut self, at: Vec2, size: f32) {
        let two = self.rng.part() < 0.6;
        let faint = self.tone(0.5);
        let mut rings = vec![];
        for _ in 0..3 {
            let p = at + vec2(self.rng.about(), self.rng.about()) * size * 0.2;
            for k in 1..4 {
                let r = size * 0.075 * k as f32 + size * 0.03;
                let from = self.rng.part() * TAU;
                rings.push(
                    along(from, from + self.rng.within(2.0, 5.2), 0.12)
                        .map(|a| p + polar(a, r) * vec2(1.0, 0.8))
                        .collect(),
                );
            }
        }
        self.pen.lines(&rings, self.wide * 0.9, &faint);
        let turn = self.rng.part() * TAU;
        if two {
            self.carp(at + polar(turn, size * 0.21), turn + FRAC_PI_2, size * 0.68, -1.0, 0.0);
            self.carp(at - polar(turn, size * 0.21), turn - FRAC_PI_2, size * 0.68, -1.0, 1.0);
        } else {
            let bend = self.rng.sign();
            self.carp(at, turn, size * 0.92, bend, 0.0);
        }
    }

    /// From above, its middle at a place and swimming one way. `bend` is the side its tail is on, `dark` how dark it is.
    fn carp(&mut self, at: Vec2, turn: f32, long: f32, bend: f32, dark: f32) {
        let w = self.wide;
        let curve = |t: f32| turn + PI - bend * (0.9 * (t - 0.42) + 0.7 * (t - 0.42) * t);
        let mut line = vec![Vec2::ZERO];
        for i in 0..40 {
            line.push(line[i] + polar(curve(i as f32 / 40.0), long / 40.0));
        }
        let middle = line[17];
        let line: Vec<Vec2> = line.iter().map(|p| *p - middle + at).collect(); // from the nose to the tail
        let way = ways(&line);
        let wide = long * 0.2;
        let half = |t: f32| {
            let nose = (t / 0.16).min(1.0);
            wide / 2.0 * (1.0 - (1.0 - nose).powi(2)).sqrt() * (1.0 - 0.86 * ((t - 0.3) / 0.7).max(0.0).powf(1.35))
        };
        let (body, ink, fins) =
            (self.body(lerp(1.0, 0.3, dark)), self.body(lerp(0.1, 0.9, dark)), self.body(lerp(0.6, 0.2, dark)));
        let (body, ink, fins) = (hex(body), hex(ink), hex(fins));
        let rays = hex(self.body(lerp(1.0, 0.75, dark)));
        let place = |t: f32, s: f32| {
            let i = ((t * 40.0) as usize).min(39);
            let k = t * 40.0 - i as f32;
            line[i].lerp(line[i + 1], k) + way[i].lerp(way[i + 1], k).perp() * s * half(t)
        };
        let heading = |t: f32| way[((t * 40.0) as usize).min(40)].to_angle();
        // The tail is two long veils.
        for (s, far) in [(-1.0, 0.36), (1.0, 0.31)] {
            self.fin(line[38], heading(0.95) + s * 0.3, long * far, 0.3, -s * 0.5, [&fins, &rays]);
        }
        for (t, far, spread) in [(0.27, 0.25, 0.42), (0.6, 0.14, 0.34)] {
            for s in [-1.0, 1.0] {
                self.fin(place(t, s * 0.8), heading(t) + s * 0.95, long * far, spread, -s * 0.45, [&fins, &rays]);
            }
        }
        let outline: Vec<Vec2> = along(0.0, 1.0, 0.025)
            .map(|t| place(t, 1.0))
            .chain(along(1.0, 0.0, 0.025).map(|t| place(t, -1.0)))
            .collect();
        self.pen.fill(std::slice::from_ref(&outline), &body);
        self.pen.within(std::slice::from_ref(&outline));
        // Its colours, in a few large patches.
        let odd = self.rng.part() * 50.0;
        let (lo, hi) = line.iter().fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(*p), a.1.max(*p)));
        let noise = &self.noise;
        let marks =
            Grid::new(lo - wide, hi + wide, long / 160.0, |p| noise.at(p / (wide * 1.25) + odd, 2) - 0.16).shapes();
        let paint = hex(self.inks.mark);
        self.pen.fill(&marks, &paint);
        // Scales, laid from the tail to the head, up to the gills.
        let mut scales = vec![];
        let p = (wide * 0.17).max(w * 4.5);
        for (j, d) in along(0.27 * long, 0.95 * long, p * 0.62).enumerate() {
            let t = d / long;
            let across = (half(t) / (p / 2.0)) as i32 + 1;
            for i in -across..=across {
                let s = (i as f32 + if j % 2 == 0 { 0.0 } else { 0.5 }) * p;
                let i = ((t * 40.0) as usize).min(40);
                let c = line[i].lerp(line[(i + 1).min(40)], (t * 40.0).fract()) + way[i].perp() * s;
                scales.push(along(-1.25, 1.25, 0.42).map(|a| c + polar(way[i].to_angle() + a, p * 0.56)).collect());
            }
        }
        self.pen.lines(&scales, w * 0.6, &ink);
        self.pen.free();
        let gill = |s: f32| -> Vec<Vec2> {
            along(0.0, 1.0, 0.1).map(|k| place(0.2 + 0.05 * (k * PI).sin(), s * (0.15 + 0.85 * k))).collect()
        };
        self.pen.lines(&[gill(1.0), gill(-1.0)], w, &ink);
        let back: Vec<Vec2> = along(0.3, 0.72, 0.03).map(|t| place(t, 0.0)).collect();
        self.pen.strokes(&[brush(&back, |t| wide * 0.13 * (t * (1.0 - t) * 4.0).powf(0.6))], &fins);
        let eyes: Vec<_> = [-1.0, 1.0].iter().map(|s| circle(place(0.1, s * 0.62), wide * 0.045)).collect();
        self.pen.fill(&eyes, &ink);
        // Whiskers.
        for s in [-1.0, 1.0] {
            let from = place(0.02, s * 0.7);
            let a = heading(0.0) + PI - s * 0.6;
            let whisker = through(&[from, from + polar(a, wide * 0.22), from + polar(a - s * 0.5, wide * 0.42)]);
            self.pen.lines(&[whisker], w * 0.8, &rays);
        }
    }

    /// A fan of rays that trails to one side.
    fn fin(&mut self, from: Vec2, turn: f32, long: f32, spread: f32, trail: f32, [paint, rays]: [&str; 2]) {
        let ray = |s: f32, d: f32| {
            let far = long * (1.0 - 0.32 * (s + 0.2).powi(2)) * d;
            from + polar(turn + s * spread * (0.6 + 0.4 * d) + trail * d * d, far)
        };
        let rim = along(-1.0, 1.0, 0.1).map(|s| ray(s, 1.0 + 0.03 * (s * 17.0).cos()));
        let sides = |s: f32| along(0.1, 0.9, 0.1).map(move |d| ray(s, d));
        let mut fan = sharp(&[from]);
        fan.extend(sides(-1.0).chain(rim).chain(sides(1.0).collect::<Vec<_>>().into_iter().rev()));
        self.pen.fill(std::slice::from_ref(&fan), paint);
        let n = ((long * spread * 2.0) / (self.wide * 5.0)).clamp(4.0, 9.0) as i32;
        let lines: Vec<_> = (0..=n)
            .map(|i| i as f32 / n as f32 * 2.0 - 1.0)
            .map(|s| {
                brush(&along(0.12, 0.99, 0.08).map(|d| ray(s, d)).collect::<Vec<_>>(), |t| self.wide * (0.9 - 0.4 * t))
            })
            .collect();
        self.pen.strokes(&lines, rays);
    }

    /// Wings alike on both sides, in bands, with an eye on each.
    pub fn moth(&mut self, at: Vec2, size: f32) {
        let (r, w) = (size * 0.52, self.wide);
        let kind: [f32; 4] = std::array::from_fn(|_| self.rng.part());
        let (ink, dim, cut) = (self.tone(1.0), self.tone(0.75), hex(self.inks.cloth));
        let wings = [
            (vec2(0.03, 0.03), 0.92 + 0.2 * kind[0], 0.7, 0.60),
            (vec2(0.03, -0.03), -0.36 - 0.14 * kind[1], 1.0, 0.5),
        ];
        for (root, turn, far, spread) in wings {
            for side in [-1.0, 1.0] {
                // `a` from -1 to 1 across the wing, `q` from 0 at its root to 1 at its rim.
                let spot = |a: f32, q: f32| {
                    let rim = (1.0 - a.abs().powf(2.7)).max(0.0).powf(0.55)
                        * (1.0 + 0.028 * (a * 19.0).cos() * q)
                        * (1.0 - 0.16 * a);
                    let p = root * r + polar(turn + a * spread, r * far * rim * q);
                    at + vec2(p.x * side, p.y)
                };
                let ring = |q: f32| -> Vec<Vec2> {
                    along(-0.998, 0.998, 0.035).map(|a| spot(a, q)).chain([at + root * r * vec2(side, 1.0)]).collect()
                };
                for (q, t) in [(1.0, 0.9), (0.9, 0.3), (0.72, 0.7), (0.66, 0.24), (0.42, 0.55), (0.36, 0.16)] {
                    let paint = hex(self.body(t));
                    self.pen.fill(&[ring(q)], &paint);
                }
                let veins: Vec<_> = along(-0.86, 0.86, 0.19)
                    .map(|a| {
                        brush(&along(0.2, 0.985, 0.08).map(|q| spot(a, q)).collect::<Vec<_>>(), |t| w * (0.6 + 0.5 * t))
                    })
                    .collect();
                self.pen.strokes(&veins, &dim);
                // Fine scales along the rim.
                let hairs: Vec<_> = along(-0.94, 0.94, 0.026).map(|a| vec![spot(a, 0.92), spot(a, 0.985)]).collect();
                self.pen.lines(&hairs, w * 0.6, &cut);
                for q in [0.9, 0.69, 0.39] {
                    let line: Vec<Vec2> = along(-0.985, 0.985, 0.035).map(|a| spot(a, q)).collect();
                    self.pen.lines(&[line], w * 0.9, &dim);
                }
                let eye = spot(0.08, 0.56);
                let s = r * far * 0.125;
                for (k, paint) in [(1.0, &ink), (0.8, &cut), (0.55, &hex(self.inks.accent)), (0.2, &cut)] {
                    self.pen.fill(&[circle(eye, s * k)], paint);
                }
                let mut rim = ring(1.0);
                rim.push(rim[0]);
                self.pen.lines(&[rim], w * 1.2, &ink);
            }
        }
        // The body, in furry bands.
        let long = r * 0.52;
        let half = |t: f32| r * 0.062 * (PI * (0.12 + 0.86 * t)).sin().powf(0.6) * (1.0 - 0.45 * t);
        let from = at + vec2(0.0, -r * 0.17);
        let body: Vec<Vec2> = along(0.0, 1.0, 0.05)
            .map(|t| from + vec2(half(t), long * t))
            .chain(along(1.0, 0.0, 0.05).map(|t| from + vec2(-half(t), long * t)))
            .collect();
        let dark = hex(self.body(0.4));
        self.pen.fill(std::slice::from_ref(&body), &dark);
        let bands: Vec<_> = along(0.3, 0.94, 0.075)
            .map(|t| {
                vec![
                    from + vec2(-half(t), long * t),
                    from + vec2(0.0, long * (t + 0.02)),
                    from + vec2(half(t), long * t),
                ]
            })
            .collect();
        self.pen.lines(&bands, w, &dim);
        self.pen.lines(&[shut(&body)], w, &ink);
        let mut feelers = vec![];
        for side in [-1.0, 1.0] {
            let line = through(&[from, from + vec2(side * 0.1, -0.17) * r, from + vec2(side * 0.27, -0.27) * r]);
            let way = ways(&line);
            for i in (4..line.len()).step_by(2) {
                let far = r * 0.05 * (1.0 - i as f32 / line.len() as f32 * 0.7);
                feelers.extend(
                    [-1.0, 1.0].map(|s| vec![line[i], line[i] + way[i].rotate(Vec2::from_angle(s * 1.0)) * far]),
                );
            }
            feelers.push(line);
        }
        self.pen.lines(&feelers, w * 0.8, &ink);
    }

    /// A snake in a loose knot.
    pub fn snake(&mut self, at: Vec2, size: f32) {
        let (side, w) = (self.rng.sign(), self.wide);
        let ways_: [&[(f32, f32)]; 2] = [
            &[
                (0.42, 0.5),
                (0.12, 0.52),
                (-0.22, 0.4),
                (-0.3, 0.12),
                (-0.02, 0.0),
                (0.28, 0.08),
                (0.36, -0.14),
                (0.14, -0.32),
                (-0.12, -0.26),
                (-0.2, -0.44),
            ],
            &[
                (-0.36, 0.5),
                (0.02, 0.44),
                (0.3, 0.3),
                (0.2, 0.08),
                (-0.14, 0.04),
                (-0.32, -0.12),
                (-0.12, -0.3),
                (0.16, -0.24),
                (0.3, -0.42),
            ],
        ];
        let points: Vec<Vec2> = ways_[self.rng.below(2)].iter().map(|(x, y)| at + vec2(x * side, *y) * size).collect();
        let line = through(&points);
        let far: Vec<f32> = line
            .iter()
            .scan((0.0, line[0]), |s, p| {
                *s = (s.0 + p.distance(s.1), *p);
                Some(s.0)
            })
            .collect();
        let long = far[far.len() - 1];
        let wide = size * 0.078;
        let half = |d: f32| {
            let head = (long - d) / (wide * 1.9);
            if head < 1.0 {
                wide * 0.5 * (1.0 - (1.0 - head.max(0.0)).powi(3)).powf(0.55) * (1.0 + 0.5 * (PI * head).sin().max(0.0))
            } else {
                wide * 0.5 * (d / long * 3.6).min(1.0).powf(0.7) + w * 0.3
            }
        };
        let way = ways(&line);
        let place = |d: f32, s: f32| {
            let i = far.partition_point(|f| *f < d).clamp(1, far.len() - 1);
            let t = ((d - far[i - 1]) / (far[i] - far[i - 1]).max(1e-6)).clamp(0.0, 1.0);
            line[i - 1].lerp(line[i], t) + way[i - 1].lerp(way[i], t).normalize_or(Vec2::X).perp() * s * half(d)
        };
        // From the tail on, so that the head comes to lie on top.
        let (gap, body, dim) = (hex(self.inks.cloth), hex(self.body(0.95)), hex(self.body(0.35)));
        let part = wide * 1.5;
        let stretch = |a: f32, b: f32, s: f32| -> Vec<Vec2> { along(a, b, wide * 0.16).map(|d| place(d, s)).collect() };
        let mut d = 0.0;
        while d < long {
            let to = (d + part).min(long);
            let over = (to + wide * 0.03).min(long);
            let band = |s: f32| -> Vec<Vec2> {
                sharp(&stretch(d, over, s)).into_iter().chain(sharp(&stretch(d, over, -s)).into_iter().rev()).collect()
            };
            self.pen.fill(&[band(1.0 + 4.5 * w / wide)], &gap);
            self.pen.fill(&[band(1.0)], &body);
            if to < long - wide * 1.4 || d < long - wide * 2.6 {
                // Scales: a net of slanting lines.
                let mut net = vec![];
                let step = (wide * 0.2).max(w * 3.2);
                for k in along(d, to.min(long - wide * 1.6), step).skip(1) {
                    for s in [-1.0, 1.0] {
                        net.push(
                            along(-1.0, 1.0, 0.25)
                                .map(|t| place((k + t * wide * 0.32).clamp(0.0, long), s * t * 0.98))
                                .collect(),
                        );
                    }
                }
                self.pen.lines(&net, w * 0.55, &dim);
            }
            d = to;
        }
        let marks: Vec<_> = along(long * 0.12, long - wide * 2.6, wide * 1.25)
            .map(|d| sharp(&[place(d - wide * 0.34, 0.0), place(d, 0.5), place(d + wide * 0.34, 0.0), place(d, -0.5)]))
            .collect();
        let paint = hex(self.inks.mark);
        // Those that the snake itself lies on top of would shine through.
        let clear = |m: &Vec<Vec2>| {
            let c = (m[0] + m[4]) / 2.0;
            let mine = far.partition_point(|f| *f < long * 0.0)
                + line.iter().enumerate().min_by(|a, b| a.1.distance(c).total_cmp(&b.1.distance(c))).map_or(0, |m| m.0);
            line.iter().zip(&far).all(|(p, f)| *f < far[mine] + wide * 2.0 || p.distance(c) > wide * 1.1)
        };
        self.pen.fill(&marks.into_iter().filter(clear).collect::<Vec<_>>(), &paint);
        let eyes: Vec<_> = [-1.0, 1.0].map(|s| circle(place(long - wide * 0.85, s * 0.56), wide * 0.085)).into();
        self.pen.fill(&eyes, &gap);
        let (tip, a) = (line[line.len() - 1], way[way.len() - 1].to_angle());
        let mid = tip + polar(a, wide * 0.65);
        let tongue =
            [vec![tip, mid], vec![mid, mid + polar(a + 0.4, wide * 0.4)], vec![mid, mid + polar(a - 0.4, wide * 0.4)]];
        self.pen.lines(&tongue, w * 1.3, &paint);
    }

    /// Cranes on the wing: one large, or three.
    pub fn cranes(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        if self.rng.part() < 0.45 {
            self.crane(at, size * 0.95, side, -0.18);
        } else {
            let tilt = self.rng.within(-0.3, -0.05);
            for (x, y, s, t) in [(-0.3, 0.32, 0.36, 0.1), (0.34, 0.1, 0.46, -0.1), (-0.08, -0.2, 0.62, 0.0)] {
                self.crane(at + vec2(x * side, y) * size, size * s, side, tilt + t);
            }
        }
    }

    /// `span` across, flying to one side and `tilt` upwards.
    fn crane(&mut self, at: Vec2, span: f32, side: f32, tilt: f32) {
        let w = self.wide;
        let turn = Vec2::from_angle(tilt);
        let spot = |x: f32, y: f32| {
            let p = turn.rotate(vec2(x, y)) * span;
            at + vec2(p.x * side, p.y)
        };
        let [pale, line, dark, ink] = [1.0, 0.0, 0.25, 0.9].map(|t| hex(self.body(t)));
        let lift = self.rng.within(-0.06, 0.06);
        // The far wing, then the bird, then the near one.
        let wing = |k: &mut Self, near: bool| {
            let (s, dx) = if near { (1.0, 0.0) } else { (0.82, 0.10) };
            let bone = [(0.03, 0.0), (0.10, -0.17 - lift), (0.02, -0.33 - lift), (-0.06, -0.44 - lift)];
            let bone = through(&bone.map(|(x, y)| vec2(x * s + dx, y * s)));
            let n = 17;
            for i in (0..n).rev() {
                let t = i as f32 / (n - 1) as f32;
                let from = bone[((0.06 + 0.94 * t) * (bone.len() - 1) as f32) as usize];
                // Short and swept back by the body, long and up at the tip.
                let a = lerp(PI * 0.93, PI * 1.42, t.powf(1.5));
                let far = (0.17 + 0.1 * (PI * (t * 0.9 + 0.1)).sin() + 0.07 * t) * s;
                let feather: Vec<Vec2> =
                    along(0.0, 1.0, 0.1).map(|d| from + polar(a + 0.2 * d, far * d)).map(|p| spot(p.x, p.y)).collect();
                let shape = brush(&feather, |d| {
                    span * 0.033 * s * (1.0 - (2.0 * d - 1.0).max(0.0).powi(3)).powf(0.7).max(0.12)
                });
                let paint = if t > 0.62 {
                    &dark
                } else if near {
                    &pale
                } else {
                    &hex(k.body(0.68))
                };
                k.pen.fill(std::slice::from_ref(&shape), paint);
                k.pen.lines(&[shut(&shape)], w * 0.7, if t > 0.62 { &ink } else { &line });
            }
            // Small feathers cover where the long ones begin.
            for row in 0..2 {
                let m = 13;
                for i in (0..m).rev() {
                    let t = i as f32 / (m - 1) as f32;
                    let from = bone[(t * 0.93 * (bone.len() - 1) as f32) as usize];
                    let a = lerp(PI * 0.9, PI * 1.36, t.powf(1.4));
                    let far = (0.1 - 0.045 * row as f32) * s * (1.0 - 0.3 * t);
                    let (p, q) = (spot(from.x, from.y), from + polar(a, far));
                    let shape =
                        brush(&along(0.0, 1.0, 0.2).map(|d| p.lerp(spot(q.x, q.y), d)).collect::<Vec<_>>(), |d| {
                            span * 0.035 * s * (1.0 - d * d * 0.7)
                        });
                    let paint = hex(k.body(if near { 1.0 } else { 0.72 }));
                    k.pen.fill(std::slice::from_ref(&shape), &paint);
                    k.pen.lines(&[shut(&shape)], w * 0.55, &line);
                }
            }
        };
        wing(self, false);
        let legs = [0.0, 0.014].map(|d| {
            brush(&through(&[spot(-0.1, 0.03 + d), spot(-0.25, 0.055 + d), spot(-0.42, 0.06 + d * 2.0)]), |t| {
                w * (1.7 - 0.8 * t)
            })
        });
        self.pen.strokes(&legs, &dark);
        let body = through(&[
            spot(-0.16, 0.035),
            spot(-0.05, 0.02),
            spot(0.09, -0.005),
            spot(0.19, -0.045),
            spot(0.28, -0.05),
            spot(0.375, -0.085),
        ]);
        let shape = brush(&body, |t| {
            let trunk = 0.088 * (PI * (t / 0.62).min(1.0)).sin().max(0.0).powf(0.8);
            span * trunk.max(if t > 0.5 { 0.019 + 0.012 * ((t - 0.9) / 0.1).max(0.0) } else { 0.0 }).max(0.003)
        });
        self.pen.strokes(&[shape], &pale);
        // The dark throat, the red crown and the beak.
        let throat = body[(body.len() as f32 * 0.68) as usize..(body.len() as f32 * 0.93) as usize].to_vec();
        self.pen.strokes(&[brush(&throat, |t| span * 0.012 * (0.4 + t))], &dark);
        let beak = self.drop(
            spot(0.375, -0.087),
            (spot(0.47, -0.092) - spot(0.375, -0.087)).normalize_or(Vec2::X),
            span * 0.085,
            span * 0.014,
        );
        self.pen.fill(&[beak], &dark);
        let crown = hex(self.inks.mark);
        self.pen.fill(&[circle(spot(0.37, -0.098), span * 0.017)], &crown);
        wing(self, true);
    }

    // --- For the back alone ----------------------------------------------------------------------

    /// A long petal or leaf that curls to one side, with the cloth itself for its edge and its veins.
    fn blade(&mut self, from: Vec2, turn: f32, long: f32, fat: f32, bend: f32, [deep, lit]: [Rgb; 2]) {
        const N: usize = 24;
        let mut spine = vec![from];
        for i in 0..N {
            spine.push(spine[i] + polar(turn + bend * (i as f32 / N as f32).powf(1.4), long / N as f32));
        }
        let (way, odd) = (ways(&spine), self.rng.part() * 90.0);
        let noise = &self.noise;
        let place = |i: usize, s: f32| {
            let t = i as f32 / N as f32;
            let ruffle = 1.0 + 0.16 * noise.at(vec2(t * 5.0 + odd, s * 2.0), 2);
            spine[i] + way[i].perp() * s * long * fat * (PI * t.powf(0.85)).sin().max(0.0).powf(0.8) * ruffle
        };
        let mut rim = sharp(&spine[..1]);
        rim.extend((1..N).map(|i| place(i, 1.0)));
        rim.extend(sharp(&spine[N..]));
        rim.extend((1..N).rev().map(|i| place(i, -1.0)));
        let veins: Vec<_> = [(-0.62, 17), (-0.3, 20), (0.0, 22), (0.3, 20), (0.62, 17)]
            .map(|(s, to)| {
                let most = if s == 0.0 { 1.5 } else { 0.9 };
                brush(&(2..to).map(|i| place(i, s)).collect::<Vec<_>>(), |t| self.wide * most * (1.0 - 0.7 * t))
            })
            .into();
        let paint = self.pen.fade(from, spine[N], &[(0.0, deep, 1.0), (0.6, lit, 1.0)]);
        let edge = hex(self.inks.cloth);
        self.pen.fill(std::slice::from_ref(&rim), &paint);
        self.pen.lines(&[shut(&rim)], self.wide * 1.2, &edge);
        self.pen.strokes(&veins, &edge);
    }

    /// An open lily that looks towards `face`.
    fn flower(&mut self, at: Vec2, r: f32, face: f32) {
        let turn = self.rng.part() * TAU;
        let edge = hex(self.inks.cloth);
        let paints = [self.body(0.38), self.body(1.0)];
        // Three narrow petals behind three wide ones. Those that point this way look shorter.
        for i in [1, 3, 5, 0, 2, 4] {
            let a = turn + i as f32 * TAU / 6.0 + 0.07 * self.rng.about();
            let near = 0.5 + 0.5 * (a - face).cos();
            let far = r * (1.08 - 0.28 * near) * self.rng.within(0.94, 1.06);
            let fat = [0.21, 0.155][i % 2] * (1.0 + 0.3 * near);
            self.blade(at + polar(a, r * 0.04), a, far, fat, 0.55 * (a - face).sin(), paints);
            let freckles: Vec<_> = (0..5)
                .map(|_| at + polar(a + 0.09 * self.rng.about(), far * self.rng.within(0.2, 0.46)))
                .map(|p| circle(p, (r * 0.012).max(self.wide * 0.6)))
                .collect();
            self.pen.strokes(&freckles, &edge);
        }
        let (mut threads, mut tips) = (vec![], vec![]);
        for i in -3..=3 {
            let (s, long) = (i as f32, if i == 0 { 0.62 } else { 0.5 - 0.02 * (i * i) as f32 });
            let to = at + polar(face + 0.3 * s, r * long);
            threads.push(brush(&through(&[at, at + polar(face + 0.16 * s, r * long * 0.55), to]), |_| self.wide * 1.3));
            let across = polar(face + 0.3 * s + FRAC_PI_2, 1.0);
            tips.push(self.drop(to - across * r * 0.05, across, r * 0.1, r * 0.042));
        }
        self.pen.strokes(&threads, &edge);
        self.pen.strokes(&tips, &hex(self.inks.mark));
    }

    /// Lilies on one tall stem.
    pub fn lily(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let spot = |x: f32, y: f32| at + vec2(x * side, y) * size;
        let aim = |a: f32| if side > 0.0 { a } else { PI - a };
        let stems = [
            (
                through(&[spot(0.05, 0.53), spot(0.06, 0.25), spot(0.0, 0.0), spot(0.03, -0.25), spot(0.13, -0.38)]),
                0.019,
            ),
            (through(&[spot(0.05, 0.24), spot(0.12, 0.16), spot(0.2, 0.13)]), 0.012),
            (through(&[spot(0.03, -0.2), spot(0.14, -0.24), spot(0.23, -0.24)]), 0.01),
        ];
        let bark = self.tone(0.7);
        self.pen.strokes(&stems.map(|(line, wide)| brush(&line, |t| size * wide * (1.0 - 0.4 * t))), &bark);
        let green = [self.shade(0.3), self.shade(0.62)];
        for (x, y, a, long) in
            [(0.055, 0.44, 0.25, 0.3), (0.06, 0.4, 2.75, 0.36), (0.055, 0.28, 3.5, 0.34), (0.0, 0.06, -0.5, 0.26)]
        {
            let droop = if aim(a).cos() > 0.0 { 0.9 } else { -0.9 };
            self.blade(spot(x, y), aim(a), size * long, 0.085, droop, green);
        }
        let bud = [self.body(0.45), self.body(0.85)];
        self.blade(spot(0.12, -0.36), aim(-1.05), size * 0.17, 0.17, 0.2 * side, bud);
        self.blade(spot(0.22, -0.24), aim(-0.5), size * 0.13, 0.17, 0.2 * side, bud);
        self.flower(spot(0.22, 0.13), size * 0.2, aim(0.5));
        self.flower(spot(-0.08, -0.12), size * 0.31, aim(2.5));
    }

    /// Along a line, blunt at its end, with the cloth itself for its edge and its shaft.
    fn feather(&mut self, line: &[Vec2], wide: f32, paint: &str) {
        let (w, edge) = (self.wide, hex(self.inks.cloth));
        let shape = brush(line, |d| wide * (1.0 - (2.0 * d - 1.0).max(0.0).powi(3)).powf(0.7).max(0.1));
        self.pen.fill(std::slice::from_ref(&shape), paint);
        self.pen.lines(&[shut(&shape)], w * 0.8, &edge);
        self.pen.strokes(&[brush(&line[1..line.len() - 2], |t| w * (0.8 - 0.4 * t))], &edge);
    }

    /// A swallow with its wings wide open, from below.
    pub fn swallow(&mut self, at: Vec2, size: f32) {
        let (w, side) = (self.wide, self.rng.sign());
        let turn = Vec2::from_angle(side * self.rng.within(0.15, 0.6));
        let spot = |p: Vec2| at + turn.rotate(p) * size;
        let [pale, half, dark] = [1.0, 0.84, 0.66].map(|t| hex(self.body(t)));
        let edge = hex(self.inks.cloth);
        let feather = |k: &mut Self, from: Vec2, a: f32, long: f32, wide: f32, bend: f32, paint: &str| {
            let line: Vec<Vec2> = along(0.0, 1.0, 0.1).map(|d| spot(from + polar(a + bend * d, long * d))).collect();
            k.feather(&line, size * wide, paint);
        };
        // The tail first, its outer feathers long and thin.
        for i in [0, 1, 2, 3, 4] {
            for s in [-1.0, 1.0] {
                let out = 1.0 - i as f32 / 4.0;
                let long = 0.13 + 0.25 * out.powi(3);
                feather(self, vec2(s * 0.012, 0.15), FRAC_PI_2 - s * 0.34 * out, long, 0.026, s * 0.12, &half);
            }
        }
        for s in [-1.0, 1.0] {
            let lift = self.rng.within(-0.03, 0.05);
            let bone = [(0.03, -0.07), (0.13, -0.17 - lift), (0.25, -0.17 - lift), (0.33, -0.12 - lift)];
            let bone = through(&bone.map(|(x, y)| vec2(x, y)));
            let on = |t: f32| bone[(t * (bone.len() - 1) as f32) as usize];
            let mirror = |p: Vec2, a: f32| if s > 0.0 { (p, a) } else { (vec2(-p.x, p.y), PI - a) };
            // Long at the tip and short by the body, and two rows of small ones over where they begin.
            for (row, n, far, more, wide) in
                [(0, 19, 0.15, 0.17, 0.031), (1, 15, 0.09, 0.05, 0.028), (2, 13, 0.052, 0.02, 0.024)]
            {
                for i in (0..n).rev() {
                    let t = i as f32 / (n - 1) as f32;
                    let (from, a) = mirror(on(t), lerp(1.62, 0.42, t.powf(1.25)));
                    let paint = if row == 0 && t > 0.45 { &dark } else { [&half, &half, &pale][row] };
                    feather(self, from, a, far + more * t * t, wide, -s * 0.12, paint);
                }
            }
            let line: Vec<Vec2> = bone.iter().map(|p| spot(vec2(p.x * s, p.y))).collect();
            self.pen.strokes(&[brush(&line, |t| size * 0.022 * (1.0 - 0.6 * t))], &pale);
        }
        let body = through(
            &[vec2(0.0, 0.2), vec2(0.0, 0.08), vec2(0.0, -0.06), vec2(0.0, -0.17), vec2(0.0, -0.225)].map(spot),
        );
        let thick = |t: f32| 0.115 * (PI * (0.06 + 0.86 * t.powf(1.1))).sin().max(0.0).powf(0.75);
        let shape = brush(&body, |t| size * thick(t));
        self.pen.fill(std::slice::from_ref(&shape), &pale);
        self.pen.lines(&[shut(&shape)], w, &edge);
        self.pen.within(std::slice::from_ref(&shape));
        // Down on its breast, a dark cap and a throat in colour.
        let mut down = vec![];
        for (j, y) in along(-0.05, 0.17, 0.02).enumerate() {
            for x in along(-0.06, 0.06, 0.02) {
                let x = x + if j % 2 == 0 { 0.0 } else { 0.01 };
                down.push(vec![spot(vec2(x, y)), spot(vec2(x * 0.92, y + 0.011))]);
            }
        }
        self.pen.lines(&down, w * 0.7, &half);
        let mark = hex(self.inks.mark);
        self.pen.fill(&[circle(spot(vec2(0.0, -0.125)), size * 0.055)], &mark);
        self.pen.fill(&[circle(spot(vec2(0.0, -0.205)), size * 0.052)], &dark);
        self.pen.free();
        let beak = self.drop(spot(vec2(0.0, -0.21)), turn.rotate(vec2(0.0, -1.0)), size * 0.055, size * 0.02);
        self.pen.fill(&[beak], &dark);
    }

    /// Planets in line, from the neck down.
    pub fn planets(&mut self, at: Vec2, size: f32) {
        let mut sizes = [0.05, 0.078, 0.165, 0.112, 0.062];
        if self.rng.part() < 0.5 {
            sizes.reverse();
        }
        let gap = 0.035;
        let all = 2.0 * sizes.iter().sum::<f32>() + gap * (sizes.len() - 1) as f32;
        let bow = self.rng.sign() * self.rng.within(0.04, 0.12);
        let path = |t: f32| at + vec2(bow * (1.0 - (2.0 * t - 1.0).powi(2)) - bow * 0.5, t - 0.5) * size;
        let orbit: Vec<Vec2> = along(-0.03, 1.03, 0.02).map(path).collect();
        let faint = self.tone(0.55);
        self.pen.lines(&[orbit], self.wide * 0.9, &faint);
        let (mut t, mut there) = (0.0, vec![]);
        let first = self.rng.below(3);
        for (i, r) in sizes.into_iter().enumerate() {
            let p = path((t + r) / all);
            t += 2.0 * r + gap;
            let r = r / all * size;
            // The largest has bands and the next one rings.
            let kind = if r > 0.13 * size {
                0
            } else if r > 0.09 * size {
                1
            } else {
                2 + (first + i) % 3
            };
            self.planet(p, r, kind);
            there.push((p, if kind == 1 { r * 2.2 } else { r }));
        }
        let mut stars = vec![];
        for _ in 0..40 {
            let p = at + vec2(self.rng.within(-0.36, 0.36), self.rng.within(-0.5, 0.5)) * size;
            let r = size * self.rng.within(0.008, 0.03);
            if stars.len() < 15 && there.iter().all(|(q, far)| p.distance(*q) > far + r * 2.0) {
                there.push((p, r * 3.0));
                let ray = |i: i32| p + polar(i as f32 * PI / 4.0, if i % 2 == 0 { r } else { r * 0.2 });
                stars.push(sharp(&(0..8).map(ray).collect::<Vec<_>>()));
            }
        }
        self.pen.strokes(&stars, &hex(self.inks.line));
    }

    fn planet(&mut self, at: Vec2, r: f32, kind: usize) {
        let w = self.wide;
        let tilt = self.rng.sign() * self.rng.within(0.2, 0.5);
        let turn = Vec2::from_angle(tilt);
        let odd = self.rng.part() * 60.0;
        let spot = |p: Vec2| at + turn.rotate(p) * r;
        let disc = circle(at, r);
        let ring = |from: f32| -> Vec<Vec<Vec2>> {
            [(1.45, 0.13), (1.72, 0.2), (2.0, 0.1)]
                .map(|(far, wide)| {
                    let line: Vec<Vec2> =
                        along(from, from + PI, 0.1).map(|a| spot(polar(a, far) * vec2(1.0, 0.27))).collect();
                    // Narrower where it is seen from the side.
                    brush(&line, |t| r * wide * (0.38 + 0.62 * (2.0 * t - 1.0).abs().powi(2)))
                })
                .into()
        };
        let [pale, half, dark] = [1.0, 0.7, 0.42].map(|t| hex(self.body(t)));
        let (accent, cloth, mark) = (hex(self.inks.accent), hex(self.inks.cloth), hex(self.inks.mark));
        // Nothing of the line they hang on, or of the far half of a ring, touches them.
        if kind == 1 {
            self.pen.strokes(&ring(PI), &accent);
        }
        self.pen.fill(&[circle(at, r + w * 2.5)], &cloth);
        self.pen
            .fill(std::slice::from_ref(&disc), if kind == 4 { &accent } else { [&pale, &half, &half, &dark][kind] });
        self.pen.within(std::slice::from_ref(&disc));
        match kind {
            0 | 1 => {
                for (k, y) in along(-0.8, 0.8, 0.27).enumerate() {
                    let edge = |s: f32| -> Vec<Vec2> {
                        along(-1.2, 1.2, 0.06)
                            .map(|x| {
                                let stir = 0.13 * self.noise.at(vec2(x * 2.2 + odd, y * 3.0 + s), 3);
                                spot(vec2(x, y + 0.12 * x * x * y.signum() * -0.6 + s * 0.075 + stir))
                            })
                            .collect()
                    };
                    let band: Vec<Vec2> = edge(-1.0).into_iter().chain(edge(1.0).into_iter().rev()).collect();
                    self.pen.fill(&[band], [&dark, &half, &cloth][k % 3]);
                }
                if kind == 0 {
                    for (far, paint) in [(1.25, &cloth), (1.0, &mark), (0.5, &pale)] {
                        let round = circle(Vec2::ZERO, 1.0).into_iter();
                        let storm = round.map(|p| spot(p * vec2(0.24, 0.13) * far + vec2(0.3, 0.34)));
                        self.pen.fill(&[storm.collect()], paint);
                    }
                }
            }
            2 => {
                for _ in 0..11 {
                    let p = polar(self.rng.part() * TAU, self.rng.part().sqrt() * 0.92);
                    let far = self.rng.within(0.07, 0.24);
                    self.pen.fill(&[circle(at + p * r, far * r)], &pale);
                    self.pen.fill(&[circle(at + (p + far * 0.2) * r, far * 0.78 * r)], &dark);
                }
            }
            3 => {
                // Lit from one side.
                let far = self.rng.within(0.1, 0.5);
                let lit = along(-FRAC_PI_2, FRAC_PI_2, 0.1).map(|a| polar(a, 1.02));
                let back = along(FRAC_PI_2, -FRAC_PI_2, 0.1).map(|a| polar(a, 1.02) * vec2(far, 1.0));
                self.pen.fill(&[lit.chain(back).map(spot).collect()], &pale);
            }
            _ => {
                let lines: Vec<_> = along(-0.9, 0.9, 0.2)
                    .map(|y| {
                        let wave = |x: f32| spot(vec2(x, y + 0.16 * self.noise.at(vec2(x * 1.6 + odd, y * 1.4), 2)));
                        brush(&along(-1.1, 1.1, 0.07).map(wave).collect::<Vec<_>>(), |t| r * 0.05 * (0.4 + t))
                    })
                    .collect();
                self.pen.strokes(&lines, &cloth);
            }
        }
        self.pen.free();
        if kind == 1 {
            // The near half passes in front.
            for front in ring(0.0) {
                self.pen.strokes(std::slice::from_ref(&front), &accent);
                self.pen.lines(&[shut(&front)], w * 0.9, &cloth);
            }
        }
    }

    /// Blooms across the shoulders and down both sleeves, the largest between the shoulder blades.
    pub fn garland(&mut self, size: f32) {
        let u = size / 43.0;
        for (x, y, r) in [(58.0, 40.0, 4.2), (45.5, 28.5, 5.2), (32.5, 17.5, 6.4), (16.5, 14.5, 7.6)] {
            for side in [-1.0, 1.0] {
                let p = vec2(x + 0.5 * self.rng.about(), y + 0.5 * self.rng.about()) * vec2(side, 1.0);
                // Leaves point along the row.
                for a in [0.5, 1.5, -0.7] {
                    let a = if side > 0.0 { a } else { PI - a } + 0.2 * self.rng.about();
                    self.leaf(p + polar(a, r * u * 0.6), a, r * u * 1.25);
                }
                if r == 5.2 || r == 7.6 {
                    self.flower(p, r * u * 1.12, if side > 0.0 { 0.9 } else { PI - 0.9 });
                } else {
                    self.peony(p, r * u);
                }
            }
        }
        for a in [0.35, 1.1, PI - 1.1, PI - 0.35] {
            self.leaf(vec2(0.0, 17.0) + polar(a, 6.0 * u), a, 10.5 * u);
        }
        self.peony(vec2(0.0, 17.0), 9.6 * u);
        let paint = hex(self.body(0.9));
        for _ in 0..9 {
            let p = vec2(self.rng.within(-17.0, 17.0), self.rng.within(31.0, 50.0));
            let way = polar(self.rng.part() * TAU, 1.0);
            let petal = self.drop(p, way, 1.9 * u, 1.0 * u);
            self.pen.fill(&[petal], &paint);
        }
    }

    /// A lotus in flower over one of its leaves, with a bud beside it.
    pub fn lotus(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let spot = |x: f32, y: f32| at + vec2(x * side, y) * size;
        let bark = self.tone(0.7);
        let stems = [
            (through(&[spot(0.0, -0.1), spot(0.03, 0.12), spot(-0.01, 0.34), spot(0.02, 0.52)]), 0.017),
            (through(&[spot(0.3, -0.12), spot(0.25, 0.08), spot(0.12, 0.3), spot(0.03, 0.5)]), 0.01),
        ];
        self.pen.strokes(&stems.map(|(line, wide)| brush(&line, |_| size * wide)), &bark);
        // The leaf is round, seen from low down, with a rim that waves.
        let (middle, odd) = (spot(-0.1, 0.33), self.rng.part() * 50.0);
        let pad = |a: f32, far: f32| {
            let wave = 1.0 + 0.1 * self.noise.at(vec2(a.cos(), a.sin()) * 1.6 + odd, 2);
            middle
                + polar(a, size * 0.3 * far * wave) * vec2(1.0, 0.36)
                + vec2(0.0, size * 0.03 * (3.0 * a + odd).sin() * far)
        };
        let rim: Vec<Vec2> = along(0.0, TAU - 0.05, 0.05).map(|a| pad(a, 1.0)).collect();
        let ribs = along(0.0, TAU, TAU / 19.0).map(|a| (a, 0.97)).chain(along(0.1, TAU, TAU / 19.0).map(|a| (a, 0.55)));
        let ribs: Vec<_> = ribs
            .map(|(a, to)| {
                let line: Vec<Vec2> = along(1.0 - to + 0.04, 0.97, 0.08).map(|d| pad(a + 0.05 * d, d)).collect();
                brush(&line, |t| self.wide * (1.5 - t))
            })
            .collect();
        let (deep, edge) = (hex(self.shade(0.5)), hex(self.inks.cloth));
        self.pen.fill(&[rim], &deep);
        self.pen.strokes(&ribs, &edge);
        let bud = [self.body(0.45), self.body(0.9)];
        for (a, fat) in [(-0.16, 0.2), (0.16, 0.2), (0.0, 0.21)] {
            self.blade(spot(0.3, -0.1), a - FRAC_PI_2, size * 0.2, fat, -a * 1.6, bud);
        }
        // Petals from the back to the front: each row shorter, wider and more upright than the one behind.
        let heart = spot(0.0, -0.1);
        let rows: [(i32, f32, f32, f32, f32); 4] = [
            (9, 0.31, 1.5, 0.17, 0.36),
            (7, 0.34, 1.02, 0.19, 0.6),
            (6, 0.31, 0.78, 0.22, 0.8),
            (5, 0.24, 1.18, 0.27, 1.0),
        ];
        for (row, (n, long, spread, fat, lit)) in rows.into_iter().enumerate() {
            let paints = [self.body(lit * 0.42), self.body(lit)];
            // The outermost first, so that the middle one lies on top.
            let mut order: Vec<f32> = (0..n).map(|i| i as f32 / (n - 1) as f32 * 2.0 - 1.0).collect();
            order.sort_by(|a, b| b.abs().total_cmp(&a.abs()));
            for s in order {
                let a = s * spread + 0.05 * self.rng.about();
                let from = heart + vec2(s * 0.045, 0.012 * row as f32) * size;
                let far = size * long * (1.0 - 0.12 * s * s) * self.rng.within(0.94, 1.05);
                self.blade(from, a - FRAC_PI_2, far, fat, -0.5 * a, paints);
            }
        }
        let mark = hex(self.inks.mark);
        let grains: Vec<_> = (0..11)
            .map(|i| heart + polar(-FRAC_PI_2 + (i as f32 - 5.0) * 0.2, size * self.rng.within(0.25, 0.28)))
            .map(|p| circle(p - vec2(0.0, size * 0.01), size * 0.006))
            .collect();
        self.pen.strokes(&grains, &mark);
    }

    /// An iris: three petals that stand, and three that fall.
    fn bloom(&mut self, at: Vec2, r: f32, side: f32) {
        let (up, down) = ([self.body(0.35), self.body(0.8)], [self.body(0.5), self.body(1.0)]);
        for (a, long, bend) in [(-0.62, 0.9, 1.1), (0.62, 0.92, -1.1), (0.04, 1.0, 0.3)] {
            self.blade(at + vec2(a * 0.12 * r, 0.0), a * side - FRAC_PI_2, r * long, 0.34, bend * side, up);
        }
        let mark = hex(self.inks.mark);
        for (a, long, bend) in [(1.35, 1.0, 1.2), (-1.3, 0.96, -1.25), (0.1, 1.06, -0.2)] {
            let turn = FRAC_PI_2 - a * side;
            self.blade(at, turn, r * long, 0.33, bend * side, down);
            // The beard, which is what bees look for.
            let hairs: Vec<_> = (0..16)
                .map(|i| {
                    let d = 0.08 + 0.022 * i as f32;
                    let p = at + polar(turn + bend * side * 0.55 * d.powf(1.4), r * long * d);
                    let out = turn + if i % 2 == 0 { 0.9 } else { -0.9 };
                    brush(&[p, p + polar(out, r * 0.045), p + polar(out - 0.2, r * 0.085)], |t| r * 0.022 * (1.2 - t))
                })
                .collect();
            self.pen.strokes(&hairs, &mark);
        }
        for a in [-0.7, 0.7] {
            self.blade(at - vec2(0.0, r * 0.04), a - FRAC_PI_2, r * 0.36, 0.2, a, down);
        }
    }

    /// Irises among leaves like swords.
    pub fn iris(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let spot = |x: f32, y: f32| at + vec2(x * side, y) * size;
        let green = [self.shade(0.28), self.shade(0.62)];
        for (x, a, long, bend) in [
            (-0.02, -0.34, 0.62, -0.5),
            (0.1, 0.4, 0.56, 0.6),
            (0.04, 0.16, 0.7, 0.35),
            (0.0, -0.12, 0.52, -0.9),
            (0.08, 0.62, 0.36, 0.9),
        ] {
            self.blade(spot(x, 0.53), a * side - FRAC_PI_2, size * long, 0.045, bend * side, green);
        }
        let stems = [
            (through(&[spot(0.03, 0.53), spot(0.0, 0.2), spot(-0.05, -0.1)]), 0.02),
            (through(&[spot(0.05, 0.53), spot(0.12, 0.35), spot(0.2, 0.2)]), 0.014),
            (through(&[spot(0.0, 0.16), spot(-0.12, 0.05), spot(-0.23, -0.05)]), 0.011),
        ];
        let bark = self.tone(0.7);
        self.pen.strokes(&stems.map(|(line, wide)| brush(&line, |t| size * wide * (1.0 - 0.3 * t))), &bark);
        let bud = [self.body(0.45), self.body(0.9)];
        self.blade(spot(-0.22, -0.03), -FRAC_PI_2 - 0.35 * side, size * 0.17, 0.15, 0.3 * side, bud);
        self.bloom(spot(0.2, 0.17), size * 0.185, side);
        self.bloom(spot(-0.05, -0.2), size * 0.3, -side);
    }

    /// One butterfly. `fold` is how far its wings are open, from 0 to 1.
    fn butterfly(&mut self, at: Vec2, r: f32, turn: f32, fold: f32) {
        let w = self.wide.min(r * 0.03);
        let turn = Vec2::from_angle(turn);
        let fore = [
            (0.03, -0.04),
            (0.24, -0.4),
            (0.6, -0.74),
            (0.94, -0.84),
            (0.93, -0.6),
            (0.78, -0.3),
            (0.62, -0.06),
            (0.3, 0.03),
        ];
        let hind = [
            (0.03, 0.0),
            (0.38, 0.03),
            (0.62, 0.16),
            (0.68, 0.4),
            (0.55, 0.62),
            (0.46, 0.7),
            (0.41, 0.95),
            (0.33, 0.7),
            (0.16, 0.42),
        ];
        let (rim, pane, edge) = (hex(self.body(0.5)), hex(self.body(1.0)), hex(self.inks.cloth));
        let mark = hex(self.inks.mark);
        for (shape, dots) in [(&hind[..], 5), (&fore[..], 6)] {
            for (side, open) in [(-1.0, fold), (1.0, 1.0)] {
                let spot = |p: Vec2| at + turn.rotate(vec2(p.x * side * open, p.y - 0.06 * p.x * (1.0 - open))) * r;
                let points: Vec<Vec2> = shape.iter().chain(&shape[..1]).map(|(x, y)| vec2(*x, *y)).collect();
                let (line, root) = (through(&points), points[0]);
                let outline: Vec<Vec2> = line.iter().map(|p| spot(*p)).collect();
                self.pen.fill(std::slice::from_ref(&outline), &rim);
                // Panes of colour between the veins, each a little short of the rim.
                let n = line.len();
                let from = n / 9;
                let panes = 6;
                let step = (n - 2 * from) as f32 / panes as f32;
                let mut out = vec![];
                for k in 0..panes {
                    let (a, b) = (from as f32 + step * (k as f32 + 0.09), from as f32 + step * (k as f32 + 0.91));
                    let on = |t: f32, d: f32| spot(root.lerp(line[(lerp(a, b, t) as usize).min(n - 1)], d));
                    let reach = 0.84 - 0.05 * (k % 2) as f32;
                    let mut pane = sharp(&[on(0.0, 0.2)]);
                    pane.extend(along(0.0, 1.0, 0.14).map(|t| on(t, reach)));
                    pane.extend(sharp(&[on(1.0, 0.2)]));
                    out.push(pane);
                }
                self.pen.fill(&out, &pane);
                let spots: Vec<_> = (0..dots)
                    .map(|k| line[(from as f32 + (n - 2 * from) as f32 * (k as f32 + 0.5) / dots as f32) as usize])
                    .map(|p| circle(spot(root.lerp(p, 0.92)), r * 0.022))
                    .collect();
                self.pen.strokes(&spots, &mark);
                self.pen.lines(&[shut(&outline)], w, &edge);
            }
        }
        let place = |x: f32, y: f32| at + turn.rotate(vec2(x, y)) * r;
        let body = through(&[place(0.0, -0.2), place(0.0, 0.0), place(0.0, 0.2), place(0.0, 0.44)]);
        let dark = self.tone(0.85);
        self.pen.strokes(&[brush(&body, |t| r * 0.085 * (PI * (0.12 + 0.8 * t)).sin().powf(0.6))], &dark);
        let feelers = [-1.0, 1.0].map(|s| through(&[place(0.0, -0.18), place(s * 0.09, -0.4), place(s * 0.22, -0.56)]));
        self.pen.lines(&feelers, w * 0.9, &dark);
    }

    /// One large butterfly, and those that follow it up to a shoulder.
    pub fn butterflies(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let way = [
            (-0.3, 0.46),
            (-0.1, 0.4),
            (-0.34, 0.2),
            (0.27, 0.27),
            (0.33, -0.12),
            (-0.02, -0.27),
            (0.24, -0.36),
            (0.4, -0.47),
        ];
        let sizes = [0.07, 0.115, 0.1, 0.09, 0.12, 0.09, 0.075, 0.05];
        for ((x, y), r) in way.into_iter().zip(sizes) {
            let p = at + vec2(x * side + 0.012 * self.rng.about(), y + 0.012 * self.rng.about()) * size;
            let turn = side * self.rng.within(-0.2, 1.0);
            let open = self.rng.within(0.3, 0.95);
            self.butterfly(p, size * r, turn, open);
        }
        let (open, turn) = (self.rng.within(0.72, 1.0), side * self.rng.within(0.12, 0.5));
        self.butterfly(at + vec2(-0.05 * side, 0.02) * size, size * 0.3, turn, open);
    }

    /// Birds going up through a bank of cloud.
    pub fn flock(&mut self, at: Vec2, size: f32) {
        let odd = self.rng.part() * 90.0;
        let side = self.rng.sign();
        // Heaps of round heads, large in the middle of each bank and small at its ends.
        let mut heads = vec![];
        for (x, y, wide, high, n) in
            [(-0.08, 0.4, 0.43, 0.17, 17), (0.2, 0.13, 0.27, 0.12, 13), (-0.25, -0.14, 0.17, 0.07, 9)]
        {
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let r = high * (0.38 + 0.5 * (1.0 - t * t)) * self.rng.within(0.65, 1.1);
                let up = high * 0.75 * (1.0 - t * t) * self.rng.part();
                heads.push((vec2(side * (x + wide * t), y - up), r));
                heads.push((vec2(side * (x + wide * t * 0.9), y + high * 0.1), high * 0.42 * (1.0 - 0.6 * t * t)));
            }
        }
        let noise = &self.noise;
        let step = size / 190.0;
        let (lo, hi) = (at - vec2(0.56, 0.42) * size, at + vec2(0.56, 0.56) * size);
        // How far within the nearest head, and how much that head is turned to the light.
        let cloud = |p: Vec2| {
            let q = (p - at) / size;
            let q = q + 0.011 * vec2(noise.at(q * 17.0 + odd, 3), noise.at(q * 17.0 - odd, 3));
            let of = |(c, r): &(Vec2, f32)| (*r - q.distance(*c), (q - *c).dot(vec2(-0.45 * side, -0.9)) / *r);
            heads.iter().map(of).fold((-1.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
        };
        let whole = Grid::new(lo, hi, step, |p| cloud(p).0 * 30.0).shapes();
        // On pale cloth it is the shade that is printed.
        let pale = self.pale();
        let ink = |t: f32| if pale { 1.1 - t } else { t };
        let (deep, edge) = (self.tone(ink(0.42)), hex(self.inks.cloth));
        self.pen.fill(&whole, &deep);
        for (t, least) in [(0.72, -0.1), (1.0, 0.3)] {
            let lit = |p: Vec2| {
                let (d, turned) = cloud(p);
                (d * 30.0).min(turned - least)
            };
            let paint = self.tone(ink(t));
            let shapes = Grid::new(lo, hi, step, lit).shapes();
            self.pen.fill(&shapes.into_iter().filter(|s| s.len() > 7).collect::<Vec<_>>(), &paint);
        }
        // Their way up bends from one side to the other, and the near ones are large.
        let paints = [hex(self.inks.accent), hex(self.inks.mark)];
        let paint = &paints[usize::from(self.inks.accent == self.inks.line)];
        for i in 0..15 {
            let t = i as f32 / 14.0;
            let path = vec2(side * (0.42 * (4.4 * t + 0.35).sin() - 0.06), lerp(0.27, -0.5, t));
            let p = at + (path + vec2(0.03 * self.rng.about(), 0.015 * self.rng.about())) * size;
            let span = size * lerp(0.27, 0.07, t.powf(0.6)) * self.rng.within(0.85, 1.1);
            let bird = self.bird(p, span, side);
            // A gap around each, so that it stands clear of the cloud.
            self.pen.lines(&bird.iter().map(|b| shut(b)).collect::<Vec<_>>(), self.wide * 2.6, &edge);
            self.pen.strokes(&bird, paint);
        }
    }

    /// A pair of wings, folded down the back.
    pub fn wings(&mut self, at: Vec2, size: f32) {
        let [pale, half, dark] = [1.0, 0.82, 0.62].map(|t| hex(self.body(t)));
        let accent = hex(self.inks.mark);
        let lift = self.rng.within(-0.03, 0.04);
        for s in [-1.0, 1.0] {
            let spot = |p: Vec2| at + vec2(p.x * s, p.y) * size;
            let bone = [(0.035, -0.12), (0.12, -0.3 - lift), (0.27, -0.42 - lift), (0.4, -0.36 - lift), (0.45, -0.22)];
            let bone = through(&bone.map(|(x, y)| vec2(x, y)));
            let on = |t: f32| bone[(t * (bone.len() - 1) as f32) as usize];
            // Four rows, from the long ones below to the small ones that cover them.
            for (row, n, far, more, wide) in [
                (0, 15, 0.24, 0.5, 0.047),
                (1, 15, 0.2, 0.26, 0.043),
                (2, 14, 0.13, 0.12, 0.038),
                (3, 13, 0.075, 0.05, 0.033),
            ] {
                for i in 0..n {
                    let t = i as f32 / (n - 1) as f32;
                    let a = lerp(1.95, 1.42, t.powf(0.8)) + 0.03 * self.rng.about();
                    let long = far + more * (t * 1.15).min(1.0).powf(1.3) * (1.0 - 0.25 * ((t - 0.8) / 0.2).max(0.0));
                    let from = on(t);
                    let bend = lerp(0.1, 0.42, t);
                    let line: Vec<Vec2> =
                        along(0.0, 1.0, 0.1).map(|d| spot(from + polar(a + bend * d * d, long * d))).collect();
                    let paint = match row {
                        0 if i % 5 == 3 => &accent,
                        0 => &dark,
                        1 | 2 => &half,
                        _ => &pale,
                    };
                    self.feather(&line, size * wide, paint);
                }
            }
            let line: Vec<Vec2> = bone.iter().map(|p| spot(*p)).collect();
            let shape = brush(&line, |t| size * 0.05 * (1.0 - 0.45 * t) * (t * 9.0).min(1.0).powf(0.5));
            self.pen.strokes(&[shape], &pale);
            // Down along it, too short to be feathers.
            let mut down = vec![];
            for i in (6..line.len() - 2).step_by(2) {
                let p = line[i] + vec2(s * self.rng.about(), self.rng.about()) * size * 0.007;
                down.push(self.drop(p, vec2(s * 0.1, 1.0).normalize(), size * 0.02, size * 0.006));
            }
            self.pen.strokes(&down, &hex(self.inks.cloth));
        }
    }

    /// Strips cut from a picture, with nothing on them but eyes.
    pub fn eyes(&mut self, at: Vec2, size: f32) {
        let side = self.rng.sign();
        let rows = 2 + self.rng.below(2);
        let (tall, gap) = ((1.0 - 0.045 * (rows - 1) as f32) / rows as f32 * 0.94, 0.045);
        let look = self.rng.within(-0.22, 0.22);
        let first = self.rng.below(2);
        for row in 0..rows {
            let y = -0.47 + tall * (row as f32 + 0.5) + gap * row as f32;
            let half = vec2(0.4, tall * 0.5) * size;
            let c = at + vec2(side * if row % 2 == 0 { -0.035 } else { 0.035 }, y) * size;
            // Its edges are cut by hand.
            let corner =
                |x: f32, y: f32, r: &mut Rng| c + half * vec2(x, y) + vec2(r.about(), r.about()) * size * 0.004;
            let strip = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| corner(x, y, &mut self.rng));
            let other = if self.inks.accent == self.inks.line { self.inks.mark } else { self.inks.accent };
            let (paper, ink) = match ((row + first).is_multiple_of(2), self.pale()) {
                (true, false) => (self.inks.line, self.inks.cloth),
                (false, false) => (other, self.inks.cloth),
                (true, true) => (self.inks.cloth, self.inks.line),
                (false, true) => (mix(other, self.inks.cloth, 0.4), self.inks.line),
            };
            let strip = sharp(&strip);
            self.pen.fill(std::slice::from_ref(&strip), &hex(paper));
            let frame = strip.clone();
            self.pen.within(&[strip]);
            let r = half.x * 0.36;
            for s in [-1.0, 1.0] {
                self.eye(
                    c + vec2(s * half.x * 0.5, half.y * if rows == 2 { 0.2 } else { 0.25 }),
                    r,
                    s,
                    look,
                    [paper, ink],
                );
            }
            // The bridge of the nose, in a few strokes.
            let nose: Vec<_> = (0..7)
                .map(|i| {
                    let x = side * (0.02 + 0.028 * i as f32) * half.x;
                    let line = [(x, 0.1 + 0.1 * i as f32), (x * 1.15, 0.55), (x * 1.5, 1.1)]
                        .map(|(x, y)| c + vec2(x, y * half.y));
                    brush(&through(&line), |t| self.wide * 1.5 * (0.3 + t))
                })
                .collect();
            self.pen.strokes(&nose, &hex(ink));
            self.pen.free();
            if self.pale() {
                self.pen.lines(&[shut(&frame)], self.wide * 3.0, &hex(ink));
            }
        }
    }

    /// One eye and its brow. `s` is the side of the face it is on, and `r` half its width.
    fn eye(&mut self, at: Vec2, r: f32, s: f32, look: f32, [paper, ink]: [Rgb; 2]) {
        let spot = |x: f32, y: f32| at + vec2(x * s, y) * r;
        let (dark, white) = (hex(ink), hex(mix(paper, ink, 0.0)));
        let upper =
            through(&[spot(-1.0, 0.16), spot(-0.55, -0.28), spot(0.05, -0.46), spot(0.6, -0.3), spot(1.02, 0.02)]);
        let lower = through(&[spot(1.02, 0.02), spot(0.6, 0.3), spot(0.05, 0.38), spot(-0.6, 0.27), spot(-1.0, 0.16)]);
        let almond: Vec<Vec2> = upper.iter().chain(&lower).copied().collect();
        self.pen.fill(std::slice::from_ref(&almond), &white);
        self.pen.within(std::slice::from_ref(&almond));
        let heart = at + vec2(look, -0.06) * r;
        self.pen.fill(&[circle(heart, r * 0.44)], &dark);
        // Its threads run in from the rim, and leave the light in it alone.
        let threads: Vec<_> = (0..46)
            .map(|i| {
                let a = i as f32 * TAU / 46.0;
                let (from, to) = (self.rng.within(0.38, 0.41), self.rng.within(0.21, 0.31));
                brush(
                    &[
                        heart + polar(a, r * from),
                        heart + polar(a + 0.03, r * (from + to) / 2.0),
                        heart + polar(a, r * to),
                    ],
                    |t| r * 0.036 * (1.0 - 0.7 * t),
                )
            })
            .collect();
        self.pen.strokes(&threads, &hex(mix(ink, paper, 0.75)));
        self.pen.fill(&[circle(heart + vec2(-0.13, -0.15) * r, r * 0.085)], &white);
        // The lid's shadow.
        self.pen.strokes(&[brush(&upper, |t| r * 0.22 * (PI * t).sin())], &dark);
        self.pen.free();
        self.pen.strokes(&[brush(&upper, |t| r * (0.035 + 0.13 * (PI * t.powf(1.3)).sin()))], &dark);
        self.pen.strokes(&[brush(&lower, |t| r * 0.045 * (1.0 - 0.75 * t) + self.wide * 0.4)], &dark);
        let n = upper.len();
        let mut hairs = vec![];
        for i in 0..19 {
            let t = 0.16 + 0.82 * i as f32 / 18.0;
            let p = upper[(t * (n - 1) as f32) as usize];
            let out = lerp(-2.0, -0.32, t.powf(1.3)) + 0.05 * self.rng.about();
            let long = r * (0.12 + 0.27 * t * t) * self.rng.within(0.85, 1.15);
            let to = |d: f32| p + polar(out - 0.55 * d, long * d) * vec2(s, 1.0);
            hairs.push(brush(&[to(0.0), to(0.35), to(0.7), to(1.0)], |d| r * 0.045 * (1.0 - 0.85 * d)));
        }
        for i in 0..9 {
            let p = lower[((0.06 + 0.055 * i as f32) * (n - 1) as f32) as usize];
            let to = p + vec2(s * (0.13 - 0.02 * i as f32), 0.13) * r;
            hairs.push(brush(&[p, p.lerp(to, 0.5), to], |d| r * 0.026 * (1.0 - 0.8 * d)));
        }
        let crease =
            through(&[spot(-0.86, -0.12), spot(-0.45, -0.5), spot(0.1, -0.66), spot(0.7, -0.5), spot(1.08, -0.2)]);
        hairs.push(brush(&crease, |t| r * 0.05 * (PI * t).sin()));
        // The brow, hair by hair.
        let brow = through(&[spot(-1.05, -0.8), spot(-0.4, -1.05), spot(0.4, -1.12), spot(1.25, -0.74)]);
        let m = brow.len();
        for i in 0..58 {
            let t = i as f32 / 57.0;
            let p = brow[(t * (m - 1) as f32) as usize] + vec2(0.0, 0.055 * self.rng.about()) * r * (1.0 - 0.75 * t);
            let a = lerp(-1.0, 0.42, t.powf(0.7)) + 0.09 * self.rng.about();
            let to = p + polar(a, r * lerp(0.27, 0.2, t)) * vec2(s, 1.0);
            hairs.push(brush(&[p, p.lerp(to, 0.5), to], |d| r * 0.048 * (1.0 - 0.8 * d)));
        }
        self.pen.strokes(&hairs, &dark);
    }

    /// What light falls on, in `n` flat tones, and its features cut into it.
    fn sculpt(&mut self, head: &Head, at: Vec2, unit: f32, n: usize, ink: Rgb) {
        let (lo, hi) =
            if head.disc { (vec2(-1.1, -1.1), vec2(1.1, 1.1)) } else { (vec2(-1.25, -1.2), vec2(1.25, 1.62)) };
        let (odd, pale) = (self.rng.part() * 40.0, self.pale());
        let noise = &self.noise;
        let light = Grid::new(at + lo * unit, at + hi * unit, unit / 58.0, |p| {
            let q = (p - at) / unit;
            // Torn off below the neck.
            let ends =
                if head.disc { 1.0 } else { ((1.33 + 0.2 * noise.at(q * 2.6 + odd, 4) - q.y) * 9.0).clamp(-1.0, 1.0) };
            head.lit(q).map_or(-0.2, |v| if pale { 1.06 - v } else { v }.min(ends))
        });
        for i in 0..n {
            let t = (i as f32 + 0.5) / n as f32;
            // In a few tones the darkest are left to the cloth.
            let from = if n < 5 { [0.2, 0.36, 0.56, 0.8][i] } else { 0.12 + 0.8 * i as f32 / n as f32 };
            let paint = hex(mix(self.inks.cloth, ink, if n < 5 { [0.22, 0.6, 1.0, 1.0][i] } else { t }));
            let shapes: Vec<_> = light.level(from).into_iter().filter(|l| l.len() > 7).collect();
            self.pen.fill(&shapes, &paint);
        }
        let cut = hex(if pale { ink } else { self.inks.cloth });
        let lines = head.features().into_iter().map(|(line, wide)| {
            let line: Vec<Vec2> = line.iter().map(|p| at + *p * unit).collect();
            brush(&line, |t| unit * wide * (PI * (0.08 + 0.84 * t)).sin())
        });
        self.pen.strokes(&lines.collect::<Vec<_>>(), &cut);
    }

    /// The sun with a sleeping face.
    pub fn day(&mut self, at: Vec2, size: f32, tones: usize) {
        let r = size * 0.27;
        let turn = self.rng.part() * 0.2;
        let (ray, flame, edge) = (hex(self.inks.accent), self.tone(0.95), hex(self.inks.cloth));
        let n = 12 + 2 * self.rng.below(3);
        for i in 0..2 * n {
            let a = turn + i as f32 * PI / n as f32;
            let (from, wide) = (r * 1.1, r * 7.4 / n as f32 * 0.42);
            let shape = if i % 2 == 0 {
                let far = size * 0.5;
                let line: Vec<Vec2> = along(0.0, 1.0, 0.05).map(|t| at + polar(a, lerp(from, far, t))).collect();
                brush(&line, |t| wide * (1.0 - t))
            } else {
                let far = size * 0.46;
                let line: Vec<Vec2> = along(0.0, 1.0, 0.04)
                    .map(|t| at + polar(a + 0.075 * (t * TAU).sin() * (0.4 + t), lerp(from, far, t)))
                    .collect();
                brush(&line, |t| wide * 1.15 * (1.0 - t).powf(0.8))
            };
            let paint = if i % 2 == 0 { &ray } else { &flame };
            self.pen.fill(std::slice::from_ref(&shape), paint);
            // A line down the middle of each.
            let mid: Vec<Vec2> = (0..shape.len() / 2).map(|k| (shape[k] + shape[shape.len() - 1 - k]) / 2.0).collect();
            self.pen.strokes(&[brush(&mid[..mid.len() * 2 / 3], |t| self.wide * 1.4 * (1.0 - t))], &edge);
        }
        self.pen.fill(&[circle(at, r * 1.06)], &edge);
        let head = Head::new(self.rng.sign() * 0.02, 0.0, 0.0, true);
        let ink = self.inks.line;
        self.sculpt(&head, at, r / 1.06, tones, ink);
    }

    /// A face with flowers where its hair would be.
    pub fn face(&mut self, at: Vec2, size: f32, tones: usize) {
        let side = self.rng.sign();
        let head = Head::new(side * self.rng.within(0.28, 0.5), self.rng.within(-0.06, 0.1), side * 0.1, false);
        let unit = size / 2.75;
        let c = at + vec2(0.0, 0.02 * size);
        let skin = self.inks.line;
        // The other colour is for the flowers.
        if self.inks.body == skin {
            std::mem::swap(&mut self.inks.body, &mut self.inks.mark);
        }
        let top = c + head.spot(glam::vec3(0.0, 0.5, -0.05)) * unit;
        for i in 0..9 {
            let a = PI + 0.1 + i as f32 * (PI - 0.2) / 8.0 + 0.1 * self.rng.about();
            let long = unit * self.rng.within(0.5, 0.72);
            self.leaf(top + polar(a, unit * 0.5), a, long);
        }
        self.sculpt(&head, c, unit, tones, skin);
        // From the outside in, so that the ones nearest to the brow come to lie on top.
        let spots = [
            (-0.72, -0.02, 0.25, 1),
            (0.74, 0.0, 0.25, 0),
            (-0.6, -0.36, 0.3, 0),
            (0.62, -0.36, 0.31, 1),
            (-0.24, -0.62, 0.33, 1),
            (0.27, -0.62, 0.3, 0),
            (-0.44, 0.0, 0.24, 0),
            (0.45, 0.0, 0.25, 1),
            (0.02, -0.17, 0.37, 0),
        ];
        for (x, y, r, kind) in spots {
            let p = top + vec2(x + 0.02 * self.rng.about(), y + 0.02 * self.rng.about()) * unit;
            if kind == 0 {
                self.peony(p, r * unit);
            } else {
                self.flower(p, r * unit * 1.25, (p - top).to_angle());
            }
        }
        let petals: Vec<_> = (0..6)
            .map(|_| {
                let p = c + vec2(self.rng.within(-1.05, 1.05), self.rng.within(0.35, 1.2)) * unit;
                let way = polar(self.rng.part() * TAU, 1.0);
                self.drop(p, way, unit * 0.12, unit * 0.065)
            })
            .collect();
        let paint = hex(self.body(0.95));
        self.pen.fill(&petals, &paint);
    }

    /// What flies over a scene: a crane, a swallow, or a flock far off. `aside` keeps it clear of the middle.
    pub fn aloft(&mut self, which: usize, top: f32, aside: bool) {
        let side = self.rng.sign();
        // Never the colour of a sun it may be in front of.
        (self.inks.body, self.inks.mark) = (self.inks.line, self.inks.accent);
        let at = vec2(side * if aside { 12.0 } else { 6.0 }, (top + 1.0).clamp(24.0, 31.0));
        match which {
            0 => self.crane(at, 31.0, -side, -0.12),
            1 => self.swallow(at - vec2(0.0, 3.0), 25.0),
            _ => {
                let paint = hex(self.inks.line);
                for t in along(0.0, 1.0, 0.125) {
                    // They rise from one side to the other, and look smaller the further they are.
                    let p = vec2(side * lerp(-17.0, 17.0, t), at.y - 13.0 * (2.2 * t).sin());
                    let p = p + vec2(self.rng.about(), 1.6 * self.rng.about());
                    let span = lerp(9.0, 4.0, t) * self.rng.within(0.8, 1.15);
                    let bird = self.bird(p, span, side);
                    self.pen.strokes(&bird, &paint);
                }
            }
        }
    }

    /// A bird too far off to show more than its outline.
    fn bird(&mut self, at: Vec2, span: f32, side: f32) -> Vec<Vec<Vec2>> {
        let (turn, lift) = (Vec2::from_angle(-0.25 + 0.12 * self.rng.about()), self.rng.within(0.1, 0.34));
        let spot = |(x, y): (f32, f32)| at + turn.rotate(vec2(x, y)) * span * vec2(side, 1.0);
        let wing = |far: f32, back: f32| {
            let line = through(&[(0.02, 0.0), (far * 0.45, -lift), (far - back, -lift * 1.25)].map(spot));
            brush(&line, |t| span * 0.17 * (1.0 - t).powf(0.6).max(0.04))
        };
        let body = through(&[(-0.26, 0.06), (0.0, 0.01), (0.2, -0.05)].map(spot));
        vec![wing(0.32, 0.12), wing(-0.42, 0.06), brush(&body, |t| span * 0.11 * (PI * (0.15 + 0.8 * t)).sin())]
    }

    // --- Behind a subject, or around a scene -----------------------------------------------------

    /// A round or a tall window. What is drawn before [`Pen::free`] shows only through it.
    pub fn window(&mut self, at: Vec2, size: f32, round: bool) -> Place {
        let half = if round { Vec2::splat(size * 0.5) } else { vec2(size * 0.36, size * 0.56) };
        let shape = if round { circle(at, half.x) } else { block(at - half, at + half) };
        let edge = if round { circle(at, half.x + 0.5) } else { block(at - half - 0.5, at + half + 0.5) };
        let line = self.tone(0.9);
        self.pen.lines(&[shut(&edge)], self.wide * 1.6, &line);
        self.pen.within(&[shape]);
        Place {
            lo: at - half,
            hi: at + half,
            top: at.y - half.y * lerp(0.0, 0.6, self.how.rise),
            low: at.y + half.y,
            unit: 0.42 * size / 40.0,
        }
    }

    /// Whether two inks are too much alike for one to show on the other.
    fn alike(a: Rgb, b: Rgb) -> bool {
        (0..3).map(|i| i32::from(a[i].abs_diff(b[i])).pow(2)).sum::<i32>() < 160 * 160
    }

    /// Have what comes behind a face be quieter, if it would melt into it.
    pub fn hush(&mut self) {
        if Self::alike(self.inks.ground, self.inks.line) {
            self.inks.ground = mix(self.inks.cloth, self.inks.ground, 0.3);
        }
    }

    /// A disc or panel for a subject to stand out from.
    pub fn backing(&mut self, at: Vec2, size: f32, round: bool) {
        let half = if round { Vec2::splat(size * 0.36) } else { vec2(size * 0.27, size * 0.5) };
        let shape = if round { circle(at, half.x) } else { block(at - half, at + half) };
        let (a, b) = (self.inks.ground, mix(self.inks.cloth, self.inks.ground, if round { 0.85 } else { 0.1 }));
        let paint = self.pen.fade(at - vec2(0.0, half.y), at + vec2(0.0, half.y), &[(0.0, a, 1.0), (1.0, b, 1.0)]);
        self.pen.fill(&[shape], &paint);
        let lines: Vec<_> = along(-half.y, half.y, 0.8 + 0.5 * self.how.scale)
            .map(|y| {
                let x = if round { (half.x * half.x - y * y).max(0.0).sqrt() } else { half.x };
                vec![at + vec2(-x, y), at + vec2(x, y)]
            })
            .collect();
        let faint = hex(mix(self.inks.ground, self.inks.cloth, 0.25));
        self.pen.lines(&lines, self.wide * 0.7, &faint);
    }

    // --- Patches: scraps of other cloth, stitched on by hand ------------------------------------

    /// The cloth of one, with frayed edges, around the middle of the sheet.
    pub fn scrap(&mut self, half: Vec2, kind: usize) {
        let odd = self.rng.part() * 50.0;
        let rim = |p: Vec2| p + 0.09 * vec2(self.noise.at(p * 2.1 + odd, 2), self.noise.at(p * 2.1 - odd, 2));
        let sides = [
            (vec2(-1.0, -1.0), vec2(1.0, -1.0)),
            (vec2(1.0, -1.0), vec2(1.0, 1.0)),
            (vec2(1.0, 1.0), vec2(-1.0, 1.0)),
            (vec2(-1.0, 1.0), vec2(-1.0, -1.0)),
        ];
        let edge: Vec<Vec2> =
            sides.iter().flat_map(|(a, b)| along(0.0, 0.97, 0.05).map(|t| rim(a.lerp(*b, t) * half))).collect();
        let cloth = hex(self.inks.cloth);
        self.pen.fill(std::slice::from_ref(&edge), &cloth);
        self.pen.within(&[edge]);
        let paint = self.tone(0.85);
        self.pattern(kind, -half, half, 1.9, self.wide, &paint);
        self.pen.free();
    }

    /// The stitches that hold it.
    pub fn stitches(&mut self, half: Vec2) {
        let whip = self.rng.part() < 0.4;
        let mut out = vec![];
        for (long, wide, turned) in [(half.x, half.y, false), (half.y, half.x, true)] {
            for t in along(-long + 0.5, long - 0.5, if whip { 0.75 } else { 0.95 }) {
                for s in [-1.0, 1.0] {
                    let (a, b) = if whip {
                        (vec2(t, s * (wide - 0.45)), vec2(t + 0.2, s * (wide + 0.3)))
                    } else {
                        (vec2(t - 0.28, s * (wide - 0.55)), vec2(t + 0.28, s * (wide - 0.55)))
                    };
                    out.push(if turned { vec![vec2(a.y, a.x), vec2(b.y, b.x)] } else { vec![a, b] });
                }
            }
        }
        let paint = self.tone(0.9);
        self.pen.lines(&out, 0.16, &paint);
    }
}
