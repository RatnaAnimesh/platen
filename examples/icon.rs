//! Draws the app icon with the app's own renderer: `cargo run --release --example icon OUT.png`.
use image::{Rgba, RgbaImage};
use platen::project::{Dye, Item, scene};
use platen::render::{Camera, Guides, Renderer};
use platen::{art, products};

const ART: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><clipPath id="c"><circle cx="50" cy="50" r="50"/></clipPath>
<path clip-path="url(#c)" fill="#EA4E25" d="M0 0H100V52H0ZM0 57H100V67H0ZM0 73H100V81H0ZM0 88H100V100H0Z"/></svg>"##;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut r = Renderer::headless().expect("a graphics adapter");
    let svg = std::env::temp_dir().join("platen-icon.svg");
    std::fs::write(&svg, ART).unwrap();
    let sun = art::read_native(&svg, 1600).unwrap();
    r.set_art(1, &art::texture(&sun));

    let mut item = Item::new(products::find("tee").unwrap());
    item.color = Dye { name: "White".into(), rgb: [0xFB, 0xFA, 0xF7], heather: false };
    let area = &item.product().areas[0];
    item.layers.push(item.place("sun", 1.0, [0.0, 0.0, 1.0, 1.0], area));
    item.layers[0].width = 26.0;
    item.layers[0].align([0.0, 0.0, 1.0, 1.0], glam::vec2(0.0, 1.5));
    // Larger than the plate, so that the sleeves run off it.
    let camera = Camera { yaw: 0.28, pitch: 0.05, zoom: 1.06, pan: glam::vec2(0.6, -1.5) };
    let mut s = scene(&item, camera, |_| Some(1));
    s.backdrop = Some([0xE8, 0xB5, 0x55]);
    let (centre, half, angle) = item.layers[0].outline([0.0, 0.0, 1.0, 1.0], area.top * item.scale());
    s.guides = Some(Guides {
        panel: area.panel,
        area: (centre - 500.0, centre + 500.0), // out of sight
        inside: false,
        selected: Some((centre, half * 1.1, angle)),
        moving: false,
        accent: [0xE4, 0x00, 0x7C],
    });
    let shot = r.image(&s, 824, 824).unwrap();

    // The plate macOS expects: 824 of 1024 px with continuous corners.
    let mut icon = RgbaImage::new(1024, 1024);
    for (x, y, p) in shot.enumerate_pixels() {
        let q = |v: u32| ((v as f32 + 0.5) / 412.0 - 1.0).abs();
        let edge = (q(x).powf(5.0) + q(y).powf(5.0)).powf(0.2);
        let a = ((1.0 - edge) * 412.0 + 0.5).clamp(0.0, 1.0);
        icon.put_pixel(x + 100, y + 100, Rgba([p[0], p[1], p[2], (a * 255.0) as u8]));
    }
    icon.save(args.get(1).expect("where to")).unwrap();
}
