//! Reads a 3D model somebody made or downloaded, and turns it into a clean solid to print on.
//!
//! The file comes from anywhere, and a panic would close the app, so nothing in it is trusted: every
//! offset and count is checked before it is used.

use crate::mesh::{EDGE_MAX, Material, Mesh, Panel, Vertex};
use crate::sew::live::Walk;
use crate::shade;
use glam::{DMat3, DVec3, Mat4, Quat, Vec2, Vec3};
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use std::fmt::Write;
use std::path::Path;

/// Solids are kept this long on their longest side, about as long as a garment, so that light is
/// baked into both alike. Their real size is decided later.
pub const LONGEST: f32 = 75.0;
/// More than a generator makes; beyond it the file is a mistake, or wants to fill the memory.
const MOST: usize = 5_000_000;
/// Finer than this shows no difference on screen, and makes everything slower.
const PLENTY: usize = 100_000;
/// Faces that meet at less than this are one smooth surface, as a cosine: 40°.
pub const SMOOTH: f32 = 0.766;

const DAMAGED: &str = "This file is damaged or not a 3D model";

/// A surface as bare triangles, with shared corners.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub points: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
}

impl Raw {
    /// The smallest box around it: its lowest and its highest corner.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let points = self.tris.iter().flatten().map(|i| self.points[*i as usize]);
        points.fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)))
    }
}

/// Whether Platen can read the file as a product.
pub fn readable(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb") || e.eq_ignore_ascii_case("gltf"))
}

/// The model in a .glb or .gltf file, with y up.
pub fn read(path: &Path) -> Result<Raw, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes, path.parent().unwrap_or(Path::new("")))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gltf {
    scene: Option<usize>,
    #[serde(default)]
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    meshes: Vec<Shape>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(default)]
    buffer_views: Vec<Slice>,
    #[serde(default)]
    buffers: Vec<Store>,
    #[serde(default)]
    extensions_required: Vec<String>,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(default)]
    children: Vec<usize>,
    mesh: Option<usize>,
    matrix: Option<[f32; 16]>,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
}

#[derive(Deserialize)]
struct Shape {
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
    #[serde(default = "triangles")]
    mode: u32,
}

fn triangles() -> u32 {
    4
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slice {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Deserialize)]
struct Store {
    uri: Option<String>,
}

fn parse(bytes: &[u8], folder: &Path) -> Result<Raw, String> {
    let (json, packed) = if bytes.starts_with(b"glTF") { chunks(bytes).ok_or(DAMAGED)? } else { (bytes, None) };
    let g: Gltf = serde_json::from_slice(json).map_err(|_| DAMAGED)?;
    if g.extensions_required.iter().any(|e| e.contains("draco") || e.contains("meshopt")) {
        return Err("This model is compressed in a way Platen cannot read. Save it again without compression".into());
    }
    let mut stores = vec![];
    for b in &g.buffers {
        stores.push(match &b.uri {
            None => packed.ok_or(DAMAGED)?.to_vec(),
            Some(uri) => fetch(uri, folder)?,
        });
    }
    let mut out = Raw::default();
    let roots: Vec<usize> = match g.scenes.get(g.scene.unwrap_or(0)) {
        Some(s) => s.nodes.clone(),
        // No scene: everything that is not part of something else.
        None => (0..g.nodes.len()).filter(|n| !g.nodes.iter().any(|o| o.children.contains(n))).collect(),
    };
    let mut seen = vec![false; g.nodes.len()];
    let mut todo: Vec<(usize, Mat4)> = roots.into_iter().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((n, parent)) = todo.pop() {
        let node = g.nodes.get(n).ok_or(DAMAGED)?;
        // Each node hangs in one place only; a file that says otherwise could go round for ever.
        if std::mem::replace(&mut seen[n], true) {
            continue;
        }
        let own = node.matrix.map_or_else(
            || {
                Mat4::from_scale_rotation_translation(
                    node.scale.map_or(Vec3::ONE, Vec3::from),
                    node.rotation.map_or(Quat::IDENTITY, |r| Quat::from_array(r).normalize()),
                    node.translation.map_or(Vec3::ZERO, Vec3::from),
                )
            },
            |m| Mat4::from_cols_array(&m),
        );
        let here = parent * own;
        todo.extend(node.children.iter().map(|c| (*c, here)));
        if let Some(m) = node.mesh {
            for p in &g.meshes.get(m).ok_or(DAMAGED)?.primitives {
                gather(&g, &stores, p, here, &mut out)?;
            }
        }
    }
    if out.tris.is_empty() {
        return Err("There is no solid shape in this file".into());
    }
    Ok(out)
}

/// The two parts of a .glb: a description, and the numbers it describes.
fn chunks(bytes: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let part = |from: usize, kind: &[u8; 4]| {
        let head = bytes.get(from..from.checked_add(8)?)?;
        let len = u32::from_le_bytes(head[..4].try_into().ok()?) as usize;
        (&head[4..] == kind).then_some(())?;
        bytes.get(from + 8..(from + 8).checked_add(len)?)
    };
    let json = part(12, b"JSON")?;
    Some((json, part(20 + json.len(), b"BIN\0")))
}

/// What a .gltf keeps outside itself, or written out in letters inside itself.
fn fetch(uri: &str, folder: &Path) -> Result<Vec<u8>, String> {
    use base64::Engine;
    if let Some(data) = uri.strip_prefix("data:") {
        let (_, text) = data.split_once("base64,").ok_or(DAMAGED)?;
        return base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| DAMAGED.into());
    }
    let mut name = vec![];
    let mut letters = uri.bytes();
    while let Some(b) = letters.next() {
        let hex = |b: Option<u8>| char::from(b.unwrap_or(0)).to_digit(16);
        name.push(if b == b'%' {
            let (a, b) = (hex(letters.next()).ok_or(DAMAGED)?, hex(letters.next()).ok_or(DAMAGED)?);
            (a * 16 + b) as u8
        } else {
            b
        });
    }
    let name = String::from_utf8(name).map_err(|_| DAMAGED)?;
    let path = crate::project::art_path(folder, &name).ok_or("This model keeps its parts in another folder")?;
    std::fs::read(&path).map_err(|e| format!("This model needs {name} beside it: {e}"))
}

