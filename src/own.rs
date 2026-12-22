//! Products people add themselves: a solid from a 3D model, its real size, and where it takes print.
//!
//! A garment comes with its pattern. A model has none, so each print area is given one: the surface
//! around it is unrolled like a label, starting from its middle. What bends one way, as a bottle or
//! a box does, comes out exact. What bulges cannot lie flat, so the error is shared out and measured.

use crate::mesh::{EDGE_MAX, Material, Mesh, Panel, Vertex};
use crate::model::{self, LONGEST, Raw};
use crate::products::{Area, CERAMIC, CLOTH, COTTON, Method, Product, Shape, Size, Swatch};
use crate::project::{art_path, free_name};
use crate::sculta::Sculta;
use crate::sew::design::Design;
use crate::sew::{live, trim};
use glam::{Quat, Vec2, Vec3, vec2};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// Where a project keeps its solids.
pub const FOLDER: &str = "products";
/// How tall a product may be, cm: from a pin to a banner.
pub const HEIGHTS: (f32, f32) = (0.5, 500.0);
/// The sides a print area may have, cm.
pub const SIDES: (f32, f32) = (0.5, 120.0);
/// More stretch than this and a circle no longer looks like one.
pub const STRETCHED: f32 = 0.05;

/// Which way of the model is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Up {
    #[default]
    #[serde(rename = "y")]
    Y,
    #[serde(rename = "z")]
    Z,
    #[serde(rename = "x")]
    X,
    #[serde(rename = "-y")]
    MinusY,
    #[serde(rename = "-z")]
    MinusZ,
    #[serde(rename = "-x")]
    MinusX,
}

impl Up {
    pub const ALL: [(Self, &str); 6] =
        [(Up::Y, "y"), (Up::Z, "z"), (Up::X, "x"), (Up::MinusY, "-y"), (Up::MinusZ, "-z"), (Up::MinusX, "-x")];

    /// The turn that stands the model up.
    fn turn(self) -> Quat {
        let up = match self {
            Up::Y => Vec3::Y,
            Up::Z => Vec3::Z,
            Up::X => Vec3::X,
            Up::MinusY => Vec3::NEG_Y,
            Up::MinusZ => Vec3::NEG_Z,
            Up::MinusX => Vec3::NEG_X,
        };
        Quat::from_rotation_arc(up, Vec3::Y)
    }
}

/// What it is made of, which decides how it shines and how it can be printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    #[default]
    Glossy,
    Satin,
    Matte,
    Fabric,
}

impl Surface {
    pub const ALL: [(Self, &str); 4] = [
        (Surface::Glossy, "Glossy"),
        (Surface::Satin, "Satin"),
        (Surface::Matte, "Matte"),
        (Surface::Fabric, "Fabric"),
    ];

    fn material(self) -> Material {
        match self {
            Surface::Glossy => Material::Ceramic,
            Surface::Satin => Material::Vinyl,
            Surface::Matte => Material::Paper,
            Surface::Fabric => Material::Canvas,
        }
    }

    fn methods(self) -> &'static [Method] {
        match self {
            Surface::Fabric => &[Method::Dtf, Method::Dtg, Method::Screen, Method::Embroidery],
            _ => &[Method::Print],
        }
    }

    fn colors(self) -> &'static [Swatch] {
        if self == Surface::Fabric { COTTON } else { CERAMIC }
    }
}

/// A side of a product as you stand in front of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [(Self, &str); 6] = [
        (Side::Front, "Front"),
        (Side::Back, "Back"),
        (Side::Left, "Left"),
        (Side::Right, "Right"),
        (Side::Top, "Top"),
        (Side::Bottom, "Bottom"),
    ];

    /// The way it faces.
    fn out(self) -> Vec3 {
        match self {
            Side::Front => Vec3::Z,
            Side::Back => Vec3::NEG_Z,
            Side::Left => Vec3::NEG_X,
            Side::Right => Vec3::X,
            Side::Top => Vec3::Y,
            Side::Bottom => Vec3::NEG_Y,
        }
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map_or("", |s| s.1)
    }
}

/// A place to print.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub name: String,
    /// The middle of it, on the solid as it is stored.
    pub at: [f32; 3],
    /// Width and height, cm.
    pub size: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    #[serde(default)]
    pub up: Up,
    #[serde(default)]
    pub surface: Surface,
    /// Names and heights in cm, smallest first.
    pub sizes: Vec<(String, f32)>,
    pub areas: Vec<Spot>,
    /// The pattern of a garment. It has no model: its sizes, its cloth and where it is printed are all in here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Arc<Design>>,
    /// Which state of the pattern the mesh was sewn from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sewn: Option<u64>,
    #[serde(skip)]
    kept: Kept,
}

/// What an [`Own`] stands for once its solid is read. It follows from the rest, so it is never compared.
#[derive(Clone, Debug, Default)]
struct Kept {
    solid: Option<&'static Solid>,
    /// A garment as it was sewn. shortcut: it stays in memory for good, about a megabyte each time one is finished;
    /// count references when people finish hundreds in one sitting.
    garment: Option<Arc<Mesh>>,
    /// Which state of the pattern the product was made from.
    stamp: u64,
    product: Option<&'static Product>,
}

impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A model as a project stores it, with how its triangles meet.
pub struct Solid {
    mesh: Mesh,
    size: Vec3,
    /// The same number for every vertex at the same point.
    point: Vec<u32>,
    /// Where a print lies at each of those points: over the little bumps of a generated model, not into them.
    skin: Vec<Vec3>,
    /// For each edge of each triangle, the same edge of its neighbour.
    across: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl std::fmt::Debug for Solid {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Solid")
    }
}

impl Solid {
    fn new(mesh: Mesh) -> Option<Self> {
        let (lo, hi) = mesh.bounds();
        let size = hi - lo;
        if mesh.indices.is_empty() || !lo.is_finite() || !hi.is_finite() || !(1.0..1e4).contains(&size.max_element()) {
            return None;
        }
        let mut points: HashMap<[u32; 3], u32> = HashMap::new();
        let point: Vec<u32> = mesh
            .vertices
            .iter()
            .map(|v| {
                let n = points.len() as u32;
                *points.entry(v.pos.to_array().map(f32::to_bits)).or_insert(n)
            })
            .collect();
        let ends = |e: usize| {
            let (t, k) = (e / 3 * 3, e % 3);
            (point[mesh.indices[t + k] as usize], point[mesh.indices[t + (k + 1) % 3] as usize])
        };
        let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        (0..mesh.indices.len()).for_each(|e| edges.entry(ends(e)).or_default().push(e as u32));
        let face = |e: usize| {
            cross([0, 1, 2].map(|k| mesh.vertices[mesh.indices[e / 3 * 3 + k] as usize].pos)).normalize_or_zero()
        };
        // Thinning out a crowded model leaves little flaps standing on it: go on along the surface, past them.
        let along = |e: usize, o: &u32| face(e).dot(face(*o as usize));
        let across = (0..mesh.indices.len())
            .map(|e| {
                let (a, b) = ends(e);
                let there = edges.get(&(b, a)).into_iter().flatten();
                there.max_by(|x, y| along(e, x).total_cmp(&along(e, y))).copied().unwrap_or(NONE)
            })
            .collect();

        let (mut skin, mut out) = (vec![Vec3::ZERO; points.len()], vec![Vec3::ZERO; points.len()]);
        for (v, n) in mesh.vertices.iter().zip(&point) {
            skin[*n as usize] = v.pos;
            out[*n as usize] += v.normal;
        }
        out.iter_mut().for_each(|n| *n = n.normalize_or_zero());
        // Points move only in and out, and a step back after each step keeps round things from shrinking
        // (Taubin, 1995). What someone drew has few points and means them, so that is left alone.
        let close = |(a, b): &(u32, u32)| skin[*a as usize].distance(skin[*b as usize]) < model::LONGEST * 0.01;
        let crowded: Vec<(u32, u32)> = edges.keys().copied().filter(close).collect();
        let steps = if crowded.len() * 2 > edges.len() { 20 } else { 0 };
        for step in [0.5, -0.53].repeat(steps) {
            let mut sums = vec![(Vec3::ZERO, 0.0); skin.len()];
            for (a, b) in &crowded {
                let sum = &mut sums[*a as usize];
                *sum = (sum.0 + skin[*b as usize] - skin[*a as usize], sum.1 + 1.0);
            }
            for ((p, n), (sum, count)) in skin.iter_mut().zip(&out).zip(sums) {
                *p += *n * n.dot(sum) / f32::max(count, 1.0) * step;
            }
        }
        Some(Self { mesh, size, point, skin, across })
    }

