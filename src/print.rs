//! The files a print shop needs, at true size.

use crate::art::{self, LINEAR, encode};
use crate::link;
use crate::pdf::{Page, Pdf};
use crate::prep::{self, grow, oklab};
use crate::products::{Area, INCH, Method};
use crate::project::{Dye, Item, Layer};
use crate::shelf::Shelf;
use glam::{Vec2, vec2};
use image::RgbaImage;
use rayon::prelude::*;
use std::path::Path;

pub const DPI: f32 = 300.0;
/// Film is looked at through a loupe; its edges should be finer than the mesh they expose.
pub const FILM_DPI: f32 = 600.0;

/// What is printed in an area's box. All-over prints have none: see [`pieces`].
pub fn layers<'a>(item: &'a Item, area: &Area) -> impl Iterator<Item = &'a Layer> {
    let name = area.name;
    item.layers.iter().filter(move |l| !l.hidden && l.area == name && !item.all_over(l))
}

pub fn all_over(item: &Item) -> impl Iterator<Item = &Layer> {
    item.layers.iter().filter(|l| !l.hidden && item.all_over(l))
}

/// One print area of one garment colour, exactly as large as the platen it goes on.
pub fn compose(item: &Item, area: &Area, dye: &Dye, shelf: &mut Shelf, dpi: f32) -> Result<RgbaImage, String> {
    let px = dpi / INCH;
    let size = pixels(area.size(item.large), px);
    let mut out: Option<RgbaImage> = None;
    for layer in layers(item, area) {
        let img = original(layer, shelf, px)?;
        let placed = stamp(&img, layer, size, px);
        drop(img); // these are big
        let placed = prepared(placed, item, layer, dye, shelf, px)?;
        match &mut out {
            Some(o) => over(o, &placed),
            None => out = Some(placed),
        }
    }
    Ok(out.unwrap_or_else(|| RgbaImage::new(size.0, size.1)))
}

/// Cloth to spare around each piece, so that no white shows if it is cut or sewn a little off.
pub const BLEED: f32 = 1.5;
/// What shops ask for when the whole cloth is printed.
pub const CLOTH_DPI: f32 = 150.0;

/// The artwork on every piece of an all-over garment, cut for the size on show, each a full rectangle.
/// Cloth shows wherever the result is see-through: it is to be laid over the garment's colour.
pub fn pieces(item: &Item, shelf: &mut Shelf, dpi: f32) -> Result<Vec<(String, RgbaImage)>, String> {
    let (px, scale, product) = (dpi / INCH, item.scale(), item.product());
    let mut out: Vec<(String, RgbaImage)> = vec![];
    let panels = &product.mesh().panels;
    for p in panels {
        let (w, h) = pixels((p.uv_max - p.uv_min) * scale + BLEED * 2.0, px);
        out.push((p.name.into(), RgbaImage::new(w, h)));
    }
    for layer in all_over(item) {
        let Some(area) = product.area(&layer.area) else { continue };
        let img = original(layer, shelf, px)?;
        let (centre, _, angle) = layer.outline([0.0, 0.0, 1.0, 1.0], area.top * scale);
        for piece in item.pieces(layer) {
            let Some(n) = panels.iter().position(|p| p.name == piece.panel) else { continue };
            let (lo, hi) = (panels[n].uv_min * scale - BLEED, panels[n].uv_max * scale + BLEED);
            let at = piece.onto(centre);
            let moved = Layer {
                x: at.x - (lo.x + hi.x) / 2.0,
                y: hi.y - at.y,
                angle: (piece.turn - angle).to_degrees(),
                ..layer.clone()
            };
            let cloth = &mut out[n].1;
            let mut placed = stamp(&img, &moved, cloth.dimensions(), px);
            let w = placed.width() as usize;
            let column = |x: f32| (((x - lo.x) * px).round().max(0.0) as usize).min(w);
            let (from, to) = (column(piece.clip.0.x), column(piece.clip.1.x));
            for row in placed.chunks_exact_mut(w * 4) {
                row[..from * 4].fill(0);
                row[to * 4..].fill(0);
            }
            over(cloth, &prepared(placed, item, layer, &item.color, shelf, px)?);
        }
    }
    Ok(out)
}

/// A picture as it looks printed on white cloth together with the garment's colour.
pub fn on_colour(img: &RgbaImage, [r, g, b]: [u8; 3]) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(img.width(), img.height(), image::Rgba([r, g, b, 255]));
    over(&mut out, img);
    out
}

fn pixels(cm: Vec2, px: f32) -> (u32, u32) {
    ((cm.x * px).round() as u32, (cm.y * px).round() as u32)
}

