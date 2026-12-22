//! Reading artwork and getting its pixels ready for the cloth.

use crate::render::Texture;
use image::{DynamicImage, ImageDecoder, RgbaImage};
use moxcms::{ColorProfile, Layout};
use rayon::prelude::*;
use resvg::usvg::{self, FontdbResolver, fontdb};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

/// Formats read without any other program.
pub const NATIVE: &[&str] = &["png", "jpg", "jpeg", "webp", "tif", "tiff", "svg"];

/// Formats read here too, unless a file turns out to need the editor it came from.
pub const TRIED: &[&str] = &["psd", "psb", "ai", "pdf"];

/// Previews are sharp enough at this size; print files always use the full original.
pub const PREVIEW_MAX: u32 = 2400;

pub static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
});

static ENCODE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=u16::MAX)
        .map(|i| {
            let v = f32::from(i) / 65535.0;
            let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0 + 0.5) as u8
        })
        .collect()
});

/// Linear 0..1 to an sRGB byte.
pub fn encode(v: f32) -> u8 {
    ENCODE[(v.clamp(0.0, 1.0) * 65535.0 + 0.5) as usize]
}

pub fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Colours as a screen shows them, from colours as the profile that came with them means them.
/// `None` when the profile is broken or about something else; the numbers are then best left alone.
pub(crate) fn to_srgb(from: &[u8], layout: Layout, profile: &[u8], to: Layout) -> Option<Vec<u8>> {
    let transform = ColorProfile::new_from_slice(profile)
        .ok()?
        .create_transform_8bit(layout, &ColorProfile::new_srgb(), to, Default::default())
        .ok()?;
    let mut out = vec![0; from.len() / layout.channels() * to.channels()];
    transform.transform(from, &mut out).ok()?;
    Some(out)
}

/// Read a file of a `NATIVE` or `TRIED` format. Vector art is drawn `width` pixels across.
pub fn read_native(path: &Path, width: u32) -> Result<RgbaImage, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let read: fn(Vec<u8>, &Path, u32) -> Result<RgbaImage, String> = match extension(path).as_str() {
        "svg" => |data, path, width| read_svg(&data, path.parent(), width),
        "psd" | "psb" => |data, _, _| crate::psd::read(&data),
        "ai" | "pdf" => |data, _, width| read_pdf(data, width),
        _ => return read_picture(path).map_err(|e| format!("{name}: {e}")),
    };
    std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|d| read(d, path, width))
        .map_err(|e| format!("{name}: {e}"))
}

fn read_picture(path: &Path) -> Result<RgbaImage, String> {
    let text = |e: image::ImageError| e.to_string();
    let mut reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(4 << 30); // 20,000 × 20,000 px, the largest file printers accept
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(text)?;
    limits.reserve(decoder.total_bytes()).map_err(text)?;
    let profile = decoder.icc_profile().ok().flatten();
    let mut img = DynamicImage::from_decoder(decoder).map_err(text)?.into_rgba8();
    if let Some(flat) = profile.and_then(|p| to_srgb(&img, Layout::Rgba, &p, Layout::Rgba)) {
        img.copy_from_slice(&flat);
    }
    Ok(img)
}

/// The first page of a PDF, which is also what Illustrator saves unless told not to.
fn read_pdf(data: Vec<u8>, width: u32) -> Result<RgbaImage, String> {
    use hayro::{PixmapSettings, RenderCache, hayro_syntax::Pdf, vello_cpu::peniko::ImageAlphaType};
    let pdf = Pdf::new(data).map_err(|_| {
        "cannot be opened. If it is from Illustrator, save it again with Create PDF Compatible File ticked".to_string()
    })?;
    let page = pdf.pages().first().ok_or("there is no page in it")?;
    let (w, h) = page.render_dimensions();
    let scale = (width.max(1) as f32 / w).min(20_000.0 / h);
    // The sizes are rounded down, so stay clear of the edge.
    let settings = PixmapSettings { x_scale: scale + 0.01 / w, y_scale: scale + 0.01 / h, ..Default::default() };
    let map = hayro::render(page, &RenderCache::new(), &Default::default(), &Default::default(), &settings);
    let (w, h) = (map.width().into(), map.height().into());
    RgbaImage::from_raw(w, h, map.take_rgba8(ImageAlphaType::Alpha))
        .filter(|i| !i.is_empty())
        .ok_or_else(|| "too thin to draw".into())
}

/// The font of the app.
pub static MEDIUM: &[u8] = include_bytes!("../assets/fonts/Barlow-Medium.ttf");
pub static SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Barlow-SemiBold.ttf");

