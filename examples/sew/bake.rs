//! Turn a draped cloth into the mesh the app ships: folded hems, smooth normals, ambient occlusion.

use crate::cloth::Cloth;
use crate::pattern::{Edge, Finish, Garment, Piece};
use glam::{Vec2, Vec3};
use platen::mesh::{Mesh, Panel, Vertex};
use rayon::prelude::*;
use std::collections::HashMap;

pub fn mesh(g: &Garment, c: &Cloth, thickness: f32) -> Mesh {
    let mut particle_normal = vec![Vec3::ZERO; c.pos.len()];
    for t in &c.tris {
        let p = t.map(|i| c.particle[i]);
        let n = (c.pos[p[1]] - c.pos[p[0]]).cross(c.pos[p[2]] - c.pos[p[0]]);
        for i in p {
            particle_normal[i] += n;
        }
    }
    let mut m = Mesh::default();
    for (piece, cut) in g.pieces.iter().zip(&c.pieces) {
        let first = m.indices.len() as u32;
        let base = m.vertices.len();
        for i in cut.verts.clone() {
            m.vertices.push(Vertex {
                pos: c.pos[c.particle[i]],
                normal: particle_normal[c.particle[i]].normalize_or_zero(),
                uv: c.uv[i],
                ao: Vec2::ONE,
                edge: c.edge[i],
            });
        }
        let local = |i: usize| (base + i - cut.verts.start) as u32;
        let mut sides: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        for t in &c.tris[cut.tris.clone()] {
            let t = t.map(local);
            m.indices.extend(t);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if sides.remove(&(b, a)).is_none() {
                    sides.insert((a, b), (a, b));
                }
            }
        }
        // Every open edge turns in on itself, so cloth has thickness where you can see it.
        let open: Vec<_> = piece.edges.iter().filter(|e| e.finish != Finish::Seam).collect();
        let on_open = |uv: Vec2| {
            open.iter().flat_map(|e| e.line.windows(2)).any(|w| {
                let t = ((uv - w[0]).dot(w[1] - w[0]) / (w[1] - w[0]).length_squared()).clamp(0.0, 1.0);
                uv.distance(w[0].lerp(w[1], t)) < 0.05
            })
        };
        let mut rim: HashMap<u32, u32> = HashMap::new();
        let mut rim_sides: Vec<_> = sides.into_values().collect();
        rim_sides.sort_unstable();
        for (a, b) in rim_sides {
            let (va, vb) = (m.vertices[a as usize], m.vertices[b as usize]);
            if !on_open(va.uv) || !on_open(vb.uv) || !on_open((va.uv + vb.uv) / 2.0) {
                continue;
            }
            let mut turned = |i: u32| {
                *rim.entry(i).or_insert_with(|| {
                    let mut v = m.vertices[i as usize];
                    v.pos -= v.normal * thickness;
                    m.vertices.push(v);
                    m.vertices.len() as u32 - 1
                })
            };
            let (ia, ib) = (turned(a), turned(b));
            m.indices.extend([b, a, ia, b, ia, ib]);
        }
        finish_panel(&mut m, piece.name, piece.material, first, piece.flat);
    }
    m
}

pub fn finish_panel(m: &mut Mesh, name: &str, material: platen::mesh::Material, first: u32, flat: Vec2) {
    let indices = first..m.indices.len() as u32;
    let (uv_min, uv_max) = m.indices[first as usize..]
        .iter()
        .map(|&i| m.vertices[i as usize].uv)
        .fold((Vec2::MAX, Vec2::MIN), |(a, b), v| (a.min(v), b.max(v)));
    m.panels.push(Panel { name: name.into(), material, indices, uv_min, uv_max, flat });
}

