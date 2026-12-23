//! Designs hoodies: a small network that has practised decides what to draw, and [`kit`] draws it. See `docs/designer.md`.

mod face;
mod kit;
mod pen;

use crate::print::hex;
use crate::products::Method;
use crate::project::{Dye, Item, Layer};
use glam::{Vec2, Vec3, vec2};
use kit::{Inks, Kit, Manner, Place, Rgb, mix};
use pen::Pen;
pub(crate) use pen::Rng;
use std::sync::LazyLock;

/// What a hoodie can be about. The first [`SCENES`] go all the way round; the rest are single things.
/// The last ones, from [`BACKS`] on, are only ever large on the back.
pub const IDEAS: [&str; 25] = [
    "Hills",
    "Mountain",
    "Sea",
    "Map",
    "Wind",
    "Reeds",
    "Moon",
    "Branch",
    "Peonies",
    "Koi",
    "Moth",
    "Snake",
    "Cranes",
    "Lily",
    "Swallow",
    "Planets",
    "Garland",
    "Lotus",
    "Iris",
    "Butterflies",
    "Flock",
    "Wings",
    "Eyes",
    "Sun",
    "Face",
];
const SCENES: u8 = 6;
const BACKS: u8 = 13;
pub const TONES: [&str; 3] = ["Dark", "Faded", "Pale"];

/// Everything there is to decide, and between how many options. The first [`ASKED`] are for the person to say.
pub const FIELDS: [(&str, usize); 14] = [
    ("idea", IDEAS.len()),
    ("tone", TONES.len()),
    ("patches", 2),
    ("cloth", 6),
    ("ink", 3),
    ("accent", ACCENTS.len()),
    ("place", 3),
    ("behind", 4),
    ("rise", BINS),
    ("scale", BINS),
    ("fine", BINS),
    ("heavy", BINS),
    ("big", BINS),
    ("dots", 3),
];
pub const ASKED: usize = 3;
/// Amounts are decided in steps, and are anywhere within them.
const BINS: usize = 8;
/// How many sizes of dot there are.
const STEPS: usize = 12;

pub type Plan = [u8; FIELDS.len()];
/// What someone asks for. What is left open is anyone's guess.
pub type Wish = [Option<u8>; ASKED];

