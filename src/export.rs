//! Everything that leaves Platen: mockups, print files, films and the spec sheet.

use crate::art;
use crate::dxf;
use crate::mesh::Panel;
use crate::model;
use crate::order;
use crate::paper;
use crate::pdf::{Page, Pdf};
use crate::prep;
use crate::print::{self, hex};
use crate::products::{Area, INCH, Method, Product};
use crate::project::{Dye, Item, Layer, Project, scene};
use crate::render::{Camera, Renderer, Scene};
use crate::sew::body::Form;
use crate::sew::design::Design;
use crate::sew::{blocks, live};
use crate::shelf::{Art, Shelf, id};
use crate::spin;
use glam::vec2;
use image::{RgbImage, RgbaImage};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub mockups: bool,
    pub prints: bool,
    pub films: bool,
    pub spec: bool,
    /// Every product to turn round, for people without Platen.
    pub spin: bool,
    /// What it takes to cut and sew the garments that have a pattern.
    pub patterns: bool,
    /// Pixels a side for mockups.
    pub size: u32,
    /// How tall mockups are for their width: 1 is square, 1.25 suits a post and 16/9 a phone.
    pub tall: f32,
    /// Mockups on transparency instead of the backdrop.
    pub clear: bool,
    /// Mockups in the light of a studio, which takes a little longer.
    pub photo: bool,
    /// A mockup of every garment on somebody as well. It has to be sewn for that first.
    pub worn: bool,
}

impl Default for Want {
    fn default() -> Self {
        Self {
            mockups: true,
            prints: true,
            films: true,
            spec: true,
            spin: true,
            patterns: true,
            size: 2000,
            tall: 1.0,
            clear: false,
            photo: true,
            worn: false,
        }
    }
}

/// The angles worth showing: every side with art on it, and one three-quarter view.
pub fn shots(item: &Item) -> Vec<(String, Camera)> {
    let product = item.product();
    let used = |a: &&Area| item.layers.iter().any(|l| !l.hidden && l.area == a.name);
    let mut out: Vec<(String, Camera)> = vec![];
    for a in product.areas.iter().filter(used) {
        // Two areas seen from the same side need only one picture.
        if !out.iter().any(|(_, c)| c.yaw == a.yaw && c.pitch == a.pitch) {
            out.push((a.name.into(), Camera { yaw: a.yaw, pitch: a.pitch, ..Default::default() }));
        }
    }
    if out.is_empty() {
        let a = &product.areas[0];
        out.push((a.name.into(), Camera { yaw: a.yaw, pitch: a.pitch, ..Default::default() }));
    }
    let first = out[0].1;
    let turn = if product.is_cloth() { 0.55 } else { -0.5 };
    out.push(("Angle".into(), Camera { yaw: first.yaw + turn, pitch: 0.12, ..Default::default() }));
    out
}

/// The shape of a die-cut sticker, from everything printed on it.
pub fn sticker_cut(item: &Item, art: impl Fn(&Layer) -> Option<std::sync::Arc<Art>>) -> RgbaImage {
    const SIDE: f32 = 14.0; // the sheet in cloth.wgsl
    const PX: f32 = 1024.0 / SIDE;
    let area = &item.product().areas[0];
    let mut sheet = RgbaImage::new(1024, 1024);
    for l in print::layers(item, area) {
        let Some(known) = art(l) else { continue };
        let w = ((l.width * PX).round() as u32).clamp(1, 4096);
        let img = art::resize(&known.image, w, ((w as f32 * l.aspect).round() as u32).clamp(1, 4096));
        let moved = Layer { y: l.y + SIDE / 2.0 - area.top.y, ..l.clone() };
        print::over(&mut sheet, &print::stamp(&l.facing(img), &moved, (1024, 1024), PX));
    }
    prep::die_cut(&sheet, 0.25 * PX)
}

/// A scene with its textures loaded.
pub fn dressed(r: &mut Renderer, shelf: &mut Shelf, item: &Item, dye: &Dye, camera: Camera) -> Result<Scene, String> {
    let keys = shelf.dress(r, item, dye)?;
    let mut s = scene(item, camera, |l| keys.get(&id(l)).copied());
    (s.color, s.heather) = (dye.rgb, dye.heather);
    if item.product().id == "sticker" && !s.decals.is_empty() {
        for l in &item.layers {
            shelf.get(&l.file)?;
        }
        let cut = sticker_cut(item, |l| shelf.known(&l.file));
        let key = 1; // one cut at a time
        r.set_art(key, &art::texture(&cut));
        s.cut = Some(key);
    }
    Ok(s)
}

