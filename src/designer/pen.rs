//! Shapes by rule, written down as an SVG: sharp at any size, and open to change in any editor. Lengths are cm, y runs down.

use crate::print::hex;
use glam::{Vec2, vec2};
use rayon::prelude::*;
use std::fmt::Write;

/// Steps in a centimetre. The file holds whole numbers of these.
const UNIT: f32 = 500.0;
const NONE: u32 = u32::MAX;

/// Chance that comes out the same every time, on every computer.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to 1.
    pub fn part(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1_u32 << 24) as f32
    }

    pub fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.part()
    }

    /// Around 0, seldom beyond 2 either way.
    pub fn about(&mut self) -> f32 {
        (0..6).map(|_| self.part()).sum::<f32>() * 1.4 - 4.2
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn sign(&mut self) -> f32 {
        if self.part() < 0.5 { -1.0 } else { 1.0 }
    }
}

/// Smooth hills between about -1 and 1, one bump a unit.
pub struct Noise([Vec2; 256], [u8; 256]);

impl Noise {
    pub fn new(rng: &mut Rng) -> Self {
        let mut mixed: [u8; 256] = std::array::from_fn(|i| i as u8);
        for i in (1..256).rev() {
            mixed.swap(i, rng.below(i + 1));
        }
        Self(std::array::from_fn(|_| Vec2::from_angle(rng.part() * std::f32::consts::TAU)), mixed)
    }

    pub fn at(&self, p: Vec2, octaves: u32) -> f32 {
        let one = |p: Vec2| {
            let (cell, f) = (p.floor(), p - p.floor());
            let corner = |a: f32, b: f32| {
                let i = ((cell.x + a) as i32 & 255) as usize;
                let j = ((cell.y + b) as i32 & 255) as usize;
                self.0[self.1[(self.1[i] as usize + j) & 255] as usize].dot(f - vec2(a, b))
            };
            let s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
            let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
            mix(mix(corner(0.0, 0.0), corner(1.0, 0.0), s.x), mix(corner(0.0, 1.0), corner(1.0, 1.0), s.x), s.y) * 1.5
        };
        (0..octaves).map(|o| one(p * (1 << o) as f32 + o as f32 * vec2(17.3, 9.1)) / (1 << o) as f32).sum()
    }
}

pub fn polar(angle: f32, far: f32) -> Vec2 {
    Vec2::from_angle(angle) * far
}

pub fn circle(at: Vec2, r: f32) -> Vec<Vec2> {
    let n = (r * 10.0).clamp(10.0, 72.0) as usize;
    (0..n)
        .map(|i| {
            at + polar(i as f32 / n as f32 * std::f32::consts::TAU, r / (std::f32::consts::PI / n as f32).cos().sqrt())
        })
        .collect()
}

/// A corner that stays sharp: curves run to a point that is given twice.
pub fn sharp(points: &[Vec2]) -> Vec<Vec2> {
    points.iter().flat_map(|p| [*p, *p]).collect()
}

/// A smooth line through all the points.
pub fn through(points: &[Vec2]) -> Vec<Vec2> {
    const CUT: usize = 12;
    let n = points.len();
    let at = |i: isize| match i {
        -1 => points[0] * 2.0 - points[1],
        i if i as usize == n => points[n - 1] * 2.0 - points[n - 2],
        i => points[i as usize],
    };
    let mut out = vec![];
    for i in 0..n as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        out.extend((0..CUT).map(|k| k as f32 / CUT as f32).map(|t| {
            0.5 * (2.0 * b
                + (c - a) * t
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                + (3.0 * b - a - 3.0 * c + d) * t * t * t)
        }));
    }
    out.push(points[n - 1]);
    out
}

