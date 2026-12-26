//! Draws real products on a real graphics device and looks at the pixels.

use glam::{Vec2, vec2};
use image::{Rgba, RgbaImage};
use platen::products::{Method, PRODUCTS, find};
use platen::render::{Camera, Decal, Guides, Hit, Renderer, Scene};

fn scene(id: &str) -> Scene {
    let product = find(id).unwrap();
    Scene {
        product,
        size: product.base,
        color: [255, 255, 255],
        heather: false,
        decals: vec![],
        camera: Camera::default(),
        unfold: 0.0,
        focus: product.areas[0].panel,
        backdrop: Some([226, 224, 219]),
        guides: None,
        cut: None,
        live: None,
        window: platen::render::FULL,
    }
}

fn solid(r: &mut Renderer, key: u64, c: [u8; 4]) {
    r.set_art(key, &platen::art::texture(&RgbaImage::from_pixel(64, 64, Rgba(c))));
}

fn print(scene: &Scene, area: &str, art: u64, size: Vec2, method: Method) -> Decal {
    let a = scene.product.area(area).unwrap();
    let rect = a.rect(scene.product.scale(scene.size), false);
    Decal {
        art,
        panel: a.panel,
        centre: (rect.0 + rect.1) / 2.0,
        half: size / 2.0,
        angle: 0.0,
        method,
        inside: a.inside,
        area: rect,
    }
}

/// Share of the picture close to a colour.
fn share(img: &RgbaImage, like: impl Fn(&Rgba<u8>) -> bool) -> f32 {
    img.pixels().filter(|p| like(p)).count() as f32 / (img.width() * img.height()) as f32
}

fn red(p: &Rgba<u8>) -> bool {
    p[0] > 90 && p[1] < 60 && p[2] < 60
}

#[test]
fn prints_appear_where_they_were_placed() {
    let mut r = Renderer::headless().unwrap();
    solid(&mut r, 1, [220, 10, 10, 255]);
    for p in PRODUCTS.iter().filter(|p| p.id != "sticker") {
        let area = &p.areas[0];
        let mut s = scene(p.id);
        s.camera.yaw = area.yaw;
        let blank = r.image(&s, 400, 400).unwrap();
        assert_eq!(share(&blank, red), 0.0, "{}", p.id);
        s.decals.push(print(&s, area.name, 1, area.size(false) * 0.6, p.methods[0]));
        let printed = r.image(&s, 400, 400).unwrap();
        assert!(share(&printed, red) > 0.01, "{}: no ink visible", p.id);
        if p.id == "mug" {
            continue; // its print really does go round the back
        }
        // Turn it round: the print must not show through the back.
        s.camera.yaw += std::f32::consts::PI;
        let behind = r.image(&s, 400, 400).unwrap();
        assert!(share(&behind, red) < 0.002, "{}: ink shows from behind", p.id);
    }
}

#[test]
fn ink_outside_the_print_area_is_cut_off() {
    let mut r = Renderer::headless().unwrap();
    solid(&mut r, 1, [220, 10, 10, 255]);
    let mut s = scene("tee");
    let area = s.product.area("Front").unwrap();
    s.decals.push(print(&s, "Front", 1, area.size(false), Method::Dtf));
    let full = share(&r.image(&s, 500, 500).unwrap(), red);
    s.decals[0].half *= 3.0;
    let huge = share(&r.image(&s, 500, 500).unwrap(), red);
    assert!(full > 0.05 && (full - huge).abs() < 0.003, "{full} then {huge}");
}

#[test]
fn a_print_looks_smaller_on_a_bigger_shirt() {
    let mut r = Renderer::headless().unwrap();
    solid(&mut r, 1, [220, 10, 10, 255]);
    let mut shares = vec![];
    for size in ["S", "3XL"] {
        let mut s = scene("tee");
        s.size = s.product.size_index(size);
        s.decals.push(print(&s, "Front", 1, vec2(20.0, 20.0), Method::Dtf));
        shares.push(share(&r.image(&s, 500, 500).unwrap(), red));
    }
    assert!(shares[0] > shares[1] * 1.15, "{shares:?}");
}

