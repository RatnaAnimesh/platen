//! A project is a folder: `project.json` beside an `art` folder. Everything else is derived.

use crate::prep::{Edges, Prep};
use crate::products::{self, Area, Method, Product, Swatch};
use crate::render::{Camera, Decal, Scene};
use crate::study::Study;
use glam::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "project.json";
const VERSION: u32 = 1;

/// A garment colour. Owned rather than a catalogue reference, so custom colours work too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dye {
    pub name: String,
    pub rgb: [u8; 3],
    #[serde(default)]
    pub heather: bool,
}

impl From<&Swatch> for Dye {
    fn from(s: &Swatch) -> Self {
        Self { name: s.name.into(), rgb: s.rgb, heather: s.heather }
    }
}

/// One artwork in one print area. Lengths are centimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Relative to the project folder.
    pub file: String,
    pub area: String,
    /// Centre of the artwork, from the top centre of the print area; y runs down.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    /// Height over width of the artwork file.
    pub aspect: f32,
    #[serde(default)]
    pub angle: f32,
    pub method: Method,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub prep: Prep,
}

/// One product in the range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub product: String,
    pub size: String,
    pub color: Dye,
    /// The colours it will be sold in.
    pub lineup: Vec<Dye>,
    /// Use the printer's largest platen rather than the standard one.
    #[serde(default)]
    pub large: bool,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    version: u32,
    pub name: String,
    pub items: Vec<Item>,
    pub current: usize,
    pub backdrop: [u8; 3],
}

/// Art that ships inside the app, for the first project.
pub const SAMPLE: (&str, &[u8]) = ("art/high-tide.svg", include_bytes!("../assets/art/high-tide.svg"));

impl Item {
    pub fn new(product: &'static Product) -> Self {
        let color = Dye::from(&product.colors[0]);
        Self {
            product: product.id.into(),
            size: product.sizes[product.base].name.into(),
            lineup: vec![color.clone()],
            color,
            large: false,
            layers: vec![],
        }
    }

    pub fn product(&self) -> &'static Product {
        products::find(&self.product).unwrap_or(&products::PRODUCTS[0])
    }

    /// What the ink lands on: the product's colour, except where only its frame is coloured.
    pub fn ground(&self, dye: &Dye) -> [u8; 3] {
        let p = self.product();
        if p.dyed.is_empty() { dye.rgb } else { p.fixed }
    }

    pub fn scale(&self) -> Vec2 {
        let p = self.product();
        p.scale(p.size_index(&self.size))
    }

    /// Printable rectangle of an area on this garment, pattern cm.
    pub fn rect(&self, area: &Area) -> (Vec2, Vec2) {
        area.rect(self.scale(), self.large)
    }

    /// Put artwork in an area at a size that suits it. `visible` is the drawn part, 0..1.
    pub fn place(&self, file: &str, aspect: f32, visible: [f32; 4], area: &Area) -> Layer {
        let product = self.product();
        let room = area.size(self.large);
        let (vw, vh) = ((visible[2] - visible[0]).max(0.01), (visible[3] - visible[1]).max(0.01) * aspect);
        let width = (room.x * 0.86 / vw).min(room.y * 0.92 / vh);
        let mut layer = Layer {
            file: file.into(),
            area: area.name.into(),
            x: 0.0,
            y: 0.0,
            width,
            aspect,
            angle: 0.0,
            method: product.methods[0],
            hidden: false,
            prep: Prep::default(),
        };
        layer.align(visible, vec2(0.0, room.y * 0.04));
        if product.id == "mug" {
            // Wraps read from one side: sit right of centre, where the holder sees it.
            let w = width.min(8.6 / vw);
            layer.width = w;
            layer.align(visible, vec2(5.0, (room.y - w * vh).max(0.0) / 2.0));
        } else if !product.is_cloth() || room.y < 12.0 {
            layer.align(visible, vec2(0.0, (room.y - width * vh) / 2.0));
        }
        layer
    }
}

