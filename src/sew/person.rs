//! What the wearer looks like: a real head, hands and feet on the figure that the cloth lies on.
//!
//! The cloth only ever meets the figure of [`super::body`], so how a garment hangs does not depend on any of this.
//! The skin lies on it where the body is covered and nowhere comes out of it, so it never shows through the cloth.
//! `examples/people.rs` packs the shapes, which are MakeHuman's (CC0).

use super::body::{Body, Figure, Side};
use crate::mesh::Vertex;
use flate2::read::ZlibDecoder;
use glam::{Quat, Vec2, Vec3, Vec3Swizzles, vec2, vec3};
use rayon::prelude::*;
use std::{io::Read, sync::LazyLock};

struct Shape {
    /// Of the left side: shoulder, elbow, wrist, hip, knee and ankle.
    joints: [Vec3; 6],
    /// Where its fingers are.
    fingers: Vec3,
    eye: (Vec3, f32),
    at: Vec<Vec3>,
}

struct People {
    /// A man and a woman, cm, as tall as the mannequin its measurements are given for.
    shapes: [Shape; 2],
    faces: Vec<[u32; 4]>,
    /// What each point moves with: the trunk, the head, then for the left and the right side the upper arm, forearm,
    /// hand, thigh, shin and foot.
    parts: Vec<[(u8, f32); 3]>,
    /// Where each point is on a face halfway between the two, from between the eyes. The shader draws brows,
    /// lips and the plain clothes underneath by it.
    face: Vec<Vec3>,
}

/// How much of a step from `a` to `b` is done at `x`.
fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

static PEOPLE: LazyLock<People> = LazyLock::new(|| {
    let mut all = vec![];
    ZlibDecoder::new(&include_bytes!("../../assets/people.bin")[..]).read_to_end(&mut all).expect("it is packed whole");
    let mut rest = &all[..];
    let mut take = |n: usize| {
        let (now, later) = rest.split_at(n);
        rest = later;
        now
    };
    let count = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("four bytes")) as usize;
    let (n, corners) = (count(take(4)), count(take(4)));
    let mut shapes = [(); 2].map(|()| {
        let f: Vec<f32> = take(88).as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let row = |b: &[u8]| -> Vec<f32> {
            b.as_chunks().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 200.0).collect()
        };
        let [x, y, z] = [(); 3].map(|()| row(take(n * 2)));
        Shape {
            joints: std::array::from_fn(|i| Vec3::from_slice(&f[i * 3..])),
            fingers: Vec3::ZERO,
            eye: (Vec3::from_slice(&f[18..]), f[21]),
            at: (0..n).map(|i| vec3(x[i], y[i], z[i])).collect(),
        }
    });
    let faces = take(corners * 2).as_chunks::<8>().0;
    let faces = faces.iter().map(|b| [0, 2, 4, 6].map(|i| u32::from(u16::from_le_bytes([b[i], b[i + 1]])))).collect();
    let parts = take(n * 6).as_chunks::<6>().0;
    let parts: Vec<_> = parts.iter().map(|b| [0, 2, 4].map(|i| (b[i], f32::from(b[i + 1]) / 255.0))).collect();
    for s in &mut shapes {
        let far = |(p, w): (&Vec3, &[(u8, f32); 3])| (w[0].0 == 4 && p.distance(s.joints[2]) > 10.0).then_some(*p);
        let far: Vec<Vec3> = s.at.iter().zip(&parts).filter_map(far).collect();
        s.fingers = far.iter().sum::<Vec3>() / far.len() as f32;
    }
    let mean = |f: &dyn Fn(&Shape) -> Vec3| (f(&shapes[0]) + f(&shapes[1])) / 2.0;
    let face = (0..n).map(|i| mean(&|s| s.at[i] - s.eye.0.with_x(0.0))).collect();
    People { shapes, faces, parts, face }
});

/// The middle of the head, for hair to grow away from.
const HEAD: Vec3 = vec3(0.0, 20.0, 2.0);

