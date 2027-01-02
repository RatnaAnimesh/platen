//! The baked product mesh: a 3D surface whose UVs are the flat sewing pattern, in centimetres.
//!
//! `examples/sew` writes these files; the app embeds them. Because a UV *is* a position on the
//! pattern piece, artwork placed at "30 cm wide" is 30 cm of real cloth, however it drapes.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The same word for good: names of panels are compared all the time, and few of them are ever new.
pub fn name(s: &str) -> &'static str {
    static KNOWN: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.get(s).copied().unwrap_or_else(|| {
        let new: &'static str = s.to_owned().leak();
        known.insert(new);
        new
    })
}

/// How a panel is shaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Material {
    #[default]
    Jersey = 0,
    Rib = 1,
    Fleece = 2,
    Canvas = 3,
    Ceramic = 4,
    Paper = 5,
    Wood = 6,
    Vinyl = 7,
    Twill = 8,
    Cord = 9,
    /// Of whoever wears it: the colour is the skin's, and the shader draws the face.
    Skin = 10,
}

impl Material {
    fn from_u8(v: u8) -> Option<Self> {
        use Material::*;
        [Jersey, Rib, Fleece, Canvas, Ceramic, Paper, Wood, Vinyl, Twill, Cord, Skin].get(v as usize).copied()
    }
}

/// One vertex, laid out as the GPU reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    /// Draped position, cm.
    pub pos: Vec3,
    pub normal: Vec3,
    /// Position on the flat pattern piece, cm.
    pub uv: Vec2,
    /// Ambient occlusion on the outside and inside faces, 0..1.
    pub ao: Vec2,
    /// Distance to the nearest hem and nearest seam, cm, clamped to [`EDGE_MAX`].
    pub edge: Vec2,
}

/// Edge distances beyond this many cm are all "far away".
pub const EDGE_MAX: f32 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub name: &'static str,
    pub material: Material,
    /// Range into [`Mesh::indices`].
    pub indices: std::ops::Range<u32>,
    pub uv_min: Vec2,
    pub uv_max: Vec2,
    /// Where the piece lies when the garment is unfolded flat, cm.
    pub flat: Vec2,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub panels: Vec<Panel>,
}

const MAGIC: &[u8; 4] = b"PLT1";

