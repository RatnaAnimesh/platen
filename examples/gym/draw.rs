//! Draws garments as the app shows them, without a window, for teaching a machine what looks good.

use platen::art;
use platen::mesh::Mesh;
use platen::own::Own;
use platen::products::{self, Method};
use platen::project::{Dye, Item, Layer, Project, decals};
use platen::render::{Camera, Decal, Renderer, Scene};
use platen::sew::blocks;
use platen::sew::design::Design;
use platen::sew::live::{self, Look};
use platen::sew::trim;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;

/// Artwork in one place to print. `x` is the middle and `y` the top of it, cm from the top middle of the place. Printed all
/// over it needs no place: it covers the front or the back and runs on over the seams to the sleeves and the hood.
#[derive(Deserialize)]
struct Print {
    svg: String,
    area: String,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    width: f32,
    #[serde(default)]
    angle: f32,
    method: Method,
}

/// One garment to draw: which of the cuts, its colour, the pieces that come in another, and what is printed on it.
#[derive(Deserialize)]
struct Order {
    cut: usize,
    color: [u8; 3],
    #[serde(default)]
    heather: bool,
    #[serde(default)]
    tints: HashMap<String, [u8; 3]>,
    #[serde(default)]
    prints: Vec<Print>,
}

struct Cut {
    design: Arc<Design>,
    mesh: Arc<Mesh>,
    item: Item,
}

/// A pattern, or else one of the app's own by its name, and the garment sewn from it. Sewing takes seconds, so the garment
/// is kept next to the pattern.
fn open(path: &str) -> Result<Cut, String> {
    let path = Path::new(path);
    let stem = path.file_stem().and_then(|s| s.to_str()).ok_or("a pattern has a name")?;
    let design =
        Arc::new(if path.exists() { Design::open(path)? } else { blocks::start(stem).ok_or("no such pattern")? });
    let kept = path.with_extension("mesh");
    if !kept.exists() {
        std::fs::write(&kept, live::finish(&design, live::FINE)?.to_bytes()).map_err(|e| e.to_string())?;
    }
    let known = serde_json::json!({ "name": stem, "sizes": [], "areas": [], "design": &*design });
    let mut own: Own = serde_json::from_value(known).map_err(|e| e.to_string())?;
    own.open(path.parent().unwrap_or(Path::new(".")), &format!("{stem}.mesh"))?;
    let item = Item::own(own);
    Ok(Cut { design, mesh: item.product().mesh(), item })
}

/// The artwork as the app would place it. `aspect` is height over width.
fn layer(item: &Item, p: &Print, file: String, aspect: f32) -> Option<Layer> {
    let area = item.product().area(&p.area)?;
    let mut item = item.clone();
    let mut l = Layer { method: p.method, angle: p.angle, ..item.place(&file, aspect, WHOLE, area) };
    if p.method == Method::AllOver {
        item.layers = vec![l];
        item.wrap(0, WHOLE);
        return item.layers.into_iter().find(|l| l.area == p.area);
    }
    (l.x, l.y, l.width) = (p.x, p.y + p.width * aspect / 2.0, p.width);
    Some(l)
}

/// Artwork is drawn to its edges.
const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn scene(cut: &Cut, o: &Order, decals: Vec<Decal>, yaw: f32) -> Scene {
    let tints = cut.mesh.panels.iter().map(|p| {
        let piece = cut.design.pieces.iter().find(|q| q.name == trim::owner(p.name) && !trim::is_trim(p.name));
        o.tints.get(p.name).copied().or_else(|| match piece {
            Some(q) => cut.design.fabrics[q.fabric].rgb,
            None => trim::tint(p.name),
        })
    });
    let look = Look {
        design: Some(cut.design.clone()),
        mesh: cut.mesh.clone(),
        tints: tints.collect(),
        frame: cut.mesh.bounds(),
        ..Look::default()
    };
    Scene {
        product: cut.item.product(),
        size: cut.item.product().size_index(&cut.item.size),
        color: o.color,
        heather: o.heather,
        decals,
        camera: Camera { yaw, ..Camera::default() },
        unfold: 0.0,
        focus: "front",
        backdrop: Some([0xEE, 0xEE, 0xEC]),
        guides: None,
        cut: None,
        window: platen::render::FULL,
        live: Some(Arc::new(look)),
    }
}

