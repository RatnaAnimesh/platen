//! Who wears it: a mannequin as a distance field, in the garment's frame (y = 0 at the top of the shoulder).

use crate::mesh::{EDGE_MAX, Vertex};
use glam::{IVec3, Quat, Vec2, Vec3, Vec4, vec2, vec3};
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

/// How it is held, degrees away from standing with the arms a little out. Where there are two, the left side comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pose {
    /// Upper arms farther from the body, and forward.
    pub spread: [f32; 2],
    pub reach: [f32; 2],
    /// Elbows bent, forward or, turned by this much, inward.
    pub elbow: [f32; 2],
    pub turn: [f32; 2],
    /// Thighs forward, knees bent, and both legs outward.
    pub step: [f32; 2],
    pub knee: [f32; 2],
    pub apart: f32,
}

impl Pose {
    const REST: Self = Self {
        spread: [0.0; 2],
        reach: [0.0; 2],
        elbow: [0.0; 2],
        turn: [0.0; 2],
        step: [0.0; 2],
        knee: [0.0; 2],
        apart: 0.0,
    };

    /// As somebody stands who is having a picture taken.
    pub const EASE: Self = Self {
        spread: [-15.0, -13.0],
        reach: [-9.0, -5.0],
        elbow: [30.0, 26.0],
        turn: [12.0; 2],
        step: [7.0, -3.0],
        knee: [3.0, 4.0],
        ..Self::REST
    };

    fn both(self, o: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        let two = |a: [f32; 2], b: [f32; 2]| [f(a[0], b[0]), f(a[1], b[1])];
        Self {
            spread: two(self.spread, o.spread),
            reach: two(self.reach, o.reach),
            elbow: two(self.elbow, o.elbow),
            turn: two(self.turn, o.turn),
            step: two(self.step, o.step),
            knee: two(self.knee, o.knee),
            apart: f(self.apart, o.apart),
        }
    }

    /// Seconds two steps take.
    pub const ROUND: f32 = 1.15;

    /// Walking on the spot, `t` seconds in.
    pub fn walk(t: f32) -> Self {
        // It starts from standing, and a step takes a bit over half a second.
        let (go, a) = ((t / 0.8).min(1.0), t * std::f32::consts::TAU / Self::ROUND);
        let leg = |a: f32| (24.0 * a.sin(), 6.0 + 42.0 * a.cos().max(0.0).powf(1.5));
        let ((l, lk), (r, rk)) = (leg(a), leg(a + std::f32::consts::PI));
        let to = Self {
            spread: [-17.0; 2],
            reach: [-l * 0.9, -r * 0.9],
            elbow: [18.0 - l * 0.4, 18.0 - r * 0.4],
            step: [l, r],
            knee: [lk, rk],
            ..Self::REST
        };
        Self::REST.both(to, |a, b| a + (b - a) * go)
    }
}

/// Ways to stand that show what a garment does. Every number can be changed.
pub const POSES: &[(&str, Pose)] = &[
    ("Standing", Pose::REST),
    ("Arms out", Pose { spread: [48.0; 2], ..Pose::REST }),
    ("Arms forward", Pose { spread: [-22.0; 2], reach: [78.0; 2], ..Pose::REST }),
    ("Arms up", Pose { spread: [112.0; 2], ..Pose::REST }),
    ("Hands on hips", Pose { spread: [14.0; 2], reach: [-14.0; 2], elbow: [88.0; 2], turn: [78.0; 2], ..Pose::REST }),
    (
        "Mid-step",
        Pose {
            spread: [-17.0; 2],
            reach: [-22.0, 22.0],
            elbow: [10.0, 28.0],
            step: [26.0, -20.0],
            knee: [4.0, 22.0],
            ..Pose::REST
        },
    ),
    (
        "Sitting",
        Pose {
            spread: [-14.0; 2],
            reach: [22.0; 2],
            elbow: [48.0; 2],
            step: [84.0; 2],
            knee: [84.0; 2],
            apart: 6.0,
            ..Pose::REST
        },
    ),
];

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
    #[serde(default)]
    pub pose: Pose,
}

