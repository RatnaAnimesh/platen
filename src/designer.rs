//! Designs hoodies: a small network that has practised decides what to draw, and [`kit`] draws it. See `docs/designer.md`.

mod kit;
mod pen;

use crate::products::Method;
use crate::project::{Dye, Item, Layer};
use glam::{Vec2, vec2};
use kit::{Inks, Kit, Manner, Place, Rgb, mix};
use pen::{Pen, Rng};
use std::sync::LazyLock;

/// What a hoodie can be about. The first [`SCENES`] go all the way round; the rest are single things.
pub const IDEAS: [&str; 13] =
    ["Hills", "Mountain", "Sea", "Map", "Wind", "Reeds", "Moon", "Branch", "Peonies", "Koi", "Moth", "Snake", "Cranes"];
const SCENES: u8 = 6;
pub const TONES: [&str; 3] = ["Dark", "Faded", "Pale"];

/// Everything there is to decide, and between how many options. The first [`ASKED`] are for the person to say.
pub const FIELDS: [(&str, usize); 13] = [
    ("idea", IDEAS.len()),
    ("tone", TONES.len()),
    ("patches", 2),
    ("cloth", 6),
    ("ink", 3),
    ("accent", ACCENTS.len()),
    ("place", 3),
    ("behind", 3),
    ("rise", BINS),
    ("scale", BINS),
    ("fine", BINS),
    ("faint", BINS),
    ("big", BINS),
];
pub const ASKED: usize = 3;
/// Amounts are decided in steps, and are anywhere within them.
const BINS: usize = 8;

pub type Plan = [u8; FIELDS.len()];
/// What someone asks for. What is left open is anyone's guess.
pub type Wish = [Option<u8>; ASKED];

/// Cloth in quiet colours: six dark, six faded and six pale.
const CLOTHS: [[(&str, Rgb); 6]; 3] = [
    [
        ("Soot", [0x20, 0x1F, 0x1F]),
        ("Ink", [0x1B, 0x21, 0x2B]),
        ("Pine", [0x1E, 0x27, 0x23]),
        ("Oxblood", [0x35, 0x1E, 0x20]),
        ("Umber", [0x2D, 0x25, 0x1F]),
        ("Dusk", [0x2A, 0x24, 0x2D]),
    ],
    [
        ("Slate", [0x46, 0x4F, 0x58]),
        ("Lichen", [0x55, 0x5A, 0x4C]),
        ("Clay", [0x6B, 0x56, 0x4B]),
        ("Mulberry", [0x56, 0x45, 0x4D]),
        ("Pewter", [0x5E, 0x5D, 0x5B]),
        ("Faded indigo", [0x46, 0x4B, 0x57]),
    ],
    [
        ("Bone", [0xC4, 0xBC, 0xAC]),
        ("Ash", [0xA3, 0xA1, 0x9C]),
        ("Fog", [0x98, 0x9D, 0x9F]),
        ("Dry sage", [0x93, 0x96, 0x89]),
        ("Sand", [0xB0, 0xA3, 0x8F]),
        ("Mushroom", [0xA6, 0x97, 0x8E]),
    ],
];
const ACCENTS: [Rgb; 6] = [
    [0x8A, 0x50, 0x40],
    [0x98, 0x7E, 0x54],
    [0x62, 0x72, 0x6C],
    [0x62, 0x6A, 0x73],
    [0x92, 0x6E, 0x6B],
    [0x74, 0x78, 0x5E],
];
const BONE: Rgb = [0xE4, 0xDD, 0xCE];
const COAL: Rgb = [0x22, 0x21, 0x22];

/// The sheet a hoodie is drawn on: x from the middle of the body, y down, with the hem at [`HEM`]. Sleeves and hood fit too.
const SHEET: (Vec2, Vec2) = (vec2(-100.0, -52.0), vec2(100.0, 78.0));
const HEM: f32 = 60.0;

/// One film, and where it goes.
pub struct Print {
    pub svg: String,
    pub area: &'static str,
    pub method: Method,
    /// Its middle, cm: on the sheet if it is printed all over, or else from the top middle of its area.
    pub at: Vec2,
    pub size: Vec2,
    pub angle: f32,
}

pub struct Work {
    pub cloth: Dye,
    pub prints: Vec<Print>,
}

