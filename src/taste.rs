//! Whose taste the Designer goes by: pictures somebody likes, and what they say about a design.
//!
//! Looking takes time, so it is done when nobody waits for it. Each picture is looked at once, in the background, and what
//! was seen is kept. What every design would look like to the same eye was worked out before Platen was released, and a
//! small network foresees it from the decisions behind the design (`training/foresee.py`). So when somebody asks for
//! designs, hundreds are thought of and compared with their pictures in a few milliseconds, and only the best are drawn.

use crate::art;
use crate::designer::{ACCENTS, FIELDS, IDEAS, INPUTS, Plan, Rng, STARTS, TONES, Wish, dot, think};
use crate::eye::{Eye, Look, Parts, SIDE, WIDE};
use crate::link::Temp;
use crate::prep::oklab;
use crate::shelf::stamp;
use base64::Engine;
use base64::prelude::BASE64_STANDARD as BASE64;
use image::RgbaImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// What somebody says about a picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Say {
    Like,
    /// They would never wear it.
    Never,
    /// It says nothing about them.
    Skip,
}

/// What was seen in a picture. The picture itself stays where it is.
#[derive(Serialize, Deserialize, Clone)]
pub struct Picture {
    pub say: Say,
    /// How it looks: all of it, and if it shows clothes, also the part where their print is.
    looks: Vec<String>,
    /// How much of it has each of the Designer's colours.
    hues: [f32; ACCENTS.len()],
    light: f32,
    /// A small copy to know it by, as a JPEG.
    small: String,
}

impl Picture {
    pub fn small(&self) -> Option<RgbaImage> {
        let jpeg = BASE64.decode(&self.small).ok()?;
        Some(image::load_from_memory(&jpeg).ok()?.into_rgba8())
    }
}

/// Every picture somebody has shown. It goes with them, not with a project.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Album {
    pub pictures: Vec<Picture>,
    /// Files looked at before, by their [`stamp`]: of a folder shown again only what is new is looked at.
    pub files: HashSet<u64>,
    /// Not to be gone by for now.
    pub aside: bool,
}

impl Album {
    /// One that cannot be read is as good as none.
    pub fn open(file: &Path) -> Self {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let half = file.with_extension("part");
        let text = serde_json::to_vec(self).expect("plain data");
        let kept = std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, file));
        kept.map_err(|e| format!("Could not save what you like in {}: {e}", file.display()))
    }

    /// Put in what was seen, unless it is in already: people save the same picture more than once.
    pub fn add(&mut self, seen: Seen) {
        self.files.extend(seen.files);
        let first = |p: &Picture| p.looks.first().and_then(|l| kept(l));
        let mut known: Vec<Option<Look>> = self.pictures.iter().map(first).collect();
        for p in seen.pictures {
            let look = first(&p);
            let same = |k: &Option<Look>| k.zip(look).is_some_and(|(k, l)| dot(&k, &l) > 0.99 * long(&k) * long(&l));
            match known.iter().position(same) {
                Some(i) if p.say == Say::Never => self.pictures[i].say = Say::Never,
                Some(_) => {}
                None => {
                    known.push(look);
                    self.pictures.push(p);
                }
            }
        }
    }

    pub fn liked(&self) -> usize {
        self.pictures.iter().filter(|p| p.say == Say::Like).count()
    }
}

// --- Looking at pictures -----------------------------------------------------------------------

pub const KINDS: [&str; 10] = ["png", "jpg", "jpeg", "webp", "gif", "tif", "tiff", "heic", "heif", "avif"];
/// Folders with one of these names hold what somebody would never wear.
const NEVER: [&str; 8] = ["no", "nope", "never", "dislike", "dislikes", "disliked", "hate", "bad"];

/// Every picture among files and folders, however deep, and what the name of its folder says about it.
pub fn find(paths: &[PathBuf]) -> Vec<(PathBuf, Say)> {
    fn within(path: &Path, say: Say, deep: usize, out: &mut Vec<(PathBuf, Say)>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !path.is_dir() {
            if KINDS.contains(&art::extension(path).as_str()) && !name.starts_with('.') {
                out.push((path.into(), say));
            }
            return;
        }
        let say = if NEVER.contains(&name.as_str()) { Say::Never } else { say };
        let mut inside: Vec<PathBuf> =
            std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        inside.sort();
        // Links can lead round in circles.
        inside.retain(|p| deep < 6 && !p.is_symlink());
        inside.iter().for_each(|p| within(p, say, deep + 1, out));
    }
    let mut out = vec![];
    paths.iter().for_each(|p| within(p, Say::Like, 0, &mut out));
    out
}

