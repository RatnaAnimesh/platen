//! Cloth for a photograph: the same garment with sixteen triangles for every one, rounded off between them.
//!
//! Loop's subdivision, with the rules of Hoppe and others for sharp edges: seams, hems and tight folds are
//! smoothed along themselves and stay where the pieces meet.

use crate::mesh::{Material, Mesh, Vertex};
use glam::{FloatExt, Vec3, Vec3Swizzles};
use rayon::prelude::*;
use std::collections::HashMap;

fn is_cloth(m: Material) -> bool {
    matches!(m, Material::Jersey | Material::Rib | Material::Fleece | Material::Canvas | Material::Twill)
}

/// Skin is rounded off as well, but it has no creases.
fn is_soft(m: Material) -> bool {
    is_cloth(m) || m == Material::Skin
}

/// Every place once: points of different pieces that are sewn together lie on exactly the same spot.
fn places(m: &Mesh) -> (Vec<u32>, usize) {
    let mut known = HashMap::with_capacity(m.vertices.len());
    let which = m.vertices.iter().map(|v| {
        let next = known.len() as u32;
        *known.entry(v.pos.to_array().map(|c| (c + 0.0).to_bits())).or_insert(next)
    });
    let which = which.collect();
    (which, known.len())
}

struct Side {
    faces: u32,
    panel: usize,
    normal: Vec3,
    /// The corners across from it, added up.
    across: Vec3,
    sharp: bool,
}

fn split(m: &Mesh) -> Mesh {
    let (which, count) = places(m);
    let mut sides: HashMap<(u32, u32), Side> = HashMap::with_capacity(m.indices.len() / 2);
    let mut spot = vec![Vec3::ZERO; count];
    for (v, w) in m.vertices.iter().zip(&which) {
        spot[*w as usize] = v.pos;
    }
    let cloth = |n: &usize| is_soft(m.panels[*n].material);
    let faces =
        |n: usize| m.indices[m.panels[n].indices.start as usize..m.panels[n].indices.end as usize].chunks_exact(3);
    for n in (0..m.panels.len()).filter(cloth) {
        for t in faces(n) {
            let w = [0, 1, 2].map(|k| which[t[k] as usize]);
            let p = w.map(|w| spot[w as usize]);
            let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for k in 0..3 {
                let (a, b) = (w[k], w[(k + 1) % 3]);
                let across = p[(k + 2) % 3];
                let new = Side { faces: 0, panel: n, normal, across: Vec3::ZERO, sharp: false };
                let s = sides.entry((a.min(b), a.max(b))).or_insert(new);
                s.sharp |= s.panel != n || s.normal.dot(normal) < 0.2;
                s.faces += 1;
                s.across += across;
            }
        }
    }
    // What pulls on every place: its neighbours along sharp sides if it has two, else all of them.
    let mut near = vec![(Vec3::ZERO, 0_u32, Vec3::ZERO, 0_u32); count];
    for ((a, b), s) in &mut sides {
        s.sharp |= s.faces != 2;
        for (at, other) in [(*a, *b), (*b, *a)] {
            let n = &mut near[at as usize];
            (n.0, n.1) = (n.0 + spot[other as usize], n.1 + 1);
            if s.sharp {
                (n.2, n.3) = (n.2 + spot[other as usize], n.3 + 1);
            }
        }
    }
    let moved = |w: u32| {
        let (p, (all, n, along, sharp)) = (spot[w as usize], near[w as usize]);
        match (n, sharp) {
            (0, _) => p,
            (_, 0 | 1) => {
                let k = if n == 3 { 3.0 / 16.0 } else { 3.0 / (8.0 * n as f32) };
                p * (1.0 - n as f32 * k) + all * k
            }
            (_, 2) => p * 0.75 + along * 0.125,
            _ => p,
        }
    };
    let mut out = Mesh { vertices: m.vertices.clone(), ..Default::default() };
    for n in (0..m.panels.len()).filter(cloth) {
        for i in faces(n).flatten() {
            out.vertices[*i as usize].pos = moved(which[*i as usize]);
        }
    }
    for n in 0..m.panels.len() {
        let first = out.indices.len() as u32;
        if !cloth(&n) {
            out.indices.extend(faces(n).flatten());
        } else {
            let mut halves: HashMap<(u32, u32), u32> = HashMap::new();
            for t in faces(n) {
                let mid = [0, 1, 2].map(|k| {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    *halves.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        let (va, vb) = (&m.vertices[a as usize], &m.vertices[b as usize]);
                        let (wa, wb) = (which[a as usize], which[b as usize]);
                        let s = &sides[&(wa.min(wb), wa.max(wb))];
                        let ends = va.pos + vb.pos;
                        out.vertices.push(Vertex {
                            pos: if s.sharp { ends / 2.0 } else { ends * 0.375 + s.across * 0.125 },
                            normal: va.normal,
                            uv: (va.uv + vb.uv) / 2.0,
                            ao: (va.ao + vb.ao) / 2.0,
                            edge: (va.edge + vb.edge) / 2.0,
                        });
                        out.vertices.len() as u32 - 1
                    })
                });
                out.indices.extend([t[0], mid[0], mid[2], mid[0], t[1], mid[1], mid[2], mid[1], t[2]]);
                out.indices.extend(mid);
            }
        }
        let indices = first..out.indices.len() as u32;
        out.panels.push(crate::mesh::Panel { indices, ..m.panels[n].clone() });
    }
    out
}

