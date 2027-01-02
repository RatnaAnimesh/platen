//! A garment as a person edits it: pieces with curves, what is sewn to what, cloth, sizes and the wearer.
//! Lengths are centimetres. Everything here is plain data, saved as JSON next to the product it makes.

use super::body::{Body, Form};
use super::cloth::{self, Cut, Edge, Finish, Garment, Give, length, to_segment};
use super::place::{Put, Spot};
use crate::mesh::{self, Material};
use glam::{Vec2, Vec3, vec2};
use serde::{Deserialize, Serialize};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

const VERSION: u32 = 2;
/// The largest a piece may be, cm.
const REACH: f32 = 400.0;
/// Points nearer than this to their mirror image belong together, cm.
const PAIRED: f32 = 0.2;

fn one() -> f32 {
    1.0
}

fn plain<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Rows of thread that show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stitch {
    #[default]
    None,
    Single,
    Double,
    Zigzag,
}

impl Stitch {
    pub const ALL: [(Self, &str); 4] =
        [(Stitch::None, "None"), (Stitch::Single, "One row"), (Stitch::Double, "Two rows"), (Stitch::Zigzag, "Zigzag")];
}

/// A strip of cloth round an edge, or a cord along it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    pub cord: bool,
    /// cm.
    pub width: f32,
    pub rgb: [u8; 3],
}

/// A point of an outline, and the edge that starts at it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub at: Vec2,
    /// Handles of the curves that end and start here, measured from the point. None makes a straight line.
    #[serde(default, skip_serializing_if = "none")]
    pub before: Vec2,
    #[serde(default, skip_serializing_if = "none")]
    pub after: Vec2,
    /// How far it moves for each size up.
    #[serde(default, skip_serializing_if = "none")]
    pub grow: Vec2,
    /// Elastic along the edge: how long it makes it, as a share of its length.
    #[serde(default = "one")]
    pub elastic: f32,
    /// The edge is left as cut, or folded, rather than hemmed.
    #[serde(default)]
    pub raw: bool,
    /// Degrees the cloth is folded along a line on the piece: up to 180, away from the outside, or less than none toward it.
    #[serde(default, skip_serializing_if = "plain")]
    pub fold: f32,
    /// Tape keeps the edge from stretching.
    #[serde(default, skip_serializing_if = "plain")]
    pub tape: bool,
    #[serde(default, skip_serializing_if = "plain")]
    pub stitch: Stitch,
    #[serde(default, skip_serializing_if = "plain")]
    pub trim: Option<Trim>,
}

fn none(v: &Vec2) -> bool {
    *v == Vec2::ZERO
}

impl Point {
    /// Everything about the edge that starts at another point, with the shape of this one.
    pub fn like(self, edge: &Point) -> Self {
        Self { at: self.at, before: self.before, after: self.after, grow: self.grow, ..*edge }
    }

    pub fn new(at: Vec2) -> Self {
        Self {
            at,
            before: Vec2::ZERO,
            after: Vec2::ZERO,
            grow: Vec2::ZERO,
            elastic: 1.0,
            raw: false,
            fold: 0.0,
            tape: false,
            stitch: Stitch::None,
            trim: None,
        }
    }

    fn mirrored(self) -> Self {
        let m = |v: Vec2| vec2(-v.x, v.y);
        Self { at: m(self.at), before: m(self.after), after: m(self.before), grow: m(self.grow), ..self }
    }
}

/// A line drawn on a piece: to sew something to, or around a part that is cut away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub points: Vec<Point>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub hole: bool,
}

impl Line {
    pub fn edges(&self) -> usize {
        if self.closed { self.points.len() } else { self.points.len().saturating_sub(1) }
    }
}

/// A place to print, on the piece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Print {
    pub name: String,
    /// Its top middle, and its width and height.
    pub top: Vec2,
    pub size: Vec2,
    #[serde(default)]
    pub inside: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    /// Never used twice in a design, so seams and pins keep meaning the same piece.
    pub id: u32,
    pub name: String,
    /// Counter-clockwise, seen from the outside of the cloth.
    pub points: Vec<Point>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<Line>,
    /// Where it lies on the table.
    pub at: Vec2,
    #[serde(default)]
    pub fabric: usize,
    #[serde(default)]
    pub spot: Spot,
    #[serde(default)]
    pub slide: Vec2,
    #[serde(default)]
    pub out: f32,
    /// Degrees from straight up.
    #[serde(default)]
    pub grain: f32,
    /// Seam allowance, cm. Patterns are drawn without it and cut with it.
    #[serde(default = "one")]
    pub margin: f32,
    /// Both halves are the same: what is done to one is done to the other.
    #[serde(default)]
    pub even: bool,
    /// The piece that is its mirror image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twin: Option<u32>,
    #[serde(default)]
    pub still: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prints: Vec<Print>,
    /// What is worn over what: the higher lies outside.
    #[serde(default, skip_serializing_if = "plain")]
    pub layer: i8,
    /// % it gets shorter across and along the grain once it is cut. Less than none makes it longer.
    #[serde(default, skip_serializing_if = "plain")]
    pub shrink: Vec2,
    /// Air or filling that pushes it out, 0 to 100, or in.
    #[serde(default, skip_serializing_if = "plain")]
    pub puff: f32,
    /// Interfacing that stiffens it, 0 to 100.
    #[serde(default, skip_serializing_if = "plain")]
    pub firm: f32,
    /// Neither cut nor sewn for now.
    #[serde(default, skip_serializing_if = "plain")]
    pub off: bool,
}

/// A stretch of an edge, as shares of its length. It runs backwards when `from` is the larger.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub piece: u32,
    pub edge: usize,
    pub from: f32,
    pub to: f32,
}

impl Run {
    pub fn whole(piece: u32, edge: usize) -> Self {
        Self { piece, edge, from: 0.0, to: 1.0 }
    }

    pub fn turned(self) -> Self {
        Self { from: self.to, to: self.from, ..self }
    }

    pub(super) fn at(&self, t: f32) -> f32 {
        self.from + (self.to - self.from) * t
    }

    /// The reverse of `at`, for a place on the run.
    fn share(&self, t: f32) -> Option<f32> {
        let s = (t - self.from) / (self.to - self.from);
        (-1e-4..=1.0001).contains(&s).then_some(s)
    }

    pub fn covers(&self, piece: u32, edge: usize, t: f32) -> bool {
        self.piece == piece && self.edge == edge && self.share(t).is_some()
    }
}

/// Two runs that are joined, start to start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seam {
    pub a: Run,
    pub b: Run,
    /// As on a [`Point`].
    #[serde(default, skip_serializing_if = "plain")]
    pub fold: f32,
    #[serde(default, skip_serializing_if = "plain")]
    pub stitch: Stitch,
    #[serde(default, skip_serializing_if = "plain")]
    pub trim: Option<Trim>,
    /// It is a zip, closed from its start this far, as a share.
    #[serde(default, skip_serializing_if = "plain")]
    pub zip: Option<f32>,
    /// Unpicked for now.
    #[serde(default, skip_serializing_if = "plain")]
    pub off: bool,
}

impl Seam {
    pub fn new(a: Run, b: Run) -> Self {
        Self { a, b, fold: 0.0, stitch: Stitch::None, trim: None, zip: None, off: false }
    }

    /// The part of it that is joined: a zip may be open.
    fn shut(&self) -> Option<Self> {
        let Some(z) = self.zip.filter(|z| *z < 0.999) else { return Some(*self) };
        let part = |r: Run| Run { to: r.at(z), ..r };
        (z > 0.02).then(|| Self { a: part(self.a), b: part(self.b), ..*self })
    }

    /// The part of a zip that is open.
    pub fn gap(&self) -> Option<Self> {
        let z = self.zip.filter(|z| *z < 0.999)?;
        let part = |r: Run| Run { from: r.at(if z > 0.02 { z } else { 0.0 }), ..r };
        Some(Self { a: part(self.a), b: part(self.b), ..*self })
    }
}