/// Every installed font. Finding them is slow, so only ask for art that has live text.
pub(crate) static INSTALLED: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut all = fontdb::Database::new();
    all.load_system_fonts();
    for own in [MEDIUM, SEMIBOLD] {
        all.load_font_data(own.to_vec()); // so that there is one everywhere
    }
    // macOS has one with a box for every letter there is, which would stand in before any that can write it.
    let boxes: Vec<_> =
        all.faces().filter(|f| f.post_script_name.trim_matches('.') == "LastResort").map(|f| f.id).collect();
    boxes.into_iter().for_each(|id| all.remove_face(id));
    Arc::new(all)
});
static FONTS: LazyLock<FontdbResolver> = LazyLock::new(|| FontdbResolver::new(|| INSTALLED.clone()));

fn has_text(svg: &[u8]) -> bool {
    svg.windows(5).any(|w| w == b"<text")
}

/// Fonts an SVG's live text asks for that this computer does not have, so another is drawn in their place.
pub fn missing_fonts(path: &Path) -> Vec<String> {
    /// Notes what is asked for, and answers as usual.
    struct Watch(Mutex<Vec<String>>);
    impl usvg::FontResolver for Watch {
        fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
            if let Some(usvg::FontFamily::Named(name)) = font.families().first() {
                let wanted = fontdb::Query { families: &[fontdb::Family::Name(name)], ..Default::default() };
                let mut missing = self.0.lock().unwrap();
                if INSTALLED.query(&wanted).is_none() && !missing.contains(name) {
                    missing.push(name.clone());
                }
            }
            FONTS.select_font(font)
        }
        fn select_fallback(&self, c: char, font: &usvg::Font, used: &[usvg::FontKey]) -> Option<usvg::FontKey> {
            FONTS.select_fallback(c, font, used)
        }
        fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
            FONTS.load(key)
        }
    }
    let data = if extension(path) == "svg" { std::fs::read(path).unwrap_or_default() } else { vec![] };
    if !has_text(&data) {
        return vec![];
    }
    let watch = Watch(Mutex::default());
    let resolvers = usvg::Resolvers { font: &watch, ..Default::default() };
    let _ = usvg::Tree::from_data(&data, &usvg::Options::default(), &resolvers);
    std::mem::take(&mut *watch.0.lock().unwrap())
}

/// An SVG with its text laid out. `dir` is where pictures it refers to are looked for.
pub(crate) fn tree(data: &[u8], dir: Option<&Path>) -> Result<usvg::Tree, String> {
    let options = usvg::Options { resources_dir: dir.map(Into::into), ..Default::default() };
    let mut resolvers = usvg::Resolvers::default();
    if has_text(data) {
        resolvers.font = &*FONTS;
    }
    usvg::Tree::from_data(data, &options, &resolvers).map_err(|e| e.to_string())
}

/// Draw an SVG `width` pixels across.
pub fn read_svg(data: &[u8], dir: Option<&Path>, width: u32) -> Result<RgbaImage, String> {
    use resvg::tiny_skia;
    let tree = tree(data, dir)?;
    let size = tree.size();
    let scale = width as f32 / size.width();
    let height = ((size.height() * scale).round() as u32).clamp(1, 20_000);
    let mut map = tiny_skia::Pixmap::new(width.max(1), height).ok_or("too large to draw")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    let (w, h) = (map.width(), map.height());
    let mut data = map.take();
    data.par_chunks_exact_mut(4).with_min_len(4096).filter(|p| p[3] > 0 && p[3] < 255).for_each(|p| {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * 255 + a / 2) / a).min(255) as u8;
        }
    });
    Ok(RgbaImage::from_raw(w, h, data).expect("same size"))
}

/// Crop away fully transparent margins. `None` when nothing is visible.
pub fn trim(img: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (y, row) in img.as_raw().chunks_exact(w as usize * 4).enumerate() {
        let mut seen = row.chunks_exact(4).enumerate().filter(|(_, p)| p[3] > 0).map(|(x, _)| x as u32);
        if let Some(first) = seen.next() {
            let last = seen.next_back().unwrap_or(first);
            (x0, x1) = (x0.min(first), x1.max(last));
            (y0, y1) = (y0.min(y as u32), y as u32);
        }
    }
    (x0 <= x1 && y0 <= y1).then(|| image::imageops::crop_imm(img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image())
}

/// Shrink to fit `max` on the longer side, averaging in linear light with alpha weighting.
pub fn fit(img: &RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img.clone();
    }
    let k = f64::from(max) / f64::from(w.max(h));
    resize(img, ((f64::from(w) * k).round() as u32).max(1), ((f64::from(h) * k).round() as u32).max(1))
}