/// What was seen in a few files.
#[derive(Default)]
pub struct Seen {
    pub files: Vec<u64>,
    pub pictures: Vec<Picture>,
    /// Files that could not be opened.
    pub missed: usize,
}

/// So many files are looked at together. A screenshot can take 30 MB.
const LOT: usize = 4;

/// Look at files, a few at a time, and tell what was seen in each few until `tell` says that is enough.
pub fn go_through(files: &[(PathBuf, Say)], eye: &Eye, mut tell: impl FnMut(Seen) -> bool) {
    // Somebody is using Platen meanwhile. Half of the computer, on threads of its own, leaves everything else as it was.
    let half = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(half).build() else { return };
    for lot in files.chunks(LOT) {
        let seen = pool.install(|| {
            let pages: Vec<_> = lot.par_iter().map(|(file, say)| Some((open(file).ok()?, *say))).collect();
            Seen {
                files: lot.iter().map(|f| stamp(&f.0)).collect(),
                missed: pages.iter().filter(|p| p.is_none()).count(),
                pictures: look(eye, pages.into_iter().flatten().collect()),
            }
        });
        if !tell(seen) {
            break;
        }
    }
}

fn open(file: &Path) -> Result<RgbaImage, String> {
    // What phones take pictures in. macOS can open it, and there is no reader for it that is free everywhere.
    if cfg!(target_os = "macos") && ["heic", "heif", "avif"].contains(&art::extension(file).as_str()) {
        let temp = Temp::new("taste")?;
        let to = temp.0.join("picture.jpg");
        let mut c = std::process::Command::new("/usr/bin/sips");
        c.args(["-s", "format", "jpeg", "-Z", "2000"]).arg(file).arg("--out").arg(&to);
        c.output().map_err(|e| e.to_string())?;
        return art::read_native(&to, 0);
    }
    art::read_native(file, 0)
}

/// Look at the pictures on some pages.
fn look(eye: &Eye, pages: Vec<(RgbaImage, Say)>) -> Vec<Picture> {
    let small: Vec<(RgbaImage, Say)> = pages
        .into_par_iter()
        .flat_map_iter(|(page, say)| singles(&page).into_iter().map(move |p| (art::fit(&p, 640), say)))
        .filter(|(p, _)| !blank(p))
        .collect();
    let whole = eye.see(&small.par_iter().map(|(p, _)| square(p)).collect::<Vec<_>>());
    let kinds: Vec<Kind> = whole.iter().map(kind).collect();
    let clothes = small.par_iter().zip(&kinds).filter(|(_, k)| **k == Kind::Clothes);
    let mut middles = eye.see(&clothes.map(|((p, _), _)| square(&middle(p))).collect::<Vec<_>>()).into_iter();
    let mut out = vec![];
    for (((p, say), kind), whole) in small.into_iter().zip(kinds).zip(whole) {
        let mut looks = vec![keep(&whole)];
        looks.extend((kind == Kind::Clothes).then(|| middles.next()).flatten().map(|l| keep(&l)));
        let (hues, light) = if kind == Kind::Clothes { colours(&middle(&p)) } else { colours(&p) };
        let say = if kind == Kind::Neither { Say::Skip } else { say };
        out.push(Picture { say, looks, hues, light, small: jpeg(&art::fit(&p, 200)) });
    }
    out
}

fn jpeg(p: &RgbaImage) -> String {
    let mut out = vec![];
    let on_white = |p: &image::Rgba<u8>| {
        image::Rgb([0, 1, 2].map(|c| ((u32::from(p[c]) * u32::from(p[3]) + 255 * (255 - u32::from(p[3]))) / 255) as u8))
    };
    let flat = image::RgbImage::from_fn(p.width(), p.height(), |x, y| on_white(p.get_pixel(x, y)));
    let done = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&flat);
    done.expect("small, and to memory");
    BASE64.encode(out)
}