    /// Each file is read once and then kept, as the catalogue is.
    fn open(path: &Path) -> Result<&'static Self, String> {
        static KNOWN: LazyLock<Mutex<HashMap<u64, &'static Solid>>> = LazyLock::new(Default::default);
        let stamp = crate::shelf::stamp(path);
        let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(s) = known().get(&stamp) {
            return Ok(s);
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let solid = Mesh::from_bytes(&bytes).and_then(Self::new).ok_or(format!("{} is damaged", path.display()))?;
        Ok(known().entry(stamp).or_insert_with(|| leak(solid)))
    }

    /// Width, height and depth of it, stood up.
    fn extent(&self, up: Up) -> Vec3 {
        (up.turn() * self.size).abs()
    }
}

/// Add the model at `from` to the project in `dir`, as large as its file says it is, with a print area on
/// the front. This takes a few seconds.
pub fn import(dir: &Path, from: &Path) -> Result<Own, String> {
    keep(dir, &from.file_stem().unwrap_or_default().to_string_lossy(), model::read(from)?, false)
}

/// The same from a recipe. That does say how large the product is, and stays with it.
pub fn build(dir: &Path, name: &str, recipe: &str, sculta: &Sculta) -> Result<Own, String> {
    let raw = sculta.build(recipe)?;
    let (lo, hi) = raw.bounds();
    let high = (hi.y - lo.y) * 100.0;
    if !(HEIGHTS.0..=HEIGHTS.1).contains(&high) {
        return Err(format!("It comes out {high:.1} cm high. Start with units(\"cm\") and give real sizes"));
    }
    let own = keep(dir, name, raw, true)?;
    if let Some(to) = own.product().and_then(|p| beside(dir, p.id)) {
        std::fs::write(&to, recipe).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(own)
}

/// The recipe a product was made from.
pub fn recipe(dir: &Path, id: &str) -> Option<String> {
    std::fs::read_to_string(beside(dir, id)?).ok()
}

fn beside(dir: &Path, id: &str) -> Option<PathBuf> {
    art_path(dir, id).map(|p| p.with_extension("sculta"))
}

/// Write a mesh into the project, and give its path and what the project calls it.
fn store(dir: &Path, stem: &str, mesh: &Mesh) -> Result<(PathBuf, String), String> {
    let folder = dir.join(FOLDER);
    let write = || {
        std::fs::create_dir_all(&folder)?;
        let path = free_name(&folder, stem, "mesh");
        std::fs::write(&path, mesh.to_bytes())?;
        Ok::<PathBuf, std::io::Error>(path)
    };
    let path = write().map_err(|e| format!("Could not save to {}: {e}", folder.display()))?;
    let id = format!("{FOLDER}/{}", path.file_name().unwrap_or_default().to_string_lossy());
    Ok((path, id))
}

/// Add a garment to the project in `dir`. It is sewn coarsely, as it is about to be worked on.
pub fn tailor(dir: &Path, name: &str, design: Design) -> Result<Own, String> {
    let design = Arc::new(design.tidied());
    let mesh = live::finish(&design, live::COARSE)?;
    let (_, id) = store(dir, name, &mesh)?;
    let mut own = Own {
        name: name.into(),
        up: Up::Y,
        surface: Surface::Fabric,
        sizes: vec![],
        areas: vec![],
        design: Some(design),
        sewn: None,
        kept: Kept { garment: Some(Arc::new(mesh)), ..Kept::default() },
    };
    own.make(&id);
    Ok(own)
}

/// Give a garment whose pattern was changed its new mesh: the one given, or it is sewn here, which takes some seconds.
// shortcut: earlier meshes stay in the products folder, as undo needs them; sweep it when folders grow.
pub fn resew(dir: &Path, own: &Own, mesh: Option<Mesh>) -> Result<(String, Own), String> {
    let design = own.design.clone().ok_or("It has no pattern")?;
    let mesh = mesh.map_or_else(|| live::finish(&design, live::FINE), Ok)?;
    let (_, id) = store(dir, &own.name, &mesh)?;
    let kept = Kept { garment: Some(Arc::new(mesh)), ..Kept::default() };
    Ok((id, Own { sewn: Some(design.stamp()), kept, ..own.clone() }))
}

fn keep(dir: &Path, stem: &str, raw: Raw, exact: bool) -> Result<Own, String> {
    let (mesh, longest) = model::solid(raw)?;
    let (path, id) = store(dir, stem, &mesh)?;
    let solid = Solid::open(&path)?;
    // The standard says metres, and some keep to it. Generators make everything one or two long, so
    // start those from something that fits in a hand.
    let real = if exact || (0.02..0.9).contains(&longest) { longest * 100.0 } else { 20.0 };
    let mut own = Own {
        name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        up: Up::Y,
        surface: Surface::default(),
        sizes: vec![(ONE_SIZE.into(), real * solid.extent(Up::Y).y / LONGEST)],
        areas: vec![],
        design: None,
        sewn: None,
        kept: Kept { solid: Some(solid), ..Kept::default() },
    };
    own.areas.push(own.suggest(Side::Front).ok_or("There is nowhere to print on this model")?);
    own.make(&id);
    Ok(own)
}

pub const ONE_SIZE: &str = "One size";

impl Own {
    /// Read what the project says about a product. Anything may have been done to the file by hand.
    pub fn open(&mut self, dir: &Path, id: &str) -> Result<(), String> {
        let path = art_path(dir, id).ok_or_else(|| format!("{} is kept outside its project", self.name))?;
        if let Some(d) = self.design.take() {
            let design = Arc::new(Arc::unwrap_or_clone(d).tidied());
            let mesh = std::fs::read(&path).ok().and_then(|b| Mesh::from_bytes(&b)).filter(|m| !m.panels.is_empty());
            let mesh = match mesh {
                Some(m) => m,
                // It can always be sewn again.
                None => {
                    self.sewn = None;
                    live::finish(&design, live::COARSE).map_err(|e| format!("{} cannot be sewn. {e}", self.name))?
                }
            };
            (self.design, self.kept.garment) = (Some(design), Some(Arc::new(mesh)));
            self.make(id);
            return Ok(());
        }
        self.kept.solid = Some(Solid::open(&path).map_err(|e| format!("{} cannot be opened. {e}", self.name))?);
        self.sizes.retain(|s| s.1.is_finite());
        for (_, h) in &mut self.sizes {
            *h = h.clamp(HEIGHTS.0, HEIGHTS.1);
        }
        let mut seen = vec![];
        self.areas.retain(|a| {
            let new = !seen.contains(&a.name);
            seen.push(a.name.clone());
            new && a.at.iter().chain(&a.size).all(|v| v.is_finite())
        });
        self.areas.truncate(PANELS.len());
        for a in &mut self.areas {
            a.size = a.size.map(|s| s.clamp(SIDES.0, SIDES.1));
        }
        if self.sizes.is_empty() {
            self.sizes.push((ONE_SIZE.into(), 20.0));
        }
        if self.areas.is_empty() {
            self.areas.extend(self.suggest(Side::Front));
        }
        if self.areas.is_empty() {
            return Err(format!("{} has nowhere to print", self.name));
        }
        self.make(id);
        Ok(())
    }

    /// The product this describes, once it has been opened or imported.
    pub fn product(&self) -> Option<&'static Product> {
        self.kept.product
    }

    fn solid(&self) -> &'static Solid {
        self.kept.solid.expect("a product is opened before it is used")
    }

    /// Centimetres for each unit of the solid, in the smallest size.
    fn unit(&self) -> f32 {
        self.sizes[0].1 / self.solid().extent(self.up).y.max(1e-3)
    }

    /// Whether the pattern the product was made from has changed since the garment was sewn.
    pub fn stale(&self) -> bool {
        self.design.is_some() && self.sewn != Some(self.kept.stamp)
    }

    /// Whether the product is still the one this described before its pattern was changed.
    pub fn behind(&self) -> bool {
        let Some(Shape::Own(made)) = self.kept.product.map(|p| &p.shape) else { return false };
        match (&self.design, &made.design) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
            _ => false,
        }
    }

    /// Take over the mesh of the same garment, sewn again, unless the pattern has changed since.
    pub fn take_mesh(&mut self, new: &Self) -> bool {
        let same = self.design.as_ref().is_some_and(|d| new.sewn == Some(d.stamp()));
        if same {
            (self.sewn, self.kept.garment) = (new.sewn, new.kept.garment.clone());
        }
        same
    }

    /// The colour of a panel that does not come in the product's.
    pub fn tint(&self, panel: &str) -> Option<[u8; 3]> {
        let d = self.design.as_ref()?;
        match d.pieces.iter().find(|p| p.name == panel) {
            Some(p) => d.fabrics[p.fabric].rgb,
            None => trim::tint(panel),
        }
    }

    /// The product a pattern makes.
    fn make_garment(&mut self, id: &str, design: &Arc<Design>) {
        let mut mesh = self.kept.garment.clone().expect("a garment is sewn before it is used");
        self.kept.stamp = design.stamp();
        // Where pieces lie on the table is all that can change without sewing it again.
        let table = |name: &str| design.pieces.iter().find(|p| p.name == trim::owner(name)).map(|p| p.at);
        if mesh.panels.iter().any(|p| table(p.name).is_some_and(|at| at != p.flat)) {
            for p in &mut Arc::make_mut(&mut mesh).panels {
                p.flat = table(p.name).unwrap_or(p.flat);
            }
            self.kept.garment = Some(mesh);
        }
        let made: &'static Own = leak(Own { kept: Kept { product: None, ..self.kept.clone() }, ..self.clone() });
        let areas = design.prints().into_iter().map(|(piece, p)| Area {
            name: p.name.leak(),
            panel: crate::mesh::name(&piece.name),
            top: p.top,
            sizes: std::slice::from_ref(leak(p.size.to_array())),
            inside: p.inside,
            yaw: if p.inside { 0.0 } else { piece.spot.yaw() },
            pitch: if p.inside { 0.5 } else { 0.04 },
            stretch: 0.0,
            cover: 1.0,
        });
        let areas: Vec<Area> = areas.collect();
        let sizes = design.sizes.iter().enumerate().map(|(n, name)| {
            let m = design.sized(n).measure();
            Size { name: name.clone().leak(), width: m.x, length: m.y }
        });
        let sizes: Vec<Size> = sizes.collect();
        // Printing all over follows the seams out from the front and the back.
        let whole = crate::seams::BODY.iter().any(|b| design.pieces.iter().any(|p| p.name == *b));
        let product: &'static Product = leak(Product {
            id: id.to_owned().leak(),
            name: &made.name,
            blank: "Sewn from your own pattern",
            shape: Shape::Own(made),
            areas: areas.leak(),
            sizes: sizes.leak(),
            base: design.base,
            colors: COTTON,
            methods: if whole { CLOTH } else { &CLOTH[..4] },
            dyed: &[],
            fixed: [255; 3],
        });
        self.kept.product = Some(product);
    }

    /// Real width, height and depth of the smallest size, cm.
    pub fn measures(&self) -> Vec3 {
        if let Some(m) = &self.kept.garment {
            let (lo, hi) = m.bounds();
            return hi - lo;
        }
        self.solid().extent(self.up) * self.unit()
    }

    /// Make all of it larger or smaller, print areas too.
    pub fn grow(&mut self, by: f32) {
        let (least, most) = self.sizes.iter().fold((f32::MAX, 0.0_f32), |(a, b), s| (a.min(s.1), b.max(s.1)));
        let by = by.clamp(HEIGHTS.0 / least, HEIGHTS.1 / most);
        self.sizes.iter_mut().for_each(|s| s.1 *= by);
        self.areas.iter_mut().for_each(|a| a.size = a.size.map(|v| (v * by).clamp(SIDES.0, SIDES.1)));
    }

    /// Stand it another way. It stays as large as it was, and the first print area moves to the new front.
    pub fn stand(&mut self, up: Up) {
        let ratio = self.solid().extent(up).y / self.solid().extent(self.up).y.max(1e-3);
        self.sizes.iter_mut().for_each(|s| s.1 *= ratio);
        self.up = up;
        if let Some(new) = self.suggest(Side::Front) {
            let name = std::mem::take(&mut self.areas[0].name);
            self.areas[0] = Spot { name, ..new };
        }
    }

    /// Take the shape and size of `new`, and keep what was decided about this one: its name, its surface, and prints
    /// where they were, as far as they fit there.
    pub fn reshape(&mut self, mut new: Self) {
        new.stand(self.up);
        let (was, now) = (self.measures(), new.measures());
        let grown = now.y / was.y;
        let areas: Vec<Spot> = std::mem::take(&mut self.areas)
            .into_iter()
            .filter_map(|old| {
                let side = Side::ALL.iter().find(|s| old.name.starts_with(s.1)).map_or(Side::Front, |s| s.0);
                let at = self.up.turn() * Vec3::from(old.at) * self.unit() / was.max(Vec3::splat(1e-3)) * now;
                let spot = new.look(at, side.out()).map(|p| new.around(p)).or_else(|| new.suggest(side))?;
                let size = Vec2::from(spot.size).min(old.size.into()).to_array();
                Some(Spot { name: old.name, size, ..spot })
            })
            .collect();
        if !areas.is_empty() {
            new.areas = areas;
        }
        new.sizes = self.sizes.drain(..).map(|(name, high)| (name, (high * grown).min(HEIGHTS.1))).collect();
        (new.name, new.surface) = (std::mem::take(&mut self.name), self.surface);
        *self = new;
    }

    /// The best place on one side: as close to its middle as a large print lies well.
    pub fn suggest(&self, side: Side) -> Option<Spot> {
        let out = side.out();
        let reach = self.measures();
        let (u, v) = (if out.x == 0.0 { Vec3::X } else { Vec3::Z }, if out.y == 0.0 { Vec3::Y } else { Vec3::Z });
        // At the middle first, and then around it, as there may be a hole.
        let mut tries: Vec<(i32, i32)> = (-8..=8).flat_map(|x| (-8..=8).map(move |y| (x, y))).collect();
        tries.sort_by_key(|(x, y)| x * x + y * y);
        let at = tries.into_iter().find_map(|(x, y)| {
            let at = self.look((u * x as f32 + v * y as f32) * reach / 18.0, out)?;
            (self.face(at).1.dot(out) > 0.5).then_some(at)
        })?;
        // A handle puts the middle of a mug off the middle of its round side, so go to where that faces you:
        // halfway along the widest part that does.
        let row: Vec<(f32, Vec3)> = (-16..=16)
            .map(|x| {
                let p = self.look(at + u * (u.dot(reach) * x as f32 / 33.0 - u.dot(at)), out).unwrap_or(Vec3::NAN);
                (Unrolled::start(self, p).2.dot(out), p)
            })
            .collect();
        let best = row.iter().filter(|r| r.1.is_finite()).fold(0.0_f32, |a, r| a.max(r.0));
        let ahead = row.split(|r| !r.1.is_finite() || r.0 < best - 0.02).max_by_key(|run| run.len());
        let middle = ahead.and_then(|run| Some((run.first()?.1 + run.last()?.1) / 2.0)).unwrap_or(at);
        let at = self.look(at + u * u.dot(middle - at), out).unwrap_or(at);
        // A lid or a lens may be in the way there: look for room above and below.
        let flat = Unrolled::new(self, at, Vec2::ZERO, Vec2::splat(reach.max_element() * 0.6));
        let there = flat.roomiest().and_then(|v| flat.point(self, vec2(0.0, v)));
        let at = there.and_then(|p| self.look(p - u * (p - at).dot(u), out)).unwrap_or(at);
        Some(Spot { name: side.name().into(), ..self.around(at) })
    }

    /// Where you look at the product when you look straight at a point of it from outside, cm.
    fn look(&self, at: Vec3, out: Vec3) -> Option<Vec3> {
        let back = self.up.turn().inverse();
        let (o, d) = (at + out * self.measures().max_element() * 3.0, -out);
        let (_, _, t) = self.solid().mesh.raycast(back * o / self.unit(), back * d)?;
        Some(o + d * t * self.unit())
    }

    /// The triangle at a point, cm, and the way it faces.
    fn face(&self, at: Vec3) -> (u32, Vec3) {
        let count = self.solid().mesh.indices.len() as u32 / 3;
        let near = |t: &u32| nearest(at, self.tri(*t)).distance_squared(at);
        let t = (0..count).map(|t| (near(&t), t)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |f| f.1);
        let [a, b, c] = self.tri(t);
        (t, (b - a).cross(c - a).normalize_or(Vec3::Z))
    }

    /// The corners of a triangle of the solid, cm.
    fn tri(&self, t: u32) -> [Vec3; 3] {
        let (solid, turn, unit) = (self.solid(), self.up.turn(), self.unit());
        [0, 1, 2]
            .map(|k| turn * solid.skin[solid.point[solid.mesh.indices[t as usize * 3 + k] as usize] as usize] * unit)
    }

    /// The same, for a point someone pressed, in cm on the smallest size. Close to the middle means the middle.
    pub fn press(&self, at: Vec3) -> Option<Spot> {
        let (n, near) = (self.face(at).1, self.measures().max_element() * 0.02);
        let (side, _) = Side::ALL.into_iter().max_by(|a, b| a.0.out().dot(n).total_cmp(&b.0.out().dot(n)))?;
        let tidy = Vec3::from(at.to_array().map(|v| if v.abs() < near { 0.0 } else { v }));
        let at = self.look(tidy, side.out()).filter(|p| p.distance(at) < near * 2.5).unwrap_or(at);
        Some(Spot { name: side.name().into(), ..self.around(at) })
    }

    /// A print area around a point of the surface, cm.
    fn around(&self, at: Vec3) -> Spot {
        let flat = Unrolled::new(self, at, Vec2::ZERO, Vec2::splat(self.measures().max_element() * 0.6));
        // Tidy numbers, a little in from the edge.
        let size = flat.largest() * 0.95;
        let step = if size.min_element() > 4.0 { 0.5 } else { 0.1 };
        let size = (size / step).floor() * step;
        Spot {
            name: String::new(),
            at: (self.up.turn().inverse() * at / self.unit()).to_array(),
            size: size.to_array().map(|s| s.clamp(SIDES.0, 45.0)),
        }
    }

    /// Work out the product again after a change.
    pub fn make(&mut self, id: &str) {
        if let Some(d) = self.design.clone() {
            return self.make_garment(id, &d);
        }
        self.sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
        let made: &'static Own = leak(Own { kept: Kept { product: None, ..self.kept.clone() }, ..self.clone() });
        let (mesh, notes) = made.build();
        let areas: Vec<Area> = made
            .areas
            .iter()
            .zip(notes)
            .map(|(a, n)| Area {
                name: &a.name,
                panel: n.panel,
                top: vec2(0.0, a.size[1] / 2.0),
                sizes: std::slice::from_ref(&a.size),
                inside: false,
                yaw: if n.normal.y.abs() > 0.95 { 0.0 } else { -n.normal.x.atan2(n.normal.z) },
                pitch: (n.normal.y.asin() + 0.1).clamp(-1.2, 1.2),
                stretch: n.stretch,
                cover: n.cover,
            })
            .collect();
        let wide = made.measures().x / made.measures().y;
        let sizes: Vec<Size> = made.sizes.iter().map(|(name, h)| Size { name, width: h * wide, length: *h }).collect();
        let high =
            made.sizes.iter().map(|s| format!("{}", (s.1 * 10.0).round() / 10.0)).collect::<Vec<_>>().join(" or ");
        let product: &'static Product = leak(Product {
            id: id.to_owned().leak(),
            name: &made.name,
            blank: format!("Your own, {high} cm high").leak(),
            shape: Shape::Own(made),
            areas: areas.leak(),
            sizes: sizes.leak(),
            base: 0,
            colors: made.surface.colors(),
            methods: made.surface.methods(),
            dyed: &[],
            fixed: [255; 3],
        });
        remember(made, mesh);
        self.kept.product = Some(product);
    }

    /// The mesh, from memory when it was used lately.
    pub fn mesh(&'static self) -> Arc<Mesh> {
        if let Some(m) = &self.kept.garment {
            return m.clone();
        }
        let known = LATEST.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|m| m.0 == key(self)).cloned();
        known.map_or_else(|| remember(self, self.build().0), |m| m.1)
    }

    fn build(&self) -> (Mesh, Vec<Notes>) {
        let solid = self.solid();
        let (turn, unit) = (self.up.turn(), self.unit());
        let mut out = Mesh::default();
        let mut free = vec![true; solid.mesh.indices.len() / 3];
        let mut notes = vec![];
        let vertex = |v: u32, uv: Vec2| {
            let v = &solid.mesh.vertices[v as usize];
            Vertex { pos: turn * v.pos * unit, normal: turn * v.normal, uv, edge: Vec2::splat(EDGE_MAX), ..*v }
        };
        let mut panel = |name, flat, bounds: Option<Vec2>, corners: &mut dyn Iterator<Item = (u32, u32, Vec2)>| {
            let first = out.indices.len() as u32;
            let mut known: HashMap<(u32, u32), u32> = HashMap::new();
            for (v, k, uv) in corners {
                out.indices.push(*known.entry((v, k)).or_insert_with(|| {
                    out.vertices.push(vertex(v, uv));
                    out.vertices.len() as u32 - 1
                }));
            }
            let half = bounds.unwrap_or(Vec2::ZERO);
            let indices = first..out.indices.len() as u32;
            let material = self.surface.material();
            out.panels.push(Panel { name, material, indices, uv_min: -half, uv_max: half, flat });
        };
        let unrolled = self.areas.par_iter().map(|a| {
            let size = Vec2::from(a.size);
            let half = size / 2.0 + margin(size);
            (size, half, Unrolled::new(self, turn * Vec3::from(a.at) * unit, size / 2.0, half))
        });
        for (n, (size, half, flat)) in unrolled.collect::<Vec<_>>().into_iter().enumerate() {
            // Two areas may share a triangle: each draws it, at exactly the same depth.
            flat.tris.iter().for_each(|t| free[*t as usize] = false);
            let mut corners = flat.tris.iter().zip(&flat.corners).flat_map(|(t, c)| {
                let t = *t as usize * 3;
                let uv = &flat.uv;
                (0..3).map(move |k| (solid.mesh.indices[t + k], c[k], uv[c[k] as usize]))
            });
            let name = PANELS[n];
            panel(name, vec2(n as f32 * 1e3, 0.0), Some(half), &mut corners);
            let (stretch, cover) = flat.judge(size / 2.0);
            notes.push(Notes { panel: name, normal: flat.normal, stretch, cover });
        }
        // Everything else is never printed on. Its pattern only lines threads up with the nearest side.
        let mut rest = (0..free.len()).filter(|t| free[*t]).flat_map(|n| {
            let t = &solid.mesh.indices[n * 3..n * 3 + 3];
            let p = self.tri(n as u32);
            let n = (p[1] - p[0]).cross(p[2] - p[0]).abs();
            let side = if n.z >= n.x && n.z >= n.y { 0 } else { 1 + u32::from(n.y > n.x) };
            (0..3).map(move |k| {
                let uv = [p[k].truncate(), vec2(p[k].z, p[k].y), vec2(p[k].x, p[k].z)][side as usize];
                (t[k], side, uv)
            })
        });
        panel("body", vec2(0.0, -1e4), None, &mut rest);
        (out, notes)
    }
}