/// Lay a flat piece onto the front panel, lifted off it: a kangaroo pocket, open at its slanted sides.
pub fn pocket(m: &mut Mesh, lift: f32) {
    let (top, bottom, y0, y1) = (11.5, 17.5, 1.8, 20.5);
    let line = |a: [f32; 2], b: [f32; 2], finish| Edge { line: vec![a.into(), b.into()], finish, segments: 0 };
    let mut g = Garment {
        pieces: vec![Piece {
            name: "pocket",
            material: m.panel("front").unwrap().material,
            edges: vec![
                line([-bottom, y0], [bottom, y0], Finish::Seam),
                line([bottom, y0], [bottom, 6.0], Finish::Seam),
                line([bottom, 6.0], [top, y1], Finish::Hem),
                line([top, y1], [-top, y1], Finish::Seam),
                line([-top, y1], [-bottom, 6.0], Finish::Hem),
                line([-bottom, 6.0], [-bottom, y0], Finish::Seam),
            ],
            place: Box::new(|p| p.extend(0.0)),
            flat: Vec2::ZERO,
        }],
        seams: vec![],
    };
    let mut c = Cloth::sew(&mut g, 0.8);
    let front = m.panel("front").unwrap().clone();
    let under = &m.indices[front.indices.start as usize..front.indices.end as usize];
    for (i, &p) in c.particle.iter().enumerate() {
        let uv = c.uv[i];
        // The front's own surface at this point of the pattern.
        let (pos, normal) = under
            .chunks_exact(3)
            .find_map(|t| {
                let [a, b, d] = [0, 1, 2].map(|k| m.vertices[t[k] as usize]);
                let area = (b.uv - a.uv).perp_dot(d.uv - a.uv);
                let w = [(b.uv - uv).perp_dot(d.uv - uv), (d.uv - uv).perp_dot(a.uv - uv)].map(|x| x / area);
                let w = [w[0], w[1], 1.0 - w[0] - w[1]];
                (area.abs() > 1e-6 && w.iter().all(|x| *x >= -1e-3)).then(|| {
                    (a.pos * w[0] + b.pos * w[1] + d.pos * w[2], a.normal * w[0] + b.normal * w[1] + d.normal * w[2])
                })
            })
            .expect("the pocket lies inside the front panel");
        c.pos[p] = pos + normal.normalize() * lift * (0.5 + 0.5 * (c.edge[i].y / 3.0).min(1.0));
    }
    let patch = mesh(&g, &c, 0.3);
    let (base, first) = (m.vertices.len() as u32, m.indices.len() as u32);
    m.vertices.extend(patch.vertices);
    m.indices.extend(patch.indices.iter().map(|i| i + base));
    finish_panel(m, "pocket", front.material, first, front.flat + Vec2::new(0.0, -36.0));
}

// --- Ambient occlusion -------------------------------------------------------------------------

struct Bvh {
    tris: Vec<[Vec3; 3]>,
    nodes: Vec<(Vec3, Vec3, usize, usize)>, // lo, hi, and either (right child, 0) or (start, count)
}

impl Bvh {
    fn new(m: &Mesh) -> Self {
        let mut tris: Vec<_> =
            m.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|i| m.vertices[t[i] as usize].pos)).collect();
        let mut nodes = vec![];
        fn build(tris: &mut [[Vec3; 3]], at: usize, nodes: &mut Vec<(Vec3, Vec3, usize, usize)>) {
            let (lo, hi) = tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
            let me = nodes.len();
            nodes.push((lo, hi, at, tris.len()));
            if tris.len() > 6 {
                let size = hi - lo;
                let axis = if size.x > size.y && size.x > size.z {
                    0
                } else if size.y > size.z {
                    1
                } else {
                    2
                };
                let mid = tris.len() / 2;
                let mean = |t: &[Vec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                tris.select_nth_unstable_by(mid, |a, b| mean(a).total_cmp(&mean(b)));
                let (l, r) = tris.split_at_mut(mid);
                build(l, at, nodes);
                nodes[me] = (lo, hi, nodes.len(), 0);
                build(r, at + mid, nodes);
            }
        }
        build(&mut tris, 0, &mut nodes);
        Bvh { tris, nodes }
    }

    /// Distance to the first hit within `far`.
    fn cast(&self, o: Vec3, d: Vec3, far: f32) -> Option<f32> {
        let inv = d.recip();
        let mut best = far;
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let (lo, hi, a, count) = self.nodes[i];
            let (t0, t1) = ((lo - o) * inv, (hi - o) * inv);
            let (near, out) = (t0.min(t1).max_element(), t0.max(t1).min_element());
            if near > out || out < 0.0 || near > best {
                continue;
            }
            if count == 0 {
                stack.extend([a, i + 1]);
                continue;
            }
            for t in &self.tris[a..a + count] {
                let (e1, e2, s) = (t[1] - t[0], t[2] - t[0], o - t[0]);
                let p = d.cross(e2);
                let det = e1.dot(p);
                if det.abs() < 1e-9 {
                    continue;
                }
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = d.dot(q) / det;
                let h = e2.dot(q) / det;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && h > 1e-3 && h < best {
                    best = h;
                }
            }
        }
        (best < far).then_some(best)
    }
}

