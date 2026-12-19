//! Products that do not drape: built directly from curves, with the same centimetre UVs.

use crate::bake::finish_panel;
use glam::{Vec2, Vec3, vec2, vec3};
use platen::mesh::{EDGE_MAX, Material, Mesh, Vertex};
use std::f32::consts::{PI, TAU};

/// Add a grid of `(nu + 1) × (nv + 1)` points; normals follow the surface, facing u × v.
fn grid(m: &mut Mesh, nu: usize, nv: usize, f: impl Fn(f32, f32) -> (Vec3, Vec2, Vec2)) {
    let base = m.vertices.len() as u32;
    let e = 1e-3;
    for j in 0..=nv {
        for i in 0..=nu {
            let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
            let (pos, uv, edge) = f(u, v);
            let du = f((u + e).min(1.0), v).0 - f((u - e).max(0.0), v).0;
            let dv = f(u, (v + e).min(1.0)).0 - f(u, (v - e).max(0.0)).0;
            let normal = du.cross(dv).normalize_or(Vec3::Y);
            m.vertices.push(Vertex { pos, normal, uv, ao: Vec2::ONE, edge: edge.min(Vec2::splat(EDGE_MAX)) });
        }
    }
    let w = nu as u32 + 1;
    for j in 0..nv as u32 {
        for i in 0..nu as u32 {
            let a = base + j * w + i;
            m.indices.extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
        }
    }
}

const FAR: Vec2 = Vec2::splat(EDGE_MAX);

/// An 11 oz mug. The wrap's centre (u = 0) is opposite the handle, as print templates have it.
pub fn mug() -> Mesh {
    let (r, h) = (4.1_f32, 9.6_f32);
    let mut m = Mesh::default();
    // Around from -x through the front (+z) to the handle at +x: rightwards as seen from outside.
    let around = |u: f32, rad: f32, y: f32| {
        let a = (u - 0.5) * TAU;
        vec3(-a.cos() * rad, y, a.sin() * rad)
    };
    let (bottom, top) = (0.55, h - 0.25);
    grid(&mut m, 128, 24, |u, v| {
        let y = bottom + (top - bottom) * v;
        (around(u, r, y), vec2((u - 0.5) * TAU * r, y), FAR)
    });
    finish_panel(&mut m, "wrap", Material::Ceramic, 0, Vec2::ZERO);

    // Foot, then lip, inner wall and floor, as one turned profile.
    let first = m.indices.len() as u32;
    let turn = |m: &mut Mesh, profile: &[Vec2], steps: usize| {
        let at = |v: f32| {
            let x = v * (profile.len() - 1) as f32;
            let i = (x as usize).min(profile.len() - 2);
            // Catmull-Rom keeps the rounded edges round.
            let p = |k: isize| profile[(i as isize + k).clamp(0, profile.len() as isize - 1) as usize];
            let t = x - i as f32;
            let (a, b, c, d) = (p(-1), p(0), p(1), p(2));
            (b * 2.0
                + (c - a) * t
                + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t
                + (b * 3.0 - a - c * 3.0 + d) * t * t * t)
                * 0.5
        };
        grid(m, 96, steps, |u, v| {
            let q = at(v);
            (around(u, q.x.max(1e-3), q.y), vec2(u * 10.0, -5.0 - v), FAR)
        });
    };
    turn(
        &mut m,
        &[
            vec2(0.0, 0.12),
            vec2(2.8, 0.12),
            vec2(3.1, 0.0),
            vec2(3.5, 0.0),
            vec2(3.85, 0.14),
            vec2(4.05, 0.34),
            vec2(r, bottom),
        ],
        36,
    );
    turn(
        &mut m,
        &[
            vec2(r, top),
            vec2(4.06, h - 0.08),
            vec2(3.92, h),
            vec2(3.78, h - 0.08),
            vec2(3.72, h - 0.4),
            vec2(3.7, 5.0),
            vec2(3.68, 1.4),
            vec2(3.4, 0.75),
            vec2(2.6, 0.6),
            vec2(0.0, 0.6),
        ],
        72,
    );
    // Handle: an ear-shaped sweep in the x-y plane, both ends buried in the wall.
    grid(&mut m, 20, 64, |u, v| {
        let path = |t: f32| {
            let a = (0.5 - t) * PI * 1.06;
            vec2(r - 0.3 + a.cos().max(-0.2).signum() * a.cos().abs().powf(0.75) * 3.1, 4.9 + a.sin() * 2.9)
        };
        let c = path(v);
        let d = (path((v + 0.01).min(1.0)) - path((v - 0.01).max(0.0))).normalize();
        let n = vec2(-d.y, d.x);
        let a = u * TAU;
        let flare = 1.0 + 0.35 * (2.0 * v - 1.0).abs().powi(6);
        let off = n * (a.cos() * 0.42 * flare);
        (vec3(c.x + off.x, c.y + off.y, a.sin() * 0.68 * flare), vec2(20.0 + u, v * 10.0), FAR)
    });
    finish_panel(&mut m, "body", Material::Ceramic, first, vec2(0.0, -20.0));
    m
}

