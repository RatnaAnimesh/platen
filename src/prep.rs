//! Turning a picture into something a printer can actually lay down: opaque dots, spot inks,
//! and no ink where the garment's own colour will do.

use crate::art::{LINEAR, encode};
use glam::{Vec2, Vec3, vec3};
use image::RgbaImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// What to do with see-through pixels, which most processes cannot print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edges {
    #[default]
    Keep,
    /// Snap every pixel to solid or clear.
    Harden,
    /// Break fades into solid dots.
    Halftone,
}

/// Non-destructive preparation, stored with the placement and applied to preview and print alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prep {
    pub edges: Edges,
    /// Let the garment show through wherever the art is the garment's colour.
    pub knockout: bool,
    /// Spot inks: how many, or 0 for full colour.
    pub inks: u8,
    /// Mix neighbouring inks with dots so that gradients survive.
    pub blend: bool,
    /// Replacement colours by ink number.
    pub swaps: std::collections::BTreeMap<u8, [u8; 3]>,
}

impl Prep {
    pub fn is_plain(&self) -> bool {
        self.edges == Edges::Keep && !self.knockout && self.inks == 0
    }
}

/// Halftone ruling. 45 lines an inch is what a 230-mesh screen or a DTF film holds comfortably.
pub const LPI: f32 = 45.0;

