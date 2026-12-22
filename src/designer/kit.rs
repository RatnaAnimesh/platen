//! What the designer can draw. Quiet on purpose: one ink on one cloth, with one other colour in a few small places.

use super::pen::{Grid, Noise, Pen, Rng, brush, circle, polar, sharp, through, ways};
use crate::print::hex;
use glam::{Vec2, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub type Rgb = [u8; 3];

pub struct Inks {
    pub cloth: Rgb,
    pub line: Rgb,
    pub accent: Rgb,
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

fn block(lo: Vec2, hi: Vec2) -> Vec<Vec2> {
    sharp(&[lo, vec2(hi.x, lo.y), hi, vec2(lo.x, hi.y)])
}

impl Kit {
    pub fn new(pen: Pen, mut rng: Rng, inks: Inks, how: Manner, wide: f32) -> Self {
        Self { pen, noise: Noise::new(&mut rng), rng, inks, how, wide }
    }

    /// From the cloth, at 0, to the ink, at 1.
    fn shade(&self, t: f32) -> Rgb {
        mix(self.inks.cloth, self.inks.line, t)
    }

    fn tone(&self, t: f32) -> String {
        hex(self.shade(t))
    }

    fn accent(&self, t: f32) -> String {
        hex(mix(self.inks.cloth, self.inks.accent, t))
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
        for k in 0..n {
            let near = k as f32 / (n - 1) as f32;
            let base = lerp(at.top + 8.0 * u, at.low - 6.0 * u, near);
            let ridge: Vec<Vec2> = along(at.lo.x - 2.0, at.hi.x + 2.0, 0.9 * u)
                .map(|x| {
                    let rough = self.at(x / long * 3.0, 3.3 * k as f32 + 50.0, 2);
                    vec2(x, base - (13.0 * self.at(x / long, 7.7 * k as f32, 1) + 2.0 * rough) * u)
                })
                .collect();
            let mut land = ridge.clone();
            land.extend(sharp(&[vec2(at.hi.x + 2.0, at.hi.y + 2.0), vec2(at.lo.x - 2.0, at.hi.y + 2.0)]));
            let body = self.tone(0.03 + 0.07 * near);
            self.pen.fill(std::slice::from_ref(&land), &body);
            let (high, low) = ridge.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
            let paint = self.tone(0.34 + 0.3 * near);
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
            let edge = self.tone(0.55 + 0.4 * near);
            self.pen.lines(&[ridge], w * 2.0, &edge);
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
        for (side, share) in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
            let less = if share == 1.0 { 1.0 } else { self.rng.within(0.42, 0.6) };
            let x =
                side * high * self.rng.within(0.85, 1.1) + if share == 1.0 { self.rng.about() * 2.0 * u } else { 0.0 };
            self.peak(vec2(x, at.top + high * (1.0 - less)), high * less, if share == 1.0 { 1.0 } else { 0.55 });
        }
        // Trees at its foot.
        let near = self.tone(0.5);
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
        let (rock, ink) = (self.shade(0.13 * strong), self.shade(0.82 * strong));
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
        // Not where the cloth turns to the side: it would not look round.
        let moon = vec2(self.rng.within(-9.0, 9.0) * u, at.top + r);
        let far = at.top + 2.0 * r + self.rng.within(1.0, 4.0) * u;
        let deep = at.hi.y - far;
        let rows = (deep / (0.95 * u)) as usize;
        let paint = self.accent(1.0);
        self.pen.fill(&[circle(moon, r)], &paint);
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
        let (a, b) = (self.tone(0.42), self.tone(0.62));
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
        let mut paint = |t: f32| {
            let c = mix(self.inks.cloth, self.inks.line, t);
            self.pen.fade(vec2(0.0, top), vec2(0.0, top + 34.0 * u), &[(0.0, c, 0.0), (1.0, c, 1.0)])
        };
        let (thin, bold) = (paint(0.5), paint(0.85));
        let levels = || (-12_i32..=12).filter(|l| (*l as f32).abs() < steps * 1.4);
        let find = |bold: bool| -> Vec<Vec<Vec2>> {
            let lines = levels().filter(|l| (l.rem_euclid(4) == 0) == bold).flat_map(|l| land.level(l as f32 + 0.013));
            // Specks say nothing.
            lines.filter(|l| l.len() > 14).collect()
        };
        self.pen.lines(&find(false), w, &thin);
        self.pen.lines(&find(true), w * 1.9, &bold);
        // Where the summits are.
        let mark = self.accent(1.0);
        for _ in 0..90 {
            let p = vec2(self.rng.within(at.lo.x, at.hi.x), self.rng.within(at.top + 6.0 * u, at.hi.y));
            let here = |d: Vec2| self.noise.at((p + d * u) / long, 2) * steps;
            if here(Vec2::ZERO) > steps * 0.62
                && [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].iter().all(|d| here(*d * 3.0) < here(Vec2::ZERO))
            {
                let r = 0.75 * u.max(0.6);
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
        let mut bands: [Vec<Vec<Vec2>>; 4] = Default::default();
        let tries = ((at.hi.x - at.lo.x) * (at.hi.y - at.lo.y) / (apart * apart) * 0.22) as usize;
        for n in 1..=tries as u32 {
            let from = vec2(self.rng.within(at.lo.x, at.hi.x), self.rng.within(at.lo.y, at.hi.y));
            let calm = self.at(from.x / (46.0 * u) + 3.0, from.y / (30.0 * u), 1) + (at.top - from.y) / (38.0 * u);
            if calm > 0.12 || which(from).is_none_or(|c| taken[c] != 0) {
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
                bands[band.min(3)].push(brush(&line, |t| (most * (t * (1.0 - t) * 4.0).powf(0.6)).max(self.wide)));
            }
        }
        for (band, t) in bands.iter().zip([0.16, 0.3, 0.48, 0.74]) {
            let paint = self.tone(t);
            self.pen.strokes(band, &paint);
        }
    }

    /// Tall grass at the hem, bent by one wind.
    pub fn reeds(&mut self, at: Place) {
        let (u, w) = (at.unit, self.wide);
        let lean = self.rng.sign() * self.rng.within(0.10, 0.34);
        let tall = (at.low - at.top) * 1.25;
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
            let paint = self.tone(0.2 + 0.55 * near);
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
        let pale = self.tone(0.86);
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
                if cloud { 0.0 } else { 0.83 - 0.95 * (seas + 0.1).max(0.0) - 0.4 * d.length().powi(6) }
            }));
        }
        self.pen.strokes(&lines, &pale);
        let ring = shut(&circle(at, r + pitch * 1.6));
        self.pen.lines(&[ring], w, &self.tone(0.5));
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
        self.pen.strokes(&clouds, &self.tone(0.5));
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
        let (bark, bloom) = (self.tone(0.5), size * 0.04);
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
                    let paint = self.accent(0.9);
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
            let paint = self.tone(0.6);
            self.pen.fill(&[petal], &paint);
        }
    }

    fn blossom(&mut self, at: Vec2, r: f32) {
        let turn = self.rng.part() * TAU;
        let (body, edge, heart) = (self.tone(0.78), self.tone(0.12), self.accent(1.0));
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
        self.pen.fill(&[circle(at, r * 0.14)], &heart);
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
        let edge = self.tone(0.82);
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
                let (deep, lit) = (self.shade(0.03), self.shade(0.2));
                let body = self.pen.glow(at, far, &[(0.3, deep, 1.0), (1.0, lit, 1.0)]);
                self.pen.fill(std::slice::from_ref(&petal), &body);
                petal.push(petal[0]);
                self.pen.lines(&[petal], self.wide, &edge);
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
                let paint = self.tone(0.5);
                self.pen.strokes(&creases, &paint);
            }
        }
        let paint = self.accent(1.0);
        let dots: Vec<_> = (0..14)
            .map(|i| {
                circle(at + polar(i as f32 * 2.4, r * 0.026 * (i as f32).sqrt()), (r * 0.011).max(self.wide * 0.6))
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
        let (body, line) = (self.tone(0.1), self.tone(0.56));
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
        let faint = self.tone(0.22);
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
            self.carp(at, turn, size * 1.05, bend, 0.0);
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
            (self.tone(lerp(0.72, 0.2, dark)), self.tone(lerp(0.06, 0.78, dark)), self.tone(lerp(0.34, 0.12, dark)));
        let rays = self.tone(lerp(0.72, 0.55, dark));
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
        let paint = self.accent(1.0);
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
        let (ink, dim) = (self.tone(0.8), self.tone(0.46));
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
                for (q, t) in [(1.0, 0.34), (0.9, 0.12), (0.72, 0.24), (0.66, 0.1), (0.42, 0.2), (0.36, 0.07)] {
                    let paint = self.tone(t);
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
                self.pen.lines(&hairs, w * 0.5, &dim);
                for q in [0.9, 0.69, 0.39] {
                    let line: Vec<Vec2> = along(-0.985, 0.985, 0.035).map(|a| spot(a, q)).collect();
                    self.pen.lines(&[line], w * 0.9, &dim);
                }
                let eye = spot(0.08, 0.56);
                let s = r * far * 0.105;
                for (k, paint) in
                    [(1.0, &ink), (0.8, &self.tone(0.08)), (0.5, &self.accent(1.0)), (0.2, &self.tone(0.05))]
                {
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
        let dark = self.tone(0.14);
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
        let (gap, body, ink, dim) = (hex(self.inks.cloth), self.tone(0.15), self.tone(0.76), self.tone(0.46));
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
            self.pen.lines(&[stretch(d, over, 1.0), stretch(d, over, -1.0)], w * 1.1, &ink);
            d = to;
        }
        let marks: Vec<_> = along(long * 0.12, long - wide * 2.6, wide * 1.25)
            .map(|d| sharp(&[place(d - wide * 0.34, 0.0), place(d, 0.5), place(d + wide * 0.34, 0.0), place(d, -0.5)]))
            .collect();
        let paint = self.accent(1.0);
        // Those that the snake itself lies on top of would shine through.
        let clear = |m: &Vec<Vec2>| {
            let c = (m[0] + m[4]) / 2.0;
            let mine = far.partition_point(|f| *f < long * 0.0)
                + line.iter().enumerate().min_by(|a, b| a.1.distance(c).total_cmp(&b.1.distance(c))).map_or(0, |m| m.0);
            line.iter().zip(&far).all(|(p, f)| *f < far[mine] + wide * 2.0 || p.distance(c) > wide * 1.1)
        };
        self.pen.fill(&marks.into_iter().filter(clear).collect::<Vec<_>>(), &paint);
        let eyes: Vec<_> = [-1.0, 1.0].map(|s| circle(place(long - wide * 0.85, s * 0.56), wide * 0.085)).into();
        self.pen.fill(&eyes, &ink);
        let (tip, a) = (line[line.len() - 1], way[way.len() - 1].to_angle());
        let mid = tip + polar(a, wide * 0.65);
        let tongue =
            [vec![tip, mid], vec![mid, mid + polar(a + 0.4, wide * 0.4)], vec![mid, mid + polar(a - 0.4, wide * 0.4)]];
        self.pen.lines(&tongue, w, &paint);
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
        let (pale, line, dark, ink) = (self.tone(0.76), self.tone(0.1), self.tone(0.3), self.tone(0.82));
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
                    &k.tone(0.56)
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
                    let paint = if near { k.tone(0.8) } else { k.tone(0.6) };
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
        let crown = self.accent(1.0);
        self.pen.fill(&[circle(spot(0.37, -0.098), span * 0.0125)], &crown);
        wing(self, true);
    }

    // --- Behind a subject, or around a scene -----------------------------------------------------

    /// A round or a tall window. What is drawn before [`Pen::free`] shows only through it.
    pub fn window(&mut self, at: Vec2, size: f32, round: bool) -> Place {
        let half = if round { Vec2::splat(size * 0.5) } else { vec2(size * 0.36, size * 0.56) };
        let shape = if round { circle(at, half.x) } else { block(at - half, at + half) };
        let edge = if round { circle(at, half.x + 0.5) } else { block(at - half - 0.5, at + half + 0.5) };
        let line = self.tone(0.4);
        self.pen.lines(&[shut(&edge)], self.wide, &line);
        self.pen.within(&[shape]);
        Place {
            lo: at - half,
            hi: at + half,
            top: at.y - half.y * lerp(0.0, 0.6, self.how.rise),
            low: at.y + half.y,
            unit: 0.42 * size / 40.0,
        }
    }

    /// A quiet disc or panel for a subject to stand out from.
    pub fn backing(&mut self, at: Vec2, size: f32, round: bool) {
        let half = if round { Vec2::splat(size * 0.36) } else { vec2(size * 0.27, size * 0.5) };
        let shape = if round { circle(at, half.x) } else { block(at - half, at + half) };
        let (a, b) = (self.shade(0.17), self.shade(0.05));
        let paint = self.pen.fade(at - vec2(0.0, half.y), at + vec2(0.0, half.y), &[(0.0, a, 1.0), (1.0, b, 1.0)]);
        self.pen.fill(&[shape], &paint);
        let lines: Vec<_> = along(-half.y, half.y, 0.8 + 0.5 * self.how.scale)
            .map(|y| {
                let x = if round { (half.x * half.x - y * y).max(0.0).sqrt() } else { half.x };
                vec![at + vec2(-x, y), at + vec2(x, y)]
            })
            .collect();
        let faint = self.tone(0.1);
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
        let paint = self.tone(0.62);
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