/// Draw a plan. The same seed gives the same drawing.
pub fn draw(plan: &Plan, seed: u64) -> Work {
    let mut rng = Rng::new(seed);
    let of = |name: &str| FIELDS.iter().position(|f| f.0 == name).map_or(0, |i| usize::from(plan[i]));
    let mut amount = |name: &str| (of(name) as f32 + rng.part()) / BINS as f32;
    let how = Manner { rise: amount("rise"), scale: amount("scale"), fine: amount("fine") };
    let (faint, big) = (amount("faint"), amount("big"));
    let (idea, tone) = (plan[0], of("tone"));
    let (name, cloth) = CLOTHS[tone][of("cloth")];

    // One ink: a shade of the cloth, or nearly bone or coal, or that with some colour in it.
    let pole = if tone == 2 { COAL } else { BONE };
    let spice = ACCENTS[of("accent")];
    let (line, accent) = match of("ink") {
        0 => (mix(cloth, pole, 0.68 - 0.26 * faint), mix(cloth, pole, 0.84 - 0.26 * faint)),
        1 => (mix(cloth, pole, 0.95 - 0.3 * faint), if tone == 1 { mix(spice, pole, 0.25) } else { spice }),
        // Pale cloth takes more of it to show.
        _ => (mix(mix(spice, pole, if tone == 2 { 0.65 } else { 0.45 }), cloth, 0.2 * faint), mix(spice, pole, 0.7)),
    };
    let inks = || Inks { cloth, line, accent };
    let fresh = |rng: &mut Rng, wide: f32| {
        Kit::new(Pen::new(SHEET.0, SHEET.1), Rng::new(rng.below(1 << 40) as u64), inks(), how, wide)
    };
    let mut prints = vec![];
    let film = |k: &Kit, area: &'static str, turned: bool| {
        let (svg, lo, hi) = k.pen.done(turned)?;
        Some(Print { svg, area, method: Method::AllOver, at: (lo + hi) / 2.0, size: hi - lo, angle: 0.0 })
    };

    let behind = of("behind");
    if idea < SCENES && behind == 0 {
        // The back is the front seen in a mirror, so that they meet at the side seams.
        let mut k = fresh(&mut rng, 0.19 - 0.06 * how.fine);
        let all = Place { lo: SHEET.0, hi: SHEET.1, top: 38.0 - 34.0 * how.rise, low: HEM, unit: 1.0 };
        scene(&mut k, idea, all);
        prints.extend([film(&k, "Front", false), film(&k, "Back", true)]);
    } else {
        // Large on the back, or on the front, where the pocket leaves less room.
        let front = of("place") == 2;
        let size = if front { 24.0 + 8.0 * big } else { 36.0 + 14.0 * big };
        let mut k = fresh(&mut rng, 0.09 + size * 0.001 - 0.03 * how.fine);
        single(&mut k, idea, behind, vec2(0.0, if front { 20.0 } else { 7.0 + size * 0.5 }), size);
        prints.push(film(&k, if front { "Front" } else { "Back" }, false));
        if of("place") == 0 {
            // The same again, small, over the heart.
            let mut k = fresh(&mut rng, 0.055);
            single(&mut k, idea, behind, vec2(9.0, 13.5), 8.0);
            prints.push(film(&k, "Front", false));
        }
    }
    let mut prints: Vec<Print> = prints.into_iter().flatten().collect();
    if of("patches") == 1 {
        let front = prints.iter().find(|p| p.area == "Front").map(|p| p.size.x);
        patches(&mut prints, &mut rng, front, tone, of("cloth"), spice);
    }
    Work { cloth: Dye { name: name.into(), rgb: cloth, heather: false }, prints }
}

fn scene(k: &mut Kit, idea: u8, at: Place) {
    match idea {
        0 => k.hills(at),
        1 => k.mountain(at),
        2 => k.sea(at),
        3 => k.map(at),
        4 => k.wind(at),
        _ => k.reeds(at),
    }
}

/// One thing by itself, with nothing, a disc or a panel behind it. A scene is seen through a window of that shape.
fn single(k: &mut Kit, idea: u8, behind: usize, at: Vec2, size: f32) {
    if idea < SCENES {
        let through = k.window(at, size, behind == 1);
        scene(k, idea, through);
        return k.pen.free();
    }
    if behind > 0 && idea != 6 {
        k.backing(at, size, behind == 1);
    }
    match idea {
        6 => k.moon(at, size),
        7 => k.branch(at, size),
        8 => k.peonies(at, size),
        9 => k.koi(at, size),
        10 => k.moth(at, size),
        11 => k.snake(at, size),
        _ => k.cranes(at, size),
    }
}

