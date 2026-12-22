//! What is sewn on: thread that shows, buttons, zips, piping and binding. Each is real geometry that rides on the
//! cloth, in a panel of its own, so that it is seen and exported like everything else.

use super::bake::finish_panel;
use super::cloth::{Cloth, length, locate, resample};
use super::design::{Design, Piece, Point, Run, Seam, Stitch, slice};
use crate::mesh::{EDGE_MAX, Material, Mesh, Vertex, name};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

/// Between the name of a piece and what is on it.
const ON: &str = " · ";
const METAL: [u8; 3] = [0xB4, 0xB1, 0xAA];
/// From the start of a stitch to that of the next, and how much of that is thread, cm.
const STITCH: (f32, f32) = (0.34, 0.25);

/// The piece that a panel is part of, or lies on.
pub fn owner(panel: &str) -> &str {
    panel.rsplit_once(ON).map_or(panel, |p| p.0)
}

pub fn is_trim(panel: &str) -> bool {
    panel.contains(ON)
}

/// The colour of a panel that is a trim, unless it comes in the garment's.
pub fn tint(panel: &str) -> Option<[u8; 3]> {
    let hex = panel.rsplit_once(ON)?.1.rsplit_once('#')?.1;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// A place on the cloth.
#[derive(Clone, Copy)]
struct Spot {
    on: [usize; 3],
    share: Vec3,
    /// Where it is drawn when the piece lies flat.
    uv: Vec2,
    /// How far off the cloth.
    lift: f32,
}

enum Shape {
    /// Bits of thread.
    Thread(Vec<[Spot; 2]>),
    /// A cord of a radius.
    Cord(Vec<Spot>, f32),
    /// Strips of cloth: what lies across them, all along.
    Strip(Vec<Vec<Spot>>),
    /// Blocks as wide, long and high as this, each turned toward the next.
    Teeth(Vec<Spot>, Vec3),
    /// Something round, by its outline from the middle: how far out, how high.
    Round(Spot, f32, &'static [(f32, f32)]),
}

struct Part {
    piece: usize,
    what: &'static str,
    material: Material,
    rgb: Option<[u8; 3]>,
    shape: Shape,
}

const BUTTON: &[(f32, f32)] =
    &[(0.0, 0.10), (0.56, 0.10), (0.68, 0.19), (0.86, 0.2), (0.98, 0.13), (1.0, 0.05), (0.9, 0.0)];
const SNAP: &[(f32, f32)] = &[(0.0, 0.34), (0.35, 0.31), (0.65, 0.24), (0.88, 0.12), (1.0, 0.02), (0.96, 0.0)];
const STUD: &[(f32, f32)] = &[(0.0, 0.3), (0.3, 0.28), (0.36, 0.1), (0.9, 0.08), (1.0, 0.0)];

pub struct Trims(Vec<Part>);

/// What is needed to find places on the cloth.
struct Bench<'a> {
    d: &'a Design,
    c: &'a Cloth,
}

impl Bench<'_> {
    fn spot(&self, piece: usize, at: Vec2, lift: f32) -> Option<Spot> {
        let tris = &self.c.tris[self.c.pieces.get(piece)?.tris.clone()];
        let (on, share) = locate(&self.c.uv, tris, at)?;
        let share = share.max(Vec3::ZERO);
        Some(Spot { on, share: share / share.element_sum(), uv: at, lift })
    }

    /// Points along part of an edge every `step`, each with the way into the piece.
    fn along(&self, piece: usize, run: &Run, step: f32) -> Vec<(Vec2, Vec2)> {
        let line = slice(&self.d.pieces[piece].line(run.edge), run.from.min(run.to), run.from.max(run.to));
        let line = resample(&line, ((length(&line) / step).round() as usize).max(2));
        let mut out: Vec<(Vec2, Vec2)> = (0..line.len())
            .map(|i| {
                let way = line[(i + 1).min(line.len() - 1)] - line[i.saturating_sub(1)];
                (line[i], way.normalize_or(Vec2::X).perp())
            })
            .collect();
        if run.from > run.to {
            out.reverse();
        }
        out
    }

    fn row(&self, piece: usize, run: &Run, inset: f32, step: f32, lift: f32) -> Vec<Spot> {
        self.along(piece, run, step).iter().filter_map(|(p, n)| self.spot(piece, *p + *n * inset, lift)).collect()
    }

    /// Stitches in a row, this far in from an edge.
    fn stitches(&self, piece: usize, run: &Run, inset: f32) -> Vec<[Spot; 2]> {
        let line = self.along(piece, run, STITCH.0);
        line.windows(2)
            .filter_map(|w| {
                let ([a, b], k) = ([w[0].0 + w[0].1 * inset, w[1].0 + w[1].1 * inset], STITCH.1 / STITCH.0 / 2.0);
                let at = |t: f32| self.spot(piece, a.lerp(b, t), 0.03);
                Some([at(0.5 - k)?, at(0.5 + k)?])
            })
            .collect()
    }

    /// Stitches that go to and fro, over an edge if it is sewn to another.
    fn zigzag(&self, piece: usize, run: &Run, other: Option<(usize, Run)>) -> Vec<[Spot; 2]> {
        let (line, wide) = (self.along(piece, run, 0.18), 0.22);
        let there = other.map(|(p, r)| (p, self.along(p, &r, self.d.run_length(&r) / (line.len() - 1).max(1) as f32)));
        let spots: Vec<Spot> = (0..line.len())
            .filter_map(|i| {
                let (p, n) = line[i];
                if i % 2 == 0 {
                    return self.spot(piece, p + n * if there.is_some() { wide } else { wide * 2.5 }, 0.03);
                }
                match &there {
                    Some((q, l)) => {
                        let (at, way) = l[i.min(l.len() - 1)];
                        Some(Spot { uv: p - n * wide, ..self.spot(*q, at + way * wide, 0.03)? })
                    }
                    None => self.spot(piece, p + n * wide * 0.5, 0.03),
                }
            })
            .collect();
        spots.windows(2).map(|w| [w[0], w[1]]).collect()
    }

    /// A strip laid over a seam, or folded round a free edge.
    fn strip(&self, (p, a): (usize, Run), over: Option<(usize, Run)>, width: f32, lift: f32) -> Vec<Vec<Spot>> {
        let line = self.along(p, &a, 0.8);
        let there = over.map(|(q, b)| (q, self.along(q, &b, self.d.run_length(&b) / (line.len() - 1).max(1) as f32)));
        let rows = line.iter().enumerate().filter_map(|(i, (at, way))| {
            let mine = |x: f32, lift: f32| self.spot(p, *at + *way * x, lift);
            Some(match &there {
                Some((q, l)) => {
                    let (o, n) = l[i.min(l.len() - 1)];
                    let far = |x: f32| Some(Spot { uv: *at - *way * x, ..self.spot(*q, o + n * x, lift)? });
                    let half = width / 2.0;
                    vec![mine(half, 0.01)?, mine(half - 0.05, lift)?, mine(0.0, lift)?, far(half - 0.05)?, far(half)?]
                }
                None => {
                    let out = |lift: f32| Some(Spot { uv: *at - *way * 0.12, ..mine(0.0, lift)? });
                    vec![
                        mine(width, 0.01)?,
                        mine(width - 0.06, lift)?,
                        out(lift)?,
                        out(-lift)?,
                        mine(width - 0.06, -lift)?,
                    ]
                }
            })
        });
        // It runs from the inside of the piece outward, along an edge that has the piece on its left.
        let mut rows: Vec<_> = rows.collect();
        if a.from > a.to {
            rows.reverse();
        }
        rows
    }
}

