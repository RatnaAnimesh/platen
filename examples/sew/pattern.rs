//! Flat sewing patterns, in centimetres, and how their edges join.
//!
//! Every piece is drawn as seen from outside the garment, counter-clockwise. Two pieces sewn
//! together therefore always run along their shared seam in opposite directions.

use glam::{Vec2, Vec3, vec2};
use platen::mesh::Material;

#[derive(Clone, Copy, PartialEq)]
pub enum Finish {
    /// Joined to another edge.
    Seam,
    /// A folded, stitched opening.
    Hem,
    /// Cut edge drawn plain (a rib's top, a fold).
    Plain,
}

pub struct Edge {
    pub line: Vec<Vec2>,
    pub finish: Finish,
    /// Straight segments the edge is divided into; sewn edges share a count.
    pub segments: usize,
}

pub struct Piece {
    pub name: &'static str,
    pub material: Material,
    pub edges: Vec<Edge>,
    /// Where each flat point starts in 3D, before draping.
    pub place: Box<dyn Fn(Vec2) -> Vec3 + Sync>,
    pub flat: Vec2,
}

pub struct Garment {
    pub pieces: Vec<Piece>,
    /// ((piece, edge), (piece, edge))
    pub seams: Vec<((usize, usize), (usize, usize))>,
}

pub fn length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// `n + 1` points evenly spaced along a polyline.
pub fn resample(line: &[Vec2], n: usize) -> Vec<Vec2> {
    let total = length(line);
    let mut out = Vec::with_capacity(n + 1);
    let (mut seg, mut walked) = (0, 0.0);
    for i in 0..=n {
        let want = total * i as f32 / n as f32;
        while seg + 2 < line.len() && walked + line[seg].distance(line[seg + 1]) < want {
            walked += line[seg].distance(line[seg + 1]);
            seg += 1;
        }
        let d = line[seg].distance(line[seg + 1]).max(1e-6);
        out.push(line[seg].lerp(line[seg + 1], ((want - walked) / d).clamp(0.0, 1.0)));
    }
    out
}