/// `--draw SIZE YAW,YAW… PATTERN.json…`: reads a line of JSON with orders, answers with every picture of every order as
/// RGB bytes, and so on until its input ends.
pub fn run(args: &[String]) -> Result<(), String> {
    let [size, yaws, paths @ ..] = args else { return Err("--draw SIZE YAW,YAW… PATTERN.json…".into()) };
    let size: u32 = size.parse().map_err(|_| "the size is a number")?;
    let yaws: Vec<f32> =
        yaws.split(',').map(|y| y.parse().map_err(|_| "a yaw is a number")).collect::<Result<_, _>>()?;
    let cuts: Vec<Cut> = paths.iter().map(|p| open(p)).collect::<Result<_, _>>()?;
    let mut r = Renderer::headless()?;
    let mut to = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let orders: Vec<Order> = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if let Some(o) = orders.iter().find(|o| o.cut >= cuts.len()) {
            return Err(format!("there is no cut {}", o.cut));
        }
        // The picture shows about 110 cm of garment. All over is some 200 cm wide.
        let fine = |p: &Print| {
            let wide = if p.method == Method::AllOver { 200.0 } else { p.width * 1.6 };
            ((wide / 110.0 * size as f32) as u32).clamp(64, 4096)
        };
        let read = |p: &Print| {
            let img = art::read_svg(p.svg.as_bytes(), None, fine(p))?;
            Ok((img.height() as f32 / img.width() as f32, art::texture(&img)))
        };
        let art: Vec<Vec<(f32, _)>> =
            orders.par_iter().map(|o| o.prints.iter().map(read).collect()).collect::<Result<_, String>>()?;
        let one = (size * size * 3) as usize;
        let mut out = vec![0; orders.len() * yaws.len() * one];
        // The same cut in a row, so that the garment goes to the graphics card once.
        let mut turn: Vec<usize> = (0..orders.len()).collect();
        turn.sort_by_key(|i| orders[*i].cut);
        for i in turn {
            let (o, cut) = (&orders[i], &cuts[orders[i].cut]);
            let mut item = cut.item.clone();
            for (n, (p, (aspect, texture))) in o.prints.iter().zip(&art[i]).enumerate() {
                r.set_art(n as u64, texture);
                item.layers.push(layer(&cut.item, p, n.to_string(), *aspect).ok_or_else(|| {
                    let known: Vec<&str> = cut.item.product().areas.iter().map(|a| a.name).collect();
                    format!("no such place: {}. There are {}", p.area, known.join(", "))
                })?);
            }
            let decals = decals(&item, |l| l.file.parse().ok());
            for (k, yaw) in yaws.iter().enumerate() {
                let img = r.image(&scene(cut, o, decals.clone(), *yaw), size, size)?;
                let at = (i * yaws.len() + k) * one;
                for (to, from) in out[at..at + one].chunks_exact_mut(3).zip(img.as_raw().chunks_exact(4)) {
                    to.copy_from_slice(&from[..3]);
                }
            }
        }
        to.write_all(&out).and_then(|()| to.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// `--keep DIR NAME`: reads one order, whose artwork is files in DIR instead, and makes DIR a project that opens in Platen.
/// It is printed on the hoodie the app comes with, as that is one that can be bought.
pub fn keep(args: &[String]) -> Result<(), String> {
    let [dir, name] = args else { return Err("--keep DIR NAME".into()) };
    let dir = Path::new(dir);
    let o: Order = serde_json::from_reader(std::io::stdin().lock()).map_err(|e| e.to_string())?;
    let mut item = Item::new(products::find("hoodie").ok_or("the app has a hoodie")?);
    item.color = Dye { name: "Ground".into(), rgb: o.color, heather: o.heather };
    item.lineup = vec![item.color.clone()];
    for p in &o.prints {
        let (w, h) = image::image_dimensions(dir.join(&p.svg)).map_err(|e| format!("{}: {e}", p.svg))?;
        let l = layer(&item, p, p.svg.clone(), h as f32 / w as f32).ok_or(format!("no such place: {}", p.area))?;
        item.layers.push(l);
    }
    let mut project = Project::blank(name);
    *project.item_mut() = item;
    project.save(dir)
}
