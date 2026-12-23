//! Where pieces start on the body. Each wraps round a part of it; the cloth does the rest.

use super::body::{Body, CROTCH, Form, WAIST};
use glam::{Vec2, Vec3, vec2, vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI};

/// A part of the body, seen from the wearer: their left is on your right when they face you.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spot {
    /// Beside the body, until someone says where it goes.
    #[default]
    Aside,
    Front,
    Back,
    LeftArm,
    RightArm,
    Neck,
    LeftHead,
    RightHead,
    Waist,
    SkirtFront,
    SkirtBack,
    LeftLegFront,
    LeftLegBack,
    RightLegFront,
    RightLegBack,
    LeftLeg,
    RightLeg,
    HandleFront,
    HandleBack,
}

impl Spot {
    pub const ALL: [(Self, &str); 19] = [
        (Spot::Aside, "Beside the body"),
        (Spot::Front, "Front"),
        (Spot::Back, "Back"),
        (Spot::LeftArm, "Left arm"),
        (Spot::RightArm, "Right arm"),
        (Spot::Neck, "Round the neck"),
        (Spot::LeftHead, "Head, left half"),
        (Spot::RightHead, "Head, right half"),
        (Spot::Waist, "Round the waist"),
        (Spot::SkirtFront, "Below the waist, front"),
        (Spot::SkirtBack, "Below the waist, back"),
        (Spot::LeftLegFront, "Left leg, front"),
        (Spot::LeftLegBack, "Left leg, back"),
        (Spot::RightLegFront, "Right leg, front"),
        (Spot::RightLegBack, "Right leg, back"),
        (Spot::LeftLeg, "Round the left leg"),
        (Spot::RightLeg, "Round the right leg"),
        (Spot::HandleFront, "Handle, front"),
        (Spot::HandleBack, "Handle, back"),
    ];

    /// The same place on the other side.
    pub fn across(self) -> Self {
        use Spot::*;
        match self {
            LeftArm => RightArm,
            RightArm => LeftArm,
            LeftHead => RightHead,
            RightHead => LeftHead,
            LeftLegFront => RightLegFront,
            RightLegFront => LeftLegFront,
            LeftLegBack => RightLegBack,
            RightLegBack => LeftLegBack,
            LeftLeg => RightLeg,
            RightLeg => LeftLeg,
            other => other,
        }
    }

    /// The turn that shows it best, radians.
    pub fn yaw(self) -> f32 {
        use Spot::*;
        match self {
            Back | SkirtBack | LeftLegBack | RightLegBack | HandleBack => PI,
            LeftArm | LeftHead | LeftLeg => -1.25,
            RightArm | RightHead | RightLeg => 1.25,
            _ => 0.0,
        }
    }
}

/// A piece's left and right edge at every height.
struct Slices {
    lo: Vec2,
    hi: Vec2,
    rows: Vec<(f32, f32)>,
}

impl Slices {
    const ROWS: usize = 96;

    fn new(outline: &[Vec2]) -> Self {
        let (lo, hi) = outline.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), &p| (a.min(p), b.max(p)));
        let mut rows = vec![(f32::MAX, f32::MIN); Self::ROWS + 1];
        for (n, row) in rows.iter_mut().enumerate() {
            let y = lo.y + (hi.y - lo.y) * (n as f32 / Self::ROWS as f32).clamp(0.002, 0.998);
            for i in 0..outline.len() {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                if (a.y > y) != (b.y > y) {
                    let x = a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
                    *row = (row.0.min(x), row.1.max(x));
                }
            }
            if row.0 > row.1 {
                *row = (lo.x, hi.x);
            }
        }
        Self { lo, hi, rows }
    }

    fn at(&self, y: f32) -> (f32, f32) {
        let t = ((y - self.lo.y) / (self.hi.y - self.lo.y).max(1e-3) * Self::ROWS as f32).clamp(0.0, Self::ROWS as f32);
        let (i, k) = (t as usize, t.fract());
        let (a, b) = (self.rows[i], self.rows[(i + 1).min(Self::ROWS)]);
        (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    }
}

