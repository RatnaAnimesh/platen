//! Draws garments as the app shows them, without a window, for teaching a machine what looks good.

use glam::{Vec2, vec2};
use platen::art;
use platen::mesh::Mesh;
use platen::products::{Area, Method, PRODUCTS, find};
use platen::render::{Camera, Decal, Renderer, Scene};
use platen::sew::blocks;
use platen::sew::design::Design;
use platen::sew::live::{self, Look};
use platen::sew::trim;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::Arc;

/// Artwork in one place to print. `x` is the middle and `y` the top of what is drawn, cm from the top middle of the place.
#[derive(Deserialize)]
struct Print {
    svg: String,
    area: String,
    x: f32,
    y: f32,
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
}

/// A pattern, or else one of the app's own by its name, and the garment sewn from it. Sewing takes seconds, so the garment
/// is kept next to the pattern.
fn open(path: &str) -> Result<Cut, String> {
    let path = Path::new(path);
    let own = path.file_stem().and_then(|s| blocks::start(s.to_str()?)).filter(|_| !path.exists());
    let design = Arc::new(own.map_or_else(|| Design::open(path), Ok)?);
    let kept = path.with_extension("mesh");
    let mesh = match std::fs::read(&kept).ok().and_then(|b| Mesh::from_bytes(&b)) {
        Some(m) => m,
        None => {
            let m = live::finish(&design, live::FINE)?;
            std::fs::write(&kept, m.to_bytes()).map_err(|e| e.to_string())?;
            m
        }
    };
    Ok(Cut { design, mesh: Arc::new(mesh) })
}

fn decal(cut: &Cut, areas: &[Area], p: &Print, key: u64, aspect: f32) -> Option<Decal> {
    let half = vec2(p.width, p.width * aspect) / 2.0;
    // One of the places the pattern has for print, or else anywhere on a piece.
    let (panel, top, room) = match areas.iter().find(|a| a.name == p.area) {
        Some(a) => (a.panel, a.top, a.rect(Vec2::ONE, false)),
        None => {
            let piece = cut.design.pieces.iter().find(|q| q.name == p.area)?;
            let (lo, hi) = piece.bounds();
            (platen::mesh::name(&piece.name), vec2((lo.x + hi.x) / 2.0, hi.y), (lo, hi))
        }
    };
    let centre = top + vec2(p.x, -(p.y + half.y));
    let angle = -p.angle.to_radians();
    Some(Decal { art: key, panel, centre, half, angle, method: p.method, inside: false, area: room })
}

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
        product: find("hoodie").unwrap_or(&PRODUCTS[0]),
        size: 0,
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
    let areas: Vec<Vec<Area>> = cuts.iter().map(|c| areas(&c.design)).collect();
    let mut r = Renderer::headless()?;
    let mut to = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let orders: Vec<Order> = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if let Some(o) = orders.iter().find(|o| o.cut >= cuts.len()) {
            return Err(format!("there is no cut {}", o.cut));
        }
        // About three pixels of art to one of the picture, which shows the garment some 90 cm across.
        let fine = |p: &Print| ((p.width / 30.0 * size as f32 * 1.5) as u32).clamp(48, 4096);
        let art: Vec<Vec<Option<(u64, f32, _)>>> = orders
            .par_iter()
            .map(|o| {
                let read = |p: &Print| {
                    let img = art::read_svg(p.svg.as_bytes(), None, fine(p)).ok()?;
                    let mut h = DefaultHasher::new();
                    (&p.svg, fine(p)).hash(&mut h);
                    Some((h.finish(), img.height() as f32 / img.width() as f32, art::texture(&img)))
                };
                o.prints.iter().map(read).collect()
            })
            .collect();
        let mut out = vec![0; orders.len() * yaws.len() * (size * size * 3) as usize];
        let one = (size * size * 3) as usize;
        // The same cut in a row, so that the garment goes to the graphics card once.
        let mut turn: Vec<usize> = (0..orders.len()).collect();
        turn.sort_by_key(|i| orders[*i].cut);
        for i in turn {
            let (o, cut) = (&orders[i], &cuts[orders[i].cut]);
            let mut decals = vec![];
            for (p, a) in o.prints.iter().zip(&art[i]) {
                let Some((key, aspect, texture)) = a else { return Err(format!("this cannot be drawn: {}", p.svg)) };
                r.set_art(*key, texture);
                decals.push(decal(cut, &areas[o.cut], p, *key, *aspect).ok_or(format!("no such place: {}", p.area))?);
            }
            for (k, yaw) in yaws.iter().enumerate() {
                let img = r.image(&scene(cut, o, decals.clone(), *yaw), size, size)?;
                let at = (i * yaws.len() + k) * one;
                for (to, from) in out[at..at + one].chunks_exact_mut(3).zip(img.as_raw().chunks_exact(4)) {
                    to.copy_from_slice(&from[..3]);
                }
            }
            r.keep_art(|_| false);
        }
        to.write_all(&out).and_then(|()| to.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Where a pattern takes print, as the app has it.
fn areas(d: &Design) -> Vec<Area> {
    let one = |(piece, p): (&platen::sew::design::Piece, platen::sew::design::Print)| Area {
        name: p.name.leak(),
        panel: platen::mesh::name(&piece.name),
        top: p.top,
        sizes: vec![p.size.to_array()].leak(),
        inside: p.inside,
        yaw: 0.0,
        pitch: 0.0,
        stretch: 0.0,
        cover: 1.0,
    };
    d.prints().into_iter().map(one).collect()
}
