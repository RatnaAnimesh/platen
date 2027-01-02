//! Cut, sew and drape: pattern pieces become one particle system, solved with small-step XPBD.

use super::body::{Body, Figure, Form, Still};
use crate::mesh::{EDGE_MAX, Material};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// How long elastic makes it, as a share of its length on the pattern.
    pub elastic: f32,
    /// Degrees the cloth is folded here, away from the outside.
    pub fold: f32,
    /// It does not stretch.
    pub tape: bool,
}

/// How a cloth behaves, as the solver wants it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Give {
    /// Compliance across and along the grain, and on the bias between them.
    pub stretch: [f32; 3],
    pub bend: f32,
    /// How far the cloth rides off the body, cm.
    pub thickness: f32,
    /// Degrees the grain is turned on the piece.
    pub grain: f32,
    /// Its weight against that of the cloth all this was tuned with.
    pub heavy: f32,
    /// How much shorter it is than it was cut, across and along the grain, as shares.
    pub shrink: Vec2,
}

/// A pattern piece, drawn as seen from outside the garment, counter-clockwise. Two pieces sewn
/// together therefore usually run along their shared seam in opposite directions.
pub struct Piece {
    pub name: &'static str,
    pub material: Material,
    /// The outline, in order.
    pub edges: Vec<Edge>,
    /// Lines on the piece that something is sewn to. They are numbered after the outline's edges.
    pub inner: Vec<Edge>,
    /// Outlines of parts that are cut away.
    pub holes: Vec<Vec<Vec2>>,
    /// Where each flat point starts in 3D, before draping.
    pub place: Box<dyn Fn(Vec2) -> Vec3 + Send + Sync>,
    pub flat: Vec2,
    pub give: Give,
    /// It stays where it is and holds what is sewn to it.
    pub still: bool,
    /// The higher lies outside.
    pub layer: i8,
    /// What pushes it out, cm/s².
    pub puff: f32,
}

/// A piece and one of its edges, twice. They are joined end to start, or start to start if flipped.
pub struct Seam {
    pub a: (usize, usize),
    pub b: (usize, usize),
    pub flip: bool,
}

pub struct Garment {
    pub pieces: Vec<Piece>,
    pub seams: Vec<Seam>,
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

impl Piece {
    fn edge(&self, n: usize) -> &Edge {
        self.edges.get(n).unwrap_or_else(|| &self.inner[n - self.edges.len()])
    }