/// The name itself, or with a number after it when it is taken.
pub fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|i| if i == 1 { name.into() } else { format!("{name} {i}") }).find(|n| !taken(n)).expect("endless")
}

/// The most print areas a product can have, and what their pieces of surface are called.
pub const PANELS: [&str; 8] = ["area 1", "area 2", "area 3", "area 4", "area 5", "area 6", "area 7", "area 8"];

struct Notes {
    panel: &'static str,
    normal: Vec3,
    stretch: f32,
    cover: f32,
}

/// Surface shown around a print area when it is laid flat.
fn margin(size: Vec2) -> f32 {
    size.max_element() * 0.1 + 0.3
}

/// Kept for good, as the catalogue is: about a kilobyte for each change to a product.
fn leak<T>(v: T) -> &'static T {
    Box::leak(Box::new(v))
}

/// Meshes are megabytes, so only the latest few stay; the rest can be built again in a moment.
static LATEST: Mutex<VecDeque<(usize, Arc<Mesh>)>> = Mutex::new(VecDeque::new());

fn key(own: &'static Own) -> usize {
    std::ptr::from_ref(own) as usize
}

fn remember(own: &'static Own, mesh: Mesh) -> Arc<Mesh> {
    let mesh = Arc::new(mesh);
    let mut latest = LATEST.lock().unwrap_or_else(PoisonError::into_inner);
    latest.push_front((key(own), mesh.clone()));
    latest.truncate(6);
    mesh
}