fn keep(l: &Look) -> String {
    BASE64.encode(l.iter().map(|v| ((v * 400.0).round() as i8).to_le_bytes()[0]).collect::<Vec<u8>>())
}

fn kept(s: &str) -> Option<Look> {
    let bytes = BASE64.decode(s).ok().filter(|b| b.len() == WIDE)?;
    Some(std::array::from_fn(|i| f32::from(bytes[i] as i8) / 400.0))
}

/// One colour all over: a picture that had not arrived yet.
fn blank(p: &RgbaImage) -> bool {
    let first = p.get_pixel(p.width() / 3, p.height() / 3);
    let same = p.pixels().filter(|q| (0..3).all(|c| q[c].abs_diff(first[c]) < 6)).count();
    same * 100 > p.pixels().len() * 97
}

/// The part of a photo of clothes where the print is.
fn middle(p: &RgbaImage) -> RgbaImage {
    let (w, h) = (p.width() as f32, p.height() as f32);
    let half = w.min(h) * 0.31;
    let side = (2.0 * half) as u32;
    let (x, y) = ((w / 2.0 - half) as u32, (h * 0.52 - half) as u32);
    image::imageops::crop_imm(p, x, y, side.max(1), side.max(1)).to_image()
}

/// As it would look on white, square, and without colour: all as light and as dark as each other.
fn square(p: &RgbaImage) -> Vec<u8> {
    let k = SIDE as f32 / p.width().max(p.height()) as f32;
    let [w, h] = [p.width(), p.height()].map(|v| ((v as f32 * k).round() as u32).clamp(1, SIDE as u32));
    let small = art::resize(p, w, h);
    let mut grey = vec![255.0_f32; SIDE * SIDE];
    let (left, top) = ((SIDE - w as usize) / 2, (SIDE - h as usize) / 2);
    for (x, y, p) in small.enumerate_pixels() {
        let a = f32::from(p[3]) / 255.0;
        let v = 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
        grey[(y as usize + top) * SIDE + x as usize + left] = v * a + 255.0 * (1.0 - a);
    }
    let mut order = grey.clone();
    order.sort_unstable_by(f32::total_cmp);
    let (lo, hi) = (order[order.len() / 50], order[order.len() - 1 - order.len() / 50]);
    grey.iter().flat_map(|v| [((v - lo) / (hi - lo + 1e-3)).clamp(0.0, 1.0) * 255.0; 3]).map(|v| v as u8).collect()
}

/// How much of a picture has each of the Designer's colours, and how light it is.
fn colours(p: &RgbaImage) -> ([f32; ACCENTS.len()], f32) {
    let accents = ACCENTS.map(oklab);
    let (mut hues, mut light, mut all) = ([0.0; ACCENTS.len()], 0.0, 0.0_f32);
    for p in p.pixels().step_by(7).filter(|p| p[3] > 128) {
        let lab = oklab([p[0], p[1], p[2]]);
        (light, all) = (light + lab.x, all + 1.0);
        let strong = lab.y.hypot(lab.z);
        if strong > 0.04 {
            // The nearest in hue; of the two blues and the two reds, the one as strong.
            let far = |a: &glam::Vec3| {
                let own = a.y.hypot(a.z);
                1.0 - (a.y * lab.y + a.z * lab.z) / (own * strong) + (own - strong).abs()
            };
            let near = (0..ACCENTS.len()).min_by(|a, b| far(&accents[*a]).total_cmp(&far(&accents[*b])));
            hues[near.unwrap_or(0)] += 1.0;
        }
    }
    (hues.map(|h| h / all.max(1.0)), light / all.max(1.0))
}