/// A structured six-panel cap with a closed back.
pub fn cap() -> Mesh {
    let mut m = Mesh::default();
    // a = 0 at the front; t = 0 at the sweatband, 1 at the crown button.
    let crown = |a: f32, t: f32| {
        let front = (a.cos().max(0.0)).powf(1.5);
        // The buckram front stands up before it turns over; the back slopes from the band.
        let e = 2.0 / (2.35 + 0.75 * front);
        let q = t * PI / 2.0;
        let (out, up) = (q.cos().max(0.0).powf(e), q.sin().max(0.0).powf(e));
        let (rx, rz) = (8.7, 10.4);
        // Each gore bellies out a little between its seams.
        let gore = 1.0 + 0.012 * (a * 3.0 + PI / 2.0).cos().abs().powf(0.7) * (1.0 - t);
        // The band sits a little lower at the sides, so the brim can leave it along a curve.
        let side = if a.cos() > 0.0 { a.sin().abs().min(0.94) / 0.94 } else { 1.0 };
        let y = up * 11.6 - 1.3 * side * side * (1.0 - t).powi(2);
        vec3(a.sin() * rx * out * gore, y, a.cos() * rz * out * gore)
    };
    let rise: Vec<f32> = {
        let mut y = vec![0.0];
        for i in 0..64 {
            let d = crown(0.0, i as f32 / 64.0).distance(crown(0.0, (i + 1) as f32 / 64.0));
            y.push(y[i] + d);
        }
        y
    };
    let height = |t: f32| {
        let x = t * 64.0;
        let i = (x as usize).min(63);
        rise[i] + (rise[i + 1] - rise[i]) * (x - i as f32)
    };
    let gore = PI / 3.0;
    for (name, from, to, flat) in [("front", -gore, gore, Vec2::ZERO), ("crown", gore, TAU - gore, vec2(0.0, -22.0))] {
        let first = m.indices.len() as u32;
        grid(&mut m, if name == "front" { 64 } else { 120 }, 48, |u, v| {
            let a = from + (to - from) * u;
            let p = crown(a, v);
            let out = vec2(p.x, p.z).length();
            let mid = (from + to) / 2.0;
            // Distance to the nearest gore seam (front, ±60°, ±120°, back).
            let seam = ((a / gore).round() * gore - a).abs() * out;
            (p, vec2((a - mid) * out, height(v)), vec2(height(v), seam))
        });
        finish_panel(&mut m, name, Material::Twill, first, flat);
    }
    let first = m.indices.len() as u32;
    let brim = |u: f32, v: f32, under: f32| {
        let a = (u - 0.5) * 2.0 * 1.22;
        let base = crown(a, 0.0);
        let reach = 7.2 * (1.0 - (u * 2.0 - 1.0).powi(2)).max(0.0).powf(0.42);
        let x = base.x * (1.0 + 0.10 * v);
        let z = base.z - 0.15 + reach * v;
        let bend = (x / 8.7).powi(2) * 1.7 * v + v * v * 0.7;
        vec3(x, base.y + 0.2 - bend - under, z)
    };
    for under in [0.0, 0.32] {
        grid(&mut m, 72, 24, |u, v| {
            let v = if under > 0.0 { 1.0 - v } else { v };
            let p = brim(u, 1.0 - v, under);
            // Rows of stitching follow the brim's outer edge.
            let reach = 7.2 * (1.0 - (u * 2.0 - 1.0).powi(2)).max(0.0).powf(0.42);
            (p, vec2((u - 0.5) * 20.0, -(1.0 - v) * 7.2), vec2(v * reach, EDGE_MAX))
        });
    }
    grid(&mut m, 72, 2, |u, v| {
        let p = brim(u, 1.0, 0.32 * (1.0 - v));
        (p, vec2((u - 0.5) * 20.0, -7.4), FAR)
    });
    finish_panel(&mut m, "visor", Material::Twill, first, vec2(0.0, 16.0));
    let first = m.indices.len() as u32;
    grid(&mut m, 24, 8, |u, v| {
        let (a, q) = (u * TAU, v * PI / 2.0);
        (vec3(a.sin() * 0.75 * q.cos(), 11.5 + q.sin() * 0.45, a.cos() * 0.75 * q.cos()), vec2(u * 4.0, 30.0 + v), FAR)
    });
    finish_panel(&mut m, "button", Material::Twill, first, vec2(0.0, 24.0));
    m
}