/// How much hair grows at a place on the face, 0 to 1.
fn hair(p: Vec3) -> f32 {
    // The hairline is high in front, comes down before the ears, goes round them and ends at the nape.
    let line = if p.z > -7.0 {
        6.5 - 0.03 * p.x * p.x - 5.4 * ease(-1.0, -5.5, p.z)
    } else {
        -0.5 - 7.5 * ease(-9.5, -12.0, p.z)
    };
    let ear = vec2((p.z + 8.6) / 2.4, (p.y + 1.6) / 3.8).length();
    let ear = if p.x.abs() > 6.0 { ease(0.95, 1.2, ear) } else { 1.0 };
    ease(-0.5, 1.3, p.y - line) * ear
}

/// How a part of the shape gets to where the figure has it.
struct Way {
    from: Vec3,
    to: Vec3,
    turn: Quat,
    /// The way it goes, how much longer it gets that way and how much thicker.
    along: Vec3,
    long: f32,
    thick: f32,
}

impl Way {
    fn go(&self, p: Vec3) -> Vec3 {
        let p = p - self.from;
        let down = self.along * p.dot(self.along);
        self.to + self.turn * (down * self.long + (p - down) * self.thick)
    }
}

/// The trunk and the head, then six for each side, in the order of [`People::parts`].
fn ways(shape: &[Vec3; 6], fingers: Vec3, figure: &Figure) -> Vec<Way> {
    let still = |z: f32| Way {
        from: Vec3::ZERO,
        to: vec3(0.0, 0.0, z),
        turn: Quat::IDENTITY,
        along: Vec3::Y,
        long: 1.0,
        thick: 1.0,
    };
    let mut out = vec![still(-1.5), still(-3.0)];
    for side in &figure.sides {
        let [shoulder, elbow, wrist, hip, knee, ankle] = *shape;
        for ([a, b, c], j, thick) in
            [([shoulder, elbow, wrist], 0, figure.thick), ([hip, knee, ankle], 3, figure.thigh)]
        {
            let [to, mid, end] = [0, 1, 2].map(|k| side.joints[j + k]);
            let (upper, lower) = (b - a, c - b);
            let first = Quat::from_rotation_arc(upper.normalize(), (mid - to).normalize());
            // The elbow and the knee are hinges, so what hangs from them does not twist.
            let then = Quat::from_rotation_arc(first * lower.normalize(), (end - mid).normalize()) * first;
            let way = |from: Vec3, to: Vec3, turn: Quat, v: Vec3, len: f32, thick: f32| Way {
                from,
                to,
                turn,
                along: v.normalize(),
                long: len / v.length(),
                thick,
            };
            out.push(way(a, to, first, upper, to.distance(mid), thick));
            out.push(way(b, mid, then, lower, mid.distance(end), 0.5 + 0.5 * thick));
            let last = if j == 0 {
                Quat::from_rotation_arc((then * (fingers - c)).normalize(), (side.palm[1] - end).normalize()) * then
            } else {
                then
            };
            out.push(way(c, end, last, lower, lower.length(), 1.0));
        }
    }
    out
}