/// Usual places to print, as (name, width of the drawn part, top middle of it), in cm.
pub fn presets(item: &Item, area: &Area) -> Vec<(&'static str, f32, Vec2)> {
    let room = area.size(item.large);
    let body = item.product().is_cloth() && room.x > 25.0;
    match area.panel {
        // The left chest is the wearer's left, so it is on the right as you look at it.
        "front" if body => vec![
            ("Full front", room.x, vec2(0.0, 0.0)),
            ("Centre chest", 22.0, vec2(0.0, 1.5)),
            ("Left chest", 8.5, vec2(8.5, 1.5)),
        ],
        "back" if body && !area.inside => {
            vec![
                ("Full back", room.x, vec2(0.0, 0.0)),
                ("Upper back", 28.0, vec2(0.0, 0.0)),
                ("Nape", 7.0, vec2(0.0, 0.0)),
            ]
        }
        _ => vec![],
    }
}

impl Layer {
    /// Move to one of the usual places, smaller if it would not fit there.
    pub fn go_to(&mut self, v: [f32; 4], room: Vec2, (_, width, at): (&str, f32, Vec2)) {
        let (vw, vh) = ((v[2] - v[0]).max(0.01), (v[3] - v[1]).max(0.01) * self.aspect);
        self.angle = 0.0;
        self.width = (width.min(room.x - at.x.abs() * 2.0) / vw).min((room.y - at.y) / vh);
        self.align(v, at);
    }

    /// Whether a point of the pattern piece (cm, y up) is on the drawn part. `margin` widens it.
    pub fn covers(&self, v: [f32; 4], top: Vec2, at: Vec2, margin: f32) -> bool {
        let (c, half, angle) = self.outline(v, top);
        Vec2::from_angle(-angle).rotate(at - c).abs().cmple(half + margin).all()
    }

    pub fn height(&self) -> f32 {
        self.width * self.aspect
    }

    /// Centre of the drawn part, relative to the centre of the file, y down.
    fn inner(&self, v: [f32; 4]) -> Vec2 {
        let off = vec2((v[0] + v[2]) / 2.0 - 0.5, (v[1] + v[3]) / 2.0 - 0.5) * vec2(self.width, self.height());
        Vec2::from_angle(self.angle.to_radians()).rotate(off)
    }

    /// Size of the drawn part, before rotation.
    pub fn drawn(&self, v: [f32; 4]) -> Vec2 {
        vec2((v[2] - v[0]) * self.width, (v[3] - v[1]) * self.height())
    }

    /// Move so that the drawn part is centred on `at.x` with its top at `at.y`.
    pub fn align(&mut self, v: [f32; 4], at: Vec2) {
        let c = self.inner(v);
        self.x = at.x - c.x;
        self.y = at.y + self.drawn(v).y / 2.0 - c.y;
    }

    /// Centre, half size and angle of the drawn part on the pattern piece (y up).
    pub fn outline(&self, v: [f32; 4], top: Vec2) -> (Vec2, Vec2, f32) {
        let c = self.inner(v);
        (top + vec2(self.x + c.x, -(self.y + c.y)), self.drawn(v) / 2.0, -self.angle.to_radians())
    }

    /// Preparation as it will really be printed: a screen print is always separated into inks.
    pub fn prep_for(&self, study: &Study) -> Prep {
        let mut prep = self.prep.clone();
        match self.method {
            Method::Screen if prep.inks == 0 => prep.inks = study.inks_needed.max(1) as u8,
            Method::Screen => {}
            _ => prep.inks = if prep.swaps.is_empty() { 0 } else { prep.inks },
        }
        if self.method == Method::Embroidery {
            prep.edges = Edges::Harden;
        }
        prep
    }
}

impl Project {
    pub fn sample() -> Self {
        let mut item = Item::new(&products::PRODUCTS[0]);
        let pick = |n: &str| item.product().colors.iter().find(|c| c.name == n).map(Dye::from);
        item.lineup = ["Natural", "White", "Navy", "Forest", "Sand"].into_iter().filter_map(pick).collect();
        item.color = item.lineup[0].clone();
        let area = &item.product().areas[0];
        item.layers.push(Layer {
            method: Method::Dtf,
            ..item.place(SAMPLE.0, 1400.0 / 1200.0, [0.13, 0.08, 0.87, 0.93], area)
        });
        Self { version: VERSION, name: "High Tide".into(), items: vec![item], current: 0, backdrop: [0xC3, 0xD1, 0xD2] }
    }

