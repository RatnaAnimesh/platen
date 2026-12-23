//! Patterns to start from, drafted from measurements. They are drafted twice, a size apart, and the
//! difference tells every point how far to move from one size to the next.

use super::body::{Body, Form, PEOPLE, WAIST};
use super::cloth::length;
use super::design::{Design, Fabric, Line, Piece, Point, Print, Run, Seam, fabric};
use super::place::Spot;
use super::tools::Pleat;
use crate::products::INCH;
use glam::{Vec2, vec2};

type Curve = [Vec2; 4];

fn straight(a: Vec2, b: Vec2) -> Curve {
    [a, a, b, b]
}

fn flip(c: Curve) -> Curve {
    let m = |p: Vec2| vec2(-p.x, p.y);
    [m(c[3]), m(c[2]), m(c[1]), m(c[0])]
}

/// The points of an outline drawn as curves that follow each other, the last ending where the first starts.
fn points(curves: &[Curve]) -> Vec<Point> {
    let n = curves.len();
    let tidy = |v: Vec2| if v.length() < 1e-4 { Vec2::ZERO } else { v };
    (0..n)
        .map(|i| {
            let before = curves[(i + n - 1) % n];
            let at = curves[i][0];
            Point { before: tidy(before[2] - before[3]), after: tidy(curves[i][1] - at), ..Point::new(at) }
        })
        .collect()
}

fn run(c: Curve) -> f32 {
    let p = Piece::new(0, "", points(&[c, straight(c[3], c[0])]));
    length(&p.line(0))
}

struct Draft(Design);

impl Draft {
    fn add(&mut self, name: &str, curves: &[Curve], spot: Spot, at: Vec2) -> &mut Piece {
        let id = self.0.free_id();
        self.0.pieces.push(Piece { spot, at, ..Piece::new(id, name, points(curves)) });
        self.0.pieces.last_mut().expect("just added")
    }

    fn sew(&mut self, a: (u32, usize), b: (u32, usize)) {
        self.part(a, (0.0, 1.0), b, (1.0, 0.0));
    }

    fn part(&mut self, a: (u32, usize), (from, to): (f32, f32), b: (u32, usize), (start, end): (f32, f32)) {
        let a = Run { piece: a.0, edge: a.1, from, to };
        self.0.seams.push(Seam::new(a, Run { piece: b.0, edge: b.1, from: start, to: end }));
    }

    /// A straight band sewn into a ring: its edges are the bottom, the right end, the top and the left end.
    fn band(&mut self, name: &str, long: f32, deep: f32, spot: Spot, slide: Vec2, at: Vec2) -> u32 {
        let [a, b, c, d] = [vec2(0.0, 0.0), vec2(long, 0.0), vec2(long, deep), vec2(0.0, deep)];
        let p = self.add(name, &[straight(a, b), straight(b, c), straight(c, d), straight(d, a)], spot, at);
        (p.slide, p.fabric) = (slide, 1);
        for e in [0, 2] {
            p.points[e].raw = true;
        }
        let id = p.id;
        self.sew((id, 1), (id, 3));
        id
    }
}

/// Measurements of an upper-body garment, cm, laid flat.
#[derive(Clone, Copy)]
struct Top {
    chest: f32,
    length: f32,
    shoulder: f32,
    shoulder_drop: f32,
    armhole: f32,
    neck: f32,
    neck_front: f32,
    neck_back: f32,
    /// Nothing for a tank top.
    sleeve: f32,
    bicep: f32,
    wrist: f32,
    neck_rib: f32,
    /// Waistband and cuff depth; zero for a plain hem.
    band: f32,
    hood: bool,
}

/// Unisex tee, size L (22 × 30 in body, as in Bella+Canvas 3001's chart).
const TEE: Top = Top {
    chest: 56.0,
    length: 76.0,
    shoulder: 46.5,
    shoulder_drop: 4.8,
    armhole: 22.0,
    neck: 20.0,
    neck_front: 11.5,
    neck_back: 2.4,
    sleeve: 24.0,
    bicep: 20.5,
    wrist: 17.5,
    neck_rib: 1.9,
    band: 0.0,
    hood: false,
};
const LONG: Top = Top { sleeve: 66.0, wrist: 10.5, bicep: 19.5, ..TEE };
const BOXY: Top = Top {
    chest: 63.0,
    length: 73.0,
    shoulder: 58.0,
    shoulder_drop: 6.4,
    armhole: 25.0,
    sleeve: 23.0,
    bicep: 24.0,
    wrist: 21.5,
    neck_rib: 2.4,
    ..TEE
};
const TANK: Top = Top {
    chest: 53.0,
    shoulder: 34.0,
    shoulder_drop: 3.2,
    armhole: 26.0,
    neck: 21.0,
    neck_front: 16.0,
    sleeve: 0.0,
    ..TEE
};
const CREW: Top = Top {
    chest: 60.0,
    length: 67.0,
    shoulder: 52.0,
    shoulder_drop: 5.0,
    armhole: 24.5,
    sleeve: 60.0,
    bicep: 22.5,
    wrist: 13.5,
    neck_front: 10.5,
    neck_rib: 2.6,
    band: 6.5,
    ..TEE
};
const HOODIE: Top = Top { hood: true, neck_front: 10.0, ..CREW };

