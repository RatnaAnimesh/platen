//! Looking at artwork once, closely, so that every question about printing it is then instant.

use crate::cutout;
use crate::own::STRETCHED;
use crate::prep::{Edges, Histogram, distance_to};
use crate::products::{INCH, Method, Product};
use crate::project::{Dye, Item, Layer};
use image::RgbaImage;
use rayon::prelude::*;

/// What was learned from the pixels. Independent of size, product and colour.
#[derive(Clone, Debug)]
pub struct Study {
    pub width: u32,
    pub height: u32,
    pub vector: bool,
    /// The drawn part as fractions of the file: left, top, right, bottom.
    pub visible: [f32; 4],
    pub histogram: Histogram,
    pub inks_needed: usize,
    /// The colour of a plain background that would print as a box.
    pub plain: Option<[u8; 3]>,
    /// Fonts the file asks for that this computer lacks.
    pub missing_fonts: Vec<String>,
    /// Share of the drawn area that is see-through, not counting smoothed outlines.
    pub soft: f32,
    /// (line width as a fraction of the file's width, share of ink in lines thinner than that)
    thin: Vec<(f32, f32)>,
}

impl Study {
    /// `img` may be a reduced copy; `width` and `height` are the original's.
    pub fn new(img: &RgbaImage, width: u32, height: u32, vector: bool) -> Self {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let alpha = |x: usize, y: usize| img.as_raw()[(y * w + x) * 4 + 3];
        let row = |y: usize| {
            let (mut x0, mut x1, mut drawn, mut soft) = (w, 0, 0_u32, 0_u32);
            for x in 0..w {
                let a = alpha(x, y);
                if a < 8 {
                    continue;
                }
                (x0, x1, drawn) = (x0.min(x), x + 1, drawn + 1);
                if a < 245 {
                    // An outline has solid ink within two pixels; a fade does not change that fast.
                    let solid = (x.saturating_sub(2)..(x + 3).min(w)).any(|i| alpha(i, y) > 250)
                        || (y.saturating_sub(2)..(y + 3).min(h)).any(|j| alpha(x, j) > 250);
                    let clear = (x.saturating_sub(2)..x + 3).any(|i| i >= w || alpha(i, y) < 8)
                        || (y.saturating_sub(2)..y + 3).any(|j| j >= h || alpha(x, j) < 8);
                    soft += u32::from(!(solid && clear));
                }
            }
            (x0, if drawn > 0 { y } else { h }, x1, if drawn > 0 { y + 1 } else { 0 }, drawn, soft)
        };
        let (x0, y0, x1, y1, drawn, soft) = (0..h).into_par_iter().map(row).reduce(
            || (w, h, 0, 0, 0, 0),
            |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3), a.4 + b.4, a.5 + b.5),
        );
        let visible = if drawn == 0 {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            [x0 as f32 / w as f32, y0 as f32 / h as f32, x1 as f32 / w as f32, y1 as f32 / h as f32]
        };

        let thin = strokes(img);
        let histogram = Histogram::new(img);
        Self {
            width,
            height,
            vector,
            missing_fonts: vec![],
            plain: if vector { None } else { cutout::ground(img) },
            visible,
            inks_needed: histogram.inks_needed(8),
            histogram,
            soft: if drawn == 0 { 0.0 } else { soft as f32 / drawn as f32 },
            thin,
        }
    }

    pub fn dpi(&self, width_cm: f32) -> f32 {
        self.width as f32 / (width_cm / INCH)
    }

    /// Share of the ink in lines narrower than `limit` cm when printed `width` cm wide.
    pub fn thinner_than(&self, limit: f32, width: f32) -> f32 {
        // Pixels are whole: reading between two measured widths would blame lines that are wide enough.
        self.thin.iter().rev().find(|(w, _)| *w <= limit / width).map_or(0.0, |t| t.1)
    }
}