/// Which way every corner faces: as its neighbours do, unless there is a crease between them.
fn face(m: &mut Mesh) {
    let (which, count) = places(m);
    let way = |t: &[u32]| {
        let p = [0, 1, 2].map(|k| m.vertices[t[k] as usize].pos);
        (p[1] - p[0]).cross(p[2] - p[0])
    };
    let ways: Vec<Vec3> = m.indices.chunks_exact(3).map(way).collect();
    let mut around: Vec<Vec<u32>> = vec![vec![]; count];
    for (n, t) in m.indices.chunks_exact(3).enumerate() {
        t.iter().for_each(|i| around[which[*i as usize] as usize].push(n as u32));
    }
    let mut done = vec![false; m.vertices.len()];
    for p in m.panels.clone().iter().filter(|p| is_soft(p.material)) {
        for c in p.indices.start as usize..p.indices.end as usize {
            let i = m.indices[c] as usize;
            let own = ways[c / 3].normalize_or_zero();
            if own == Vec3::ZERO {
                continue; // nothing of it to see
            }
            let near = around[which[i] as usize].iter().map(|n| ways[*n as usize]);
            let normal = near.filter(|w| w.dot(own) > 0.3 * w.length()).sum::<Vec3>().normalize_or(own);
            if !done[i] {
                (done[i], m.vertices[i].normal) = (true, normal);
            } else if m.vertices[i].normal.dot(normal) < 0.98 {
                m.vertices.push(Vertex { normal, ..m.vertices[i] });
                m.indices[c] = m.vertices.len() as u32 - 1;
            }
        }
    }
}

/// Smooth ups and downs, 0 to 1, a unit apart.
fn noise(p: Vec3) -> f32 {
    let (i, f) = (p.floor(), p - p.floor());
    let f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let at = |x: f32, y: f32, z: f32| {
        let q = ((i + Vec3::new(x, y, z)) * 0.1031).fract_gl();
        let q = q + q.dot(q.yzx() + 33.33);
        ((q.x + q.y) * q.z).fract_gl()
    };
    let row = |y: f32, z: f32| at(0.0, y, z).lerp(at(1.0, y, z), f.x);
    let sheet = |z: f32| row(0.0, z).lerp(row(1.0, z), f.y);
    sheet(0.0).lerp(sheet(1.0), f.z)
}