/// The rows of thread that a kind of stitch makes, by how far they are in from the edge.
fn rows(s: Stitch, inner: bool) -> &'static [f32] {
    match (s, inner) {
        (Stitch::Single, true) => &[0.0],
        (Stitch::Single, false) => &[0.3],
        (Stitch::Double, true) => &[-0.3, 0.3],
        (Stitch::Double, false) => &[0.2, 0.85],
        _ => &[],
    }
}

impl Trims {
    pub fn new(d: &Design, c: &Cloth) -> Self {
        let b = Bench { d, c };
        let mut all: Vec<Part> = vec![];
        let thread = |piece, l: Vec<[Spot; 2]>| Part {
            piece,
            what: "thread",
            material: Material::Paper,
            rgb: d.thread,
            shape: Shape::Thread(l),
        };
        let cloth = |piece: usize| d.fabrics[d.pieces[piece].fabric].material;

        for (n, p) in d.pieces.iter().enumerate() {
            for e in 0..p.edges() {
                let (at, inner) = (edge(p, e), e >= p.points.len());
                // A seam says for itself how it is stitched; the rest of its edge is free.
                for run in free(d, p, e) {
                    let l: Vec<_> = rows(at.stitch, inner).iter().flat_map(|x| b.stitches(n, &run, *x)).collect();
                    all.push(thread(n, l));
                    if at.stitch == Stitch::Zigzag {
                        all.push(thread(n, b.zigzag(n, &run, None)));
                    }
                    if let Some(t) = at.trim {
                        let (what, material) = if t.cord { ("cord", Material::Twill) } else { ("binding", cloth(n)) };
                        let shape = if t.cord {
                            Shape::Cord(b.row(n, &run, 0.0, 0.6, t.width * 0.2), t.width / 2.0)
                        } else {
                            Shape::Strip(b.strip((n, run), None, t.width, 0.12))
                        };
                        all.push(Part { piece: n, what, material, rgb: Some(t.rgb), shape });
                    }
                }
            }
        }
        for s in d.seams.iter().filter(|s| !s.off) {
            // Thread shows on the piece that lies on top: the one that is sewn on by its edge.
            let inside = |r: &Run| d.piece(r.piece).is_none_or(|p| r.edge >= p.points.len());
            let s = if inside(&s.a) { Seam { a: s.b, b: s.a, ..*s } } else { *s };
            let (Some(i), Some(j)) = (d.index(s.a.piece), d.index(s.b.piece)) else { continue };
            if let Some(shut) = s.zip {
                zip(&b, &mut all, &s, (i, j), shut);
                continue;
            }
            all.push(thread(i, rows(s.stitch, false).iter().flat_map(|x| b.stitches(i, &s.a, *x)).collect()));
            if s.stitch == Stitch::Zigzag {
                all.push(thread(i, b.zigzag(i, &s.a, Some((j, s.b)))));
            }
            if let Some(t) = s.trim {
                let (what, material) = if t.cord { ("cord", Material::Twill) } else { ("tape", cloth(i)) };
                let shape = if t.cord {
                    Shape::Cord(b.row(i, &s.a, 0.0, 0.6, t.width * 0.35), t.width / 2.0)
                } else {
                    Shape::Strip(b.strip((i, s.a), Some((j, s.b)), t.width, 0.07))
                };
                all.push(Part { piece: i, what, material, rgb: Some(t.rgb), shape });
            }
        }
        for t in &d.tacks {
            let (Some(i), Some(j)) = (d.index(t.a.0), d.index(t.b.0)) else { continue };
            let Some(button) = t.button else {
                // A bar of thread through both.
                let at = |x: f32, y: f32| b.spot(i, t.a.1 + vec2(x, y), 0.04);
                let zig: Vec<Spot> =
                    (0..9).filter_map(|k| at(-0.4 + k as f32 * 0.1, if k % 2 == 0 { 0.1 } else { -0.1 })).collect();
                all.push(thread(i, zig.windows(2).map(|w| [w[0], w[1]]).collect()));
                continue;
            };
            let (r, rgb) = (button.size / 2.0, Some(button.rgb));
            let mut round = |(piece, at): (usize, Vec2), what, shape, rgb, material| {
                if let Some(s) = b.spot(piece, at, 0.05) {
                    all.push(Part { piece, what, material, rgb, shape: Shape::Round(s, r, shape) });
                }
            };
            let (over, under) = ((i, t.a.1), (j, t.b.1));
            if button.snap {
                round(over, "snap", SNAP, rgb, Material::Ceramic);
                if t.open {
                    round(under, "snap", STUD, rgb, Material::Ceramic);
                }
                continue;
            }
            round(if t.open { under } else { over }, "button", BUTTON, rgb, Material::Vinyl);
            // Two stitches crossed in the middle of the button, and the hole it goes through, sewn round closely.
            let (on, high) = (if t.open { under } else { over }, 0.05 + r * 0.1 + 0.02);
            let cross = [vec2(1.0, 1.0), vec2(1.0, -1.0)].map(|w| w * r * 0.24);
            let ends = |w: Vec2| Some([b.spot(on.0, on.1 - w, high)?, b.spot(on.0, on.1 + w, high)?]);
            all.push(thread(on.0, cross.into_iter().filter_map(ends).collect()));
            let long = button.size * 1.15;
            let bars =
                (0..=(long / 0.09) as usize).flat_map(|k| [-1.0, 1.0].map(|side| (k as f32 * 0.09 - long / 2.0, side)));
            let bars = bars.filter_map(|(x, side)| {
                let at = |y: f32| b.spot(i, t.a.1 + vec2(x, y * side), 0.03);
                Some([at(0.03)?, at(0.2)?])
            });
            all.push(thread(i, bars.collect()));
        }
        all.retain(|p| match &p.shape {
            Shape::Thread(l) => !l.is_empty(),
            Shape::Cord(l, _) | Shape::Teeth(l, _) => l.len() > 1,
            Shape::Strip(l) => l.len() > 1,
            Shape::Round(..) => true,
        });
        // What looks the same and lies on the same piece is one panel.
        let key = |p: &Part| (p.piece, p.what, p.rgb);
        all.sort_by_key(key);
        Self(all)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Add them to a mesh as the cloth hangs now. `ao` is how much light reaches each point of the pattern.
    pub fn bake(&self, d: &Design, c: &Cloth, ao: impl Fn(usize) -> f32, m: &mut Mesh) {
        let normal = c.normals();
        let mut b = Baker { c, normal: &normal, ao: &ao, m };
        for same in self.0.chunk_by(|a, b| (a.piece, a.what, a.rgb) == (b.piece, b.what, b.rgb)) {
            let first = b.m.indices.len() as u32;
            same.iter().for_each(|p| b.add(&p.shape));
            let p = &same[0];
            let color = p.rgb.map(|[r, g, b]| format!(" #{r:02X}{g:02X}{b:02X}")).unwrap_or_default();
            let q = &d.pieces[p.piece];
            finish_panel(b.m, name(&format!("{}{ON}{}{color}", q.name, p.what)), p.material, first, q.at);
        }
    }
}

/// The point that says how an edge is made.
fn edge(p: &Piece, e: usize) -> Point {
    p.ends(e).map_or(Point::new(Vec2::ZERO), |(line, a, _)| p.list(line)[a])
}

/// The parts of an edge that nothing is sewn to.
fn free(d: &Design, p: &Piece, e: usize) -> Vec<Run> {
    let whole = Run::whole(p.id, e);
    // What is sewn on a line in the middle of a piece leaves the line there to see.
    let seams = d.seams.iter().filter(|s| !s.off).flat_map(|s| [s.a, s.b]);
    let mut taken: Vec<(f32, f32)> =
        seams.filter(|r| (r.piece, r.edge) == (p.id, e)).map(|r| (r.from.min(r.to), r.from.max(r.to))).collect();
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut out, mut at) = (vec![], 0.0);
    for (a, b) in taken.into_iter().chain([(1.0, 1.0)]) {
        if a - at > 0.01 {
            out.push(Run { from: at, to: a, ..whole });
        }
        at = b.max(at);
    }
    out
}