/// Area-average when shrinking, bilinear when growing; never bleeds colour out of transparent pixels.
pub fn resize(img: &RgbaImage, nw: u32, nh: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if (w, h) == (nw, nh) {
        return img.clone();
    }
    // Weights of the source pixels under each destination pixel, one axis at a time.
    let spans = |from: u32, to: u32| -> Vec<(usize, Vec<f32>)> {
        let ratio = from as f32 / to as f32;
        let reach = ratio.max(1.0);
        (0..to)
            .map(|i| {
                let mid = (i as f32 + 0.5) * ratio;
                let first = (mid - reach).floor().max(0.0) as usize;
                let last = ((mid + reach).ceil() as usize).min(from as usize);
                let mut k: Vec<f32> =
                    (first..last).map(|x| (1.0 - ((x as f32 + 0.5 - mid) / reach).abs()).max(0.0)).collect();
                let sum: f32 = k.iter().sum();
                k.iter_mut().for_each(|v| *v /= sum.max(1e-9));
                (first, k)
            })
            .collect()
    };
    let (cols, rows) = (spans(w, nw), spans(h, nh));
    let lin = &*LINEAR;
    let mut wide = vec![[0.0_f32; 4]; nw as usize * h as usize];
    wide.par_chunks_exact_mut(nw as usize).zip(img.as_raw().par_chunks_exact(w as usize * 4)).for_each(|(out, src)| {
        for (o, (first, k)) in out.iter_mut().zip(&cols) {
            for (p, k) in src[first * 4..].chunks_exact(4).zip(k) {
                let a = f32::from(p[3]) / 255.0 * k;
                for c in 0..3 {
                    o[c] += lin[p[c] as usize] * a;
                }
                o[3] += a;
            }
        }
    });
    let mut out = RgbaImage::new(nw, nh);
    out.par_chunks_exact_mut(nw as usize * 4).zip(&rows).for_each(|(line, (first, k))| {
        for (x, px) in line.chunks_exact_mut(4).enumerate() {
            let mut s = [0.0_f32; 4];
            for (j, k) in k.iter().enumerate() {
                let p = wide[(first + j) * nw as usize + x];
                for c in 0..4 {
                    s[c] += p[c] * k;
                }
            }
            if s[3] > 0.0 {
                for c in 0..3 {
                    px[c] = encode(s[c] / s[3]);
                }
                px[3] = (s[3] * 255.0 + 0.5) as u8;
            }
        }
    });
    out
}

/// Premultiply in linear light and build mipmaps, as the renderer samples them.
pub fn texture(img: &RgbaImage) -> Texture {
    let lin = &*LINEAR;
    let (mut w, mut h) = img.dimensions();
    let mut top = img.as_raw().clone();
    top.par_chunks_mut(4096).for_each(|chunk| {
        for p in chunk.chunks_exact_mut(4).filter(|p| p[3] < 255) {
            let a = f32::from(p[3]) / 255.0;
            for c in 0..3 {
                p[c] = encode(lin[p[c] as usize] * a);
            }
        }
    });
    let mut levels = vec![(w, h, top)];
    while w.max(h) > 1 {
        let (pw, ph) = (w as usize, h as usize);
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
        let prev = &levels.last().unwrap().2;
        let mut next = vec![0_u8; (w * h * 4) as usize];
        next.par_chunks_exact_mut(w as usize * 4).enumerate().for_each(|(y, line)| {
            let rows = [(y * 2).min(ph - 1), (y * 2 + 1).min(ph - 1)];
            for (x, px) in line.chunks_exact_mut(4).enumerate() {
                let cols = [(x * 2).min(pw - 1), (x * 2 + 1).min(pw - 1)];
                let mut s = [0.0_f32; 4];
                for r in rows {
                    for c in cols {
                        let p = &prev[(r * pw + c) * 4..][..4];
                        for i in 0..3 {
                            s[i] += lin[p[i] as usize];
                        }
                        s[3] += f32::from(p[3]);
                    }
                }
                for i in 0..3 {
                    px[i] = encode(s[i] / 4.0);
                }
                px[3] = (s[3] / 4.0 + 0.5) as u8;
            }
        });
        levels.push((w, h, next));
    }
    Texture { levels }
}