/// The surface around a point, laid flat: real centimetres, with that point at the origin.
struct Unrolled {
    /// Triangles of the solid, and the corners of each in `uv`.
    tris: Vec<u32>,
    corners: Vec<[u32; 3]>,
    uv: Vec<Vec2>,
    /// Their corners in space, cm, each triangle laid in its own plane.
    own: Vec<[Vec2; 3]>,
    /// Whether each can be seen from in front of the middle: not round the side, nor under another part.
    plain: Vec<bool>,
    /// The way the surface faces in the middle.
    normal: Vec3,
    half: Vec2,
}

impl Unrolled {
    /// The triangle at a point of the surface, its corners, and the way the surface curves past it.
    fn start(of: &Own, at: Vec3) -> (u32, [Vec3; 3], Vec3) {
        let solid = of.solid();
        let (first, flat) = of.face(at);
        let p = of.tri(first);
        // A round surface made of flat strips faces where the curve does, not where the strip does.
        let corner = |k: usize| solid.mesh.vertices[solid.mesh.indices[first as usize * 3 + k] as usize].normal;
        let [a, b, c] = shares(p, at);
        (first, p, (of.up.turn() * (corner(0) * a + corner(1) * b + corner(2) * c)).normalize_or(flat))
    }

    /// As much as fits in a box of `half` this way and that, around a point of the surface. A print of
    /// half the size `print` may run over sharp edges; around it, the sheet ends at them.
    fn new(of: &Own, at: Vec3, print: Vec2, half: Vec2) -> Self {
        let solid = of.solid();
        let indices = &solid.mesh.indices;
        let (first, p, smooth) = Self::start(of, at);
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(smooth);
        // Up on the print is up on the product; on its lid, away from you.
        let up = if normal.y.abs() > 0.9 { Vec3::Z * -normal.y.signum() } else { Vec3::Y };
        let v = (up - normal * normal.dot(up)).normalize();
        let u = v.cross(normal);

        let mut out = Self {
            tris: vec![first],
            corners: vec![[0, 1, 2]],
            uv: p.map(|p| vec2((p - at).dot(u), (p - at).dot(v))).to_vec(),
            own: vec![],
            plain: vec![],
            normal,
            half,
        };
        // Each corner of the solid may land in more than one place: a bottle is cut open at the back.
        let mut landed: HashMap<u32, Vec<u32>> = HashMap::new();
        let name = |e: u32| solid.point[indices[e as usize] as usize];
        (0..3).for_each(|k| landed.entry(name(first * 3 + k)).or_default().push(k));
        let mut seen = vec![false; indices.len() / 3];
        seen[first as usize] = true;
        // What lies on each spot of the sheet: the middle of a triangle, there and in space. A cup unrolls
        // over its rim and its handle, and must not come to lie on itself.
        const SPOTS: usize = 256;
        let mut taken = vec![(Vec2::NAN, Vec3::NAN); SPOTS * SPOTS];
        let spots = |t: [Vec2; 3]| {
            let mut spots = cells(t, half, SPOTS);
            if spots.is_empty() {
                let c = ((t[0] + t[1] + t[2]) / 3.0 / half + 1.0) * (SPOTS / 2) as f32;
                let on = c.min_element() >= 0.0 && c.max_element() < SPOTS as f32;
                spots.extend(on.then_some((c.x as usize, c.y as usize)));
            }
            spots
        };
        for (x, y) in spots([0, 1, 2].map(|i| out.uv[i])) {
            taken[y * SPOTS + x] = ((out.uv[0] + out.uv[1] + out.uv[2]) / 3.0, (p[0] + p[1] + p[2]) / 3.0);
        }
        // Nearest first, so that errors grow evenly outwards.
        let mut next: BinaryHeap<(std::cmp::Reverse<u32>, u32, [u32; 2], usize)> = BinaryHeap::new();
        let mut faces = vec![normal];
        let mut said = vec![1.0_f32; 3];
        let mut rise = vec![];
        // Settle the sheet whenever it has grown by a quarter, if it did not close up by itself: small errors
        // would add up outwards until it came to lie on itself.
        let (mut settled, mut open) = (1, false);
        let mut t = first;
        let mut c = [0, 1, 2];
        'grow: loop {
            let space = of.tri(t);
            let [a, b, _] = space;
            let face = *faces.last().unwrap_or(&normal);
            let x = (b - a).normalize_or_zero();
            let y = cross(space).normalize_or(face).cross(x);
            out.own.push(space.map(|p| vec2((p - a).dot(x), (p - a).dot(y))));
            let light = |k: u32| solid.mesh.vertices[indices[(t * 3 + k) as usize] as usize].ao.x;
            out.plain.push(face.dot(normal) > 0.5 && light(0) + light(1) + light(2) > 0.6);
            rise.push(vec2(up.dot(x), up.dot(y)));
            if open && out.tris.len() > settled * 5 / 4 {
                out.relax(10);
                (settled, open) = (out.tris.len(), false);
            }
            let q = c.map(|i| out.uv[i as usize]);
            let (lo, hi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
            if hi.cmpge(-half).all() && lo.cmple(half).all() {
                for k in 0..3 {
                    let e = solid.across[t as usize * 3 + k];
                    if e != NONE && !seen[e as usize / 3] {
                        let (a, b) = (c[k], c[(k + 1) % 3]);
                        let far = (out.uv[a as usize] + out.uv[b as usize]).length() / 2.0;
                        next.push((std::cmp::Reverse((far * 1000.0) as u32), e, [b, a], faces.len() - 1));
                    }
                }
            }
            // Fold the nearest neighbour down into the plane, around the edge it shares.
            loop {
                let Some((_, e, [a, b], from)) = next.pop() else { break 'grow };
                t = e / 3;
                if seen[t as usize] {
                    continue;
                }
                let k = e % 3;
                let space = of.tri(t);
                let [p, q, r] = [0, 1, 2].map(|i| space[(k as usize + i) % 3]);
                let (pq, pr) = (q - p, r - p);
                let (fp, fq) = (out.uv[a as usize], out.uv[b as usize]);
                // A needle has no face of its own to speak of.
                let (face, long) = (pq.cross(pr), pq.length_squared().max(pr.length_squared()));
                let face = if face.length() < long * 0.01 { faces[from] } else { face.normalize() };
                if face.dot(faces[from]) < model::SMOOTH && ((fp + fq) / 2.0).abs().cmpgt(print).any() {
                    continue;
                }
                let along = pr.dot(pq) / pq.length_squared().max(1e-12);
                let high = pq.cross(pr).length() / pq.length().max(1e-6);
                let land = fp + (fq - fp) * along + (fq - fp).perp().normalize_or_zero() * high;
                let (middle, place) = ((fp + fq + land) / 3.0, (p + q + r) / 3.0);
                let spots = spots([fp, fq, land]);
                // Going straight through the air is never longer than going along the surface, so what is
                // closer on the sheet than in space does not belong there.
                let wrong = |(x, y): &&(usize, usize)| {
                    let (flat, space) = taken[y * SPOTS + x];
                    place.distance(space) > middle.distance(flat) * 1.3 + half.max_element() * 0.02
                };
                if spots.iter().filter(wrong).count() * 4 > spots.len() {
                    continue;
                }
                seen[t as usize] = true;
                faces.push(face);
                spots.iter().for_each(|(x, y)| taken[y * SPOTS + x] = (middle, place));
                let slack = pr.length().max(r.distance(q)) * 0.3;
                let spots = landed.entry(name(t * 3 + (k + 2) % 3)).or_default();
                let there = spots.iter().copied().find(|i| {
                    let i = out.uv[*i as usize];
                    i.distance(land) < slack && (fq - fp).perp_dot(i - fp) > -0.02 * (fq - fp).length_squared()
                });
                let third = if let Some(i) = there {
                    // Every triangle that shares a corner has its say, or small errors would add up outwards.
                    said[i as usize] += 1.0;
                    let v = &mut out.uv[i as usize];
                    open |= v.distance(land) > slack * 0.01;
                    *v += (land - *v) / said[i as usize];
                    i
                } else {
                    out.uv.push(land);
                    said.push(1.0);
                    spots.push(out.uv.len() as u32 - 1);
                    out.uv.len() as u32 - 1
                };
                c = [0; 3];
                (c[k as usize], c[(k as usize + 1) % 3], c[(k as usize + 2) % 3]) = (a, b, third);
                out.tris.push(t);
                out.corners.push(c);
                break;
            }
        }

        if out.judge(half).0 > 0.002 {
            out.relax(60);
        }
        out.straighten(&rise, at, p);
        out.normal = smooth;
        out
    }

    /// The place on the surface that lies at a point of the sheet, cm.
    fn point(&self, of: &Own, at: Vec2) -> Option<Vec3> {
        let n = (0..self.tris.len()).find(|n| {
            let [a, b, c] = self.corners[*n].map(|i| self.uv[i as usize]);
            let side = |a: Vec2, b: Vec2| (b - a).perp_dot(at - a) >= -1e-4;
            side(a, b) && side(b, c) && side(c, a)
        })?;
        let share = shares(self.corners[n].map(|i| self.uv[i as usize].extend(0.0)), at.extend(0.0));
        let [a, b, c] = of.tri(self.tris[n]);
        Some(a * share[0] + b * share[1] + c * share[2])
    }

    /// Each side of triangle `n`: its own, and as it lies on the sheet.
    fn edges(&self, n: usize) -> [(Vec2, Vec2); 3] {
        let (p, q) = (self.own[n], self.corners[n].map(|i| self.uv[i as usize]));
        [0, 1, 2].map(|k| (p[(k + 1) % 3] - p[k], q[(k + 1) % 3] - q[k]))
    }

    /// How far triangle `n` is turned from its own plane to the sheet. Files are full of needles with no
    /// height to speak of, so this goes by the sides: the long ones count most.
    fn turned(&self, n: usize) -> Vec2 {
        self.edges(n).iter().map(|(p, q)| vec2(p.dot(*q), p.perp_dot(*q))).sum::<Vec2>().normalize_or(Vec2::X)
    }

    /// The largest error in the length of a side, as a share.
    fn stretch(&self, n: usize) -> f32 {
        let edges = self.edges(n).map(|(p, q)| (p.length(), q.length()));
        let long = edges.iter().fold(0.0_f32, |a, e| a.max(e.0)).max(1e-6);
        edges.iter().fold(0.0, |a, (p, q)| a.max((p - q).abs() / p.max(long * 0.1)))
    }

    /// Share the error out until every triangle is as close to its true shape as its neighbours allow.
    fn relax(&mut self, rounds: usize) {
        let mut around: Vec<Vec<(u32, u8)>> = vec![vec![]; self.uv.len()];
        for (n, c) in self.corners.iter().enumerate() {
            (0..3).for_each(|k| around[c[k] as usize].push((n as u32, k as u8)));
        }
        // How firmly each edge holds: the cotangent of the angle across from it. The side being looked at holds
        // far better than what hangs around it, so that a rim or a handle cannot pull it out of shape.
        let grip: Vec<[f32; 3]> = self
            .own
            .iter()
            .zip(&self.plain)
            .map(|(p, plain)| {
                let firm = if *plain { 1.0 } else { 0.01 };
                [0, 1, 2].map(|k| {
                    let (a, b) = (p[k] - p[(k + 2) % 3], p[(k + 1) % 3] - p[(k + 2) % 3]);
                    (a.dot(b) / a.perp_dot(b).abs().max(1e-6)).clamp(0.05, 10.0) * firm
                })
            })
            .collect();
        for _ in 0..rounds {
            let turns: Vec<Vec2> = (0..self.tris.len()).map(|n| self.turned(n)).collect();
            for (i, near) in around.iter().enumerate() {
                let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
                for &(n, k) in near {
                    let (n, k) = (n as usize, k as usize);
                    for (other, w) in [((k + 1) % 3, grip[n][k]), ((k + 2) % 3, grip[n][(k + 2) % 3])] {
                        let o = self.uv[self.corners[n][other] as usize];
                        sum += (o + turns[n].rotate(self.own[n][k] - self.own[n][other])) * w;
                        weight += w;
                    }
                }
                let here = self.uv[i];
                self.uv[i] = here + (sum / weight - here) * 1.5; // overshooting settles sooner
            }
        }
    }

    /// Put the middle back at the origin and turn the sheet until up is up, on the whole.
    fn straighten(&mut self, rise: &[Vec2], at: Vec3, p: [Vec3; 3]) {
        let share = shares(p, at);
        let middle = self.uv[0] * share[0] + self.uv[1] * share[1] + self.uv[2] * share[2];
        let mut up = Vec2::ZERO;
        for n in 0..self.tris.len() {
            let [a, b, c] = self.corners[n].map(|i| self.uv[i as usize]);
            // Near the middle, where it is looked at: farther out a shoulder or a lid may lean any way.
            if (a + b + c).abs().cmple(self.half).all() {
                up += self.turned(n).rotate(rise[n]) * (b - a).perp_dot(c - a).abs();
            }
        }
        let turn = Vec2::from_angle(up.normalize_or(Vec2::Y).angle_to(Vec2::Y));
        self.uv.iter_mut().for_each(|v| *v = turn.rotate(*v - middle));
    }

    /// Which parts of a box of `half` are covered by triangles that will do, row by row from the bottom.
    fn fill(&self, half: Vec2, fine: impl Fn(usize) -> bool) -> Vec<[bool; CELLS]> {
        let mut grid = vec![[false; CELLS]; CELLS];
        for n in (0..self.tris.len()).filter(|n| fine(*n)) {
            for (x, y) in cells(self.corners[n].map(|i| self.uv[i as usize]), half, CELLS) {
                grid[y][x] = true;
            }
        }
        grid
    }

    /// The stretch that nine tenths of a box stay under, and the share of the box that is on the product.
    fn judge(&self, half: Vec2) -> (f32, f32) {
        let mut parts: Vec<(f32, f32)> = (0..self.tris.len())
            .filter_map(|n| {
                let [a, b, c] = self.corners[n].map(|i| self.uv[i as usize]);
                let inside = (a + b + c).abs().cmple(half * 3.0).all();
                inside.then(|| (self.stretch(n), (b - a).perp_dot(c - a).abs()))
            })
            .collect();
        parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut left = parts.iter().map(|p| p.1).sum::<f32>() * 0.9;
        let worst = parts.iter().find(|p| {
            left -= p.1;
            left <= 0.0
        });
        let on = self.fill(half, |_| true).iter().flatten().filter(|c| **c).count();
        (worst.map_or(0.0, |p| p.0), on as f32 / (CELLS * CELLS) as f32)
    }

    /// How far a print can reach to either side, in cells, row by row from the bottom.
    fn room(&self) -> Vec<usize> {
        let m = CELLS / 2;
        let grid = self.fill(self.half, |n| self.plain[n] && self.stretch(n) < STRETCHED);
        grid.iter().map(|r| (0..m).take_while(|x| r[m + x] && r[m - 1 - x]).count()).collect()
    }

    /// The largest box around the middle that lies well.
    fn largest(&self) -> Vec2 {
        let (room, m) = (self.room(), CELLS / 2);
        let mut wide = m;
        let sizes = (1..=m).map(|h| {
            wide = wide.min(room[m - h]).min(room[m + h - 1]);
            (wide, h)
        });
        let (w, h) = sizes.max_by_key(|(w, h)| w * h).unwrap_or_default();
        // Never nothing: a small area is easier to put right than none.
        let cells = vec2(w as f32 - 0.5, h as f32 - 0.5).max(Vec2::splat(0.5));
        cells * self.half / m as f32 * 2.0
    }

    /// How far up or down the middle of the largest box is, if it may move that way.
    fn roomiest(&self) -> Option<f32> {
        let room = self.room();
        let mut best = (0, 0_usize);
        for low in 0..CELLS {
            let mut wide = CELLS;
            for high in low..CELLS {
                wide = wide.min(room[high]);
                let (area, middle) = (wide * (high + 1 - low), low + high + 1);
                let closer = middle.abs_diff(CELLS) < best.1.abs_diff(CELLS);
                if area > best.0 || (area == best.0 && area > 0 && closer) {
                    best = (area, middle);
                }
            }
        }
        (best.0 > 0).then(|| (best.1 as f32 / CELLS as f32 - 1.0) * self.half.y)
    }
}

const CELLS: usize = 96;

/// Out of a triangle, as long as twice its area.
fn cross([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a)
}

/// The cells whose middle is in a triangle, in a grid of `count` each way over a box of `half`.
fn cells(t: [Vec2; 3], half: Vec2, count: usize) -> Vec<(usize, usize)> {
    let [a, b, c] = t.map(|p| (p / half + 1.0) * (count as f32 / 2.0) - 0.5);
    let lo = a.min(b).min(c).ceil().max(Vec2::ZERO);
    let hi = a.max(b).max(c).floor().min(Vec2::splat(count as f32 - 1.0));
    let mut out = vec![];
    for y in lo.y as i32..=hi.y as i32 {
        for x in lo.x as i32..=hi.x as i32 {
            let p = vec2(x as f32, y as f32);
            let side = |a: Vec2, b: Vec2| (b - a).perp_dot(p - a) >= -1e-3;
            if side(a, b) && side(b, c) && side(c, a) {
                out.push((x as usize, y as usize));
            }
        }
    }
    out
}

/// How much each corner of a triangle counts towards a point in it.
fn shares([a, b, c]: [Vec3; 3], p: Vec3) -> [f32; 3] {
    let n = (b - a).cross(c - a);
    [(b, c), (c, a), (a, b)].map(|(a, b)| (a - p).cross(b - p).dot(n) / n.length_squared().max(1e-12))
}

/// The point of a triangle closest to `p`.
fn nearest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let n = (b - a).cross(c - a);
    let inside = |a: Vec3, b: Vec3| (b - a).cross(p - a).dot(n) >= 0.0;
    if inside(a, b) && inside(b, c) && inside(c, a) && n != Vec3::ZERO {
        return p - n * ((p - a).dot(n) / n.length_squared());
    }
    let on =
        |a: Vec3, b: Vec3| a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0);
    [on(a, b), on(b, c), on(c, a)]
        .into_iter()
        .min_by(|x, y| x.distance_squared(p).total_cmp(&y.distance_squared(p)))
        .expect("three sides")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::tests::{block, bottle, glb, lathe};
    use crate::project::{Item, Project};
    use glam::Mat4;

    #[test]
    fn a_pattern_becomes_a_garment_that_is_sewn_again_when_it_changes() {
        use crate::project::History;
        use crate::sew::blocks;
        let dir = folder("garment");
        let mut p = Project::blank("Garments");
        p.add(Item::own(tailor(&dir, "Tank", blocks::start("Tank top").unwrap()).unwrap()), |_| [0.0, 0.0, 1.0, 1.0]);
        let product = p.item().product();
        assert_eq!((product.sizes.len(), product.sizes[product.base].name), (7, "L"));
        assert!(product.areas.iter().any(|a| a.name == "Front" && a.panel == "front"));
        assert!((product.sizes[product.base].width - 53.0).abs() < 0.1, "{}", product.sizes[product.base].width);
        assert!(p.item().own.as_ref().unwrap().stale(), "it was only sewn coarsely");

        let mut history = History::new(&p);
        p.item_mut().redesign(|d| d.fabrics[1].rgb = Some([200, 30, 30]));
        assert!(p.item().own.as_ref().unwrap().behind());
        p.item_mut().alter(|_| ());
        assert_eq!(p.item().product().tint("collar"), Some([200, 30, 30]));
        assert_eq!(p.item().product().tint("front"), None);
        history.note(&p);

        let (id, new) = resew(&dir, p.item().own.as_ref().unwrap(), None).unwrap();
        assert!(p.item_mut().sewn(&id, &new) && !p.item().own.as_ref().unwrap().stale());
        history.amend(&p);
        history.note(&p);
        p.save(&dir).unwrap();
        let loaded = Project::load(&dir).unwrap();
        assert_eq!(loaded, p);
        assert_eq!(loaded.item().product().mesh().panels.len(), new.design.as_ref().unwrap().pieces.len());

        // With no artwork yet, its pattern can be exported all the same, and the model is as large as the garment.
        let files = crate::export::pattern(loaded.item(), &dir.join("out")).unwrap();
        let glb = files.iter().find(|f| model::readable(f)).unwrap();
        let (_, longest) = model::solid(model::read(glb).unwrap()).unwrap();
        let (lo, hi) = loaded.item().product().mesh().bounds();
        assert!((longest * 100.0 - (hi - lo).max_element()).abs() < 0.1, "{longest} m");

        // One step back is the colour, not the sewing.
        history.undo(&mut p);
        assert_eq!(p.item().own.as_ref().unwrap().design.as_ref().unwrap().fabrics[1].rgb, None);
        assert!(!history.can().0);

        // Without its mesh it is simply sewn again.
        std::fs::remove_dir_all(dir.join(FOLDER)).unwrap();
        let again = Project::load(&dir).unwrap();
        assert!(again.item().own.as_ref().unwrap().stale());
        assert!(!again.item().product().mesh().vertices.is_empty());
    }

    /// An empty folder for a project.
    pub fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("platen-own-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A model file imported into the project in `dir`.
    pub fn bring(dir: &Path, name: &str, raw: &model::Raw) -> Own {
        let file = dir.join(format!("{name}.glb"));
        std::fs::write(&file, glb(raw, Mat4::IDENTITY)).unwrap();
        import(dir, &file).unwrap()
    }

    #[test]
    fn a_new_shape_keeps_what_was_decided_about_the_old_one() {
        let dir = folder("reshape");
        let mut item = Item::own(bring(&dir, "Box", &block(Vec3::new(0.1, 0.2, 0.05))));
        item.alter(|o| {
            o.name = "Mine".into();
            o.surface = Surface::Matte;
            o.sizes = vec![("S".into(), 20.0), ("L".into(), 30.0)];
            o.areas.extend(o.suggest(Side::Back));
            o.areas[0].size = [4.0, 5.0];
            o.areas[1].size = [8.0, 8.0];
        });
        let was = item.product.clone();
        item.layers.push(item.place("a.png", 1.0, [0.0, 0.0, 1.0, 1.0], &item.product().areas[0]));
        item.reshape(bring(&dir, "Box", &block(Vec3::new(0.06, 0.25, 0.05))));
        let own = item.own.as_ref().unwrap();
        assert!(item.product != was && own.name == "Mine" && own.surface == Surface::Matte);
        assert!(own.measures().abs_diff_eq(Vec3::new(6.0, 25.0, 5.0), 0.01), "{}", own.measures());
        assert!((own.sizes[1].1 - 37.5).abs() < 0.01 && own.sizes[1].0 == "L", "{:?}", own.sizes);
        assert_eq!(own.areas.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Front", "Back"]);
        assert!(own.areas[0].size == [4.0, 5.0] && own.areas[1].size[0] < 6.0, "{:?}", own.areas);
        assert_eq!((item.layers.len(), item.layers[0].area.as_str()), (1, "Front"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// How long every side of every triangle in a print area is on the sheet, against its real length.
    fn true_to_size(p: &Product, area: &Area) -> (f32, f32) {
        let mesh = p.mesh();
        let panel = mesh.panel(area.panel).unwrap();
        let (lo, hi) = area.rect(Vec2::ONE, false);
        let mut range = (f32::MAX, 0.0_f32);
        for t in mesh.indices[panel.indices.start as usize..panel.indices.end as usize].chunks_exact(3) {
            let v = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
            if v.iter().all(|v| v.uv.cmpge(lo).all() && v.uv.cmple(hi).all()) {
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let ratio = v[a].uv.distance(v[b].uv) / v[a].pos.distance(v[b].pos);
                    range = (range.0.min(ratio), range.1.max(ratio));
                }
            }
        }
        range
    }

    #[test]
    fn a_bottle_takes_a_label_at_its_real_size() {
        let dir = folder("bottle");
        let own = bring(&dir, "Water bottle", &bottle());
        assert!(own.measures().abs_diff_eq(Vec3::new(7.0, 24.0, 7.0), 0.01), "{}", own.measures());
        let mut item = Item::own(own);
        let p = item.product();
        assert_eq!((p.id, p.name, p.areas[0].name), ("products/Water bottle.mesh", "Water bottle", "Front"));
        let size = p.areas[0].size(false);
        assert!(size.x > 5.0 && size.x < 7.5 && size.y > 14.0 && size.y < 18.0, "{size}");

        // Nearly all the way round: 21 of the 22 cm there are.
        item.alter(|o| o.areas[0].size = [21.0, 10.0]);
        let area = &item.product().areas[0];
        assert!(area.cover > 0.99 && area.stretch < 0.001, "{} {}", area.cover, area.stretch);
        let (least, most) = true_to_size(item.product(), area);
        assert!(least > 0.99 && most < 1.01, "{least} {most}");
        let mesh = item.product().mesh();
        let panel = mesh.panel(area.panel).unwrap();
        // Right on the print is right on the product, up is up, and a quarter of the way round is at its side.
        let quarter = std::f32::consts::TAU * 3.5 / 4.0;
        let (side, normal) = mesh.at(panel, vec2(quarter, 2.0)).unwrap();
        let (front, _) = mesh.at(panel, Vec2::ZERO).unwrap();
        assert!((side - front).abs_diff_eq(Vec3::new(3.5, 2.0, -3.5), 0.01), "{side} {front}");
        assert!(normal.x > 0.99);

        // All of it grows together, so a print keeps its place, and 25 cm no longer goes round 22.
        item.alter(|o| o.grow(2.0));
        assert!(item.own.as_ref().unwrap().measures().abs_diff_eq(Vec3::new(14.0, 48.0, 14.0), 0.02));
        assert_eq!(item.product().areas[0].size(false), vec2(42.0, 20.0));
        item.alter(|o| o.grow(0.5));
        item.alter(|o| o.areas[0].size = [25.0, 10.0]);
        assert!(item.product().areas[0].cover < 0.9);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_case_lying_down_can_be_stood_up() {
        let dir = folder("case");
        let mut item = Item::own(bring(&dir, "Case", &block(Vec3::new(0.072, 0.01, 0.147))));
        item.alter(|o| o.stand(Up::Z));
        let own = item.own.as_ref().unwrap();
        assert!(own.measures().abs_diff_eq(Vec3::new(7.2, 14.7, 1.0), 0.01), "{}", own.measures());
        let area = &item.product().areas[0];
        let size = area.size(false);
        assert!(size.x > 6.0 && size.x <= 7.2 && size.y > 13.0 && size.y <= 14.7, "{size}");
        assert!(area.cover > 0.99 && area.stretch < 1e-4 && area.yaw.abs() < 1e-3);
        for (side, yaw) in [(Side::Back, PI), (Side::Left, PI / 2.0), (Side::Right, -PI / 2.0)] {
            item.alter(|o| o.areas = vec![o.suggest(side).unwrap()]);
            let area = &item.product().areas[0];
            assert!((area.yaw.abs() - yaw.abs()).abs() < 1e-3 && area.yaw * yaw > -1e-3 || side == Side::Back);
            let (pos, normal) =
                item.product().mesh().at(item.product().mesh().panel(area.panel).unwrap(), Vec2::ZERO).unwrap();
            assert!(normal.dot(side.out()) > 0.99 && pos.dot(side.out()) > 0.4);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    const PI: f32 = std::f32::consts::PI;

    #[test]
    fn a_ball_says_how_far_a_print_on_it_is_off() {
        let dir = folder("ball");
        let ring = |i: usize| (i as f32 / 40.0 * PI).sin_cos();
        let line: Vec<(f32, f32)> = (1..40).map(|i| (ring(i).0 * 0.1, -ring(i).1 * 0.1)).collect();
        let mut item = Item::own(bring(&dir, "Ball", &lathe(&line, 80)));
        let mut off = vec![];
        for wide in [3.0, 8.0, 15.0] {
            item.alter(|o| o.areas[0].size = [wide, wide]);
            let area = &item.product().areas[0];
            assert!(area.cover > 0.98, "{wide}: {}", area.cover);
            off.push(area.stretch);
            let art = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 40, 255]));
            let study = crate::study::Study::new(&art, 64, 64, true);
            let layer = item.place("art/a.svg", 1.0, study.visible, area);
            let said = crate::study::check(&study, &layer, &item, &item.lineup[0]);
            assert_eq!(said.iter().any(|f| f.title == "Bends out of shape"), wide > 10.0, "{wide}");
        }
        assert!(off[0] < 0.01 && off[1] < STRETCHED && off[2] > STRETCHED, "{off:?}");
        let suggested = item.own.as_ref().unwrap().suggest(Side::Front).unwrap();
        assert!(suggested.size.iter().all(|s| (6.0..18.0).contains(s)), "{suggested:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Drawing programs fill a flat face with needles that all meet in one corner of it.
    #[test]
    fn a_flat_back_made_of_needles_takes_a_print_all_over() {
        let dir = folder("needles");
        // A phone case: a round tin pulled apart into four corners, 7.6 by 15.2 cm.
        let bend = (0..=8).map(|i| (i as f32 / 16.0 * PI).sin_cos());
        let rim: Vec<(f32, f32)> = bend.map(|(s, c)| (0.009 + 0.003 * s, -0.003 * c)).chain([(0.012, 0.008)]).collect();
        let mut raw = lathe(&rim, 64);
        for p in raw.points.iter_mut().filter(|p| p.x != 0.0 || p.z != 0.0) {
            *p += Vec3::new(0.026_f32.copysign(p.x), 0.0, 0.064_f32.copysign(p.z));
        }
        let mut item = Item::own(bring(&dir, "Case", &raw));
        let spot = item.own.as_ref().unwrap().suggest(Side::Bottom).unwrap();
        assert!(spot.size[0] >= 5.5 && spot.size[1] >= 12.0, "{spot:?}");
        item.alter(|o| o.areas = vec![spot]);
        let area = &item.product().areas[0];
        assert!(area.cover == 1.0 && area.stretch < 0.005, "{} {}", area.cover, area.stretch);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Generators give crowded, bumpy surfaces. The print must still come out straight and the right size.
    #[test]
    fn a_rough_generated_model_still_works() {
        let dir = folder("rough");
        let line: Vec<(f32, f32)> = (0..=420).map(|i| (0.5, i as f32 / 420.0 * 2.0 - 1.0)).collect();
        let mut raw = lathe(&line, 360);
        let mut dice = 7_u32;
        for p in &mut raw.points {
            let mut roll = || {
                dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (dice >> 16) as f32 / 65536.0 - 0.5
            };
            *p += Vec3::new(roll(), roll(), roll()) * 0.003;
        }
        let mut item = Item::own(bring(&dir, "Rough", &raw));
        item.alter(|o| o.grow(20.0 / o.measures().y));
        item.alter(|o| o.areas[0].size = [10.0, 12.0]);
        let area = &item.product().areas[0];
        assert!(area.cover > 0.99 && area.stretch < STRETCHED, "{} {}", area.cover, area.stretch);
        let mesh = item.product().mesh();
        let at = |u: f32, v: f32| mesh.at(mesh.panel(area.panel).unwrap(), vec2(u, v)).unwrap().0;
        // A radius of 5 cm: 4 cm round is 45.8 degrees.
        let (sin, cos) = 0.8_f32.sin_cos();
        assert!(
            at(4.0, 0.0).distance(at(0.0, 0.0) + Vec3::new(sin * 5.0, 0.0, cos * 5.0 - 5.0)) < 0.2,
            "{}",
            at(4.0, 0.0)
        );
        assert!((at(0.0, 5.0) - at(0.0, -5.0)).abs_diff_eq(Vec3::Y * 10.0, 0.25), "{}", at(0.0, 5.0) - at(0.0, -5.0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pressing_a_product_marks_a_print_area_there() {
        let dir = folder("press");
        let mut item = Item::own(bring(&dir, "Bottle", &bottle()));
        let own = item.own.clone().unwrap();
        let spot = own.press(Vec3::new(0.2, 1.0, 3.5)).unwrap();
        assert!((Vec3::from(spot.at) * own.unit()).abs_diff_eq(Vec3::new(0.0, 1.0, 3.5), 0.02), "{:?}", spot.at);
        item.layers.push(item.place("art/a.png", 1.0, [0.0, 0.0, 1.0, 1.0], &item.product().areas[0]));
        assert_eq!(item.put_area(None, spot.clone()), "Front 2", "another one on the same side");
        assert_eq!(item.put_area(Some("Front 2"), spot), "Front 2", "moved, but not renamed");
        let spot = own.press(Vec3::new(-2.8, -8.0, 2.1)).unwrap();
        assert!((Vec3::from(spot.at) * own.unit()).abs_diff_eq(Vec3::new(-2.8, -8.0, 2.1), 0.02));
        assert_eq!(item.put_area(Some("Front"), spot), "Left");
        assert_eq!(item.layers[0].area, "Left", "the artwork goes along");

        let (wide, up) = (item.layers[0].width, item.layers[0].y);
        item.grow(0.5);
        assert!((item.layers[0].width - wide / 2.0).abs() < 1e-3 && (item.layers[0].y - up / 2.0).abs() < 1e-3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_shared_folder_carries_the_product_with_it() {
        let (dir, other) = (folder("share"), folder("share-other"));
        let mut p = Project::sample();
        p.add(Item::own(bring(&dir, "Water bottle", &bottle())), |_| [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((p.current, p.item().layers.len()), (1, 1), "the artwork comes along");
        p.item_mut().alter(|o| {
            o.surface = Surface::Matte;
            o.sizes = vec![("Large".into(), 30.0), ("Small".into(), 24.0)];
            o.areas.push(o.suggest(Side::Back).unwrap());
        });
        p.save(&dir).unwrap();
        std::fs::create_dir_all(other.join(FOLDER)).unwrap();
        for f in [crate::project::FILE, "products/Water bottle.mesh"] {
            std::fs::copy(dir.join(f), other.join(f)).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();

        let q = Project::load(&other).unwrap();
        assert_eq!(q, p);
        let made = q.item().product();
        assert_eq!(made.sizes.iter().map(|s| s.name).collect::<Vec<_>>(), ["Small", "Large"]);
        assert_eq!((made.scale(0), made.scale(1)), (Vec2::ONE, Vec2::splat(1.25)));
        assert_eq!(made.areas.iter().map(|a| a.name).collect::<Vec<_>>(), ["Front", "Back"]);
        assert_eq!(made.mesh().panels.len(), 3);

        // An older Platen must say no rather than drop it, and only then.
        let version =
            |dir: &Path| std::fs::read_to_string(dir.join(crate::project::FILE)).unwrap().contains("\"version\": 2");
        assert!(version(&other));
        let plain = folder("share-plain");
        Project::sample().save(&plain).unwrap();
        assert!(!version(&plain));

        // Losing the model must not cost the rest of the work, as saving a project without it would.
        std::fs::write(other.join("products/Water bottle.mesh"), b"nonsense").unwrap();
        assert!(Project::load(&other).unwrap_err().contains("Water bottle"));
        std::fs::remove_file(other.join("products/Water bottle.mesh")).unwrap();
        assert!(Project::load(&other).unwrap_err().contains("Water bottle"));
        let text = std::fs::read_to_string(other.join(crate::project::FILE)).unwrap();
        std::fs::write(other.join(crate::project::FILE), text.replace("products/Water", "../products/Water")).unwrap();
        assert!(Project::load(&other).unwrap_err().contains("outside its project"));
        for d in [other, plain] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn nonsense_in_a_project_file_is_put_right() {
        let dir = folder("nonsense");
        let mut p = Project::sample();
        p.add(Item::own(bring(&dir, "Bottle", &bottle())), |_| [0.0, 0.0, 1.0, 1.0]);
        p.save(&dir).unwrap();
        let file = dir.join(crate::project::FILE);
        let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let own = &mut v["items"][1]["own"];
        own["sizes"] = serde_json::json!([["Huge", 1e30], ["Minus", -4.0]]);
        let spot = own["areas"][0].clone();
        let mut far = spot.clone();
        (far["name"], far["at"], far["size"]) =
            ("Far".into(), serde_json::json!([1e9, 0, 0]), serde_json::json!([1e9, 0]));
        own["areas"] = vec![spot.clone(), spot, far].into();
        std::fs::write(&file, v.to_string()).unwrap();
        let q = Project::load(&dir).unwrap();
        let own = q.item().own.as_ref().unwrap();
        assert_eq!(own.sizes, [("Minus".to_string(), HEIGHTS.0), ("Huge".to_string(), HEIGHTS.1)]);
        assert_eq!(own.areas.len(), 2);
        assert!(q.item().product().mesh().vertices.iter().all(|v| v.pos.is_finite() && v.uv.is_finite()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
