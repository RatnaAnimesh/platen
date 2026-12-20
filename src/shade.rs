//! How much daylight reaches each part of a product, baked into its mesh.

use crate::mesh::Mesh;
use glam::{Vec2, Vec3};
use rayon::prelude::*;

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