/// Cloth that has been folded, packed and worn: shallow creases that wander, and the unevenness between them, cm.
/// It goes by where the cloth hangs, not by the pattern, so that creases run on over the seams.
fn crumple(p: Vec3) -> f32 {
    let wander = Vec3::new(noise(p * 0.13), noise(p * 0.13 + 40.0), noise(p * 0.13 + 80.0)) * 7.0;
    let q = p + wander;
    let line = noise(Vec3::new(q.x * 0.21 + q.y * 0.10, q.y * 0.17 - q.x * 0.10, q.z * 0.15)) * 2.0 - 1.0;
    (-line * line * 22.0).exp() * 0.10 + noise(q * 0.42) * 0.12 + noise(q * 1.3) * 0.03
}

/// Push the cloth in and out by its creases. Ribbing and heavy woven cloth keep their shape better.
fn wear(m: &mut Mesh) {
    let (which, count) = places(m);
    let mut out = vec![(Vec3::ZERO, 1.0_f32); count];
    for p in m.panels.iter().filter(|p| is_cloth(p.material)) {
        let gives = match p.material {
            Material::Jersey => 0.9,
            Material::Fleece => 0.75,
            _ => 0.45,
        };
        for t in m.indices[p.indices.start as usize..p.indices.end as usize].chunks_exact(3) {
            let at = [0, 1, 2].map(|k| m.vertices[t[k] as usize].pos);
            let way = (at[1] - at[0]).cross(at[2] - at[0]);
            for i in t {
                let o = &mut out[which[*i as usize] as usize];
                *o = (o.0 + way, o.1.min(gives));
            }
        }
    }
    m.vertices.par_iter_mut().zip(which).for_each(|(v, w)| {
        let (way, gives) = out[w as usize];
        v.pos += way.normalize_or_zero() * (crumple(v.pos) - 0.09) * gives;
    });
}

pub fn finer(m: &Mesh) -> Mesh {
    let mut out = split(&split(m));
    wear(&mut out);
    face(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::products::PRODUCTS;

    #[test]
    fn a_finer_garment_is_the_same_garment() {
        for p in PRODUCTS.iter().filter(|p| p.is_cloth()) {
            let (m, f) = (p.mesh(), finer(&p.mesh()));
            let ((lo, hi), (flo, fhi)) = (m.bounds(), f.bounds());
            assert!((lo - flo).abs().max((hi - fhi).abs()).max_element() < 0.6, "{}", p.id);
            assert!(f.vertices.iter().all(|v| v.pos.is_finite() && (v.normal.length() - 1.0).abs() < 1e-3), "{}", p.id);
            for (a, b) in m.panels.iter().zip(&f.panels) {
                assert_eq!((a.name, a.uv_min, a.uv_max), (b.name, b.uv_min, b.uv_max));
                // The pattern is still the pattern: what is printed there does not move by more than its thread.
                let ink = |m: &Mesh, p: &crate::mesh::Panel| m.at(p, (a.uv_min + a.uv_max) / 2.0).map(|s| s.0);
                if let (Some(x), Some(y)) = (ink(&m, a), ink(&f, b)) {
                    assert!(x.distance(y) < 0.8, "{} {}: {x} to {y}", p.id, a.name);
                }
            }
            // Pieces are still sewn together: no more places on an open side than the garment had.
            let open = |m: &Mesh| {
                let which = places(m).0;
                let mut sides: HashMap<(u32, u32), u32> = HashMap::new();
                for t in m.indices.chunks_exact(3) {
                    for k in 0..3 {
                        let (a, b) = (which[t[k] as usize], which[t[(k + 1) % 3] as usize]);
                        *sides.entry((a.min(b), a.max(b))).or_default() += 1;
                    }
                }
                sides.values().filter(|n| **n == 1).count()
            };
            assert!(open(&f) <= open(&m) * 4, "{}: {} open sides from {}", p.id, open(&f), open(&m));
        }
    }
}