/// A few scraps of quiet cloth: one on a sleeve, and two on the front, unless there is something `front` cm wide there that
/// they would cover. Then the other sleeve has one.
fn patches(prints: &mut Vec<Print>, rng: &mut Rng, front: Option<f32>, tone: usize, which: usize, spice: Rgb) {
    // Across from what is over the heart.
    let (side, high) = if front.is_some() { (-1.0, false) } else { (rng.sign(), rng.part() < 0.5) };
    let mut put = |area, at: Vec2, half: Vec2, angle: f32, n: usize| {
        // Never far from the cloth they are sewn to: one step lighter or darker.
        let from = if tone == 1 { [0, 2, 0][n] } else { 1 };
        let cloth = CLOTHS[tone][which].1;
        let (_, base) = CLOTHS[from][(which + 1 + 2 * n + rng.below(2)) % 6];
        let ink = mix(if from == 2 { COAL } else { BONE }, spice, 0.25);
        // Thread that shows on the patch and on what it is sewn to.
        let off = |c: Rgb| base[1].abs_diff(c[1]).min(cloth[1].abs_diff(c[1]));
        let thread = if off(BONE) > off(COAL) { BONE } else { COAL };
        let spare = 1.0;
        for sewn in [false, true] {
            let (lo, hi) = (-half - spare, half + spare);
            let inks = Inks { cloth: base, line: if sewn { thread } else { ink }, accent: spice };
            let seed = Rng::new(rng.below(1 << 40) as u64);
            let mut k = Kit::new(Pen::new(lo, hi), seed, inks, Manner { rise: 0.5, scale: 0.5, fine: 0.5 }, 0.065);
            if sewn {
                k.stitches(half)
            } else {
                k.scrap(half, (n + which) % 6)
            }
            if let Some((svg, lo, hi)) = k.pen.done(false) {
                let method = if sewn { Method::Embroidery } else { Method::Dtf };
                let off = Vec2::from_angle(angle.to_radians()).rotate((lo + hi) / 2.0);
                prints.push(Print { svg, area, method, at: at + off, size: hi - lo, angle });
            }
        }
    };
    let sleeves = if side > 0.0 { ["Left sleeve", "Right sleeve"] } else { ["Right sleeve", "Left sleeve"] };
    put(sleeves[1], vec2(0.0, 9.0), vec2(2.7, 3.6), 2.0, 2);
    if front.is_none_or(|w| w < 12.0) {
        let at = vec2(side * 9.4, if high { 12.0 } else { 21.6 });
        put("Front", at, vec2(3.5, 4.3), 3.0 * side, 0);
        put("Front", at + vec2(side * -4.6, 2.7), vec2(3.0, 2.9), -5.0 * side, 1);
    } else {
        put(sleeves[0], vec2(0.0, 17.0), vec2(2.8, 3.2), -3.0, 0);
    }
}

impl Work {
    /// The side with most on it.
    pub fn side(&self) -> &'static str {
        let most = self.prints.iter().max_by(|a, b| a.size.element_product().total_cmp(&b.size.element_product()));
        most.map_or("Front", |p| p.area)
    }

    /// Put it on something to wear. `file` gives each film the name it goes by.
    pub fn dress(&self, item: &mut Item, mut file: impl FnMut(usize) -> String) {
        item.color = self.cloth.clone();
        item.lineup = vec![self.cloth.clone()];
        item.layers.clear();
        for (i, p) in self.prints.iter().enumerate() {
            let Some(area) = item.product().area(p.area) else { continue };
            let aspect = p.size.y / p.size.x;
            // Prints hang from the top of their area, which is as far above the hem as the pattern says. A patch is moved up,
            // with its stitches, where a sleeve is short.
            let down = if p.method == Method::AllOver {
                area.top.y - HEM
            } else {
                let sewn = self.prints.iter().filter(|o| o.area == p.area && o.method != Method::AllOver);
                let low = sewn.map(|o| o.at.y + o.size.y * 0.55).fold(0.0, f32::max);
                (area.size(item.large).y - low).min(0.0)
            };
            item.layers.push(Layer {
                x: p.at.x,
                y: p.at.y + down,
                width: p.size.x,
                angle: p.angle,
                method: p.method,
                ..item.place(&file(i), aspect, [0.0, 0.0, 1.0, 1.0], area)
            });
        }
    }
}

/// Whether it is cut the way that is drawn for here. A garment of one's own can be any shape.
pub fn suits(item: &Item) -> bool {
    let p = item.product();
    item.own.is_none()
        && p.methods.contains(&Method::AllOver)
        && ["Front", "Back", "Left sleeve"].iter().all(|a| p.area(a).is_some())
}

// --- What it learned ---------------------------------------------------------------------------

/// Everything decided so far, one place for each option, and which decision is next.
const INPUT: usize = STARTS[FIELDS.len()] + FIELDS.len();
const HIDDEN: usize = 96;
const STARTS: [usize; FIELDS.len() + 1] = {
    let mut out = [0; FIELDS.len() + 1];
    let mut i = 0;
    while i < FIELDS.len() {
        out[i + 1] = out[i] + FIELDS[i].1;
        i += 1;
    }
    out
};
const LAYERS: [(usize, usize); 3] = [(INPUT, HIDDEN), (HIDDEN, HIDDEN), (HIDDEN, STARTS[FIELDS.len()])];

/// `training/design.py` leaves it here: for each layer its weights, a row for each output, and then what is added.
static LEARNED: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let bytes = include_bytes!("../assets/designer.bin");
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
});