/// A photograph if one is wanted and there is a graphics card to take it with.
pub fn picture(r: &mut Renderer, s: &Scene, width: u32, height: u32, photo: bool) -> Result<RgbaImage, String> {
    if photo && r.is_quick() { r.photo(s, width, height) } else { r.image(s, width, height) }
}

/// Write everything asked for into `out`. `step` hears how far along it is and may stop it.
pub fn run(
    project: &Project,
    shelf: &mut Shelf,
    r: &mut Renderer,
    want: Want,
    out: &Path,
    step: &mut dyn FnMut(f32, &str) -> bool,
) -> Result<Vec<PathBuf>, String> {
    let items: Vec<&Item> = project.items.iter().filter(|i| i.layers.iter().any(|l| !l.hidden)).collect();
    let cut = |i: &&Item| want.patterns && i.own.as_ref().is_some_and(|o| o.design.is_some());
    let sewn: Vec<&Item> = project.items.iter().filter(cut).collect();
    if items.is_empty() && sewn.is_empty() {
        return Err("There is no artwork to export yet".into());
    }
    let sheet = want.spec && !items.is_empty();
    let mut total = usize::from(sheet) + sewn.len();
    for i in &items {
        let areas = i.product().areas.iter().filter(|a| print::layers(i, a).next().is_some()).count();
        total += i.lineup.len() * shots(i).len() * usize::from(want.mockups);
        total += i.lineup.len() * usize::from(want.mockups && want.worn && wearable(i).is_some());
        total += (i.lineup.len() + 1) * usize::from(want.spin);
        total += areas * (usize::from(want.prints) + usize::from(want.films));
        total += i.lineup.len() * usize::from(want.prints && print::all_over(i).next().is_some());
    }
    let mut files = vec![];
    let mut done = 0;
    let mut tick = |what: &str| {
        done += 1;
        if step((done - 1) as f32 / total as f32, what) { Ok(()) } else { Err("Export stopped".to_string()) }
    };
    let folder = |name: &str| -> Result<PathBuf, String> {
        let dir = out.join(name);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        Ok(dir)
    };
    // Compressing takes longer than drawing, so it is shared out, a few pictures at a time.
    let mut drawn: Vec<(PathBuf, RgbaImage)> = vec![];
    let write = |drawn: &mut Vec<(PathBuf, RgbaImage)>| {
        drawn.par_drain(..).try_for_each(|(path, img)| print::write_png(&path, &img, 144.0))
    };
    for item in items {
        let product = item.product();
        if want.mockups {
            let dir = folder("Mockups")?;
            for dye in &item.lineup {
                r.keep_art(|_| false); // one colour's textures at a time is plenty
                for (name, camera) in shots(item) {
                    let title = format!("{} - {} - {name}", product.name, dye.name);
                    tick(&title)?;
                    let mut s = dressed(r, shelf, item, dye, camera)?;
                    s.backdrop = (!want.clear).then_some(project.backdrop);
                    let path = dir.join(file_name(&title, "png"));
                    let tall = (want.size as f32 * want.tall).round() as u32;
                    drawn.push((path.clone(), picture(r, &s, want.size, tall, want.photo)?));
                    files.push(path);
                    if drawn.len() >= 8 {
                        write(&mut drawn)?;
                    }
                }
            }
        }
        if want.mockups
            && want.worn
            && let Some(design) = wearable(item)
        {
            let dir = folder("Mockups")?;
            let mut on = None; // sewn once, for all colours
            for dye in &item.lineup {
                let title = format!("{} - {} - Worn", product.name, dye.name);
                tick(&title)?;
                let look = match &on {
                    Some(look) => Arc::clone(look),
                    None => on.insert(Arc::new(live::worn(&design, live::FINE)?)).clone(),
                };
                r.keep_art(|_| false);
                let path = dir.join(file_name(&title, "png"));
                let mut s = dressed(r, shelf, item, dye, shots(item)[0].1)?;
                (s.backdrop, s.live) = ((!want.clear).then_some(project.backdrop), Some(look));
                let tall = (want.size as f32 * want.tall).round() as u32;
                drawn.push((path.clone(), picture(r, &s, want.size, tall, want.photo)?));
                files.push(path);
                if drawn.len() >= 8 {
                    write(&mut drawn)?;
                }
            }
        }
        if want.mockups && item.lineup.len() > 1 {
            let path = folder("Mockups")?.join(file_name(&format!("{} - Every colour", product.name), "png"));
            let side = (want.size / 2).max(200);
            let sheet = lineup_sheet(r, shelf, item, shots(item)[0].1, project.backdrop, side, want.photo)?;
            drawn.push((path.clone(), sheet));
            files.push(path);
        }
        write(&mut drawn)?;
        if want.spin {
            let mut colours = vec![];
            for dye in &item.lineup {
                tick(&format!("{} in {}, all the way round", product.name, dye.name))?;
                r.keep_art(|_| false);
                colours.push((dye, spin::round(r, shelf, item, dye, project.backdrop)?));
            }
            tick(&format!("{} to turn round", product.name))?;
            let dir = folder("To share")?;
            let what = product.name.to_lowercase();
            let said = project.name.to_lowercase().contains(&what);
            let title = if said { project.name.clone() } else { format!("{}, {what}", project.name) };
            let page = spin::page(&title, project.backdrop, &colours);
            files.push(write_file(&dir.join(file_name(product.name, "html")), page.into_bytes())?);
            let shown = colours.iter().find(|c| *c.0 == item.color).or(colours.first());
            if let Some((_, shots)) = shown {
                files.push(write_file(&dir.join(file_name(product.name, "gif")), spin::moving(shots)?)?);
            }
        }
        if want.prints && print::all_over(item).next().is_some() {
            let dir = folder("Print files")?;
            let title = format!("{} {}", product.name, item.size);
            let cut = print::pieces(item, shelf, print::CLOTH_DPI)?;
            // Artwork that hides the cloth completely is the same file for every colour.
            let bare = cut.par_iter().any(|(_, img)| img.pixels().any(|p| p[3] < 255));
            for (suffix, dye) in runs(item, |d| if bare { hex(d.rgb) } else { String::new() }) {
                tick(&format!("{title}{suffix}, piece by piece"))?;
                let name = |p: &str| dir.join(file_name(&format!("{title} - {p} piece{suffix}"), "png"));
                cut.par_iter().try_for_each(|(p, img)| {
                    print::write_png(&name(p), &print::on_colour(img, dye.rgb), print::CLOTH_DPI)
                })?;
                files.extend(cut.iter().map(|(p, _)| name(p)));
            }
        }
        for area in product.areas {
            if print::layers(item, area).next().is_none() {
                continue;
            }
            let title = format!("{} - {}", product.name, area.name);
            if want.prints {
                tick(&format!("{title} print file"))?;
                let dir = folder("Print files")?;
                // One file does for every colour, unless the garment is meant to show through.
                let through = print::layers(item, area).any(|l| l.prep.knockout);
                for (suffix, dye) in runs(item, |d| if through { hex(d.rgb) } else { String::new() }) {
                    let path = dir.join(file_name(&format!("{title}{suffix}"), "png"));
                    print::write_png(&path, &print::compose(item, area, dye, shelf, print::DPI)?, print::DPI)?;
                    files.push(path);
                }
            }
            if want.films {
                tick(&format!("{title} films"))?;
                if !print::layers(item, area).any(|l| l.method == Method::Screen) {
                    continue;
                }
                let dir = folder("Films")?;
                let through = print::layers(item, area).any(|l| l.prep.knockout);
                let kind = |d: &Dye| {
                    if through { hex(d.rgb) } else { print::needs_underbase(d.rgb).to_string() }
                };
                for (suffix, dye) in runs(item, kind) {
                    let about = format!("{} - {title}{suffix}", project.name);
                    if let Some((_, pdf)) = print::film_set(item, area, dye, shelf, &about)? {
                        let path = dir.join(file_name(&format!("{title}{suffix}"), "pdf"));
                        std::fs::write(&path, pdf).map_err(|e| format!("{}: {e}", path.display()))?;
                        files.push(path);
                    }
                }
            }
        }
    }
    for item in sewn {
        tick(&format!("{} pattern", item.product().name))?;
        files.extend(pattern(item, &out.join("Patterns"))?);
    }
    if sheet {
        tick("Spec sheet")?;
        std::fs::create_dir_all(out).map_err(|e| format!("Could not create {}: {e}", out.display()))?;
        let path = out.join("Spec sheet.pdf");
        std::fs::write(&path, spec(project, shelf, r)?).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(path);
    }
    step(1.0, "Done");
    Ok(files)
}

