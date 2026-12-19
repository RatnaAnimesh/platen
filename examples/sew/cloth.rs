//! Cut, sew and drape: pattern pieces become one particle system, solved with small-step XPBD.

use crate::body::Form;
use crate::pattern::{Edge, Finish, Garment, resample};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::{HashMap, HashSet};

pub struct Piece {
    /// Range of `Cloth::uv` / `Cloth::particle` this piece owns.
    pub verts: std::ops::Range<usize>,
    pub tris: std::ops::Range<usize>,
}

pub struct Cloth {
    pub pieces: Vec<Piece>,
    pub uv: Vec<Vec2>,
    /// Drawn vertex → simulated particle. Vertices along a seam share one.
    pub particle: Vec<usize>,
    pub tris: Vec<[usize; 3]>,
    pub pos: Vec<Vec3>,
    /// Distance along the pattern to the nearest hem and seam.
    pub edge: Vec<Vec2>,
    springs: Vec<(usize, usize, f32)>,
    bends: Vec<(usize, usize, f32)>,
    neighbours: Vec<HashSet<usize>>,
    spacing: f32,
}

#[derive(Clone, Copy)]
pub struct Fabric {
    pub stretch: f32,
    pub bend: f32,
    /// How far the cloth rides off the body, cm.
    pub thickness: f32,
    pub gravity: f32,
    /// Whether cloth pushes cloth away. Off while seams pull together, or folds lock in place.
    pub touches: bool,
}

fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let mut hit = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            hit = !hit;
        }
    }
    hit
}

fn to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

