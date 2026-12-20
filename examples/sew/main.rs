//! Sews the garments Platen ships: `cargo run --release --example sew [name…] [--preview DIR]`.
//!
//! Output goes to `assets/garments/<name>.mesh`. Nothing here runs in the app.

mod bake;
mod body;
mod cloth;
mod pattern;
mod rigid;

use body::Form;
use cloth::{Cloth, Fabric};
use glam::Vec3;
use pattern::Top;
use platen::mesh::{Material, Mesh};

/// Unisex tee, size L (22 × 30 in body, as in Bella+Canvas 3001's chart).
const TEE: Top = Top {
    chest: 56.0,
    length: 76.0,
    shoulder: 46.5,
    shoulder_drop: 4.8,
    armhole: 22.0,
    neck: 20.0,
    neck_front: 11.5,
    neck_back: 2.4,
    sleeve: 24.0,
    bicep: 20.5,
    wrist: 17.5,
    neck_rib: 1.9,
    band: 0.0,
    hood: false,
    body: Material::Jersey,
};

const LONG: Top = Top { sleeve: 66.0, wrist: 10.5, bicep: 19.5, ..TEE };

const CREW: Top = Top {
    chest: 60.0,
    length: 67.0,
    shoulder: 52.0,
    shoulder_drop: 5.0,
    armhole: 24.5,
    sleeve: 60.0,
    bicep: 22.5,
    wrist: 13.5,
    neck: 20.0,
    neck_front: 10.5,
    neck_rib: 2.6,
    band: 6.5,
    body: Material::Fleece,
    ..TEE
};

const HOODIE: Top = Top { hood: true, neck: 20.0, neck_front: 10.0, ..CREW };

fn drape_top(t: &Top, fabric: Fabric, spacing: f32) -> Mesh {
    let mut g = pattern::top(t);
    let mut c = Cloth::sew(&mut g, spacing);
    let form = Form::Person { head: t.hood };
    let light = Fabric { gravity: fabric.gravity * 0.1, bend: fabric.bend * 0.1, touches: false, ..fabric };
    c.drape(form, light, 0.8, 10.0, &[]); // pull the seams together
    c.drape(form, fabric, 2.4, 1.5, &[]); // fall
    c.drape(form, fabric, 0.8, 9.0, &[]); // settle
    c.smooth(2);
    let (mean, worst) = c.strain();
    println!("  {} particles, stretch {:.1}% mean, {:.0}% worst", c.pos.len(), mean * 100.0, worst * 100.0);
    let mut m = bake::mesh(&g, &c, if t.body == Material::Fleece { 0.35 } else { 0.18 });
    if t.hood {
        bake::pocket(&mut m, 0.9);
    }
    platen::shade::occlude(&mut m, 22.0);
    m
}

const JERSEY: Fabric = Fabric { stretch: 2e-7, bend: 7e-7, thickness: 0.35, gravity: 981.0, touches: true };
const FLEECE: Fabric = Fabric { stretch: 2e-7, bend: 5e-7, thickness: 0.6, gravity: 981.0, touches: true };
const CANVAS: Fabric = Fabric { stretch: 3e-8, bend: 2e-7, thickness: 0.2, gravity: 981.0, touches: true };

fn tote() -> Mesh {
    let mut g = pattern::tote();
    let mut c = Cloth::sew(&mut g, 0.9);
    // Hang it by the crowns of both handles.
    let top = c.pos.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let pinned: Vec<usize> = (0..c.pos.len()).filter(|&i| c.pos[i].y > top - 0.25).collect();
    c.drape(Form::Contents, CANVAS, 2.0, 2.5, &pinned);
    c.drape(Form::Contents, CANVAS, 0.8, 9.0, &pinned);
    c.smooth(2);
    let (mean, worst) = c.strain();
    println!("  {} particles, stretch {:.1}% mean, {:.0}% worst", c.pos.len(), mean * 100.0, worst * 100.0);
    let mut m = bake::mesh(&g, &c, 0.12);
    platen::shade::occlude(&mut m, 14.0);
    m
}

fn occluded(mut m: Mesh, reach: f32) -> Mesh {
    platen::shade::occlude(&mut m, reach);
    m
}

type Maker = fn() -> Mesh;
const ALL: &[(&str, Maker)] = &[
    ("tee", || drape_top(&TEE, JERSEY, 0.95)),
    ("long", || drape_top(&LONG, JERSEY, 1.05)),
    ("crew", || drape_top(&CREW, FLEECE, 1.05)),
    ("hoodie", || drape_top(&HOODIE, FLEECE, 1.05)),
    ("tote", tote),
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
        std::fs::write(&path, &bytes).unwrap();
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