/// Garment colours that can share a file, and how to name it: nothing when all of them do.
fn runs(item: &Item, kind: impl Fn(&Dye) -> String) -> Vec<(String, &Dye)> {
    let mut groups: Vec<(String, Vec<&Dye>)> = vec![];
    for d in &item.lineup {
        let k = kind(d);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(d),
            None => groups.push((k, vec![d])),
        }
    }
    let one = groups.len() == 1;
    groups
        .into_iter()
        .map(|(_, d)| {
            let names: Vec<&str> = d.iter().map(|d| d.name.as_str()).collect();
            let more = if names.len() > 3 { format!(" +{}", names.len() - 3) } else { String::new() };
            (if one { String::new() } else { format!(" - on {}{more}", names[..names.len().min(3)].join(", ")) }, d[0])
        })
        .collect()
}

/// A name every file system accepts.
pub fn file_name(title: &str, ext: &str) -> String {
    let safe: String =
        title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    format!("{}.{ext}", safe.trim_matches([' ', '.']))
}

/// The pattern of a garment of one's own: for a cutting machine, for a printer at home, laid out on cloth, and in 3D.
pub fn pattern(item: &Item, out: &Path) -> Result<Vec<PathBuf>, String> {
    let design = item.own.as_ref().and_then(|o| o.design.as_ref()).ok_or("This product has no pattern")?;
    let (product, size) = (item.product(), item.product().size_index(&item.size));
    let sizes: Vec<usize> = (0..design.sizes.len()).collect();
    let (name, of) = (product.name, &design.sizes[size.min(sizes.len() - 1)]);
    let (mesh, tint) = (product.mesh(), |p: &Panel| product.tint(p.name).unwrap_or(item.color.rgb));
    let (obj, mtl) = model::obj(&mesh, tint, &file_name(name, "mtl"));
    let mut files = vec![
        (name.to_string(), "dxf", dxf::write(design, &sizes, name).into_bytes()),
        (format!("{name} to print at home in {of}"), "pdf", paper::sheets(design, size, name)),
        (name.to_string(), "glb", model::glb(&mesh, tint, None)),
        (name.to_string(), "usda", model::usd(&mesh, tint, name).into_bytes()),
        (name.to_string(), "obj", obj.into_bytes()),
        (name.to_string(), "mtl", mtl.into_bytes()),
    ];
    for cut in paper::lay(design, &[size], paper::BOLT) {
        let stem = format!("{name} cut from {} in {of}", design.fabrics[cut.fabric].name);
        files.push((stem, "svg", paper::svg(design, &cut).into_bytes()));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("Could not create {}: {e}", out.display()))?;
    files.into_iter().map(|(stem, ext, data)| write_file(&out.join(file_name(&stem, ext)), data)).collect()
}