/// Add one piece of a model to the rest.
fn gather(g: &Gltf, stores: &[Vec<u8>], p: &Primitive, place: Mat4, out: &mut Raw) -> Result<(), String> {
    if !(4..=6).contains(&p.mode) {
        return Ok(()); // loose points and lines have no surface
    }
    let Some(position) = p.attributes.get("POSITION") else { return Ok(()) };
    let first = out.points.len() as u32;
    let points = numbers(g, stores, *position, "VEC3")?;
    let count = points.len() as u32 / 3;
    out.points.extend(
        points.chunks_exact(3).map(|p| place.transform_point3(Vec3::from_array([0, 1, 2].map(|i| p[i] as f32)))),
    );
    let order: Vec<u32> = match p.indices {
        Some(i) => numbers(g, stores, i, "SCALAR")?.into_iter().map(|v| v as u32).collect(),
        None => (0..count).collect(),
    };
    if order.iter().any(|i| *i >= count) {
        return Err(DAMAGED.into());
    }
    let mirrored = place.determinant() < 0.0;
    let mut add = |a: u32, b: u32, c: u32| {
        let t = if mirrored { [a, c, b] } else { [a, b, c] };
        out.tris.push(t.map(|i| first + i));
    };
    match p.mode {
        4 => order.chunks_exact(3).for_each(|t| add(t[0], t[1], t[2])),
        5 => order
            .windows(3)
            .enumerate()
            .for_each(|(n, t)| if n % 2 == 0 { add(t[0], t[1], t[2]) } else { add(t[1], t[0], t[2]) }),
        _ => order.get(1..).unwrap_or_default().windows(2).for_each(|t| add(order[0], t[0], t[1])),
    }
    if out.tris.len() > MOST || out.points.len() > MOST * 3 {
        return Err("This model is too detailed. Save it again with fewer triangles: 100,000 is plenty".into());
    }
    Ok(())
}