impl Top {
    /// One size up, as size charts go.
    fn larger(self) -> Self {
        Self {
            chest: self.chest + 2.0 * INCH,
            length: self.length + INCH,
            shoulder: self.shoulder + 2.6,
            armhole: self.armhole + 1.3,
            neck: self.neck + 0.6,
            neck_front: self.neck_front + 0.3,
            sleeve: if self.sleeve > 0.0 { self.sleeve + 1.2 } else { 0.0 },
            bicep: self.bicep + 1.2,
            wrist: self.wrist + 0.6,
            ..self
        }
    }
}

const FRONT: u32 = 1;
const BACK: u32 = 2;
const HEM: usize = 0;
const SIDE_R: usize = 1;
const ARM_R: usize = 2;
const SHOULDER_R: usize = 3;
/// The neckline is in two halves, as a hood is.
const NECK_R: usize = 4;
const NECK_L: usize = 5;
const SHOULDER_L: usize = 6;
const ARM_L: usize = 7;
const SIDE_L: usize = 8;

fn top(t: &Top) -> Design {
    let mut d = Draft(Design::default());
    let half = t.chest / 2.0;
    for (name, drop, spot, side) in [("front", t.neck_front, Spot::Front, -1.0), ("back", t.neck_back, Spot::Back, 1.0)]
    {
        let len = t.length;
        let neck = vec2(t.neck / 2.0, len);
        let tip = vec2(t.shoulder / 2.0, len - t.shoulder_drop);
        let under = vec2(half, len - t.shoulder_drop - t.armhole);
        // Straight down from the shoulder, then scooping out to the underarm.
        let arm =
            [under, under + vec2(-(half - t.shoulder / 2.0) * 1.05, 0.6), tip + vec2(-1.6, -t.armhole * 0.55), tip];
        let low = vec2(0.0, len - drop);
        let throat = [neck, neck + vec2(-0.6, -drop * 0.62), low + vec2(t.neck * 0.30, 0.0), low];
        let (seam, shoulder) = (straight(vec2(half, 0.0), under), straight(tip, neck));
        let p = d.add(
            name,
            &[
                straight(vec2(-half, 0.0), vec2(half, 0.0)),
                seam,
                arm,
                shoulder,
                throat,
                flip(throat),
                flip(shoulder),
                flip(arm),
                flip(seam),
            ],
            spot,
            vec2(side * (half + 3.0), 0.0),
        );
        p.even = true;
        let print = |name: &str, top: Vec2, w: f32, h: f32, inside| Print {
            name: name.into(),
            top,
            size: vec2(w, h) * INCH,
            inside,
        };
        // As far below the collar as a printer's platen reaches.
        let room = if t.band > 0.0 { len - 14.0 } else { len };
        if side < 0.0 {
            p.prints.push(print("Front", vec2(0.0, len - drop - 6.0), 12.0, if t.hood { 11.0 } else { 16.0 }, false));
        } else {
            p.prints.push(print("Back", vec2(0.0, len - 11.0), 12.0, (room - 18.0).min(40.0) / INCH, false));
            p.prints.push(print("Neck label", vec2(0.0, len - drop - 2.0), 3.0, 3.0, true));
        }
    }
    d.sew((FRONT, SIDE_R), (BACK, SIDE_L));
    d.sew((FRONT, SIDE_L), (BACK, SIDE_R));
    d.sew((FRONT, SHOULDER_R), (BACK, SHOULDER_L));
    d.sew((FRONT, SHOULDER_L), (BACK, SHOULDER_R));
    if t.sleeve > 0.0 {
        sleeves(t, &mut d);
    }

    let neck = [FRONT, BACK].map(|p| d.0.piece(p).map_or(0.0, |p| p.length(NECK_R)));
    if t.hood {
        hood(t, neck, &mut d);
    } else {
        // The rib is cut shorter than the neckline so that it pulls in and lies flat.
        let cut = neck.map(|l| l * 2.0 * 0.88);
        let long = cut[0] + cut[1];
        // Starts over the wearer's right shoulder and runs across the front first.
        let at = vec2(-long / 2.0, t.length + 6.0);
        let r = d.band("collar", long, t.neck_rib, Spot::Neck, vec2(long / 4.0, 0.0), at);
        let f = cut[0] / long;
        for (piece, from, to) in [(FRONT, 0.0, f), (BACK, f, 1.0)] {
            let mid = (from + to) / 2.0;
            d.part((r, 0), (from, mid), (piece, NECK_L), (1.0, 0.0));
            d.part((r, 0), (mid, to), (piece, NECK_R), (1.0, 0.0));
        }
    }
    if t.band > 0.0 {
        let long = t.chest * 0.84 * 2.0;
        let slide = vec2(long / 4.0, -t.length - WAIST);
        let b = d.band("waistband", long, t.band, Spot::Waist, slide, vec2(-long / 2.0, -t.band - 4.0));
        // The top of a band runs right to left.
        d.part((b, 2), (1.0, 0.5), (FRONT, HEM), (0.0, 1.0));
        d.part((b, 2), (0.5, 0.0), (BACK, HEM), (0.0, 1.0));
        d.0.fabrics[0] = fabric("Fleece 320");
    }
    d.0
}