/// A stitch or a button that holds two places together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tack {
    /// The piece and the point of it that lies outside, or under a button its hole.
    pub a: (u32, Vec2),
    /// Where it is sewn on.
    pub b: (u32, Vec2),
    #[serde(default, skip_serializing_if = "plain")]
    pub button: Option<Button>,
    #[serde(default, skip_serializing_if = "plain")]
    pub open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Button {
    /// Across, cm.
    pub size: f32,
    pub rgb: [u8; 3],
    /// A snap has no holes for thread.
    pub snap: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fabric {
    pub name: String,
    pub material: Material,
    /// Its own colour. Without one it comes in the garment's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<[u8; 3]>,
    /// Grams per square metre.
    pub weight: f32,
    /// mm.
    pub thickness: f32,
    /// How far a gentle pull stretches it across and along the grain, %.
    pub stretch: [f32; 2],
    /// How hard it is to pull out of square, 0 to 100.
    pub shear: f32,
    /// How hard it is to fold, 0 to 100.
    pub stiff: f32,
}

const fn cloth(material: Material, weight: f32, thickness: f32, stretch: [f32; 2], shear: f32, stiff: f32) -> Fabric {
    Fabric { name: String::new(), material, rgb: None, weight, thickness, stretch, shear, stiff }
}

/// Cloth one can buy for merch. Every number can be changed.
pub const FABRICS: &[(&str, Fabric)] = &[
    ("Cotton jersey 180", cloth(Material::Jersey, 180.0, 0.7, [20.0, 20.0], 50.0, 38.0)),
    ("Heavy jersey 240", cloth(Material::Jersey, 240.0, 1.0, [16.0, 16.0], 55.0, 48.0)),
    ("Performance knit 140", cloth(Material::Jersey, 140.0, 0.5, [45.0, 30.0], 25.0, 18.0)),
    ("Fleece 320", cloth(Material::Fleece, 320.0, 2.4, [12.0, 10.0], 50.0, 51.0)),
    ("Heavy fleece 450", cloth(Material::Fleece, 450.0, 3.2, [9.0, 8.0], 60.0, 62.0)),
    ("Rib 1×1", cloth(Material::Rib, 280.0, 1.4, [40.0, 20.0], 40.0, 42.0)),
    ("Canvas 340", cloth(Material::Canvas, 340.0, 0.8, [2.0, 2.0], 70.0, 66.0)),
    ("Cotton twill 250", cloth(Material::Twill, 250.0, 0.6, [4.0, 3.0], 70.0, 52.0)),
    ("Denim 400", cloth(Material::Twill, 400.0, 0.9, [2.0, 1.5], 80.0, 73.0)),
    ("Cotton webbing", cloth(Material::Canvas, 650.0, 1.6, [1.5, 1.5], 80.0, 82.0)),
    ("Viscose 110", cloth(Material::Jersey, 110.0, 0.3, [8.0, 6.0], 10.0, 8.0)),
];

/// One of [`FABRICS`], named.
pub fn fabric(name: &str) -> Fabric {
    let (n, f) = FABRICS.iter().find(|f| f.0 == name).unwrap_or(&FABRICS[0]);
    Fabric { name: (*n).into(), ..f.clone() }
}

impl Fabric {
    /// What the solver makes of it. Jersey of 180 g is where it was tuned.
    fn give(&self, p: &Piece) -> Give {
        let heavy = self.weight / 180.0;
        let [weft, warp] = self.stretch.map(|s| s * 1e-8 * heavy);
        // Out of square a cloth gives more than along its threads, and how much more is what tells denim from silk.
        let bias = (weft + warp) / 2.0 * 10.0_f32.powf(1.0 - self.shear / 50.0);
        // Interfacing is a second, firm cloth that is glued on.
        let firm = 10.0_f32.powf(-p.firm / 50.0);
        Give {
            stretch: [weft, warp, bias].map(|s| s * firm),
            bend: 10.0_f32.powf(-5.0 - 3.0 * self.stiff / 100.0) * heavy * firm,
            thickness: 0.15 + self.thickness * 0.2,
            grain: p.grain,
            heavy,
            shrink: p.shrink / 100.0,
        }
    }

    /// The stretch at which it is as tight as anyone would wear it.
    pub fn limit(&self) -> f32 {
        0.03 + self.stretch[0].max(self.stretch[1]) / 100.0
    }

    /// How thick a hem in it looks, cm.
    pub fn hem(&self) -> f32 {
        0.05 + self.thickness * 0.13
    }
}

/// A point of a piece that is held where it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub piece: u32,
    pub at: Vec2,
    /// Where, in the wearer's space.
    pub to: Vec3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub(super) version: u32,
    pub pieces: Vec<Piece>,
    pub seams: Vec<Seam>,
    pub fabrics: Vec<Fabric>,
    #[serde(default)]
    pub body: Body,
    /// Smallest first, and which of them is drawn.
    pub sizes: Vec<String>,
    pub base: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tacks: Vec<Tack>,
    /// The colour of thread that shows. Without one it is that of the cloth, a shade darker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<[u8; 3]>,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            version: VERSION,
            pieces: vec![],
            seams: vec![],
            fabrics: vec![fabric("Cotton jersey 180"), fabric("Rib 1×1")],
            body: Body::default(),
            sizes: vec!["One size".into()],
            base: 0,
            pins: vec![],
            tacks: vec![],
            thread: None,
        }
    }
}

/// Points along a curve, its ends included.
pub(super) fn curve([a, b, c, d]: [Vec2; 4]) -> Vec<Vec2> {
    if a == b && c == d {
        return vec![a, d];
    }
    (0..=48)
        .map(|i| {
            let t = i as f32 / 48.0;
            let s = 1.0 - t;
            a * s * s * s + b * 3.0 * s * s * t + c * 3.0 * s * t * t + d * t * t * t
        })
        .collect()
}

/// The part of a polyline between two shares of its length.
pub fn slice(line: &[Vec2], from: f32, to: f32) -> Vec<Vec2> {
    let total = length(line);
    let (a, b) = (from * total, to * total);
    let (mut out, mut walked) = (vec![], 0.0);
    for w in line.windows(2) {
        let d = w[0].distance(w[1]);
        let at = |x: f32| w[0].lerp(w[1], ((x - walked) / d.max(1e-6)).clamp(0.0, 1.0));
        if out.is_empty() && walked + d >= a {
            out.push(at(a));
        }
        if !out.is_empty() {
            if walked + d >= b {
                out.push(at(b));
                return out;
            }
            out.push(w[1]);
        }
        walked += d;
    }
    out.extend(line.last().filter(|_| out.len() < 2));
    out
}

