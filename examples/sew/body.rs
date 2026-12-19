//! The invisible mannequin: a signed distance field, in the garment's frame (y = 0 at the shoulder).

use crate::pattern::{ARM_ANGLE, SHOULDER_JOINT};
use glam::{Vec3, vec3};

#[derive(Clone, Copy, PartialEq)]
pub enum Form {
    Person { head: bool },
    /// Soft contents that keep a bag from hanging like a sheet.
    Contents,
}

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

fn torso(p: Vec3) -> f32 {
    let rows = TORSO;
    let y = p.y.clamp(rows[rows.len() - 1].0, rows[0].0);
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
    let (w, d, z) = (curve(|r| r.1), curve(|r| r.2), curve(|r| r.3));
    // A slightly squared ellipse reads as a ribcage rather than a tube.
    let q = ((p.x / w).abs().powf(2.3) + ((p.z - z) / d).abs().powf(2.3)).powf(1.0 / 2.3);
    let radial = (q - 1.0) * w.min(d);
    radial.max((p.y - rows[0].0) * 0.7)
}

impl Form {
    fn raw(self, p: Vec3) -> f32 {
        match self {
            Form::Contents => ellipsoid(p - vec3(0.0, -25.0, 0.0), vec3(17.0, 19.5, 4.2)),
            Form::Person { head } => {
                let m = vec3(p.x.abs(), p.y, p.z);
                let axis = vec3(ARM_ANGLE.sin(), -ARM_ANGLE.cos(), 0.0);
                let elbow = SHOULDER_JOINT + axis * 29.0;
                // The forearm swings slightly forward, as a relaxed arm does.
                let wrist = elbow + (axis + vec3(-0.12, 0.0, 0.22)).normalize() * 26.0;
                let arm = capsule(m, SHOULDER_JOINT, elbow, 6.2, 4.6).min(capsule(m, elbow, wrist, 4.6, 3.2));
                let mut d = smooth_min(torso(p), arm, 3.5);
                d = d.min(capsule(p, vec3(0.0, 0.0, -1.0), vec3(0.0, 12.0, 0.5), 6.0, 5.8));
                if head {
                    d = smooth_min(d, ellipsoid(p - vec3(0.0, 20.0, 1.5), vec3(10.0, 14.5, 12.0)), 3.0);
                }
                d
            }
        }
    }

    /// Distance to the form and the outward direction. The raw field is stretched where the
    /// torso tapers, so it is divided by its own slope.
    pub fn sample(self, p: Vec3) -> (f32, Vec3) {
        let d = self.raw(p);
        const E: f32 = 0.05;
        let g = vec3(
            self.raw(p + Vec3::X * E) - d,
            self.raw(p + Vec3::Y * E) - d,
            self.raw(p + Vec3::Z * E) - d,
        ) / E;
        let slope = g.length().max(0.2);
        (d / slope.max(1.0), g / slope)
    }

    pub fn near(self, p: Vec3) -> bool {
        self.raw(p) < 3.0
    }
}