fn zip(b: &Bench, all: &mut Vec<Part>, s: &Seam, (i, j): (usize, usize), shut: f32) {
    let tape = s.trim.map(|t| t.rgb).or(b.d.thread);
    let mut add = |piece, what, material, rgb, shape| all.push(Part { piece, what, material, rgb, shape });
    let part = |r: &Run, from: f32, to: f32| Run { from: r.at(from), to: r.at(to), ..*r };
    if shut > 0.02 {
        let (p, q) = (part(&s.a, 0.0, shut), part(&s.b, 0.0, shut));
        add(i, "zip tape", Material::Twill, tape, Shape::Strip(b.strip((i, p), Some((j, q)), 1.1, 0.06)));
        add(
            i,
            "zip",
            Material::Ceramic,
            Some(METAL),
            Shape::Teeth(b.row(i, &p, 0.0, 0.22, 0.12), vec3(0.42, 0.13, 0.12)),
        );
    }
    if shut < 0.98 {
        for (n, r) in [(i, &s.a), (j, &s.b)] {
            let r = part(r, shut.max(0.0), 1.0);
            add(n, "zip tape", Material::Twill, tape, Shape::Strip(b.strip((n, r), None, 0.6, 0.06)));
            add(
                n,
                "zip",
                Material::Ceramic,
                Some(METAL),
                Shape::Teeth(b.row(n, &r, 0.0, 0.22, 0.1), vec3(0.26, 0.13, 0.12)),
            );
        }
    }
    // The slider, and the puller that hangs from it.
    let long = b.d.run_length(&s.a).max(1.0);
    let at = (shut - 0.4 / long).clamp(0.0, 1.0);
    let back = |by: f32| (at - by / long).clamp(0.0, 1.0);
    let row = |from: f32, to: f32, lift: f32| b.row(i, &part(&s.a, from, to), 0.0, 100.0, lift);
    add(
        i,
        "zip",
        Material::Ceramic,
        Some(METAL),
        Shape::Teeth(row(back(0.4), (at + 0.4 / long).min(1.0), 0.22), vec3(0.75, 0.42, 0.24)),
    );
    add(i, "zip", Material::Ceramic, Some(METAL), Shape::Teeth(row(back(1.8), back(0.6), 0.36), vec3(0.4, 0.75, 0.08)));
}