/// How a piece is put on: where, moved across and up by how many cm, and how far off the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Put {
    pub spot: Spot,
    pub slide: Vec2,
    pub out: f32,
    /// The heights between which it is sewn to itself, which makes a tube of it.
    pub tube: Option<(f32, f32)>,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Put {
    /// Where each point of a piece with this outline starts.
    pub fn on(self, body: Body, outline: &[Vec2]) -> Box<dyn Fn(Vec2) -> Vec3 + Send + Sync> {
        let s = Slices::new(outline);
        Box::new(move |p| self.point(&body, &s, p))
    }

    fn point(&self, body: &Body, s: &Slices, p: Vec2) -> Vec3 {
        use Spot::*;
        let (Vec2 { x: across, y: up }, out) = (self.slide, self.out);
        let mid = (s.lo + s.hi) / 2.0;
        let half = (s.hi.x - s.lo.x) / 2.0;
        let tall = body.scale();
        let back = matches!(self.spot, Back | SkirtBack | HandleBack);
        let sign = if back { -1.0 } else { 1.0 };
        // Measured from the top of the piece, as clothes hang.
        let y = p.y - s.hi.y + up;
        // Across the piece, for tubes: -1 to 1 from one end of its own seam to the other.
        let round = |least: f32| {
            let (lo, hi) = self.tube.map_or((s.lo.x, s.hi.x), |(a, b)| s.at(p.y.clamp(a, b)));
            let whole = (hi - lo).max(1.0);
            let r = if self.tube.is_some() { (whole / (2.0 * PI)).max(least) } else { least + 1.5 };
            let turn = if self.tube.is_some() {
                (p.x - (lo + hi) / 2.0 + across) / whole * 2.0 * PI
            } else {
                (p.x - mid.x + across) / r
            };
            (turn, r + out)
        };
        match self.spot {
            Aside => vec3(p.x - mid.x + across, p.y - mid.y - 30.0 * tall + up, 34.0 * tall + out),
            Front | Back if body.form == Form::Contents => {
                let h = (s.hi.y - s.lo.y).max(1.0);
                let (u, v) = ((p.x - mid.x) / half, (p.y - s.lo.y) / h);
                let belly = (1.0 - u * u).max(0.0) * (v * (1.0 - v) * 4.0 + 0.25);
                vec3((p.x - mid.x) * sign + across, y, sign * (4.5 * belly + out))
            }
            Front | Back => {
                let x = (p.x - mid.x) * sign + across;
                let (wide, deep) = body.trunk(-15.0 * tall).into();
                let wide = (half + across.abs()).max(wide + 1.0) * 1.03;
                let deep = (deep * 1.23).max(wide * 0.5) + out;
                let bow = (1.0 - (x / wide).powi(2)).max(0.0).sqrt();
                // The cloth comes together on top of the shoulders.
                let dome = 22.0 * tall;
                let rise = if y > -dome { (1.0 - ((y + dome) / dome).powi(2)).max(0.0).sqrt() } else { 1.0 };
                vec3(x, y, sign * deep * bow * rise)
            }
            SkirtFront | SkirtBack => {
                let (x, y) = ((p.x - mid.x) * sign + across, y + WAIST * tall);
                let (wide, deep) = (body.trunk(y.max(CROTCH * tall)) + 1.5).into();
                let wide = (half + across.abs()).max(wide) * 1.03;
                vec3(
                    x,
                    y,
                    sign * (deep * 1.15).max(wide * 0.5) * (1.0 - (x / wide).powi(2)).max(0.0).sqrt() + sign * out,
                )
            }
            Neck => {
                let (turn, r) = round(7.5 * tall);
                let front = turn.cos().max(0.0);
                vec3(turn.sin() * r * 1.25, y + (s.hi.y - s.lo.y) - tall - front * r, turn.cos() * r)
            }
            Waist => {
                let y = y + WAIST * tall;
                // A band that is open somewhere goes round the body as far as it reaches.
                let trunk = body.trunk(y.max(CROTCH * tall));
                let (turn, r) = round(if self.tube.is_some() { 0.0 } else { (trunk.x + trunk.y) / 2.0 });
                let least = body.trunk(y.max(CROTCH * tall)) + 1.0;
                let at = vec2(r * 1.25, r * 0.8).max(least + out);
                vec3(turn.sin() * at.x, y, turn.cos() * at.y)
            }
            LeftArm | RightArm | LeftLeg | RightLeg => {
                let side = if matches!(self.spot, LeftArm | LeftLeg) { 1.0 } else { -1.0 };
                let (origin, way, thick) = body.limb(matches!(self.spot, LeftLeg | RightLeg), -y);
                let front = (Vec3::Z - way * way.z).normalize();
                let away = front.cross(way);
                // Seen from outside, a left sleeve has its back on the right; a right one is its mirror image.
                let (turn, r) = round(thick);
                let turn = turn * side;
                let q = origin + away * turn.cos() * r - front * turn.sin() * r;
                vec3(q.x * side, q.y, q.z)
            }
            LeftHead | RightHead => {
                let side = if self.spot == LeftHead { 1.0 } else { -1.0 };
                // The face is toward -x for the wearer's left half.
                let (x, h) = ((p.x - mid.x) * side, (s.hi.y - s.lo.y).max(1.0));
                let v = ((p.y - s.lo.y) / h).clamp(0.0, 1.0);
                let bulge = 1.0 - ((x + half * 0.2) / (half * 2.0) * 1.6).powi(2).min(1.0);
                let width = (11.0 * tall + out) * bulge.max(0.0).sqrt() * (1.0 - v.powi(4)).max(0.0).sqrt();
                let chin = 5.0 * (-x / half).clamp(0.0, 1.0) * (1.0 - v);
                vec3(side * width, p.y - s.lo.y - 3.0 - chin + up, 1.0 - x * 0.95 + across)
            }
            LeftLegFront | LeftLegBack | RightLegFront | RightLegBack => {
                let side = if matches!(self.spot, LeftLegFront | LeftLegBack) { 1.0 } else { -1.0 };
                let face = if matches!(self.spot, LeftLegFront | RightLegFront) { 1.0 } else { -1.0 };
                let y = y + WAIST * tall;
                let (lo, hi) = s.at(p.y);
                let t = ((p.x - lo) / (hi - lo).max(0.5)).clamp(0.0, 1.0);
                // 0 in the middle of the body or on the inside of the leg, 1 at the side.
                let t = if side * face > 0.0 { t } else { 1.0 - t };
                let trunk = body.trunk(y.max(CROTCH * tall)) + 1.5 + out;
                let (sin, cos) = (t * FRAC_PI_2).sin_cos();
                let above = vec2(trunk.x * sin, trunk.y * cos);
                let hip = body.limb(true, 0.0).0.y;
                let (c, _, thick) = body.limb(true, (hip - y).max(0.0));
                let r = ((hi - lo) / PI).max(thick + 0.7) + out;
                let (sin, cos) = (t * PI).sin_cos();
                let below = vec2((c.x - r * cos).max(0.4), c.z * face + r * sin);
                let at = above.lerp(below, ease((CROTCH * tall + 8.0 - y) / 12.0));
                vec3(side * at.x, y, face * at.y)
            }
            HandleFront | HandleBack => {
                // Up one side, a quarter turn over the peg, a quarter turn back, down the other side.
                let long = (s.hi.y - s.lo.y).max(1.0);
                let a = PI * (p.y - s.lo.y) / long;
                let wide = vec3(a.cos() * sign, 0.0, a.sin() * sign) * (p.x - mid.x);
                // A squared-off arch, as if over a hand rather than a nail.
                let (c, h) = (a.cos(), a.sin().max(0.0));
                let x = -c.signum() * c.abs().powf(0.6) * 8.5 + across;
                vec3(x * sign, h.powf(0.45) * long * 0.384 + up, sign * (0.4 + 1.4 * h + out)) + wide
            }
        }
    }
}