/// A layer's artwork with as many pixels as it will be printed with, or all it has.
fn original(layer: &Layer, shelf: &Shelf, px: f32) -> Result<RgbaImage, String> {
    let want = ((layer.width * px).round() as u32).clamp(1, 20_000);
    let img = link::read(&shelf.path(&layer.file)?, want)?;
    if img.width() <= want {
        return Ok(layer.facing(img));
    }
    Ok(layer.facing(art::resize(&img, want, ((want as f32 * layer.aspect).round() as u32).max(1))))
}

fn prepared(
    img: RgbaImage,
    item: &Item,
    layer: &Layer,
    dye: &Dye,
    shelf: &mut Shelf,
    px: f32,
) -> Result<RgbaImage, String> {
    let known = shelf.get(&layer.file)?;
    let prep = layer.prep_for(&known.study);
    if prep.is_plain() {
        return Ok(img);
    }
    Ok(prep::apply(img, &prep, &known.palette(layer), item.ground(dye), px))
}

/// Draw `img` where the layer puts it, on an otherwise empty print area.
pub fn stamp(img: &RgbaImage, layer: &Layer, (w, h): (u32, u32), px: f32) -> RgbaImage {
    let size = vec2(layer.width, layer.width * layer.aspect) * px;
    let mut mid = vec2(w as f32 / 2.0 + layer.x * px, layer.y * px);
    if layer.angle == 0.0 {
        // Land on whole pixels, so that an unrotated original arrives pixel for pixel.
        mid = (mid - size / 2.0).round() + size / 2.0;
    }
    let turn = Vec2::from_angle(-layer.angle.to_radians());
    let to = vec2(img.width() as f32, img.height() as f32) / size;
    let (iw, ih) = (i64::from(img.width()), i64::from(img.height()));
    let src = img.as_raw();
    let mut out = RgbaImage::new(w, h);
    out.par_chunks_exact_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let at = turn.rotate(vec2(x as f32 + 0.5, y as f32 + 0.5) - mid) + size / 2.0;
            // How much of this pixel the picture covers: smooth edges when turned, exact when not.
            let cover = (at + 0.5).min(size - at + 0.5).clamp(Vec2::ZERO, Vec2::ONE);
            if cover.min_element() == 0.0 {
                continue;
            }
            let s = at * to - 0.5;
            let (f, i) = (s - s.floor(), s.floor().as_i64vec2());
            let mut sum = [0.0_f32; 4];
            for (dx, dy, k) in [
                (0, 0, (1.0 - f.x) * (1.0 - f.y)),
                (1, 0, f.x * (1.0 - f.y)),
                (0, 1, (1.0 - f.x) * f.y),
                (1, 1, f.x * f.y),
            ] {
                let (sx, sy) = ((i.x + dx).clamp(0, iw - 1), (i.y + dy).clamp(0, ih - 1));
                let q = &src[((sy * iw + sx) * 4) as usize..][..4];
                let a = f32::from(q[3]) / 255.0 * k;
                for c in 0..3 {
                    sum[c] += LINEAR[q[c] as usize] * a;
                }
                sum[3] += a;
            }
            let a = (sum[3] * cover.x * cover.y * 255.0 + 0.5) as u8;
            if a > 0 {
                for c in 0..3 {
                    p[c] = encode(sum[c] / sum[3]);
                }
                p[3] = a;
            }
        }
    });
    out
}

/// Lay one picture over another, mixing as light does.
pub fn over(under: &mut RgbaImage, top: &RgbaImage) {
    under.par_chunks_exact_mut(4).zip(top.as_raw().par_chunks_exact(4)).with_min_len(4096).for_each(|(u, t)| {
        if t[3] == 255 || u[3] == 0 {
            if t[3] > 0 {
                u.copy_from_slice(t);
            }
        } else if t[3] > 0 {
            let (a, b) = (f32::from(t[3]) / 255.0, f32::from(u[3]) / 255.0);
            let sum = a + b * (1.0 - a);
            for c in 0..3 {
                u[c] = encode((LINEAR[t[c] as usize] * a + LINEAR[u[c] as usize] * b * (1.0 - a)) / sum);
            }
            u[3] = (sum * 255.0 + 0.5) as u8;
        }
    });
}