/// Cosine-weighted occlusion for both faces, with nearby blockers counting most.
pub fn occlude(m: &mut Mesh, reach: f32) {
    let bvh = Bvh::new(m);
    const RAYS: usize = 160;
    let ao: Vec<Vec2> = m
        .vertices
        .par_iter()
        .map(|v| {
            let face = |n: Vec3| {
                let (t, b) = n.any_orthonormal_pair();
                let open: f32 = (0..RAYS)
                    .map(|i| {
                        let r = ((i as f32 + 0.5) / RAYS as f32).sqrt();
                        let a = i as f32 * 2.399_963;
                        let d = t * (a.cos() * r) + b * (a.sin() * r) + n * (1.0 - r * r).sqrt();
                        bvh.cast(v.pos + n * 0.25, d, reach).map_or(1.0, |h| (h / reach).powf(0.6))
                    })
                    .sum();
                open / RAYS as f32
            };
            Vec2::new(face(v.normal), face(-v.normal))
        })
        .collect();
    m.vertices.iter_mut().zip(ao).for_each(|(v, a)| v.ao = a);
}

/// A plain shaded picture, for judging folds while working on a pattern.
pub fn preview(m: &Mesh, yaw: f32, size: u32) -> image::RgbImage {
    let (lo, hi) = m.bounds();
    let mid = (lo + hi) / 2.0;
    let scale = size as f32 * 0.92 / (hi - lo).max_element();
    let rot = glam::Quat::from_rotation_y(yaw);
    let mut img = image::RgbImage::from_pixel(size, size, image::Rgb([236, 234, 230]));
    let mut depth = vec![f32::MIN; (size * size) as usize];
    let light = Vec3::new(-0.55, 0.65, 0.55).normalize();
    for t in m.indices.chunks_exact(3) {
        let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
        let p = v.map(|v| {
            let q = rot * (v.pos - mid);
            Vec3::new(size as f32 / 2.0 + q.x * scale, size as f32 / 2.0 - q.y * scale, q.z)
        });
        let area = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
        if area.abs() < 1e-6 {
            continue;
        }
        let (a, b) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        for y in a.y.max(0.0) as u32..=(b.y as u32).min(size - 1) {
            for x in a.x.max(0.0) as u32..=(b.x as u32).min(size - 1) {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w = [
                    (p[1].truncate() - q).perp_dot(p[2].truncate() - q) / area,
                    (p[2].truncate() - q).perp_dot(p[0].truncate() - q) / area,
                    (p[0].truncate() - q).perp_dot(p[1].truncate() - q) / area,
                ];
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let z = p[0].z * w[0] + p[1].z * w[1] + p[2].z * w[2];
                let k = (y * size + x) as usize;
                if z <= depth[k] {
                    continue;
                }
                depth[k] = z;
                // Screen y points down, so outward faces have negative area.
                let front = area < 0.0;
                let mut n = rot * (v[0].normal * w[0] + v[1].normal * w[1] + v[2].normal * w[2]);
                if !front {
                    n = -n;
                }
                let ao = v.iter().zip(w).map(|(v, w)| if front { v.ao.x } else { v.ao.y } * w).sum::<f32>();
                let s = (n.normalize().dot(light).max(0.0) * 0.75 + 0.35) * (0.25 + 0.75 * ao);
                let tint = if front { [0.95, 0.94, 0.92] } else { [0.8, 0.72, 0.66] };
                img.put_pixel(x, y, image::Rgb(tint.map(|c: f32| ((c * s).clamp(0.0, 1.0).powf(0.8) * 255.0) as u8)));
            }
        }
    }
    img
}