/// Perceptual colour: distances here match how different two colours look.
pub fn oklab(rgb: [u8; 3]) -> Vec3 {
    let [r, g, b] = rgb.map(|v| LINEAR[v as usize]);
    let l = (0.412_221_47 * r + 0.536_332_5 * g + 0.051_446_0 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_397 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    vec3(
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_8 * m - 0.808_675_8 * s,
    )
}

/// Too close to the garment's colour to be told from it.
fn like_cloth(c: [u8; 3], fabric: [u8; 3]) -> bool {
    oklab(c).distance(oklab(fabric)) < 0.05
}

/// The colours in a picture by how much of it they cover.
#[derive(Clone, Debug, Default)]
pub struct Histogram {
    /// (average colour, its Oklab value, share of the visible area)
    pub bins: Vec<([u8; 3], Vec3, f32)>,
}

impl Histogram {
    pub fn new(img: &RgbaImage) -> Self {
        let empty = || vec![[0.0_f64; 4]; 4096];
        let sums = img
            .as_raw()
            .par_chunks(1 << 16)
            .fold(empty, |mut s, chunk| {
                for p in chunk.chunks_exact(4).filter(|p| p[3] > 8) {
                    let a = f64::from(p[3]);
                    let b = &mut s[(p[0] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[2] as usize >> 4];
                    for i in 0..3 {
                        b[i] += f64::from(p[i]) * a;
                    }
                    b[3] += a;
                }
                s
            })
            .reduce(empty, |mut a, b| {
                a.iter_mut().zip(b).for_each(|(a, b)| (0..4).for_each(|i| a[i] += b[i]));
                a
            });
        let total: f64 = sums.iter().map(|s| s[3]).sum();
        let bins = sums
            .iter()
            .filter(|s| s[3] > 0.0)
            .map(|s| {
                let rgb = [0, 1, 2].map(|i| (s[i] / s[3]).round() as u8);
                (rgb, oklab(rgb), (s[3] / total) as f32)
            })
            .collect();
        Self { bins }
    }

    /// Share of the design that can be told apart from this fabric.
    pub fn shows_on(&self, fabric: [u8; 3]) -> f32 {
        let f = oklab(fabric);
        self.bins.iter().map(|(_, lab, w)| w * ((lab.distance(f) - 0.05) / 0.09).clamp(0.0, 1.0)).sum()
    }

    /// The `n` inks that reproduce this picture best, most-used first.
    pub fn palette(&self, n: usize) -> Vec<[u8; 3]> {
        let Some(first) = self.bins.iter().max_by(|a, b| a.2.total_cmp(&b.2)) else {
            return vec![];
        };
        let mut centres = vec![first.1];
        while centres.len() < n {
            let gap = |lab: Vec3| centres.iter().map(|c| c.distance_squared(lab)).fold(f32::MAX, f32::min);
            let next = self.bins.iter().max_by(|a, b| (gap(a.1) * a.2.sqrt()).total_cmp(&(gap(b.1) * b.2.sqrt())));
            match next {
                Some(b) if gap(b.1) > 0.002 => centres.push(b.1),
                _ => break,
            }
        }
        let nearest = |centres: &[Vec3], lab: Vec3| {
            (0..centres.len())
                .min_by(|&a, &b| centres[a].distance_squared(lab).total_cmp(&centres[b].distance_squared(lab)))
                .unwrap()
        };
        for _ in 0..12 {
            let mut sums = vec![(Vec3::ZERO, 0.0); centres.len()];
            for (_, lab, w) in &self.bins {
                let s = &mut sums[nearest(&centres, *lab)];
                *s = (s.0 + *lab * *w, s.1 + w);
            }
            for (c, s) in centres.iter_mut().zip(sums) {
                if s.1 > 0.0 {
                    *c = s.0 / s.1;
                }
            }
        }
        // Use a colour the designer actually picked, not an average of it and its soft edges.
        let mut inks: Vec<([u8; 3], f32)> = (0..centres.len())
            .filter_map(|i| {
                let members = || self.bins.iter().filter(|b| nearest(&centres, b.1) == i);
                let top = members().max_by(|a, b| a.2.total_cmp(&b.2))?;
                Some((top.0, members().map(|b| b.2).sum()))
            })
            .collect();
        inks.sort_by(|a, b| b.1.total_cmp(&a.1));
        inks.into_iter().map(|i| i.0).collect()
    }

    /// Fewest inks that keep the design looking right.
    pub fn inks_needed(&self, most: usize) -> usize {
        (1..most)
            .find(|&n| {
                let inks: Vec<Vec3> = self.palette(n).into_iter().map(oklab).collect();
                let off = |lab: Vec3| inks.iter().map(|i| i.distance(lab)).fold(f32::MAX, f32::min);
                let close: f32 = self.bins.iter().filter(|(_, lab, _)| off(*lab) < 0.07).map(|b| b.2).sum();
                // A small patch of a very different colour is usually the point of the design.
                close > 0.965 && self.bins.iter().all(|(_, lab, w)| *w < 0.004 || off(*lab) < 0.12)
            })
            .unwrap_or(most)
    }
}

/// A round-dot halftone screen. A dot a fraction of a pixel out of step with the grid is now and then a
/// pixel larger, and from afar that beat shows as plaid. So the screen is turned and stretched until its
/// dots are whole pixels apart: rational screening. Small dots have few sizes, which would turn a fade into
/// rings, so dots grow a pixel at a time in turns, sixteen taking part.
struct Screen {
    /// The pattern repeats every `cols` pixels across, and every `rows` down with a `slip` to the right.
    rows: usize,
    cols: usize,
    slip: usize,
    /// For each pixel of sixteen dots, the tint above which it prints. Ranked, so that a 30% tint covers 30%.
    threshold: Vec<f32>,
}

impl Screen {
    fn new(px_per_cm: f32, degrees: f32) -> Self {
        // Scattered, so that the dots that are a pixel ahead are never neighbours.
        const TURN: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        // Never finer than 3 pixels a dot, or a low-resolution preview turns to noise.
        let pitch = (px_per_cm * 2.54 / LPI).clamp(3.0, 100.0);
        let step = Vec2::from_angle(degrees.to_radians()) * pitch;
        let (a, b) = (step.x.round() as usize, step.y.round() as usize);
        let n = a * a + b * b;
        // Place along the screen's two directions, in n-ths of a dot, over four dots each way.
        let place = |x: usize, y: usize| ((x * a + y * b) % (4 * n), (y * a + x * (4 * n - b)) % (4 * n));
        let rows = 4 * (1..=a.max(b)).rev().find(|d| a % d == 0 && b % d == 0).expect("1 divides both");
        let cols = 16 * n / rows;
        let slip = (0..cols).find(|x| place(*x, rows) == (0, 0)).expect("the dots form a lattice");
        let wave = |t: usize| (t as f32 / n as f32 * std::f32::consts::TAU).cos();
        let dot = |t: usize| (t + n / 2) / n % 4;
        let mut order: Vec<usize> = (0..16 * n).collect();
        order.sort_by_cached_key(|i| {
            let (u, v) = place(i % cols, i / cols);
            let spot = -((wave(u % n) + wave(v % n)) * 1e6) as i64;
            (spot, u % n, v % n, TURN[dot(u)][dot(v)])
        });
        let mut threshold = vec![0.0; 16 * n];
        for (rank, i) in order.into_iter().enumerate() {
            threshold[i] = (rank as f32 + 0.5) / (16 * n) as f32;
        }
        Self { rows, cols, slip, threshold }
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        let back = (y / self.rows) * (self.cols - self.slip);
        self.threshold[y % self.rows * self.cols + (x + back) % self.cols]
    }
}

/// Nearest ink, second ink, and the share of the second, for every coarse colour.
fn mixing_table(inks: &[[u8; 3]]) -> Vec<(u8, u8, f32)> {
    let light = |c: [u8; 3]| Vec3::from(c.map(|v| LINEAR[v as usize]));
    (0..32 * 32 * 32_usize)
        .into_par_iter()
        .map(|i| {
            let c = [i >> 10, i >> 5 & 31, i & 31].map(|v| (v * 255 / 31) as u8);
            let lab = oklab(c);
            let off = |j: usize| oklab(inks[j]).distance_squared(lab);
            let best = (0..inks.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap();
            let mut pick = (best as u8, best as u8, 0.0, off(best));
            for j in (0..inks.len()).filter(|&j| j != best) {
                // Dots of two inks mix as light does; judge the mix by eye, in Oklab.
                let (a, b) = (light(inks[best]), light(inks[j]));
                let t = ((light(c) - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 0.5);
                let mix = oklab(a.lerp(b, t).to_array().map(encode)).distance_squared(lab);
                if mix < pick.3 * 0.7 {
                    pick = (best as u8, j as u8, t, mix);
                }
            }
            (pick.0, pick.1, pick.2)
        })
        .collect()
}

/// Which ink prints at each pixel; 255 is bare cloth.
pub struct Separation {
    pub inks: Vec<[u8; 3]>,
    pub map: Vec<u8>,
}

pub fn separate(img: &RgbaImage, inks: Vec<[u8; 3]>, blend: bool, px_per_cm: f32) -> Separation {
    let table = mixing_table(&inks);
    let screen = Screen::new(px_per_cm, 22.5);
    let w = img.width() as usize;
    let mut map = vec![255_u8; w * img.height() as usize];
    map.par_chunks_exact_mut(w).zip(img.as_raw().par_chunks_exact(w * 4)).enumerate().for_each(|(y, (out, row))| {
        for (x, (o, p)) in out.iter_mut().zip(row.chunks_exact(4)).enumerate() {
            if p[3] < 128 {
                continue;
            }
            let (a, b, t) = table[(p[0] as usize >> 3) << 10 | (p[1] as usize >> 3) << 5 | p[2] as usize >> 3];
            let second = blend && t > 0.06 && t > screen.at(x, y);
            *o = if second { b } else { a };
        }
    });
    if !blend && inks.len() > 2 {
        map = unblended(img, &inks, &map);
    }
    Separation { inks, map }
}

/// A soft edge between two inks runs through colours that can be nearest to a third, and would print as a hairline of
/// it. Pixels that are more of a mix of the inks on either side than they are their own ink go to the closer of the two.
fn unblended(img: &RgbaImage, inks: &[[u8; 3]], map: &[u8]) -> Vec<u8> {
    let (w, h) = (img.width() as i64, i64::from(img.height()));
    let inks: Vec<Vec3> = inks.iter().map(|c| Vec3::from(c.map(f32::from))).collect();
    let mut out = map.to_vec();
    out.par_iter_mut().zip(img.as_raw().par_chunks_exact(4)).enumerate().with_min_len(4096).for_each(|(i, (o, p))| {
        let own = *o;
        if own == 255 {
            return;
        }
        let c = Vec3::new(f32::from(p[0]), f32::from(p[1]), f32::from(p[2]));
        let off = c.distance(inks[own as usize]);
        if off < 8.0 {
            return;
        }
        let (x, y) = (i as i64 % w, i as i64 / w);
        let at = |x: i64, y: i64| {
            if x < 0 || y < 0 || x >= w || y >= h { 255 } else { map[(y * w + x) as usize] }
        };
        for (n, (dx, dy)) in (1..4).flat_map(|n| [(1, 0), (0, 1), (1, 1), (1, -1)].map(|d| (n, d))) {
            let (a, b) = (at(x - dx * n, y - dy * n), at(x + dx * n, y + dy * n));
            if a == b || [a, b].iter().any(|k| *k == own || *k == 255) {
                continue;
            }
            let (from, way) = (inks[a as usize], inks[b as usize] - inks[a as usize]);
            let t = ((c - from).dot(way) / way.length_squared()).clamp(0.0, 1.0);
            if c.distance(from + way * t) < off {
                *o = if t < 0.5 { a } else { b };
                return;
            }
        }
    });
    out
}

/// Apply a placement's preparation. `px_per_cm` is the picture's printed resolution.
pub fn apply(mut out: RgbaImage, prep: &Prep, palette: &[[u8; 3]], fabric: [u8; 3], px_per_cm: f32) -> RgbaImage {
    let w = out.width() as usize;
    // Spot inks are opaque, so a separated design has no soft edges left either way.
    let edges = if prep.inks > 0 && prep.edges == Edges::Keep { Edges::Harden } else { prep.edges };
    if prep.knockout && prep.inks == 0 {
        // Ink that has to be solid cannot be thinned to let some cloth through: it is there or it is not.
        let solid = edges == Edges::Harden;
        let k = fabric.map(|v| LINEAR[v as usize]);
        out.par_chunks_mut(4096).for_each(|chunk| {
            for p in chunk.chunks_exact_mut(4).filter(|p| p[3] > 0) {
                if solid {
                    p[3] = if like_cloth([p[0], p[1], p[2]], fabric) { 0 } else { p[3] };
                    continue;
                }
                let c = [0, 1, 2].map(|i| LINEAR[p[i] as usize]);
                // The least ink that, over this cloth, still gives this colour.
                let need = (0..3).fold(0.0_f32, |a, i| {
                    let room = if c[i] > k[i] { 1.0 - k[i] } else { k[i] };
                    a.max(((c[i] - k[i]).abs() / room.max(1e-4)).min(1.0))
                });
                if need < 0.012 {
                    p[3] = 0;
                    continue;
                }
                for i in 0..3 {
                    p[i] = encode(k[i] + (c[i] - k[i]) / need);
                }
                p[3] = (f32::from(p[3]) * need).round() as u8;
            }
        });
    }
    if edges != Edges::Keep {
        let screen = Screen::new(px_per_cm, 45.0);
        let src: Vec<u8> = out.par_chunks_exact(4).map(|p| p[3]).collect();
        let h = i64::from(out.height());
        let alpha = |x: i64, y: i64| {
            if x < 0 || y < 0 || x >= w as i64 || y >= h { 0 } else { src[y as usize * w + x as usize] }
        };
        out.par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| {
            for (x, p) in row.chunks_exact_mut(4).enumerate().filter(|(_, p)| p[3] > 0 && p[3] < 255) {
                let (xi, yi) = (x as i64, y as i64);
                let around = [(-1, 0), (1, 0), (0, -1), (0, 1), (-2, 0), (2, 0), (0, -2), (0, 2)]
                    .map(|(dx, dy)| alpha(xi + dx, yi + dy));
                // A smoothed outline is not a fade: it should stay a clean edge, not grow dots.
                let outline = around.iter().any(|a| *a > 250) && around.iter().any(|a| *a < 5);
                let cut = if edges == Edges::Harden || outline { 0.5 } else { screen.at(x, y) };
                p[3] = if f32::from(p[3]) / 255.0 > cut { 255 } else { 0 };
            }
        });
    }
    if prep.inks > 0 && !palette.is_empty() {
        let bare = |c: [u8; 3]| prep.knockout && like_cloth(c, fabric);
        let mut inks = palette.to_vec();
        // The garment is one more ink, and a free one.
        if prep.knockout && !inks.iter().any(|c| bare(*c)) {
            inks.push(fabric);
        }
        let shown: Vec<Option<[u8; 3]>> = palette
            .iter()
            .enumerate()
            .map(|(i, c)| Some(*prep.swaps.get(&(i as u8)).unwrap_or(c)).filter(|c| !bare(*c)))
            .collect();
        let s = separate(&out, inks, prep.blend, px_per_cm);
        for (p, ink) in out.chunks_exact_mut(4).zip(&s.map) {
            match shown.get(*ink as usize) {
                Some(Some(c)) => p.copy_from_slice(&[c[0], c[1], c[2], 255]),
                _ => p.copy_from_slice(&[0; 4]),
            }
        }
    }
    out
}

/// Exact distance in pixels from every pixel to the nearest one where `inside` is true.
pub fn distance_to(inside: &[bool], w: usize) -> Vec<f32> {
    // Felzenszwalb and Huttenlocher: lower envelope of parabolas, columns then rows.
    fn pass(f: &[f32], out: &mut [f32]) {
        let n = f.len();
        let (mut v, mut z) = (vec![0_usize; n], vec![0.0_f32; n + 1]);
        let mut k = 0;
        (z[0], z[1]) = (f32::NEG_INFINITY, f32::INFINITY);
        for q in 1..n {
            let cross = |p: usize| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
            let mut s = cross(v[k]);
            while s <= z[k] {
                k -= 1;
                s = cross(v[k]);
            }
            k += 1;
            v[k] = q;
            (z[k], z[k + 1]) = (s, f32::INFINITY);
        }
        k = 0;
        for (q, o) in out.iter_mut().enumerate() {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            *o = (q as f32 - v[k] as f32).powi(2) + f[v[k]];
        }
    }
    let h = inside.len() / w;
    let far = 1e10;
    let mut cols = vec![0.0_f32; w * h];
    cols.par_chunks_exact_mut(h).enumerate().for_each(|(x, col)| {
        let f: Vec<f32> = (0..h).map(|y| if inside[y * w + x] { 0.0 } else { far }).collect();
        pass(&f, col);
    });
    let mut out = vec![0.0_f32; w * h];
    // Sixteen rows at a time, so that each column's cache line is fetched once.
    const N: usize = 16;
    out.par_chunks_mut(w * N).enumerate().for_each(|(i, rows)| {
        let mut f = vec![0.0_f32; rows.len()];
        for (x, col) in cols.chunks_exact(h).enumerate() {
            for (j, v) in col[i * N..].iter().take(rows.len() / w).enumerate() {
                f[j * w + x] = *v;
            }
        }
        for (f, row) in f.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
            pass(f, row);
            row.iter_mut().for_each(|v| *v = v.sqrt());
        }
    });
    out
}

/// Spread a mask by `r` pixels in every direction.
pub fn grow(mask: &[bool], w: usize, r: f32) -> Vec<bool> {
    let h = mask.len() / w;
    // Pixels to the nearest set one in the same row; then each row looks a few rows up and down.
    let mut near = vec![u16::MAX; mask.len()];
    near.par_chunks_exact_mut(w).zip(mask.par_chunks_exact(w)).for_each(|(n, m)| {
        let mut run = u16::MAX;
        for x in 0..w {
            run = if m[x] { 0 } else { run.saturating_add(1) };
            n[x] = run;
        }
        run = u16::MAX;
        for x in (0..w).rev() {
            run = if m[x] { 0 } else { run.saturating_add(1) };
            n[x] = n[x].min(run);
        }
    });
    let reach = r.floor() as usize;
    let mut out = vec![false; mask.len()];
    out.par_chunks_exact_mut(w).enumerate().for_each(|(y, row)| {
        for j in y.saturating_sub(reach)..(y + reach + 1).min(h) {
            let half = (r * r - (j as f32 - y as f32).powi(2)).max(0.0).sqrt() as u16;
            for (o, n) in row.iter_mut().zip(&near[j * w..]) {
                *o |= *n <= half;
            }
        }
    });
    out
}

/// The white border of a die-cut sticker, as a mask over a square sheet.
pub fn die_cut(sheet: &RgbaImage, border_px: f32) -> RgbaImage {
    // Out past the border and back in again, so the knife never follows a narrow notch.
    let notch = border_px * 4.0;
    // Room to go out past the sheet itself, or its edge would count as more sticker.
    let pad = (border_px + notch).ceil() as usize + 2;
    let side = sheet.width() as usize;
    let (w, h) = (side + pad * 2, sheet.height() as usize + pad * 2);
    let mut ink = vec![false; w * h];
    for (x, y, p) in sheet.enumerate_pixels() {
        ink[(y as usize + pad) * w + x as usize + pad] = p[3] > 100;
    }
    let any = ink.iter().any(|i| *i);
    let outside: Vec<bool> = distance_to(&ink, w).iter().map(|d| !any || *d >= border_px + notch).collect();
    let back = distance_to(&outside, w);
    RgbaImage::from_fn(sheet.width(), sheet.height(), |x, y| {
        let d = back[(y as usize + pad) * w + x as usize + pad];
        image::Rgba([encode(((d - notch + 1.0) / 2.0).clamp(0.0, 1.0)), 0, 0, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soft_edge_between_two_inks_is_no_third() {
        let [yellow, navy, teal] = [[0xF2, 0xB4, 0x41], [0x17, 0x31, 0x3E], [0x1F, 0x6F, 0x78]];
        let mix = |t: f32| [0, 1, 2].map(|i| (f32::from(yellow[i]) * (1.0 - t) + f32::from(navy[i]) * t) as u8);
        // Yellow fades to navy over three pixels; lower down a line of teal, two wide, runs between them.
        let img = RgbaImage::from_fn(60, 40, |x, y| {
            let [r, g, b] = match x {
                0..30 => yellow,
                30..32 if y >= 20 => teal,
                30..33 if y < 20 => mix((x - 29) as f32 / 4.0),
                _ => navy,
            };
            Rgba([r, g, b, 255])
        });
        let s = separate(&img, vec![yellow, navy, teal], false, 100.0);
        let row = |y: usize| &s.map[y * 60..][..60];
        assert!(row(10).iter().all(|i| *i != 2), "{:?}", &row(10)[27..36]);
        assert!(row(30)[30..32].iter().all(|i| *i == 2), "a drawn line stays: {:?}", &row(30)[27..36]);
        assert_eq!((row(10)[29], row(10)[33]), (0, 1));
    }

    #[test]
    fn a_flat_tint_prints_flat() {
        // Seen from afar, meaning averaged over a few dots, no part is darker than another.
        for px_per_cm in [40.0, 79.0, 114.0, 118.11, 133.7] {
            for (degrees, tint) in [(45.0, 0.9), (45.0, 0.3), (22.5, 0.5)] {
                let (w, block) = (600, 60);
                let screen = Screen::new(px_per_cm, degrees);
                let on = |x, y| screen.at(x, y) < tint;
                let shares: Vec<f32> = (0..(w / block) * (w / block))
                    .map(|i| {
                        let (bx, by) = (i % (w / block) * block, i / (w / block) * block);
                        let n = (0..block * block).filter(|j| on(bx + j % block, by + j / block)).count();
                        n as f32 / (block * block) as f32
                    })
                    .collect();
                let (lo, hi) = shares.iter().fold((1.0_f32, 0.0_f32), |(l, h), s| (l.min(*s), h.max(*s)));
                assert!(hi - lo < 0.03, "{px_per_cm} px/cm, {degrees}°: {lo} to {hi}");
                assert!((lo + hi - 2.0 * tint).abs() < 0.03, "{px_per_cm} px/cm: {lo} to {hi} for {tint}");
            }
        }
    }
    use image::Rgba;

    #[test]
    fn a_small_accent_gets_its_own_ink_but_blends_do_not() {
        let img = RgbaImage::from_fn(100, 100, |x, y| match (x, y) {
            (40..50, 40..50) => Rgba([250, 245, 230, 255]), // 1%: snow on the peaks
            (0..30, 50) => Rgba([160, 105, 60, 255]),       // a smoothed edge
            (_, 0..50) => Rgba([240, 180, 60, 255]),
            _ => Rgba([30, 110, 120, 255]),
        });
        assert_eq!(Histogram::new(&img).inks_needed(8), 3);
    }

    #[test]
    fn growing_matches_the_exact_distance() {
        let w = 41;
        let mask: Vec<bool> = (0..w * 37).map(|i| i % 97 == 5 || i == 700).collect();
        for r in [1.0, 2.5, 4.0] {
            let exact: Vec<bool> = distance_to(&mask, w).iter().map(|d| *d <= r + 1e-4).collect();
            assert_eq!(grow(&mask, w, r), exact, "{r}");
        }
    }

    fn over(p: Rgba<u8>, fabric: [u8; 3]) -> [f32; 3] {
        let a = f32::from(p[3]) / 255.0;
        [0, 1, 2].map(|i| LINEAR[p[i] as usize] * a + LINEAR[fabric[i] as usize] * (1.0 - a))
    }

    #[test]
    fn knockout_uses_less_ink_but_looks_the_same_on_the_cloth() {
        let black = [26, 26, 28];
        let prep = Prep { knockout: true, ..Default::default() };
        for c in [[26, 26, 28], [200, 30, 40], [90, 90, 90], [255, 255, 255], [10, 60, 200]] {
            let img = RgbaImage::from_pixel(1, 1, Rgba([c[0], c[1], c[2], 255]));
            let out = *apply(img.clone(), &prep, &[], black, 118.0).get_pixel(0, 0);
            let (seen, want) = (over(out, black), over(*img.get_pixel(0, 0), black));
            for i in 0..3 {
                assert!((seen[i] - want[i]).abs() < 0.03, "{c:?} became {out:?}");
            }
        }
        let img = RgbaImage::from_pixel(1, 1, Rgba([26, 26, 28, 255]));
        assert_eq!(apply(img.clone(), &prep, &[], black, 118.0).get_pixel(0, 0)[3], 0, "black on black needs no ink");
    }

    #[test]
    fn letting_the_garment_through_keeps_every_other_colour() {
        // A design with colours close to the shirt's in brightness, the way art for dark shirts often is.
        let colours = [[30, 110, 120], [120, 20, 40], [90, 90, 90], [240, 180, 60], [26, 26, 28]];
        let img = RgbaImage::from_fn(100, 20, |x, _| {
            let c = colours[x as usize / 20];
            Rgba([c[0], c[1], c[2], 255])
        });
        let h = Histogram::new(&img);
        for (inks, edges) in [(5, Edges::Keep), (5, Edges::Halftone), (0, Edges::Harden)] {
            let prep = Prep { knockout: true, inks, edges, ..Default::default() };
            let out = apply(img.clone(), &prep, &h.palette(inks as usize), [26, 26, 28], 118.0);
            for (n, c) in colours.iter().enumerate() {
                let got = out.get_pixel(n as u32 * 20 + 10, 10).0;
                let kept = got == [c[0], c[1], c[2], 255];
                assert!(if n == 4 { got[3] == 0 } else { kept }, "{c:?} with {inks} inks, {edges:?}: {got:?}");
            }
        }
        // An ink that was the shirt's colour prints once it is swapped for another.
        let inks = h.palette(5);
        let black = inks.iter().position(|c| *c == [26, 26, 28]).unwrap() as u8;
        let prep = Prep { knockout: true, inks: 5, swaps: [(black, [212, 175, 55])].into(), ..Default::default() };
        assert_eq!(apply(img, &prep, &inks, [26, 26, 28], 118.0).get_pixel(90, 10).0, [212, 175, 55, 255]);
    }

    #[test]
    fn a_fade_into_the_garment_is_dots_on_bare_cloth() {
        // Half way from teal to the shirt, printed with teal alone.
        let half = [0, 1, 2].map(|i| encode((LINEAR[[30, 110, 120][i]] + LINEAR[[26, 26, 28][i]]) / 2.0));
        let img = RgbaImage::from_pixel(200, 200, Rgba([half[0], half[1], half[2], 255]));
        let prep = Prep { knockout: true, inks: 1, blend: true, ..Default::default() };
        let out = apply(img, &prep, &[[30, 110, 120]], [26, 26, 28], 118.0);
        let ink = out.pixels().filter(|p| p[3] == 255).count() as f32 / 40_000.0;
        assert!((ink - 0.5).abs() < 0.08, "{ink}");
        assert!(out.pixels().all(|p| p[3] == 0 || p.0 == [30, 110, 120, 255]));
    }

    #[test]
    fn halftones_are_solid_dots_with_the_right_coverage() {
        let prep = Prep { edges: Edges::Halftone, ..Default::default() };
        for alpha in [40_u8, 77, 128, 200] {
            let img = RgbaImage::from_pixel(400, 400, Rgba([255, 0, 0, alpha]));
            let out = apply(img.clone(), &prep, &[], [0; 3], 118.0);
            assert!(out.pixels().all(|p| p[3] == 0 || p[3] == 255));
            let ink = out.pixels().filter(|p| p[3] == 255).count() as f32 / 160_000.0;
            assert!((ink - f32::from(alpha) / 255.0).abs() < 0.03, "alpha {alpha} covers {ink}");
        }
    }

    #[test]
    fn smooth_outlines_do_not_grow_dots() {
        let img = RgbaImage::from_fn(60, 60, |x, _| {
            Rgba([
                0,
                0,
                0,
                if x < 30 {
                    255
                } else if x == 30 {
                    120
                } else {
                    0
                },
            ])
        });
        let out = apply(img.clone(), &Prep { edges: Edges::Halftone, ..Default::default() }, &[], [255; 3], 118.0);
        let column: Vec<u8> = (0..60).map(|y| out.get_pixel(30, y)[3]).collect();
        assert!(column.iter().all(|a| *a == column[0]));
    }

    fn flag() -> RgbaImage {
        RgbaImage::from_fn(90, 60, |x, _| {
            Rgba(match x / 30 {
                0 => [200, 30, 40, 255],
                1 => [250, 250, 245, 255],
                _ => [20, 40, 120, 255],
            })
        })
    }

    #[test]
    fn spot_inks_are_the_colours_in_the_art() {
        let h = Histogram::new(&flag());
        assert_eq!(h.inks_needed(8), 3);
        let mut inks = h.palette(3);
        inks.sort_unstable();
        assert_eq!(inks, [[20, 40, 120], [200, 30, 40], [250, 250, 245]]);
        // Asking for more inks than there are colours does not invent any.
        assert_eq!(h.palette(8).len(), 3);
        assert!(Histogram::default().palette(4).is_empty());
    }

    #[test]
    fn swapping_an_ink_recolours_only_that_ink() {
        let img = flag();
        let inks = Histogram::new(&img).palette(3);
        let red = inks.iter().position(|c| c[0] == 200).unwrap() as u8;
        let prep = Prep { inks: 3, swaps: [(red, [0, 255, 0])].into(), ..Default::default() };
        let out = apply(img.clone(), &prep, &inks, [0; 3], 118.0);
        assert_eq!(out.get_pixel(5, 5).0, [0, 255, 0, 255]);
        assert_eq!(out.get_pixel(80, 5).0, [20, 40, 120, 255]);
    }

    #[test]
    fn a_design_the_colour_of_the_shirt_does_not_show() {
        let h = Histogram::new(&RgbaImage::from_pixel(4, 4, Rgba([20, 20, 22, 255])));
        assert!(h.shows_on([26, 26, 28]) < 0.05);
        assert!(h.shows_on([246, 246, 243]) > 0.95);
    }

    #[test]
    fn distances_are_exact() {
        let mut inside = vec![false; 20 * 10];
        inside[3 * 20 + 4] = true;
        let d = distance_to(&inside, 20);
        assert_eq!(d[3 * 20 + 4], 0.0);
        assert_eq!(d[3 * 20 + 9], 5.0);
        assert!((d[6 * 20 + 8] - 5.0).abs() < 1e-4);
    }

    #[test]
    fn a_sticker_has_a_border_all_round() {
        let img = RgbaImage::from_fn(100, 100, |x, y| {
            Rgba(if (40..60).contains(&x) && (40..60).contains(&y) { [1, 1, 1, 255] } else { [0; 4] })
        });
        let cut = die_cut(&img, 8.0);
        assert_eq!(cut.get_pixel(50, 50)[0], 255);
        assert!(cut.get_pixel(50, 34)[0] > 200 && cut.get_pixel(50, 28)[0] < 60);
        assert!(die_cut(&RgbaImage::new(20, 20), 3.0).pixels().all(|p| p[0] == 0));
    }
}
