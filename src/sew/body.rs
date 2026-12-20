//! Who wears it: a mannequin as a distance field, in the garment's frame (y = 0 at the top of the shoulder).

use crate::mesh::{EDGE_MAX, Vertex};
use glam::{IVec3, Vec2, Vec3, vec2, vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Person,
    /// Soft contents that keep a bag from hanging like a sheet.
    Contents,
}

/// Measurements, cm. The last is how far the bust stands out from the ribs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    #[serde(default)]
    pub form: Form,
    pub height: f32,
    pub chest: f32,
    pub waist: f32,
    pub hips: f32,
    #[serde(default)]
    pub bust: f32,
    /// Degrees the arms are held away from the body.
    #[serde(default = "relaxed")]
    pub arms: f32,
}

fn relaxed() -> f32 {
    35.5
}

/// What the rows below come to, round the body. Everyone else is scaled from here.
const BASE: Body =
    Body { form: Form::Person, height: 178.0, chest: 99.0, waist: 88.0, hips: 100.0, bust: 0.0, arms: 35.5 };

impl Default for Body {
    fn default() -> Self {
        BASE
    }
}

const fn person(height: f32, chest: f32, waist: f32, hips: f32, bust: f32) -> Body {
    Body { height, chest, waist, hips, bust, ..BASE }
}

/// Starting points. Every number can be changed.
pub const PEOPLE: &[(&str, Body)] = &[
    ("Man S", person(173.0, 91.0, 78.0, 93.0, 0.0)),
    ("Man M", person(176.0, 96.0, 83.0, 97.0, 0.0)),
    ("Man L", BASE),
    ("Man XL", person(181.0, 109.0, 99.0, 108.0, 0.0)),
    ("Man 2XL", person(182.0, 120.0, 112.0, 117.0, 0.0)),
    ("Woman S", person(164.0, 82.0, 66.0, 91.0, 3.5)),
    ("Woman M", person(167.0, 87.0, 71.0, 96.0, 4.0)),
    ("Woman L", person(169.0, 95.0, 79.0, 103.0, 4.5)),
    ("Woman XL", person(170.0, 106.0, 92.0, 113.0, 5.0)),
    ("Child 8", person(128.0, 64.0, 57.0, 68.0, 0.0)),
];

/// y, half width, half depth, depth centre.
const TORSO: &[(f32, f32, f32, f32)] = &[
    (4.0, 5.8, 6.0, -0.6),
    (1.0, 6.6, 6.6, -0.8),
    (-1.5, 10.5, 7.4, -0.8),
    (-4.0, 15.5, 8.6, -0.6),
    (-8.0, 18.0, 10.4, -0.2),
    (-15.0, 18.3, 12.2, 0.5),
    (-22.0, 18.0, 12.8, 0.8),
    (-32.0, 16.8, 12.0, 0.6),
    (-43.0, 16.0, 11.4, 0.6),
    (-54.0, 17.3, 12.0, 0.2),
    (-64.0, 18.3, 12.6, -0.3),
    (-76.0, 17.8, 12.2, -0.2),
    (-100.0, 17.0, 12.0, 0.0),
];

/// Where the body is widest, narrowest and widest again, and where the legs part.
pub const CHEST: f32 = -18.0;
pub const WAIST: f32 = -43.0;
pub const HIPS: f32 = -64.0;
pub const CROTCH: f32 = -73.0;
const FLOOR: f32 = -148.0;
/// Shoulder to elbow, cm.
const UPPER_ARM: f32 = 29.0;
const LEG: [Vec3; 3] = [vec3(9.3, -66.0, -0.4), vec3(9.6, -101.0, 0.4), vec3(10.0, -140.0, -1.6)];

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

fn capsule(p: Vec3, a: Vec3, b: Vec3, ra: f32, rb: f32) -> f32 {
    let (pa, ba) = (p - a, b - a);
    let h = (pa.dot(ba) / ba.length_squared()).clamp(0.0, 1.0);
    (pa - ba * h).length() - (ra + (rb - ra) * h)
}

fn ellipsoid(p: Vec3, r: Vec3) -> f32 {
    let (k0, k1) = ((p / r).length(), (p / (r * r)).length());
    if k1 < 1e-6 { -r.min_element() } else { k0 * (k0 - 1.0) / k1 }
}