fn quad(m: &mut Mesh, at: [Vec3; 4], uv: [Vec2; 4]) {
    let base = m.vertices.len() as u32;
    let normal = (at[1] - at[0]).cross(at[3] - at[0]).normalize();
    m.vertices.extend((0..4).map(|i| Vertex { pos: at[i], normal, uv: uv[i], ao: Vec2::ONE, edge: FAR }));
    m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
}

/// An 18 × 24 in print in a slim box frame.
pub fn poster() -> Mesh {
    let (w, h) = (45.72_f32 / 2.0, 60.96_f32 / 2.0);
    let mut m = Mesh::default();
    grid(&mut m, 24, 32, |u, v| {
        let p = vec2((u * 2.0 - 1.0) * w, (v * 2.0 - 1.0) * h);
        (p.extend(0.0), p, FAR)
    });
    finish_panel(&mut m, "print", Material::Paper, 0, Vec2::ZERO);
    let first = m.indices.len() as u32;
    let (face, front, back) = (1.6, 1.5, -1.2);
    for side in 0..4 {
        let turn = glam::Quat::from_rotation_z(side as f32 * PI / 2.0);
        let (a, b) = if side % 2 == 0 { (w, h) } else { (h, w) };
        let at = |x: f32, y: f32, z: f32| turn * vec3(x, y, z);
        // Bottom rail in local space: inner lip, front face, outer side. Mitred at 45 degrees.
        let (i, o) = (0.4, face);
        let rails = [
            [at(-a + i, -b + i, 0.02), at(a - i, -b + i, 0.02), at(a - i, -b + i, front), at(-a + i, -b + i, front)],
            [at(-a - o, -b - o, front), at(a + o, -b - o, front), at(a - i, -b + i, front), at(-a + i, -b + i, front)],
            [at(-a - o, -b - o, back), at(a + o, -b - o, back), at(a + o, -b - o, front), at(-a - o, -b - o, front)],
        ];
        for (k, r) in rails.into_iter().enumerate() {
            let l = a * 2.0;
            let y = 100.0 + side as f32 * 10.0 + k as f32 * 3.0;
            // The inner lip faces the centre, so its winding is the other way round.
            let r = if k == 0 { [r[1], r[0], r[3], r[2]] } else { r };
            quad(&mut m, r, [vec2(0.0, y), vec2(l, y), vec2(l, y + 2.0), vec2(0.0, y + 2.0)]);
        }
    }
    let b = [vec3(w, -h, back), vec3(-w, -h, back), vec3(-w, h, back), vec3(w, h, back)];
    quad(&mut m, b, [vec2(0.0, 200.0), vec2(1.0, 200.0), vec2(1.0, 201.0), vec2(0.0, 201.0)]);
    finish_panel(&mut m, "frame", Material::Wood, first, Vec2::ZERO);
    m
}

/// A sheet of vinyl; the app cuts it to the artwork's outline.
pub fn sticker() -> Mesh {
    let half = 7.0_f32;
    let mut m = Mesh::default();
    grid(&mut m, 48, 48, |u, v| {
        let p = vec2(u * 2.0 - 1.0, v * 2.0 - 1.0) * half;
        // One corner lifts, as if it were just peeled.
        let lift = ((p.x + p.y) / half - 0.55).max(0.0);
        (p.extend(lift * lift * 1.3), p, FAR)
    });
    finish_panel(&mut m, "sticker", Material::Vinyl, 0, Vec2::ZERO);
    m
}
