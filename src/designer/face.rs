//! A face with its eyes shut, worked out from round shapes that run into each other, and how light falls on it.
//! It is nobody's: no picture, scan or person went into it.

use glam::{Mat3, Vec2, Vec3, vec2, vec3};

/// Its head is about 2 high, with x to the right, y up and z out of the picture.
pub struct Head {
    turn: Mat3,
    light: Vec3,
    /// Moulded into a disc, as on an old drawing of the sun, rather than on a neck.
    pub disc: bool,
}

fn egg(p: Vec3, at: Vec3, r: Vec3) -> f32 {
    let q = (p - at) / r;
    let far = q.length();
    far * (far - 1.0) / (q / r).length().max(1e-6)
}

fn limb(p: Vec3, a: Vec3, b: Vec3, from: f32, to: f32) -> f32 {
    let (pa, ba) = (p - a, b - a);
    let t = (pa.dot(ba) / ba.length_squared()).clamp(0.0, 1.0);
    (pa - ba * t).length() - (from + (to - from) * t)
}

/// Two shapes as one, with the seam rounded off over `k`.
fn join(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k / 4.0
}

fn carve(a: f32, b: f32, k: f32) -> f32 {
    -join(-a, b, k)
}

impl Head {
    /// Turned to one side, nodding and leaning, in radians, with the light from the side it does not look to.
    pub fn new(aside: f32, nod: f32, lean: f32, disc: bool) -> Self {
        let turn = Mat3::from_rotation_y(aside) * Mat3::from_rotation_x(nod) * Mat3::from_rotation_z(lean);
        let side = if aside < 0.0 { 1.0 } else { -1.0 };
        Self { turn, light: vec3(side * 0.75, 0.55, 0.45).normalize(), disc }
    }

    /// How far a point is from the skin.
    fn far(&self, p: Vec3) -> f32 {
        let m = vec3(p.x.abs(), p.y, p.z);
        let v = vec3;
        let mut d = egg(p, v(0.0, 0.34, -0.14), v(0.68, 0.72, 0.84));
        d = join(d, egg(p, v(0.0, -0.12, 0.12), v(0.55, 0.74, 0.60)), 0.25);
        d = join(d, egg(p, v(0.0, -0.60, 0.25), v(0.40, 0.27, 0.38)), 0.22);
        d = join(d, egg(p, v(0.0, -0.835, 0.53), v(0.17, 0.12, 0.13)), 0.20);
        // Cheekbones, brow, sockets and what is in them.
        d = join(d, egg(m, v(0.34, -0.16, 0.44), v(0.17, 0.13, 0.17)), 0.26);
        d = join(d, limb(m, v(0.07, 0.165, 0.70), v(0.40, 0.18, 0.50), 0.05, 0.045), 0.13);
        d = carve(d, egg(m, v(0.235, 0.035, 0.80), v(0.17, 0.095, 0.17)), 0.12);
        d = join(d, m.distance(v(0.235, 0.02, 0.525)) - 0.15, 0.035);
        // The nose.
        d = join(d, limb(p, v(0.0, 0.13, 0.70), v(0.0, -0.20, 0.90), 0.045, 0.062), 0.10);
        d = join(d, egg(p, v(0.0, -0.215, 0.895), v(0.085, 0.07, 0.085)), 0.07);
        d = join(d, egg(m, v(0.095, -0.235, 0.79), v(0.058, 0.055, 0.08)), 0.06);
        d = carve(d, egg(m, v(0.045, -0.30, 0.86), v(0.028, 0.03, 0.045)), 0.03);
        // The mouth.
        d = join(d, egg(p, v(0.0, -0.49, 0.60), v(0.27, 0.17, 0.165)), 0.16);
        d = join(d, limb(m, v(0.045, -0.462, 0.775), v(0.215, -0.505, 0.635), 0.043, 0.016), 0.05);
        d = join(d, egg(p, v(0.0, -0.572, 0.725), v(0.155, 0.055, 0.075)), 0.05);
        d = carve(d, limb(m, v(0.0, -0.51, 0.835), v(0.235, -0.512, 0.655), 0.014, 0.012), 0.02);
        d = carve(d, egg(p, v(0.0, -0.38, 0.80), v(0.022, 0.06, 0.03)), 0.04);
        d = carve(d, egg(p, v(0.0, -0.685, 0.75), v(0.13, 0.035, 0.05)), 0.10);
        if self.disc {
            return join(d, egg(p, v(0.0, -0.05, -0.1), v(1.06, 1.06, 0.62)), 0.3);
        }
        let ear = carve(
            egg(m, v(0.675, -0.02, -0.06), v(0.055, 0.19, 0.12)),
            egg(m, v(0.735, 0.0, -0.03), v(0.045, 0.12, 0.07)),
            0.04,
        );
        d = join(d, ear, 0.05);
        d = join(d, limb(p, v(0.0, -0.62, -0.18), v(0.0, -1.75, -0.34), 0.33, 0.36), 0.18);
        d = join(d, limb(m, v(0.44, -0.60, -0.26), v(0.10, -1.56, 0.02), 0.05, 0.04), 0.22);
        join(d, egg(p, v(0.0, -2.05, -0.32), v(1.25, 0.44, 0.46)), 0.30)
    }