fn relaxed() -> f32 {
    35.5
}

/// What the rows below come to, round the body. Everyone else is scaled from here.
const BASE: Body = Body {
    form: Form::Person,
    height: 178.0,
    chest: 99.0,
    waist: 88.0,
    hips: 100.0,
    bust: 0.0,
    arms: 35.5,
    pose: Pose::REST,
};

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
    /// How high the legs turn.
    pub(super) const HIP: f32 = LEG[0].y;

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

    /// The same body as it stands when it is dressed.
    pub fn rest(&self) -> Self {
        Self { pose: Pose::REST, ..*self }
    }

    /// On the way to being another one, 0 to 1.
    pub fn toward(&self, to: &Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            form: to.form,
            height: mix(self.height, to.height),
            chest: mix(self.chest, to.chest),
            waist: mix(self.waist, to.waist),
            hips: mix(self.hips, to.hips),
            bust: mix(self.bust, to.bust),
            arms: mix(self.arms, to.arms),
            pose: self.pose.both(to.pose, mix),
        }
    }

    /// About how long it takes to get from here to there without tearing the cloth, seconds.
    pub fn away(&self, to: &Self) -> f32 {
        let mut most = (self.arms - to.arms).abs();
        let p = self.pose.both(to.pose, |a, b| (a - b).abs());
        for v in [p.spread, p.reach, p.elbow, p.turn, p.step, p.knee].into_iter().flatten().chain([p.apart]) {
            most = most.max(v);
        }
        let size = [(self.height, to.height), (self.chest, to.chest), (self.waist, to.waist), (self.hips, to.hips)];
        let grown = size.iter().map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        (most / 85.0).max(grown / 30.0)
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
        let x = self.girth(HIPS);
        let sides = [0, 1].map(|n| {
            let p = &self.pose;
            let held = Body { arms: self.arms + p.spread[n], ..*self };
            let (joint, [upper, fore]) = held.arm();
            let (joint, swing) = (joint / s, Quat::from_rotation_x(-p.reach[n].to_radians()));
            // The elbow is a hinge, which turns with the upper arm.
            let hinge =
                Quat::from_axis_angle(upper, p.turn[n].to_radians()) * upper.cross(Vec3::Z).normalize_or(Vec3::NEG_X);
            let bend = Quat::from_axis_angle(hinge, p.elbow[n].to_radians());
            let (upper, fore) = (swing * upper, swing * bend * fore);
            let elbow = joint + upper * UPPER_ARM;
            let [hip, knee, ankle] = LEG.map(|p| vec3(p.x * x, p.y, p.z));
            let thigh = Quat::from_rotation_z(p.apart.to_radians()) * Quat::from_rotation_x(-p.step[n].to_radians());
            let shin = thigh * Quat::from_rotation_x(p.knee[n].to_radians());
            let new_knee = hip + thigh * (knee - hip);
            let new_ankle = new_knee + shin * (ankle - knee);
            let foot = [vec3(0.0, -4.2, -0.4), vec3(1.8, -5.4, 15.6)].map(|f| new_ankle + shin * f);
            let hand = elbow + fore * 26.0;
            Side {
                joints: [joint, elbow, hand, hip, new_knee, new_ankle],
                palm: [hand + fore * 3.0, hand + fore * 13.0],
                foot,
            }
        });
        let posed = self.pose != Pose::REST;
        Figure { body: *self, s, sides, posed, thigh: x, thick: 0.5 + 0.5 * self.girth(CHEST) }
    }

    /// The ground it stands on.
    pub fn floor(&self) -> f32 {
        if self.form == Form::Person { FLOOR * self.scale() } else { f32::MIN }
    }
}

pub struct Figure {
    body: Body,
    pub(super) s: f32,
    /// Left, and right as its mirror image.
    pub(super) sides: [Side; 2],
    posed: bool,
    /// How much thicker than the mannequin's the legs and the arms are.
    pub(super) thigh: f32,
    pub(super) thick: f32,
}