/// The single pictures on a page of them, such as a screenshot of a board: whatever is square-cornered and stands alone on
/// the colour the page mostly has. Any other picture is itself.
pub fn singles(page: &RgbaImage) -> Vec<RgbaImage> {
    let (w, h) = page.dimensions();
    // Cells wide enough to step over what is written on the page, and narrower than the gaps between its pictures.
    let cell = (w.min(2 * h) / 480).max(1);
    let (cols, rows) = ((w / cell) as usize, (h / cell) as usize);
    let whole = || vec![page.clone()];
    if cols < 40 || rows < 40 {
        return whole();
    }
    let Some(paper) = paper(page) else { return whole() };
    let bare = |x: u32, y: u32| {
        let p = page.get_pixel(x, y).0;
        p[3] < 128 || (0..3).all(|c| p[c].abs_diff(paper[c]) <= 4)
    };
    let mut ink = vec![false; cols * rows];
    for (i, v) in ink.iter_mut().enumerate() {
        let (x, y) = ((i % cols) as u32 * cell, (i / cols) as u32 * cell);
        let marked = (0..cell * cell).filter(|k| !bare(x + k % cell, y + k / cell)).count() as u32;
        *v = marked * 8 > cell * cell;
    }
    // Without what is thinner than three cells: frames around pictures would tie them to each other.
    let solid: Vec<bool> = (0..ink.len())
        .map(|i| {
            let (x, y) = (i % cols, i / cols);
            (y.max(1) - 1..=(y + 1).min(rows - 1))
                .all(|y| ink[y * cols..][x.max(1) - 1..=(x + 1).min(cols - 1)].iter().all(|v| *v))
        })
        .collect();
    let (mut found, mut covered) = (Vec::<[[usize; 2]; 2]>::new(), 0);
    let mut seen = vec![false; ink.len()];
    for start in 0..ink.len() {
        if !solid[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let (mut todo, mut lo, mut hi) = (vec![start], [cols, rows], [0, 0]);
        while let Some(i) = todo.pop() {
            let at = [i % cols, i / cols];
            (lo, hi) = ([lo[0].min(at[0]), lo[1].min(at[1])], [hi[0].max(at[0]), hi[1].max(at[1])]);
            let near = [
                (at[0] > 0).then(|| i - 1),
                (at[0] + 1 < cols).then_some(i + 1),
                i.checked_sub(cols),
                (i + cols < ink.len()).then_some(i + cols),
            ];
            for j in near.into_iter().flatten() {
                if solid[j] && !seen[j] {
                    seen[j] = true;
                    todo.push(j);
                }
            }
        }
        let [wide, high] = [hi[0] + 1 - lo[0], hi[1] + 1 - lo[1]];
        // Buttons and lines of text are smaller, and bars are longer.
        if wide * 9 < cols || high * 12 < cols || wide > 4 * high || high > 4 * wide {
            continue;
        }
        // A picture has ink along all of its edges. A hoodie photographed on white has not.
        let filled = |x: usize, y: usize| usize::from(solid[y * cols + x]);
        let sides = (lo[0]..=hi[0]).map(|x| filled(x, lo[1] + 1) + filled(x, hi[1] - 1)).sum::<usize>()
            + (lo[1]..=hi[1]).map(|y| filled(lo[0] + 1, y) + filled(hi[0] - 1, y)).sum::<usize>();
        if sides * 20 < 2 * (wide + high) * 17 {
            continue;
        }
        covered += wide * high;
        found.push([lo, hi]);
    }
    // The window all of them are in is not one of them.
    let around =
        |a: &[[usize; 2]; 2]| found.iter().any(|b| a != b && (0..2).all(|i| a[0][i] <= b[0][i] && a[1][i] >= b[1][i]));
    let single = |[lo, hi]: &[[usize; 2]; 2]| {
        let [x, y] = lo.map(|v| v.saturating_sub(1) as u32 * cell);
        let [right, down] = hi.map(|v| (v as u32 + 2) * cell);
        image::imageops::crop_imm(page, x, y, right.min(w) - x, down.min(h) - y).to_image()
    };
    if covered * 8 < cols * rows { whole() } else { found.iter().filter(|a| !around(a)).map(single).collect() }
}

/// The colour of a page: what most of it is, if anything is.
fn paper(page: &RgbaImage) -> Option<[u8; 3]> {
    let mut count = std::collections::HashMap::<[u8; 3], u32>::new();
    let mut all = 0;
    for (_, _, p) in page.enumerate_pixels().filter(|(x, y, _)| x % 7 == 0 && y % 7 == 0) {
        all += 1;
        *count.entry([p[0], p[1], p[2]]).or_default() += 1;
    }
    let (paper, n) = count.into_iter().max_by_key(|(_, n)| *n)?;
    (n * 12 > all).then_some(paper)
}

// --- What the eye knows ------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Clothes,
    Art,
    /// A screenshot of an app, say, or a pair of shoes.
    Neither,
}