struct Baker<'a, F> {
    c: &'a Cloth,
    normal: &'a [Vec3],
    ao: &'a F,
    m: &'a mut Mesh,
}

impl<F: Fn(usize) -> f32> Baker<'_, F> {
    /// Where a spot is now, the way the cloth faces there, and how light it is.
    fn at(&self, s: &Spot) -> (Vec3, Vec3, f32) {
        let sum = |f: &dyn Fn(usize) -> Vec3| (0..3).map(|k| f(s.on[k]) * s.share[k]).sum::<Vec3>();
        let n = sum(&|i| self.normal[self.c.particle[i]]).normalize_or(Vec3::Z);
        let light = (0..3).map(|k| (self.ao)(s.on[k]) * s.share[k]).sum();
        (sum(&|i| self.c.pos[self.c.particle[i]]) + n * s.lift, n, light)
    }

    fn push(&mut self, pos: Vec3, normal: Vec3, uv: Vec2, ao: f32) -> u32 {
        self.m.vertices.push(Vertex { pos, normal, uv, ao: Vec2::splat(ao), edge: Vec2::splat(EDGE_MAX) });
        self.m.vertices.len() as u32 - 1
    }

    /// Rows of as many points each, joined up.
    fn net(&mut self, first: u32, rows: u32, wide: u32, round: bool) {
        for r in 0..rows - 1 {
            for k in 0..if round { wide } else { wide - 1 } {
                let (a, b) = (first + r * wide + k, first + r * wide + (k + 1) % wide);
                let (a, b) = if round { (b, a) } else { (a, b) };
                self.m.indices.extend([a, b, a + wide, b, b + wide, a + wide]);
            }
        }
    }

    /// A block about a point, along its own three ways.
    fn block(&mut self, mid: Vec3, axes: [Vec3; 3], uv: [Vec2; 3], half: Vec3, ao: f32) {
        for side in 0..6 {
            let (k, way) = (side / 2, if side % 2 == 0 { 1.0 } else { -1.0 });
            let (u, v) = ((k + 1) % 3, (k + 2) % 3);
            let first = self.m.vertices.len() as u32;
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let x = x * way;
                let off = axes[k] * (half[k] * way) + axes[u] * (half[u] * x) + axes[v] * (half[v] * y);
                let flat = uv[0] + uv[1] * (off.dot(axes[0])) + uv[2] * (off.dot(axes[1]));
                self.push(mid + off, axes[k] * way, flat, ao);
            }
            self.m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
    }

    fn add(&mut self, shape: &Shape) {
        match shape {
            Shape::Thread(all) => {
                for [s, e] in all {
                    let ((a, n, light), (b, ..)) = (self.at(s), self.at(e));
                    let way = (b - a).normalize_or(n.any_orthonormal_vector());
                    let side = n.cross(way).normalize_or_zero();
                    let (mid, flat) = ((a + b) / 2.0, (e.uv - s.uv).normalize_or(Vec2::X).perp());
                    // Fat in the middle, and into the cloth at the ends.
                    let ends = [(a - n * 0.03, -way, s.uv), (b - n * 0.03, way, e.uv)]
                        .map(|(p, n, uv)| self.push(p, n, uv, light));
                    let round = [(side, 0.05), (n, 0.045), (-side, 0.05), (-n, 0.02)];
                    let uv = (s.uv + e.uv) / 2.0;
                    let ring = round.map(|(w, r)| self.push(mid + w * r, w, uv + flat * (w.dot(side) * r), light));
                    for k in 0..4 {
                        let (p, q) = (ring[k], ring[(k + 1) % 4]);
                        self.m.indices.extend([ends[0], q, p, ends[1], p, q]);
                    }
                }
            }
            Shape::Cord(path, r) => {
                let (first, sides) = (self.m.vertices.len() as u32, 8);
                let at: Vec<_> = path.iter().map(|s| self.at(s)).collect();
                for (i, s) in path.iter().enumerate() {
                    let (p, n, light) = at[i];
                    let way = (at[(i + 1).min(at.len() - 1)].0 - at[i.saturating_sub(1)].0).normalize_or(Vec3::X);
                    let side = way.cross(n).normalize_or_zero();
                    let flat =
                        (path[(i + 1).min(at.len() - 1)].uv - path[i.saturating_sub(1)].uv).normalize_or(Vec2::X);
                    for k in 0..sides {
                        let (sin, cos) = (k as f32 / sides as f32 * TAU).sin_cos();
                        let out = side * cos + n * sin;
                        self.push(p + out * *r, out, s.uv - flat.perp() * (cos * *r), light);
                    }
                }
                self.net(first, path.len() as u32, sides, true);
            }
            Shape::Strip(rows) => {
                let (first, wide) = (self.m.vertices.len() as u32, rows[0].len());
                let at: Vec<Vec<_>> = rows.iter().map(|r| r.iter().map(|s| self.at(s)).collect()).collect();
                for (r, row) in rows.iter().enumerate() {
                    for (k, s) in row.iter().enumerate() {
                        let along = at[(r + 1).min(at.len() - 1)][k].0 - at[r.saturating_sub(1)][k].0;
                        let across = at[r][(k + 1).min(wide - 1)].0 - at[r][k.saturating_sub(1)].0;
                        let n = across.cross(along).normalize_or(at[r][k].1);
                        self.push(at[r][k].0, n, s.uv, at[r][k].2);
                    }
                }
                self.net(first, rows.len() as u32, wide as u32, false);
            }
            Shape::Teeth(path, size) => {
                let at: Vec<_> = path.iter().map(|s| self.at(s)).collect();
                for i in 0..path.len() - 1 {
                    let ((a, n, light), (b, ..)) = (at[i], at[i + 1]);
                    let way = (b - a).normalize_or(n.any_orthonormal_vector());
                    let side = way.cross(n).normalize_or_zero();
                    let flat = (path[i + 1].uv - path[i].uv).normalize_or(Vec2::X);
                    let uv = [(path[i].uv + path[i + 1].uv) / 2.0, -flat.perp(), flat];
                    self.block((a + b) / 2.0, [side, way, side.cross(way)], uv, *size / 2.0, light);
                }
            }
            Shape::Round(s, r, line) => {
                let (first, sides) = (self.m.vertices.len() as u32, 28);
                let (p, n, light) = self.at(s);
                let [x, y] = self.lying(s, n);
                for (i, (out, up)) in line.iter().enumerate() {
                    let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
                    let slope = vec2(a.1 - b.1, b.0 - a.0).normalize_or(Vec2::Y);
                    for k in 0..sides {
                        let (sin, cos) = (k as f32 / sides as f32 * TAU).sin_cos();
                        let way = x * cos + y * sin;
                        let at = p + way * (out * r) + n * (up * r);
                        self.push(at, way * slope.x + n * slope.y, s.uv + vec2(cos, sin) * (out * r), light);
                    }
                }
                self.net(first, line.len() as u32, sides, true);
            }
        }
    }

    /// Across and along the pattern there, in space.
    fn lying(&self, s: &Spot, n: Vec3) -> [Vec3; 2] {
        let (u, p) = (s.on.map(|i| self.c.uv[i]), s.on.map(|i| self.c.pos[self.c.particle[i]]));
        let (a, b, e, f) = (u[1] - u[0], u[2] - u[0], p[1] - p[0], p[2] - p[0]);
        let x = (e * b.y - f * a.y) / a.perp_dot(b);
        let x = (x - n * x.dot(n)).normalize_or(n.any_orthonormal_vector());
        [x, n.cross(x)]
    }
}

