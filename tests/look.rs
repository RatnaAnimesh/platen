//! Not a test of anything: `cargo test --test look -- --ignored` writes pictures to judge by eye.

use glam::vec2;
use image::{Rgba, RgbaImage};
use platen::products::{PRODUCTS, find};
use platen::render::{Camera, Decal, Renderer, Scene};

#[test]
#[ignore = "writes pictures for a person to look at"]
fn contact_sheet() {
    let out = std::env::var("LOOK").expect("set LOOK to a folder");
    let mut r = Renderer::headless().unwrap();
    let art = match std::env::var("ART") {
        Ok(p) => platen::art::read_native(p.as_ref(), 2048).unwrap(),
        Err(_) => RgbaImage::from_pixel(64, 64, Rgba([220, 10, 10, 255])),
    };
    r.set_art(1, &platen::art::texture(&art));
    let only = std::env::var("ONLY").unwrap_or_default();
    for p in PRODUCTS.iter().filter(|p| only.is_empty() || only.contains(p.id)) {
        for (i, c) in p.colors.iter().enumerate().take(3) {
            let a = &p.areas[0];
            let rect = a.rect(vec2(1.0, 1.0), false);
            let w = a.size(false).x * 0.9;
            let h = w * art.height() as f32 / art.width() as f32;
            let k = (a.size(false).y * 0.95 / h).min(1.0);
            let scene = Scene {
                product: find(p.id).unwrap(),
                size: p.base,
                color: c.rgb,
                heather: c.heather,
                decals: vec![Decal {
                    art: 1,
                    panel: a.panel,
                    centre: (rect.0 + rect.1) / 2.0 + vec2(if p.id == "mug" { 5.0 } else { 0.0 }, 0.0),
                    half: vec2(w, h) * k / 2.0,
                    angle: 0.0,
                    method: p.methods[i % p.methods.len()],
                    inside: false,
                    area: rect,
                }],
                camera: Camera { yaw: [0.0, 0.45, -0.5][i] + a.yaw, pitch: a.pitch, ..Default::default() },
                unfold: 0.0,
                focus: a.panel,
                backdrop: Some([[232, 229, 222], [214, 219, 222], [226, 214, 200]][i]),
                guides: None,
                cut: None,

                live: None,
                window: platen::render::FULL,
            };
            r.image(&scene, 1000, 1000).unwrap().save(format!("{out}/{}-{i}.png", p.id)).unwrap();
        }
    }
}