    fn edge_mut(&mut self, n: usize) -> &mut Edge {
        let outline = self.edges.len();
        if n < outline { &mut self.edges[n] } else { &mut self.inner[n - outline] }
    }
}

impl Garment {
    /// Divide every edge to about `h` cm, giving both sides of a seam the same count.
    fn divide(&mut self, h: f32) {
        for p in &mut self.pieces {
            for e in p.edges.iter_mut().chain(&mut p.inner) {
                e.segments = ((length(&e.line) / h).round() as usize).max(1);
            }
        }
        // An edge may be in more than one seam, so a count may have to travel.
        for _ in 0..4 {
            for s in &self.seams {
                let n = [s.a, s.b].map(|(p, e)| self.pieces[p].edge(e).segments);
                for (p, e) in [s.a, s.b] {
                    self.pieces[p].edge_mut(e).segments = n[0].max(n[1]);
                }
            }
        }
    }
}

impl Garment {
    /// The piece another lies flat on, being sewn to nothing but lines on it; and how it is turned and moved to
    /// get there: by this angle about the first point, and then to the second.
    fn lies_on(&self, piece: usize) -> Option<(usize, f32, Vec2, Vec2)> {
        let mut host = None;
        let mut pairs = vec![];
        for s in self.seams.iter().filter(|s| s.a.0 == piece || s.b.0 == piece) {
            let (mine, other) = if s.a.0 == piece { (s.a, s.b) } else { (s.b, s.a) };
            let on_line = other.0 != piece && other.1 >= self.pieces[other.0].edges.len();
            if !on_line || host.is_some_and(|h| h != other.0) {
                return None;
            }
            host = Some(other.0);
            let (a, mut b) = (&self.pieces[piece].edge(mine.1).line, self.pieces[other.0].edge(other.1).line.clone());
            if !s.flip {
                b.reverse();
            }
            pairs.extend(resample(a, 8).into_iter().zip(resample(&b, 8)));
        }
        let n = pairs.len().max(1) as f32;
        let (here, there) = pairs.iter().fold((Vec2::ZERO, Vec2::ZERO), |(a, b), p| (a + p.0 / n, b + p.1 / n));
        let turn = pairs.iter().fold(Vec2::ZERO, |t, (a, b)| {
            let (a, b) = (*a - here, *b - there);
            t + Vec2::new(a.dot(b), a.perp_dot(b))
        });
        Some((host?, turn.y.atan2(turn.x), here, there))
    }
}

#[derive(Clone)]
pub struct Cut {
    /// Range of `Cloth::uv` / `Cloth::particle` this piece owns.
    pub verts: Range<usize>,
    pub tris: Range<usize>,
}

#[derive(Clone)]
struct Spring {
    a: usize,
    b: usize,
    rest: f32,
    give: f32,
}

/// Cloth that is folded flat lies on itself in sheets. Which way every triangle faces then, 1 for out and -1 for in, and
/// for every particle of a folded piece the piece and the sheet it is in: the higher lies outside.
fn lie(
    g: &Garment,
    cuts: &[Cut],
    tris: &[[usize; 3]],
    boundary: &[Vec<Vec<usize>>],
    particle: &[usize],
    (uv, n): (&[Vec2], usize),
) -> (Vec<f32>, Vec<Option<(usize, f32)>>) {
    let (mut faces, mut level) = (vec![1.0_f32; tris.len()], vec![0.0_f32; tris.len()]);
    let mut sheets: Vec<Option<(usize, f32, f32)>> = vec![None; n];
    let key = |t: [usize; 3], c: usize| (t[c].min(t[(c + 1) % 3]), t[c].max(t[(c + 1) % 3]));
    for (k, ((piece, ids), cut)) in g.pieces.iter().zip(boundary).zip(cuts).enumerate() {
        let edges = piece.edges.iter().chain(&piece.inner).zip(ids).filter(|(e, _)| e.fold.abs() > 150.0);
        let creases: HashMap<(usize, usize), f32> = edges
            .flat_map(|(e, ids)| ids.windows(2).map(|w| ((w[0].min(w[1]), w[0].max(w[1])), e.fold.signum())))
            .collect();
        if creases.is_empty() {
            continue;
        }
        let mut on: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for t in cut.tris.clone() {
            (0..3).for_each(|c| on.entry(key(tris[t], c)).or_default().push(t));
        }
        let mut known = HashSet::new();
        // A piece is all in one.
        for start in cut.tris.clone().take(1) {
            known.insert(start);
            let mut todo = std::collections::VecDeque::from([start]);
            while let Some(t) = todo.pop_front() {
                for side in [0, 1, 2].map(|c| key(tris[t], c)) {
                    let fold = creases.get(&side).copied().unwrap_or(0.0);
                    for &next in on[&side].iter().filter(|n| **n != t) {
                        if known.insert(next) {
                            // Folded away from the outside, it goes on underneath and faces in.
                            level[next] = level[t] - fold * faces[t];
                            faces[next] = if fold == 0.0 { faces[t] } else { -faces[t] };
                            todo.push_back(next);
                        }
                    }
                }
            }
        }
        // More of it is seen than is folded away.
        let area = |t: &usize| {
            let [a, b, c] = tris[*t].map(|i| uv[i]);
            (b - a).perp_dot(c - a).abs() * faces[*t]
        };
        if cut.tris.clone().map(|t| area(&t)).sum::<f32>() < 0.0 {
            cut.tris.clone().for_each(|t| (faces[t], level[t]) = (-faces[t], -level[t]));
        }
        for t in cut.tris.clone() {
            for p in tris[t].map(|i| particle[i]) {
                let was = sheets[p].unwrap_or((k, 0.0, 0.0));
                let mine = if was.0 == k { k } else { usize::MAX };
                sheets[p] = Some((mine, was.1 + level[t], was.2 + 1.0));
            }
        }
    }
    let sheets = sheets.into_iter().map(|s| s.filter(|s| s.0 != usize::MAX).map(|(k, sum, n)| (k, sum / n)));
    (faces, sheets.collect())
}

/// Two triangles that meet at a fold: its two ends, the corner on the left of the way from one to the other, and the
/// one on the right.
#[derive(Clone)]
struct Fold {
    p: [usize; 4],
    /// Radians between the directions the two face, more than none when they face away from each other.
    angle: f32,
}

/// Two places that are held together, each over three particles.
#[derive(Clone)]
struct Tie {
    a: ([usize; 3], Vec3),
    b: ([usize; 3], Vec3),
}

#[derive(Clone)]
pub struct Cloth {
    pub pieces: Vec<Cut>,
    pub uv: Vec<Vec2>,
    /// Drawn vertex → simulated particle. Vertices along a seam share one.
    pub particle: Vec<usize>,
    pub tris: Vec<[usize; 3]>,
    pub pos: Vec<Vec3>,
    /// Distance along the pattern to the nearest hem and seam.
    pub edge: Vec<Vec2>,
    vel: Vec<Vec3>,
    springs: Vec<Spring>,
    bends: Vec<Spring>,
    neighbours: Vec<HashSet<usize>>,
    patches: Vec<Over>,
    folds: Vec<Fold>,
    /// The particles along every edge.
    lines: Vec<Vec<usize>>,
    /// What [`lie`] says.
    faces: Vec<f32>,
    sheet: Vec<Option<(usize, f32)>>,
    ties: Vec<Tie>,
    layer: Vec<i8>,
    /// What pushes each piece out, and how heavy it is.
    puff: Vec<(f32, f32)>,
    /// How hard the body pushes each particle out, cm/s².
    pub press: Vec<f32>,
    /// Which way every particle faces, now and then worked out again.
    normal: Vec<Vec3>,
    /// cm/s.
    pub wind: Vec3,
    /// How far each particle rides off the body.
    lift: Vec<f32>,
    still: Vec<bool>,
    /// Particles held in place, and where.
    pub held: HashMap<usize, Vec3>,
    /// The body, measured beforehand. Only for one that keeps still, and quicker.
    pub still_body: Option<Arc<Still>>,
    close: Vec<(usize, usize)>,
    steps: usize,
    spacing: f32,
}

/// A point of a patch lies on the piece it is sewn to, over three particles of it.
#[derive(Clone)]
struct Over {
    p: usize,
    on: [usize; 3],
    share: Vec3,
}

/// A way of letting cloth go for a while.
#[derive(Clone, Copy)]
pub struct Fall {
    pub gravity: f32,
    pub damping: f32,
    /// A multiple of what the cloth's own bending gives way.
    pub bend: f32,
    /// Whether cloth pushes cloth away. Off while seams pull together, or folds lock in place.
    pub touches: bool,
}

impl Fall {
    /// The seams pull together.
    pub const GATHER: Self = Self { gravity: 98.0, damping: 10.0, bend: 0.1, touches: false };
    pub const DROP: Self = Self { gravity: 981.0, damping: 1.5, bend: 1.0, touches: true };
    pub const SETTLE: Self = Self { damping: 9.0, ..Self::DROP };
    /// The body moves.
    pub const SWAY: Self = Self { damping: 4.0, ..Self::DROP };
}

pub fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let mut hit = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            hit = !hit;
        }
    }
    hit
}

pub fn to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

fn to_edges<'a>(p: Vec2, edges: impl Iterator<Item = &'a Edge>) -> f32 {
    edges.flat_map(|e| e.line.windows(2)).map(|w| to_segment(p, w[0], w[1])).fold(EDGE_MAX, f32::min)
}