/// Half the top of a sleeve that is `w` wide to either side, from under the arm to the shoulder.
fn cap_of(w: f32, sleeve: f32, cap: f32) -> Curve {
    let (under, top) = (vec2(w, sleeve - cap), vec2(0.0, sleeve));
    [under, under + vec2(-w * 0.42, 0.4), top + vec2(w * 0.52, 0.0), top]
}

fn sleeves(t: &Top, d: &mut Draft) {
    // Raise the cap until its curve is as long as the armhole it is sewn into.
    let armhole = d.0.piece(FRONT).map_or(0.0, |p| p.length(ARM_R));
    let w = t.bicep;
    let cap_for = |cap: f32| cap_of(w, t.sleeve, cap);
    let (mut lo, mut hi) = (0.5, t.sleeve - 2.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if run(cap_for(mid)) < armhole { lo = mid } else { hi = mid }
    }
    // The cap starts level with the shoulder tip, however far the shoulder drops down the arm.
    let (joint, [axis, _]) = d.0.body.arm();
    let up = -(vec2(t.shoulder / 2.0, -t.shoulder_drop) - joint.truncate()).dot(axis.truncate());
    let (cap, under) = (cap_for(lo), straight(vec2(t.wrist, 0.0), vec2(w, t.sleeve - lo)));
    let hem = straight(vec2(-t.wrist, 0.0), vec2(t.wrist, 0.0));
    let away = vec2(t.chest + w + 9.0, 0.0);
    let at = away + vec2(0.0, t.length - t.shoulder_drop - t.sleeve);
    let p = d.add("left sleeve", &[hem, under, cap, flip(cap), flip(under)], Spot::LeftArm, at);
    (p.slide.y, p.even) = (up, true);
    let l = p.id;
    d.sew((l, 1), (l, 4));
    let r = d.0.copy(l, true).expect("it was just added");
    let long = t.sleeve > 40.0;
    let size = if long { vec2(3.0, 14.0) } else { vec2(3.5, 3.5) } * INCH;
    let top = vec2(0.0, if long { t.sleeve - 21.0 } else { t.sleeve / 2.0 });
    for (i, name) in [(l, "Left sleeve"), (r, "Right sleeve")] {
        let p = d.0.piece_mut(i).expect("it was just added");
        p.prints.push(Print { name: name.into(), top, size, inside: false });
        p.at = if i == l { at } else { at - away * 2.0 };
    }
    // Seen from outside, the wearer's left sleeve has its front half on the left. On the right one, its
    // mirror image, edge n has become edge 4 - n.
    d.sew((FRONT, ARM_R), (l, 3));
    d.sew((BACK, ARM_L), (l, 2));
    d.sew((FRONT, ARM_L), (r, 1));
    d.sew((BACK, ARM_R), (r, 2));
    if t.band > 0.0 {
        let long = t.wrist * 0.74 * 2.0;
        let at = at + vec2(-long / 2.0, -t.band - 2.0);
        let c = d.band("left cuff", long, t.band, Spot::LeftArm, vec2(0.0, up - t.sleeve), at);
        let m = d.0.copy(c, true).expect("it was just added");
        d.0.piece_mut(m).expect("it was just added").at = at - away * 2.0 + vec2(long, 0.0);
        d.sew((l, 0), (c, 2));
        d.sew((r, 4), (m, 1));
    }
}

/// Two mirrored side panels, joined over the crown, sewn to the neckline from centre front to back; and a pocket.
fn hood(t: &Top, [f, b]: [f32; 2], d: &mut Draft) {
    let (height, deep) = (36.0, 25.0);
    // Side view with the face toward -x for the wearer's left side, seen from outside.
    let (face, brow, nape) = (vec2(-f, 0.0), vec2(-f + 1.5, height), vec2(b, 0.0));
    let outline = [
        straight(face, vec2(0.0, 0.0)),
        straight(vec2(0.0, 0.0), nape),
        [nape, vec2(b + 5.0, height * 0.45), vec2(deep * 0.55, height + 1.5), brow],
        straight(brow, face),
    ];
    let l = d.add("hood left", &outline, Spot::LeftHead, vec2(24.0, t.length + 14.0)).id;
    let r = d.0.copy(l, true).expect("it was just added");
    d.0.piece_mut(r).expect("it was just added").at = vec2(-24.0, t.length + 14.0);
    // On the mirror image the edges are numbered the other way round.
    d.sew((FRONT, NECK_R), (l, 0));
    d.sew((BACK, NECK_L), (l, 1));
    d.sew((FRONT, NECK_L), (r, 3));
    d.sew((BACK, NECK_R), (r, 2));
    d.sew((l, 2), (r, 1));

    let (top, low, y0, y1) = (11.5, 17.5, 1.8, 20.5);
    let corners = [(-low, y0), (low, y0), (low, 6.0), (top, y1), (-top, y1), (-low, 6.0)].map(|(x, y)| vec2(x, y));
    let shape: Vec<Curve> = (0..6).map(|i| straight(corners[i], corners[(i + 1) % 6])).collect();
    let front = d.0.piece_mut(FRONT).expect("there is a front");
    front.lines.push(Line { points: points(&shape), closed: true, hole: false });
    let on = front.points.len();
    let p = d.add("pocket", &shape, Spot::Front, vec2(-t.chest / 2.0 - 3.0, -t.band - 30.0));
    (p.slide.y, p.out, p.even) = (y1 - t.length, 1.6, true);
    let p = p.id;
    for e in [0, 1, 3, 5] {
        d.part((p, e), (0.0, 1.0), (FRONT, on + e), (0.0, 1.0));
    }
}