/// The share of a polyline's length nearest to a point, and how far off it is.
pub fn nearest(line: &[Vec2], p: Vec2) -> (f32, f32) {
    let (mut walked, mut best) = (0.0, (0.0, f32::MAX));
    for w in line.windows(2) {
        let off = to_segment(p, w[0], w[1]);
        let d = w[1] - w[0];
        if off < best.1 {
            best = (walked + ((p - w[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0) * d.length(), off);
        }
        walked += d.length();
    }
    (best.0 / walked.max(1e-6), best.1)
}

pub fn area(points: &[Vec2]) -> f32 {
    (0..points.len()).map(|i| points[i].perp_dot(points[(i + 1) % points.len()])).sum::<f32>() / 2.0
}

impl Piece {
    pub fn new(id: u32, name: &str, points: Vec<Point>) -> Self {
        let mut p = Self {
            id,
            name: name.into(),
            points,
            lines: vec![],
            at: Vec2::ZERO,
            fabric: 0,
            spot: Spot::Aside,
            slide: Vec2::ZERO,
            out: 0.0,
            grain: 0.0,
            margin: 1.0,
            even: false,
            twin: None,
            still: false,
            prints: vec![],
            layer: 0,
            shrink: Vec2::ZERO,
            puff: 0.0,
            firm: 0.0,
            off: false,
        };
        // Drawn the other way round, it would be inside out.
        if area(&p.outline()) < 0.0 {
            p.points = p.points.iter().rev().map(|p| Point { before: p.after, after: p.before, ..*p }).collect();
        }
        p
    }

    /// How many edges it has, those of the lines on it included.
    pub fn edges(&self) -> usize {
        self.points.len() + self.lines.iter().map(Line::edges).sum::<usize>()
    }

    /// The two ends of an edge: which line they are on (none is the outline), and their numbers there.
    pub fn ends(&self, edge: usize) -> Option<(Option<usize>, usize, usize)> {
        let n = self.points.len();
        if edge < n {
            return Some((None, edge, (edge + 1) % n));
        }
        let mut left = edge - n;
        for (i, l) in self.lines.iter().enumerate() {
            if left < l.edges() {
                return Some((Some(i), left, (left + 1) % l.points.len()));
            }
            left -= l.edges();
        }
        None
    }

    pub fn list(&self, line: Option<usize>) -> &Vec<Point> {
        line.map_or(&self.points, |l| &self.lines[l].points)
    }

    pub fn list_mut(&mut self, line: Option<usize>) -> &mut Vec<Point> {
        match line {
            Some(l) => &mut self.lines[l].points,
            None => &mut self.points,
        }
    }

    /// The curve of an edge.
    pub fn bezier(&self, edge: usize) -> Option<[Vec2; 4]> {
        let (line, i, j) = self.ends(edge)?;
        let (a, b) = (self.list(line).get(i)?, self.list(line).get(j)?);
        Some([a.at, a.at + a.after, b.at + b.before, b.at])
    }

    pub fn line(&self, edge: usize) -> Vec<Vec2> {
        self.bezier(edge).map(curve).unwrap_or_default()
    }

    pub fn length(&self, edge: usize) -> f32 {
        length(&self.line(edge))
    }

    /// The whole outline as a polygon.
    pub fn outline(&self) -> Vec<Vec2> {
        (0..self.points.len())
            .flat_map(|e| {
                let mut l = self.line(e);
                l.pop();
                l
            })
            .collect()
    }

    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.outline().iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), &p| (a.min(p), b.max(p)))
    }

    /// The outline it is cut along: the allowance added all round.
    pub fn cut_line(&self) -> Vec<Vec2> {
        grown(&self.outline(), self.margin)
    }

    /// The edge of its mirror image that an edge becomes.
    fn across(&self, edge: usize) -> usize {
        let n = self.points.len();
        if edge < n { n - 1 - edge } else { edge }
    }

    pub(super) fn mirrored(&self) -> Self {
        let mut p = self.clone();
        p.points = self.points.iter().map(|p| p.mirrored()).collect();
        p.points[1..].reverse();
        for k in 0..p.points.len() {
            // What belongs to an edge stays with it, though the edge now starts at its other end.
            let from = self.points[self.across(k)];
            p.points[k] = p.points[k].like(&from);
        }
        // A line on it keeps its order: both pieces are sewn to from the same end.
        for q in p.lines.iter_mut().flat_map(|l| &mut l.points) {
            let m = q.mirrored();
            *q = Point { before: m.after, after: m.before, ..m };
        }
        for q in &mut p.prints {
            q.top.x = -q.top.x;
        }
        (p.grain, p.slide.x, p.spot) = (-p.grain, -p.slide.x, p.spot.across());
        p
    }

    /// A place to print in the middle of it.
    pub fn print(&self, name: &str) -> Print {
        let (lo, hi) = self.bounds();
        let size = ((hi - lo) * 0.6).clamp(Vec2::ONE, vec2(38.0, 45.0)).round();
        Print { name: name.into(), top: (lo + hi) / 2.0 + vec2(0.0, size.y / 2.0), size, inside: false }
    }

    /// Whether one half is the mirror image of the other.
    pub fn symmetric(&self) -> bool {
        (0..self.points.len()).all(|n| self.partner(None, n).is_some())
    }

    /// The point that is the mirror image of another on an even piece.
    fn partner(&self, line: Option<usize>, n: usize) -> Option<usize> {
        let at = self.list(line).get(n)?.at;
        let want = vec2(-at.x, at.y);
        let off = |p: &Point| p.at.distance(want);
        let (i, p) = self.list(line).iter().enumerate().min_by(|a, b| off(a.1).total_cmp(&off(b.1)))?;
        (off(p) < PAIRED).then_some(i)
    }

    /// The edge across from another on an even piece, which may be itself.
    pub(super) fn pair_of(&self, edge: usize) -> Option<usize> {
        let (line, i, j) = self.ends(edge)?;
        let (i, j) = (self.partner(line, i)?, self.partner(line, j)?);
        let n = self.list(line).len();
        // Along the outline it runs the other way; a line across the middle may simply be turned round.
        let first = if (j + 1) % n == i { j } else { i };
        Some(edge - self.ends(edge)?.1 + first).filter(|e| self.ends(*e).is_some_and(|e| e.0 == line))
    }
}

/// A polygon with a margin all round it. Corners are kept sharp, but not for ever.
pub fn grown(poly: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = poly.len();
    if by == 0.0 || n < 3 {
        return poly.to_vec();
    }
    let out = |i: usize| {
        let d = (poly[(i + 1) % n] - poly[i]).normalize_or_zero();
        vec2(d.y, -d.x)
    };
    let mut line = vec![];
    for i in 0..n {
        let (a, b) = (out((i + n - 1) % n), out(i));
        let both = a + b;
        let k = both.length_squared() / 2.0; // 1 + cos of the turn
        if k > 0.25 {
            line.push(poly[i] + both / k * by);
        } else {
            line.extend([poly[i] + a * by, poly[i] + b * by]);
        }
    }
    line
}