/// How many of the words the eye tells pictures apart by are for each kind, in the order they are in.
const WORDS: [(Kind, usize); 3] = [(Kind::Clothes, 7), (Kind::Art, 10), (Kind::Neither, 13)];
const HIDDEN: usize = 192;
/// Directions in which designs differ most.
const KEPT: usize = 64;
/// How a design or a picture looks, along those.
type Course = [f32; KEPT];
/// From the front and the back; of each side all of it, and the middle.
type Foreseen = [[Course; 2]; 2];

/// `training/foresee.py` leaves it here.
struct Known {
    layers: [(Vec<f32>, Vec<f32>); 3],
    axes: [Vec<f32>; 2],
    /// What pictures usually look like: clothes, their middles, and anything else.
    usual: Vec<f32>,
    words: Vec<f32>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let mut p = Parts::new(&include_bytes!("../assets/foresight.bin")[..]);
    let sizes = [INPUTS, HIDDEN, HIDDEN, 4 * KEPT];
    let words = WORDS.iter().map(|w| w.1).sum();
    let mut read = || -> std::io::Result<Known> {
        let mut layer = |i: usize| -> std::io::Result<_> {
            Ok((p.numbers(sizes[i + 1], sizes[i], true)?, p.numbers(1, sizes[i + 1], false)?))
        };
        let layers = [layer(0)?, layer(1)?, layer(2)?];
        Ok(Known {
            layers,
            axes: [p.numbers(KEPT, WIDE, true)?, p.numbers(KEPT, WIDE, true)?],
            usual: p.numbers(3, WIDE, false)?,
            words: p.numbers(words, WIDE, true)?,
        })
    };
    read().expect("it is built in")
});

fn long(a: &[f32]) -> f32 {
    dot(a, a).sqrt().max(1e-9)
}

fn kind(l: &Look) -> Kind {
    let mut words = KNOWN.words.chunks_exact(WIDE).map(|w| dot(l, w));
    let [clothes, art, neither] = WORDS.map(|(_, n)| words.by_ref().take(n).fold(f32::MIN, f32::max));
    // If in doubt it was meant: somebody chose it.
    match () {
        () if neither > clothes.max(art) + 0.02 => Kind::Neither,
        () if clothes >= art => Kind::Clothes,
        () => Kind::Art,
    }
}

/// What a design would look like, from the decisions behind it.
fn foresee(plan: &Plan) -> Foreseen {
    // Of what goes in, all is 0 but one 1 for each decision, so the first layer only adds up those.
    let (weights, add) = &KNOWN.layers[0];
    let mut x = [0.0; HIDDEN];
    for (i, v) in x.iter_mut().enumerate() {
        let row = &weights[i * INPUTS..][..INPUTS];
        *v = add[i] + plan.iter().zip(STARTS).map(|(p, s)| row[s + usize::from(*p)]).sum::<f32>();
    }
    let bend = |v: f32| v / (1.0 + (-v).exp());
    let next =
        |x: &[f32; HIDDEN], (w, add): &(Vec<f32>, Vec<f32>), i: usize| dot(&w[i * HIDDEN..][..HIDDEN], x) + add[i];
    let x = x.map(bend);
    let y: [f32; HIDDEN] = std::array::from_fn(|i| bend(next(&x, &KNOWN.layers[1], i)));
    let out = |i: usize| next(&y, &KNOWN.layers[2], i);
    std::array::from_fn(|side| std::array::from_fn(|part| std::array::from_fn(|i| out((side * 2 + part) * KEPT + i))))
}

// --- Taste -------------------------------------------------------------------------------------

/// What somebody's pictures come to.
pub struct Taste {
    /// Liked ones: clothes as a whole, and what is on them or is a picture by itself. Then the same of what is not.
    like: [Vec<Course>; 2],
    never: [Vec<Course>; 2],
    hues: [f32; ACCENTS.len()],
    tones: [f32; TONES.len()],
}

/// Of so many designs the best are drawn, for each that is wanted.
const DRAFTS: usize = 64;