/// Measurements of trousers, cm.
#[derive(Clone, Copy)]
struct Legs {
    hips: f32,
    rise: f32,
    inseam: f32,
    hem: f32,
    cuff: f32,
}

const JOGGERS: Legs = Legs { hips: 112.0, rise: 33.0, inseam: 55.0, hem: 32.0, cuff: 6.5 };
const SHORTS: Legs = Legs { hips: 116.0, rise: 32.0, inseam: 20.0, hem: 64.0, cuff: 0.0 };

fn legs(t: &Legs) -> Design {
    let mut d = Draft(Design { body: Body { arms: 45.0, ..Body::default() }, ..Design::default() });
    let mut ids = vec![];
    for (name, wide, fork, back, spot, at) in [
        ("left front", t.hips / 4.0 - 1.0, t.hips / 18.0, 0.0, Spot::LeftLegFront, 8.0),
        ("right back", t.hips / 4.0 + 1.0, t.hips / 11.0, 3.0, Spot::RightLegBack, 60.0),
    ] {
        // The middle of the body at x = 0 and the side on the right, as both of these are seen from outside.
        let (mid, hem) = ((wide - fork) / 2.0, t.hem / 4.0 + if back > 0.0 { 1.0 } else { -1.0 });
        let top = t.inseam + t.rise;
        let (inside, outside) = (vec2(mid - hem, 0.0), vec2(mid + hem, 0.0));
        let (hip, waist) = (vec2(wide, t.inseam), vec2(wide - 1.0, top));
        let (centre, turn, crotch) =
            (vec2(back * 0.6, top + back), vec2(0.0, t.inseam + t.rise * 0.36), vec2(-fork, t.inseam));
        let p = d.add(
            name,
            &[
                straight(inside, outside),
                [outside, outside.lerp(hip, 0.35), hip - vec2(0.0, t.inseam * 0.25), hip],
                straight(hip, waist),
                straight(waist, centre),
                straight(centre, turn),
                [turn, turn - vec2(0.0, t.rise * 0.22), crotch + vec2(fork * 0.6, 0.4), crotch],
                [crotch, crotch + vec2(fork * 0.35, -t.inseam * 0.2), inside.lerp(crotch, 0.35), inside],
            ],
            spot,
            vec2(at, 0.0),
        );
        if back == 0.0 {
            let size = vec2(3.5, 3.5) * INCH;
            p.prints.push(Print { name: "Left leg".into(), top: vec2(mid + 2.0, t.inseam + 1.0), size, inside: false });
        }
        p.slide.y = back;
        let id = p.id;
        let copy = d.0.copy(id, true).expect("it was just added");
        let q = d.0.piece_mut(copy).expect("it was just added");
        q.at = vec2(-at, 0.0);
        ids.extend([id, copy]);
    }
    // Edge n of a piece is edge 6 - n of its mirror image.
    let [lf, rf, rb, lb] = ids[..] else { unreachable!("four pieces were drawn") };
    for (e, f) in [(1, 5), (2, 4), (6, 0)] {
        d.sew((lf, e), (lb, f));
        d.sew((rf, f), (rb, e));
    }
    for (e, f) in [(4, 2), (5, 1)] {
        d.sew((lf, e), (rf, f));
        d.sew((rb, e), (lb, f));
    }
    let waist = |p: u32, e: usize| d.0.piece(p).map_or(0.0, |p| p.length(e));
    let parts = [(rf, 3), (lf, 3), (lb, 3), (rb, 3)];
    let lengths = parts.map(|(p, e)| waist(p, e));
    let total: f32 = lengths.iter().sum();
    // As tight round the waist as it takes to hold up the rest, however wide that is.
    let long = d.0.body.waist * 0.88;
    // Starts at the wearer's right side and runs across the front first.
    let b =
        d.band("waistband", long, 5.0, Spot::Waist, vec2(long / 4.0, 4.5), vec2(-long / 2.0, t.inseam + t.rise + 8.0));
    let mut from = 0.0;
    for ((p, e), l) in parts.into_iter().zip(lengths) {
        let to = from + l / total;
        d.part((b, 0), (from, to), (p, e), (1.0, 0.0));
        from = to;
    }
    if t.cuff > 0.0 {
        let long = t.hem * 0.68;
        let (name, at) = ("left cuff", vec2(20.0, -t.cuff - 4.0));
        let hip = d.0.body.limb(true, 0.0).0.y;
        // Level with the hems: the waist is above the top of the leg.
        let up = (WAIST - t.rise - t.inseam) - hip;
        let c = d.band(name, long, t.cuff, Spot::LeftLeg, vec2(0.0, up), at);
        let r = d.0.copy(c, true).expect("it was just added");
        d.0.piece_mut(r).expect("it was just added").at.x = -20.0 - long;
        // The cuff starts on the inside of the leg and runs round the front first.
        let [front, back] = [lf, lb].map(|p| d.0.piece(p).map_or(1.0, |q| q.length(if p == lf { 0 } else { 6 })));
        let f = front / (front + back);
        d.part((c, 2), (1.0, 1.0 - f), (lf, 0), (0.0, 1.0));
        d.part((c, 2), (1.0 - f, 0.0), (lb, 6), (0.0, 1.0));
        d.part((r, 1), (0.0, f), (rf, 6), (1.0, 0.0));
        d.part((r, 1), (f, 1.0), (rb, 0), (1.0, 0.0));
        d.0.fabrics[0] = fabric("Fleece 320");
    }
    d.0
}