/// Half width, half depth and depth centre of the trunk at a height.
fn rows(y: f32) -> (f32, f32, f32) {
    let rows = TORSO;
    let y = y.clamp(rows[rows.len() - 1].0, rows[0].0);
    let i = rows.windows(2).position(|w| y <= w[0].0 && y >= w[1].0).unwrap_or(0);
    // A cubic through the rows: straight lines or eased steps both show up as bands in the cloth.
    let (a, b) = (rows[i], rows[i + 1]);
    let (before, after) = (rows[i.saturating_sub(1)], rows[(i + 2).min(rows.len() - 1)]);
    let span = a.0 - b.0;
    let t = (a.0 - y) / span;
    let curve = |f: fn(&(f32, f32, f32, f32)) -> f32| {
        let (p, q) = (f(&a), f(&b));
        let m0 = (q - f(&before)) / (before.0 - b.0) * span;
        let m1 = (f(&after) - p) / (a.0 - after.0) * span;
        let (t2, t3) = (t * t, t * t * t);
        p * (2.0 * t3 - 3.0 * t2 + 1.0) + m0 * (t3 - 2.0 * t2 + t) + q * (3.0 * t2 - 2.0 * t3) + m1 * (t3 - t2)
    };
    (curve(|r| r.1), curve(|r| r.2), curve(|r| r.3))
}

impl Body {
    /// Size against the mannequin the rows describe.
    pub fn scale(&self) -> f32 {
        self.height / BASE.height
    }

    /// How much wider than that it is at a height of the mannequin, beyond being taller.
    fn girth(&self, y: f32) -> f32 {
        let k = |mine: f32, base: f32| mine / base / self.scale();
        let (chest, waist, hips) = (k(self.chest, BASE.chest), k(self.waist, BASE.waist), k(self.hips, BASE.hips));
        let ease = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let mid = chest + (waist - chest) * ease((-24.0 - y) / 19.0);
        mid + (hips - waist) * ease((WAIST - y) / 18.0)
    }

    /// Half width and half depth of the trunk at a height, cm.
    pub fn trunk(&self, y: f32) -> Vec2 {
        let y = y / self.scale();
        let (w, d, _) = rows(y);
        vec2(w, d) * self.girth(y) * self.scale()
    }

    /// The left shoulder joint, and the way the upper arm and the forearm go: a relaxed arm swings a little forward.
    pub fn arm(&self) -> (Vec3, [Vec3; 2]) {
        let (s, a) = (self.scale(), self.arms.to_radians());
        let upper = vec3(a.sin(), -a.cos(), 0.0);
        let joint = vec3(17.5 * (0.55 + 0.45 * self.girth(-10.0)), -7.0, 0.0) * s;
        (joint, [upper, (upper + vec3(-0.12, 0.0, 0.22)).normalize()])
    }

    /// A point down the middle of the left arm or leg, the way it goes there, and how thick it is.
    pub fn limb(&self, leg: bool, down: f32) -> (Vec3, Vec3, f32) {
        let s = self.scale();
        let (a, b, c, size) = if leg {
            let x = self.girth(HIPS);
            let at = LEG.map(|p| vec3(p.x * x, p.y, p.z) * s);
            (at[0], (at[1] - at[0]).normalize(), (at[2] - at[1]).normalize(), LEG[0].distance(LEG[1]) * s)
        } else {
            let (joint, [upper, fore]) = self.arm();
            (joint, upper, fore, UPPER_ARM * s)
        };
        // Ease round the elbow or knee so that the cloth starts without a crease.
        let k = ((down - size) / 12.0 + 0.5).clamp(0.0, 1.0);
        let way = b.lerp(c, k * k * (3.0 - 2.0 * k)).normalize();
        let thick = if leg { 9.4 - 4.5 * (down / s / 74.0).clamp(0.0, 1.0) } else { 5.4 } * s;
        (a + b * down.min(size) + c * (down - size).max(0.0), way, thick)
    }

    /// The same as a solid, with everything worked out that does not depend on the point asked about.
    pub fn figure(&self) -> Figure {
        let s = self.scale();
        let (joint, [upper, fore]) = self.arm();
        let joint = joint / s;
        let elbow = joint + upper * UPPER_ARM;
        let wrist = elbow + fore * 26.0;
        let x = self.girth(HIPS);
        let hips = LEG.map(|p| vec3(p.x * x, p.y, p.z));
        Figure { body: *self, s, joint, elbow, wrist, fore, legs: hips, thigh: x, thick: 0.5 + 0.5 * self.girth(CHEST) }
    }

    /// The ground it stands on.
    pub fn floor(&self) -> f32 {
        if self.form == Form::Person { FLOOR * self.scale() } else { f32::MIN }
    }
}