/// The wearer's skin. The shader paints it by where a point is on the face and how much hair it has.
pub fn skin(body: &Body) -> (Vec<Vertex>, Vec<u32>) {
    let (all, figure) = (&*PEOPLE, body.figure());
    let [man, woman] = &all.shapes;
    let t = (body.bust / 4.0).clamp(0.0, 1.0);
    let joints = std::array::from_fn(|i| man.joints[i].lerp(woman.joints[i], t));
    let ways = ways(&joints, man.fingers.lerp(woman.fingers, t), &figure);
    // The figure's legs begin farther down than people's do, so its trunk is longer.
    let longer = (Body::HIP + 10.0) / (joints[3].y + 10.0);
    let s = figure.s;
    let spots: Vec<Vec3> = (0..all.face.len())
        .into_par_iter()
        .map(|i| {
            let (mut rest, face) = (man.at[i].lerp(woman.at[i], t), all.face[i]);
            // Corners of the mouth turned up a little: at rest it looks cross.
            let corner = vec3((face.x.abs() - 2.9) / 1.3, (face.y + 7.4) / 1.1, (face.z - 1.5) / 3.0);
            rest.y += 0.32 * (-corner.length_squared()).exp();
            // The figure's shoulders are flat. A slope left as it is would pile up against the neck.
            rest.y -= 4.0 * ease(5.0, 8.0, rest.x.abs()) * ease(10.0, 4.0, rest.y) * ease(-14.0, -4.0, rest.y);
            let mut p = Vec3::ZERO;
            let mut on = 0.0; // how far it is drawn to the figure, rather than only kept inside
            let mut free = 0.0; // and how far it is left alone
            for (part, w) in all.parts[i] {
                let (n, k) = (usize::from(part.saturating_sub(2)) / 6, part.saturating_sub(2) % 6);
                let way = &ways[usize::from(part)];
                let rest =
                    if part == 0 && rest.y < -10.0 { rest.with_y((rest.y + 10.0) * longer - 10.0) } else { rest };
                p += w * if part < 2 { way.go(rest) } else { Side::mirror(n, way.go(Side::mirror(n, rest))) };
                match (part, k) {
                    (0, _) => on += w * ease(14.0, 7.0, rest.y),
                    (1, _) => {
                        on += w * ease(14.0, 7.0, rest.y);
                        let chin = ease(-4.0, 0.0, face.z) * ease(-13.0, -11.0, face.y);
                        free += w * ease(-9.0, -4.0, face.y).max(chin);
                    }
                    (_, 3 | 4) => on += w * ease(-118.0, -84.0, rest.y),
                    (_, 2 | 5) => free += w,
                    _ => {}
                }
            }
            let hair = if all.parts[i][0].0 == 1 { hair(face) } else { 0.0 };
            p = p * s + (rest - HEAD).normalize_or_zero() * hair * 0.5;
            for _ in 0..3 {
                let Some((d, out)) = figure.sample(p, 60.0) else { break };
                let inside = d.min(-0.15);
                let mut by = (inside + (-0.15 - inside) * on - d) * (1.0 - free * (1.0 - hair));
                if p.y > 3.0 * s && hair == 0.0 {
                    by = by.min((5.8 * s - p.xz().length()).max(0.0)); // the figure's head is wide where a jaw is
                }
                p += out * by;
            }
            p
        })
        .collect();

    let mut normals = vec![Vec3::ZERO; spots.len()];
    let mut indices = Vec::with_capacity(all.faces.len() * 6);
    for f in &all.faces {
        let [a, b, c, d] = f.map(|i| spots[i as usize]);
        let way = (c - a).cross(d - b);
        f.iter().for_each(|i| normals[*i as usize] += way);
        indices.extend([f[0], f[1], f[2], f[0], f[2], f[3]]);
    }
    let mut vertices: Vec<Vertex> = (0..spots.len())
        .map(|i| {
            let (face, hair) = (all.face[i], if all.parts[i][0].0 == 1 { hair(all.face[i]) } else { 0.0 });
            Vertex {
                pos: spots[i],
                normal: normals[i].normalize_or(Vec3::Y),
                uv: face.truncate(),
                ao: vec2(1.0, hair),
                edge: vec2(face.z, 0.0),
            }
        })
        .collect();
    eyes(
        &mut vertices,
        &mut indices,
        (man.eye.0.lerp(woman.eye.0, t), man.eye.1 + (woman.eye.1 - man.eye.1) * t),
        |p| ways[1].go(p) * s,
    );
    (vertices, indices)
}