#[test]
fn guides_do_not_leave_flecks_on_the_silhouette() {
    let mut r = Renderer::headless().unwrap();
    let mut s = scene("tee");
    s.backdrop = Some([0, 0, 0]);
    let plain = r.image(&s, 2000, 2000).unwrap();
    let area = s.product.areas[0].rect(vec2(1.0, 1.0), false);
    s.guides = Some(Guides {
        panel: s.product.areas[0].panel,
        area,
        inside: false,
        // Its right side stays about 5 cm away from the side of the shirt.
        selected: Some(((area.0 + area.1) / 2.0 + vec2(9.0, 9.0), vec2(13.5, 13.5), 0.0)),
        moving: false,
        accent: [0, 255, 0],
    });
    let guided = r.image(&s, 2000, 2000).unwrap();
    let flecks = (1000..1700).filter(|y| {
        let side = (0..2000).rev().find(|x| plain.get_pixel(*x, *y)[0] > 60).unwrap();
        (side - 5..=side).any(|x| plain.get_pixel(x, *y)[0].abs_diff(guided.get_pixel(x, *y)[0]) > 25)
    });
    let rows = flecks.count();
    assert!(rows == 0, "guides at the edge of the cloth in {rows} rows");
}

#[test]
fn colours_are_true() {
    let mut r = Renderer::headless().unwrap();
    // Lit straight on, a print should read as the colour that was designed.
    for c in [[200, 60, 40], [40, 90, 160], [240, 200, 60], [128, 128, 128]] {
        solid(&mut r, 1, [c[0], c[1], c[2], 255]);
        let mut s = scene("poster");
        s.decals.push(print(&s, "Print", 1, vec2(40.0, 40.0), Method::Print));
        let img = r.image(&s, 300, 300).unwrap();
        let p = img.get_pixel(150, 130);
        for i in 0..3 {
            assert!((i32::from(p[i]) - i32::from(c[i])).abs() < 22, "designed {c:?}, shown {p:?}");
        }
    }
}

#[test]
fn transparent_export_has_clear_corners_and_a_solid_product() {
    let mut r = Renderer::headless().unwrap();
    let mut s = scene("tee");
    s.backdrop = None;
    let img = r.image(&s, 300, 300).unwrap();
    assert_eq!(img.get_pixel(2, 2)[3], 0);
    assert_eq!(img.get_pixel(150, 150)[3], 255);
}

#[test]
fn a_photograph_keeps_colours_paper_and_clear_backgrounds() {
    let mut r = Renderer::headless().unwrap();
    let near = |p: &Rgba<u8>, c: [u8; 3], by: i32| (0..3).all(|i| (i32::from(p[i]) - i32::from(c[i])).abs() <= by);
    // White paper is white, and any other colour is that colour, wherever nothing throws a shadow on it.
    for c in [[255, 255, 255], [214, 180, 160]] {
        let mut s = scene("mug");
        s.backdrop = Some(c);
        let img = r.photo(&s, 160, 160).unwrap();
        for at in [(40, 8), (80, 8), (20, 80)] {
            assert!(near(img.get_pixel(at.0, at.1), c, 5), "{c:?} is {:?} at {at:?}", img.get_pixel(at.0, at.1));
        }
    }
    let c = [200, 60, 40];
    solid(&mut r, 1, [c[0], c[1], c[2], 255]);
    let mut s = scene("poster");
    s.backdrop = None;
    s.decals.push(print(&s, "Print", 1, vec2(40.0, 40.0), Method::Print));
    let img = r.photo(&s, 160, 160).unwrap();
    assert!(near(img.get_pixel(80, 70), c, 26), "{:?}", img.get_pixel(80, 70));
    assert_eq!((img.get_pixel(2, 2)[3], img.get_pixel(80, 70)[3]), (0, 255));
}