/// Undo [`texture`]'s premultiplication for images rendered on transparency.
pub fn unpremultiply(data: &mut [u8]) {
    let lin = &*LINEAR;
    data.par_chunks_mut(4096).for_each(|chunk| {
        for p in chunk.chunks_exact_mut(4).filter(|p| p[3] > 0 && p[3] < 255) {
            let a = f32::from(p[3]) / 255.0;
            for c in 0..3 {
                p[c] = encode(lin[p[c] as usize] / a);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn fonts_this_computer_lacks_are_named() {
        let file = std::env::temp_dir().join(format!("platen-font-{}.svg", std::process::id()));
        let svg = |family: &str| {
            let text = format!(r#"<g><text y="20" font-family="{family}">Hi</text></g>"#);
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="30">{text}{text}</svg>"#)
        };
        std::fs::write(&file, svg("No Such Font, Arial")).unwrap();
        assert_eq!(missing_fonts(&file), ["No Such Font"]);
        std::fs::write(&file, svg("sans-serif")).unwrap();
        assert!(missing_fonts(&file).is_empty());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn the_sample_needs_no_fonts() {
        assert!(!has_text(crate::project::SAMPLE.1), "it would look different on every computer");
    }

    #[test]
    fn encoding_is_the_inverse_of_decoding() {
        for i in 0..=255_u8 {
            assert_eq!(encode(LINEAR[i as usize]), i);
        }
    }

    #[test]
    fn trimming_keeps_exactly_the_visible_part() {
        let mut img = RgbaImage::new(40, 30);
        assert!(trim(&img).is_none());
        img.put_pixel(5, 7, Rgba([1, 2, 3, 255]));
        assert_eq!(trim(&img).unwrap().dimensions(), (1, 1));
        img.put_pixel(20, 28, Rgba([9, 9, 9, 1]));
        assert_eq!(trim(&img).unwrap().dimensions(), (16, 22));
    }

    /// Red art on clear must shrink to red, not to a dark or white fringe.
    #[test]
    fn resizing_does_not_pull_colour_from_clear_pixels() {
        let img = RgbaImage::from_fn(64, 64, |x, _| if x < 33 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 255, 0, 0]) });
        for p in resize(&img, 15, 15).pixels().chain(resize(&img, 150, 150).pixels()) {
            assert!(p[3] == 0 || (p[0] >= 254 && p[1] == 0), "{p:?}");
        }
        assert_eq!(resize(&img, 64, 64), img);
        assert_eq!(fit(&img, 32).dimensions(), (32, 32));
    }

    #[test]
    fn mipmaps_end_at_the_average() {
        let img = RgbaImage::from_fn(8, 8, |x, y| if (x + y) % 2 == 0 { Rgba([255; 4]) } else { Rgba([0, 0, 0, 255]) });
        let t = texture(&img);
        assert_eq!(t.levels.len(), 4);
        // Half the light, not half the sRGB value.
        assert_eq!(t.levels[3].2, vec![188, 188, 188, 255]);
    }

    #[test]
    fn svg_draws_at_the_asked_width() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#f00"/></svg>"##;
        let img = read_svg(svg, None, 200).unwrap();
        assert_eq!(img.dimensions(), (200, 100));
        assert_eq!(img.get_pixel(50, 50).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(150, 50).0[3], 0);
    }

    #[test]
    fn the_page_of_a_pdf_is_drawn_and_stays_clear_around_the_art() {
        use crate::pdf::{Page, Pdf};
        let (mut pdf, mut page) = (Pdf::default(), Page::new(30.0, 40.0));
        page.rect(0.0, 0.0, 15.0, 20.0, Some([200, 20, 30]), None);
        pdf.page(page);
        let dir = std::env::temp_dir().join(format!("platen-test-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("made in Illustrator.ai");
        std::fs::write(&path, pdf.finish()).unwrap();
        for width in [600, 2400] {
            let img = read_native(&path, width).unwrap();
            assert_eq!(img.dimensions(), (width, width * 4 / 3));
            assert_eq!(img.get_pixel(width / 4, width / 4).0, [200, 20, 30, 255]);
            assert_eq!(img.get_pixel(width * 3 / 4, width).0[3], 0);
        }
        std::fs::write(&path, "%!PS-Adobe-3.0").unwrap();
        assert!(read_native(&path, 600).unwrap_err().contains("PDF Compatible"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn colours_come_out_as_their_profile_means_them() {
        let mut other = ColorProfile::new_display_p3();
        let px = [200, 60, 40, 128];
        let shown = to_srgb(&px, Layout::Rgba, &other.encode().unwrap(), Layout::Rgba).unwrap();
        assert!(shown[0] > 208 && shown[1] < 55, "the same numbers mean a stronger red there: {shown:?}");
        assert_eq!(shown[3], 128);
        other = ColorProfile::new_srgb();
        assert_eq!(to_srgb(&px, Layout::Rgba, &other.encode().unwrap(), Layout::Rgba).unwrap(), px);
        assert!(to_srgb(&px, Layout::Rgba, b"no profile", Layout::Rgba).is_none());
    }
}