    pub fn blank(name: &str) -> Self {
        Self { name: name.into(), items: vec![Item::new(&products::PRODUCTS[0])], ..Self::sample() }
    }

    pub fn item(&self) -> &Item {
        &self.items[self.current]
    }

    pub fn item_mut(&mut self) -> &mut Item {
        &mut self.items[self.current]
    }

    /// Switch product, carrying the main artwork over the first time a product is opened.
    pub fn show(&mut self, product: &'static Product, visible: impl Fn(&str) -> [f32; 4]) {
        if let Some(i) = self.items.iter().position(|i| i.product == product.id) {
            self.current = i;
            return;
        }
        let from = self.item().clone();
        let mut item = Item::new(product);
        for (n, area) in product.areas.iter().enumerate() {
            let source = from.layers.iter().filter(|l| {
                l.area == area.name || (n == 0 && Some(l.area.as_str()) == from.product().areas.first().map(|a| a.name))
            });
            for l in source {
                let mut new = item.place(&l.file, l.aspect, visible(&l.file), area);
                new.prep = l.prep.clone();
                if product.methods.contains(&l.method) {
                    new.method = l.method;
                }
                if new.method.limits().translucent {
                    // Dots and gaps are for cloth; these surfaces print fades as they are.
                    (new.prep.edges, new.prep.knockout) = (Edges::Keep, false);
                }
                item.layers.push(new);
            }
        }
        // Keep the same colour story where the new product comes in it.
        let dyes: Vec<Dye> =
            from.lineup.iter().filter(|d| product.colors.iter().any(|c| c.name == d.name)).cloned().collect();
        if !dyes.is_empty() && product.is_cloth() {
            item.color = dyes.iter().find(|d| **d == from.color).unwrap_or(&dyes[0]).clone();
            item.lineup = dyes;
        }
        self.items.push(item);
        self.current = self.items.len() - 1;
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut p: Self = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if p.version > VERSION {
            return Err(format!("{} was made by a newer version of Platen", p.name));
        }
        // The file may have been edited by hand or by a newer catalogue: keep what still makes sense.
        p.items.retain(|i| products::find(&i.product).is_some());
        for i in &mut p.items {
            let product = i.product();
            i.layers.retain(|l| product.area(&l.area).is_some());
            for l in &mut i.layers {
                let sane = |v: f32, or: f32| if v.is_finite() { v } else { or };
                l.width = sane(l.width, 20.0).clamp(0.2, 500.0);
                l.aspect = sane(l.aspect, 1.0).clamp(0.001, 1000.0);
                (l.x, l.y, l.angle) = (sane(l.x, 0.0), sane(l.y, 0.0), sane(l.angle, 0.0));
                if !product.methods.contains(&l.method) {
                    l.method = product.methods[0];
                }
            }
        }
        if p.items.is_empty() {
            p.items.push(Item::new(&products::PRODUCTS[0]));
        }
        p.current = p.current.min(p.items.len() - 1);
        Ok(p)
    }

    /// Write through a temporary file, so a crash or a full disk never leaves half a project.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let err = |e: std::io::Error| format!("Could not save to {}: {e}", dir.display());
        std::fs::create_dir_all(dir.join("art")).map_err(err)?;
        let temp = dir.join(".project.json.tmp");
        std::fs::write(&temp, serde_json::to_string_pretty(self).expect("plain data")).map_err(err)?;
        std::fs::rename(&temp, dir.join(FILE)).map_err(err)
    }
}

/// Undo. Told about the project whenever things are at rest, it works out by itself what changed.
pub struct History {
    past: Vec<Project>,
    future: Vec<Project>,
    last: Project,
}

impl History {
    pub fn new(p: &Project) -> Self {
        Self { past: vec![], future: vec![], last: p.clone() }
    }

    /// Looking at another product, size or colour is not a change to the work.
    fn same_work(a: &Project, b: &Project) -> bool {
        let same = |a: &Item, b: &Item| {
            (&a.product, &a.lineup, a.large, &a.layers) == (&b.product, &b.lineup, b.large, &b.layers)
        };
        a.name == b.name
            && a.backdrop == b.backdrop
            && a.items.len() == b.items.len()
            && a.items.iter().zip(&b.items).all(|(a, b)| same(a, b))
    }