/// How much each option appeals to it for decision `next`, given those before it.
fn appeal(plan: &Plan, next: usize) -> Vec<f32> {
    let mut x = vec![0.0; INPUT];
    for i in 0..next {
        x[STARTS[i] + usize::from(plan[i])] = 1.0;
    }
    x[STARTS[FIELDS.len()] + next] = 1.0;
    let mut rest = &LEARNED[..];
    for (n, (from, to)) in LAYERS.into_iter().enumerate() {
        let (weights, more) = rest.split_at(from * to);
        let (add, more) = more.split_at(to);
        rest = more;
        let one = |(row, b): (&[f32], &f32)| b + row.iter().zip(&x).map(|(w, v)| w * v).sum::<f32>();
        let y: Vec<f32> = weights.chunks_exact(from).zip(add).map(one).collect();
        x = if n < 2 { y.iter().map(|v| v / (1.0 + (-v).exp())).collect() } else { y };
    }
    x[STARTS[next]..STARTS[next + 1]].to_vec()
}

/// Think of a design for a wish, and the seed to draw it with.
pub fn think(wish: Wish, seed: u64) -> Plan {
    let mut rng = Rng::new(seed ^ 0x5EED);
    let mut plan = Plan::default();
    for i in 0..FIELDS.len() {
        plan[i] = match wish.get(i) {
            Some(Some(v)) => *v,
            Some(None) => rng.below(FIELDS[i].1) as u8,
            None => {
                let odds: Vec<f32> = appeal(&plan, i).iter().map(|v| v.exp()).collect();
                let mut left = rng.part() * odds.iter().sum::<f32>();
                let hit = odds.iter().position(|o| {
                    left -= o;
                    left < 0.0
                });
                hit.unwrap_or(odds.len() - 1) as u8
            }
        };
    }
    plan
}

/// Any plan at all, as likely as any other.
pub fn guess(wish: Wish, seed: u64) -> Plan {
    let mut rng = Rng::new(seed ^ 0x5EED);
    std::array::from_fn(|i| wish.get(i).copied().flatten().unwrap_or_else(|| rng.below(FIELDS[i].1) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Art;
    use crate::study::{Level, check};
    use rayon::prelude::*;

    #[test]
    fn whatever_it_draws_can_be_printed_on_everything_it_suits() {
        let blanks: Vec<Item> = crate::products::PRODUCTS.iter().map(Item::new).filter(suits).collect();
        assert!(blanks.iter().any(|i| i.product == "hoodie") && !blanks.iter().any(|i| i.product == "mug"));
        (0..IDEAS.len() * TONES.len() * 2).into_par_iter().for_each(|n| {
            let (idea, tone, patches) = (n / 6, n / 2 % 3, n % 2);
            let plan = guess([Some(idea as u8), Some(tone as u8), Some(patches as u8)], n as u64);
            let work = draw(&plan, n as u64);
            assert!(!work.prints.is_empty() && work.prints.len() >= 2 + 4 * patches - 1, "{plan:?}");
            for (i, p) in work.prints.iter().enumerate() {
                let wide = if p.method == Method::AllOver { 1400.0 } else { p.size.x * 60.0 };
                let art = Art::new(crate::art::read_svg(p.svg.as_bytes(), None, wide as u32).unwrap(), true, 1);
                for blank in &blanks {
                    let mut item = blank.clone();
                    work.dress(&mut item, |i| i.to_string());
                    let stop: Vec<_> = check(&art.study, &item.layers[i], &item, &item.color)
                        .into_iter()
                        .filter(|f| f.level == Level::Stop)
                        .map(|f| f.title)
                        .collect();
                    assert!(stop.is_empty(), "{plan:?} on a {}, {} {}: {stop:?}", item.product, p.area, i);
                }
            }
        });
    }

    #[test]
    fn it_does_what_it_is_asked_and_has_ideas_of_its_own() {
        assert_eq!(LEARNED.len(), LAYERS.iter().map(|(from, to)| (from + 1) * to).sum::<usize>());
        let plans: Vec<Plan> = (0..60).map(|seed| think([Some(9), Some(1), None], seed)).collect();
        assert!(plans.iter().all(|p| p[0] == 9 && p[1] == 1), "carp, on faded cloth");
        assert!(plans.iter().all(|p| p.iter().zip(FIELDS).all(|(v, f)| usize::from(*v) < f.1)));
        assert!(plans.iter().any(|p| p[2] == 0) && plans.iter().any(|p| p[2] == 1));
        let different: std::collections::HashSet<_> = plans.iter().collect();
        assert!(different.len() > 30, "{} of 60", different.len());
        assert_eq!(draw(&plans[0], 7).prints[0].svg, draw(&plans[0], 7).prints[0].svg, "the same seed draws the same");
    }
}