/// Hands and feet are wider than the figure's, which is all the cloth knows of, and flat faces reach across its hollows.
/// What would come through the cloth goes back under it. `hit` says how many times as far as asked the cloth is, seen
/// from a point in a direction. `all` is for a picture; otherwise only hands and feet are looked after, which is quick.
pub fn tuck(skin: &mut [Vertex], figure: &Figure, all: bool, hit: impl Fn(Vec3, Vec3) -> Option<f32> + Sync) {
    skin.par_iter_mut().zip(&PEOPLE.parts).for_each(|(v, parts)| {
        let part = usize::from(parts[0].0);
        let (n, k) = (usize::from(part >= 8), part.saturating_sub(2) % 6);
        let side = &figure.sides[n];
        let (a, b) = match k {
            2 if part > 1 => (side.joints[2], side.palm[1]),
            5 => (side.joints[5], side.foot[1]),
            _ if !all || (part == 1 && v.pos.y > 12.0 * figure.s) => return,
            _ => {
                if hit(v.pos - v.normal * 1.5, v.normal * 4.5).is_some_and(|far| far < 1.0) {
                    v.pos -= v.normal * 1.2;
                }
                return;
            }
        };
        let (a, b, q) = (Side::mirror(n, a), Side::mirror(n, b), v.pos / figure.s);
        let from = (a + (b - a) * ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 2.0)) * figure.s;
        let way = v.pos - from;
        if let Some(far) = hit(from, way).filter(|far| *far < 1.0) {
            v.pos = from + way * (far - 0.7 / way.length()).max(0.0);
        }
    });
}

/// Two balls that look ahead. The shader knows them by the last number, which no skin has.
fn eyes(v: &mut Vec<Vertex>, on: &mut Vec<u32>, (mid, r): (Vec3, f32), put: impl Fn(Vec3) -> Vec3) {
    const N: u32 = 20;
    for side in [1.0, -1.0] {
        let first = v.len() as u32;
        for (i, j) in (0..=N / 2).flat_map(|i| (0..=N).map(move |j| (i, j))) {
            let (a, b) = (i as f32 / N as f32 * std::f32::consts::PI, j as f32 / N as f32 * std::f32::consts::TAU);
            let out = vec3(a.sin() * b.cos(), a.sin() * b.sin(), a.cos());
            let pos = put(mid * vec3(side, 1.0, 1.0) + out * r);
            v.push(Vertex { pos, normal: out, uv: out.truncate(), ao: Vec2::X, edge: vec2(out.z, 50.0) });
            if i > 0 && j > 0 {
                let c = first + i * (N + 1) + j;
                on.extend([c, c - N - 1, c - N - 2, c, c - N - 2, c - 1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::body::{PEOPLE as WHO, POSES};
    use super::*;

    #[test]
    fn only_hands_feet_and_the_face_come_out_of_the_figure() {
        for ((who, body), (pose, held)) in WHO.iter().flat_map(|w| POSES.iter().map(move |p| (w, p))) {
            let body = Body { pose: *held, ..*body };
            if !body.is_grown() {
                continue;
            }
            let ((skin, on), figure) = (skin(&body), body.figure());
            assert!(on.iter().all(|i| (*i as usize) < skin.len()));
            for (v, parts) in skin.iter().zip(&PEOPLE.parts) {
                assert!(v.pos.is_finite() && (v.normal.length() - 1.0).abs() < 1e-3, "{who}, {pose}: {v:?}");
                // What a point moves with, and whether that is a hand, a foot or the head.
                let bare = |(part, w): &(u8, f32)| *w > 0.0 && (*part == 1 || (*part > 1 && (part - 2) % 3 == 2));
                if !parts.iter().any(bare)
                    && let Some((out, _)) = figure.sample(v.pos, 60.0)
                {
                    assert!(out < 0.25, "{who}, {pose}: {out:.2} cm out at {}", v.pos);
                }
            }
        }
    }

    #[test]
    fn skin_goes_under_the_cloth_around_it() {
        let body = Body::default();
        let (mut skin, figure) = (skin(&body).0, body.figure());
        let hands = |skin: &[Vertex]| -> f32 {
            let wrist = figure.sides[0].joints[2] * figure.s;
            let hand = skin.iter().zip(&PEOPLE.parts).filter(|(_, p)| p[0] == (4, 1.0));
            let axis = (figure.sides[0].palm[1] - figure.sides[0].joints[2]).normalize();
            hand.map(|(v, _)| (v.pos - wrist).reject_from(axis).length()).fold(0.0, f32::max)
        };
        assert!(hands(&skin) > 4.0, "a hand is wider than that");
        // Cloth 3 cm away from the middle of everything.
        tuck(&mut skin, &figure, true, |_, way| Some(3.0 / way.length()));
        assert!(hands(&skin) < 3.0, "{}", hands(&skin));
    }
}