    /// Where a place on it is in the picture, y down.
    pub fn spot(&self, p: Vec3) -> Vec2 {
        let q = self.turn * p;
        vec2(q.x, -q.y)
    }

    /// How light it is at a place in the picture, from 0 to 1. `None` beside it.
    pub fn lit(&self, at: Vec2) -> Option<f32> {
        let back = self.turn.transpose();
        let (from, way, light) = (back * vec3(at.x, -at.y, 2.2), back * Vec3::NEG_Z, back * self.light);
        let mut t = 0.0;
        for _ in 0..40 {
            t += self.far(from + way * t).clamp(-0.05, 0.4) * 0.85;
            if t > 4.4 {
                return None;
            }
        }
        let p = from + way * t;
        if self.far(p) > 0.02 {
            return None;
        }
        let slope = |e: Vec3| self.far(p + e) - self.far(p - e);
        let out = vec3(slope(Vec3::X * 0.012), slope(Vec3::Y * 0.012), slope(Vec3::Z * 0.012)).normalize_or(Vec3::Z);
        let (mut open, mut q) = (1.0_f32, 0.05);
        while q < 1.2 {
            let d = self.far(p + out * 0.015 + light * q);
            open = open.min((9.0 * d / q).clamp(0.0, 1.0));
            q += d.abs().max(0.05);
        }
        // Less reaches into its hollows.
        let hollow = (self.far(p + out * 0.12) / 0.12).clamp(0.0, 1.0);
        let v = (out.dot(light).max(0.0) * open * 0.86 + 0.12) * (0.35 + 0.65 * hollow);
        Some(v.powf(0.75))
    }

    /// Where its lids and its lips meet, and its brows: each a line and how wide that is in the middle.
    pub fn features(&self) -> Vec<(Vec<Vec2>, f32)> {
        let line = |f: &dyn Fn(f32) -> Vec3| (0..=16).map(|i| self.spot(f(i as f32 / 16.0))).collect::<Vec<_>>();
        let mut out = vec![(
            line(&|t| {
                let x = 2.0 * t - 1.0;
                vec3(0.235 * x, -0.512 + 0.012 * x * x, 0.80 - 0.14 * x * x)
            }),
            0.028,
        )];
        for s in [-1.0, 1.0] {
            let lid = |t: f32| {
                let x = 2.0 * t - 1.0;
                vec3(s * (0.235 + 0.142 * x), -0.048 - 0.036 * (1.0 - x * x), 0.655 - 0.055 * x * x - 0.02 * x)
            };
            let brow =
                |t: f32| vec3(s * (0.09 + 0.36 * t), 0.19 + 0.075 * (2.6 * t).sin() - 0.03 * t, 0.735 - 0.25 * t * t);
            out.push((line(&lid), 0.032));
            out.push((line(&brow), 0.05));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_lit_from_the_side_it_turns_away_from() {
        let looks = Head::new(0.4, 0.0, 0.0, false);
        let nose = looks.spot(vec3(0.0, -0.2, 0.97));
        assert!(nose.x > 0.3, "it looks to the right: {nose}");
        let side = |s: f32| looks.lit(vec2(s * 0.45, -0.5)).expect("this is its forehead");
        assert!(side(-1.0) > side(1.0) + 0.2, "{} {}", side(-1.0), side(1.0));
        assert!(looks.lit(vec2(1.2, -0.5)).is_none(), "nothing is beside it");
        assert!(looks.lit(vec2(0.0, 1.2)).is_some() && Head::new(0.0, 0.0, 0.0, true).lit(vec2(0.0, 1.2)).is_none());
        for (line, wide) in looks.features() {
            assert!(wide > 0.0 && line.iter().all(|p| looks.lit(*p).is_some()), "its features are on it");
        }
    }
}