    pub fn note(&mut self, now: &Project) {
        if self.last == *now {
            return;
        }
        let before = std::mem::replace(&mut self.last, now.clone());
        if !Self::same_work(&before, now) {
            self.past.push(before);
            self.future.clear();
            if self.past.len() > 500 {
                self.past.remove(0);
            }
        }
    }

    pub fn can(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }

    pub fn undo(&mut self, now: &mut Project) {
        self.note(now);
        if let Some(p) = self.past.pop() {
            self.future.push(std::mem::replace(now, p));
            self.last = now.clone();
        }
    }

    pub fn redo(&mut self, now: &mut Project) {
        self.note(now);
        if let Some(p) = self.future.pop() {
            self.past.push(std::mem::replace(now, p));
            self.last = now.clone();
        }
    }
}

/// Where a layer's file is. Paths that would leave the project folder are refused: projects get shared.
pub fn art_path(dir: &Path, file: &str) -> Option<PathBuf> {
    let rel = Path::new(file);
    rel.components().all(|c| matches!(c, std::path::Component::Normal(_))).then(|| dir.join(rel))
}

/// A name that is free in `dir`, based on `stem`.
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean: String =
        stem.chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '-' }).collect();
    let clean = clean.trim_matches([' ', '.']);
    let clean = if clean.is_empty() { "untitled" } else { clean };
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{clean}{dot}") } else { format!("{clean} {n}{dot}") }))
        .find(|p| !p.exists())
        .expect("endless names")
}