pub struct Figure {
    body: Body,
    s: f32,
    joint: Vec3,
    elbow: Vec3,
    wrist: Vec3,
    fore: Vec3,
    legs: [Vec3; 3],
    thigh: f32,
    thick: f32,
}

impl Figure {
    /// The field itself. It is stretched where the trunk tapers; [`Self::sample`] makes up for that.
    fn raw(&self, p: Vec3) -> f32 {
        if self.body.form == Form::Contents {
            return ellipsoid(p - vec3(0.0, -25.0, 0.0), vec3(17.0, 19.5, 4.2));
        }
        let p = p / self.s;
        let m = vec3(p.x.abs(), p.y, p.z);
        let (w, d, z) = rows(p.y);
        let k = self.body.girth(p.y);
        let (w, d) = (w * k, d * k);
        // A slightly squared ellipse reads as a ribcage rather than a tube.
        let q = ((p.x / w).abs().powf(2.3) + ((p.z - z) / d).abs().powf(2.3)).powf(1.0 / 2.3);
        let side = ((q - 1.0) * w.min(d)).max((p.y - TORSO[0].0) * 0.7);
        // Rounded off below, where the legs take over.
        let mut out = -smooth_min(-side, (p.y - CROTCH) * 0.8, 8.0);
        if self.body.bust > 0.0 && p.y > WAIST {
            let at = vec3(8.6 * k, CHEST - 3.0, z + d - 6.5 + self.body.bust / self.s);
            out = smooth_min(out, ellipsoid(m - at, vec3(6.6, 6.6, 6.5) * (0.7 + 0.3 * k)), 3.0);
        }
        if p.y < CROTCH + 25.0 {
            let [hip, knee, ankle] = self.legs;
            let leg = capsule(m, hip, knee, 9.3 * self.thigh, 5.9).min(capsule(m, knee, ankle, 5.9, 3.9));
            let foot = capsule(m, vec3(ankle.x, -144.2, -2.0), vec3(ankle.x + 1.8, -145.4, 14.0), 3.8, 2.6);
            out = smooth_min(out, smooth_min(leg, foot, 2.0), 4.0);
        }
        if m.x > 8.0 {
            let (joint, elbow, wrist, fore, t) = (self.joint, self.elbow, self.wrist, self.fore, self.thick);
            let arm = capsule(m, joint, elbow, 6.2 * t, 4.6 * t).min(capsule(m, elbow, wrist, 4.6 * t, 3.2));
            let hand = capsule(m, wrist + fore * 3.0, wrist + fore * 13.0, 3.4, 2.4);
            out = smooth_min(out, smooth_min(arm, hand, 1.5), 3.5);
        }
        if p.y > -4.0 {
            out = out.min(capsule(p, vec3(0.0, 0.0, -1.0), vec3(0.0, 12.0, 0.5), 6.0, 5.8));
            out = smooth_min(out, ellipsoid(p - vec3(0.0, 17.2, 1.2), vec3(9.2, 12.8, 11.2)), 3.0);
        }
        out * self.s
    }

    /// Distance to the skin and the outward direction; nothing for a point farther off than `reach`.
    pub fn sample(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let d = self.raw(p);
        if d > reach * 2.0 + 1.0 {
            return None; // even where the field is stretched, that is out of reach
        }
        const E: f32 = 0.05;
        let g = vec3(self.raw(p + Vec3::X * E) - d, self.raw(p + Vec3::Y * E) - d, self.raw(p + Vec3::Z * E) - d) / E;
        let slope = g.length().max(0.2);
        Some((d / slope.max(1.0), g / slope))
    }
}