/// Every number an accessor covers, in order. Indices fit in an f64 exactly, so it serves for both.
fn numbers(g: &Gltf, stores: &[Vec<u8>], accessor: usize, kind: &str) -> Result<Vec<f64>, String> {
    let a = g.accessors.get(accessor).ok_or(DAMAGED)?;
    if a.sparse.is_some() {
        return Err("This model is stored in a way Platen cannot read. Open it in Blender and export it again".into());
    }
    let width = match a.component_type {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        _ => return Err(DAMAGED.into()),
    };
    if a.kind != kind {
        return Err(DAMAGED.into());
    }
    let each = if kind == "VEC3" { 3 } else { 1 };
    let found = || {
        let view = g.buffer_views.get(a.buffer_view?)?;
        let data = stores.get(view.buffer)?.get(view.byte_offset..view.byte_offset.checked_add(view.byte_length)?)?;
        let data = data.get(a.byte_offset..)?;
        let stride = view.byte_stride.unwrap_or(width * each).max(width * each);
        // The count is only a claim, so hold it against what is there before reserving memory.
        let need = a.count.checked_sub(1)?.checked_mul(stride)?.checked_add(width * each)?;
        (need <= data.len()).then_some((data, stride))
    };
    let (data, stride) = found().ok_or(DAMAGED)?;
    let mut out = Vec::with_capacity(a.count * each);
    for n in 0..a.count {
        for b in data[n * stride..][..width * each].chunks_exact(width) {
            let (v, full) = match a.component_type {
                5120 => (f64::from(b[0] as i8), 127.0),
                5121 => (f64::from(b[0]), 255.0),
                5122 => (f64::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
                5123 => (f64::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
                5125 => (f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
                _ => (f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
            };
            out.push(if a.normalized { (v / full).max(-1.0) } else { v });
        }
    }
    Ok(out)
}

/// A clean, shaded solid, [`LONGEST`] on its longest side with its middle at the origin. With it comes
/// the length of that side in the file, in metres if whoever made the file kept to the standard.
pub fn solid(raw: Raw) -> Result<(Mesh, f32), String> {
    let (lo, hi) = raw.bounds();
    let longest = (hi - lo).max_element();
    if !(longest.is_finite() && longest > 0.0 && raw.points.iter().all(|p| p.is_finite())) {
        return Err(DAMAGED.into());
    }
    let mut raw = raw;
    raw.points.iter_mut().for_each(|p| *p = (*p - (lo + hi) / 2.0) / longest * LONGEST);
    // Files split corners where colours or shading change. Join them again, then thin out crowded ones.
    let mut raw = join(&raw, LONGEST / 1e5);
    thin(&mut raw, PLENTY);
    // What is in too many loose pieces to thin out that way is put on a coarser and coarser grid instead.
    let mut cells = 320.0;
    while raw.tris.len() > PLENTY * 2 {
        raw = join(&raw, LONGEST / cells);
        cells *= 0.8;
    }
    if raw.tris.is_empty() {
        return Err("There is no solid shape in this file".into());
    }
    let corner = |i: u32| raw.points[i as usize];
    let volume: f32 = raw.tris.iter().map(|t| corner(t[0]).dot(corner(t[1]).cross(corner(t[2])))).sum();
    if volume < 0.0 {
        raw.tris.iter_mut().for_each(|t| t.swap(1, 2)); // inside out
    }
    let mut mesh = smooth(&raw);
    divide(&mut mesh, LONGEST / 40.0);
    shade::occlude(&mut mesh, 22.0);
    Ok((mesh, longest))
}

/// Take away the edges that matter least to the shape, one by one, until `keep` triangles are left
/// (Garland and Heckbert, 1997). An edge stays if without it the surface would fold over.
fn thin(raw: &mut Raw, keep: usize) {
    const GONE: u32 = u32::MAX;
    let mut left = raw.tris.len();
    if left <= keep {
        return;
    }
    let (points, tris) = (&mut raw.points, &mut raw.tris);
    let cross = |[p, q, r]: [Vec3; 3]| (q - p).cross(r - p);

    // How far from the planes a corner was on it would be at x, squared and added up: x·Ax + 2b·x + c.
    type Planes = (DMat3, DVec3, f64);
    let add = |to: &mut Planes, q: Planes| *to = (to.0 + q.0, to.1 + q.1, to.2 + q.2);
    let plane = |n: Vec3, p: Vec3, weight: f32| -> Planes {
        let (n, w) = (n.as_dvec3(), f64::from(weight));
        let d = -n.dot(p.as_dvec3());
        (DMat3::from_cols(n * n.x, n * n.y, n * n.z) * w, n * d * w, d * d * w)
    };
    let mut planes = vec![(DMat3::ZERO, DVec3::ZERO, 0.0); points.len()];
    let mut around: Vec<Vec<u32>> = vec![vec![]; points.len()];
    let mut edges: HashMap<(u32, u32), (u32, Vec3)> = HashMap::new();
    for (n, t) in tris.iter().enumerate() {
        let c = cross(t.map(|i| points[i as usize]));
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            around[a as usize].push(n as u32);
            add(&mut planes[a as usize], plane(c.normalize_or_zero(), points[a as usize], c.length()));
            edges.entry((a.min(b), a.max(b))).or_insert((0, c)).0 += 1;
        }
    }
    // The rim of an open sheet has to hold its place, too.
    for ((a, b), _) in edges.iter().filter(|e| e.1.0 == 1) {
        let (p, q) = (points[*a as usize], points[*b as usize]);
        let wall = plane((q - p).cross(edges[&(*a, *b)].1).normalize_or_zero(), p, p.distance_squared(q) * 10.0);
        [a, b].into_iter().for_each(|i| add(&mut planes[*i as usize], wall));
    }

    // What it costs to make one corner of two, and where it goes then.
    let judge = |points: &[Vec3], planes: &[Planes], a: u32, b: u32| -> (f32, Vec3) {
        let (p, q) = (points[a as usize].as_dvec3(), points[b as usize].as_dvec3());
        let mut sum = planes[a as usize];
        add(&mut sum, planes[b as usize]);
        let cost = |x: DVec3| x.dot(sum.0 * x) + 2.0 * sum.1.dot(x) + sum.2;
        let middle = (p + q) / 2.0;
        // The best place there is, pulled a little to the middle: in a flat part the planes leave it open.
        let pull = (sum.0.x_axis.x + sum.0.y_axis.y + sum.0.z_axis.z) * 1e-3 + 1e-12;
        let best = middle - (sum.0 + DMat3::IDENTITY * pull).inverse() * (sum.0 * middle + sum.1);
        let near = best.is_finite() && best.distance(middle) < p.distance(q);
        let to = [p, q].into_iter().chain(near.then_some(best));
        let to = to.fold(middle, |a, b| if cost(b) < cost(a) { b } else { a });
        // Where nothing else decides, short ones go first.
        ((cost(to).max(0.0) + p.distance_squared(q) * 1e-6) as f32, to.as_vec3())
    };
    // The cost, whose bits sort as it does; the edge; and how often its ends had changed by then.
    let mut changed = vec![0_u32; points.len()];
    let mut next: BinaryHeap<Reverse<(u32, [u32; 2], [u32; 2])>> =
        edges.keys().map(|(a, b)| Reverse((judge(points, &planes, *a, *b).0.to_bits(), [*a, *b], [0, 0]))).collect();
    drop(edges);
    while left > keep {
        let Some(Reverse((_, [a, b], then))) = next.pop() else { break };
        let crowd = around[a as usize].len() + around[b as usize].len();
        if then != [a, b].map(|i| changed[i as usize]) || crowd > 200 {
            continue;
        }
        let (_, to) = judge(points, &planes, a, b);
        let of = |i: u32| around[i as usize].iter().copied();
        let (both, rest): (Vec<u32>, Vec<u32>) =
            of(a).chain(of(b)).partition(|t| [a, b].iter().all(|i| tris[*t as usize].contains(i)));
        let beside =
            |i: u32| of(i).flat_map(|t| tris[t as usize]).filter(|o| *o != a && *o != b).collect::<BTreeSet<_>>();
        // `both` has each of them twice. Only the corners across from the edge may be next to both its
        // ends, or a thin part would pinch shut.
        let pinches = both.len() > 4 || beside(a).intersection(&beside(b)).count() * 2 != both.len();
        let folds = rest.iter().any(|t| {
            let t = tris[*t as usize];
            let old = cross(t.map(|i| points[i as usize]));
            let new = cross(t.map(|i| if i == a || i == b { to } else { points[i as usize] }));
            new.dot(old) <= old.length() * new.length() * 0.3
        });
        if pinches || folds {
            continue;
        }
        left -= both.len() / 2;
        both.iter().for_each(|t| tris[*t as usize] = [GONE; 3]);
        let mut near = BTreeSet::new();
        for t in &rest {
            let t = &mut tris[*t as usize];
            *t = t.map(|i| if i == b { a } else { i });
            near.extend(t.iter().copied().filter(|i| *i != a));
        }
        points[a as usize] = to;
        let other = planes[b as usize];
        add(&mut planes[a as usize], other);
        (around[a as usize], around[b as usize]) = (rest, vec![]);
        [a, b].into_iter().for_each(|i| changed[i as usize] += 1);
        for i in near {
            around[i as usize].retain(|t| tris[*t as usize][0] != GONE);
            let ends = [a, i].map(|i| changed[i as usize]);
            next.push(Reverse((judge(points, &planes, a, i).0.to_bits(), [a, i], ends)));
        }
    }
    tris.retain(|t| t[0] != GONE);
}

/// Put everything within the same small cube on one point, and drop what is left without a surface.
fn join(raw: &Raw, cube: f32) -> Raw {
    let mut spots: HashMap<[i32; 3], u32> = HashMap::new();
    let mut sums: Vec<(Vec3, f32)> = vec![];
    let moved: Vec<u32> = raw
        .points
        .iter()
        .map(|p| {
            let n = *spots.entry((*p / cube).round().as_ivec3().to_array()).or_insert_with(|| {
                sums.push((Vec3::ZERO, 0.0));
                sums.len() as u32 - 1
            });
            let s = &mut sums[n as usize];
            *s = (s.0 + *p, s.1 + 1.0);
            n
        })
        .collect();
    let points: Vec<Vec3> = sums.into_iter().map(|(p, n)| p / n).collect();
    let mut known = std::collections::HashSet::new();
    let tris = raw
        .tris
        .iter()
        .map(|t| t.map(|i| moved[i as usize]))
        .filter(|&[a, b, c]| {
            let first = [a, b, c].iter().position(|i| *i == a.min(b).min(c)).unwrap_or(0);
            let turned = [[a, b, c], [b, c, a], [c, a, b]][first];
            let [p, q, r] = [a, b, c].map(|i| points[i as usize]);
            (q - p).cross(r - p).length_squared() > 1e-12 && known.insert(turned)
        })
        .collect();
    Raw { points, tris }
}

/// Drawing programs fill a flat face with a fan of needles, which nothing lies well on. Turn the edge between two
/// triangles in one plane the other way wherever that makes them rounder (Delaunay). The shape stays the same.
fn tidy(m: &mut Mesh) {
    const SHARED: u32 = u32::MAX;
    let (points, all) = (&m.vertices, &mut m.indices);
    let mut edges: HashMap<(u32, u32), u32> = HashMap::with_capacity(all.len());
    for e in 0..all.len() {
        let ends = (all[e], all[e / 3 * 3 + (e + 1) % 3]);
        edges.entry(ends).and_modify(|e| *e = SHARED).or_insert(e as u32);
    }
    let mut next: Vec<(u32, u32)> = edges.keys().copied().filter(|(a, b)| a < b).collect();
    next.sort_unstable(); // the same file always gives the same product
    while let Some((a, b)) = next.pop() {
        let (Some(&e), Some(&o)) = (edges.get(&(a, b)), edges.get(&(b, a))) else { continue };
        if e == SHARED || o == SHARED {
            continue;
        }
        let (e, o) = (e as usize, o as usize);
        let (c, d) = (all[e / 3 * 3 + (e + 2) % 3], all[o / 3 * 3 + (o + 2) % 3]);
        if c == d || edges.contains_key(&(c, d)) || edges.contains_key(&(d, c)) {
            continue;
        }
        let [p, q, r, s] = [a, b, c, d].map(|i| points[i as usize].pos);
        let (one, two) = ((q - p).cross(r - p), (p - q).cross(s - q));
        let n = if one.length_squared() > two.length_squared() { one } else { two }.normalize_or_zero();
        if (r - p).dot(n).abs().max((s - p).dot(n).abs()) > LONGEST * 1e-6 {
            continue;
        }
        let flat = |a: Vec3, b: Vec3| (a.dot(b), a.cross(b).dot(n));
        let (at_r, at_s) = (flat(p - r, q - r), flat(q - s, p - s));
        let sure = (p - r).length() * (q - r).length() * (q - s).length() * (p - s).length() * 1e-4;
        let rounder = at_r.0 * at_s.1 + at_s.0 * at_r.1 < -sure;
        if !rounder || (s - p).cross(r - p).dot(n) <= 0.0 || (q - s).cross(r - s).dot(n) <= 0.0 {
            continue;
        }
        let (e, o) = (e / 3 * 3, o / 3 * 3);
        for (t, corners) in [(e, [a, d, c]), (o, [d, b, c])] {
            all[t..t + 3].copy_from_slice(&corners);
        }
        edges.remove(&(a, b));
        edges.remove(&(b, a));
        for (t, k) in [(e, 0), (e, 1), (e, 2), (o, 0), (o, 1), (o, 2)] {
            let ends = (all[t + k], all[t + (k + 1) % 3]);
            // An edge that more than two triangles meet at stays as it is.
            let here = edges.entry(ends).or_insert((t + k) as u32);
            if *here != SHARED {
                *here = (t + k) as u32;
            }
            if ends != (c, d) && ends != (d, c) {
                next.push((ends.0.min(ends.1), ends.0.max(ends.1)));
            }
        }
    }
}

/// Cut long triangles up, so that shade can change across a face that was drawn as one.
fn divide(m: &mut Mesh, most: f32) {
    tidy(m);
    while m.indices.len() < PLENTY {
        let before = m.indices.len();
        let mut halves: HashMap<(u32, u32), u32> = HashMap::new();
        let points = &mut m.vertices;
        // Both triangles along an edge see the same length, so both cut it, and at the same point.
        let mut half = |a: u32, b: u32| {
            let (p, q) = (points[a as usize], points[b as usize]);
            (p.pos.distance(q.pos) > most).then(|| {
                *halves.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    // It leans between the two, so that cutting up a flat strip does not show on a round side.
                    let normal = (p.normal + q.normal).normalize_or(p.normal);
                    points.push(Vertex { pos: (p.pos + q.pos) / 2.0, normal, ..p });
                    points.len() as u32 - 1
                })
            })
        };
        let mut tris: Vec<[u32; 3]> = Vec::with_capacity(before);
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]];
            match [half(a, b), half(b, c), half(c, a)] {
                [None, None, None] => tris.push([a, b, c]),
                [Some(x), Some(y), Some(z)] => tris.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]),
                // Turn it until the first edge is cut, and with two cuts, until the third is the whole one.
                [x, y, z] => {
                    let (a, b, c, x, y) = match (x, y, z) {
                        (Some(x), y, None) => (a, b, c, x, y),
                        (None, Some(y), z) => (b, c, a, y, z),
                        (x, _, Some(z)) => (c, a, b, z, x),
                        _ => unreachable!("all three or none were cut"),
                    };
                    match y {
                        None => tris.extend([[a, x, c], [x, b, c]]),
                        Some(y) => tris.extend([[a, x, c], [x, y, c], [x, b, y]]),
                    }
                }
            }
        }
        m.indices = tris.into_flattened();
        if m.indices.len() == before {
            break;
        }
        tidy(m);
    }
    m.panels[0].indices = 0..m.indices.len() as u32;
}