fn write_file(path: &Path, data: Vec<u8>) -> Result<PathBuf, String> {
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.into())
}

/// The pattern of a garment that somebody can wear, in the size on show.
pub fn wearable(item: &Item) -> Option<Arc<Design>> {
    let design = match &item.own {
        Some(o) => o.design.clone()?,
        None => Arc::new(blocks::start(blocks::of(item.product().id)?)?),
    };
    let size = design.sizes.iter().position(|s| *s == item.size).unwrap_or(design.base);
    (design.body.form == Form::Person).then(|| Arc::new(design.sized(size)))
}

/// The garment on somebody who walks, as a .glb that goes round and round. It has to be sewn and worn for it first.
pub fn walk(item: &Item, out: &Path) -> Result<PathBuf, String> {
    let design = item.own.as_ref().and_then(|o| o.design.as_ref()).ok_or("This product has no pattern")?;
    if design.body.form != Form::Person {
        return Err("Nobody wears it, so it cannot walk".into());
    }
    let product = item.product();
    let sized = Arc::new(design.sized(product.size_index(&item.size).min(design.sizes.len() - 1)));
    let walk = live::walk(&sized, STRIDE.0, STRIDE.1)?;
    let mesh = model::glb(&walk.mesh, |p| product.tint(p.name).unwrap_or(item.color.rgb), Some(&walk));
    std::fs::create_dir_all(out).map_err(|e| format!("Could not create {}: {e}", out.display()))?;
    write_file(&out.join(file_name(&format!("{} walking", product.name), "glb")), mesh)
}