/// The cloth keeps quiet, so that what is on it need not shout: six dark, six faded and six pale.
const CLOTHS: [[(&str, Rgb); 6]; 3] = [
    [
        ("Soot", [0x20, 0x1F, 0x1F]),
        ("Ink", [0x1A, 0x20, 0x2B]),
        ("Pine", [0x1D, 0x28, 0x23]),
        ("Oxblood", [0x37, 0x1C, 0x1F]),
        ("Umber", [0x30, 0x24, 0x1B]),
        ("Dusk", [0x2A, 0x23, 0x2E]),
    ],
    [
        ("Slate", [0x40, 0x48, 0x50]),
        ("Lichen", [0x4C, 0x50, 0x43]),
        ("Clay", [0x63, 0x4D, 0x41]),
        ("Mulberry", [0x4E, 0x3D, 0x46]),
        ("Pewter", [0x54, 0x53, 0x52]),
        ("Faded indigo", [0x3E, 0x44, 0x53]),
    ],
    [
        ("Bone", [0xCE, 0xC7, 0xB8]),
        ("Ash", [0xB0, 0xAE, 0xA9]),
        ("Fog", [0xA6, 0xA9, 0xAA]),
        ("Dry sage", [0xA2, 0xA4, 0x96]),
        ("Sand", [0xBC, 0xAF, 0x99]),
        ("Mushroom", [0xB2, 0xA0, 0x95]),
    ],
];
/// Deep, but colours all the same: rust, old gold, blood, verdigris, ink blue, dried rose and cobalt.
pub(crate) const ACCENTS: [Rgb; 7] = [
    [0xA2, 0x47, 0x2E],
    [0xB4, 0x89, 0x46],
    [0x98, 0x2E, 0x2B],
    [0x4C, 0x78, 0x6E],
    [0x4C, 0x66, 0x84],
    [0xA0, 0x66, 0x5E],
    [0x2C, 0x48, 0x88],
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
    let (heavy, big) = (0.9 + 0.7 * amount("heavy"), amount("big"));
    let (idea, tone) = (plan[0], of("tone"));
    let (name, cloth) = CLOTHS[tone][of("cloth")];

    // Bone or coal, whichever shows, and one colour: in a few places, or all through the subject, or as the only ink.
    let pole = if tone == 2 { COAL } else { BONE };
    let spice = ACCENTS[of("accent")];
    let rich = mix(spice, pole, [0.0, 0.12, 0.2][tone]);
    let inks = || match of("ink") {
        0 => Inks { cloth, line: pole, accent: rich, body: pole, mark: rich, ground: rich },
        1 => Inks { cloth, line: pole, accent: rich, body: rich, mark: pole, ground: mix(cloth, pole, 0.16) },
        _ => {
            let line = mix(rich, pole, [0.3, 0.4, 0.45][tone]);
            let accent = if tone == 2 { rich } else { pole };
            Inks { cloth, line, accent, body: line, mark: pole, ground: mix(cloth, rich, 0.4) }
        }
    };
    let fresh = |rng: &mut Rng, wide: f32| {
        Kit::new(Pen::new(SHEET.0, SHEET.1), Rng::new(rng.below(1 << 40) as u64), inks(), how, wide)
    };
    let mut prints = vec![];
    // What is only on the back has a chance of its own, so that nothing there can change the front.
    let mut own = Rng::new(seed ^ 0xBAC4);
    let film = |k: &Kit, area: &'static str, turned: bool| {
        let (svg, lo, hi) = k.pen.done(turned)?;
        Some(Print { svg, area, method: Method::AllOver, at: (lo + hi) / 2.0, size: hi - lo, angle: 0.0 })
    };

    let behind = of("behind");
    if idea < SCENES && behind == 0 {
        // The back is the front seen in a mirror, so that they meet at the side seams.
        let mut k = fresh(&mut rng, heavy * (0.21 - 0.06 * how.fine));
        let all = Place { lo: SHEET.0, hi: SHEET.1, top: 42.0 - 30.0 * how.rise, low: HEM, unit: 1.0 };
        scene(&mut k, idea, all);
        prints.extend([film(&k, "Front", false), film(&k, "Back", true)]);
        // On the back there is something in the air as well.
        let mut k = fresh(&mut own, heavy * 0.12);
        k.aloft(of("place"), all.top, idea == 1);
        prints.push(film(&k, "Back", false));
    } else {
        // Large on the back, or on the front, where the pocket leaves less room.
        let front = of("place") == 2 && idea < BACKS;
        let size = if front { 23.0 + 6.0 * big } else { 36.0 + 14.0 * big };
        let mut k = fresh(&mut rng, heavy * (0.1 + size * 0.001 - 0.03 * how.fine));
        let on = if front { behind.min(2) } else { behind };
        // On the back it may be in dots, or in squares, instead of solid.
        let dots = if front { 0 } else { of("dots") };
        k.tones = if dots == 0 { 3 } else { 14 };
        single(&mut k, idea, on, vec2(0.0, if front { 9.0 } else { 7.0 } + size * 0.5), size);
        let large = film(&k, if front { "Front" } else { "Back" }, false);
        prints.push(if dots == 0 { large } else { large.and_then(|p| screen(p, &inks(), dots == 2, how.fine)) });
        // The same again, small: over the heart, or below the neck if the large one is on the front.
        let small = if idea == 16 { 8 } else { idea };
        if front {
            let mut k = fresh(&mut own, 0.06);
            single(&mut k, small, on, vec2(0.0, 14.0), 11.0);
            prints.push(film(&k, "Back", false));
        }
        if of("place") == 0 {
            let mut k = fresh(&mut rng, 0.055);
            single(&mut k, small, behind.min(2), vec2(9.0, 13.5), 8.0);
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

/// One thing by itself, with nothing, a disc or a panel behind it, or cut into a panel. A scene is seen through a window.
fn single(k: &mut Kit, idea: u8, behind: usize, at: Vec2, size: f32) {
    if idea < SCENES {
        let through = k.window(at, size, behind == 1);
        scene(k, idea, through);
        return k.pen.free();
    }
    match behind {
        _ if [6, 15, 16, 22, 23].contains(&idea) => {}
        // A panel would swallow them.
        3 if idea == 21 => {}
        // Cut out of a panel, light and dark would change places on a face.
        1.. if idea == 24 => {
            k.hush();
            k.backing(at, size, behind == 1);
        }
        0 => {}
        3 => return cut(k, idea, at, size),
        _ => k.backing(at, size, behind == 1),
    }
    subject(k, idea, at, size);
}

/// In one ink across a solid panel, which turns it inside out: ink on cloth beside the panel, and cloth on ink within it.
fn cut(k: &mut Kit, idea: u8, at: Vec2, size: f32) {
    // So much of one colour at once has to be deeper.
    let (ink, cloth) = (mix(k.inks.accent, COAL, 0.14), k.inks.cloth);
    let flat = |cloth, ink| Inks { cloth, line: ink, accent: ink, body: ink, mark: mix(cloth, ink, 0.5), ground: ink };
    let half = vec2(size * 0.25, size * 0.48);
    let (panel, sheet) = (kit::block(at - half, at + half), kit::block(SHEET.0, SHEET.1));
    k.pen.fill(std::slice::from_ref(&panel), &hex(ink));
    // Drawn twice, by the same chance.
    let again = k.rng.clone();
    for (inks, shapes) in [(flat(cloth, ink), vec![sheet, panel.clone()]), (flat(ink, cloth), vec![panel])] {
        (k.inks, k.rng) = (inks, again.clone());
        k.pen.within(&shapes);
        subject(k, idea, at, size);
        k.pen.free();
    }
}

fn subject(k: &mut Kit, idea: u8, at: Vec2, size: f32) {
    match idea {
        6 => k.moon(at, size),
        7 => k.branch(at, size),
        8 => k.peonies(at, size),
        9 => k.koi(at, size),
        10 => k.moth(at, size),
        11 => k.snake(at, size),
        12 => k.cranes(at, size),
        13 => k.lily(at, size),
        14 => k.swallow(at, size),
        15 => k.planets(at, size),
        16 => k.garland(size),
        17 => k.lotus(at, size),
        18 => k.iris(at, size),
        19 => k.butterflies(at, size),
        20 => k.flock(at, size),
        21 => k.wings(at, size),
        22 => k.eyes(at, size),
        23 => k.day(at, size, k.tones),
        _ => k.face(at, size, k.tones),
    }
}

/// The same picture in dots, each as large as its ink is strong there, or in squares of an even size.
fn screen(from: Print, inks: &Inks, square: bool, fine: f32) -> Option<Print> {
    const ACROSS: usize = 6;
    let pitch = if square { 0.85 - 0.3 * fine } else { 0.6 - 0.2 * fine };
    let (lo, scale) = (from.at - from.size / 2.0, ACROSS as f32 / pitch);
    let img = crate::art::read_svg(from.svg.as_bytes(), None, (from.size.x * scale).round() as u32).ok()?;
    let (w, h) = img.dimensions();
    let paper = Vec3::from(inks.cloth.map(f32::from));
    let mut pots: Vec<Rgb> = vec![inks.line, inks.body, inks.mark, inks.accent, inks.ground];
    pots.sort_unstable();
    pots.dedup();
    pots.retain(|c| paper.distance(Vec3::from(c.map(f32::from))) > 30.0);
    let mut pen = Pen::new(SHEET.0, SHEET.1);
    // By ink and by size, so that each pair is written down once.
    let mut marks = vec![vec![]; pots.len() * STEPS];
    let across = if square { Vec2::X } else { Vec2::splat(std::f32::consts::FRAC_1_SQRT_2) };
    let far = (from.size.length() / pitch) as i32 + 2;
    for (i, j) in (-far..=far).flat_map(|i| (-far..=far).map(move |j| (i, j))) {
        let p = from.size / 2.0 + (across * i as f32 + across.perp() * j as f32) * pitch;
        if p.cmplt(Vec2::ZERO).any() || p.cmpgt(from.size).any() {
            continue;
        }
        // What is there on the average, on the cloth.
        let (mut sum, half) = (Vec3::ZERO, ACROSS as i32 / 2);
        for (dx, dy) in (-half..half).flat_map(|x| (-half..half).map(move |y| (x, y))) {
            let (x, y) = ((p.x * scale) as i32 + dx, (p.y * scale) as i32 + dy);
            if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                let c = img.get_pixel(x as u32, y as u32).0;
                sum += (Vec3::new(c[0].into(), c[1].into(), c[2].into()) - paper) * (f32::from(c[3]) / 255.0);
            }
        }
        let seen = sum / (ACROSS * ACROSS) as f32;
        let fit = |c: &Rgb| {
            let way = Vec3::from(c.map(f32::from)) - paper;
            let t = (seen.dot(way) / way.length_squared()).clamp(0.0, 1.0);
            (seen.distance(way * t), t)
        };
        let best = pots.iter().map(fit).enumerate().min_by(|a, b| a.1.0.total_cmp(&b.1.0));
        if let Some((pot, (_, t))) = best {
            let step = (t * STEPS as f32) as usize;
            if step > 0 {
                marks[pot * STEPS + step.min(STEPS) - 1].push(lo + p);
            }
        }
    }
    for (i, spots) in marks.iter().enumerate() {
        let (ink, t) = (pots[i / STEPS], (i % STEPS + 1) as f32 / STEPS as f32);
        if square {
            pen.dots(spots, pitch * 0.86, true, &hex(mix(inks.cloth, ink, t.powf(0.8))));
        } else {
            // Neighbours meet where the ink is solid.
            pen.dots(spots, pitch * 1.22 * t.sqrt(), false, &hex(ink));
        }
    }
    let (svg, lo, hi) = pen.done(false)?;
    Some(Print { svg, at: (lo + hi) / 2.0, size: hi - lo, ..from })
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
            let line = if sewn { thread } else { ink };
            let inks = Inks { cloth: base, line, accent: spice, body: line, mark: spice, ground: base };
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
pub(crate) const INPUTS: usize = STARTS[FIELDS.len()];
const INPUT: usize = INPUTS + FIELDS.len();
const HIDDEN: usize = 96;
pub(crate) const STARTS: [usize; FIELDS.len() + 1] = {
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
    let mut rest = &LEARNED[..];
    let [first, second, last] = LAYERS.map(|(from, to)| {
        let (weights, more) = rest.split_at(from * to);
        let (add, more) = more.split_at(to);
        rest = more;
        (weights, add)
    });
    let bend = |v: f32| v / (1.0 + (-v).exp());
    // What goes in is all 0 but for a few 1s, so the first layer only adds up those; and of what comes out only what is
    // asked for is worked out. Hundreds of designs are thought of for each that is drawn.
    let ones: [usize; FIELDS.len()] = std::array::from_fn(|i| STARTS[i] + usize::from(plan[i]));
    let x: [f32; HIDDEN] = std::array::from_fn(|i| {
        let row = &first.0[i * INPUT..][..INPUT];
        bend(first.1[i] + row[INPUTS + next] + ones[..next].iter().map(|o| row[*o]).sum::<f32>())
    });
    let through = |(weights, add): (&[f32], &[f32]), x: &[f32; HIDDEN], i: usize| {
        dot(&weights[i * HIDDEN..][..HIDDEN], x) + add[i]
    };
    let y: [f32; HIDDEN] = std::array::from_fn(|i| bend(through(second, &x, i)));
    (STARTS[next]..STARTS[next + 1]).map(|i| through(last, &y, i)).collect()
}

/// Sixteen at a time, as a processor likes it. All that is multiplied like this is as long as a few times sixteen.
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    debug_assert!(a.len() == b.len() && a.len().is_multiple_of(16));
    let mut sums = [0.0; 16];
    for (a, b) in a.chunks_exact(16).zip(b.chunks_exact(16)) {
        for i in 0..16 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum()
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
    fn dots_cover_what_the_picture_did_and_leave_the_front_alone() {
        let place = FIELDS.iter().position(|f| f.0 == "dots").unwrap();
        for idea in [8, 24] {
            let mut plan = guess([Some(idea), Some(0), Some(0)], 3);
            (plan[6], plan[7]) = (0, 0);
            let mut of = |dots: u8| {
                plan[place] = dots;
                let work = draw(&plan, 3);
                let back = work.prints.iter().find(|p| p.area == "Back").unwrap();
                let front = work.prints.iter().find(|p| p.area == "Front").unwrap();
                assert!(back.svg.len() < 1_500_000, "{} bytes", back.svg.len());
                (back.at, back.size, front.svg.clone())
            };
            let solid = of(0);
            for dots in [1, 2] {
                let (at, size, front) = of(dots);
                assert!((at - solid.0).length() < 1.5 && (size - solid.1).length() < 2.5, "{size} from {}", solid.1);
                assert!(front == solid.2);
            }
        }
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