impl Draft {
    /// A band that is open at both ends, which start and end where it closes. Its top or bottom is sewn to these edges,
    /// from one end to the other.
    fn open_band(
        &mut self,
        name: &str,
        long: f32,
        deep: f32,
        (spot, slide, at): (Spot, Vec2, Vec2),
        to: &[Run],
        up: bool,
    ) -> u32 {
        let id = self.band(name, long, deep, spot, slide, at);
        self.0.seams.pop(); // that made a ring of it
        let own = Run::whole(id, if up { 2 } else { 0 });
        self.0.sew_many(&[if up { own.turned() } else { own }], to);
        id
    }
}

/// The hoodie with a zip all the way up the front, a pocket on either side of it.
fn zip_hoodie(t: &Top) -> Design {
    let mut d = Draft(top(t));
    let find = |d: &Design, name: &str| d.pieces.iter().find(|p| p.name == name).map_or(0, |p| p.id);
    for name in ["pocket", "waistband"] {
        let id = find(&d.0, name);
        d.0.remove_piece(id);
    }
    let front = d.0.piece_mut(FRONT).expect("there is a front");
    let line = [vec2(0.0, 0.0), vec2(0.0, t.length - t.neck_front)].map(Point::new).to_vec();
    front.lines = vec![Line { points: line, closed: false, hole: false }];
    front.prints = vec![Print {
        name: "Left chest".into(),
        top: vec2(t.chest / 4.0 - 1.0, t.length - t.neck_front - 7.0),
        size: vec2(3.5, 3.5) * INCH,
        inside: false,
    }];
    let right = d.0.cut_along(FRONT, 0, true).expect("it goes from the hem to the neck");
    if let Some(s) = d.0.seams.last_mut() {
        s.zip = Some(1.0);
    }
    let (inner, top, low, y0, y1) = (1.6, 11.5, 17.5, 1.8, 20.5);
    let corners = [(inner, y0), (low, y0), (low, 6.0), (top, y1), (inner, y1)].map(|(x, y)| vec2(x, y));
    let shape: Vec<Curve> = (0..5).map(|i| straight(corners[i], corners[(i + 1) % 5])).collect();
    d.0.alter(FRONT, |p| p.lines.push(Line { points: points(&shape), closed: true, hole: false }));
    for (side, name, x) in [(FRONT, "left pocket", -16.0), (right, "right pocket", -50.0)] {
        // A hand goes in from the side.
        let id = d.0.patch(side, 0, Some(2)).expect("the line is closed");
        let p = d.0.piece_mut(id).expect("it was just added");
        (p.name, p.at) = (name.into(), vec2(x, -t.band - 24.0)); // clear of the waistband on the table
    }
    // From the zip round the back to the zip again.
    let long = t.chest * 0.84 * 2.0;
    let hem = |d: &Design, id: u32| {
        let p = d.piece(id).expect("it is there");
        (0..p.points.len()).find(|e| p.line(*e).iter().all(|q| q.y.abs() < 0.01)).unwrap_or(0)
    };
    let edges = [(FRONT, hem(&d.0, FRONT)), (BACK, HEM), (right, hem(&d.0, right))].map(|(p, e)| Run::whole(p, e));
    let put = (Spot::Waist, vec2(long / 2.0, -t.length - WAIST), vec2(-long / 2.0, -t.band - 4.0));
    let b = d.open_band("waistband", long, t.band, put, &edges, true);
    d.0.seams.push(Seam { zip: Some(1.0), ..Seam::new(Run::whole(b, 3).turned(), Run::whole(b, 1)) });
    d.0
}

/// Measurements of a skirt, cm.
struct Skirt {
    waist: f32,
    hips: f32,
    length: f32,
    /// Pleats on each side of the front and the back, or none, and then darts.
    pleats: usize,
}