/// Everything the renderer needs to draw an item. `look` maps a layer to its texture and drawn part.
pub fn scene(item: &Item, camera: Camera, look: impl Fn(&Layer) -> Option<u64>) -> Scene {
    let product = item.product();
    let decals = item
        .layers
        .iter()
        .filter(|l| !l.hidden)
        .filter_map(|l| {
            let area = product.area(&l.area)?;
            let (centre, half, angle) = l.outline([0.0, 0.0, 1.0, 1.0], area.top * item.scale());
            Some(Decal {
                art: look(l)?,
                panel: area.panel,
                centre,
                half,
                angle,
                method: l.method,
                inside: area.inside,
                area: item.rect(area),
            })
        })
        .collect();
    Scene {
        product,
        size: product.size_index(&item.size),
        color: item.color.rgb,
        heather: item.color.heather,
        decals,
        camera,
        unfold: 0.0,
        focus: product.areas[0].panel,
        backdrop: None,
        guides: None,
        cut: None,
        window: crate::render::FULL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("platen-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saves_and_loads_the_same_project() {
        let dir = temp("save");
        let mut p = Project::sample();
        p.item_mut().layers[0].prep.swaps.insert(2, [1, 2, 3]);
        p.save(&dir).unwrap();
        assert_eq!(Project::load(&dir).unwrap(), p);
        assert!(!dir.join(".project.json.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn survives_a_damaged_or_foreign_file() {
        let dir = temp("bad");
        std::fs::write(dir.join(FILE), "{ not json").unwrap();
        assert!(Project::load(&dir).is_err());
        let mut p = Project::sample();
        p.current = 9;
        p.items[0].layers[0].width = 0.0;
        let first = p.items[0].layers[0].clone();
        p.items[0].layers.push(Layer { area: "Moon".into(), ..first });
        let copy = p.items[0].clone();
        p.items.push(Item { product: "spaceship".into(), ..copy });
        p.save(&dir).unwrap();
        let q = Project::load(&dir).unwrap();
        assert_eq!((q.items.len(), q.current, q.items[0].layers.len()), (1, 0, 1));
        assert!(q.items[0].layers[0].width > 0.0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_shared_project_cannot_reach_outside_its_folder() {
        let d = Path::new("/tmp/p");
        assert_eq!(art_path(d, "art/a.png"), Some(d.join("art/a.png")));
        for bad in ["../secret.png", "/etc/passwd", "art/../../x", "./../x"] {
            assert_eq!(art_path(d, bad), None, "{bad}");
        }
    }

    #[test]
    fn new_art_fits_its_area_on_every_product() {
        for p in products::PRODUCTS {
            let item = Item::new(p);
            for area in p.areas {
                for aspect in [0.2, 1.0, 4.0] {
                    for v in [ALL, [0.4, 0.5, 0.9, 0.7]] {
                        let l = item.place("a", aspect, v, area);
                        let (c, half, _) = l.outline(v, area.top * item.scale());
                        let (lo, hi) = item.rect(area);
                        assert!(
                            (c - half).cmpge(lo - 0.01).all() && (c + half).cmple(hi + 0.01).all(),
                            "{} {} {aspect} {v:?}: {c} ± {half} in {lo}..{hi}",
                            p.id,
                            area.name
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn opening_a_product_carries_the_design_over_once() {
        let mut p = Project::sample();
        p.show(products::find("hoodie").unwrap(), |_| ALL);
        assert_eq!(p.item().layers.len(), 1);
        assert_eq!(p.item().layers[0].method, Method::Dtf);
        assert_eq!(p.item().color.name, "Natural");
        p.item_mut().layers.clear();
        p.show(products::find("mug").unwrap(), |_| ALL);
        p.show(products::find("hoodie").unwrap(), |_| ALL);
        assert!(p.item().layers.is_empty(), "going back must not undo what was done there");
        assert_eq!(p.items.len(), 3);
    }

    #[test]
    fn undo_steps_through_work_but_not_through_looking_around() {
        let mut p = Project::sample();
        let mut h = History::new(&p);
        let start = p.clone();
        p.item_mut().size = "S".into();
        h.note(&p);
        assert_eq!(h.can(), (false, false), "choosing a size to look at is not an edit");
        p.item_mut().layers[0].x = 3.0;
        h.note(&p);
        h.note(&p);
        p.item_mut().layers.clear();
        h.undo(&mut p); // not noted yet, still undone
        assert_eq!(p.item().layers[0].x, 3.0);
        h.undo(&mut p);
        assert_eq!(p.item().layers, start.item().layers);
        h.undo(&mut p);
        h.redo(&mut p);
        h.redo(&mut p);
        assert!(p.item().layers.is_empty());
        h.undo(&mut p);
        p.name = "New".into();
        h.note(&p);
        assert_eq!(h.can(), (true, false), "a new edit ends the redo trail");
    }

    #[test]
    fn presets_stay_inside_and_can_be_clicked() {
        for id in ["tee", "long", "crew", "hoodie", "tote"] {
            let mut item = Item::new(products::find(id).unwrap());
            for large in [false, true] {
                item.large = large;
                for area in item.product().areas {
                    for preset in presets(&item, area) {
                        for (aspect, v) in [(1.2, ALL), (0.3, [0.2, 0.1, 0.8, 0.5]), (4.0, ALL)] {
                            let mut l = item.place("a", aspect, v, area);
                            l.go_to(v, area.size(large), preset);
                            let top = area.top * item.scale();
                            let (c, half, _) = l.outline(v, top);
                            let (lo, hi) = item.rect(area);
                            assert!(
                                (c - half).cmpge(lo - 0.01).all() && (c + half).cmple(hi + 0.01).all(),
                                "{id} {} {aspect}",
                                preset.0
                            );
                            assert!(l.covers(v, top, c, 0.0) && !l.covers(v, top, c + half * 1.1, 0.0));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cloth_tricks_stay_on_cloth() {
        let mut p = Project::sample();
        p.item_mut().layers[0].prep = Prep { knockout: true, edges: Edges::Halftone, ..Default::default() };
        p.show(products::find("tote").unwrap(), |_| ALL);
        assert!(p.item().layers[0].prep.knockout);
        p.show(products::find("poster").unwrap(), |_| ALL);
        assert!(p.item().layers[0].prep.is_plain());
        let i = p.item();
        assert_eq!(i.ground(&i.color), i.product().fixed, "a black frame does not make black paper");
    }

    #[test]
    fn aligning_accounts_for_empty_margins() {
        let item = Item::new(&products::PRODUCTS[0]);
        let v = [0.5, 0.0, 1.0, 0.5];
        let mut l = item.place("a", 1.0, v, &item.product().areas[0]);
        l.align(v, vec2(0.0, 2.0));
        let (c, half, _) = l.outline(v, Vec2::ZERO);
        assert!(c.x.abs() < 1e-4 && (c.y + half.y + 2.0).abs() < 1e-4, "{c} {half}");
    }
}