fn quantise(v: f32, lo: f32, hi: f32) -> u16 {
    (((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0) * 65535.0).round() as u16
}

fn restore(v: u16, lo: f32, hi: f32) -> f32 {
    lo + f32::from(v) / 65535.0 * (hi - lo).max(1e-6)
}

fn unit_to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Mesh {
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.vertices.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v.pos), hi.max(v.pos)))
    }

    pub fn panel(&self, name: &str) -> Option<&Panel> {
        self.panels.iter().find(|p| p.name == name)
    }

    /// 20 bytes a vertex: positions and UVs to 16 bits of their bounding box, the rest to 8.
    pub fn to_bytes(&self) -> Vec<u8> {
        let (lo, hi) = self.bounds();
        let (uv_lo, uv_hi) = self.vertices.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), v| (a.min(v.uv), b.max(v.uv)));
        let mut out = MAGIC.to_vec();
        let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
        for n in [self.vertices.len(), self.indices.len(), self.panels.len()] {
            put(&(n as u32).to_le_bytes());
        }
        for f in [lo.to_array(), hi.to_array()].concat().into_iter().chain(uv_lo.to_array()).chain(uv_hi.to_array()) {
            put(&f.to_le_bytes());
        }
        for p in &self.panels {
            put(&[p.name.len() as u8, p.material as u8]);
            put(p.name.as_bytes());
            put(&p.indices.start.to_le_bytes());
            put(&p.indices.end.to_le_bytes());
            put(&p.flat.x.to_le_bytes());
            put(&p.flat.y.to_le_bytes());
        }
        for v in &self.vertices {
            for i in 0..3 {
                put(&quantise(v.pos[i], lo[i], hi[i]).to_le_bytes());
            }
            for i in 0..2 {
                put(&quantise(v.uv[i], uv_lo[i], uv_hi[i]).to_le_bytes());
            }
            for i in 0..3 {
                put(&((v.normal[i].clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
            }
            put(&[unit_to_u8(v.ao.x), unit_to_u8(v.ao.y)]);
            put(&[unit_to_u8(v.edge.x / EDGE_MAX), unit_to_u8(v.edge.y / EDGE_MAX)]);
        }
        for i in &self.indices {
            put(&i.to_le_bytes()[..3]);
        }
        out
    }

    /// `None` when the bytes are not a whole, self-consistent mesh.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        struct Reader<'a>(&'a [u8]);
        impl<'a> Reader<'a> {
            fn take(&mut self, n: usize) -> Option<&'a [u8]> {
                let (head, tail) = self.0.split_at_checked(n)?;
                self.0 = tail;
                Some(head)
            }
            fn u32(&mut self) -> Option<u32> {
                Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
            }
            fn f32(&mut self) -> Option<f32> {
                self.u32().map(f32::from_bits)
            }
            fn u16(&mut self) -> Option<u16> {
                Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
            }
        }
        let mut r = Reader(bytes);
        if r.take(4)? != MAGIC {
            return None;
        }
        let (nv, ni, np) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
        let mut vec3 = || Some(Vec3::new(r.f32()?, r.f32()?, r.f32()?));
        let (lo, hi) = (vec3()?, vec3()?);
        let uv_lo = Vec2::new(r.f32()?, r.f32()?);
        let uv_hi = Vec2::new(r.f32()?, r.f32()?);
        let mut panels = Vec::new();
        for _ in 0..np {
            let head = r.take(2)?;
            let material = Material::from_u8(head[1])?;
            let name = name(std::str::from_utf8(r.take(head[0] as usize)?).ok()?);
            let indices = r.u32()?..r.u32()?;
            let flat = Vec2::new(r.f32()?, r.f32()?);
            if indices.start > indices.end || indices.end as usize > ni {
                return None;
            }
            panels.push(Panel { name, material, indices, uv_min: Vec2::MAX, uv_max: Vec2::MIN, flat });
        }
        // Sizes come from the file, so check them against its length before reserving memory.
        if r.0.len() != nv.checked_mul(20)?.checked_add(ni.checked_mul(3)?)? {
            return None;
        }
        let mut vertices = Vec::with_capacity(nv);
        for _ in 0..nv {
            let mut v = Vertex::default();
            for i in 0..3 {
                v.pos[i] = restore(r.u16()?, lo[i], hi[i]);
            }
            for i in 0..2 {
                v.uv[i] = restore(r.u16()?, uv_lo[i], uv_hi[i]);
            }
            for i in 0..3 {
                v.normal[i] = f32::from(r.u16()? as i16) / 32767.0;
            }
            let b = r.take(4)?;
            v.ao = Vec2::new(f32::from(b[0]), f32::from(b[1])) / 255.0;
            v.edge = Vec2::new(f32::from(b[2]), f32::from(b[3])) / 255.0 * EDGE_MAX;
            vertices.push(v);
        }
        let mut indices = Vec::with_capacity(ni);
        for _ in 0..ni {
            let b = r.take(3)?;
            let i = u32::from_le_bytes([b[0], b[1], b[2], 0]);
            if i as usize >= nv {
                return None;
            }
            indices.push(i);
        }
        for p in &mut panels {
            for &i in &indices[p.indices.start as usize..p.indices.end as usize] {
                let uv = vertices[i as usize].uv;
                p.uv_min = p.uv_min.min(uv);
                p.uv_max = p.uv_max.max(uv);
            }
        }
        Some(Self { vertices, indices, panels })
    }

    /// Draped position and normal at a point of a flat pattern piece.
    pub fn at(&self, panel: &Panel, uv: Vec2) -> Option<(Vec3, Vec3)> {
        self.indices[panel.indices.start as usize..panel.indices.end as usize].chunks_exact(3).find_map(|tri| {
            let [a, b, c] = [0, 1, 2].map(|i| self.vertices[tri[i] as usize]);
            let (e1, e2, d) = (b.uv - a.uv, c.uv - a.uv, uv - a.uv);
            let det = e1.perp_dot(e2);
            let (u, v) = (d.perp_dot(e2) / det, e1.perp_dot(d) / det);
            (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0002).then(|| {
                let w = 1.0 - u - v;
                (a.pos * w + b.pos * u + c.pos * v, (a.normal * w + b.normal * u + c.normal * v).normalize_or_zero())
            })
        })
    }

    /// Only what is within some distance of any of these points.
    pub fn around(&self, spots: &[(Vec3, f32)]) -> Self {
        let near: Vec<bool> =
            self.vertices.iter().map(|v| spots.iter().any(|(at, r)| v.pos.distance_squared(*at) < r * r)).collect();
        let (mut panels, mut indices) = (vec![], vec![]);
        for p in &self.panels {
            let first = indices.len() as u32;
            let of = &self.indices[p.indices.start as usize..p.indices.end as usize];
            indices.extend(of.chunks_exact(3).filter(|t| t.iter().any(|i| near[*i as usize])).flatten());
            panels.push(Panel { indices: first..indices.len() as u32, ..p.clone() });
        }
        Self { vertices: self.vertices.clone(), indices, panels }
    }

    /// The nearest surface point a ray meets: panel index, pattern position and distance.
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<(usize, Vec2, f32)> {
        let mut best: Option<(usize, Vec2, f32)> = None;
        for (pi, panel) in self.panels.iter().enumerate() {
            for tri in self.indices[panel.indices.start as usize..panel.indices.end as usize].chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| self.vertices[tri[i] as usize]);
                let (e1, e2) = (b.pos - a.pos, c.pos - a.pos);
                let p = dir.cross(e2);
                let det = e1.dot(p);
                if det.abs() < 1e-9 {
                    continue;
                }
                let s = origin - a.pos;
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = dir.dot(q) / det;
                let t = e2.dot(q) / det;
                // A hair beyond each edge, or a ray through a seam of two triangles could slip between them.
                if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0002 && t > 0.0 && best.is_none_or(|b| t < b.2) {
                    best = Some((pi, a.uv * (1.0 - u - v) + b.uv * u + c.uv * v, t));
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad() -> Mesh {
        let v = |x: f32, y: f32| Vertex {
            pos: Vec3::new(x, y, 0.0),
            normal: Vec3::Z,
            uv: Vec2::new(x * 2.0, y * 2.0),
            ao: Vec2::new(1.0, 0.5),
            edge: Vec2::new(0.0, 5.0),
        };
        Mesh {
            vertices: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            panels: vec![Panel {
                name: "front",
                material: Material::Rib,
                indices: 0..6,
                uv_min: Vec2::ZERO,
                uv_max: Vec2::splat(20.0),
                flat: Vec2::new(1.0, 2.0),
            }],
        }
    }

    #[test]
    fn survives_a_round_trip() {
        let a = quad();
        let b = Mesh::from_bytes(&a.to_bytes()).unwrap();
        assert_eq!(a.indices, b.indices);
        assert_eq!(a.panels[0].name, b.panels[0].name);
        assert_eq!(a.panels[0].material, b.panels[0].material);
        for (x, y) in a.vertices.iter().zip(&b.vertices) {
            assert!(x.pos.distance(y.pos) < 1e-3 && x.uv.distance(y.uv) < 1e-3);
            assert!(x.ao.distance(y.ao) < 0.01 && x.edge.distance(y.edge) < 0.03);
        }
    }

    #[test]
    fn rejects_damaged_files() {
        let good = quad().to_bytes();
        for cut in 0..good.len() {
            assert!(Mesh::from_bytes(&good[..cut]).is_none(), "accepted a file cut at {cut}");
        }
        let mut huge = good.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Mesh::from_bytes(&huge).is_none());
    }

    #[test]
    fn a_ray_lands_on_the_pattern() {
        let (panel, uv, t) = quad().raycast(Vec3::new(2.5, 5.0, 8.0), -Vec3::Z).unwrap();
        assert_eq!(panel, 0);
        assert!(uv.distance(Vec2::new(5.0, 10.0)) < 1e-4 && (t - 8.0).abs() < 1e-4);
        assert!(quad().raycast(Vec3::new(20.0, 5.0, 8.0), -Vec3::Z).is_none());
    }

    #[test]
    fn no_ray_slips_between_two_triangles() {
        let m = quad();
        for i in 1..2000 {
            // Aimed at the edge the two triangles share, from all over.
            let t = i as f32 / 200.0;
            let eye = Vec3::new((t * 37.0).sin() * 30.0, (t * 23.0).cos() * 30.0, 41.7);
            let dir = (Vec3::new(t, t, 0.0) - eye).normalize();
            assert!(m.raycast(eye, dir).is_some(), "missed at {t}");
        }
    }
}