fn skirt(t: &Skirt) -> Design {
    let band = Fabric { name: "Band, cotton twill 250".into(), ..fabric("Cotton twill 250") };
    let fabrics = vec![fabric("Cotton twill 250"), band];
    // Woven cloth does not give, so it is worn by somebody it is cut for.
    let wearer = PEOPLE.iter().find(|p| p.0 == "Woman L").map_or(Body::default(), |p| p.1);
    let mut d = Draft(Design { fabrics, body: Body { arms: 45.0, ..wearer }, ..Design::default() });
    let band = 4.0;
    let mut tops = vec![];
    for (name, spot, side, dart, deep) in
        [("front", Spot::SkirtFront, -1.0, 1.6, 9.0), ("back", Spot::SkirtBack, 1.0, 2.6, 12.5)]
    {
        let darts = if t.pleats > 0 { 0.0 } else { dart };
        let (w, h) = (t.waist / 4.0 + darts, t.hips / 4.0);
        let (len, hip) = (t.length, t.length - 20.0);
        let hem = vec2(h + if t.pleats > 0 { 5.0 } else { 3.0 }, 0.0);
        let (at, top) = (vec2(h, hip), vec2(w, len));
        let low = straight(hem, at);
        let high = [at, at + (at - hem).normalize() * 7.0, top + vec2(0.4, -6.0), top];
        let across = [straight(-hem * Vec2::X, hem), low, high, straight(top, vec2(-w, len)), flip(high), flip(low)];
        let p = d.add(name, &across, spot, vec2(side * (h * 2.0 + 6.0), 0.0));
        p.even = true;
        let title = if side < 0.0 { "Front" } else { "Back" };
        p.prints.push(Print { name: title.into(), top: vec2(0.0, 28.0), size: vec2(8.0, 8.0) * INCH, inside: false });
        let id = p.id;
        let n = d.0.pieces.len();
        if t.pleats > 0 {
            d.0.pleat(id, 3, t.pleats * 2, 2.4, Pleat::Knife).expect("there is room for pleats");
        } else {
            d.0.dart(id, 3, 0.24, dart, deep).expect("there is room for a dart");
        }
        debug_assert_eq!(n, d.0.pieces.len());
        // What is left of the top edge once the darts or pleats are sewn, left to right.
        let p = d.0.piece(id).expect("it was just added");
        let sewn: Vec<usize> =
            d.0.seams.iter().filter(|s| (s.a.piece, s.b.piece) == (id, id)).map(|s| s.a.edge).collect();
        let level = |e: &usize| p.line(*e).iter().all(|q| q.y > len - 1.0) && !sewn.contains(e);
        tops.push((0..p.points.len()).filter(level).map(|e| Run::whole(id, e)).collect::<Vec<_>>());
    }
    // The sides: hem to hip, and from there a zip on the wearer's left.
    let sides = |d: &Design, id: u32, right: bool| {
        let p = d.piece(id).expect("it was added");
        let (lo, hi) = p.bounds();
        let far = |e: &usize| {
            let q = p.line(*e);
            let way = q[q.len() - 1] - q[0];
            way.y.abs() > 8.0
                && way.x.abs() < way.y.abs()
                && (q[0].x > (lo.x + hi.x) / 2.0) == right
                && way.y.signum() == if right { 1.0 } else { -1.0 }
        };
        let outer = (0..p.points.len()).filter(far).filter(|e| {
            !d.seams.iter().any(|s| s.a.piece == id && s.b.piece == id && (s.a.edge == *e || s.b.edge == *e))
        });
        let mut all: Vec<usize> = outer.collect();
        all.sort_by(|a, b| p.line(*a)[0].y.total_cmp(&p.line(*b)[0].y));
        [all[0], all[1]]
    };
    for (right, zip) in [(true, Some(1.0)), (false, None)] {
        let (f, b) = (sides(&d.0, FRONT, right), sides(&d.0, BACK, !right));
        d.sew((FRONT, f[0]), (BACK, b[0]));
        d.sew((FRONT, f[1]), (BACK, b[1]));
        if let Some(s) = d.0.seams.last_mut().filter(|_| right) {
            s.zip = zip;
        }
    }
    // Starts at the zip and runs round the back first.
    let [front, back] = &tops[..] else { unreachable!("there are two panels") };
    let whole = |l: &[Run], d: &Design| l.iter().map(|r| d.run_length(r)).sum::<f32>();
    let long = whole(front, &d.0) + whole(back, &d.0);
    let turned = |l: &[Run]| l.iter().rev().map(|r| r.turned()).collect::<Vec<_>>();
    let edges = [turned(back), turned(front)].concat();
    let put = (Spot::Waist, vec2(long / 4.0 * 3.0, band), vec2(-long / 2.0, t.length + 8.0));
    let b = d.open_band("waistband", long, band, put, &edges, false);
    d.0.seams.push(Seam { zip: Some(1.0), ..Seam::new(Run::whole(b, 1), Run::whole(b, 3).turned()) });
    d.0
}

/// A flat bag with two webbing handles.
fn tote() -> Design {
    let (w, h, long) = (38.0_f32, 42.0_f32, 56.0_f32);
    let body = Body { form: Form::Contents, ..Body::default() };
    let mut d =
        Draft(Design { fabrics: vec![fabric("Canvas 340"), fabric("Cotton webbing")], body, ..Design::default() });
    let square = |lo: Vec2, hi: Vec2| {
        let [b, c] = [vec2(hi.x, lo.y), vec2(lo.x, hi.y)];
        [straight(lo, b), straight(b, hi), straight(hi, c), straight(c, lo)]
    };
    for (name, spot, side) in [("front", Spot::Front, -1.0), ("back", Spot::Back, 1.0)] {
        let at = vec2(side * (w / 2.0 + 4.0), 0.0);
        let p = d.add(name, &square(vec2(-w / 2.0, 0.0), vec2(w / 2.0, h)), spot, at);
        p.even = true;
        let title = if side < 0.0 { "Front" } else { "Back" };
        let size = vec2(11.0, 13.0) * INCH;
        p.prints.push(Print { name: title.into(), top: vec2(0.0, h - 5.0), size, inside: false });
    }
    for (name, spot, side) in [("front handle", Spot::HandleFront, -1.0), ("back handle", Spot::HandleBack, 1.0)] {
        let at = vec2(side * (w + 12.0), 0.0);
        let p = d.add(name, &square(vec2(-1.5, 0.0), vec2(1.5, long)), spot, at);
        p.fabric = 1;
        for e in [1, 3] {
            p.points[e].raw = true;
        }
    }
    d.sew((FRONT, 0), (BACK, 0));
    d.sew((FRONT, 1), (BACK, 3));
    d.sew((FRONT, 3), (BACK, 1));
    // Each handle leaves the top edge between 7 and 10 cm from the middle.
    let t = |x: f32| (w / 2.0 - x) / w;
    for (body, handle) in [(FRONT, 3), (BACK, 4)] {
        d.part((handle, 0), (0.0, 1.0), (body, 2), (t(-10.0), t(-7.0)));
        d.part((handle, 2), (0.0, 1.0), (body, 2), (t(7.0), t(10.0)));
    }
    d.0
}

