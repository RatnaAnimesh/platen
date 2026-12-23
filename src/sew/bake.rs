//! Turn a draped cloth into a mesh: folded hems and smooth normals.

use super::cloth::{Cloth, Finish, Garment};
use crate::mesh::{EDGE_MAX, Material, Mesh, Panel, Vertex};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// `thickness` is how far an open edge of each piece turns in on itself, cm. With `numbers`, one for each
/// point of the pattern, those are kept where the distance to the nearest hem would be.
pub fn mesh(g: &Garment, c: &Cloth, thickness: &[f32], numbers: Option<&[f32]>) -> Mesh {
    // Along a crease the cloth faces two ways.
    let (out, back) = (c.facing(true), c.facing(false));
    let mut m = Mesh::default();
    for ((piece, cut), thickness) in g.pieces.iter().zip(&c.pieces).zip(thickness) {
        let first = m.indices.len() as u32;
        let base = m.vertices.len();
        for i in cut.verts.clone() {
            let p = c.particle[i];
            m.vertices.push(Vertex {
                pos: c.pos[p],
                normal: if out[p] == Vec3::ZERO { back[p] } else { out[p] },
                uv: c.uv[i],
                ao: Vec2::ONE,
                edge: numbers.map_or(c.edge[i], |n| Vec2::new(n[i], EDGE_MAX)),
            });
        }
        let local = |i: usize| (base + i - cut.verts.start) as u32;
        let mut sides: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        let mut other: HashMap<usize, u32> = HashMap::new();
        for n in cut.tris.clone() {
            let t = c.tris[n].map(|i| {
                let p = c.particle[i];
                if c.faces_out(n) || out[p] == Vec3::ZERO {
                    return local(i);
                }
                *other.entry(i).or_insert_with(|| {
                    let v = Vertex { normal: back[p], ..m.vertices[local(i) as usize] };
                    m.vertices.push(v);
                    m.vertices.len() as u32 - 1
                })
            });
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

pub fn finish_panel(m: &mut Mesh, name: &'static str, material: Material, first: u32, flat: Vec2) {
    let indices = first..m.indices.len() as u32;
    let (uv_min, uv_max) = m.indices[first as usize..]
        .iter()
        .map(|&i| m.vertices[i as usize].uv)
        .fold((Vec2::MAX, Vec2::MIN), |(a, b), v| (a.min(v), b.max(v)));
    m.panels.push(Panel { name, material, indices, uv_min, uv_max, flat });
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