/// How finely a walk is sewn, cm, and how many shapes one round of it takes.
const STRIDE: (f32, usize) = (1.6, 24);

fn cm(v: f32) -> String {
    format!("{v:.1}")
}

fn inch(v: f32) -> String {
    format!("{:.2}", v / INCH)
}

/// Where a print goes, in the words a press operator measures by.
pub fn position(item: &Item, layer: &Layer, visible: [f32; 4]) -> String {
    let product = item.product();
    let Some(area) = product.area(&layer.area) else {
        return String::new();
    };
    let (c, half, _) = layer.outline(visible, area.top * item.scale());
    let side = if c.x.abs() < 0.15 {
        "centred".to_string()
    } else {
        // On the front, the wearer's left is the viewer's right.
        let wearer = product.is_cloth() && matches!(area.panel, "front" | "back");
        let left = (c.x < 0.0) != (wearer && area.panel == "front");
        let whose = if wearer { "wearer’s " } else { "" };
        format!("{} cm to {whose}{}", cm(c.x.abs()), if left { "left" } else { "right" })
    };
    let top = c.y + half.y;
    match collar(product, area).map(|y| y * item.scale().y - top) {
        Some(d) if !area.inside => {
            format!("{} cm {} collar, {side}", cm(d.abs()), if d < 0.0 { "above" } else { "below" })
        }
        _ => format!("{} cm below top of area, {side}", cm(area.top.y * item.scale().y - top)),
    }
}

/// Height of the neckline at the middle of a body panel.
pub fn collar(product: &Product, area: &Area) -> Option<f32> {
    if !matches!(product.id, "tee" | "long" | "crew" | "hoodie") || !matches!(area.panel, "front" | "back") {
        return None;
    }
    let mesh = product.mesh();
    let range = mesh.panel(area.panel)?.indices.clone();
    mesh.indices[range.start as usize..range.end as usize]
        .iter()
        .map(|i| mesh.vertices[*i as usize].uv)
        .filter(|uv| uv.x.abs() < 1.2)
        .map(|uv| uv.y)
        .reduce(f32::max)
}

const INK: [u8; 3] = [28, 27, 26];
const GREY: [u8; 3] = [112, 108, 102];
const RULE: [u8; 3] = [205, 200, 192];