#[test]
fn clicking_the_cloth_finds_the_pattern() {
    let r = Renderer::headless().unwrap();
    let mut s = scene("tee");
    let Hit { panel, at, inside, .. } = r.pick(&s, 1.0, vec2(0.5, 0.5)).unwrap();
    assert!(!inside);
    assert_eq!(panel, "front");
    assert!(at.x.abs() < 3.0 && (20.0..55.0).contains(&at.y), "{at}");
    assert!(r.pick(&s, 1.0, vec2(0.01, 0.01)).is_none());
    let neck = r.pick(&Scene { camera: Camera { pitch: 0.6, ..s.camera }, ..s.clone() }, 1.0, vec2(0.5, 0.13)).unwrap();
    assert!(neck.panel == "back" && neck.inside, "through the neck you see the inside of the back: {neck:?}");
    s.camera.yaw = std::f32::consts::PI;
    assert_eq!(r.pick(&s, 1.0, vec2(0.5, 0.5)).unwrap().panel, "back");
    s.unfold = 1.0;
    let Hit { panel, at, inside, .. } = r.pick(&s, 1.0, vec2(0.5, 0.5)).unwrap();
    assert!(!inside);
    assert_eq!(panel, "front");
    assert!(at.distance(vec2(0.0, 38.0)) < 0.5, "{at}");
}

#[test]
fn clicks_and_outlines_agree_wherever_the_product_stands() {
    let r = Renderer::headless().unwrap();
    let mut s = scene("tee");
    for (window, size, yaw, unfold) in [
        ([0.0, 0.0, 1.0, 1.0], 3, 0.0, 0.0),
        ([0.15, 0.1, 0.7, 0.85], 6, 0.4, 0.0),
        ([0.0, 0.2, 0.6, 1.0], 0, 0.0, 1.0),
    ] {
        (s.window, s.size, s.camera.yaw, s.unfold) = (window, size, yaw, unfold);
        for (x, y) in [(0.0, 40.0), (8.0, 52.0), (-10.0, 30.0)] {
            let want = vec2(x, y);
            let at = r.locate(&s, 1.6, "front", want).expect("the front faces us");
            assert!(at.x > window[0] && at.x < window[2] && at.y > window[1] && at.y < window[3], "{at} in {window:?}");
            let Hit { panel, at: got, .. } = r.pick(&s, 1.6, at).unwrap();
            assert!(panel == "front" && got.distance(want) < 0.1, "{panel} {got}, wanted {want}");
        }
    }
    (s.camera.yaw, s.unfold) = (0.0, 0.0);
    assert!(r.locate(&s, 1.0, "back", vec2(0.0, 40.0)).is_none(), "the back is behind");
}

#[test]
fn the_product_moves_with_its_window_and_the_backdrop_does_not() {
    let mut r = Renderer::headless().unwrap();
    let mut s = scene("tee");
    (s.backdrop, s.color) = (Some([200, 210, 220]), [20, 20, 20]);
    s.window = [0.5, 0.0, 1.0, 1.0];
    let img = r.image(&s, 800, 400).unwrap();
    assert!(img.get_pixel(600, 200)[0] < 90, "shirt on the right");
    assert!(img.get_pixel(60, 60)[0] > 150 && img.get_pixel(60, 60)[3] == 255, "paper on the left");
}