fn to_edges<'a>(p: Vec2, edges: impl Iterator<Item = &'a Edge>) -> f32 {
    edges
        .flat_map(|e| e.line.windows(2))
        .map(|w| to_segment(p, w[0], w[1]))
        .fold(platen::mesh::EDGE_MAX, f32::min)
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

impl Cloth {
    pub fn sew(g: &mut Garment, spacing: f32) -> Self {
        g.divide(spacing);
        let (mut uv, mut start, mut tris, mut edge) = (vec![], vec![], vec![], vec![]);
        let mut pieces = vec![];
        // boundary[piece][edge] = vertex ids along it, both ends included
        let mut boundary: Vec<Vec<Vec<usize>>> = vec![];
        for piece in &g.pieces {
            let (v0, t0) = (uv.len(), tris.len());
            let mut outline = vec![];
            let mut ids = vec![];
            for e in &piece.edges {
                let first = outline.len();
                outline.extend(resample(&e.line, e.segments).into_iter().take(e.segments));
                ids.push((v0 + first..=v0 + outline.len()).collect::<Vec<_>>());
            }
            *ids.last_mut().unwrap().last_mut().unwrap() = v0;
            boundary.push(ids);

            let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
            let point = |p: Vec2| Point2::new(f64::from(p.x), f64::from(p.y));
            let handles: Vec<_> = outline.iter().map(|&p| cdt.insert(point(p)).unwrap()).collect();
            assert_eq!(cdt.num_vertices(), outline.len(), "{}: repeated outline point", piece.name);
            for i in 0..handles.len() {
                cdt.add_constraint(handles[i], handles[(i + 1) % handles.len()]);
            }
            let mut points = outline.clone();
            let (lo, hi) =
                outline.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), &p| (a.min(p), b.max(p)));
            let row = spacing * 0.866;
            for j in 0..=((hi.y - lo.y) / row) as i32 {
                for i in 0..=((hi.x - lo.x) / spacing) as i32 + 1 {
                    let shift = if j % 2 == 0 { 0.0 } else { 0.5 };
                    let p = lo + Vec2::new((i as f32 + shift) * spacing, j as f32 * row);
                    let clear = (0..outline.len())
                        .all(|k| to_segment(p, outline[k], outline[(k + 1) % outline.len()]) > spacing * 0.6);
                    if clear && inside(&outline, p) {
                        cdt.insert(point(p)).unwrap();
                        points.push(p);
                    }
                }
            }
            for f in cdt.inner_faces() {
                let t = f.vertices().map(|v| v.index());
                let mid = (points[t[0]] + points[t[1]] + points[t[2]]) / 3.0;
                let area = (points[t[1]] - points[t[0]]).perp_dot(points[t[2]] - points[t[0]]).abs();
                // Rounding along a straight edge leaves slivers outside it; they are not cloth.
                if area > 1e-3 * spacing * spacing && inside(&outline, mid) {
                    tris.push(t.map(|i| i + v0));
                }
            }
            for &p in &points {
                let of = |f: Finish| to_edges(p, piece.edges.iter().filter(move |e| e.finish == f));
                edge.push(Vec2::new(of(Finish::Hem), of(Finish::Seam)));
                start.push((piece.place)(p));
            }
            uv.extend(points);
            pieces.push(Piece { verts: v0..uv.len(), tris: t0..tris.len() });
        }

        let mut parent: Vec<usize> = (0..uv.len()).collect();
        for &((p, e), (q, f)) in &g.seams {
            for (&a, &b) in boundary[p][e].iter().zip(boundary[q][f].iter().rev()) {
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
        for (i, &p) in particle.iter().enumerate() {
            pos[p] += start[i];
            count[p] += 1.0;
        }
        pos.iter_mut().zip(&count).for_each(|(p, c)| *p /= *c);

        // Springs along every triangle side, at the length it has on the flat pattern.
        let key = |a: usize, b: usize| (a.min(b), a.max(b));
        let mut sides: HashMap<(usize, usize), Vec<(usize, f32, f32, f32)>> = HashMap::new();
        for t in &tris {
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let (pa, pb) = (particle[a], particle[b]);
                let (a, b) = if pa < pb { (a, b) } else { (b, a) };
                let len = uv[a].distance(uv[b]);
                // The far corner, measured along and away from this side, to unfold across it later.
                let dir = (uv[b] - uv[a]) / len;
                let rel = uv[c] - uv[a];
                sides.entry(key(pa, pb)).or_default().push((particle[c], len, rel.dot(dir), rel.perp_dot(dir).abs()));
            }
        }
        let (mut springs, mut bends) = (vec![], vec![]);
        let mut neighbours = vec![HashSet::new(); n];
        let mut link = |a: usize, b: usize| {
            neighbours[a].insert(b);
            neighbours[b].insert(a);
        };
        let mut ordered: Vec<_> = sides.into_iter().collect();
        ordered.sort_by_key(|(k, _)| *k);
        for ((a, b), around) in ordered {
            for s in &around {
                springs.push((a, b, s.1));
            }
            link(a, b);
            if let [s, t] = around[..]
                && s.0 != t.0
            {
                bends.push((s.0, t.0, Vec2::new(s.2 - t.2, s.3 + t.3).length()));
                link(s.0, t.0);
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
        Cloth { pieces, uv, particle, tris, pos, edge, springs, bends, neighbours, spacing }
    }

    /// Let the cloth fall for `seconds`. `pinned` particles hold their place.
    pub fn drape(&mut self, form: Form, fabric: Fabric, seconds: f32, damping: f32, pinned: &[usize]) {
        const DT: f32 = 1.0 / 1500.0;
        let n = self.pos.len();
        let mut weight = vec![1.0_f32; n];
        for &p in pinned {
            weight[p] = 0.0;
        }
        let mut vel = vec![Vec3::ZERO; n];
        let keep = (-damping * DT).exp();
        let mut close = if fabric.touches { self.contacts() } else { vec![] };
        for step in 0..(seconds / DT) as usize {
            let prev = self.pos.clone();
            for i in 0..n {
                if weight[i] > 0.0 {
                    vel[i].y -= fabric.gravity * DT;
                    self.pos[i] += vel[i] * DT;
                }
            }
            for (list, compliance) in [(&self.springs, fabric.stretch), (&self.bends, fabric.bend)] {
                let alpha = compliance / (DT * DT);
                for &(a, b, rest) in list {
                    let d = self.pos[b] - self.pos[a];
                    let len = d.length().max(1e-6);
                    let w = weight[a] + weight[b];
                    if w > 0.0 {
                        let push = d * ((len - rest) / len / (w + alpha));
                        self.pos[a] += push * weight[a];
                        self.pos[b] -= push * weight[b];
                    }
                }
            }
            if fabric.touches && step % 24 == 0 {
                close = self.contacts();
            }
            let apart = self.spacing * 0.75;
            for &(a, b) in &close {
                let d = self.pos[b] - self.pos[a];
                let len = d.length();
                if len < apart && len > 1e-6 {
                    let push = d * ((len - apart) / len * 0.25);
                    self.pos[a] += push * weight[a];
                    self.pos[b] -= push * weight[b];
                }
            }
            self.pos.par_iter_mut().zip(&prev).zip(&weight).for_each(|((p, old), w)| {
                if *w == 0.0 || !form.near(*p) {
                    return;
                }
                let (d, normal) = form.sample(*p);
                let depth = fabric.thickness - d;
                if depth > 0.0 {
                    *p += normal * depth;
                    // Friction: give back part of the sideways slip.
                    let slip = *p - *old;
                    let side = slip - normal * slip.dot(normal);
                    *p -= side * 0.35;
                }
            });
            let top = 400.0; // cm/s, so a badly placed piece cannot explode
            vel.par_iter_mut().zip(&self.pos).zip(&prev).for_each(|((v, p), old)| {
                *v = ((*p - *old) / DT).clamp_length_max(top) * keep;
            });
        }
    }

    /// Pairs of particles that are near in space but not on the pattern.
    fn contacts(&self) -> Vec<(usize, usize)> {
        let cell = self.spacing * 1.2;
        let at = |p: Vec3| (p / cell).floor().as_ivec3();
        let mut grid: HashMap<glam::IVec3, Vec<usize>> = HashMap::new();
        for (i, &p) in self.pos.iter().enumerate() {
            grid.entry(at(p)).or_default().push(i);
        }
        let mut pairs: Vec<(usize, usize)> = (0..self.pos.len())
            .into_par_iter()
            .flat_map_iter(|i| {
                let c = at(self.pos[i]);
                let mut found = vec![];
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            for &j in grid.get(&(c + glam::IVec3::new(dx, dy, dz))).into_iter().flatten() {
                                if j > i
                                    && self.pos[i].distance(self.pos[j]) < cell
                                    && !self.neighbours[i].contains(&j)
                                {
                                    found.push((i, j));
                                }
                            }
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
        let mut ring = vec![HashSet::new(); self.pos.len()];
        for &(a, b, _) in &self.springs {
            ring[a].insert(b);
            ring[b].insert(a);
        }
        for pass in 0..passes * 2 {
            let k = if pass % 2 == 0 { 0.5 } else { -0.52 };
            self.pos = (0..self.pos.len())
                .into_par_iter()
                .map(|i| {
                    let mean = ring[i].iter().map(|&j| self.pos[j]).sum::<Vec3>() / ring[i].len().max(1) as f32;
                    self.pos[i] + (mean - self.pos[i]) * k
                })
                .collect();
        }
    }

    /// Mean and worst stretch of the sewn cloth against its pattern, as ratios.
    pub fn strain(&self) -> (f32, f32) {
        let each = self.springs.iter().map(|&(a, b, r)| (self.pos[a].distance(self.pos[b]) / r - 1.0).abs());
        (each.clone().sum::<f32>() / self.springs.len() as f32, each.fold(0.0, f32::max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CREW, HOODIE, LONG, TEE, pattern};

    /// Sides used by one triangle only, whose ends are not both on an open (unsewn) edge.
    fn gaps(g: &mut Garment, spacing: f32) -> Vec<(Vec2, Vec2)> {
        let c = Cloth::sew(g, spacing);
        let mut sides: HashMap<(usize, usize), (usize, Vec2, Vec2)> = HashMap::new();
        for t in &c.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let (p, q) = (c.particle[a], c.particle[b]);
                sides.entry((p.min(q), p.max(q))).or_insert((0, c.uv[a], c.uv[b])).0 += 1;
            }
        }
        let open: Vec<&Edge> =
            g.pieces.iter().flat_map(|p| &p.edges).filter(|e| e.finish != Finish::Seam).collect();
        sides
            .into_values()
            .filter(|(n, a, b)| *n == 1 && to_edges((*a + *b) / 2.0, open.iter().copied()) > 0.1)
            .map(|(_, a, b)| (a, b))
            .collect()
    }

    #[test]
    fn garments_are_sewn_shut() {
        for (name, spacing, mut g) in [
            ("tee", 0.95, pattern::top(&TEE)),
            ("long", 1.05, pattern::top(&LONG)),
            ("crew", 1.05, pattern::top(&CREW)),
            ("hoodie", 1.05, pattern::top(&HOODIE)),
            ("tote", 0.9, pattern::tote()),
            ("coarse", 2.0, pattern::top(&TEE)),
        ] {
            let gaps = gaps(&mut g, spacing);
            assert!(gaps.is_empty(), "{name}: {} open sides, e.g. {:?}", gaps.len(), &gaps[..gaps.len().min(6)]);
        }
    }

    #[test]
    fn sewn_edges_are_the_same_length_unless_gathered() {
        for mut g in [pattern::top(&TEE), pattern::top(&CREW), pattern::top(&HOODIE), pattern::tote()] {
            g.divide(1.0);
            for &((p, e), (q, f)) in &g.seams {
                let (a, b) = (&g.pieces[p], &g.pieces[q]);
                let ratio = pattern::length(&a.edges[e].line) / pattern::length(&b.edges[f].line);
                let gathered = a.material != b.material;
                assert!((0.97..1.03).contains(&ratio) || gathered, "{} to {}: {ratio}", a.name, b.name);
            }
        }
    }
}