/// How much of the ink sits in strokes narrower than each of ten widths (a share of the picture's width).
fn strokes(img: &RgbaImage) -> Vec<(f32, f32)> {
    const RADII: [f32; 10] = [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0];
    const MOST: f32 = 10.0;
    const REACH: usize = 11;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let blank: Vec<bool> = img.pixels().map(|p| p[3] <= 127).collect();
    let total = blank.iter().filter(|b| !**b).count();
    if total == 0 {
        return vec![];
    }
    // Local thickness: each pixel gets the radius of the largest disc of ink that covers it.
    let depth = distance_to(&blank, w);
    let broad: Vec<bool> = depth.iter().map(|d| *d > MOST).collect();
    let from_broad = if broad.contains(&true) { distance_to(&broad, w) } else { vec![f32::MAX; w * h] };
    // A disc inside a neighbour's disc adds nothing; those that remain run down the middle of strokes.
    let spine = |x: usize, y: usize| {
        let d = depth[y * w + x];
        d > 0.0
            && d <= MOST
            && !(-1_i32..=1).any(|j| {
                (-1_i32..=1).any(|i| {
                    let (u, v) = (x.wrapping_add_signed(i as isize), y.wrapping_add_signed(j as isize));
                    (i, j) != (0, 0) && u < w && v < h && depth[v * w + u] >= d + ((i * i + j * j) as f32).sqrt() - 0.01
                })
            })
    };
    const BAND: usize = 64;
    let mut thick = vec![0.0_f32; w * h];
    thick.par_chunks_mut(w * BAND).enumerate().for_each(|(n, band)| {
        let (y0, y1) = (n * BAND, n * BAND + band.len() / w);
        for y in y0.saturating_sub(REACH)..(y1 + REACH).min(h) {
            for x in (0..w).filter(|x| spine(*x, y)) {
                let d = depth[y * w + x];
                let r = d + 0.9; // pixels have a size of their own
                for v in (y as f32 - r).ceil().max(y0 as f32) as usize..=((y as f32 + r) as usize).min(y1 - 1) {
                    let half = (r * r - (v as f32 - y as f32).powi(2)).max(0.0).sqrt();
                    let (from, to) =
                        ((x as f32 - half).ceil().max(0.0) as usize, ((x as f32 + half) as usize).min(w - 1));
                    for t in &mut band[(v - y0) * w + from..=(v - y0) * w + to] {
                        *t = t.max(d);
                    }
                }
            }
        }
    });
    let mut lost = [0_usize; RADII.len()];
    for i in (0..w * h).filter(|i| !blank[*i] && from_broad[*i] > MOST + 0.9) {
        for (n, r) in lost.iter_mut().zip(RADII) {
            *n += usize::from(thick[i] <= r);
        }
    }
    RADII.iter().zip(lost).map(|(r, n)| (r * 2.0 / w as f32, n as f32 / total as f32)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Good,
    Warn,
    Stop,
}

/// A repair that can be made for you.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    Edges(Edges),
    Knockout,
    /// Print this many cm wide instead.
    Width(f32),
    /// Move and shrink back inside the print area.
    Fit,
    /// Print it on the cloth before sewing, where there is no box to fit in.
    AllOver,
    Inks(u8),
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// What can be done about it, best first.
    pub fix: Vec<(&'static str, Fix)>,
}

fn percent(v: f32) -> String {
    if v < 0.01 { "under 1%".into() } else { format!("{:.0}%", v * 100.0) }
}

/// How well a layer can be told from the cloth, from 0 to 1. An all-over print brings its own ground, which is often the
/// colour of the cloth: there it is enough that a twentieth shows, as much as a drawing in line.
pub fn shows(study: &Study, layer: &Layer, item: &Item, dye: &Dye) -> f32 {
    let share = study.histogram.shows_on(item.ground(dye));
    if item.all_over(layer) { (share * 7.0).min(1.0) } else { share }
}

/// Everything worth saying about printing one layer, worst first.
pub fn check(study: &Study, layer: &Layer, item: &Item, dye: &Dye) -> Vec<Finding> {
    let product: &Product = item.product();
    let thing = product.name.to_lowercase().replace("t-shirt", "shirt");
    let mut out = vec![];
    let mut say = |level, title: String, detail: String, fix: Vec<_>| out.push(Finding { level, title, detail, fix });
    let limits = layer.method.limits();
    let prep = layer.prep_for(study);

    if study.histogram.bins.is_empty() {
        say(Level::Stop, "Nothing to print".into(), "The artwork is completely transparent.".into(), vec![]);
        return out;
    }

    if !study.missing_fonts.is_empty() {
        let detail = "Not on this computer, so the lettering is drawn in another font. \
                      Turn the text into outlines in your editor, or install the font.";
        say(Level::Warn, format!("Missing font: {}", study.missing_fonts.join(", ")), detail.into(), vec![]);
    }

    if study.vector {
        say(Level::Good, "Sharp at any size".into(), "Vector artwork has no resolution to run out of.".into(), vec![]);
    } else {
        let dpi = study.dpi(layer.width);
        let best = study.width as f32 / 150.0 * INCH;
        let fix =
            (best < layer.width && best > 2.0).then_some(("Shrink to 150 DPI", Fix::Width(best))).into_iter().collect();
        if dpi >= 149.0 {
            say(Level::Good, format!("{dpi:.0} DPI"), "Sharp at this size.".into(), vec![]);
        } else {
            let level = if dpi < 90.0 { Level::Stop } else { Level::Warn };
            let detail = "Printers ask for 150 to 300 at final size. This will look soft or blocky.".into();
            say(level, format!("Only {dpi:.0} DPI"), detail, fix);
        }
    }

    let area = product.area(&layer.area).unwrap_or(&product.areas[0]);
    let (lo, hi) = item.rect(area);
    let (c, half, angle) = layer.outline(study.visible, area.top * item.scale());
    let (s, k) = (angle.sin().abs(), angle.cos().abs());
    let reach = glam::vec2(half.x * k + half.y * s, half.x * s + half.y * k);
    let over = (lo - (c - reach)).max(c + reach - hi).max_element();
    if over > 0.05 && !item.all_over(layer) {
        let mut fix = vec![("Fit inside", Fix::Fit)];
        if product.methods.contains(&Method::AllOver) && !area.inside {
            fix.push(("Print all over", Fix::AllOver));
        }
        let detail = format!("{over:.1} cm runs past the {} print area and will be cut off.", area.name.to_lowercase());
        say(Level::Stop, "Outside the print area".into(), detail, fix);
    }

    if area.stretch > STRETCHED {
        let detail = format!(
            "The surface curves both ways here, so nothing flat lies on it without stretching: shapes come out up to {} \
             off. A smaller print area, or a flatter place, is truer.",
            percent(area.stretch)
        );
        say(Level::Warn, "Bends out of shape".into(), detail, vec![]);
    }
    if area.cover < 0.98 {
        let detail = format!(
            "{} of the {} print area hangs over an edge or a hole. What is drawn there will be missing.",
            percent(1.0 - area.cover),
            area.name.to_lowercase()
        );
        say(Level::Warn, "Runs off the product".into(), detail, vec![]);
    }

    if product.is_cloth() {
        let lost = 1.0 - study.histogram.shows_on(item.ground(dye));
        let on = &dye.name;
        if shows(study, layer, item, dye) < 0.35 {
            say(
                Level::Stop,
                format!("Hard to see on {on}"),
                format!("{} of the design is close to the colour of the {thing}.", percent(lost)),
                vec![],
            );
        } else if lost > 0.06 && !item.all_over(layer) {
            let fix = (!prep.knockout).then_some(("Let the fabric show", Fix::Knockout)).into_iter().collect();
            let detail = if prep.knockout {
                format!(
                    "{} of the design is the colour of the {thing}; the fabric itself will show there.",
                    percent(lost)
                )
            } else {
                format!(
                    "{} of the design will print as ink that matches the {thing}. Leaving it out feels softer and costs less.",
                    percent(lost)
                )
            };
            say(if prep.knockout { Level::Good } else { Level::Warn }, format!("Part of it matches {on}"), detail, fix);
        }
    }

    let soft = if prep.knockout { study.soft.max(0.02) } else { study.soft };
    if !limits.translucent && prep.edges == Edges::Keep && prep.inks == 0 && soft > 0.004 {
        let detail = format!(
            "{} cannot print see-through ink: fades and glows come out solid, often with a white halo.",
            layer.method.name()
        );
        let title = if prep.knockout && study.soft <= 0.004 {
            "Fabric fades need dots".to_string()
        } else {
            format!("{} is see-through", percent(soft))
        };
        say(Level::Warn, title, detail, vec![("Turn into halftone dots", Fix::Edges(Edges::Halftone))]);
    }

    let thin = study.thinner_than(limits.line, layer.width);
    if thin > 0.012 {
        let mm = limits.line * 10.0;
        let level = if thin > 0.15 { Level::Stop } else { Level::Warn };
        let detail = format!(
            "{} of the ink is in lines under {mm:.1} mm, which {} tends to lose.",
            percent(thin),
            layer.method.name()
        );
        say(level, "Very fine lines".into(), detail, vec![]);
    }

    if let Some(most) = limits.max_colors {
        let n = if prep.inks > 0 { prep.inks as usize } else { study.inks_needed };
        let what = if layer.method == Method::Embroidery { "thread" } else { "ink" };
        let s = if n == 1 { "" } else { "s" };
        if n > most {
            let detail = format!("Most shops stop at {most}. Each one adds setup cost.");
            say(Level::Warn, format!("{n} {what}s"), detail, vec![("Reduce", Fix::Inks(most as u8))]);
        } else {
            say(Level::Good, format!("{n} {what}{s}"), "Within what most shops run.".into(), vec![]);
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.level));
    out
}

/// Carry out a repair.
pub fn repair(fix: &Fix, study: &Study, layer: &mut Layer, item: &Item) {
    match fix {
        Fix::Edges(e) => layer.prep.edges = *e,
        Fix::Knockout => {
            layer.prep.knockout = true;
            if layer.prep.edges == Edges::Keep {
                layer.prep.edges = Edges::Halftone;
            }
        }
        Fix::Width(w) => layer.width = *w,
        Fix::Inks(n) => layer.prep.inks = *n,
        Fix::AllOver => layer.method = Method::AllOver,
        Fix::Fit => {
            let Some(area) = item.product().area(&layer.area) else {
                return;
            };
            let fresh = item.place(&layer.file, layer.aspect, study.visible, area);
            layer.angle = 0.0;
            if fresh.width < layer.width {
                (layer.width, layer.x, layer.y) = (fresh.width, fresh.x, fresh.y);
            } else {
                // Already small enough: just bring it back in.
                let (room, drawn) = (area.size(item.large), layer.drawn(study.visible));
                let (c, _, _) = layer.outline(study.visible, glam::Vec2::ZERO);
                let side = ((room.x - drawn.x) / 2.0).max(0.0);
                let top = (-c.y - drawn.y / 2.0).clamp(0.0, (room.y - drawn.y).max(0.0));
                layer.align(study.visible, glam::vec2(c.x.clamp(-side, side), top));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::products::{PRODUCTS, find};
    use image::Rgba;

    fn disc(size: u32, colour: [u8; 3], fade: bool) -> RgbaImage {
        let mid = size as f32 / 2.0;
        RgbaImage::from_fn(size, size, |x, y| {
            let d = mid * 0.9 - (x as f32 + 0.5 - mid).hypot(y as f32 + 0.5 - mid);
            let a = if fade { d / (mid * 0.6) } else { d + 0.5 };
            Rgba([colour[0], colour[1], colour[2], (a.clamp(0.0, 1.0) * 255.0) as u8])
        })
    }

    fn setup(img: &RgbaImage, width: f32) -> (Study, Item, Layer) {
        let study = Study::new(img, img.width(), img.height(), false);
        let item = Item::new(&PRODUCTS[0]);
        let mut layer = item.place("a.png", 1.0, study.visible, &item.product().areas[0]);
        layer.width = width;
        layer.align(study.visible, glam::vec2(0.0, 2.0));
        (study, item, layer)
    }

    fn dye(rgb: [u8; 3]) -> Dye {
        Dye { name: "Test".into(), rgb, heather: false }
    }

    fn worst(f: &[Finding]) -> Level {
        f.iter().map(|f| f.level).max().unwrap()
    }

    #[test]
    fn clean_art_passes() {
        let (s, i, l) = setup(&disc(1800, [200, 30, 40], false), 25.0);
        let f = check(&s, &l, &i, &dye([255; 3]));
        assert_eq!(worst(&f), Level::Good, "{f:?}");
        assert!(s.soft < 0.001, "a smoothed outline is not a fade: {}", s.soft);
    }

    #[test]
    fn low_resolution_is_caught_and_the_repair_works() {
        let (s, i, mut l) = setup(&disc(600, [200, 30, 40], false), 28.0);
        let f = check(&s, &l, &i, &dye([255; 3]));
        assert_eq!(f[0].level, Level::Stop);
        repair(&f[0].fix[0].1, &s, &mut l, &i);
        assert_eq!(worst(&check(&s, &l, &i, &dye([255; 3]))), Level::Good);
    }

    #[test]
    fn fades_are_caught_and_halftone_settles_them() {
        let (s, i, mut l) = setup(&disc(1800, [200, 30, 40], true), 25.0);
        let find = |l: &Layer| check(&s, l, &i, &dye([255; 3])).into_iter().find(|f| f.title.contains("see-through"));
        let f = find(&l).expect("a fade should be reported");
        repair(&f.fix[0].1, &s, &mut l, &i);
        assert!(find(&l).is_none());
    }

    #[test]
    fn art_that_vanishes_into_the_shirt_is_caught() {
        let (s, i, l) = setup(&disc(1800, [24, 24, 26], false), 25.0);
        assert_eq!(worst(&check(&s, &l, &i, &dye([26, 26, 28]))), Level::Stop);
        assert_eq!(worst(&check(&s, &l, &i, &dye([246, 246, 243]))), Level::Good);
    }

    #[test]
    fn hairlines_are_caught_by_their_printed_size() {
        let img = RgbaImage::from_fn(2000, 2000, |x, _| Rgba([0, 0, 0, if x % 100 < 4 { 255 } else { 0 }]));
        let (s, i, mut l) = setup(&img, 28.0);
        // 4 px of 2000 across 28 cm is 0.56 mm: safe for film, not for thread.
        let fine = |l: &Layer| check(&s, l, &i, &dye([255; 3])).iter().any(|f| f.title.contains("fine"));
        l.method = Method::Dtf;
        assert!(!fine(&l));
        l.method = Method::Embroidery;
        assert!(fine(&l));
        l.method = Method::Dtf;
        l.width = 14.0;
        assert!(fine(&l));
    }

    #[test]
    fn art_off_the_platen_is_caught_and_brought_back() {
        let (s, i, mut l) = setup(&disc(1800, [200, 30, 40], false), 20.0);
        l.x = 14.0;
        let off = |l: &Layer| check(&s, l, &i, &dye([255; 3])).into_iter().find(|f| f.title.contains("Outside"));
        let f = off(&l).unwrap();
        repair(&f.fix[0].1, &s, &mut l, &i);
        assert!(off(&l).is_none());
        assert_eq!(l.width, 20.0, "moving was enough");
        l.width = 60.0;
        let mut free = l.clone();
        repair(&Fix::Fit, &s, &mut l, &i);
        assert!(off(&l).is_none());
        let all_over = off(&free).unwrap().fix.pop().unwrap().1;
        repair(&all_over, &s, &mut free, &i);
        assert!(off(&free).is_none() && free.width == 60.0, "printed before sewing, there is no box to leave");
    }

    #[test]
    fn empty_art_says_so_and_nothing_panics() {
        let (s, i, l) = setup(&RgbaImage::new(50, 50), 20.0);
        assert_eq!(check(&s, &l, &i, &dye([255; 3]))[0].title, "Nothing to print");
        let mug = Item::new(find("mug").unwrap());
        let (s, _, _) = setup(&disc(300, [1, 2, 3], false), 5.0);
        let l = mug.place("a", 1.0, s.visible, &mug.product().areas[0]);
        check(&s, &l, &mug, &mug.color);
    }
}