/// The angle between two triangles that share the side from `a` to `b`, and which way it changes with each of the four
/// points. `c` is on the left of it, `d` on the right, seen from outside.
fn hinge([a, b, c, d]: [Vec3; 4]) -> Option<(f32, [Vec3; 4])> {
    let e = b - a;
    let (n, m) = (e.cross(c - a), (d - a).cross(e));
    let (long, nn, mm) = (e.length(), n.length_squared(), m.length_squared());
    if long < 1e-4 || nn < 1e-6 || mm < 1e-6 {
        return None;
    }
    let angle = n.cross(m).dot(e / long).atan2(n.dot(m));
    let (gc, gd) = (-n * (long / nn), -m * (long / mm));
    // The ends of the side take what the corners get, each by how near it is.
    let share = |p: Vec3| (p - a).dot(e) / (long * long);
    let (s, t) = (share(c), share(d));
    Some((angle, [-gc * (1.0 - s) - gd * (1.0 - t), -gc * s - gd * t, gc, gd]))
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The triangle a point is in, or the nearest to it, and its shares of the three corners.
pub(super) fn locate(uv: &[Vec2], tris: &[[usize; 3]], at: Vec2) -> Option<([usize; 3], Vec3)> {
    let mut best: Option<([usize; 3], Vec3)> = None;
    for t in tris {
        let [a, b, c] = t.map(|i| uv[i]);
        let area = (b - a).perp_dot(c - a);
        let (u, v) = ((b - at).perp_dot(c - at) / area, (c - at).perp_dot(a - at) / area);
        let w = Vec3::new(u, v, 1.0 - u - v);
        if best.is_none_or(|b| w.min_element() > b.1.min_element()) {
            best = Some((*t, w));
            if w.min_element() >= 0.0 {
                break;
            }
        }
    }
    best
}

/// A piece's triangles, its points, and for every edge and inner line the points along it.
type Flat = (Vec<[usize; 3]>, Vec<Vec2>, Vec<Vec<usize>>);

/// Fill a piece with triangles whose sides are about `spacing` long.
fn fill(piece: &Piece, spacing: f32) -> Result<Flat, String> {
    let crossed = || format!("The outline of “{}” crosses itself", piece.name);
    let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
    let mut points: Vec<Vec2> = vec![];
    let mut add = |cdt: &mut ConstrainedDelaunayTriangulation<_>, p: Vec2| {
        let h = cdt.insert(Point2::new(f64::from(p.x), f64::from(p.y))).map_err(|_| crossed())?;
        if h.index() == points.len() {
            points.push(p);
        }
        Ok::<_, String>(h)
    };
    let mut outline = vec![];
    let mut ids: Vec<Vec<usize>> = vec![];
    for e in &piece.edges {
        let first = outline.len();
        outline.extend(resample(&e.line, e.segments).into_iter().take(e.segments));
        ids.push((first..=outline.len()).collect());
    }
    if let Some(last) = ids.last_mut().and_then(|l| l.last_mut()) {
        *last = 0;
    }
    let handles = outline.iter().map(|p| add(&mut cdt, *p)).collect::<Result<Vec<_>, _>>()?;
    if cdt.num_vertices() != outline.len() || outline.len() < 3 {
        return Err(crossed());
    }
    for i in 0..handles.len() {
        let (a, b) = (handles[i], handles[(i + 1) % handles.len()]);
        if !cdt.can_add_constraint(a, b) {
            return Err(crossed());
        }
        cdt.add_constraint(a, b);
    }
    let mut lines = vec![];
    for e in &piece.inner {
        let mut chain = vec![];
        for p in resample(&e.line, e.segments) {
            // Right at the outline it meets a point that is there already: a new one would be a hole in the seam.
            let near = outline.iter().position(|o| o.distance(p) < spacing * 0.55);
            let h = near.map_or_else(|| add(&mut cdt, p), |i| Ok(handles[i]))?;
            chain.push(h);
        }
        for w in chain.windows(2) {
            if w[0] != w[1] && cdt.can_add_constraint(w[0], w[1]) {
                cdt.add_constraint(w[0], w[1]);
            }
        }
        ids.push(chain.iter().map(|h| h.index()).collect());
        lines.push(e.line.as_slice());
    }
    let (lo, hi) = outline.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), &p| (a.min(p), b.max(p)));
    let row = spacing * 0.866;
    for j in 0..=((hi.y - lo.y) / row) as i32 {
        for i in 0..=((hi.x - lo.x) / spacing) as i32 + 1 {
            let shift = if j % 2 == 0 { 0.0 } else { 0.5 };
            let p = lo + Vec2::new((i as f32 + shift) * spacing, j as f32 * row);
            let off = |a: Vec2, b: Vec2| to_segment(p, a, b) > spacing * 0.6;
            let clear = (0..outline.len()).all(|k| off(outline[k], outline[(k + 1) % outline.len()]))
                && lines.iter().all(|l| l.windows(2).all(|w| off(w[0], w[1])));
            if clear && inside(&outline, p) {
                add(&mut cdt, p)?;
            }
        }
    }
    let mut tris = vec![];
    for f in cdt.inner_faces() {
        let t = f.vertices().map(|v| v.index());
        let mid = (points[t[0]] + points[t[1]] + points[t[2]]) / 3.0;
        let area = (points[t[1]] - points[t[0]]).perp_dot(points[t[2]] - points[t[0]]).abs();
        // Rounding along a straight edge leaves slivers outside it; they are not cloth.
        let cloth = inside(&outline, mid) && !piece.holes.iter().any(|h| inside(h, mid));
        if area > 1e-3 * spacing * spacing && cloth {
            tris.push(t);
        }
    }
    if tris.is_empty() { Err(format!("“{}” has no cloth in it", piece.name)) } else { Ok((tris, points, ids)) }
}