/// Corners with normals: shared across a smooth surface, separate at a sharp edge.
fn smooth(raw: &Raw) -> Mesh {
    let face = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| raw.points[i as usize]);
        (b - a).cross(c - a)
    };
    let mut around: Vec<Vec<u32>> = vec![vec![]; raw.points.len()];
    for (n, t) in raw.tris.iter().enumerate() {
        t.iter().for_each(|i| around[*i as usize].push(n as u32));
    }
    let faces: Vec<Vec3> = raw.tris.iter().map(face).collect();
    let units: Vec<Vec3> = faces.iter().map(|f| f.normalize_or_zero()).collect();
    let mut known: HashMap<(u32, [i16; 3]), u32> = HashMap::new();
    let mut m = Mesh::default();
    for (n, t) in raw.tris.iter().enumerate() {
        for &i in t {
            let near = &around[i as usize];
            // Thousands of slivers meeting in one point would take for ever, and are flat anyway.
            let sum = if near.len() > 500 {
                units[n]
            } else {
                near.iter().filter(|o| units[**o as usize].dot(units[n]) > SMOOTH).map(|o| faces[*o as usize]).sum()
            };
            let normal = sum.normalize_or(units[n]);
            let key = (i, (normal * 1000.0).to_array().map(|v| v as i16));
            m.indices.push(*known.entry(key).or_insert_with(|| {
                m.vertices.push(Vertex {
                    pos: raw.points[i as usize],
                    normal,
                    uv: Vec2::ZERO,
                    ao: Vec2::ONE,
                    edge: Vec2::splat(EDGE_MAX),
                });
                m.vertices.len() as u32 - 1
            }));
        }
    }
    m.panels.push(Panel {
        name: "solid",
        material: Material::Ceramic,
        indices: 0..m.indices.len() as u32,
        uv_min: Vec2::ZERO,
        uv_max: Vec2::ZERO,
        flat: Vec2::ZERO,
    });
    m
}