/// A sheet a print shop can quote and print from. A4 on its side, one or more pages a product.
pub fn spec(project: &Project, shelf: &mut Shelf, r: &mut Renderer) -> Result<Vec<u8>, String> {
    const L: f32 = 1.5;
    const R: f32 = 28.2;
    let mut pdf = Pdf::default();
    for item in project.items.iter().filter(|i| i.layers.iter().any(|l| !l.hidden)) {
        let product = item.product();
        let head = |p: &mut Page, more: &str| {
            p.text(L, 1.95, 20.0, true, INK, &project.name);
            p.text(L, 2.6, 10.0, false, GREY, &format!("{}, {}{more}", product.name, product.blank));
            p.line((L, 2.95), (R, 2.95), 0.5, RULE);
            p.text(L, 20.4, 7.5, false, GREY, "Print sizes are the same on every garment size. All measurements are to the visible edge of the artwork.");
        };
        let mut page = Page::new(29.7, 21.0);
        head(&mut page, "");
        for (n, (name, camera)) in shots(item).into_iter().take(3).enumerate() {
            let mut s = dressed(r, shelf, item, &item.color, camera)?;
            s.backdrop = Some([240, 238, 233]);
            let img = pdf.picture(&image::DynamicImage::ImageRgba8(r.image(&s, 1100, 1100)?).into_rgb8());
            let x = L + n as f32 * 7.0;
            page.image(img, x, 3.3, 6.8, 6.8, INK);
            page.text(x, 10.5, 8.0, false, GREY, &name);
        }
        let x = 22.8;
        page.text(x, 3.7, 8.0, true, INK, "Garment colours");
        for (n, d) in item.lineup.iter().enumerate() {
            let (x, y) = (x + (n / 11) as f32 * 2.8, 4.05 + (n % 11) as f32 * 0.58);
            if n < 22 {
                page.rect(x, y, 0.4, 0.4, Some(d.rgb), Some(RULE));
                page.text(x + 0.55, y + 0.3, 8.0, false, INK, &d.name);
            }
        }
        if product.sizes.len() > 1 {
            let names: Vec<&str> = product.sizes.iter().map(|s| s.name).collect();
            page.text(x, 10.5, 8.0, false, GREY, &format!("Sizes {}", names.join(", ")));
        }
        let columns = [
            (L, "Artwork"),
            (4.6, "Placement"),
            (8.0, "Printed size"),
            (12.2, "Position"),
            (19.6, "Method"),
            (23.0, "Inks"),
        ];
        let table = |p: &mut Page, y: f32| {
            for (x, t) in columns {
                p.text(x, y, 8.0, true, INK, t);
            }
            p.line((L, y + 0.2), (R, y + 0.2), 0.5, INK);
        };
        let mut y = 11.5;
        table(&mut page, y);
        y += 0.4;
        for l in product.areas.iter().flat_map(|a| print::layers(item, a)).chain(print::all_over(item)) {
            if y > 17.9 {
                pdf.page(std::mem::replace(&mut page, Page::new(29.7, 21.0)));
                head(&mut page, ", continued");
                y = 3.8;
                table(&mut page, y);
                y += 0.4;
            }
            let known = shelf.get(&l.file)?;
            let seen = known.study.visible;
            let size = l.drawn(seen);
            let (thumb, w, h) = swatch(&known.image, seen, item.ground(&item.color));
            let thumb = pdf.picture(&thumb);
            page.image(thumb, L, y, w, h, INK);
            let mid = y + 0.75;
            page.text(columns[1].0, mid, 9.0, true, INK, &l.area);
            page.text(columns[2].0, mid, 9.0, false, INK, &format!("{} × {} cm", cm(size.x), cm(size.y)));
            page.text(columns[2].0, mid + 0.45, 8.0, false, GREY, &format!("{} × {} in", inch(size.x), inch(size.y)));
            page.text(columns[3].0, mid, 9.0, false, INK, &position(item, l, seen));
            if l.flip {
                page.text(columns[1].0, mid + 0.45, 8.0, false, GREY, "mirrored");
            }
            if l.angle.abs() > 0.05 {
                page.text(columns[3].0, mid + 0.45, 8.0, false, GREY, &format!("turned {:.1}°", l.angle));
            }
            page.text(columns[4].0, mid, 9.0, false, INK, l.method.name());
            if l.prep.knockout {
                page.text(columns[4].0, mid + 0.45, 8.0, false, GREY, "garment shows through");
            }
            let prep = l.prep_for(&known.study);
            let inks: Vec<[u8; 3]> = match l.method {
                Method::Screen => {
                    known.palette(l).iter().enumerate().map(|(i, c)| *prep.swaps.get(&(i as u8)).unwrap_or(c)).collect()
                }
                Method::Embroidery => known.study.histogram.palette(known.study.inks_needed),
                _ => vec![],
            };
            if inks.is_empty() {
                page.text(columns[5].0, mid, 9.0, false, INK, "Full colour");
            }
            for (n, c) in inks.iter().take(8).enumerate() {
                let (x, y) = (columns[5].0 + (n / 4) as f32 * 2.5, y + 0.15 + (n % 4) as f32 * 0.46);
                page.rect(x, y, 0.36, 0.36, Some(*c), Some(RULE));
                page.text(x + 0.5, y + 0.28, 8.0, false, INK, &hex(*c));
            }
            y += 2.2;
            page.line((L, y - 0.12), (R, y - 0.12), 0.3, RULE);
        }
        pdf.page(page);
        if order::pieces(item) > 0 {
            let mut page = Page::new(29.7, 21.0);
            head(&mut page, ", how many");
            let sizes = product.sizes;
            // Sizes first, then the sum of each colour.
            let at = |n: usize| 8.0 + n as f32 * (19.0 / (sizes.len() + 1) as f32).min(2.6);
            let row = |p: &mut Page, y: f32, name: &str, bold: bool, cell: &dyn Fn(usize) -> String| {
                p.text(L, y, 9.0, bold, INK, name);
                (0..=sizes.len()).for_each(|n| p.text(at(n), y, 9.0, bold, INK, &cell(n)));
                p.line((L, y + 0.2), (R, y + 0.2), 0.3, RULE);
            };
            row(&mut page, 3.8, "Garment colour", true, &|n| sizes.get(n).map_or("Total", |s| s.name).into());
            let ordered = |d: &Dye, n: usize| match sizes.get(n) {
                Some(s) => item.order.of(&d.name, s.name),
                None => sizes.iter().map(|s| item.order.of(&d.name, s.name)).sum(),
            };
            let mut y = 4.5;
            let wanted: Vec<&Dye> = item.lineup.iter().filter(|d| ordered(d, sizes.len()) > 0).collect();
            for d in &wanted {
                if y > 18.8 {
                    pdf.page(std::mem::replace(&mut page, Page::new(29.7, 21.0)));
                    head(&mut page, ", how many, continued");
                    y = 3.8;
                }
                row(&mut page, y, &d.name, false, &|n| ordered(d, n).to_string());
                y += 0.6;
            }
            row(&mut page, y + 0.1, "Total", true, &|n| wanted.iter().map(|d| ordered(d, n)).sum::<u32>().to_string());
            pdf.page(page);
        }
    }
    Ok(pdf.finish())
}

