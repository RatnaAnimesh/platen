//! Sews the garments Platen ships: `cargo run --release --example sew [name…] [--preview DIR]`.
//!
//! Output goes to `assets/garments/<name>.mesh`. With `--preview` it only draws them, to judge the folds.

mod rigid;

use glam::Vec3;
use platen::mesh::Mesh;
use platen::sew::{bake, blocks, cloth::Cloth};

/// Cut, sew and drape one of the patterns that come with Platen, as finely as the spacing says.
fn sewn(block: &str, spacing: f32) -> Mesh {
    let d = blocks::start(block).expect("it is one of the patterns");
    let mut g = d.cut();
    let mut c = Cloth::sew(&mut g, spacing).expect("it can be cut");
    d.hold(&mut c);
    c.drape(&d.body);
    c.smooth(2);
    let (mean, worst) = c.strain();
    println!("  {} particles, stretch {:.1}% mean, {:.0}% worst", c.pos.len(), mean * 100.0, worst * 100.0);
    let hems: Vec<f32> = d.pieces.iter().map(|p| d.fabrics[p.fabric].hem()).collect();
    occluded(bake::mesh(&g, &c, &hems), 22.0)
}

fn occluded(mut m: Mesh, reach: f32) -> Mesh {
    platen::shade::occlude(&mut m, reach);
    m
}

type Maker = fn() -> Mesh;
const ALL: &[(&str, Maker)] = &[
    ("tee", || sewn("T-shirt", 0.95)),
    ("long", || sewn("Long sleeve", 1.05)),
    ("crew", || sewn("Crewneck", 1.05)),
    ("hoodie", || sewn("Hoodie", 1.05)),
    ("tote", || sewn("Tote bag", 0.9)),
    // Only patterns to start from: there is no finished garment to write.
    ("boxy", || sewn("Boxy T-shirt", 1.0)),
    ("tank", || sewn("Tank top", 1.0)),
    ("joggers", || sewn("Joggers", 1.05)),
    ("shorts", || sewn("Shorts", 1.0)),
    ("mug", || occluded(rigid::mug(), 7.0)),
    ("cap", || occluded(rigid::cap(), 9.0)),
    ("poster", || occluded(rigid::poster(), 4.0)),
    ("sticker", rigid::sticker),
];

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let preview = args.iter().position(|a| a == "--preview").map(|i| {
        args.remove(i);
        args.remove(i)
    });
    for (name, make) in ALL.iter().filter(|(n, _)| args.is_empty() || args.iter().any(|a| a == n)) {
        println!("{name}");
        let started = std::time::Instant::now();
        let mut m = make();
        // Centre it on its own turntable.
        let (lo, hi) = m.bounds();
        let mid = Vec3::new(0.0, (lo.y + hi.y) / 2.0, (lo.z + hi.z) / 2.0);
        m.vertices.iter_mut().for_each(|v| v.pos -= mid);
        let bytes = m.to_bytes();
        let path = format!("{}/assets/garments/{name}.mesh", env!("CARGO_MANIFEST_DIR"));
        if preview.is_none() && std::path::Path::new(&path).exists() {
            std::fs::write(&path, &bytes).unwrap();
        }
        println!(
            "  {} vertices, {} triangles, {} KB, {:.0?}",
            m.vertices.len(),
            m.indices.len() / 3,
            bytes.len() / 1024,
            started.elapsed()
        );
        if let Some(dir) = &preview {
            let views: Vec<_> = [0.0, 0.6, std::f32::consts::PI].map(|yaw| bake::preview(&m, yaw, 900)).into();
            let mut sheet = image::RgbImage::new(2700, 900);
            for (i, v) in views.iter().enumerate() {
                image::imageops::replace(&mut sheet, v, i as i64 * 900, 0);
            }
            sheet.save(format!("{dir}/{name}.png")).unwrap();
        }
    }
}