fn bezier(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Vec<Vec2> {
    (0..=48)
        .map(|i| {
            let t = i as f32 / 48.0;
            let s = 1.0 - t;
            a * s * s * s + b * 3.0 * s * s * t + c * 3.0 * s * t * t + d * t * t * t
        })
        .collect()
}

fn mirror(line: &[Vec2]) -> Vec<Vec2> {
    line.iter().rev().map(|p| vec2(-p.x, p.y)).collect()
}

fn edge(line: Vec<Vec2>, finish: Finish) -> Edge {
    Edge { line, finish, segments: 0 }
}

impl Garment {
    /// Divide every edge to about `h` cm, giving both sides of a seam the same count.
    pub fn divide(&mut self, h: f32) {
        for p in &mut self.pieces {
            for e in &mut p.edges {
                e.segments = ((length(&e.line) / h).round() as usize).max(1);
            }
        }
        for &((p, e), (q, f)) in &self.seams {
            let n = self.pieces[p].edges[e].segments.max(self.pieces[q].edges[f].segments);
            self.pieces[p].edges[e].segments = n;
            self.pieces[q].edges[f].segments = n;
        }
    }
}

/// Measurements of an upper-body garment, cm, laid flat.
pub struct Top {
    pub chest: f32,
    pub length: f32,
    pub shoulder: f32,
    pub shoulder_drop: f32,
    pub armhole: f32,
    pub neck: f32,
    pub neck_front: f32,
    pub neck_back: f32,
    pub sleeve: f32,
    pub bicep: f32,
    pub wrist: f32,
    pub neck_rib: f32,
    /// Waistband and cuff depth; zero for a plain hem.
    pub band: f32,
    pub hood: bool,
    pub body: Material,
}

const FRONT: usize = 0;
const BACK: usize = 1;
const HEM: usize = 0;
const SIDE_R: usize = 1;
const ARM_R: usize = 2;
const SHOULDER_R: usize = 3;
const NECK: usize = 4;
const SHOULDER_L: usize = 5;
const ARM_L: usize = 6;
const SIDE_L: usize = 7;

/// Angle of the mannequin's arms from vertical.
pub const ARM_ANGLE: f32 = 0.62;
pub const SHOULDER_JOINT: Vec3 = Vec3::new(17.5, -7.0, 0.0);

/// Build a tee, sweatshirt or hoodie. y = 0 is the high point of the shoulder.
pub fn top(t: &Top) -> Garment {
    let half = t.chest / 2.0;
    let torso = |name, neck_drop: f32, sign: f32| {
        let len = t.length;
        let neck_pt = vec2(t.neck / 2.0, len);
        let tip = vec2(t.shoulder / 2.0, len - t.shoulder_drop);
        let under = vec2(half, len - t.shoulder_drop - t.armhole);
        let side = vec![vec2(half, 0.0), under];
        // Straight down from the shoulder, then scooping out to the underarm.
        let arm = bezier(
            under,
            under + vec2(-(half - t.shoulder / 2.0) * 1.05, 0.6),
            tip + vec2(-1.6, -t.armhole * 0.55),
            tip,
        );
        let bottom = vec2(0.0, len - neck_drop);
        let half_neck = bezier(
            neck_pt,
            neck_pt + vec2(-0.6, -neck_drop * 0.62),
            bottom + vec2(t.neck * 0.30, 0.0),
            bottom,
        );
        let mut neck = half_neck.clone();
        neck.extend(mirror(&half_neck).into_iter().skip(1));
        let hem = if t.band > 0.0 { Finish::Seam } else { Finish::Hem };
        Piece {
            name,
            material: t.body,
            edges: vec![
                edge(vec![vec2(-half, 0.0), vec2(half, 0.0)], hem),
                edge(side.clone(), Finish::Seam),
                edge(arm.clone(), Finish::Seam),
                edge(vec![tip, neck_pt], Finish::Seam),
                edge(neck, Finish::Seam),
                edge(mirror(&[tip, neck_pt]), Finish::Seam),
                edge(mirror(&arm), Finish::Seam),
                edge(mirror(&side), Finish::Seam),
            ],
            place: Box::new(move |p| {
                let y = p.y - len;
                let round = (1.0 - (p.x / (half * 1.03)).powi(2)).max(0.0).sqrt();
                let rise = if y > -22.0 { (1.0 - ((y + 22.0) / 22.0).powi(2)).max(0.0).sqrt() } else { 1.0 };
                Vec3::new(p.x * sign, y, sign * 15.0 * round * rise)
            }),
            flat: vec2(-sign * (half + 3.0), 0.0),
        }
    };
    let mut pieces = vec![torso("front", t.neck_front, 1.0), torso("back", t.neck_back, -1.0)];
    let mut seams = vec![
        ((FRONT, SIDE_R), (BACK, SIDE_L)),
        ((FRONT, SIDE_L), (BACK, SIDE_R)),
        ((FRONT, SHOULDER_R), (BACK, SHOULDER_L)),
        ((FRONT, SHOULDER_L), (BACK, SHOULDER_R)),
    ];

    // Sleeves: raise the cap until its curve is as long as the armhole it is sewn into.
    let armhole = length(&pieces[FRONT].edges[ARM_R].line);
    let w = t.bicep;
    let cap_for = |cap: f32| {
        let (under, top) = (vec2(w, t.sleeve - cap), vec2(0.0, t.sleeve));
        bezier(under, under + vec2(-w * 0.42, 0.4), top + vec2(w * 0.52, 0.0), top)
    };
    let (mut lo, mut hi) = (0.5, t.sleeve - 2.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if length(&cap_for(mid)) < armhole { lo = mid } else { hi = mid }
    }
    let cap = lo;
    // The cap starts level with the shoulder tip, however far the shoulder drops down the arm.
    let axis = vec2(ARM_ANGLE.sin(), -ARM_ANGLE.cos());
    let tip = vec2(t.shoulder / 2.0, -t.shoulder_drop) - SHOULDER_JOINT.truncate();
    let reach = t.sleeve + tip.dot(axis);
    let cap_half = cap_for(cap);
    for (name, side) in [("left sleeve", 1.0_f32), ("right sleeve", -1.0)] {
        let i = pieces.len();
        let (wrist, sleeve) = (t.wrist, t.sleeve);
        let under = vec![vec2(wrist, 0.0), vec2(w, sleeve - cap)];
        let finish = if t.band > 0.0 { Finish::Seam } else { Finish::Hem };
        pieces.push(Piece {
            name,
            material: t.body,
            edges: vec![
                edge(vec![vec2(-wrist, 0.0), vec2(wrist, 0.0)], finish),
                edge(under.clone(), Finish::Seam),
                edge(cap_half.clone(), Finish::Seam),
                edge(mirror(&cap_half), Finish::Seam),
                edge(mirror(&under), Finish::Seam),
            ],
            place: Box::new(move |p| around_arm(p, side, reach, |v| wrist + (w - wrist) * (v / (sleeve - cap)).clamp(0.0, 1.0))),
            flat: vec2(side * (t.chest + w + 9.0), t.length - t.shoulder_drop - sleeve),
        });
        // Seen from outside, the wearer's left sleeve has its front half on the left.
        let (front_arm, back_arm, front_cap, back_cap) =
            if side > 0.0 { (ARM_R, ARM_L, 3, 2) } else { (ARM_L, ARM_R, 2, 3) };
        seams.push(((FRONT, front_arm), (i, front_cap)));
        seams.push(((BACK, back_arm), (i, back_cap)));
        seams.push(((i, 1), (i, 4)));
        if t.band > 0.0 {
            let c = pieces.len();
            let cw = wrist * 0.74;
            let band = t.band;
            pieces.push(strip(
                if side > 0.0 { "left cuff" } else { "right cuff" },
                vec![cw * 2.0],
                band,
                true,
                Box::new(move |p| around_arm(vec2((p.x - cw) / cw * wrist, p.y - band), side, reach, |_| wrist * 0.8)),
                vec2(side * (t.chest + w + 9.0) - cw, t.length - t.shoulder_drop - sleeve - band - 2.0),
            ));
            seams.push(((i, 0), (c, 2)));
            seams.push(((c, 1), (c, 3)));
        }
    }

    let neck_len = [length(&pieces[FRONT].edges[NECK].line), length(&pieces[BACK].edges[NECK].line)];
    if t.hood {
        hood(t, neck_len, &mut pieces, &mut seams);
    } else {
        // The rib is cut shorter than the neckline so that it pulls in and lies flat.
        let r = pieces.len();
        let cut = neck_len.map(|l| l * 0.88);
        let total = cut[0] + cut[1];
        let (rx, rz) = (t.neck / 2.0 + 0.5, 8.0);
        pieces.push(strip(
            "collar",
            cut.to_vec(),
            t.neck_rib,
            false,
            Box::new(move |p| {
                // Starts over the wearer's right shoulder and runs across the front first.
                let a = std::f32::consts::PI * (1.0 + 2.0 * p.x / total);
                let front = (-a.sin()).max(0.0);
                Vec3::new(a.cos() * rx, p.y - 1.0 - front * 8.0, -a.sin() * rz)
            }),
            vec2(-total / 2.0, t.length + 6.0),
        ));
        seams.push(((r, 0), (FRONT, NECK)));
        seams.push(((r, 1), (BACK, NECK)));
        seams.push(((r, 2), (r, 5)));
    }
    if t.band > 0.0 {
        let b = pieces.len();
        let (cut, band) = (t.chest * 0.84, t.band);
        pieces.push(strip(
            "waistband",
            vec![cut, cut],
            band,
            true,
            Box::new({
                let len = t.length;
                move |p| {
                    let a = std::f32::consts::PI * (1.0 + p.x / cut);
                    Vec3::new(a.cos() * half, p.y - band - len, -a.sin() * 15.0)
                }
            }),
            vec2(-cut, -band - 4.0),
        ));
        // A top-sewn strip lists its top edges right to left.
        seams.push(((FRONT, HEM), (b, 4)));
        seams.push(((BACK, HEM), (b, 3)));
        seams.push(((b, 2), (b, 5)));
    }
    Garment { pieces, seams }
}

/// Shoulder to elbow, cm.
pub const UPPER_ARM: f32 = 29.0;

/// The left arm's directions: upper arm, then a forearm that swings slightly forward, as a relaxed one does.
pub fn arm_axes() -> [Vec3; 2] {
    let upper = Vec3::new(ARM_ANGLE.sin(), -ARM_ANGLE.cos(), 0.0);
    [upper, (upper + Vec3::new(-0.12, 0.0, 0.22)).normalize()]
}

/// Wrap a sleeve point round the arm. `reach` is how far down the arm the sleeve's hem (v = 0) sits.
fn around_arm(p: Vec2, side: f32, reach: f32, half_width: impl Fn(f32) -> f32) -> Vec3 {
    let [upper, fore] = arm_axes();
    let down = reach - p.y;
    // Ease round the elbow so that the cloth starts without a crease.
    let k = ((down - UPPER_ARM) / 12.0 + 0.5).clamp(0.0, 1.0);
    let axis = upper.lerp(fore, k * k * (3.0 - 2.0 * k)).normalize();
    let origin = SHOULDER_JOINT + upper * down.min(UPPER_ARM) + fore * (down - UPPER_ARM).max(0.0);
    let front = (Vec3::Z - axis * axis.z).normalize();
    let out = axis.cross(front) * -1.0;
    let hw = half_width(p.y);
    // Seen from outside, the wearer's left sleeve has its back on the right; the right sleeve is mirrored.
    let a = p.x * side / hw * std::f32::consts::PI;
    let r = (hw / std::f32::consts::PI).max(5.4);
    let q = origin + out * a.cos() * r - front * a.sin() * r;
    Vec3::new(q.x * side, q.y, q.z)
}

/// A straight band. Its sewn side is split into `runs`; edges go bottom, right, top, left.
/// With `sewn_top` the band hangs from its top edge (cuff, waistband), else from its bottom (collar).
fn strip(
    name: &'static str,
    runs: Vec<f32>,
    depth: f32,
    sewn_top: bool,
    place: Box<dyn Fn(Vec2) -> Vec3 + Sync>,
    flat: Vec2,
) -> Piece {
    let total: f32 = runs.iter().sum();
    let mut stops = vec![0.0];
    for r in &runs {
        stops.push(stops.last().unwrap() + r);
    }
    let run = |y: f32, finish| -> Vec<Edge> {
        stops.windows(2).map(|w| edge(vec![vec2(w[0], y), vec2(w[1], y)], finish)).collect()
    };
    let (bottom, top) = if sewn_top { (Finish::Plain, Finish::Seam) } else { (Finish::Seam, Finish::Plain) };
    let mut edges = run(0.0, bottom);
    edges.push(edge(vec![vec2(total, 0.0), vec2(total, depth)], Finish::Seam));
    let mut upper = run(depth, top);
    upper.reverse();
    for e in &mut upper {
        e.line.reverse();
    }
    edges.extend(upper);
    edges.push(edge(vec![vec2(0.0, depth), vec2(0.0, 0.0)], Finish::Seam));
    Piece { name, material: Material::Rib, edges, place, flat }
}

/// Two mirrored side panels, joined over the crown, sewn to the neckline from centre front to back.
fn hood(t: &Top, neck_len: [f32; 2], pieces: &mut Vec<Piece>, seams: &mut Vec<((usize, usize), (usize, usize))>) {
    // Each side takes half the front neckline and half the back one, so split those edges at centre.
    for piece in [FRONT, BACK] {
        let line = resample(&pieces[piece].edges[NECK].line, 96);
        let (a, b) = (line[..=48].to_vec(), line[48..].to_vec());
        pieces[piece].edges[NECK] = edge(a, Finish::Seam);
        pieces[piece].edges.push(edge(b, Finish::Seam));
        // Keep the outline in order: the second half belongs right after the first.
        let last = pieces[piece].edges.pop().unwrap();
        pieces[piece].edges.insert(NECK + 1, last);
    }
    for s in seams.iter_mut() {
        for side in [&mut s.0, &mut s.1] {
            if side.0 <= BACK && side.1 > NECK {
                side.1 += 1;
            }
        }
    }
    let (f, b) = (neck_len[0] / 2.0, neck_len[1] / 2.0);
    let (height, depth) = (36.0, 25.0);
    for (name, side) in [("hood left", 1.0_f32), ("hood right", -1.0)] {
        let i = pieces.len();
        // Side view with the face toward -x for the wearer's left side (seen from outside).
        let face = vec2(-f, 0.0);
        let brow = vec2(-f + 1.5, height);
        let nape = vec2(b, 0.0);
        let crown = bezier(nape, vec2(b + 5.0, height * 0.45), vec2(depth * 0.55, height + 1.5), brow);
        let outline = vec![
            edge(vec![face, vec2(0.0, 0.0)], Finish::Seam),
            edge(vec![vec2(0.0, 0.0), nape], Finish::Seam),
            edge(crown, Finish::Seam),
            edge(vec![brow, face], Finish::Hem),
        ];
        let edges = if side > 0.0 {
            outline
        } else {
            let mut m: Vec<Edge> = outline.into_iter().map(|e| edge(mirror(&e.line), e.finish)).collect();
            m.swap(0, 1);
            m.swap(2, 3);
            // Order: back neck, front neck, then up the face and over the crown to the nape.
            m
        };
        pieces.push(Piece {
            name,
            material: t.body,
            edges,
            place: Box::new(move |p| {
                let x = if side > 0.0 { p.x } else { -p.x };
                let up = (p.y / height).clamp(0.0, 1.0);
                let bulge = 1.0 - ((x + f * 0.2) / (f + b + 3.0) * 1.6).powi(2).min(1.0);
                let width = 11.0 * bulge.max(0.0).sqrt() * (1.0 - up.powi(4)).max(0.0).sqrt();
                Vec3::new(side * width, p.y - 3.0 - 5.0 * ((-x) / f).clamp(0.0, 1.0) * (1.0 - up), -x * 0.95 + 1.0)
            }),
            flat: vec2(side * 24.0, t.length + 14.0),
        });
        let (front_neck, back_neck) = if side > 0.0 { (NECK, NECK + 1) } else { (NECK + 1, NECK) };
        let (hf, hb) = if side > 0.0 { (0, 1) } else { (1, 0) };
        seams.push(((FRONT, front_neck), (i, hf)));
        seams.push(((BACK, back_neck), (i, hb)));
    }
    let n = pieces.len();
    seams.push(((n - 2, 2), (n - 1, 3)));
}

/// A flat bag with two webbing handles.
pub fn tote() -> Garment {
    let (w, h) = (38.0_f32, 42.0_f32);
    // The top edge is cut where each handle leaves it.
    let stops = [w / 2.0, 10.0, 7.0, -7.0, -10.0, -w / 2.0];
    let body = |name, sign: f32| {
        let mut edges = vec![
            edge(vec![vec2(-w / 2.0, 0.0), vec2(w / 2.0, 0.0)], Finish::Seam),
            edge(vec![vec2(w / 2.0, 0.0), vec2(w / 2.0, h)], Finish::Seam),
        ];
        for (i, s) in stops.windows(2).enumerate() {
            let finish = if i == 1 || i == 3 { Finish::Seam } else { Finish::Hem };
            edges.push(edge(vec![vec2(s[0], h), vec2(s[1], h)], finish));
        }
        edges.push(edge(vec![vec2(-w / 2.0, h), vec2(-w / 2.0, 0.0)], Finish::Seam));
        Piece {
            name,
            material: Material::Canvas,
            edges,
            place: Box::new(move |p| {
                let round = (1.0 - (2.0 * p.x / w).powi(2)).max(0.0) * (p.y / h * (1.0 - p.y / h) * 4.0 + 0.25);
                Vec3::new(p.x * sign, p.y - h, sign * 4.5 * round)
            }),
            flat: vec2(if sign > 0.0 { -w / 2.0 - 4.0 } else { w / 2.0 + 4.0 }, 0.0),
        }
    };
    let strap = |name, sign: f32| {
        let len = 56.0_f32;
        Piece {
            name,
            material: Material::Canvas,
            edges: vec![
                edge(vec![vec2(0.0, 0.0), vec2(3.0, 0.0)], Finish::Seam),
                edge(vec![vec2(3.0, 0.0), vec2(3.0, len)], Finish::Plain),
                edge(vec![vec2(3.0, len), vec2(0.0, len)], Finish::Seam),
                edge(vec![vec2(0.0, len), vec2(0.0, 0.0)], Finish::Plain),
            ],
            // Up one side, a quarter turn over the peg, a quarter turn back, down the other side.
            place: Box::new(move |p| {
                let a = std::f32::consts::PI * (p.y / len);
                let wide = Vec3::new(a.cos() * sign, 0.0, a.sin() * sign) * (p.x - 1.5);
                // A squared-off arch, as if over a hand rather than a nail.
                let (c, s) = (a.cos(), a.sin().max(0.0));
                let x = -c.signum() * c.abs().powf(0.6) * 8.5;
                Vec3::new(x * sign, s.powf(0.45) * 21.5, sign * (0.4 + 1.4 * s)) + wide
            }),
            flat: vec2(if sign > 0.0 { -w - 14.0 } else { w + 11.0 }, 0.0),
        }
    };
    Garment {
        pieces: vec![body("front", 1.0), body("back", -1.0), strap("front handle", 1.0), strap("back handle", -1.0)],
        seams: vec![
            ((0, 0), (1, 0)),
            ((0, 1), (1, 7)),
            ((0, 7), (1, 1)),
            ((0, 5), (2, 0)),
            ((0, 3), (2, 2)),
            ((1, 5), (3, 0)),
            ((1, 3), (3, 2)),
        ],
    }
}