/// The drawn part of the art on its garment colour, at most 2.8 × 1.9 cm.
fn swatch(img: &RgbaImage, v: [f32; 4], cloth: [u8; 3]) -> (RgbImage, f32, f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x, y) = ((v[0] * w) as u32, (v[1] * h) as u32);
    let part =
        image::imageops::crop_imm(img, x, y, (((v[2] - v[0]) * w) as u32).max(1), (((v[3] - v[1]) * h) as u32).max(1));
    let small = art::fit(&part.to_image(), 420);
    let mut out = RgbImage::from_pixel(small.width() + 24, small.height() + 24, image::Rgb(cloth));
    for (x, y, p) in small.enumerate_pixels() {
        let a = f32::from(p[3]) / 255.0;
        let q = out.get_pixel_mut(x + 12, y + 12);
        for c in 0..3 {
            q[c] = art::encode(art::LINEAR[p[c] as usize] * a + art::LINEAR[cloth[c] as usize] * (1.0 - a));
        }
    }
    let size = vec2(out.width() as f32, out.height() as f32);
    let k = (2.8 / size.x).min(1.9 / size.y);
    (out, size.x * k, size.y * k)
}

/// Every lineup colour side by side.
pub fn lineup_sheet(
    r: &mut Renderer,
    shelf: &mut Shelf,
    item: &Item,
    camera: Camera,
    backdrop: [u8; 3],
    side: u32,
    photo: bool,
) -> Result<RgbaImage, String> {
    // Step back a little, so that nothing but shadow comes near the edge of its tile.
    let camera = Camera { zoom: camera.zoom * 0.86, ..camera };
    let n = item.lineup.len() as u32;
    let across = (n as f32).sqrt().ceil() as u32;
    let mut out = RgbaImage::new(across * side, n.div_ceil(across) * side);
    for (i, d) in item.lineup.iter().enumerate() {
        let mut s = dressed(r, shelf, item, d, camera)?;
        s.backdrop = Some(backdrop);
        let mut img = picture(r, &s, side, side, photo)?;
        // Its shadow reaches farther than that, so the paper evens out towards the left edge, where the next one begins.
        let rim = side / 10;
        for (x, y) in (0..rim).flat_map(|x| (0..side).map(move |y| (x, y))) {
            let (left, k) = (*img.get_pixel(x, y), x as f32 / rim as f32);
            let k = k * k * (3.0 - 2.0 * k);
            let p = img.get_pixel_mut(side - 1 - x, y);
            (0..3).for_each(|i| p[i] = (f32::from(left[i]) * (1.0 - k) + f32::from(p[i]) * k).round() as u8);
        }
        image::imageops::replace(
            &mut out,
            &img,
            i64::from(i as u32 % across * side),
            i64::from(i as u32 / across * side),
        );
    }
    // Bare paper on where the last row ends early.
    let (from, top) = (((n - 1) % across + 1) * side, (n - 1) / across * side);
    for (x, y) in (from..out.width()).flat_map(|x| (top..top + side).map(move |y| (x, y))) {
        out.put_pixel(x, y, *out.get_pixel(from - 1, y));
    }
    Ok(out)
}