pub(super) struct Side {
    /// Shoulder, elbow, wrist, hip, knee and ankle.
    pub(super) joints: [Vec3; 6],
    pub(super) palm: [Vec3; 2],
    pub(super) foot: [Vec3; 2],
}

impl Side {
    pub(super) fn mirror(n: usize, p: Vec3) -> Vec3 {
        if n == 0 { p } else { vec3(-p.x, p.y, p.z) }
    }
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
            let leg = |n: usize| {
                let (q, l) = (Side::mirror(n, p), &self.sides[n]);
                let [.., hip, knee, ankle] = l.joints;
                let leg = capsule(q, hip, knee, 9.3 * self.thigh, 5.9).min(capsule(q, knee, ankle, 5.9, 3.9));
                smooth_min(leg, capsule(q, l.foot[0], l.foot[1], 3.8, 2.6), 2.0)
            };
            out = smooth_min(out, leg(0).min(leg(1)), 4.0);
        }
        for (n, l) in self.sides.iter().enumerate() {
            let q = Side::mirror(n, p);
            if q.x > if self.posed { -14.0 } else { 8.0 } {
                let ([joint, elbow, wrist, ..], t) = (l.joints, self.thick);
                let arm = capsule(q, joint, elbow, 6.2 * t, 4.6 * t).min(capsule(q, elbow, wrist, 4.6 * t, 3.2));
                out = smooth_min(out, smooth_min(arm, capsule(q, l.palm[0], l.palm[1], 3.4, 2.4), 1.5), 3.5);
            }
        }
        if p.y > -4.0 {
            out = out.min(capsule(p, vec3(0.0, 0.0, -1.0), vec3(0.0, 12.0, 0.5), 6.0, 5.8));
            out = smooth_min(out, ellipsoid(p - vec3(0.0, 17.2, 1.2), vec3(9.2, 12.8, 11.2)), 3.0);
        }
        out * self.s
    }

    /// Where a point on the skin goes when the body moves on to another figure.
    pub fn carry(&self, to: &Self, p: Vec3) -> Vec3 {
        if self.body.form == Form::Contents {
            return p;
        }
        let q = p / self.s;
        let mut best = (3.0, q); // farther from every limb than that it is on the trunk, which stays
        for n in [0, 1] {
            let (m, was, now) = (Side::mirror(n, q), &self.sides[n].joints, &to.sides[n].joints);
            for (k, r) in [(0, 5.4), (1, 3.9), (3, 7.6), (4, 4.9)] {
                let off = capsule(m, was[k], was[k + 1], r, r);
                if off < best.0 {
                    let way = |j: &[Vec3; 6]| (j[k + 1] - j[k]).normalize_or(Vec3::NEG_Y);
                    let turned = Quat::from_rotation_arc(way(was), way(now)) * (m - was[k]);
                    best = (off, Side::mirror(n, now[k] + turned));
                }
            }
        }
        best.1 * to.s
    }

    /// Its hands and feet, and how far around their middles they reach.
    pub(super) fn ends(&self) -> [(Vec3, f32); 4] {
        let at = |n: usize, [a, b]: [Vec3; 2]| {
            (Side::mirror(n, (a + b) / 2.0) * self.s, (a.distance(b) / 2.0 + 9.0) * self.s)
        };
        let [l, r] = &self.sides;
        [at(0, l.palm), at(1, r.palm), at(0, l.foot), at(1, r.foot)]
    }

    /// How far it reaches to either side, down, up, back and forward.
    fn room(&self) -> (Vec3, Vec3) {
        let mut lo = vec3(-34.0, FLOOR - 2.0, -24.0);
        let mut hi = vec3(34.0, 37.0, 26.0);
        for (n, l) in self.sides.iter().enumerate() {
            for p in l.joints.iter().chain(&l.palm).chain(&l.foot) {
                let p = Side::mirror(n, *p);
                (lo, hi) = (lo.min(p - 9.0), hi.max(p + 9.0));
            }
        }
        (lo * self.s, hi * self.s)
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

/// A figure that keeps still, measured once on a grid: many times quicker to ask than the figure itself.
pub struct Still {
    lo: Vec3,
    n: IVec3,
    /// The outward direction and the distance at every corner.
    at: Vec<Vec4>,
}

impl Still {
    const CELL: f32 = 1.2;

    pub fn new(figure: &Figure) -> Self {
        let (lo, hi) = figure.room();
        let n = ((hi - lo) / Self::CELL).ceil().as_ivec3() + 1;
        let at = (0..n.x * n.y * n.z).into_par_iter().map(|i| {
            let c = IVec3::new(i % n.x, i / n.x % n.y, i / (n.x * n.y));
            let (d, out) = figure.sample(lo + c.as_vec3() * Self::CELL, f32::MAX).unwrap_or((f32::MAX, Vec3::ZERO));
            out.extend(d)
        });
        Self { lo, n, at: at.collect() }
    }

    /// As [`Figure::sample`]. Off the grid nothing is near.
    pub fn sample(&self, p: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let q = (p - self.lo) / Self::CELL;
        let c = q.floor().as_ivec3();
        if c.cmplt(IVec3::ZERO).any() || c.cmpge(self.n - 1).any() {
            return None;
        }
        let (t, i) = (q - c.as_vec3(), (c.x + self.n.x * (c.y + self.n.y * c.z)) as usize);
        if self.at[i].w > reach + 3.0 * Self::CELL {
            return None;
        }
        let (y, z) = (self.n.x as usize, (self.n.x * self.n.y) as usize);
        let row = |i: usize| self.at[i].lerp(self.at[i + 1], t.x);
        let sheet = |i: usize| row(i).lerp(row(i + y), t.y);
        let all = sheet(i).lerp(sheet(i + z), t.z);
        Some((all.w, all.truncate().normalize_or_zero()))
    }
}

impl Body {
    /// Nobody measured children for the shapes of [`super::person`].
    pub fn is_grown(&self) -> bool {
        self.height >= 150.0
    }

    /// Something to look at: somebody, or for a child a mannequin.
    pub fn skin(&self) -> (Vec<Vertex>, Vec<u32>) {
        if self.form != Form::Person {
            return (vec![], vec![]);
        }
        if self.is_grown() { super::person::skin(self) } else { self.mannequin() }
    }

    /// The surface of the field, by the cells it runs through.
    fn mannequin(&self) -> (Vec<Vertex>, Vec<u32>) {
        const CELL: f32 = 1.6;
        let figure = self.figure();
        let (lo, hi) = figure.room();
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

    #[test]
    fn a_body_measured_beforehand_is_the_same_body() {
        for (name, body) in [PEOPLE[2], PEOPLE[6]] {
            let figure = body.figure();
            let still = Still::new(&figure);
            let (mut near, mut worst) = (0, 0.0_f32);
            for i in 0..40_000 {
                let r = |k: usize| (i as f32 * [0.754_877_7, 0.569_840_3, 0.438_579][k]).fract();
                let p = vec3(r(0) * 130.0 - 65.0, r(1) * 170.0 - 145.0, r(2) * 44.0 - 22.0);
                // Halfway between the legs, which one is nearer is anybody's guess.
                let between = p.x.abs() < 2.0 && p.y < CROTCH + 5.0;
                let Some((d, out)) = figure.sample(p, 1.5).filter(|s| s.0.abs() < 1.5 && !between) else { continue };
                let (e, way) = still.sample(p, 1.5).unwrap_or_else(|| panic!("{name}: nothing at {p}"));
                near += 1;
                worst = worst.max((d - e).abs());
                assert!((d - e).abs() < 0.6 && out.dot(way) > 0.5, "{name} at {p}: {d} {out}, {e} {way}");
            }
            assert!(near > 1500, "{near}");
            assert!(worst < 0.6, "{worst}");
        }
    }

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
        let (v, i) = b.mannequin();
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