/// What each point does from one size to the next.
fn grow(mut small: Design, large: &Design) -> Design {
    for (a, b) in small.pieces.iter_mut().zip(&large.pieces) {
        let lines = a.lines.iter_mut().zip(&b.lines).map(|(a, b)| (&mut a.points, &b.points));
        for (a, b) in std::iter::once((&mut a.points, &b.points)).chain(lines) {
            for (a, b) in a.iter_mut().zip(b) {
                a.grow = ((b.at - a.at) * 100.0).round() / 100.0;
            }
        }
    }
    small
}

fn sizes(mut d: Design, names: &[&str], base: &str) -> Design {
    d.sizes = names.iter().map(|n| (*n).to_string()).collect();
    d.base = names.iter().position(|n| *n == base).unwrap_or(0);
    d
}

const SIZES: &[&str] = &["XS", "S", "M", "L", "XL", "2XL", "3XL"];

/// The garments one can start from.
pub const ALL: &[&str] = &[
    "T-shirt",
    "Boxy T-shirt",
    "Long sleeve",
    "Tank top",
    "Crewneck",
    "Hoodie",
    "Zip hoodie",
    "Joggers",
    "Shorts",
    "Skirt",
    "Pleated skirt",
    "Tote bag",
];

/// The pattern a product of the range could be sewn from.
pub fn of(product: &str) -> Option<&'static str> {
    Some(match product {
        "tee" => "T-shirt",
        "long" => "Long sleeve",
        "crew" => "Crewneck",
        "hoodie" => "Hoodie",
        "tote" => "Tote bag",
        _ => return None,
    })
}

/// A pattern by its name in [`ALL`].
pub fn start(name: &str) -> Option<Design> {
    let upper = |t: &Top| sizes(grow(top(t), &top(&t.larger())), SIZES, "L");
    let lower = |t: &Legs| {
        let larger = Legs { hips: t.hips + 5.0, rise: t.rise + 0.7, hem: t.hem + t.hem / 24.0, ..*t };
        sizes(grow(legs(t), &legs(&larger)), &SIZES[1..], "L")
    };
    Some(match name {
        "T-shirt" => upper(&TEE),
        "Boxy T-shirt" => {
            let mut d = upper(&BOXY);
            d.fabrics[0] = fabric("Heavy jersey 240");
            d
        }
        "Long sleeve" => upper(&LONG),
        "Tank top" => upper(&TANK),
        "Crewneck" => upper(&CREW),
        "Hoodie" => upper(&HOODIE),
        "Zip hoodie" => sizes(grow(zip_hoodie(&HOODIE), &zip_hoodie(&HOODIE.larger())), SIZES, "L"),
        "Skirt" | "Pleated skirt" => {
            let pleats = if name == "Skirt" { 0 } else { 3 };
            let cut =
                |more: f32| skirt(&Skirt { waist: 80.0 + more, hips: 104.0 + more, length: 48.0 + more / 8.0, pleats });
            sizes(grow(cut(0.0), &cut(4.0)), &SIZES[1..], "L")
        }
        "Joggers" => lower(&JOGGERS),
        "Shorts" => lower(&SHORTS),
        "Tote bag" => tote(),
        _ => return None,
    })
}

/// One way of making up a garment, and what to measure for it: a name and the least and most of each, cm.
pub struct Style {
    pub name: &'static str,
    pub measures: &'static [(&'static str, f32, f32)],
}

const BODICE: &[(&str, f32, f32)] = &[
    ("chest", 48.0, 76.0),
    ("length", 44.0, 92.0),
    ("shoulder", 34.0, 66.0),
    ("shoulder drop", 3.0, 8.0),
    ("armhole", 20.0, 31.0),
    ("neck", 16.0, 27.0),
    ("neck front", 7.0, 22.0),
    ("collar", 1.5, 7.0),
    ("sleeve", 12.0, 70.0),
    ("bicep", 16.0, 28.0),
    ("wrist", 9.0, 26.0),
    ("band", 3.0, 10.0),
];
const TROUSERS: &[(&str, f32, f32)] =
    &[("hips", 104.0, 136.0), ("rise", 27.0, 38.0), ("inseam", 8.0, 76.0), ("hem", 28.0, 84.0), ("cuff", 3.0, 10.0)];
const SKIRTS: &[(&str, f32, f32)] =
    &[("waist", 78.0, 90.0), ("hips", 100.0, 126.0), ("length", 32.0, 92.0), ("pleats", 1.0, 4.0)];