/// PNG tagged with its resolution and colour space, so it opens at the right size everywhere.
pub fn write_png(path: &Path, img: &RgbaImage, dpi: f32) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("Could not write {}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|e| err(&e))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width(), img.height());
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
    let ppu = (dpi / 0.0254).round() as u32;
    enc.set_pixel_dims(Some(png::PixelDimensions { xppu: ppu, yppu: ppu, unit: png::Unit::Meter }));
    let mut w = enc.write_header().map_err(|e| err(&e))?;
    w.write_image_data(img.as_raw()).map_err(|e| err(&e))?;
    w.finish().map_err(|e| err(&e))
}

/// One stencil.
pub struct Film {
    pub name: String,
    pub ink: [u8; 3],
    /// One bit a pixel, rows padded to whole bytes, as the PDF stores them.
    pub bits: Vec<u8>,
    /// Share of the print area that takes ink.
    pub cover: f32,
}

/// Dark cloth swallows ink, so it needs white underneath first.
pub fn needs_underbase(fabric: [u8; 3]) -> bool {
    oklab(fabric).x < 0.72
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Cm the white base is pulled in, so it never peeks out from under the colours.
const CHOKE: f32 = 0.02;
/// Cm lighter inks run under darker ones, so a screen can slip a little without showing cloth.
const TRAP: f32 = 0.015;

/// Split a composed, spot-ink print area into films, in printing order.
pub fn films(img: RgbaImage, fabric: [u8; 3], dots: bool, dpi: f32) -> Vec<Film> {
    let w = img.width() as usize;
    let px = dpi / INCH;
    let mut inks: Vec<[u8; 3]> = vec![];
    let map: Vec<u8> = img
        .pixels()
        .map(|p| {
            if p[3] < 128 {
                return 255;
            }
            let c = [p[0], p[1], p[2]];
            inks.iter().position(|i| *i == c).unwrap_or_else(|| {
                inks.push(c);
                inks.len() - 1
            }) as u8
        })
        .collect();
    drop(img);
    let mut order: Vec<usize> = (0..inks.len()).collect();
    order.sort_by(|&a, &b| oklab(inks[b]).x.total_cmp(&oklab(inks[a]).x));
    let film = |name: String, ink: [u8; 3], mask: &[bool]| Film {
        name,
        ink,
        cover: mask.iter().filter(|m| **m).count() as f32 / mask.len().max(1) as f32,
        bits: pack(mask, w),
    };
    let mut out = vec![];
    if needs_underbase(fabric) && !inks.is_empty() {
        let bare: Vec<bool> = map.par_iter().map(|i| *i == 255).collect();
        // Pulling in a fine dot would erase it, so halftones keep their full base.
        let mask: Vec<bool> = if dots { bare } else { grow(&bare, w, CHOKE * px) }.iter().map(|b| !b).collect();
        out.push(film("Underbase white".into(), [255; 3], &mask));
    }
    for (n, &i) in order.iter().enumerate() {
        let mut mask: Vec<bool> = map.par_iter().map(|m| *m as usize == i).collect();
        if !dots {
            let later: Vec<bool> = (0..256).map(|m| order[n + 1..].contains(&m)).collect();
            mask = grow(&mask, w, TRAP * px)
                .iter()
                .zip(&mask)
                .zip(&map)
                .map(|((g, m), o)| *m || (*g && later[*o as usize]))
                .collect();
        }
        out.push(film(hex(inks[i]), inks[i], &mask));
    }
    out
}

fn pack(mask: &[bool], w: usize) -> Vec<u8> {
    let byte = |c: &[bool]| c.iter().enumerate().fold(0_u8, |b, (i, m)| b | u8::from(*m) << (7 - i));
    mask.chunks_exact(w).flat_map(|row| row.chunks(8).map(byte)).collect()
}

/// Film positives: black on clear, true size, one page per screen.
pub fn film_pdf(films: &[Film], width: usize, room: Vec2, title: &str) -> Vec<u8> {
    const M: f32 = 2.0;
    const K: [u8; 3] = [0; 3];
    let mut pdf = Pdf::default();
    for (n, f) in films.iter().enumerate() {
        let img = pdf.stencil(&f.bits, width);
        let (w, h) = (room.x + M * 2.0, room.y + M * 2.0);
        let mut p = Page::new(w, h);
        p.image(img, M, M, room.x, room.y, K);
        for (x, y) in [(w / 2.0, M / 2.0), (w / 2.0, h - M / 2.0), (M / 2.0, h / 2.0), (w - M / 2.0, h / 2.0)] {
            p.registration(x, y);
        }
        p.text(M, 0.8, 9.0, true, K, &format!("{} of {}   {}", n + 1, films.len(), f.name));
        p.text(M, 1.3, 7.0, false, K, title);
        // Something to lay a ruler on: scaled output is the classic way to ruin a set of films.
        let bar = h - 0.9;
        let ten = if room.x > 12.0 { 10.0 } else { 5.0 };
        p.line((M, bar), (M + ten, bar), 0.75, K);
        p.line((M, bar - 0.15), (M, bar + 0.15), 0.75, K);
        p.line((M + ten, bar - 0.15), (M + ten, bar + 0.15), 0.75, K);
        p.text(M, h - 0.35, 7.0, false, K, &format!("This line is {ten:.0} cm. Print at 100%."));
        pdf.page(p);
    }
    pdf.finish()
}

/// Films for every screen-printed area, for one garment colour.
pub fn film_set(
    item: &Item,
    area: &Area,
    dye: &Dye,
    shelf: &mut Shelf,
    title: &str,
) -> Result<Option<(Vec<Film>, Vec<u8>)>, String> {
    if !layers(item, area).any(|l| l.method == Method::Screen) {
        return Ok(None);
    }
    let mut screens = item.clone();
    screens.layers.retain(|l| l.method == Method::Screen);
    let dots = layers(&screens, area).any(|l| l.prep.blend || l.prep.edges == prep::Edges::Halftone);
    let img = compose(&screens, area, dye, shelf, FILM_DPI)?;
    let width = img.width() as usize;
    let films = films(img, item.ground(dye), dots, FILM_DPI);
    let pdf = film_pdf(&films, width, area.size(item.large), title);
    Ok(Some((films, pdf)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::products;
    use image::Rgba;

    fn setup(name: &str, img: &RgbaImage, width: f32) -> (Shelf, Item) {
        let dir = std::env::temp_dir().join(format!("platen-print-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("art")).unwrap();
        img.save(dir.join("art/a.png")).unwrap();
        let mut item = Item::new(products::find("tee").unwrap());
        let mut l = item.place(
            "art/a.png",
            img.height() as f32 / img.width() as f32,
            [0.0, 0.0, 1.0, 1.0],
            &item.product().areas[0],
        );
        (l.width, l.x, l.y) = (width, 0.0, 10.0);
        item.layers.push(l);
        (Shelf::new(&dir), item)
    }

    #[test]
    fn print_files_are_the_right_size_and_tagged() {
        let (mut shelf, mut item) = setup("size", &RgbaImage::from_pixel(50, 50, Rgba([9, 90, 200, 255])), 10.0);
        let area = &item.product().areas[0];
        let img = compose(&item, area, &item.color, &mut shelf, DPI).unwrap();
        assert_eq!(img.dimensions(), (3600, 4800));
        // 10 cm is 1181 px, centred, from 5 to 15 cm down.
        assert_eq!(img.get_pixel(1800, 1181), &Rgba([9, 90, 200, 255]));
        assert_eq!(img.get_pixel(1800 - 580, 1181)[3], 255);
        assert_eq!(img.get_pixel(1800 - 600, 1181)[3], 0);
        item.large = true;
        let img = compose(&item, area, &item.color, &mut shelf, DPI).unwrap();
        assert_eq!(img.dimensions(), (4500, 5400), "the Merch by Amazon size");
        let path = shelf.dir.join("out.png");
        write_png(&path, &img, DPI).unwrap();
        let info = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).read_info().unwrap();
        assert_eq!(info.info().pixel_dims.unwrap().xppu, 11811);
        assert!(info.info().srgb.is_some());
        std::fs::remove_dir_all(&shelf.dir).unwrap();
    }

    #[test]
    fn art_at_native_size_survives_pixel_for_pixel() {
        let img = RgbaImage::from_fn(600, 400, |x, y| {
            Rgba([(x % 256) as u8, (y % 256) as u8, ((x * 7 + y) % 256) as u8, if x > 5 { 255 } else { 0 }])
        });
        let (mut shelf, item) = setup("native", &img, 600.0 / DPI * INCH);
        let out = compose(&item, &item.product().areas[0], &item.color, &mut shelf, DPI).unwrap();
        let at = art::trim(&out).unwrap();
        assert_eq!(at, art::trim(&img).unwrap());
        std::fs::remove_dir_all(&shelf.dir).unwrap();
    }

    #[test]
    fn a_quarter_turn_puts_the_top_on_the_right() {
        let img =
            RgbaImage::from_fn(200, 100, |_, y| if y < 50 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) });
        let (mut shelf, mut item) = setup("turn", &img, 10.0);
        item.layers[0].angle = 90.0;
        let out = compose(&item, &item.product().areas[0], &item.color, &mut shelf, 100.0).unwrap();
        let px = 100.0 / INCH;
        let mid = (out.width() / 2, (10.0 * px) as u32);
        assert_eq!(out.get_pixel(mid.0 + 60, mid.1), &Rgba([255, 0, 0, 255]));
        assert_eq!(out.get_pixel(mid.0 - 60, mid.1), &Rgba([0, 0, 255, 255]));
        std::fs::remove_dir_all(&shelf.dir).unwrap();
    }

    #[test]
    fn films_cover_the_design_with_base_choked_and_colours_trapped() {
        // Red beside black on clear.
        let img = RgbaImage::from_fn(300, 200, |x, y| match (x, y) {
            (50..150, 50..150) => Rgba([220, 30, 30, 255]),
            (150..250, 50..150) => Rgba([10, 10, 10, 255]),
            _ => Rgba([0; 4]),
        });
        let on = |f: &Film, x: usize, y: usize| f.bits[y * 38 + x / 8] >> (7 - x % 8) & 1 == 1;
        let dark = films(img.clone(), [20, 25, 40], false, 600.0);
        assert_eq!(dark.len(), 3);
        assert_eq!(dark[0].name, "Underbase white");
        assert!(on(&dark[0], 60, 100) && !on(&dark[0], 51, 100), "base is pulled in");
        assert_eq!(dark[1].ink, [220, 30, 30], "light before dark");
        assert!(on(&dark[1], 151, 100), "red runs under black");
        assert!(!on(&dark[1], 48, 100), "but never onto bare cloth");
        assert!(!on(&dark[2], 149, 100));
        assert_eq!(films(img, [250, 250, 245], false, 600.0).len(), 2, "white shirts need no base");
        let pdf = film_pdf(&dark, 300, vec2(30.48, 40.64), "t");
        let pages = pdf.windows(11).filter(|w| w == b"/Type/Page/").count();
        assert_eq!(pages, 3);
    }

    #[test]
    fn pieces_join_up_where_they_are_sewn() {
        // Colour says where on the artwork a pixel came from.
        let art = RgbaImage::from_fn(256, 256, |x, y| Rgba([x as u8, y as u8, 60, 255]));
        let (mut shelf, mut item) = setup("pieces", &art, 20.0);
        item.wrap(0, [0.0, 0.0, 1.0, 1.0]);
        let cut = pieces(&item, &mut shelf, 20.0).unwrap();
        let mesh = item.product().mesh();
        assert_eq!(cut.len(), mesh.panels.len());
        let px = 20.0 / INCH;
        let seen = |panel: &str, uv: Vec2| {
            let (n, p) = (cut.iter().position(|c| c.0 == panel).unwrap(), mesh.panel(panel).unwrap());
            let at = (uv - p.uv_min * item.scale() + BLEED) * px;
            *cut[n].1.get_pixel(at.x as u32, cut[n].1.height() - 1 - at.y as u32)
        };
        // Just either side of the front of the left armhole.
        for piece in item.pieces(&item.layers[0]).iter().skip(1).take(2) {
            let body = piece.back(vec2(0.0, 0.0));
            let toward = vec2(body.x.signum() * 23.5, 60.0);
            let (a, b) = (seen("front", toward), seen(piece.panel, piece.onto(toward)));
            assert!(a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) < 6), "{}: {a:?} against {b:?}", piece.panel);
        }
        assert_eq!(seen("front", Vec2::ZERO).0[2], 60);
    }

    #[test]
    fn cloth_around_an_all_over_print_takes_the_garment_colour() {
        let (mut shelf, mut item) = setup("cloth", &RgbaImage::from_pixel(40, 40, Rgba([255, 0, 0, 255])), 10.0);
        item.layers[0].method = Method::AllOver;
        let area = &item.product().areas[0];
        assert_eq!(layers(&item, area).count(), 0, "it is not in the box file as well");
        let blue = |(name, img): (String, RgbaImage)| (name, on_colour(&img, [10, 20, 200]));
        let cut: Vec<_> = pieces(&item, &mut shelf, 20.0).unwrap().into_iter().map(blue).collect();
        let front = &cut.iter().find(|c| c.0 == "front").unwrap().1;
        assert_eq!(front.get_pixel(0, 0).0, [10, 20, 200, 255]);
        let red = front.pixels().filter(|p| p.0 == [255, 0, 0, 255]).count() as f32;
        let side = 10.0 * 20.0 / INCH;
        assert!((red / (side * side) - 1.0).abs() < 0.05, "true size: {red}");
        assert!(cut.iter().filter(|c| c.0 != "front").all(|c| c.1.pixels().all(|p| p.0 == [10, 20, 200, 255])));
    }
}