impl Taste {
    /// `None` if the pictures say nothing.
    pub fn of(pictures: &[Picture]) -> Option<Self> {
        let mut t = Self {
            like: Default::default(),
            never: Default::default(),
            hues: [0.0; ACCENTS.len()],
            tones: [0.0; TONES.len()],
        };
        for p in pictures.iter().filter(|p| p.say != Say::Skip) {
            let pile = if p.say == Say::Like { &mut t.like } else { &mut t.never };
            let clothes = p.looks.len() == 2;
            for (n, look) in p.looks.iter().enumerate() {
                // A picture that is not of clothes says nothing about how a whole hoodie should look, only what is on it.
                let (part, usual) = if clothes { (n, n) } else { (1, 2) };
                pile[part].extend(kept(look).map(|l| course(&l, usual, part)));
            }
            if p.say == Say::Like {
                t.hues.iter_mut().zip(p.hues).for_each(|(t, h)| *t += h);
                t.tones[if p.light < 0.42 { 0 } else { usize::from(p.light > 0.66) + 1 }] +=
                    f32::from(u8::from(clothes));
            }
        }
        let any = |pile: &[Vec<Course>; 2]| pile.iter().any(|p| !p.is_empty());
        (any(&t.like) || any(&t.never)).then_some(t)
    }

    /// How much a design is like what they like, and unlike what they do not.
    fn mark(&self, plan: &Plan, f: &Foreseen) -> f32 {
        let near = |pile: &[Vec<Course>; 2]| -> f32 {
            let part = |i: usize| f.iter().map(|side| nearest(&side[i], &pile[i])).sum::<f32>();
            part(0) + part(1)
        };
        let of = |name: &str| FIELDS.iter().position(|f| f.0 == name).map_or(0, |i| usize::from(plan[i]));
        // Colours count for less: what is on it matters more, and all of the Designer's colours go with its cloths.
        let share = |all: &[f32], i: usize| {
            let even = 1.0 / all.len() as f32;
            let sum: f32 = all.iter().sum();
            if sum > 0.0 { ((all[i] / sum + 0.5 * even) / (1.5 * even)).ln() } else { 0.0 }
        };
        near(&self.like) - near(&self.never) + 0.08 * (share(&self.hues, of("accent")) + share(&self.tones, of("tone")))
    }

    /// The ideas it leans to, most of all first.
    pub fn leanings(&self) -> Vec<&'static str> {
        let marks: Vec<f32> = (0..IDEAS.len())
            .into_par_iter()
            .map(|i| {
                let one = |s| {
                    let plan = think([Some(i as u8), None, None], s);
                    self.mark(&plan, &foresee(&plan))
                };
                (0..12).map(one).sum()
            })
            .collect();
        let marks = even(marks);
        let mut order: Vec<usize> = (0..IDEAS.len()).filter(|i| marks[*i] > 0.8).collect();
        order.sort_by(|a, b| marks[*b].total_cmp(&marks[*a]));
        order.into_iter().map(|i| IDEAS[i]).collect()
    }

    /// Think of many designs and choose `many` that they would like, no two much alike. With each comes the seed to draw
    /// it with.
    pub fn choose(&self, wish: Wish, seed: u64, many: usize) -> Vec<(Plan, u64)> {
        let mut drafts: Vec<(Plan, u64, Foreseen)> = (0..(many * DRAFTS) as u64)
            .into_par_iter()
            .map(|i| {
                let seed = seed.wrapping_mul(1 << 12).wrapping_add(i);
                let plan = think(wish, seed);
                (plan, seed, foresee(&plan))
            })
            .collect();
        let mut marks = even(drafts.iter().map(|(p, _, f)| self.mark(p, f)).collect());
        let liked: Vec<(usize, &Course)> =
            (0..2).flat_map(|part| self.like[part].iter().map(move |c| (part, c))).collect();
        let mut rng = Rng::new(seed);
        let mut out = vec![];
        for _ in 0..many {
            // Each has one of their pictures in mind. So what they have many of comes up often, and nothing always.
            let mut now = marks.clone();
            if !liked.is_empty() {
                let (part, c) = liked[rng.below(liked.len())];
                let near = |d: &(Plan, u64, Foreseen)| dot(&d.2[0][part], c) + dot(&d.2[1][part], c);
                now.iter_mut().zip(even(drafts.iter().map(near).collect())).for_each(|(n, v)| *n += v);
            }
            let Some(best) = (0..drafts.len()).max_by(|a, b| now[*a].total_cmp(&now[*b])) else { break };
            marks.swap_remove(best);
            let (plan, seed, seen) = drafts.swap_remove(best);
            for (d, mark) in drafts.iter().zip(&mut marks) {
                let alike: f32 = (0..4).map(|i| dot(&d.2[i / 2][i % 2], &seen[i / 2][i % 2])).sum::<f32>() / 4.0;
                *mark -= alike.max(0.0) + if d.0[0] == plan[0] { 1.2 } else { 0.0 };
            }
            out.push((plan, seed));
        }
        out
    }
}