impl Design {
    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let d: Self = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if d.version > VERSION {
            return Err("This pattern was made by a newer version of Platen".into());
        }
        Ok(d.tidied())
    }

    /// Write through a temporary file, so that a full disk never leaves half a pattern.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let temp = path.with_extension("pattern.part");
        std::fs::write(&temp, serde_json::to_string_pretty(self).expect("plain data"))
            .and_then(|()| std::fs::rename(&temp, path))
            .map_err(|e| format!("Could not save {}: {e}", path.display()))
    }

    /// Keep only what makes sense. A file may have been edited by hand.
    pub fn tidied(mut self) -> Self {
        let fine = |v: Vec2| v.is_finite() && v.abs().max_element() < REACH * 10.0;
        let good = |p: &Point| {
            let curve = [p.at, p.before, p.after, p.grow].into_iter().all(fine);
            curve && p.elastic.is_finite() && p.fold.is_finite() && p.trim.is_none_or(|t| t.width.is_finite())
        };
        self.version = VERSION;
        if self.fabrics.is_empty() {
            self.fabrics.push(fabric("Cotton jersey 180"));
        }
        for f in &mut self.fabrics {
            let within = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { lo };
            (f.weight, f.thickness) = (within(f.weight, 20.0, 1500.0), within(f.thickness, 0.1, 15.0));
            f.stretch = f.stretch.map(|s| within(s, 0.5, 200.0));
            (f.shear, f.stiff) = (within(f.shear, 0.0, 100.0), within(f.stiff, 0.0, 100.0));
        }
        let mut ids = vec![];
        self.pieces.retain_mut(|p| {
            p.lines.retain(|l| l.points.len() > 1 && l.points.iter().all(good));
            p.prints.retain(|q| fine(q.top) && fine(q.size) && q.size.min_element() > 0.5);
            p.fabric = p.fabric.min(self.fabrics.len() - 1);
            for e in p.points.iter_mut().chain(p.lines.iter_mut().flat_map(|l| &mut l.points)) {
                (e.elastic, e.fold) = (e.elastic.clamp(0.2, 2.0), e.fold.clamp(-180.0, 180.0));
                e.trim.iter_mut().for_each(|t| t.width = t.width.clamp(0.1, 5.0));
            }
            let numbers = [p.out, p.grain, p.margin, p.puff, p.firm, p.shrink.x, p.shrink.y];
            let numbers = numbers.iter().all(|v| v.is_finite());
            p.shrink = p.shrink.clamp(Vec2::splat(-50.0), Vec2::splat(60.0));
            (p.puff, p.firm, p.layer) = (p.puff.clamp(-100.0, 100.0), p.firm.clamp(0.0, 100.0), p.layer.clamp(-9, 9));
            let fits = p.points.len() > 2 && p.points.iter().all(good) && numbers && fine(p.at) && fine(p.slide);
            let new = !ids.contains(&p.id);
            ids.push(p.id);
            (p.margin, p.out) = (p.margin.clamp(0.0, 10.0), p.out.clamp(-5.0, 60.0));
            fits && new && area(&p.outline()) > 0.5 && {
                let (lo, hi) = p.bounds();
                (hi - lo).max_element() < REACH
            }
        });
        for i in 0..self.pieces.len() {
            let twin =
                self.pieces[i].twin.and_then(|t| self.piece(t)).is_some_and(|t| t.twin == Some(self.pieces[i].id));
            if !twin {
                self.pieces[i].twin = None;
            }
        }
        let known = |r: &Run| {
            let there = self.pieces.iter().find(|p| p.id == r.piece).is_some_and(|p| r.edge < p.edges());
            there && (0.0..=1.0).contains(&r.from) && (0.0..=1.0).contains(&r.to) && (r.from - r.to).abs() > 1e-3
        };
        self.seams.retain(|s| known(&s.a) && known(&s.b) && s.fold.is_finite());
        for s in &mut self.seams {
            s.fold = s.fold.clamp(-180.0, 180.0);
            s.zip = s.zip.map(|z| if z.is_finite() { z.clamp(0.0, 1.0) } else { 1.0 });
            s.trim.iter_mut().for_each(|t| t.width = if t.width.is_finite() { t.width.clamp(0.1, 5.0) } else { 0.4 });
        }
        let place = |(id, at): (u32, Vec2)| fine(at) && self.pieces.iter().any(|p| p.id == id);
        self.tacks.retain(|t| place(t.a) && place(t.b));
        for b in self.tacks.iter_mut().filter_map(|t| t.button.as_mut()) {
            b.size = if b.size.is_finite() { b.size.clamp(0.4, 6.0) } else { 1.5 };
        }
        self.pins.retain(|n| fine(n.at) && n.to.is_finite() && self.pieces.iter().any(|p| p.id == n.piece));
        let b = &mut self.body;
        let within = |v: f32, or: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        b.height = within(b.height, 178.0, 80.0, 220.0);
        let base = Body::default();
        (b.chest, b.waist) = (within(b.chest, base.chest, 45.0, 180.0), within(b.waist, base.waist, 40.0, 180.0));
        (b.hips, b.bust) = (within(b.hips, base.hips, 45.0, 180.0), within(b.bust, 0.0, 0.0, 12.0));
        b.arms = within(b.arms, base.arms, 10.0, 88.0);
        if self.pieces.is_empty() {
            let at = [vec2(-20.0, 0.0), vec2(20.0, 0.0), vec2(20.0, 40.0), vec2(-20.0, 40.0)];
            self.pieces.push(Piece { spot: Spot::Front, ..Piece::new(1, "front", at.map(Point::new).to_vec()) });
        }
        for i in 0..self.pieces.len() {
            let (id, name) = (self.pieces[i].id, self.pieces[i].name.clone());
            let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
            self.pieces[i].name = self.free_name(&name, id);
        }
        let mut sizes: Vec<String> = vec![];
        for s in self.sizes.iter().take(16) {
            let s: String = s.chars().filter(|c| !c.is_control()).take(16).collect();
            sizes.push(crate::own::free(if s.trim().is_empty() { "Size" } else { s.trim() }, |n| {
                sizes.iter().any(|o| o == n)
            }));
        }
        if sizes.is_empty() {
            sizes.push("One size".into());
        }
        self.sizes = sizes;
        self.base = self.base.min(self.sizes.len() - 1);
        self
    }

    pub fn index(&self, id: u32) -> Option<usize> {
        self.pieces.iter().position(|p| p.id == id)
    }

    pub fn piece(&self, id: u32) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }

    pub fn piece_mut(&mut self, id: u32) -> Option<&mut Piece> {
        self.pieces.iter_mut().find(|p| p.id == id)
    }

    pub fn free_id(&self) -> u32 {
        self.pieces.iter().map(|p| p.id + 1).max().unwrap_or(1)
    }

    /// A name no other piece has: products tell their pieces apart by it.
    pub fn free_name(&self, name: &str, me: u32) -> String {
        let name = if name.trim().is_empty() { "piece" } else { name.trim() };
        crate::own::free(name, |n| self.pieces.iter().any(|p| p.id != me && p.name == n))
    }

    // --- Changing it ---------------------------------------------------------------------------

    /// Change a piece, and its other half or its twin with it.
    pub fn alter(&mut self, id: u32, change: impl FnOnce(&mut Piece)) {
        let Some(i) = self.index(id) else { return };
        change(&mut self.pieces[i]);
        let Some(t) = self.pieces[i].twin.and_then(|t| self.index(t)) else { return };
        let mirrored = self.pieces[i].mirrored();
        let old = &self.pieces[t];
        self.pieces[t] = Piece {
            id: old.id,
            name: old.name.clone(),
            at: old.at,
            twin: old.twin,
            prints: old.prints.clone(),
            even: old.even,
            ..mirrored
        };
    }

    /// Move a point, and the one across from it on an even piece.
    pub fn move_point(&mut self, id: u32, line: Option<usize>, n: usize, to: Vec2) {
        self.alter(id, |p| {
            let partner = p.partner(line, n).filter(|_| p.even);
            let list = p.list_mut(line);
            // One that is its own mirror image stays in the middle.
            list[n].at = if partner == Some(n) { vec2(0.0, to.y) } else { to };
            if let Some(m) = partner.filter(|m| *m != n) {
                list[m].at = vec2(-to.x, to.y);
            }
        });
    }

    /// Pull a handle. The one opposite turns along where the curve runs through the point smoothly.
    pub fn move_handle(&mut self, id: u32, line: Option<usize>, n: usize, after: bool, to: Vec2, apart: bool) {
        self.alter(id, |p| {
            let partner = p.partner(line, n).filter(|_| p.even);
            let q = &mut p.list_mut(line)[n];
            let (mine, other) = if after { (&mut q.after, &mut q.before) } else { (&mut q.before, &mut q.after) };
            let smooth = !apart
                && *other != Vec2::ZERO
                && (mine.normalize_or_zero() + other.normalize_or_zero()).length() < 0.05;
            *mine = to;
            if smooth || partner == Some(n) {
                *other = -to.normalize_or_zero() * other.length();
            }
            if partner == Some(n) {
                // In the middle both sides are the same, so the curve runs level.
                let reach = to.length() * if to.x < 0.0 { -1.0 } else { 1.0 };
                (*mine, *other) = (vec2(reach, 0.0), vec2(-reach, 0.0));
            }
            if let Some(m) = partner.filter(|m| *m != n) {
                let twin = p.list(line)[n].mirrored();
                let q = &mut p.list_mut(line)[m];
                (q.before, q.after) = (twin.before, twin.after);
            }
        });
    }

    /// Make a point a smooth curve, or a corner again.
    pub fn round_point(&mut self, id: u32, line: Option<usize>, n: usize) {
        let Some(p) = self.piece(id) else { return };
        let list = p.list(line);
        let Some(q) = list.get(n) else { return };
        let (a, b) = (list[(n + list.len() - 1) % list.len()].at, list[(n + 1) % list.len()].at);
        let round = q.before == Vec2::ZERO && q.after == Vec2::ZERO;
        let way = (b - a).normalize_or_zero();
        let (before, after) =
            if round { (-way * q.at.distance(a) / 3.0, way * q.at.distance(b) / 3.0) } else { Default::default() };
        self.alter(id, |p| {
            let partner = p.partner(line, n).filter(|m| p.even && *m != n);
            let list = p.list_mut(line);
            (list[n].before, list[n].after) = (before, after);
            if let Some(m) = partner {
                let twin = list[n].mirrored();
                (list[m].before, list[m].after) = (twin.before, twin.after);
            }
        });
    }

    /// Say how far a point moves from one size to the next.
    pub fn grow_point(&mut self, id: u32, line: Option<usize>, n: usize, by: Vec2) {
        self.alter(id, |p| {
            let partner = p.partner(line, n).filter(|_| p.even);
            let list = p.list_mut(line);
            list[n].grow = if partner == Some(n) { vec2(0.0, by.y) } else { by };
            if let Some(m) = partner.filter(|m| *m != n) {
                list[m].grow = vec2(-by.x, by.y);
            }
        });
    }

    /// Add a point on an edge without changing its shape. Seams keep to the same stretch of cloth.
    pub fn split(&mut self, id: u32, edge: usize, t: f32) {
        let t = t.clamp(0.02, 0.98);
        let Some(p) = self.piece(id) else { return };
        let twin = p.twin;
        let mut at = vec![(edge, t)];
        match p.pair_of(edge).filter(|_| p.even) {
            // The edge that crosses the middle is its own mirror image.
            Some(m) if m == edge && (t - 0.5).abs() < 0.05 => at[0].1 = 0.5,
            Some(m) => at.push((m, 1.0 - t)),
            None => {}
        }
        at.sort_by(|a, b| b.partial_cmp(a).expect("no such numbers"));
        let mut last = (usize::MAX, 1.0);
        for (e, t) in at {
            let whole = if last.0 == e { last.1 } else { 1.0 };
            last = (e, t);
            let Some(n) = self.piece(id).map(|p| p.points.len()) else { return };
            self.insert(id, e, t / whole);
            if let Some(twin) = twin {
                let (e, t) = if e < n { (n - 1 - e, 1.0 - t / whole) } else { (e, t / whole) };
                self.renumber(twin, e, t);
            }
        }
        self.alter(id, |_| ());
    }

    pub(super) fn insert(&mut self, id: u32, edge: usize, t: f32) {
        let Some(p) = self.piece_mut(id) else { return };
        let (Some((line, i, j)), Some([a, b, c, d])) = (p.ends(edge), p.bezier(edge)) else { return };
        // By length on the edge, by the curve's own number in its sums.
        let flat = curve([a, b, c, d]);
        let total = length(&flat);
        let mut walked = 0.0;
        let k = flat.windows(2).enumerate().find_map(|(n, w)| {
            let d = w[0].distance(w[1]);
            let here = (n as f32 + (t * total - walked) / d.max(1e-6)) / (flat.len() - 1) as f32;
            walked += d;
            (walked >= t * total).then_some(here)
        });
        let k = k.unwrap_or(t).clamp(0.0, 1.0);
        let list = p.list_mut(line);
        let mut new = Point { at: a.lerp(d, k), grow: list[i].grow.lerp(list[j].grow, k), ..list[i] };
        (new.before, new.after) = (Vec2::ZERO, Vec2::ZERO);
        if a != b || c != d {
            let (ab, bc, cd) = (a.lerp(b, k), b.lerp(c, k), c.lerp(d, k));
            let (abc, bcd) = (ab.lerp(bc, k), bc.lerp(cd, k));
            new.at = abc.lerp(bcd, k);
            (new.before, new.after) = (abc - new.at, bcd - new.at);
            (list[i].after, list[j].before) = (ab - a, cd - d);
        }
        list.insert(i + 1, new);
        self.renumber(id, edge, t);
    }

    /// Edge `edge` of a piece has become two: seams go on where they were.
    fn renumber(&mut self, id: u32, edge: usize, t: f32) {
        let mut out = vec![];
        for s in std::mem::take(&mut self.seams) {
            let mut parts = vec![s];
            for side in [0, 1] {
                parts = parts
                    .into_iter()
                    .flat_map(|s| {
                        let (mine, other) = if side == 0 { (s.a, s.b) } else { (s.b, s.a) };
                        let join =
                            |a: Run, b: Run| if side == 0 { Seam { a, b, ..s } } else { Seam { a: b, b: a, ..s } };
                        if mine.piece != id || mine.edge < edge {
                            return vec![s];
                        }
                        if mine.edge > edge {
                            return vec![join(Run { edge: mine.edge + 1, ..mine }, other)];
                        }
                        // In shares of the two new edges.
                        let first = |v: f32| (v / t).clamp(0.0, 1.0);
                        let second = |v: f32| ((v - t) / (1.0 - t)).clamp(0.0, 1.0);
                        let cut = mine.share(t).filter(|c| (1e-3..0.999).contains(c));
                        let of = |r: Run| {
                            let late = (r.from + r.to) / 2.0 > t;
                            let f = |v| if late { second(v) } else { first(v) };
                            Run { edge: edge + usize::from(late), from: f(r.from), to: f(r.to), ..r }
                        };
                        match cut {
                            None => vec![join(of(mine), other)],
                            Some(c) => [(0.0, c), (c, 1.0)]
                                .map(|(x, y)| {
                                    let m = Run { from: mine.at(x), to: mine.at(y), ..mine };
                                    let o = Run { from: other.at(x), to: other.at(y), ..other };
                                    join(of(m), o)
                                })
                                .to_vec(),
                        }
                    })
                    .collect();
            }
            out.extend(parts);
        }
        self.seams = out;
    }

    /// Take a point away. Its two edges become one, and what was sewn to them has to be sewn again.
    pub fn remove_point(&mut self, id: u32, line: Option<usize>, n: usize) {
        let Some(p) = self.piece(id) else { return };
        let mut gone = vec![n];
        gone.extend(p.partner(line, n).filter(|m| p.even && *m != n));
        if line.is_none() && p.points.len() < 3 + gone.len() {
            return;
        }
        if let Some(l) = line.filter(|l| p.lines[*l].points.len() < 2 + gone.len()) {
            return self.remove_line(id, l);
        }
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for n in gone {
            let Some(p) = self.piece(id) else { return };
            let start = line.map_or(0, |l| p.points.len() + p.lines[..l].iter().map(Line::edges).sum::<usize>());
            let (count, closed) = (p.list(line).len(), line.is_none_or(|l| p.lines[l].closed));
            let before = if n == 0 && closed { count - 1 } else { n.saturating_sub(1) };
            let (a, b) = (start + before, start + n.min(count - 1 - usize::from(!closed)));
            let twin = p.twin;
            let hit = |r: &Run, id: u32, a: usize, b: usize| r.piece == id && (r.edge == a || r.edge == b);
            let (x, y) = (p.across(a), p.across(b));
            self.seams
                .retain(|s| [s.a, s.b].iter().all(|r| !hit(r, id, a, b) && twin.is_none_or(|t| !hit(r, t, x, y))));
            // The edge that started at the point is gone; the numbers after it move up.
            for (who, at) in [(Some(id), b.max(a)), (twin, x.max(y))] {
                for s in &mut self.seams {
                    for r in [&mut s.a, &mut s.b] {
                        if Some(r.piece) == who && r.edge > at {
                            r.edge -= 1;
                        }
                    }
                }
            }
            let i = self.index(id).expect("it is there");
            let p = &mut self.pieces[i];
            p.list_mut(line).remove(n);
            if n == 0 && line.is_none() {
                // Numbers start at the next point now. Those of a twin happen to stay.
                for r in self.seams.iter_mut().flat_map(|s| [&mut s.a, &mut s.b]) {
                    if r.piece == id && r.edge < count - 1 {
                        r.edge = (r.edge + count - 2) % (count - 1);
                    }
                }
            }
        }
        self.alter(id, |_| ());
    }

    pub fn remove_line(&mut self, id: u32, l: usize) {
        let Some(p) = self.piece(id) else { return };
        let start = p.points.len() + p.lines[..l].iter().map(Line::edges).sum::<usize>();
        let (end, twin) = (start + p.lines[l].edges(), p.twin);
        let mine = |r: &Run| r.piece == id || Some(r.piece) == twin;
        self.seams.retain(|s| ![s.a, s.b].iter().any(|r| mine(r) && (start..end).contains(&r.edge)));
        for s in &mut self.seams {
            for r in [&mut s.a, &mut s.b] {
                if (r.piece == id || Some(r.piece) == twin) && r.edge >= end {
                    r.edge -= end - start;
                }
            }
        }
        self.alter(id, |p| _ = p.lines.remove(l));
    }

    pub fn remove_piece(&mut self, id: u32) {
        self.pieces.retain(|p| p.id != id);
        self.seams.retain(|s| s.a.piece != id && s.b.piece != id);
        self.pins.retain(|p| p.piece != id);
        self.tacks.retain(|t| t.a.0 != id && t.b.0 != id);
        for p in &mut self.pieces {
            if p.twin == Some(id) {
                p.twin = None;
            }
        }
    }

    /// Add a copy next to a piece; as its mirror image it changes along with it.
    pub fn copy(&mut self, id: u32, mirror: bool) -> Option<u32> {
        let new = self.free_id();
        let p = self.piece(id)?.clone();
        let (lo, hi) = p.bounds();
        let mut q = if mirror { p.mirrored() } else { p.clone() };
        let swap = [("left", "right"), ("Left", "Right")].into_iter().find_map(|(a, b)| {
            let there = |w: &str| mirror && p.name.contains(w);
            if there(a) { Some(p.name.replacen(a, b, 1)) } else { there(b).then(|| p.name.replacen(b, a, 1)) }
        });
        (q.id, q.name) = (new, self.free_name(&swap.unwrap_or_else(|| p.name.clone()), new));
        q.at = p.at + vec2(hi.x - lo.x + 4.0, 0.0);
        q.prints.clear();
        q.twin = (mirror && p.twin.is_none()).then_some(id);
        if q.twin.is_some() {
            self.piece_mut(id)?.twin = Some(new);
        }
        // Whatever a piece is sewn to itself, so is its copy.
        let own: Vec<Seam> = self.seams.iter().filter(|s| s.a.piece == id && s.b.piece == id).copied().collect();
        self.seams.extend(own.iter().map(|s| {
            let to = |r: Run| {
                let turned = mirror && r.edge < p.points.len();
                let edge = if turned { p.across(r.edge) } else { r.edge };
                let (from, to) = if turned { (1.0 - r.from, 1.0 - r.to) } else { (r.from, r.to) };
                Run { piece: new, edge, from, to }
            };
            Seam { a: to(s.a), b: to(s.b), ..*s }
        }));
        self.pieces.push(q);
        Some(new)
    }

    /// The part of an edge nothing is sewn to yet, at a place on it. All of it when all of it is sewn.
    pub fn free_run(&self, piece: u32, edge: usize, t: f32) -> Run {
        let mut run = Run::whole(piece, edge);
        for r in self.seams.iter().flat_map(|s| [s.a, s.b]).filter(|r| r.piece == piece && r.edge == edge) {
            let (lo, hi) = (r.from.min(r.to), r.from.max(r.to));
            if hi <= t {
                run.from = run.from.max(hi);
            } else if lo >= t {
                run.to = run.to.min(lo);
            }
        }
        run
    }

    /// Join two edges where they were pressed: the ends nearest to the two presses come together.
    /// With `same` the longer one is sewn only as far as the shorter goes, and the rest stays free.
    pub fn sew(&mut self, (p, e, t): (u32, usize, f32), (q, f, u): (u32, usize, f32), same: bool) {
        if (p, e) == (q, f) {
            return;
        }
        let (mut a, mut b) = (self.free_run(p, e, t), self.free_run(q, f, u));
        if a.share(t).is_some_and(|s| s > 0.5) {
            a = a.turned();
        }
        if b.share(u).is_some_and(|s| s > 0.5) {
            b = b.turned();
        }
        if same {
            let long = |r: &Run| self.piece(r.piece).map_or(0.0, |p| p.length(r.edge)) * (r.to - r.from).abs();
            let (x, y) = (long(&a), long(&b));
            let least = x.min(y);
            for (r, l) in [(&mut a, x), (&mut b, y)] {
                r.to = r.from + (r.to - r.from) * least / l.max(1e-3);
            }
        }
        self.seams.push(Seam::new(a, b));
    }

    /// The same place on the other half of an even piece, or on its twin.
    pub fn across(&self, (id, edge, t): (u32, usize, f32)) -> Option<(u32, usize, f32)> {
        let p = self.piece(id)?;
        let at = *slice(&p.line(edge), 0.0, t).last()?;
        let (other, edge) = match p.twin.and_then(|t| self.piece(t)) {
            Some(twin) => (twin, p.across(edge)),
            None if p.even => (p, p.pair_of(edge)?),
            None => return None,
        };
        Some((other.id, edge, nearest(&other.line(edge), vec2(-at.x, at.y)).0))
    }

    /// Where a seam starts or ends along an edge: marks that meet when it is sewn.
    pub fn notches(&self, id: u32) -> Vec<Vec2> {
        let Some(p) = self.piece(id) else { return vec![] };
        let mine = self.seams.iter().flat_map(|s| [s.a, s.b]).filter(|r| r.piece == id && r.edge < p.points.len());
        let mut out: Vec<Vec2> = vec![];
        for r in mine {
            for t in [r.from, r.to].into_iter().filter(|t| (0.002..0.998).contains(t)) {
                let at = slice(&p.line(r.edge), 0.0, t).last().copied().unwrap_or_default();
                if out.iter().all(|o| o.distance(at) > 0.1) {
                    out.push(at);
                }
            }
        }
        out
    }

    /// What is worth a look before it is cut: the piece it is about, and what is wrong in words.
    pub fn checks(&self) -> Vec<(u32, String)> {
        let mut all = vec![];
        for p in &self.pieces {
            if !p.still && !self.seams.iter().any(|s| s.a.piece == p.id || s.b.piece == p.id) {
                all.push((p.id, format!("“{}” is not sewn to anything", p.name)));
            }
        }
        let elastic = |r: &Run| {
            let p = self.piece(r.piece);
            p.and_then(|p| p.ends(r.edge).map(|(l, i, _)| p.list(l)[i].elastic)).unwrap_or(1.0)
        };
        let knit = |r: &Run| self.piece(r.piece).map_or(0.0, |p| self.fabrics[p.fabric].stretch[0]);
        for s in &self.seams {
            let [a, b] = [s.a, s.b].map(|r| self.run_length(&r) * elastic(&r));
            let (least, most) = (a.min(b), a.max(b));
            // Ribbing is cut short on purpose, to be pulled to fit.
            let eased = if a < b { knit(&s.a) } else { knit(&s.b) } >= 35.0;
            if most - least > 0.6 && most > least * if eased { 1.6 } else { 1.04 } {
                let name = |r: &Run| self.piece(r.piece).map_or("", |p| p.name.as_str());
                let (short, long) = if a < b { (name(&s.a), name(&s.b)) } else { (name(&s.b), name(&s.a)) };
                let more = (most / least.max(0.1) - 1.0) * 100.0;
                all.push((s.a.piece, format!("“{long}” is {more:.0}% longer than “{short}” where they are sewn")));
            }
        }
        all
    }

    /// How long a run is, cm.
    pub fn run_length(&self, r: &Run) -> f32 {
        self.piece(r.piece).map_or(0.0, |p| p.length(r.edge) * (r.to - r.from).abs())
    }

    /// The seams on an edge at a place.
    pub fn seams_at(&self, piece: u32, edge: usize, t: f32) -> impl Iterator<Item = usize> {
        let on = move |s: &Seam| s.a.covers(piece, edge, t) || s.b.covers(piece, edge, t);
        self.seams.iter().enumerate().filter(move |(_, s)| on(s)).map(|(i, _)| i)
    }

    // --- Making it -----------------------------------------------------------------------------

    /// The same garment some sizes up or down.
    pub fn graded(&self, steps: f32) -> Self {
        let mut d = self.clone();
        for p in &mut d.pieces {
            let lists =
                std::iter::once((&mut p.points, true)).chain(p.lines.iter_mut().map(|l| (&mut l.points, l.closed)));
            for (list, closed) in lists {
                let old: Vec<Vec2> = list.iter().map(|q| q.at).collect();
                list.iter_mut().for_each(|q| q.at += q.grow * steps);
                // Curves keep their character: handles grow with what they span, across and up by themselves.
                let n = list.len();
                for i in 0..if closed { n } else { n - 1 } {
                    let j = (i + 1) % n;
                    let (new, was) = (list[j].at - list[i].at, old[j] - old[i]);
                    let all = new.length() / was.length().max(1e-3);
                    let k = Vec2::from_array([0, 1].map(|a| if was[a].abs() > 1.0 { new[a] / was[a] } else { all }));
                    list[i].after *= k;
                    list[j].before *= k;
                }
            }
        }
        d
    }

    /// In one of its sizes.
    pub fn sized(&self, size: usize) -> Self {
        self.graded(size as f32 - self.base as f32)
    }

    /// Width and height of the largest piece on the front, which is what size charts are about.
    pub fn measure(&self) -> Vec2 {
        let front = |p: &&Piece| matches!(p.spot, Spot::Front | Spot::SkirtFront | Spot::LeftLegFront);
        let size = |p: &Piece| {
            let (lo, hi) = p.bounds();
            hi - lo
        };
        let all = self.pieces.iter().filter(front).map(size);
        let all = all.reduce(|a, b| if b.element_product() > a.element_product() { b } else { a });
        all.or_else(|| self.pieces.first().map(size)).unwrap_or(Vec2::splat(10.0))
    }

    /// Cut it: edges divided where seams start and end, so that they can be joined one to one.
    pub fn cut(&self) -> Garment {
        let mut stops: Vec<Vec<Vec<f32>>> = self.pieces.iter().map(|p| vec![vec![0.0, 1.0]; p.edges()]).collect();
        let long: Vec<Vec<f32>> = self.pieces.iter().map(|p| (0..p.edges()).map(|e| p.length(e)).collect()).collect();
        let seams = self.seams.iter().filter(|s| !s.off).filter_map(Seam::shut);
        let seams: Vec<(Seam, usize, usize)> =
            seams.filter_map(|s| Some((s, self.index(s.a.piece)?, self.index(s.b.piece)?))).collect();
        let mut add = |p: usize, e: usize, t: f32| {
            let list = &mut stops[p][e];
            // Closer than half a millimetre is the same place.
            let new = list.iter().all(|s| (s - t).abs() * long[p][e] > 0.05);
            if new {
                list.push(t);
            }
            new
        };
        for (s, p, q) in &seams {
            for t in [0.0, 1.0] {
                add(*p, s.a.edge, s.a.at(t));
                add(*q, s.b.edge, s.b.at(t));
            }
        }
        // A seam that ends halfway along another divides what that one is sewn to as well.
        for _ in 0..8 {
            let mut more = false;
            for (s, p, q) in &seams {
                for (from, to, here, there) in [(s.a, s.b, *p, *q), (s.b, s.a, *q, *p)] {
                    for t in stops[here][from.edge].clone() {
                        if let Some(k) = from.share(t) {
                            let list = &mut stops[there][to.edge];
                            let t = to.at(k.clamp(0.0, 1.0));
                            if list.iter().all(|s| (s - t).abs() * long[there][to.edge] > 0.05) {
                                list.push(t);
                                more = true;
                            }
                        }
                    }
                }
            }
            if !more {
                break;
            }
        }
        let mut pieces = vec![];
        // parts[piece][edge] = (from, to, number in the garment)
        let mut parts: Vec<Vec<Vec<(f32, f32, usize)>>> = vec![];
        for (i, p) in self.pieces.iter().enumerate() {
            let (mut edges, mut mine) = (vec![], vec![]);
            for e in 0..p.edges() {
                let line = p.line(e);
                let (on, start, _) = p.ends(e).expect("it is one of its edges");
                let at = p.list(on)[start];
                stops[i][e].sort_by(f32::total_cmp);
                let mut list = vec![];
                for w in stops[i][e].windows(2) {
                    list.push((w[0], w[1], edges.len()));
                    let finish = if at.raw { Finish::Plain } else { Finish::Hem };
                    let line = slice(&line, w[0], w[1]);
                    let Point { elastic, fold, tape, .. } = at;
                    edges.push(Edge { line, finish, segments: 1, elastic, fold, tape });
                }
                mine.push(list);
            }
            let outline = p.outline();
            let own = seams.iter().filter(|(s, a, b)| a == b && *a == i && s.a.edge != s.b.edge);
            let tube = own.flat_map(|(s, ..)| [s.a.edge, s.b.edge]).flat_map(|e| p.line(e)).map(|q| q.y);
            let tube =
                tube.fold(None, |t: Option<(f32, f32)>, y| Some(t.map_or((y, y), |(a, b)| (a.min(y), b.max(y)))));
            let f = &self.fabrics[p.fabric.min(self.fabrics.len() - 1)];
            let inner = edges.split_off(mine[..p.points.len()].iter().map(Vec::len).sum());
            let put = Put { spot: p.spot, slide: p.slide, out: p.out + f32::from(p.layer) * 2.0, tube };
            pieces.push(cloth::Piece {
                name: mesh::name(&p.name),
                material: f.material,
                edges,
                inner,
                holes: {
                    let holes = p.lines.iter().filter(|l| l.hole && l.closed);
                    holes.map(|l| Piece { points: l.points.clone(), lines: vec![], ..p.clone() }.outline()).collect()
                },
                place: put.on(self.body, &outline),
                flat: p.at,
                give: f.give(p),
                still: p.still,
                layer: p.layer,
                puff: p.puff * 40.0,
            });
            parts.push(mine);
        }
        let mut sewn = vec![];
        for (s, p, q) in &seams {
            let along = |r: &Run, i: usize| {
                let (lo, hi) = (r.from.min(r.to), r.from.max(r.to));
                let mid = |x: &&(f32, f32, usize)| (lo..=hi).contains(&((x.0 + x.1) / 2.0));
                let mut l: Vec<usize> = parts[i][r.edge].iter().filter(mid).map(|x| x.2).collect();
                if r.to < r.from {
                    l.reverse();
                }
                l
            };
            let flip = (s.a.to > s.a.from) == (s.b.to > s.b.from);
            for (a, b) in along(&s.a, *p).into_iter().zip(along(&s.b, *q)) {
                if (*p, a) == (*q, b) {
                    continue; // sewn to itself on the spot
                }
                sewn.push(cloth::Seam { a: (*p, a), b: (*q, b), flip });
                for (i, e) in [(*p, a), (*q, b)] {
                    let piece: &mut cloth::Piece = &mut pieces[i];
                    let n = piece.edges.len();
                    let edge = if e < n { &mut piece.edges[e] } else { &mut piece.inner[e - n] };
                    edge.finish = Finish::Seam;
                    if s.fold != 0.0 {
                        edge.fold = s.fold;
                    }
                }
            }
        }
        Garment { pieces, seams: sewn }
    }

    /// Without what is left out for now, if anything is.
    pub fn worn(&self) -> Option<Self> {
        let gone = |id: u32| self.piece(id).is_none_or(|p| p.off);
        self.pieces.iter().any(|p| p.off).then(|| {
            let mut d = self.clone();
            d.seams.retain(|s| !gone(s.a.piece) && !gone(s.b.piece));
            d.pins.retain(|p| !gone(p.piece));
            d.tacks.retain(|t| !gone(t.a.0) && !gone(t.b.0));
            d.pieces.retain(|p| !p.off);
            d
        })
    }

    /// The particles of a sewn garment that hold it up.
    pub fn hold(&self, c: &mut cloth::Cloth) {
        c.held.clear();
        for n in &self.pins {
            if let Some(p) = self.index(n.piece).and_then(|i| c.nearest(i, n.at)) {
                c.held.insert(p, n.to);
            }
        }
        // A bag nobody holds would fall for ever.
        if self.pins.is_empty() && self.body.form == Form::Contents {
            let top = c.pos.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            for i in (0..c.pos.len()).filter(|i| c.pos[*i].y > top - 0.25) {
                c.held.insert(i, c.pos[i]);
            }
        }
    }

    /// A number for everything that decides how it hangs. Moving a piece on the table changes nothing there.
    pub fn stamp(&self) -> u64 {
        let mut d = self.clone();
        d.sizes.clear();
        for p in &mut d.pieces {
            (p.at, p.margin, p.twin, p.even) = (Vec2::ZERO, 0.0, None, false);
            p.prints.clear();
            let lines = p.lines.iter_mut().flat_map(|l| &mut l.points);
            p.points.iter_mut().chain(lines).for_each(|q| q.grow = Vec2::ZERO);
        }
        for f in &mut d.fabrics {
            (f.rgb, f.name) = (None, String::new());
        }
        let mut h = DefaultHasher::new();
        // Garments are kept with this number. With 1 some were kept torn; one more has all of them sewn again.
        (2, d.base, serde_json::to_string(&d).expect("plain data")).hash(&mut h);
        h.finish()
    }

    /// Everywhere it takes print. A product needs at least one such place, so there always is one.
    pub fn prints(&self) -> Vec<(&Piece, Print)> {
        let mut all: Vec<(&Piece, Print)> = vec![];
        for (piece, p) in self.pieces.iter().filter(|p| !p.off).flat_map(|p| p.prints.iter().map(move |q| (p, q))) {
            let name = crate::own::free(&p.name, |n| all.iter().any(|a| a.1.name == n));
            all.push((piece, Print { name, ..p.clone() }));
        }
        if all.is_empty() {
            let size = |p: &&Piece| area(&p.outline());
            let largest = self.pieces.iter().filter(|p| !p.off).max_by(|a, b| size(a).total_cmp(&size(b)));
            all.extend(largest.map(|p| (p, p.print("Front"))));
        }
        all
    }

    /// The pieces of an earlier cut that are still there, for [`cloth::Cloth::follow`].
    pub fn same(&self, old: &Design) -> Vec<Option<usize>> {
        self.pieces.iter().map(|p| old.index(p.id)).collect()
    }

    /// The panel each piece of a cut becomes in the mesh keeps its number.
    pub fn of(&self, cut: &[Cut], vertex: usize) -> Option<u32> {
        cut.iter().position(|c| c.verts.contains(&vertex)).and_then(|i| self.pieces.get(i)).map(|p| p.id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::blocks;
    use super::super::cloth::{Cloth, Fall};
    use super::*;

    fn square(id: u32, side: f32) -> Piece {
        let at = [(0.0, 0.0), (side, 0.0), (side, side), (0.0, side)];
        Piece::new(id, &format!("piece {id}"), at.map(|(x, y)| Point::new(vec2(x, y))).to_vec())
    }

    /// The same stretches of cloth, whatever the edges are called.
    fn ends(d: &Design) -> Vec<[Vec2; 4]> {
        let at = |r: &Run, t: f32| {
            let line = d.piece(r.piece).unwrap().line(r.edge);
            if t == 0.0 { line[0] } else { slice(&line, 0.0, t)[..].last().copied().unwrap() }
        };
        let mut all: Vec<_> = d
            .seams
            .iter()
            .map(|s| [at(&s.a, s.a.from), at(&s.a, s.a.to), at(&s.b, s.b.from), at(&s.b, s.b.to)])
            .collect();
        all.sort_by(|a, b| a.map(|v| v.to_array()).partial_cmp(&b.map(|v| v.to_array())).unwrap());
        all
    }

    fn alike(a: &[[Vec2; 4]], b: &[[Vec2; 4]]) -> bool {
        a.len() == b.len() && a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| a.distance(*b) < 0.1)
    }

    #[test]
    fn a_point_added_and_taken_away_leaves_shape_and_seams_alone() {
        let d = blocks::start("T-shirt").unwrap();
        for piece in &d.pieces {
            for e in 0..piece.points.len() {
                let mut now = d.clone();
                let (n, was) = (piece.points.len(), piece.outline());
                now.split(piece.id, e, 0.4);
                let p = now.piece(piece.id).unwrap();
                assert!(p.points.len() > n, "{} {e}", piece.name);
                let now_is = p.outline();
                let off = now_is.iter().map(|q| {
                    (0..was.len()).map(|i| to_segment(*q, was[i], was[(i + 1) % was.len()])).fold(f32::MAX, f32::min)
                });
                assert!(off.fold(0.0, f32::max) < 0.05, "{} changed its shape", piece.name);
                assert_eq!(now, now.clone().tidied(), "a seam of {} lost its edge", piece.name);
                let sum = |d: &Design| d.seams.iter().map(|s| d.run_length(&s.a) + d.run_length(&s.b)).sum::<f32>();
                assert!((sum(&now) - sum(&d)).abs() < 0.5, "{} {e}: {} to {}", piece.name, sum(&d), sum(&now));
                // What is joined stays level on both sides.
                for s in &now.seams {
                    let (a, b) = (now.run_length(&s.a), now.run_length(&s.b));
                    let rib = now.piece(s.a.piece).unwrap().fabric != now.piece(s.b.piece).unwrap().fabric;
                    assert!(rib || (a - b).abs() < 1.0, "{} {e}: {a} to {b}", piece.name);
                }
            }
        }
    }

    #[test]
    fn taking_the_first_point_away_keeps_the_other_seams_in_place() {
        for n in 0..4 {
            let mut d = Design { pieces: vec![square(1, 10.0), square(2, 10.0)], ..Design::default() };
            for e in 0..4 {
                d.seams.push(Seam::new(Run::whole(1, e), Run::whole(2, e)));
            }
            let all = ends(&d);
            d.remove_point(1, None, n);
            let gone = d.piece(1).unwrap();
            assert_eq!((gone.points.len(), d.seams.len()), (3, 2));
            assert!(ends(&d).iter().all(|s| alike(&[*s], &[*all.iter().find(|a| alike(&[**a], &[*s])).unwrap()])));
        }
    }

    #[test]
    fn halves_and_twins_change_together() {
        let mut d = blocks::start("Hoodie").unwrap();
        let id = |d: &Design, n: &str| d.pieces.iter().find(|p| p.name == n).unwrap().id;
        let (front, left, right) = (id(&d, "front"), id(&d, "left sleeve"), id(&d, "right sleeve"));
        let at = d.piece(front).unwrap().points[1].at;
        d.move_point(front, None, 1, at + vec2(3.0, 0.0));
        let p = d.piece(front).unwrap();
        assert!(p.points.iter().any(|q| q.at.distance(vec2(-at.x - 3.0, at.y)) < 0.01), "the other half stayed");

        let cuff = d.piece(left).unwrap().points[0].at;
        d.move_point(left, None, 0, cuff - vec2(2.0, 0.0));
        let same = |d: &Design| {
            let (a, b) = (d.piece(left).unwrap(), d.piece(right).unwrap());
            (0..a.edges()).all(|e| (a.length(e) - b.length(b.across(e))).abs() < 0.01)
        };
        assert!(same(&d));
        d.split(left, 2, 0.5);
        assert!(same(&d) && d == d.clone().tidied());
        assert_eq!(d.piece(left).unwrap().points.len(), d.piece(right).unwrap().points.len());
    }

    #[test]
    fn sewing_joins_the_ends_that_were_pressed() {
        let mut d = Design { pieces: vec![square(1, 10.0), square(2, 20.0)], ..Design::default() };
        d.sew((1, 1, 0.1), (2, 3, 0.9), true);
        let s = d.seams[0];
        assert_eq!((s.a.from, s.a.to), (0.0, 1.0));
        assert_eq!((s.b.from, s.b.to), (1.0, 0.5), "only as far as the shorter one goes");
        // The rest of the long edge is still free, and the next one goes there.
        d.pieces.push(square(3, 10.0));
        d.sew((3, 0, 0.1), (2, 3, 0.2), true);
        assert_eq!((d.seams[1].b.from, d.seams[1].b.to), (0.0, 0.5));

        let mut g = d.cut();
        assert_eq!(g.pieces[1].edges.len(), 5, "the long edge is divided where the seams meet");
        let c = Cloth::sew(&mut g, 2.0).unwrap();
        assert!(c.pos.len() < c.uv.len() - 8, "seams share their particles");
    }

    #[test]
    fn every_garment_is_sewn_shut_and_stays_on() {
        for name in blocks::ALL {
            let d = blocks::start(name).unwrap();
            let mut g = d.cut();
            let mut c = Cloth::sew(&mut g, 2.5).unwrap();
            d.hold(&mut c);
            // Openings are the edges only one triangle has.
            let mut sides = std::collections::HashMap::new();
            for t in &c.tris {
                for k in 0..3 {
                    let (a, b) = (c.particle[t[k]], c.particle[t[(k + 1) % 3]]);
                    *sides.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            let mut next: std::collections::HashMap<usize, Vec<usize>> = Default::default();
            for (a, b) in sides.iter().filter(|s| *s.1 == 1).map(|s| *s.0) {
                next.entry(a).or_default().push(b);
                next.entry(b).or_default().push(a);
            }
            let mut holes = 0;
            while let Some(first) = next.keys().next().copied() {
                let mut todo = vec![first];
                while let Some(p) = todo.pop() {
                    todo.extend(next.remove(&p).unwrap_or_default());
                }
                holes += 1;
            }
            let want = match *name {
                "Joggers" | "Shorts" => 3,
                "Skirt" | "Pleated skirt" => 2,
                "Hoodie" | "Zip hoodie" => 6, // the face, the waist, two cuffs and the two sides of the pocket
                "Tote bag" => 3,
                _ => 4,
            };
            assert_eq!(holes, want, "{name}");

            c.fall(&d.body, Fall::GATHER, 0.3);
            c.fall(&d.body, Fall::DROP, 0.5);
            assert!(c.pos.iter().all(|p| p.is_finite()), "{name} flew apart");
            let low = c.pos.iter().fold(f32::MAX, |a, p| a.min(p.y));
            assert!(low > d.body.floor(), "{name} went through the floor");
            let (mean, _) = c.strain();
            assert!(mean < 0.08, "{name} is stretched by {:.0}%", mean * 100.0);

            // What is worn round the waist stays there.
            if !matches!(*name, "Joggers" | "Shorts" | "Skirt" | "Pleated skirt") {
                continue;
            }
            let n = d.pieces.iter().position(|p| p.name == "waistband").unwrap();
            let height = |c: &Cloth| {
                let all = c.tris[c.pieces[n].tris.clone()].as_flattened();
                all.iter().map(|i| c.pos[c.particle[*i]].y).sum::<f32>() / all.len() as f32
            };
            c.fall(&d.body, Fall::SETTLE, 2.1);
            let before = height(&c);
            c.fall(&d.body, Fall::SETTLE, 2.0);
            assert!(before - height(&c) < 1.0, "{name} slides down from {before} to {}", height(&c));
        }
    }
}