impl Cloth {
    /// Sew the pieces together where they were placed. Says what is wrong with a pattern that cannot be cut.
    pub fn sew(g: &mut Garment, spacing: f32) -> Result<Self, String> {
        g.divide(spacing);
        let flat = g.pieces.par_iter().map(|p| fill(p, spacing)).collect::<Result<Vec<_>, _>>()?;
        let (mut uv, mut start, mut tris, mut edge) = (vec![], vec![], vec![], vec![]);
        let mut pieces = vec![];
        // boundary[piece][edge] = vertex ids along it, both ends included
        let mut boundary: Vec<Vec<Vec<usize>>> = vec![];
        for (piece, (mine, points, ids)) in g.pieces.iter().zip(flat) {
            let (v0, t0) = (uv.len(), tris.len());
            tris.extend(mine.into_iter().map(|t| t.map(|i| i + v0)));
            boundary.push(ids.into_iter().map(|l| l.into_iter().map(|i| i + v0).collect()).collect());
            let near = |p: &Vec2| {
                let of = |f: Finish| {
                    let inner = piece.inner.iter().filter(move |e| f == Finish::Seam && e.finish == f);
                    to_edges(*p, piece.edges.iter().filter(move |e| e.finish == f).chain(inner))
                };
                (Vec2::new(of(Finish::Hem), of(Finish::Seam)), (piece.place)(*p))
            };
            let (e, s): (Vec<_>, Vec<_>) = points.par_iter().map(near).unzip();
            edge.extend(e);
            start.extend(s);
            uv.extend(points);
            pieces.push(Cut { verts: v0..uv.len(), tris: t0..tris.len() });
        }

        let mut parent: Vec<usize> = (0..uv.len()).collect();
        for s in &g.seams {
            let (a, b) = (&boundary[s.a.0][s.a.1], &boundary[s.b.0][s.b.1]);
            for (i, &a) in a.iter().enumerate() {
                let Some(&b) = b.get(if s.flip { i } else { b.len().wrapping_sub(1 + i) }) else { continue };
                let (a, b) = (find(&mut parent, a), find(&mut parent, b));
                parent[a] = b;
            }
        }
        let mut dense = HashMap::new();
        let particle: Vec<usize> = (0..uv.len())
            .map(|i| {
                let root = find(&mut parent, i);
                let next = dense.len();
                *dense.entry(root).or_insert(next)
            })
            .collect();
        let n = dense.len();
        let (mut pos, mut count) = (vec![Vec3::ZERO; n], vec![0.0; n]);
        let (mut lift, mut still, mut layer) = (vec![0.0_f32; n], vec![false; n], vec![i8::MAX; n]);
        for (piece, cut) in g.pieces.iter().zip(&pieces) {
            for i in cut.verts.clone() {
                let p = particle[i];
                // What stays put says where its seams are.
                let w = if piece.still { 1e6 } else { 1.0 };
                pos[p] += start[i] * w;
                count[p] += w;
                lift[p] = lift[p].max(piece.give.thickness + f32::from(piece.layer.max(0)) * 0.3);
                still[p] |= piece.still;
                layer[p] = layer[p].min(piece.layer);
            }
        }
        pos.iter_mut().zip(&count).for_each(|(p, c)| *p /= *c);

        // A patch pocket starts on top of its cloth, and stays on that side of it.
        let mut patches = vec![];
        for (i, cut) in pieces.iter().enumerate() {
            let Some((host, turn, here, there)) = g.lies_on(i) else { continue };
            for v in cut.verts.clone() {
                let at = Vec2::from_angle(turn).rotate(uv[v] - here) + there;
                let Some((on, share)) = locate(&uv, &tris[pieces[host].tris.clone()], at) else { continue };
                let on = on.map(|k| particle[k]);
                if !on.contains(&particle[v]) {
                    let [a, b, c] = on.map(|k| pos[k]);
                    let up = (b - a).cross(c - a).normalize_or_zero();
                    pos[particle[v]] = a * share.x + b * share.y + c * share.z + up * spacing * 0.5;
                    patches.push(Over { p: particle[v], on, share });
                }
            }
        }

        // Elastic shortens the sides along its edge.
        let mut shorter: HashMap<(usize, usize), f32> = HashMap::new();
        let mut creased: HashMap<(usize, usize), f32> = HashMap::new();
        let mut taped = HashSet::new();
        for (piece, ids) in g.pieces.iter().zip(&boundary) {
            for (e, ids) in piece.edges.iter().chain(&piece.inner).zip(ids) {
                for w in ids.windows(2) {
                    let (a, b) = (particle[w[0]], particle[w[1]]);
                    let side = (a.min(b), a.max(b));
                    if e.elastic != 1.0 {
                        shorter.insert(side, e.elastic);
                    }
                    if e.fold != 0.0 {
                        creased.insert(side, e.fold);
                    }
                    if e.tape {
                        taped.insert(side);
                    }
                }
            }
        }

        // Springs along every triangle side, at the length it has on the flat pattern.
        struct Side {
            far: usize,
            len: f32,
            along: f32,
            away: f32,
            give: f32,
            bend: f32,
            /// The triangle runs from the first particle of the side to the second.
            left: bool,
        }
        // The cloth was tuned at 0.95 cm. A particle of a coarser net carries more of it.
        let heavy = (spacing / 0.95).powi(2);
        let mut sides: HashMap<(usize, usize), Vec<Side>> = HashMap::new();
        for (piece, cut) in g.pieces.iter().zip(&pieces) {
            let grain = Vec2::from_angle(piece.give.grain.to_radians());
            for t in &tris[cut.tris.clone()] {
                for k in 0..3 {
                    let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                    let (pa, pb) = (particle[a], particle[b]);
                    if pa == pb {
                        continue; // sewn to itself within a stitch, at the point of a dart
                    }
                    let left = (pa < pb) == ((uv[b] - uv[a]).perp_dot(uv[c] - uv[a]) > 0.0);
                    let (a, b) = if pa < pb { (a, b) } else { (b, a) };
                    let len = uv[a].distance(uv[b]).max(1e-4);
                    // The far corner, measured along and away from this side, to unfold across it later.
                    let dir = (uv[b] - uv[a]) / len;
                    let rel = uv[c] - uv[a];
                    // Along a thread its own give counts; between threads they shear.
                    let (x, y) = (grain.dot(dir).powi(2), grain.perp_dot(dir).powi(2));
                    let [weft, warp, bias] = piece.give.stretch;
                    let give = weft * x * x + warp * y * y + bias * 2.0 * x * y;
                    let small = 1.0 - piece.give.shrink.x * x - piece.give.shrink.y * y;
                    sides.entry((pa.min(pb), pa.max(pb))).or_default().push(Side {
                        far: particle[c],
                        left,
                        len: len * small,
                        along: rel.dot(dir),
                        away: rel.perp_dot(dir).abs(),
                        give: give * heavy,
                        bend: piece.give.bend * heavy,
                    });
                }
            }
        }
        let (faces, sheet) = lie(g, &pieces, &tris, &boundary, &particle, (&uv, n));
        let (mut springs, mut bends, mut folds) = (vec![], vec![], vec![]);
        let mut neighbours = vec![HashSet::new(); n];
        let mut link = |a: usize, b: usize| {
            neighbours[a].insert(b);
            neighbours[b].insert(a);
        };
        let mut ordered: Vec<_> = sides.into_iter().collect();
        ordered.sort_by_key(|(k, _)| *k);
        for ((a, b), around) in ordered {
            let pull = shorter.get(&(a, b)).copied().unwrap_or(1.0);
            for s in &around {
                let give = if taped.contains(&(a, b)) { 0.0 } else { s.give };
                springs.push(Spring { a, b, rest: s.len * pull, give });
            }
            link(a, b);
            if let [s, t] = &around[..]
                && s.far != t.far
            {
                if let Some(fold) = creased.get(&(a, b)).filter(|_| s.left != t.left) {
                    let (c, d) = if s.left { (s.far, t.far) } else { (t.far, s.far) };
                    // A fold pressed all the way flat has no side to come from any more.
                    folds.push(Fold { p: [a, b, c, d], angle: fold.clamp(-172.0, 172.0).to_radians() });
                } else {
                    let rest = Vec2::new(s.along - t.along, s.away + t.away).length();
                    bends.push(Spring { a: s.far, b: t.far, rest, give: (s.bend + t.bend) / 2.0 });
                }
                link(s.far, t.far);
            }
        }
        // A fixed shuffle stops the solver from favouring one direction across the cloth.
        let mut seed = 0x2545_f491_u32;
        for list in [&mut springs, &mut bends] {
            for i in (1..list.len()).rev() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                list.swap(i, (seed >> 8) as usize % (i + 1));
            }
        }
        let lines = boundary.iter().flatten().map(|l| l.iter().map(|i| particle[*i]).collect()).collect();
        Ok(Cloth {
            pieces,
            uv,
            particle,
            tris,
            vel: vec![Vec3::ZERO; n],
            pos,
            edge,
            springs,
            bends,
            neighbours,
            patches,
            folds,
            lines,
            faces,
            sheet,
            ties: vec![],
            layer,
            puff: g.pieces.iter().map(|p| (p.puff, p.give.heavy)).collect(),
            press: vec![0.0; n],
            normal: vec![Vec3::ZERO; n],
            wind: Vec3::ZERO,
            lift,
            still,
            held: HashMap::new(),
            still_body: None,
            close: vec![],
            steps: 0,
            spacing,
        })
    }

    /// Hold two places together, a point of a piece each.
    pub fn tie(&mut self, a: (usize, Vec2), b: (usize, Vec2)) {
        let spot = |(piece, at): (usize, Vec2)| {
            let (on, share) = locate(&self.uv, &self.tris[self.pieces.get(piece)?.tris.clone()], at)?;
            // Just off the edge it is on the edge.
            let share = share.max(Vec3::ZERO);
            Some((on.map(|i| self.particle[i]), share / share.element_sum()))
        };
        let (Some(a), Some(b)) = (spot(a), spot(b)) else { return };
        for (i, j) in a.0.into_iter().flat_map(|i| b.0.map(|j| (i, j))) {
            self.neighbours[i].insert(j);
            self.neighbours[j].insert(i);
        }
        self.ties.push(Tie { a, b });
    }

    /// Keep pieces exactly where they hang.
    pub fn freeze(&mut self, piece: usize) {
        for i in self.pieces[piece].verts.clone() {
            self.still[self.particle[i]] = true;
        }
    }

    /// The direction every particle faces.
    pub fn normals(&self) -> Vec<Vec3> {
        self.sum(|_| 1.0)
    }

    /// The same for the triangles only that face out when the cloth is folded, or in. Zero where there are none.
    pub fn facing(&self, out: bool) -> Vec<Vec3> {
        self.sum(|t| f32::from(u8::from((self.faces[t] > 0.0) == out)))
    }

    /// Whether a triangle faces out when the cloth is folded.
    pub fn faces_out(&self, t: usize) -> bool {
        self.faces[t] > 0.0
    }

    fn sum(&self, share: impl Fn(usize) -> f32) -> Vec<Vec3> {
        let mut all = vec![Vec3::ZERO; self.pos.len()];
        for (k, t) in self.tris.iter().enumerate() {
            let p = t.map(|i| self.particle[i]);
            let n = (self.pos[p[1]] - self.pos[p[0]]).cross(self.pos[p[2]] - self.pos[p[0]]) * share(k);
            p.iter().for_each(|i| all[*i] += n);
        }
        all.iter().map(|n| n.normalize_or_zero()).collect()
    }

    /// What air does to every particle, cm/s².
    fn blown(&self) -> Vec<Vec3> {
        let mut all = vec![Vec3::ZERO; self.pos.len()];
        let share = 1.0 / (self.spacing * self.spacing * 0.866 * 3.0);
        for (cut, (puff, heavy)) in self.pieces.iter().zip(&self.puff) {
            for t in &self.tris[cut.tris.clone()] {
                let p = t.map(|i| self.particle[i]);
                let area = (self.pos[p[1]] - self.pos[p[0]]).cross(self.pos[p[2]] - self.pos[p[0]]) / 2.0;
                let out = area.normalize_or_zero();
                let past = self.wind - (self.vel[p[0]] + self.vel[p[1]] + self.vel[p[2]]) / 3.0;
                let blow = if self.wind == Vec3::ZERO { 0.0 } else { out.dot(past) * 2.0 };
                p.iter().for_each(|i| all[*i] += area * ((puff + blow) * share / heavy));
            }
        }
        all
    }

    /// Hang there as an earlier cut of the same garment does. `same` gives a piece's number in that one.
    pub fn follow(&mut self, old: &Cloth, same: impl Fn(usize) -> Option<usize> + Sync) {
        let found: Vec<(usize, Vec3)> = self
            .pieces
            .par_iter()
            .enumerate()
            .filter_map(|(i, cut)| Some((cut, old.pieces.get(same(i)?)?)))
            .flat_map_iter(|(cut, was)| cut.verts.clone().map(move |v| (v, was)))
            .filter_map(|(v, was)| Some((self.particle[v], old.locate(was, self.uv[v])?)))
            .collect();
        let (mut sum, mut count) = (vec![Vec3::ZERO; self.pos.len()], vec![0.0; self.pos.len()]);
        for (p, at) in found {
            sum[p] += at;
            count[p] += 1.0;
        }
        for p in (0..sum.len()).filter(|p| count[*p] > 0.0) {
            self.pos[p] = sum[p] / count[p];
        }
    }

    /// Go part of the way to where the same net hangs in another one. Says how far the farthest still has to go.
    pub fn ease(&mut self, to: &Cloth) -> f32 {
        let all = self.pos.iter_mut().zip(&to.pos).map(|(p, q)| {
            *p = p.lerp(*q, 0.35);
            p.distance(*q)
        });
        all.fold(0.0, f32::max)
    }

    /// Where a point of a piece hangs. Beyond the cloth, where it would if there were more of it.
    fn locate(&self, piece: &Cut, at: Vec2) -> Option<Vec3> {
        let tris = &self.tris[piece.tris.clone()];
        let (on, w) = locate(&self.uv, tris, at)?;
        let hung = |t: [usize; 3]| t.map(|i| self.pos[self.particle[i]]);
        if w.min_element() > -0.5 {
            let [a, b, c] = hung(on);
            return Some(a * w.x + b * w.y + c * w.z);
        }
        // Farther beyond it goes straight on from the nearest triangle, without its stretch.
        let mid = |t: &[usize; 3]| t.iter().map(|i| self.uv[*i]).sum::<Vec2>() / 3.0;
        let near = *tris.iter().min_by(|s, t| mid(s).distance(at).total_cmp(&mid(t).distance(at)))?;
        let ([a, b, c], [p, q, r]) = (near.map(|i| self.uv[i]), hung(near));
        let (u, v, along, down) = (b - a, c - a, q - p, r - p);
        let turned = u.perp_dot(v).signum();
        let x = ((along * v.y - down * u.y) * turned).normalize_or_zero();
        let y = ((down * u.x - along * v.x) * turned).normalize_or_zero();
        let far = at - mid(&near);
        Some((p + q + r) / 3.0 + x * far.x + y * far.y)
    }

    /// The particle nearest to a point of a piece.
    pub fn nearest(&self, piece: usize, at: Vec2) -> Option<usize> {
        let all = self.pieces.get(piece)?.verts.clone();
        let far = |i: &usize| self.uv[*i].distance_squared(at);
        all.min_by(|a, b| far(a).total_cmp(&far(b))).map(|i| self.particle[i])
    }

    /// Sew, fall and come to rest, as a garment that is put on does. The body takes its pose with the garment on.
    pub fn drape(&mut self, body: &Body) {
        let rest = body.rest();
        self.fall(&rest, Fall::GATHER, 0.8);
        self.fall(&rest, Fall::DROP, 2.4);
        let time = rest.away(body);
        if time > 0.0 {
            self.sway(&rest, body, Fall::SWAY, time);
        }
        self.fall(body, Fall::SETTLE, 0.8);
    }

    /// Let the cloth go for `seconds`.
    pub fn fall(&mut self, body: &Body, how: Fall, seconds: f32) {
        self.sway(body, body, how, seconds);
    }

    /// Let the cloth go for `seconds` while the body moves.
    pub fn sway(&mut self, from: &Body, body: &Body, how: Fall, seconds: f32) {
        // A coarse net is for working with: it can take longer steps.
        let dt = match self.spacing {
            s if s > 3.5 => 1.0 / 400.0,
            s if s > 1.5 => 1.0 / 750.0,
            _ => 1.0 / 1500.0,
        };
        let n = self.pos.len();
        let weight: Vec<f32> =
            (0..n).map(|i| if self.still[i] || self.held.contains_key(&i) { 0.0 } else { 1.0 }).collect();
        for (&i, &at) in &self.held {
            (self.pos[i], self.vel[i]) = (at, Vec3::ZERO);
        }
        let keep = (-how.damping * dt).exp();
        let (ground, moves, steps) = (body.floor() + 0.3, from != body, (seconds / dt) as usize);
        let layered = self.layer.iter().any(|l| *l != self.layer[0]) || self.sheet.iter().any(Option::is_some);
        let airy = how.touches && (self.wind != Vec3::ZERO || self.puff.iter().any(|p| p.0 != 0.0));
        let mut air = vec![];
        let mut was: Figure = from.figure();
        let mut prev = self.pos.clone();
        for step in 0..steps {
            let next = moves.then(|| from.toward(body, (step + 1) as f32 / steps as f32).figure());
            let figure = next.as_ref().unwrap_or(&was);
            if airy && step % 8 == 0 {
                air = self.blown();
            }
            prev.copy_from_slice(&self.pos);
            for i in 0..n {
                if weight[i] > 0.0 {
                    self.vel[i].y -= how.gravity * dt;
                    self.vel[i] += air.get(i).copied().unwrap_or_default() * dt;
                    self.pos[i] += self.vel[i] * dt;
                }
            }
            for (list, times) in [(&self.springs, 1.0), (&self.bends, how.bend)] {
                for s in list {
                    let d = self.pos[s.b] - self.pos[s.a];
                    let len = d.length().max(1e-6);
                    let w = weight[s.a] + weight[s.b];
                    if w > 0.0 {
                        let push = d * ((len - s.rest) / len / (w + s.give * times / (dt * dt)));
                        self.pos[s.a] += push * weight[s.a];
                        self.pos[s.b] -= push * weight[s.b];
                    }
                }
            }
            for f in &self.folds {
                let Some((angle, way)) = hinge(f.p.map(|i| self.pos[i])) else { continue };
                let off = angle - f.angle;
                let off = off - (off / std::f32::consts::TAU).round() * std::f32::consts::TAU;
                let w: f32 = f.p.iter().zip(&way).map(|(i, g)| weight[*i] * g.length_squared()).sum();
                // Pressed cloth gives a little, or a crease would jump from side to side.
                let push = -off.clamp(-0.3, 0.3) / (w + 0.5) * 0.08;
                f.p.iter().zip(way).for_each(|(i, g)| self.pos[*i] += g * (push * weight[*i]));
            }
            for t in &self.ties {
                let at = |(on, share): &([usize; 3], Vec3)| (0..3).map(|k| self.pos[on[k]] * share[k]).sum::<Vec3>();
                let d = at(&t.b) - at(&t.a);
                let len = d.length();
                let ends = [(&t.a, 1.0), (&t.b, -1.0)];
                let w: f32 =
                    ends.iter().map(|(e, _)| (0..3).map(|k| e.1[k] * e.1[k] * weight[e.0[k]]).sum::<f32>()).sum();
                if len > 0.4 && w > 0.0 {
                    let push = d * ((len - 0.4) / len / w * 0.5);
                    for (e, way) in ends {
                        (0..3).for_each(|k| self.pos[e.0[k]] += push * (way * e.1[k] * weight[e.0[k]]));
                    }
                }
            }
            if how.touches || layered {
                if self.steps.is_multiple_of(24) {
                    self.close = self.contacts();
                    if layered {
                        self.normal = self.sum(|t| self.faces[t]);
                    }
                }
                self.steps += 1;
                let apart = self.spacing * 0.75;
                for &(a, b) in &self.close {
                    let above = f32::from(self.layer[b]) - f32::from(self.layer[a]);
                    let folded = self.sheet[a].zip(self.sheet[b]).filter(|(p, q)| p.0 == q.0).map(|(p, q)| q.1 - p.1);
                    let (above, gap) = match folded {
                        _ if above != 0.0 => (above, 0.45),
                        Some(sheets) => (sheets, 0.2 * sheets.abs().min(2.0)),
                        None => (0.0, 0.0),
                    };
                    if above != 0.0 {
                        // What is worn over something stays on the outside of it.
                        let (under, over) = if above > 0.0 { (a, b) } else { (b, a) };
                        // What is outermost has the fewest folds, so it knows best which way out is. Of a piece folded
                        // over, the part that lies flat does.
                        let up =
                            self.normal[if folded.is_some() && self.layer[a] == self.layer[b] { under } else { over }];
                        let off = (self.pos[over] - self.pos[under]).dot(up);
                        if off < gap {
                            // Not at once: what starts far on the wrong side would be shot away.
                            let push = up * ((gap - off) * 0.3).min(40.0 * dt);
                            self.pos[over] += push * weight[over];
                            self.pos[under] -= push * weight[under];
                        }
                        continue;
                    }
                    if !how.touches {
                        continue;
                    }
                    let d = self.pos[b] - self.pos[a];
                    let len = d.length();
                    if len < apart && len > 1e-6 {
                        let push = d * ((len - apart) / len * 0.25);
                        self.pos[a] += push * weight[a];
                        self.pos[b] -= push * weight[b];
                    }
                }
            }
            for o in &self.patches {
                let [a, b, c] = o.on.map(|k| self.pos[k]);
                let up = (b - a).cross(c - a).normalize_or_zero();
                let off = (self.pos[o.p] - a * o.share.x - b * o.share.y - c * o.share.z).dot(up);
                if off < 0.35 {
                    let push = up * ((0.35 - off) / 2.0);
                    self.pos[o.p] += push * weight[o.p];
                    o.on.iter().for_each(|k| self.pos[*k] -= push * weight[*k]);
                }
            }
            // What something else is worn over is held close while that is put on, however wide it is.
            let tucked = !how.touches && body.form == Form::Person;
            let (lift, layer, top) = (&self.lift, &self.layer, self.layer.iter().max().copied().unwrap_or(0));
            let measured = self.still_body.as_ref().filter(|_| !moves);
            let near = |p: Vec3, reach: f32| measured.map_or_else(|| figure.sample(p, reach), |m| m.sample(p, reach));
            let all = self.pos.par_iter_mut().zip(self.press.par_iter_mut()).enumerate().with_min_len(256);
            all.for_each(|(i, (p, press))| {
                *press *= 1.0 - dt * 8.0;
                if weight[i] == 0.0 {
                    return;
                }
                p.y = p.y.max(ground);
                if tucked
                    && layer[i] < top
                    && let Some((d, normal)) = figure.sample(*p, 30.0).filter(|s| s.0 > lift[i] + 1.0)
                {
                    *p -= normal * ((d - lift[i] - 1.0) * 0.05).min(90.0 * dt);
                }
                let Some((d, normal)) = near(*p, lift[i]) else { return };
                let depth = lift[i] - d;
                if depth > 0.0 {
                    *p += normal * depth;
                    *press += depth / dt * 8.0;
                    // Friction: give back part of the sideways slip.
                    let slip = *p - next.as_ref().map_or(prev[i], |now| was.carry(now, prev[i]));
                    let side = slip - normal * slip.dot(normal);
                    // The harder it is pressed on, the better it holds, or a tight waistband would slide off.
                    *p -= side * (depth / side.length().max(1e-6)).clamp(0.35, 1.0);
                }
            });
            // A hand is thinner than a stretched mesh of the net is wide, and would slip through it.
            let hit = |s: &Spring| {
                let (a, b) = (self.pos[s.a], self.pos[s.b]);
                let wide = (s.rest * 1.3).max(self.spacing);
                if a.distance_squared(b) < wide * wide {
                    return None;
                }
                let off = lift[s.a].min(lift[s.b]);
                let (d, out) = near((a + b) / 2.0, off)?;
                (d < off).then(|| (s.a, s.b, out * (off - d)))
            };
            let hits: Vec<_> = self.springs.par_iter().with_min_len(1024).filter_map(hit).collect();
            for (a, b, push) in hits {
                self.pos[a] += push * weight[a];
                self.pos[b] += push * weight[b];
            }
            let top = 400.0; // cm/s, so a badly placed piece cannot explode
            for i in 0..n {
                self.vel[i] = ((self.pos[i] - prev[i]) / dt).clamp_length_max(top) * keep;
            }
            if let Some(next) = next {
                was = next;
            }
        }
    }

    /// How fast the quicker part of it still moves, cm/s.
    pub fn unrest(&self) -> f32 {
        let mut v: Vec<f32> = self.vel.iter().map(|v| v.length()).collect();
        let k = v.len() * 9 / 10;
        if v.is_empty() { 0.0 } else { *v.select_nth_unstable_by(k, f32::total_cmp).1 }
    }

    /// Pairs of particles that are near in space but not on the pattern.
    fn contacts(&self) -> Vec<(usize, usize)> {
        let cell = self.spacing * 1.2;
        let at = |p: Vec3| (p / cell).floor().as_ivec3();
        // Cells share the slots of a flat table, which is filled by counting. A slot may hold far cells too: the
        // distance tells.
        let slots = (self.pos.len() * 2).next_power_of_two();
        let slot = |c: glam::IVec3| {
            let h = c.x.wrapping_mul(73_856_093) ^ c.y.wrapping_mul(19_349_663) ^ c.z.wrapping_mul(83_492_791);
            h as usize & (slots - 1)
        };
        let mine: Vec<usize> = self.pos.iter().map(|p| slot(at(*p))).collect();
        let mut start = vec![0_u32; slots + 1];
        mine.iter().for_each(|s| start[*s] += 1);
        let mut sum = 0;
        for s in &mut start {
            sum += *s;
            *s = sum;
        }
        let mut items = vec![0_u32; self.pos.len()];
        for (i, s) in mine.iter().enumerate() {
            start[*s] -= 1;
            items[start[*s] as usize] = i as u32;
        }
        let mut pairs: Vec<(usize, usize)> = (0..self.pos.len())
            .into_par_iter()
            .with_min_len(256)
            .flat_map_iter(|i| {
                let c = at(self.pos[i]);
                let mut found = vec![];
                let mut been = [usize::MAX; 27];
                for (k, seen) in (0..27).zip(0..) {
                    let s = slot(c + glam::IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1));
                    if been[..seen].contains(&s) {
                        continue;
                    }
                    been[seen] = s;
                    for &j in &items[start[s] as usize..start[s + 1] as usize] {
                        let j = j as usize;
                        if j > i && self.pos[i].distance(self.pos[j]) < cell && !self.neighbours[i].contains(&j) {
                            found.push((i, j));
                        }
                    }
                }
                found
            })
            .collect();
        pairs.sort_unstable();
        pairs
    }

    /// Ease out solver noise without moving folds: one shrinking and one growing Laplacian pass.
    pub fn smooth(&mut self, passes: usize) {
        let mut ring = vec![vec![]; self.pos.len()];
        let creased: HashSet<usize> = self.folds.iter().flat_map(|f| [f.p[0], f.p[1]]).collect();
        for s in &self.springs {
            ring[s.a].push(s.b);
            ring[s.b].push(s.a);
        }
        for r in &mut ring {
            r.sort_unstable();
            r.dedup();
        }
        for pass in 0..passes * 2 {
            let k = if pass % 2 == 0 { 0.5 } else { -0.52 };
            self.pos = (0..self.pos.len())
                .into_par_iter()
                .map(|i| {
                    if creased.contains(&i) {
                        return self.pos[i];
                    }
                    let mean = ring[i].iter().map(|&j| self.pos[j]).sum::<Vec3>() / ring[i].len().max(1) as f32;
                    self.pos[i] + (mean - self.pos[i]) * k
                })
                .collect();
        }
        // Seams and creases are pushed from both sides, and end up in little zigzags.
        for pass in 0..passes * 4 {
            let k = if pass % 2 == 0 { 0.5 } else { -0.52 };
            let mut moved = HashMap::new();
            for w in self.lines.iter().flat_map(|l| l.windows(3)) {
                let [a, p, b] = [0, 1, 2].map(|i| self.pos[w[i]]);
                moved.insert(w[1], p + ((a + b) / 2.0 - p) * k);
            }
            moved.into_iter().for_each(|(i, p)| self.pos[i] = p);
        }
    }

    /// Mean and worst stretch of the sewn cloth against its pattern, as ratios.
    pub fn strain(&self) -> (f32, f32) {
        let each = self.springs.iter().map(|s| (self.pos[s.a].distance(self.pos[s.b]) / s.rest - 1.0).abs());
        (each.clone().sum::<f32>() / self.springs.len().max(1) as f32, each.fold(0.0, f32::max))
    }

    /// At each drawn point, how long the cloth is across its pattern, along it and whichever way it is pulled
    /// most, against how it was cut.
    pub fn stretched(&self) -> Vec<Vec3> {
        let (mut sum, mut count) = (vec![Vec3::ZERO; self.uv.len()], vec![0.0_f32; self.uv.len()]);
        for t in &self.tris {
            let (u, p) = (t.map(|i| self.uv[i]), t.map(|i| self.pos[self.particle[i]]));
            let (a, b) = (u[1] - u[0], u[2] - u[0]);
            let (e, f) = (p[1] - p[0], p[2] - p[0]);
            let area = a.perp_dot(b);
            let across = (e * b.y - f * a.y) / area;
            let along = (f * a.x - e * b.x) / area;
            let (x, y, xy) = (across.length_squared(), along.length_squared(), across.dot(along));
            let most = ((x + y) / 2.0 + (((x - y) / 2.0).powi(2) + xy * xy).sqrt()).sqrt();
            for i in *t {
                sum[i] += Vec3::new(x.sqrt(), y.sqrt(), most) * area.abs();
                count[i] += area.abs();
            }
        }
        sum.iter().zip(&count).map(|(s, c)| if *c > 0.0 { *s / *c } else { Vec3::ONE }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many sides of the net run through the body, from one side of an arm to the other. Cloth that is pinched
    /// between an arm and the trunk is no such case.
    fn snags(c: &Cloth, body: &Body) -> usize {
        let figure = body.figure();
        let depth = |p: Vec3| figure.sample(p, 0.0).map_or(0.0, |s| -s.0);
        let through = |s: &&Spring| {
            let (a, b) = (c.pos[s.a], c.pos[s.b]);
            depth((a + b) / 2.0) > 0.8 && depth(a) < 0.5 && depth(b) < 0.5
        };
        c.springs.iter().filter(through).count()
    }

    #[test]
    fn no_arm_goes_through_a_sleeve() {
        let mut d = super::super::blocks::start("Hoodie").unwrap();
        d.body.pose = super::super::body::POSES.iter().find(|p| p.0 == "Arms up").unwrap().1;
        let mut c = Cloth::sew(&mut d.cut(), 2.0).unwrap();
        c.drape(&d.body);
        assert_eq!(snags(&c, &d.body), 0);
    }

    #[test]
    fn everything_that_touches_is_found() {
        let mut c = Cloth::sew(&mut super::super::blocks::start("T-shirt").unwrap().cut(), 4.0).unwrap();
        let r = |i: usize, k: f32| (i as f32 * k).fract() * 40.0 - 20.0;
        c.pos = (0..c.pos.len()).map(|i| Vec3::new(r(i, 0.754_877_7), r(i, 0.569_840_3), r(i, 0.438_579))).collect();
        let cell = c.spacing * 1.2;
        let mut all = vec![];
        for i in 0..c.pos.len() {
            for j in i + 1..c.pos.len() {
                if c.pos[i].distance(c.pos[j]) < cell && !c.neighbours[i].contains(&j) {
                    all.push((i, j));
                }
            }
        }
        assert!(all.len() > 20, "{}", all.len());
        assert_eq!(c.contacts(), all);
    }

    #[test]
    fn a_hinge_knows_its_angle_and_which_way_it_opens() {
        // Two triangles folded away from the outside, which is +z.
        let p = [Vec3::ZERO, Vec3::Y * 2.0, Vec3::new(-1.0, 0.7, -1.0), Vec3::new(1.2, 1.4, -0.9)];
        let (angle, way) = hinge(p).unwrap();
        assert!(angle > 0.5, "{angle}");
        assert!(hinge(p.map(|p| p * Vec3::new(1.0, 1.0, -1.0))).unwrap().0 < -0.5);
        let flat = [Vec3::ZERO, Vec3::Y, Vec3::NEG_X, Vec3::X];
        assert!(hinge(flat).unwrap().0.abs() < 1e-6);
        for i in 0..4 {
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let mut q = p;
                q[i] += axis * 1e-2;
                let up = hinge(q).unwrap().0;
                q[i] -= axis * 2e-2;
                let slope = (up - hinge(q).unwrap().0) / 2e-2;
                assert!((slope - way[i].dot(axis)).abs() < 1e-2, "{i} {axis}: {slope}, not {}", way[i].dot(axis));
            }
        }
    }
}