/// Every style there is. A measurement for something a style goes without is ignored.
pub const STYLES: &[Style] = &[
    Style { name: "sleeves", measures: BODICE },
    Style { name: "sleeves, bands", measures: BODICE },
    Style { name: "sleeves, hood", measures: BODICE },
    Style { name: "sleeves, bands, hood", measures: BODICE },
    Style { name: "sleeveless", measures: BODICE },
    Style { name: "sleeveless, bands", measures: BODICE },
    Style { name: "sleeveless, hood", measures: BODICE },
    Style { name: "sleeveless, bands, hood", measures: BODICE },
    Style { name: "trousers", measures: TROUSERS },
    Style { name: "trousers, cuffs", measures: TROUSERS },
    Style { name: "skirt", measures: SKIRTS },
    Style { name: "skirt, pleats", measures: SKIRTS },
];

/// A pattern cut to measure. Measurements are kept in the range of the style, and to what can be sewn.
pub fn to_measure(style: usize, measures: &[f32]) -> Option<Design> {
    let s = STYLES.get(style)?;
    if measures.len() < s.measures.len() || measures.iter().any(|m| !m.is_finite()) {
        return None;
    }
    let m: Vec<f32> = s.measures.iter().zip(measures).map(|((_, lo, hi), m)| m.clamp(*lo, *hi)).collect();
    let has = |what| s.name.contains(what);
    Some(if has("skirt") {
        let pleats = if has("pleats") { m[3].round() as usize } else { 0 };
        skirt(&Skirt { waist: m[0], hips: m[1], length: m[2], pleats })
    } else if has("trousers") {
        let cuff = if has("cuffs") { m[4] } else { 0.0 };
        // A hem no wider than cloth at the hips allows, and wide enough for the leg at that height.
        let hem = m[3].max(54.0 - m[2] * 0.4).min(m[0] * 0.7);
        legs(&Legs { hips: m[0], rise: m[1], inseam: m[2], hem, cuff })
    } else {
        let shoulder = m[2].min(m[0] - 3.0);
        let mut t = Top {
            chest: m[0],
            length: m[1],
            shoulder,
            shoulder_drop: m[3],
            armhole: m[4],
            neck: m[5].min(shoulder - 10.0),
            neck_front: m[6],
            neck_back: 2.4,
            sleeve: 0.0,
            bicep: m[9],
            wrist: m[10],
            neck_rib: m[7],
            band: if has("bands") { m[11] } else { 0.0 },
            hood: has("hood"),
        };
        if !has("sleeveless") {
            // A sleeve is no wider than its armhole, and a short one has to be wide to fill it.
            let armhole = top(&t).piece(FRONT).map_or(0.0, |p| p.length(ARM_R));
            t.sleeve = m[8];
            while run(cap_of(t.bicep, t.sleeve, t.sleeve - 2.0)) < armhole {
                t.bicep += 0.25;
            }
            while run(cap_of(t.bicep, t.sleeve, 0.5)) > armhole {
                t.bicep -= 0.25;
            }
            t.wrist = t.wrist.min(t.bicep + 2.0);
        }
        top(&t)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both sides of every seam are as long, but for what can be eased in, cm, unless it is gathered.
    fn sews_up(d: &Design, name: &str, ease: f32) {
        for s in &d.seams {
            let (a, b) = (d.run_length(&s.a), d.run_length(&s.b));
            let [p, q] = [s.a.piece, s.b.piece].map(|i| d.piece(i).unwrap());
            // Bands are cut short on purpose.
            let gathered = p.fabric != q.fabric;
            let fits = (0.96..1.04).contains(&(a / b)) || (a - b).abs() < ease;
            assert!(fits || gathered, "{name}: {} to {}, {a:.1} and {b:.1} cm", p.name, q.name);
        }
    }

    #[test]
    fn every_style_can_be_cut_at_the_ends_of_its_range() {
        for (i, s) in STYLES.iter().enumerate() {
            // Every measurement at its least or its most, in all kinds of mixtures.
            for mix in 0..64_u32 {
                let end = |k: usize| mix.wrapping_mul(2_654_435_769).rotate_left(k as u32 * 5) & 1 == 1;
                let m: Vec<f32> =
                    (0..).zip(s.measures).map(|(k, (_, lo, hi))| if end(k) { *hi } else { *lo }).collect();
                let d = to_measure(i, &m).unwrap();
                sews_up(&d, &format!("{} {m:?}", s.name), 1.2);
            }
        }
        assert!(to_measure(0, &[f32::NAN; 12]).is_none() && to_measure(99, &[0.0; 12]).is_none());
    }

    #[test]
    fn nothing_is_wrong_with_a_pattern_to_start_from() {
        for name in ALL {
            assert_eq!(start(name).unwrap().checks(), vec![], "{name}");
        }
    }

    #[test]
    fn what_is_sewn_together_is_as_long_unless_it_is_gathered() {
        for name in ALL {
            let d = start(name).unwrap();
            assert_eq!(d, d.clone().tidied(), "{name} does not survive being opened");
            for size in 0..d.sizes.len() {
                let d = d.sized(size);
                sews_up(&d, &format!("{name} {}", d.sizes[size]), 0.6);
            }
        }
    }
}