/// The two halves of a .glb file in one.
fn packed(json: &serde_json::Value, bin: &[u8]) -> Vec<u8> {
    let mut json = json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
    for (kind, part) in [(b"JSON", &json[..]), (b"BIN\0", bin)] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(kind);
        out.extend(part);
    }
    out
}

/// A product as a .glb file, in metres, every panel an object of its own. Its UVs are centimetres on the pattern.
/// With a walk it moves: every step is a shape that all corners go to, one after the other.
pub fn glb(m: &Mesh, color: impl Fn(&Panel) -> [u8; 3], walk: Option<&Walk>) -> Vec<u8> {
    let mut bin: Vec<u8> = m.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
    let mut views = vec![serde_json::json!({ "buffer": 0, "byteLength": bin.len() })];
    let mut add = |values: Vec<f32>| {
        let at = bin.len();
        bin.extend(values.into_iter().flat_map(f32::to_le_bytes));
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": at, "byteLength": bin.len() - at }));
    };
    add(m.vertices.iter().flat_map(|v| (v.pos / 100.0).to_array()).collect());
    add(m.vertices.iter().flat_map(|v| v.normal.normalize_or(Vec3::Y).to_array()).collect());
    add(m.vertices.iter().flat_map(|v| [v.uv.x, -v.uv.y]).collect());
    let steps = walk.map_or(&[][..], |w| &w.steps);
    for s in steps {
        let old = || s.iter().zip(&m.vertices);
        add(old().flat_map(|(to, v)| ((to.0 - v.pos) / 100.0).to_array()).collect());
        add(old()
            .flat_map(|(to, v)| (to.1.normalize_or(Vec3::Y) - v.normal.normalize_or(Vec3::Y)).to_array())
            .collect());
    }
    // At the start nothing has been left behind, and at every step after that only that step counts.
    if let Some(w) = walk {
        let n = w.steps.len();
        add((0..=n).map(|i| i as f32 * w.every).collect());
        add((0..=n).flat_map(|i| (0..n).map(move |k| if i == k + 1 { 1.0 } else { 0.0 })).collect());
    }
    let all = |view: usize, kind: &str| serde_json::json!({ "bufferView": view, "componentType": 5126, "count": m.vertices.len(), "type": kind });
    let ends = |mut a: serde_json::Value, (lo, hi): (Vec3, Vec3)| {
        (a["min"], a["max"]) = (lo.to_array().to_vec().into(), hi.to_array().to_vec().into());
        a
    };
    let (lo, hi) = m.bounds();
    let mut accessors = vec![ends(all(1, "VEC3"), (lo / 100.0, hi / 100.0)), all(2, "VEC3"), all(3, "VEC2")];
    let mut targets = vec![];
    for (i, s) in steps.iter().enumerate() {
        let off = s.iter().zip(&m.vertices).map(|(to, v)| (to.0 - v.pos) / 100.0);
        let far = off.fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
        targets.push(serde_json::json!({ "POSITION": accessors.len(), "NORMAL": accessors.len() + 1 }));
        accessors.push(ends(all(4 + i * 2, "VEC3"), far));
        accessors.push(all(5 + i * 2, "VEC3"));
    }
    let panels = accessors.len();
    let (mut meshes, mut nodes, mut materials) = (vec![], vec![], vec![]);
    for (n, p) in m.panels.iter().enumerate() {
        accessors.push(serde_json::json!({
            "bufferView": 0, "byteOffset": p.indices.start * 4, "componentType": 5125,
            "count": p.indices.len(), "type": "SCALAR",
        }));
        let [r, g, b] = color(p).map(|v| crate::art::LINEAR[v as usize]);
        materials.push(serde_json::json!({
            "name": p.name, "doubleSided": true,
            "pbrMetallicRoughness": { "baseColorFactor": [r, g, b, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.9 },
        }));
        let attributes = serde_json::json!({ "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 });
        let primitive = serde_json::json!({ "attributes": attributes, "indices": panels + n, "material": n });
        let mut mesh = serde_json::json!({ "name": p.name, "primitives": [primitive] });
        if walk.is_some() {
            mesh["primitives"][0]["targets"] = targets.clone().into();
            mesh["weights"] = vec![0.0; targets.len()].into();
        }
        meshes.push(mesh);
        nodes.push(serde_json::json!({ "name": p.name, "mesh": n }));
    }
    let mut animations = vec![];
    if let Some(w) = walk {
        let (n, times) = (w.steps.len(), accessors.len());
        accessors.push(serde_json::json!({
            "bufferView": 4 + n * 2, "componentType": 5126, "count": n + 1, "type": "SCALAR",
            "min": [0.0], "max": [n as f32 * w.every],
        }));
        accessors.push(serde_json::json!({
            "bufferView": 5 + n * 2, "componentType": 5126, "count": (n + 1) * n, "type": "SCALAR",
        }));
        let go = |i: usize| serde_json::json!({ "sampler": 0, "target": { "node": i, "path": "weights" } });
        animations.push(serde_json::json!({
            "name": "walk",
            "samplers": [{ "input": times, "output": times + 1, "interpolation": "LINEAR" }],
            "channels": (0..nodes.len()).map(go).collect::<Vec<_>>(),
        }));
    }
    let mut json = serde_json::json!({
        "asset": { "version": "2.0", "generator": "Platen" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes, "meshes": meshes, "materials": materials, "accessors": accessors, "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !animations.is_empty() {
        json["animations"] = animations.into();
    }
    packed(&json, &bin)
}

/// A name that every program reading these files takes: letters, digits and underscores.
fn plain(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) { format!("_{s}") } else { s }
}

/// A product as an .obj file in centimetres, and the .mtl file beside it, called `mtl`, that holds its colours.
pub fn obj(m: &Mesh, color: impl Fn(&Panel) -> [u8; 3], mtl: &str) -> (String, String) {
    let (mut out, mut dyes) = (format!("# Platen, centimetres\nmtllib {mtl}\n"), String::new());
    for v in &m.vertices {
        let (p, n) = (v.pos, v.normal.normalize_or(Vec3::Y));
        _ = writeln!(out, "v {:.4} {:.4} {:.4}\nvt {:.4} {:.4}", p.x, p.y, p.z, v.uv.x, v.uv.y);
        _ = writeln!(out, "vn {:.4} {:.4} {:.4}", n.x, n.y, n.z);
    }
    for (i, p) in m.panels.iter().enumerate() {
        let name = format!("{}_{i}", plain(p.name)); // two that differ only by an accent stay two
        let [r, g, b] = color(p).map(|c| f32::from(c) / 255.0);
        _ = writeln!(dyes, "newmtl {name}\nKd {r:.4} {g:.4} {b:.4}\nNs 10\nillum 1\n");
        _ = writeln!(out, "o {name}\nusemtl {name}");
        for t in m.indices[p.indices.start as usize..p.indices.end as usize].chunks_exact(3) {
            let [a, b, c] = [t[0] + 1, t[1] + 1, t[2] + 1];
            _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    }
    (out, dyes)
}

/// A product as a .usda file, in centimetres, every panel a mesh of its own with its colour.
pub fn usd(m: &Mesh, color: impl Fn(&Panel) -> [u8; 3], name: &str) -> String {
    let list = |it: &mut dyn Iterator<Item = String>| it.collect::<Vec<_>>().join(", ");
    let triple = |v: Vec3| format!("({:.4}, {:.4}, {:.4})", v.x, v.y, v.z);
    let root = format!("p_{}", plain(name));
    let mut out = format!(
        "#usda 1.0\n(\n    defaultPrim = \"{root}\"\n    metersPerUnit = 0.01\n    upAxis = \"Y\"\n)\n\n\
         def Xform \"{root}\"\n{{\n"
    );
    for (i, p) in m.panels.iter().enumerate() {
        // Every mesh has points of its own here.
        let on = &m.indices[p.indices.start as usize..p.indices.end as usize];
        let mut number = HashMap::new();
        let mut used = vec![];
        let mut at = Vec::with_capacity(on.len());
        for i in on {
            at.push(*number.entry(*i).or_insert_with(|| {
                used.push(m.vertices[*i as usize]);
                used.len() - 1
            }));
        }
        let of = format!("{}_{i}", plain(p.name));
        let [r, g, b] = color(p).map(|v| crate::art::LINEAR[v as usize]);
        _ = write!(
            out,
            "    def Mesh \"{of}\" (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )\n    {{\n\
             \x20       uniform bool doubleSided = 1\n        uniform token subdivisionScheme = \"none\"\n\
             \x20       int[] faceVertexCounts = [{}]\n        int[] faceVertexIndices = [{}]\n\
             \x20       point3f[] points = [{}]\n\
             \x20       normal3f[] normals = [{}] (\n            interpolation = \"vertex\"\n        )\n\
             \x20       texCoord2f[] primvars:st = [{}] (\n            interpolation = \"vertex\"\n        )\n\
             \x20       rel material:binding = </{root}/{of}_cloth>\n    }}\n\n\
             \x20   def Material \"{of}_cloth\"\n    {{\n\
             \x20       token outputs:surface.connect = </{root}/{of}_cloth/look.outputs:surface>\n\n\
             \x20       def Shader \"look\"\n        {{\n\
             \x20           uniform token info:id = \"UsdPreviewSurface\"\n\
             \x20           color3f inputs:diffuseColor = ({r:.4}, {g:.4}, {b:.4})\n\
             \x20           float inputs:roughness = 0.9\n            token outputs:surface\n        }}\n    }}\n\n",
            list(&mut on.chunks_exact(3).map(|_| "3".into())),
            list(&mut at.iter().map(usize::to_string)),
            list(&mut used.iter().map(|v| triple(v.pos))),
            list(&mut used.iter().map(|v| triple(v.normal.normalize_or(Vec3::Y)))),
            list(&mut used.iter().map(|v| format!("({:.4}, {:.4})", v.uv.x, v.uv.y))),
        );
    }
    out + "}\n"
}

/// Models to try things on, made here so that no file of anybody else's is needed.
#[cfg(test)]
pub mod tests {
    use super::*;

    /// A model as a .glb file, with one node that `place`s it.
    pub fn glb(raw: &Raw, place: Mat4) -> Vec<u8> {
        let mut bin: Vec<u8> = raw.tris.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let at = bin.len();
        bin.extend(raw.points.iter().flat_map(|p| p.to_array()).flat_map(f32::to_le_bytes));
        let json = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [1] }],
            "nodes": [{ "mesh": 0 }, { "children": [0], "matrix": place.to_cols_array() }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 1 }, "indices": 0 }] }],
            "accessors": [
                { "bufferView": 0, "componentType": 5125, "count": raw.tris.len() * 3, "type": "SCALAR" },
                { "bufferView": 1, "componentType": 5126, "count": raw.points.len(), "type": "VEC3" },
            ],
            "bufferViews": [
                { "buffer": 0, "byteLength": at },
                { "buffer": 0, "byteOffset": at, "byteLength": bin.len() - at },
            ],
            "buffers": [{ "byteLength": bin.len() }],
        });
        packed(&json, &bin)
    }

    /// A closed tube around the y axis, through (radius, height) at each step from the bottom up.
    pub fn lathe(line: &[(f32, f32)], sides: u32) -> Raw {
        let mut r = Raw::default();
        for (radius, y) in line {
            for s in 0..sides {
                let a = s as f32 / sides as f32 * std::f32::consts::TAU;
                r.points.push(Vec3::new(a.sin() * radius, *y, a.cos() * radius));
            }
        }
        for ring in 0..line.len() as u32 - 1 {
            for s in 0..sides {
                let (a, b) = (ring * sides + s, ring * sides + (s + 1) % sides);
                r.tris.extend([[a, b, b + sides], [a, b + sides, a + sides]]);
            }
        }
        for (y, ring) in [(line[0].1, 0), (line[line.len() - 1].1, line.len() as u32 - 1)] {
            let middle = r.points.len() as u32;
            r.points.push(Vec3::new(0.0, y, 0.0));
            for s in 0..sides {
                let (a, b) = (ring * sides + s, ring * sides + (s + 1) % sides);
                r.tris.push(if ring == 0 { [middle, b, a] } else { [middle, a, b] });
            }
        }
        r
    }

    /// A bottle 24 cm tall and 7 cm across, in metres.
    pub fn bottle() -> Raw {
        lathe(&[(0.035, 0.0), (0.035, 0.18), (0.015, 0.21), (0.015, 0.24)], 96)
    }

    /// A solid block: width, height and depth.
    pub fn block(size: Vec3) -> Raw {
        let points = (0..8).map(|i| (Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32) - 0.5) * size);
        let quads = [[4, 5, 7, 6], [1, 0, 2, 3], [5, 1, 3, 7], [0, 4, 6, 2], [6, 7, 3, 2], [0, 1, 5, 4]];
        let tris = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        Raw { points: points.collect(), tris }
    }

    fn area(m: &Mesh) -> f32 {
        let p = |i: u32| m.vertices[i as usize].pos;
        m.indices.chunks_exact(3).map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() / 2.0).sum()
    }

    #[test]
    fn a_model_comes_in_whole_and_the_right_way_out() {
        // A mirrored placement turns every face over, and the reader must turn it back.
        for place in [Mat4::IDENTITY, Mat4::from_scale(Vec3::new(-2.0, 2.0, 2.0)), Mat4::from_translation(Vec3::ONE)] {
            let raw = parse(&glb(&block(Vec3::new(0.1, 0.2, 0.05)), place), Path::new("")).unwrap();
            let (m, longest) = solid(raw).unwrap();
            assert!((longest - 0.2 * place.y_axis.y).abs() < 1e-6);
            let (lo, hi) = m.bounds();
            assert!((hi - lo).abs_diff_eq(Vec3::new(37.5, 75.0, 18.75), 1e-3) && (lo + hi).length() < 1e-3);
            assert!((area(&m) / (2.0 * (37.5 * 75.0 + 37.5 * 18.75 + 75.0 * 18.75)) - 1.0).abs() < 1e-4);
            for v in &m.vertices {
                assert!(v.normal.dot(v.pos) > 0.0, "a face of the block looks inwards");
                assert!(v.normal.abs().max_element() > 0.999, "its edges are sharp");
            }
        }
    }

    #[test]
    fn what_goes_out_says_the_same_in_every_format() {
        let raw = parse(&glb(&bottle(), Mat4::IDENTITY), Path::new("")).unwrap();
        let (m, _) = solid(raw).unwrap();
        let (corners, faces) = (m.vertices.len(), m.indices.len() / 3);
        let up = |by: f32| m.vertices.iter().map(|v| (v.pos + Vec3::Y * by, v.normal)).collect();
        let walk = Walk { mesh: m.clone(), steps: vec![up(10.0), up(-10.0), up(0.0)], every: 0.5 };

        let file = super::glb(&m, |_| [255, 0, 0], Some(&walk));
        assert_eq!(parse(&file, Path::new("")).unwrap().tris.len(), faces);
        let json: serde_json::Value =
            serde_json::from_slice(&file[20..20 + u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize])
                .unwrap();
        let bin = &file[file.len() - json["buffers"][0]["byteLength"].as_u64().unwrap() as usize..];
        let read = |n: &serde_json::Value| -> Vec<f32> {
            let a = &json["accessors"][n.as_u64().unwrap() as usize];
            let v = &json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let (at, long) =
                (v["byteOffset"].as_u64().unwrap_or(0) as usize, v["byteLength"].as_u64().unwrap() as usize);
            bin[at..at + long].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
        };
        let targets = json["meshes"][0]["primitives"][0]["targets"].as_array().unwrap();
        for (t, by) in targets.iter().zip([0.1, -0.1, 0.0]) {
            assert!(read(&t["POSITION"]).chunks_exact(3).all(|p| (p[1] - by).abs() < 1e-5 && p[0] == 0.0));
        }
        let go = &json["animations"][0]["samplers"][0];
        assert_eq!(read(&go["input"]), [0.0, 0.5, 1.0, 1.5]);
        assert_eq!(read(&go["output"]), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

        let (obj, mtl) = obj(&m, |_| [255, 0, 0], "a.mtl");
        let count = |start: &str| obj.lines().filter(|l| l.starts_with(start)).count();
        assert_eq!((count("v "), count("vt "), count("vn "), count("f ")), (corners, corners, corners, faces));
        assert!(obj.contains("mtllib a.mtl") && mtl.contains("Kd 1.0000 0.0000 0.0000"));

        let usd = usd(&m, |_| [255, 0, 0], "Kundin’s 2nd T-shirt");
        assert!(usd.starts_with("#usda 1.0\n") && usd.is_ascii());
        assert_eq!(usd.matches('{').count(), usd.matches('}').count());
        let list = |of: &str| usd.split(&format!("{of} = [")).nth(1).unwrap().split(']').next().unwrap();
        assert_eq!(list("faceVertexCounts").split(", ").count(), faces);
        assert_eq!(list("faceVertexIndices").split(", ").count(), faces * 3);
        assert_eq!(list("point3f[] points").matches('(').count(), corners);
    }

    #[test]
    fn inside_out_and_crowded_models_are_put_right() {
        let mut raw = lathe(&[(1.0, 0.0), (1.0, 2.0)], 24);
        raw.tris.iter_mut().for_each(|t| t.swap(0, 1));
        let (m, _) = solid(raw).unwrap();
        assert!(m.vertices.iter().all(|v| v.normal.dot(v.pos) > 0.0));

        let line: Vec<(f32, f32)> = (0..500).map(|i| (1.0, i as f32 * 0.01)).collect();
        let raw = lathe(&line, 400);
        assert!(raw.tris.len() > 390_000);
        let (m, _) = solid(raw).unwrap();
        assert!((10_000..=PLENTY * 3).contains(&m.indices.len()), "{}", m.indices.len());
        let want = std::f32::consts::TAU * 15.0 * (75.0 + 15.0);
        assert!((area(&m) / want - 1.0).abs() < 0.01, "{} of {want}", area(&m));
    }

    #[test]
    fn no_damage_gets_past_the_reader() {
        let good = glb(&bottle(), Mat4::IDENTITY);
        assert_eq!(parse(&good, Path::new("")).unwrap().tris.len(), bottle().tris.len());
        for cut in (0..good.len()).step_by(37) {
            assert!(parse(&good[..cut], Path::new("")).is_err(), "accepted a file cut at {cut}");
        }
        // Any byte may be anything: it may read as another model, but must not bring the app down.
        let mut dice = 1_u32;
        for _ in 0..3000 {
            let mut bad = good.clone();
            for _ in 0..4 {
                dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let json = 1200.min(good.len());
                bad[dice as usize % json] = (dice >> 24) as u8;
            }
            let _ = parse(&bad, Path::new(""));
        }
        let mut nan = bottle();
        nan.points[3].x = f32::NAN;
        assert!(solid(nan).is_err());
        assert!(solid(Raw { points: vec![Vec3::ONE; 3], tris: vec![[0, 1, 2]] }).is_err());
    }

    #[test]
    fn says_why_it_cannot_read_a_file() {
        let said = |json: &str| parse(json.as_bytes(), Path::new("/nowhere")).unwrap_err();
        assert!(said(r#"{"extensionsRequired":["KHR_draco_mesh_compression"]}"#).contains("compressed"));
        assert!(said(r#"{"buffers":[{"uri":"../../secret.bin"}]}"#).contains("another folder"));
        assert!(said(r#"{"buffers":[{"uri":"My%20model.bin"}]}"#).contains("My model.bin beside it"));
        assert!(said("{}").contains("no solid shape"));
        assert_eq!(said("solid ascii stl"), DAMAGED);
    }
}