#[cfg(test)]
mod tests {
    use super::super::blocks;
    use super::super::design::{Button, Tack, Trim};
    use super::super::live::finish;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn everything_sewn_on_lies_on_the_cloth_and_faces_out() {
        let mut d = blocks::start("Tote bag").unwrap();
        let front = d.pieces.iter().position(|p| p.name == "front").unwrap();
        let id = d.pieces[front].id;
        let bare = finish(&Arc::new(d.clone()), 2.0).unwrap();
        d.thread = Some([240, 200, 40]);
        for s in &mut d.seams {
            s.stitch = Stitch::Double;
        }
        d.seams[0].stitch = Stitch::Zigzag;
        d.seams[1].trim = Some(Trim { cord: true, width: 0.5, rgb: [200, 30, 30] });
        for p in &mut d.pieces[front].points {
            p.trim = Some(Trim { cord: false, width: 1.0, rgb: [20, 60, 160] });
            p.stitch = Stitch::Single;
        }
        let at = vec2(0.0, d.pieces[front].bounds().0.y + 20.0);
        let button = Some(Button { size: 2.0, rgb: [90, 60, 40], snap: false });
        d.tacks.push(Tack { a: (id, at), b: (id, at + vec2(0.0, 4.0)), button, open: true });
        let last = d.seams.len() - 1;
        d.seams[last].zip = Some(0.5);
        let m = finish(&Arc::new(d.clone()), 2.0).unwrap();
        for (what, rgb) in [
            ("thread", [240, 200, 40]),
            ("cord", [200, 30, 30]),
            ("binding", [20, 60, 160]),
            ("button", [90, 60, 40]),
            ("zip", METAL),
        ] {
            let p = m
                .panels
                .iter()
                .find(|p| p.name.contains(&format!("{ON}{what}")))
                .unwrap_or_else(|| panic!("no {what}"));
            assert_eq!((tint(p.name), owner(p.name).is_empty()), (Some(rgb), false), "{}", p.name);
        }
        let ((lo, hi), (a, b)) = (m.bounds(), bare.bounds());
        assert!(((hi - lo) - (b - a)).abs().max_element() < 4.0, "{:?} to {:?}", b - a, hi - lo);
        // Every triangle is seen from the side its corners face.
        for p in m.panels.iter().filter(|p| is_trim(p.name)) {
            let t = &m.indices[p.indices.start as usize..p.indices.end as usize];
            let wrong = t.chunks_exact(3).filter(|t| {
                let v = [0, 1, 2].map(|k| m.vertices[t[k] as usize]);
                let n = (v[1].pos - v[0].pos).cross(v[2].pos - v[0].pos);
                n.length() > 1e-4 && n.dot(v[0].normal + v[1].normal + v[2].normal) < 0.0
            });
            let (wrong, all) = (wrong.count(), t.len() / 3);
            assert!(wrong * 20 <= all, "{wrong} of {all} triangles of {} face in", p.name);
        }
    }
}