/// Numbers moved and stretched to be around 0, mostly from -1 to 1.
fn even(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.len() as f32;
    let mean = v.iter().sum::<f32>() / n;
    let spread = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt().max(1e-6);
    v.iter_mut().for_each(|x| *x = (*x - mean) / spread);
    v
}

/// A look as designs are measured: away from what is usual, along the directions in which designs differ.
fn course(l: &Look, usual: usize, part: usize) -> Course {
    let usual = &KNOWN.usual[usual * WIDE..][..WIDE];
    let away: Look = std::array::from_fn(|i| l[i] - usual[i]);
    let long = long(&away);
    std::array::from_fn(|i| dot(&KNOWN.axes[part][i * WIDE..][..WIDE], &away) / long)
}

/// How near something is to the three nearest: nobody likes only one thing, so their average would be like nothing.
fn nearest(c: &Course, all: &[Course]) -> f32 {
    let mut best = [f32::MIN; 3];
    for a in all {
        let mut v = dot(a, c);
        for b in &mut best {
            if v > *b {
                std::mem::swap(b, &mut v);
            }
        }
    }
    let n = all.len().min(3);
    best[..n].iter().sum::<f32>() / n.max(1) as f32
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::designer::draw;
    use image::{Rgba, imageops};

    /// The Designer's own drawings of something, as pictures somebody might save.
    pub fn drawings(idea: &str, many: u64) -> Vec<RgbaImage> {
        let idea = IDEAS.iter().position(|i| *i == idea).unwrap() as u8;
        let back = |seed| {
            let work = draw(&think([Some(idea), None, Some(0)], seed), seed);
            let print = work.prints.iter().find(|p| p.area == work.side()).unwrap();
            let film = art::read_svg(print.svg.as_bytes(), None, 700).unwrap();
            // Only what is drawn, on its cloth.
            let on = |i: &(u32, u32, &Rgba<u8>)| i.2[3] > 40;
            let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
            for (x, y, _) in film.enumerate_pixels().filter(on) {
                (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
            }
            let [w, h] = [hi[0] - lo[0] + 41, hi[1] - lo[1] + 41];
            let [r, g, b] = work.cloth.rgb;
            let mut page = RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255]));
            imageops::overlay(&mut page, &film, 20 - i64::from(lo[0]), 20 - i64::from(lo[1]));
            page
        };
        (0..many).map(back).collect()
    }

    /// A page with pictures on it, a few lines of text and some buttons.
    fn page(paper: u8, pictures: &[RgbaImage]) -> RgbaImage {
        let ink = Rgba([255 - paper, 255 - paper, 255 - paper, 255]);
        let mut page = RgbaImage::from_pixel(1700, 1100, Rgba([paper, paper, paper, 255]));
        for (i, p) in pictures.iter().enumerate() {
            imageops::overlay(&mut page, &art::resize(p, 460, 700), 60 + 540 * i as i64, 120);
            for line in 0..3 {
                imageops::overlay(&mut page, &RgbaImage::from_pixel(300, 9, ink), 60 + 540 * i as i64, 850 + 30 * line);
            }
        }
        imageops::overlay(&mut page, &RgbaImage::from_pixel(90, 40, ink), 1500, 30);
        page
    }

    #[test]
    fn pictures_are_cut_out_of_the_page_they_are_on() {
        let pictures = [drawings("Lily", 1), drawings("Moth", 1), drawings("Sea", 1)].concat();
        for paper in [255, 18] {
            let found = singles(&page(paper, &pictures));
            assert_eq!(found.len(), 3, "on {paper}");
            assert!(found.iter().all(|p| p.width().abs_diff(460) < 40 && p.height().abs_diff(700) < 40));
        }
        assert!(pictures.iter().all(|p| singles(p).len() == 1), "one by itself is not taken apart");
    }

    #[test]
    fn folders_are_gone_through_and_their_names_count() {
        let temp = Temp::new("taste").unwrap();
        let at = |name: &str| temp.0.join(name);
        std::fs::create_dir_all(at("more/Never")).unwrap();
        for f in ["b.PNG", "a.jpg", "notes.txt", ".hidden.png", "more/c.webp", "more/Never/d.png"] {
            std::fs::write(at(f), "").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&temp.0, at("round")).unwrap();
        let is = |f: &str, say| (at(f), say);
        let all = [is("a.jpg", Say::Like), is("b.PNG", Say::Like), is("more/Never/d.png", Say::Never)];
        let [a, b, d] = all;
        assert_eq!(find(std::slice::from_ref(&temp.0)), [a.clone(), b, d, is("more/c.webp", Say::Like)]);
        assert_eq!(find(&[at("a.jpg"), at("gone.jpg")]), [a, is("gone.jpg", Say::Like)]);
    }

    #[test]
    fn it_learns_what_somebody_likes_from_files_and_designs_that() {
        let temp = Temp::new("taste").unwrap();
        std::fs::create_dir(temp.0.join("no")).unwrap();
        let save = |p: &RgbaImage, name: String| p.save(temp.0.join(name)).unwrap();
        // Three flowers on a page and three by themselves, one of them twice.
        let flowers = [drawings("Lily", 3), drawings("Peonies", 3)].concat();
        save(&page(255, &flowers[..3]), "page.png".into());
        flowers[3..].iter().chain([&flowers[4]]).enumerate().for_each(|(i, p)| save(p, format!("{i}.png")));
        drawings("Hills", 3).iter().enumerate().for_each(|(i, p)| save(p, format!("no/{i}.png")));
        std::fs::write(temp.0.join("broken.png"), "nothing").unwrap();

        let eye = Eye::open(&Eye::find(&temp.0).unwrap()).unwrap();
        let (files, mut album, mut missed) = (find(std::slice::from_ref(&temp.0)), Album::default(), 0);
        go_through(&files, &eye, |seen| {
            missed += seen.missed;
            album.add(seen);
            true
        });
        assert_eq!((files.len(), album.files.len(), missed), (9, 9, 1));
        let never = album.pictures.iter().filter(|p| p.say == Say::Never).count();
        assert_eq!((album.liked(), never, album.pictures.len()), (6, 3, 9));

        // It is all there the next day.
        let file = temp.0.join("taste.json");
        album.save(&file).unwrap();
        let album = Album::open(&file);
        assert!(album.pictures.len() == 9 && album.files.len() == 9 && album.pictures[0].small().is_some());
        std::fs::write(&file, "{").unwrap();
        assert!(Album::open(&file).pictures.is_empty());

        let taste = Taste::of(&album.pictures).unwrap();
        let flowery = |i: &str| ["Peonies", "Lily", "Garland", "Lotus", "Iris", "Branch"].contains(&i);
        assert!(flowery(taste.leanings()[0]), "{:?}", taste.leanings());
        let all: Vec<_> = (1..6).flat_map(|seed| taste.choose([None; 3], seed, 6)).collect();
        let many = |f: &dyn Fn(&str) -> bool| all.iter().filter(|(p, _)| f(IDEAS[usize::from(p[0])])).count();
        assert!(many(&flowery) > 20 && many(&|i| i == "Hills") == 0, "{} of 30", many(&flowery));
        assert!((1..30).all(|i| all[..i].iter().all(|a| a != &all[i])));
        // What is asked for still counts for more.
        let koi = taste.choose([Some(9), Some(2), None], 1, 6);
        assert!(koi.len() == 6 && koi.iter().all(|(p, _)| p[..2] == [9, 2]));

        // Somebody who says nothing has no taste to go by.
        let quiet: Vec<Picture> = album.pictures.iter().map(|p| Picture { say: Say::Skip, ..p.clone() }).collect();
        assert!(Taste::of(&quiet).is_none());
    }
}