#[test]
fn an_all_over_garment_exports_piece_by_piece() {
    use platen::export::{Want, run};
    use platen::project::{Item, Project};
    let dir = std::env::temp_dir().join(format!("platen-pieces-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("art")).unwrap();
    RgbaImage::from_fn(64, 64, |x, y| Rgba([x as u8 * 4, y as u8 * 4, 90, 255])).save(dir.join("art/a.png")).unwrap();
    let tee = find("tee").unwrap();
    let mut item = Item::new(tee);
    item.lineup = tee.colors[..3].iter().map(Into::into).collect();
    item.layers.push(item.place("art/a.png", 1.0, [0.0, 0.0, 1.0, 1.0], &tee.areas[0]));
    let want = Want { mockups: false, spin: false, spec: false, films: true, ..Default::default() };
    let names = |item: Item, out: &str| {
        let mut p = Project::blank("t");
        p.items = vec![item];
        let mut shelf = platen::shelf::Shelf::new(&dir);
        let files =
            run(&p, &mut shelf, &mut Renderer::headless().unwrap(), want, &dir.join(out), &mut |_, _| true).unwrap();
        assert!(files.iter().all(|f| f.is_file()));
        files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    item.layers[0].method = Method::AllOver;
    let some = names(item.clone(), "some");
    assert_eq!(some.len(), 5 * 3, "cloth shows, so each colour has its own: {some:?}");
    item.wrap(0, [0.0, 0.0, 1.0, 1.0]);
    let full = names(item, "full");
    assert_eq!(full.len(), 5, "no cloth shows, so one set does for all: {full:?}");
    assert!(full.contains(&"T-shirt L - left sleeve piece.png".to_string()), "{full:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_garment_is_pictured_on_somebody_and_a_mug_is_not() {
    use platen::export::{Want, run, wearable};
    use platen::project::{Item, Project};
    let dir = std::env::temp_dir().join(format!("platen-worn-{}", std::process::id()));
    let mut p = Project::blank("t");
    p.items = ["tee", "mug", "tote"].map(|id| Item::new(find(id).unwrap())).into();
    assert!(wearable(&p.items[0]).is_some() && wearable(&p.items[1]).is_none() && wearable(&p.items[2]).is_none());
    p.items.truncate(2);
    std::fs::create_dir_all(dir.join("art")).unwrap();
    RgbaImage::from_pixel(64, 64, Rgba([20, 30, 200, 255])).save(dir.join("art/a.png")).unwrap();
    for i in &mut p.items {
        i.lineup.truncate(1);
        i.layers.push(i.place("art/a.png", 1.0, [0.0, 0.0, 1.0, 1.0], &i.product().areas[0]));
    }
    let want =
        Want { worn: true, prints: false, films: false, spec: false, size: 400, photo: false, ..Default::default() };
    let mut last = 0.0;
    let mut step = |done: f32, _: &str| {
        assert!((last..=1.0).contains(&done), "{done} after {last}");
        last = done;
        true
    };
    let mut shelf = platen::shelf::Shelf::new(&dir);
    let files = run(&p, &mut shelf, &mut Renderer::headless().unwrap(), want, &dir.join("out"), &mut step).unwrap();
    let worn: Vec<_> = files.iter().filter(|f| f.to_string_lossy().contains("Worn")).collect();
    assert_eq!(worn.len(), 1, "{files:?}");
    let img = image::open(worn[0]).unwrap().to_rgba8();
    let skin = share(&img, |c| c[0] > 120 && c[0].saturating_sub(c[1]) > 20 && c[1].saturating_sub(c[2]) > 8);
    assert!(skin > 0.03, "nobody is in it: {skin}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_garment_to_turn_round_is_shared_in_every_colour_and_mockups_come_in_other_shapes() {
    use platen::export::{Want, run};
    use platen::project::{Item, Project};
    let dir = std::env::temp_dir().join(format!("platen-spin-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("art")).unwrap();
    RgbaImage::from_pixel(64, 64, Rgba([200, 30, 30, 255])).save(dir.join("art/a.png")).unwrap();
    let tee = find("tee").unwrap();
    let mut item = Item::new(tee);
    item.lineup = tee.colors[..2].iter().map(Into::into).collect();
    item.color = item.lineup[1].clone();
    item.layers.push(item.place("art/a.png", 1.0, [0.0, 0.0, 1.0, 1.0], &tee.areas[0]));
    let mut p = Project::blank("t");
    p.items = vec![item];
    let want =
        Want { spin: true, prints: false, films: false, spec: false, size: 400, tall: 1.25, ..Default::default() };
    let mut shelf = platen::shelf::Shelf::new(&dir);
    let mut last = 0.0;
    let mut step = |done: f32, _: &str| {
        assert!((last..=1.0).contains(&done), "{done} after {last}");
        last = done;
        true
    };
    let files = run(&p, &mut shelf, &mut Renderer::headless().unwrap(), want, &dir.join("out"), &mut step).unwrap();
    let find = |name: &str| files.iter().find(|f| f.ends_with(name)).unwrap_or_else(|| panic!("{name} in {files:?}"));
    let page = std::fs::read_to_string(find("To share/T-shirt.html")).unwrap();
    assert_eq!(page.matches("\"shots\"").count(), 2);
    assert_eq!(
        page.matches("/9j/").count(),
        2 * platen::spin::STEPS + 1,
        "every picture, and one for a page without scripts"
    );
    assert!(std::fs::metadata(find("To share/T-shirt.gif")).unwrap().len() > 50_000);
    let mockup = files.iter().find(|f| f.to_string_lossy().contains("Mockups")).unwrap();
    assert_eq!(image::image_dimensions(mockup).unwrap(), (400, 500));
    let _ = std::fs::remove_dir_all(dir);
}