/// Which way a line runs at each of its points.
pub fn ways(line: &[Vec2]) -> Vec<Vec2> {
    let n = line.len();
    (0..n).map(|i| (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or(Vec2::X)).collect()
}

/// The outline of a stroke. `wide` says how wide it is, from 0 at its start to 1 at its end.
pub fn brush(line: &[Vec2], wide: impl Fn(f32) -> f32) -> Vec<Vec2> {
    let n = line.len() as f32 - 1.0;
    let side = |s: f32| {
        let (ways, wide) = (ways(line), &wide);
        line.iter().zip(ways).enumerate().map(move |(i, (p, w))| *p + w.perp() * s * wide(i as f32 / n) / 2.0)
    };
    side(1.0).chain(side(-1.0).collect::<Vec<_>>().into_iter().rev()).collect()
}

/// A field on a grid, to find lines in.
pub struct Grid {
    lo: Vec2,
    step: f32,
    w: usize,
    v: Vec<f32>,
}

impl Grid {
    pub fn new(lo: Vec2, hi: Vec2, step: f32, f: impl Fn(Vec2) -> f32 + Sync) -> Self {
        let size = ((hi - lo) / step).ceil() + 1.0;
        let w = size.x as usize;
        let at = |i: usize| f(lo + vec2((i % w) as f32, (i / w) as f32) * step);
        Self { lo, step, w, v: (0..w * size.y as usize).into_par_iter().map(at).collect() }
    }

    /// Shapes around everything above zero, closed along the rim.
    pub fn shapes(mut self) -> Vec<Vec<Vec2>> {
        let (w, h) = (self.w, self.v.len() / self.w);
        for i in 0..w * h {
            if i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1 {
                self.v[i] = self.v[i].min(-1e-3);
            }
        }
        self.level(0.0)
    }

    /// The lines along which the field is `level`.
    pub fn level(&self, level: f32) -> Vec<Vec<Vec2>> {
        let w = self.w;
        // The side from a point to the right of it is number 2i, and the one down from it 2i + 1.
        let mut next = vec![NONE; self.v.len() * 2];
        let mut led_to = vec![false; next.len()];
        let mut join = |a: usize, b: usize| {
            next[a] = b as u32;
            led_to[b] = true;
        };
        for i in (0..self.v.len() - w).filter(|i| i % w < w - 1) {
            let up = |j: usize| self.v[j] > level;
            let (top, right, low, left) = (2 * i, 2 * (i + 1) + 1, 2 * (i + w), 2 * i + 1);
            // What is above the level stays on the same hand all the way.
            match (up(i), up(i + 1), up(i + w + 1), up(i + w)) {
                (a, b, c, d) if a == b && b == c && c == d => {}
                (true, false, false, false) => join(left, top),
                (false, true, false, false) => join(top, right),
                (false, false, true, false) => join(right, low),
                (false, false, false, true) => join(low, left),
                (false, true, true, true) => join(top, left),
                (true, false, true, true) => join(right, top),
                (true, true, false, true) => join(low, right),
                (true, true, true, false) => join(left, low),
                (true, true, false, false) => join(left, right),
                (false, true, true, false) => join(top, low),
                (false, false, true, true) => join(right, left),
                (true, false, false, true) => join(low, top),
                (true, _, _, _) => {
                    join(left, top);
                    join(right, low);
                }
                _ => {
                    join(top, right);
                    join(low, left);
                }
            }
        }
        let point = |e: usize| {
            let (i, j) = (e / 2, if e.is_multiple_of(2) { e / 2 + 1 } else { e / 2 + w });
            let t = (level - self.v[i]) / (self.v[j] - self.v[i]);
            let at = |i: usize| vec2((i % w) as f32, (i / w) as f32);
            self.lo + at(i).lerp(at(j), t) * self.step
        };
        let mut out = vec![];
        let starts: Vec<usize> = (0..next.len()).filter(|e| next[*e] != NONE && !led_to[*e]).collect();
        for e in starts.into_iter().chain(0..next.len()) {
            let mut line = vec![];
            let mut now = e;
            while next[now] != NONE {
                line.push(point(now));
                now = std::mem::replace(&mut next[now], NONE) as usize;
            }
            if line.len() > 1 {
                line.push(point(now));
                out.push(line);
            }
        }
        out
    }
}

/// Whether a line ends where it began.
fn closed(line: &[Vec2]) -> bool {
    line.len() > 3 && line[0].distance_squared(line[line.len() - 1]) < 1e-6
}

/// A sheet being drawn on.
#[derive(Default)]
pub struct Pen {
    body: String,
    defs: String,
    names: usize,
    /// What has been drawn on so far, and what may be.
    drawn: Option<(Vec2, Vec2)>,
    limits: Vec<(Vec2, Vec2)>,
}

impl Pen {
    /// Nothing outside of this shows.
    pub fn new(lo: Vec2, hi: Vec2) -> Self {
        Self { limits: vec![(lo, hi)], ..Self::default() }
    }

    fn path(&mut self, lines: &[Vec<Vec2>], close: bool, spare: f32) -> String {
        let mut d = String::new();
        let (low, high) = *self.limits.last().expect("the sheet itself");
        for line in lines.iter().filter(|l| l.len() > 1) {
            let (lo, hi) = line.iter().fold((Vec2::MAX, Vec2::MIN), |a, p| (a.0.min(*p), a.1.max(*p)));
            let (lo, hi) = ((lo - spare).max(low), (hi + spare).min(high));
            if lo.cmple(hi).all() {
                let old = self.drawn.get_or_insert((lo, hi));
                *old = (old.0.min(lo), old.1.max(hi));
            }
            let whole = |p: Vec2| (p * UNIT).round().as_ivec2();
            let round = close || closed(line);
            let line = if closed(line) { &line[1..] } else { line };
            let n = line.len();
            // Each point pulls the curve towards it, and the curve passes half-way between them.
            let half = |i: usize| (line[i % n] + line[(i + 1) % n]) / 2.0;
            let mut at = whole(if round { half(n - 1) } else { line[0] });
            let _ = write!(d, "M{} {}q", at.x, at.y);
            let last = if round { n } else { n - 1 };
            for i in usize::from(!round)..last.max(usize::from(!round) + 1) {
                let to = whole(if !round && i + 2 >= n { line[n - 1] } else { half(i) });
                let by = whole(line[i.min(n - 1)]) - at;
                let step = to - at;
                let _ = write!(d, "{} {} {} {} ", by.x, by.y, step.x, step.y);
                at = to;
            }
            if round {
                d.push('z');
            }
        }
        d
    }

    /// Shapes filled with one paint. A shape inside another is a hole in it.
    pub fn fill(&mut self, shapes: &[Vec<Vec2>], paint: &str) {
        let d = self.path(shapes, true, 0.0);
        if !d.is_empty() {
            let _ = writeln!(self.body, r#"<path fill="{paint}" d="{d}"/>"#);
        }
    }

    /// Strokes that may lie over each other.
    pub fn strokes(&mut self, shapes: &[Vec<Vec2>], paint: &str) {
        let d = self.path(shapes, true, 0.0);
        if !d.is_empty() {
            let _ = writeln!(self.body, r#"<path fill="{paint}" fill-rule="nonzero" d="{d}"/>"#);
        }
    }

    pub fn lines(&mut self, lines: &[Vec<Vec2>], wide: f32, paint: &str) {
        let d = self.path(lines, false, wide / 2.0);
        if !d.is_empty() {
            let wide = (wide * UNIT).round();
            let _ = writeln!(self.body, r#"<path fill="none" stroke="{paint}" stroke-width="{wide}" d="{d}"/>"#);
        }
    }

    /// Round or square spots, all of one size. Written as the shortest of strokes, or there would be no end to the file.
    pub fn dots(&mut self, at: &[Vec2], size: f32, square: bool, paint: &str) {
        let (size, half) = ((size * UNIT).round() as i32, Vec2::splat(size / 2.0));
        let Some(first) = at.first() else { return };
        let old = self.drawn.get_or_insert((*first - half, *first + half));
        *old = at.iter().fold(*old, |a, p| (a.0.min(*p - half), a.1.max(*p + half)));
        let mut d = String::new();
        for p in at {
            let p = (*p * UNIT).round().as_ivec2();
            let _ =
                if square { write!(d, "M{} {}h{size}", p.x - size / 2, p.y) } else { write!(d, "M{} {}h1", p.x, p.y) };
        }
        let ends = if square { "butt" } else { "round" };
        let _ = writeln!(
            self.body,
            r#"<path fill="none" stroke="{paint}" stroke-width="{size}" stroke-linecap="{ends}" d="{d}"/>"#
        );
    }

    /// Only what falls inside the shapes is drawn, until [`Self::free`].
    pub fn within(&mut self, shapes: &[Vec<Vec2>]) {
        let all = || shapes.iter().flatten();
        let (lo, hi) = (all().fold(Vec2::MAX, |a, b| a.min(*b)), all().fold(Vec2::MIN, |a, b| a.max(*b)));
        let old = *self.limits.last().expect("the sheet itself");
        let (seen, d) = (self.drawn, self.path(shapes, true, 0.0));
        self.drawn = seen;
        self.limits.push((lo.max(old.0), hi.min(old.1)));
        self.names += 1;
        let _ = writeln!(self.defs, r#"<clipPath id="c{}"><path clip-rule="evenodd" d="{d}"/></clipPath>"#, self.names);
        let _ = writeln!(self.body, r##"<g clip-path="url(#c{})">"##, self.names);
    }

    pub fn free(&mut self) {
        self.limits.pop();
        self.body.push_str("</g>\n");
    }

    /// A paint that changes from one place to another. Each stop is how far along, the colour and how solid it is.
    pub fn fade(&mut self, from: Vec2, to: Vec2, stops: &[(f32, [u8; 3], f32)]) -> String {
        let (a, b) = (from * UNIT, to * UNIT);
        let place = format!(r#"linearGradient x1="{:.0}" y1="{:.0}" x2="{:.0}" y2="{:.0}""#, a.x, a.y, b.x, b.y);
        self.gradient(&place, "linearGradient", stops)
    }

    /// The same, from the middle of a circle to its edge.
    pub fn glow(&mut self, at: Vec2, r: f32, stops: &[(f32, [u8; 3], f32)]) -> String {
        let at = at * UNIT;
        let place = format!(r#"radialGradient cx="{:.0}" cy="{:.0}" r="{:.0}""#, at.x, at.y, r * UNIT);
        self.gradient(&place, "radialGradient", stops)
    }

    fn gradient(&mut self, place: &str, kind: &str, stops: &[(f32, [u8; 3], f32)]) -> String {
        self.names += 1;
        let _ = write!(self.defs, r#"<{place} id="g{}" gradientUnits="userSpaceOnUse">"#, self.names);
        for (at, colour, solid) in stops {
            let _ = write!(
                self.defs,
                r#"<stop offset="{at:.3}" stop-color="{}" stop-opacity="{solid:.3}"/>"#,
                hex(*colour)
            );
        }
        let _ = writeln!(self.defs, "</{kind}>");
        format!("url(#g{})", self.names)
    }

    /// The drawing, cut to what is on it, and where that lies. `turned` is what a mirror shows. `None` if it is empty.
    pub fn done(&self, turned: bool) -> Option<(String, Vec2, Vec2)> {
        let (lo, hi) = self.drawn?;
        let (from, size) = ((lo * UNIT).floor(), ((hi - lo) * UNIT).ceil() + 1.0);
        let left = if turned { -from.x - size.x } else { from.x };
        let flip = if turned { r#" transform="scale(-1 1)""# } else { "" };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}cm\" height=\"{:.2}cm\" viewBox=\"{left} {} {} {}\">\n<defs>\n{}</defs>\n\
             <g fill-rule=\"evenodd\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{flip}>\n{}</g>\n</svg>\n",
            size.x / UNIT,
            size.y / UNIT,
            from.y,
            size.x,
            size.y,
            self.defs,
            self.body
        );
        let lo = vec2(left, from.y) / UNIT;
        Some((svg, lo, lo + size / UNIT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_found_in_a_field_and_drawn_true_to_size() {
        let far = |p: Vec2| 2.0 - (p - vec2(3.0, 4.0)).length();
        let ring = Grid::new(Vec2::ZERO, vec2(8.0, 8.0), 0.3, far).shapes();
        assert!(ring.len() == 1 && closed(&ring[0]), "{ring:?}");
        assert!(ring[0].iter().all(|p| (p.distance(vec2(3.0, 4.0)) - 2.0).abs() < 0.02), "{ring:?}");
        // One that runs off the sheet is closed along its rim, or it could not be filled.
        assert!(closed(&Grid::new(Vec2::ZERO, vec2(3.0, 8.0), 0.3, far).shapes()[0]));

        let mut pen = Pen::new(Vec2::ZERO, vec2(20.0, 20.0));
        pen.fill(&ring, "#ff0000");
        for turned in [false, true] {
            let (svg, lo, hi) = pen.done(turned).unwrap();
            let middle = if turned { -3.0 } else { 3.0 };
            assert!(
                (lo.x + hi.x - 2.0 * middle).abs() < 0.01 && (hi - lo - 4.0).abs().max_element() < 0.05,
                "{lo} {hi}"
            );
            let img = crate::art::read_svg(svg.as_bytes(), None, 200).unwrap();
            let ink = img.pixels().map(|p| f32::from(p[3]) / 255.0).sum::<f32>() / 2500.0;
            assert!((ink - 4.0 * std::f32::consts::PI).abs() < 0.2, "{ink} cm²");
        }
    }

    #[test]
    fn dots_are_as_large_as_they_should_be() {
        for (square, area) in [(false, std::f32::consts::PI / 4.0), (true, 1.0)] {
            let mut pen = Pen::new(Vec2::ZERO, vec2(20.0, 20.0));
            pen.dots(&[vec2(2.0, 3.0), vec2(6.0, 3.0), vec2(6.0, 9.0)], 1.0, square, "#ff0000");
            let (svg, lo, hi) = pen.done(false).unwrap();
            assert!((lo - vec2(1.5, 2.5)).length() < 0.01 && (hi - vec2(6.5, 9.5)).length() < 0.01, "{lo} {hi}");
            let img = crate::art::read_svg(svg.as_bytes(), None, 250).unwrap();
            let ink = img.pixels().map(|p| f32::from(p[3]) / 255.0).sum::<f32>() / 2500.0;
            assert!((ink - 3.0 * area).abs() < 0.03, "{ink} cm²");
        }
    }

    #[test]
    fn clipped_shapes_do_not_make_the_drawing_larger() {
        let mut pen = Pen::new(Vec2::splat(-50.0), Vec2::splat(50.0));
        pen.within(&[circle(Vec2::ZERO, 5.0)]);
        pen.fill(&[sharp(&[vec2(-40.0, -40.0), vec2(40.0, -40.0), vec2(40.0, 40.0), vec2(-40.0, 40.0)])], "#000000");
        pen.free();
        let (_, lo, hi) = pen.done(false).unwrap();
        assert!((hi - lo - 10.0).abs().max_element() < 0.3, "{lo} {hi}");
    }
}