impl Body {
    /// Something to look at: the surface of the field, by the cells it runs through.
    pub fn skin(&self) -> (Vec<Vertex>, Vec<u32>) {
        if self.form != Form::Person {
            return (vec![], vec![]);
        }
        const CELL: f32 = 1.6;
        let figure = self.figure();
        let s = self.scale();
        let reach = (self.arm().0.x + 72.0 * s * self.arms.to_radians().sin() + 8.0).max(34.0 * s);
        let (lo, hi) = (vec3(-reach, FLOOR * s - 2.0, -24.0 * s), vec3(reach, 37.0 * s, 26.0 * s));
        let n = ((hi - lo) / CELL).ceil().as_ivec3() + 1;
        let at = |c: IVec3| (c.x + n.x * (c.y + n.y * c.z)) as usize;
        let place = |i: usize| {
            let i = i as i32;
            IVec3::new(i % n.x, i / n.x % n.y, i / (n.x * n.y))
        };
        let field: Vec<f32> = (0..(n.x * n.y * n.z) as usize)
            .into_par_iter()
            .map(|i| figure.raw(lo + place(i).as_vec3() * CELL))
            .collect();
        // One vertex in every cell the surface crosses, in the middle of where it does.
        let corner = |k: i32| IVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1);
        let found: Vec<(usize, Vec3)> = (0..field.len())
            .into_par_iter()
            .filter_map(|i| {
                let c = place(i);
                if c.cmpge(n - 1).any() {
                    return None;
                }
                let d: [f32; 8] = std::array::from_fn(|k| field[at(c + corner(k as i32))]);
                let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                for (a, b) in
                    [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)]
                {
                    if (d[a] < 0.0) != (d[b] < 0.0) {
                        let t = d[a] / (d[a] - d[b]);
                        sum += corner(a as i32).as_vec3().lerp(corner(b as i32).as_vec3(), t);
                        count += 1.0;
                    }
                }
                (count > 0.0).then(|| (i, lo + (c.as_vec3() + sum / count) * CELL))
            })
            .collect();
        let mut which = vec![u32::MAX; field.len()];
        for (k, (i, _)) in found.iter().enumerate() {
            which[*i] = k as u32;
        }
        let vertices = found
            .par_iter()
            .map(|(_, p)| {
                let (d, normal) = figure.sample(*p, 9.0).unwrap_or((0.0, Vec3::Z));
                // Grey all round: a mannequin has no pattern to line a weave up with.
                Vertex { pos: *p - normal * d, normal, uv: Vec2::ZERO, ao: Vec2::ONE, edge: Vec2::splat(EDGE_MAX) }
            })
            .collect();
        // A face across every edge of the grid that goes in or out.
        let mut indices = vec![];
        for (i, _) in &found {
            let c = place(*i);
            for (u, v, w) in
                [(IVec3::X, IVec3::Y, IVec3::Z), (IVec3::Y, IVec3::Z, IVec3::X), (IVec3::Z, IVec3::X, IVec3::Y)]
            {
                if (c * (v + w)).element_sum() == 0 || (c * v).element_sum() == 0 || (c * w).element_sum() == 0 {
                    continue;
                }
                let (a, b) = (field[*i], field[at(c + u)]);
                if (a < 0.0) == (b < 0.0) {
                    continue;
                }
                let q = [c, c - v, c - v - w, c - w].map(|c| which[at(c)]);
                let [a1, b1, c1, d1] = if a < 0.0 { [q[0], q[1], q[2], q[3]] } else { [q[3], q[2], q[1], q[0]] };
                indices.extend([a1, b1, c1, a1, c1, d1]);
            }
        }
        (vertices, indices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round the trunk along its skin at a height.
    fn round(b: &Body, y: f32) -> f32 {
        let (y, figure) = (y * b.scale(), b.figure());
        let points: Vec<Vec2> = (0..720)
            .map(|i| {
                let way = Vec2::from_angle((i as f32 / 2.0).to_radians());
                let inside = |r: f32| figure.raw(vec3(way.x * r, y, way.y * r)) < 0.0;
                let (mut lo, mut hi) = (0.0, 60.0);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if inside(mid) { lo = mid } else { hi = mid }
                }
                way * lo
            })
            .collect();
        (0..720).map(|i| points[i].distance(points[(i + 1) % 720])).sum()
    }

    #[test]
    fn a_body_has_the_measurements_it_is_given() {
        for (name, b) in PEOPLE {
            let b = Body { bust: 0.0, arms: 80.0, ..*b };
            for (what, y, cm) in [("waist", WAIST, b.waist), ("hips", -62.0, b.hips)] {
                let got = round(&b, y);
                assert!((got - cm).abs() < cm * 0.04, "{name}: {what} {got:.1}, not {cm}");
            }
        }
    }

    #[test]
    fn the_skin_is_closed_and_faces_out() {
        let b = PEOPLE[6].1;
        let (v, i) = b.skin();
        let mut sides = std::collections::HashMap::new();
        for t in i.chunks_exact(3) {
            let [p, q, r] = [0, 1, 2].map(|k| v[t[k] as usize]);
            assert!((q.pos - p.pos).cross(r.pos - p.pos).dot(p.normal + q.normal + r.normal) > -0.5);
            for k in 0..3 {
                *sides.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        assert!(sides.iter().all(|((a, b), _)| sides.contains_key(&(*b, *a))), "there is a hole in it");
        let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.pos.y), b.max(v.pos.y)));
        assert!((hi - lo - b.height).abs() < 9.0, "{} cm tall, not {}", hi - lo, b.height);
    }
}
