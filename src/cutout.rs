//! Taking the plain background off a picture, so that a logo does not print as a box.

use crate::art::{LINEAR, encode};
use crate::prep::{distance_to, oklab};
use glam::{Vec3, vec3};
use image::RgbaImage;
use rayon::prelude::*;

/// How far a colour may be from the background's and still be background: enough for the noise in a JPEG.
const NEAR: f32 = 0.055;
/// How many pixels a smoothed outline mixes with the background.
const EDGE: f32 = 2.5;
/// A patch of the background's colour inside a drawing has to be this many pixels to be a hole.
const HOLE: usize = 48;

/// The colour all round the edge of a picture, if nearly all of it is one colour.
pub fn ground(img: &RgbaImage) -> Option<[u8; 3]> {
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return None;
    }
    let across = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]);
    let down = (0..h).flat_map(|y| [(0, y), (w - 1, y)]);
    let edge: Vec<[u8; 4]> = across.chain(down).map(|(x, y)| img.get_pixel(x, y).0).collect();
    if edge.iter().any(|p| p[3] < 250) {
        return None; // cut out already
    }
    let middle = |c: usize| {
        let mut v: Vec<u8> = edge.iter().map(|p| p[c]).collect();
        *v.select_nth_unstable(edge.len() / 2).1
    };
    let ground = [middle(0), middle(1), middle(2)];
    let lab = oklab(ground);
    // Somebody's shoulders may well run off the bottom of the picture.
    let near = |p: &[u8]| oklab([p[0], p[1], p[2]]).distance(lab) < NEAR;
    let same = edge.iter().filter(|p| near(*p)).count();
    // If there is nothing else in it, the plain colour is the picture.
    (same * 10 >= edge.len() * 7 && !img.as_raw().par_chunks_exact(4).all(near)).then_some(ground)
}

/// Clear everything of that colour that can be reached from the edge, and holes in the drawing too if `inside`.
pub fn cut(mut img: RgbaImage, ground: [u8; 3], inside: bool) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let lab = oklab(ground);
    let near: Vec<bool> =
        img.as_raw().par_chunks_exact(4).map(|p| oklab([p[0], p[1], p[2]]).distance(lab) < NEAR).collect();
    let mut gone = vec![false; w * h];
    let fill = |gone: &mut [bool], from: usize| {
        let (mut all, mut at) = (vec![from as u32], 0);
        gone[from] = true;
        while let Some(i) = all.get(at).map(|i| *i as usize) {
            at += 1;
            let (x, y) = (i % w, i / w);
            let next = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)];
            for (_, n) in next.into_iter().filter(|n| n.0) {
                if near[n] && !gone[n] {
                    gone[n] = true;
                    all.push(n as u32);
                }
            }
        }
        all
    };
    let edge = (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
    for i in edge {
        if near[i] && !gone[i] {
            fill(&mut gone, i);
        }
    }
    if inside {
        let mut specks = vec![];
        for i in 0..w * h {
            if near[i] && !gone[i] {
                let patch = fill(&mut gone, i);
                if patch.len() < HOLE {
                    specks.extend(patch);
                }
            }
        }
        specks.into_iter().for_each(|i| gone[i as usize] = false);
    }

    // Along the cut, pixels are part drawing and part background: find how much of each, and keep the drawing's part.
    let light = |p: &[u8]| vec3(LINEAR[p[0] as usize], LINEAR[p[1] as usize], LINEAR[p[2] as usize]);
    let (back, away) = (light(&ground), distance_to(&gone, w));
    let from = img.as_raw().clone();
    img.par_chunks_exact_mut(4).enumerate().for_each(|(i, p)| {
        if gone[i] {
            return p.fill(0);
        }
        if away[i] > EDGE {
            return;
        }
        let (x, y) = (i % w, i / w);
        // The drawing's own colour is the one near here that is least like the background.
        let mut own = Vec3::ZERO;
        for v in y.saturating_sub(3)..(y + 4).min(h) {
            for u in x.saturating_sub(3)..(x + 4).min(w) {
                let d = light(&from[(v * w + u) * 4..]) - back;
                if d.length_squared() > own.length_squared() {
                    own = d;
                }
            }
        }
        let here = light(&from[i * 4..]) - back;
        let share = (here.dot(own) / own.length_squared().max(1e-6)).clamp(0.0, 1.0);
        if share < 0.97 {
            let c = back + here / share.max(0.02);
            for (o, v) in p.iter_mut().zip(c.to_array()) {
                *o = encode(v);
            }
            p[3] = (share * f32::from(p[3])).round() as u8;
        }
    });
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A smooth red ring on white, a little noisy, as a JPEG would have it.
    fn ring() -> RgbaImage {
        RgbaImage::from_fn(200, 160, |x, y| {
            let d = (x as f32 + 0.5 - 100.0).hypot(y as f32 + 0.5 - 80.0);
            let ink = (60.5 - d).min(d - 29.5).clamp(0.0, 1.0);
            let noise = ((x * 7 + y * 13) % 5) as f32 / 255.0;
            let c = [0.6, 0.05, 0.04].map(|v: f32| encode(v * ink + (1.0 - noise) * (1.0 - ink)));
            Rgba([c[0], c[1], c[2], 255])
        })
    }

    #[test]
    fn a_plain_background_goes_and_leaves_no_halo() {
        let img = ring();
        let white = ground(&img).unwrap();
        for (inside, hole) in [(false, 255), (true, 0)] {
            let out = cut(img.clone(), white, inside);
            assert_eq!((out.get_pixel(3, 3)[3], out.get_pixel(100, 80)[3]), (0, hole));
            assert_eq!(out.get_pixel(145, 80), img.get_pixel(145, 80), "the drawing is left alone");
            let red = oklab([encode(0.6), encode(0.05), encode(0.04)]);
            for (x, y, p) in out.enumerate_pixels().filter(|p| p.2[3] > 40) {
                let ringed = (x as f32 + 0.5 - 100.0).hypot(y as f32 + 0.5 - 80.0) > 35.0;
                assert!(!ringed || oklab([p[0], p[1], p[2]]).distance(red) < 0.12, "{x},{y} {p:?}");
            }
        }
    }

    #[test]
    fn pictures_that_fill_their_frame_are_not_offered_it() {
        let photo = RgbaImage::from_fn(90, 60, |x, y| Rgba([(x * 2) as u8, (y * 4) as u8, 90, 255]));
        assert_eq!(ground(&photo), None);
        assert_eq!(ground(&RgbaImage::from_pixel(50, 50, Rgba([255; 4]))), None, "it would leave nothing");
        assert_eq!(ground(&cut(ring(), [255; 3], false)), None, "it is gone already");
        // Something may run off one side.
        let mut bust = ring();
        (60..140).for_each(|x| (100..160).for_each(|y| bust.put_pixel(x, y, Rgba([20, 30, 60, 255]))));
        assert!(ground(&bust).is_some());
    }
}
