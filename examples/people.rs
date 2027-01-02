//! Packs the two people that wear Platen's garments: `cargo run --release --example people DIR`.
//!
//! DIR holds files of MakeHuman's (all CC0): `base.obj`, `default.mhskel`, `default_weights.mhw` and the six
//! `{african,asian,caucasian}-{male,female}-young.target`. Output goes to `assets/people.bin`, which
//! `src/sew/person.rs` reads. A face is the average of the three, so that it looks like nobody in particular.

use flate2::{Compression, write::ZlibEncoder};
use glam::{Vec3, vec3};
use serde_json::Value;
use std::io::Write;

/// Which part of the figure a bone moves with: the trunk, the head, then for the left and the right side the upper
/// arm, forearm, hand, thigh, shin and foot. The neck is a bit of both.
fn part(bone: &str) -> Vec<(usize, f32)> {
    let side = if bone.ends_with(".R") { 6 } else { 0 };
    let starts = |names: &[&str]| names.iter().any(|n| bone.starts_with(n));
    match bone {
        "neck01" => vec![(0, 0.67), (1, 0.33)],
        "neck02" => vec![(0, 0.33), (1, 0.67)],
        _ if starts(&["root", "spine", "pelvis", "breast", "clavicle", "shoulder"]) => vec![(0, 1.0)],
        _ if starts(&["upperarm"]) => vec![(2 + side, 1.0)],
        _ if starts(&["lowerarm"]) => vec![(3 + side, 1.0)],
        _ if starts(&["wrist", "metacarpal", "finger"]) => vec![(4 + side, 1.0)],
        _ if starts(&["upperleg"]) => vec![(5 + side, 1.0)],
        _ if starts(&["lowerleg"]) => vec![(6 + side, 1.0)],
        _ if starts(&["foot", "toe"]) => vec![(7 + side, 1.0)],
        _ => vec![(1, 1.0)],
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("Say where MakeHuman's files are")?);
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    let point = |t: &[&str]| -> Result<Vec3, std::num::ParseFloatError> {
        Ok(vec3(t[0].parse()?, t[1].parse()?, t[2].parse()?))
    };

    let (mut base, mut quads, mut body) = (vec![], vec![], false);
    for line in read("base.obj")?.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.first() {
            Some(&"v") => base.push(point(&t[1..])?),
            Some(&"g") => body = t[1] == "body",
            Some(&"f") if body => {
                for c in &t[1..5] {
                    quads.push(c.split('/').next().unwrap_or(c).parse::<u16>()? - 1);
                }
            }
            _ => {}
        }
    }
    let n = *quads.iter().max().ok_or("no body in base.obj")? as usize + 1;

    let mut moves = vec![[0.0_f32; 14]; n];
    let weights: Value = serde_json::from_str(&read("default_weights.mhw")?)?;
    for (bone, on) in weights["weights"].as_object().ok_or("no weights")? {
        for w in on.as_array().ok_or("no weights")? {
            let (i, w) = (w[0].as_u64().ok_or("no index")? as usize, w[1].as_f64().ok_or("no weight")? as f32);
            if i < n {
                part(bone).iter().for_each(|(p, k)| moves[i][*p] += w * k);
            }
        }
    }

    let bones: Value = serde_json::from_str(&read("default.mhskel")?)?;
    let mut out = vec![];
    out.extend((n as u32).to_le_bytes());
    out.extend((quads.len() as u32).to_le_bytes());
    for sex in ["male", "female"] {
        let mut at = base.clone();
        for from in ["african", "asian", "caucasian"] {
            for line in read(&format!("{from}-{sex}-young.target"))?.lines().filter(|l| !l.starts_with('#')) {
                let t: Vec<&str> = line.split_whitespace().collect();
                if t.len() == 4 {
                    at[t[0].parse::<usize>()?] += point(&t[1..])? / 3.0;
                }
            }
        }
        // Centimetres, as tall as the mannequin its measurements are given for, and standing where that stands.
        let (lo, hi) = at[..n].iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let k = 178.0 / (hi.y - lo.y);
        at.iter_mut().for_each(|p| *p = (*p - vec3(0.0, lo.y, 0.0)) * k - vec3(0.0, 148.0, 0.0));
        // What lies under clothes becomes as plain as a mannequin.
        for _ in 0..120 {
            let mut sums = vec![(Vec3::ZERO, 0.0_f32); n];
            for q in quads.chunks_exact(4) {
                for k in 0..4 {
                    let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
                    sums[a] = (sums[a].0 + at[b], sums[a].1 + 1.0);
                    sums[b] = (sums[b].0 + at[a], sums[b].1 + 1.0);
                }
            }
            for (i, (sum, count)) in sums.into_iter().enumerate() {
                let covered = moves[i][0] + moves[i][5] + moves[i][11];
                let near = |at: Vec3, size: Vec3| (3.0 - 3.0 * (at / size).length()).clamp(0.0, 1.0);
                let p = at[i];
                let hips = near(vec3(p.x, p.y + 64.0, 0.0), vec3(10.0, 15.0, 1.0));
                let chest = near(vec3(p.x.abs() - 10.0, p.y + 23.0, p.z - 12.0), vec3(6.0, 7.0, 9.0));
                at[i] = p.lerp(sum / count, covered * hips.max(chest));
            }
        }
        let middle = |i: &[usize]| i.iter().map(|i| at[*i]).sum::<Vec3>() / i.len() as f32;
        for bone in ["upperarm01", "lowerarm01", "wrist", "upperleg01", "lowerleg01", "foot"] {
            let i = bones["joints"][format!("{bone}.L____head")].as_array().ok_or("no joint")?;
            let i: Vec<usize> = i.iter().filter_map(|i| Some(i.as_u64()? as usize)).collect();
            out.extend(middle(&i).to_array().iter().flat_map(|c| c.to_le_bytes()));
        }
        // The left eyeball.
        let eye: Vec<usize> = (14598..14670).collect();
        let (mid, size) = (middle(&eye), eye.iter().map(|i| at[*i].distance(middle(&eye))).fold(0.0, f32::max));
        out.extend(mid.extend(size).to_array().iter().flat_map(|c| c.to_le_bytes()));
        for axis in 0..3 {
            // A 200th of a millimetre is what fits.
            out.extend(at[..n].iter().flat_map(|p| ((p[axis] * 200.0).round() as i16).to_le_bytes()));
        }
    }
    out.extend(quads.iter().flat_map(|q| q.to_le_bytes()));
    // The three parts that move a point the most.
    for w in &moves {
        let mut most: Vec<usize> = (0..14).collect();
        most.sort_by(|a, b| w[*b].total_cmp(&w[*a]));
        let sum: f32 = most[..3].iter().map(|p| w[*p]).sum();
        out.extend(most[..3].iter().flat_map(|p| [*p as u8, (w[*p] / sum * 255.0).round() as u8]));
    }
    let mut z = ZlibEncoder::new(vec![], Compression::best());
    z.write_all(&out)?;
    let z = z.finish()?;
    println!("{n} points, {} bytes, {} packed", out.len(), z.len());
    Ok(std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/people.bin"), z)?)
}
