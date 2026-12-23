//! Patterns as other programs keep them: DXF the way the apparel industry writes it (AAMA, later ASTM D6673).
//! One block for each piece, and what a line is for is told by the number of its layer. See `docs/garments.md`.

use crate::products::INCH;
use crate::sew::cloth::{inside, length, to_segment};
use crate::sew::design::{Design, Line, Piece, Point};
use crate::sew::place::Spot;
use glam::{Vec2, vec2};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

const CUT: &str = "1";
const TURN: &str = "2";
const CURVE: &str = "3";
const NOTCH: &str = "4";
const FOLD: &str = "6";
const GRAIN: &str = "7";
const INNER: &str = "8";
const HOLE: &str = "11";
const SEW: &str = "14";

/// How far a curve may run beside the points it stands for, cm.
const CLOSE: f32 = 0.06;
/// The most a file may hold; a real one has a few thousand.
const MOST: usize = 2_000_000;

pub fn readable(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf"))
}

pub fn open(path: &Path) -> Result<Design, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    read(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("{name}: {e}"))
}

// --- Reading ---------------------------------------------------------------------------------------

#[derive(Default)]
struct Block {
    name: String,
    at: Vec2,
    /// Layer, points, and whether the line is closed.
    lines: Vec<(String, Vec<Vec2>, bool)>,
    /// Single points: layer and place.
    dots: Vec<(String, Vec2)>,
    texts: Vec<String>,
}

impl Block {
    /// What a text like "Piece Name: front" says.
    fn says(&self, what: &str) -> Option<String> {
        self.texts.iter().find_map(|t| {
            let (k, v) = t.split_once(':')?;
            (k.trim().eq_ignore_ascii_case(what) && !v.trim().is_empty()).then(|| v.trim().to_string())
        })
    }

    fn on(&self, layer: &str) -> Vec<(Vec<Vec2>, bool)> {
        let all = self.lines.iter().filter(|l| l.0 == layer).map(|l| (l.1.clone(), l.2)).collect();
        chained(all)
    }
}

/// Lines that end where others start, joined.
fn chained(mut lines: Vec<(Vec<Vec2>, bool)>) -> Vec<(Vec<Vec2>, bool)> {
    let same = |a: Vec2, b: Vec2| a.distance(b) < 0.05;
    let mut out = vec![];
    while let Some((mut line, mut closed)) = lines.pop() {
        while !closed {
            let end = line[line.len() - 1];
            if line.len() > 2 && same(end, line[0]) {
                line.pop();
                closed = true;
                break;
            }
            let next = lines.iter().position(|(l, c)| !c && (same(l[0], end) || same(l[l.len() - 1], end)));
            let Some(n) = next else { break };
            let mut more = lines.swap_remove(n).0;
            if !same(more[0], end) {
                more.reverse();
            }
            line.extend_from_slice(&more[1..]);
        }
        if closed && line.len() > 3 && same(line[0], line[line.len() - 1]) {
            line.pop();
        }
        out.push((line, closed));
    }
    out.reverse();
    out
}

pub fn read(text: &str) -> Result<Design, String> {
    let mut lines = text.lines();
    let pairs = std::iter::from_fn(|| Some((lines.next()?.trim().parse::<i32>().ok()?, lines.next()?.trim())));
    let pairs: Vec<(i32, &str)> = pairs.take(MOST).collect();
    if !pairs.contains(&(0, "SECTION")) {
        return Err("This is not a DXF file Platen can read. Save it as a plain (ASCII) DXF".into());
    }
    let mut blocks: Vec<Block> = vec![];
    let mut loose = Block::default();
    let mut placed: HashMap<String, Vec2> = HashMap::new();
    let (mut section, mut unit, mut open) = ("", None, false);
    // A polyline goes on over many entities until its SEQEND.
    let mut poly: Option<(String, Vec<Vec2>, bool)> = None;
    let mut i = 0;
    while i < pairs.len() {
        let end = (i + 1..pairs.len()).find(|n| pairs[*n].0 == 0).unwrap_or(pairs.len());
        let (kind, of) = (pairs[i], &pairs[i + 1..end]);
        let get = |code: i32| of.iter().find(|p| p.0 == code).map(|p| p.1);
        let num = |code: i32| get(code).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0);
        let layer = || get(8).unwrap_or("0").to_string();
        let at = vec2(num(10), num(20));
        i = end;
        if kind.0 != 0 {
            continue;
        }
        if kind.1 == "SECTION" {
            section = get(2).unwrap_or("");
            if let Some(n) = of.iter().position(|p| p.1 == "$INSUNITS") {
                let code = of[n + 1..].iter().find(|p| p.0 == 70).map(|p| p.1);
                unit = code.and_then(|c| {
                    Some(match c {
                        "1" => INCH,
                        "4" => 0.1,
                        "5" => 1.0,
                        "6" => 100.0,
                        _ => return None,
                    })
                });
            }
        }
        let into = if section == "BLOCKS" && open { blocks.last_mut().unwrap_or(&mut loose) } else { &mut loose };
        match kind.1 {
            "BLOCK" => {
                blocks.push(Block { name: get(2).unwrap_or("").into(), at, ..Block::default() });
                open = true;
            }
            "ENDBLK" => open = false,
            "INSERT" => _ = placed.insert(get(2).unwrap_or("").into(), at),
            "POLYLINE" => poly = Some((layer(), vec![], num(70) as i32 & 1 == 1)),
            "VERTEX" => {
                if let Some(p) = &mut poly {
                    p.1.push(at);
                }
            }
            "SEQEND" => into.lines.extend(poly.take().filter(|p| p.1.len() > 1)),
            "LWPOLYLINE" => {
                let mut line: Vec<Vec2> = vec![];
                for (code, v) in of {
                    let v = v.parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(0.0);
                    match (code, line.last_mut()) {
                        (10, _) => line.push(vec2(v, 0.0)),
                        (20, Some(l)) => l.y = v,
                        _ => {}
                    }
                }
                if line.len() > 1 {
                    into.lines.push((layer(), line, num(70) as i32 & 1 == 1));
                }
            }
            "LINE" => into.lines.push((layer(), vec![at, vec2(num(11), num(21))], false)),
            "ARC" | "CIRCLE" => {
                let (from, mut to) = if kind.1 == "ARC" { (num(50), num(51)) } else { (0.0, 360.0) };
                if to <= from {
                    to += 360.0;
                }
                let n = 64;
                let on =
                    |k: i32| at + Vec2::from_angle((from + (to - from) * k as f32 / n as f32).to_radians()) * num(40);
                into.lines.push((layer(), (0..=n).map(on).collect(), false));
            }
            "POINT" => into.dots.push((layer(), at)),
            "TEXT" => into.texts.extend(get(1).map(String::from)),
            _ => {}
        }
    }
    let outlined = |b: &Block| [CUT, SEW].iter().any(|l| b.on(l).iter().any(|l| l.1 && l.0.len() > 2));
    let mut pieces: Vec<Block> = blocks.into_iter().filter(outlined).collect();
    if pieces.is_empty() {
        // Not from a pattern program: every closed line is a piece, unless it lies in another one.
        let all = chained(loose.lines.iter().map(|l| (l.1.clone(), l.2)).collect());
        let closed: Vec<Vec<Vec2>> = all.into_iter().filter(|l| l.1 && l.0.len() > 2).map(|l| l.0).collect();
        let within = |l: &Vec<Vec2>| closed.iter().any(|o| o != l && inside(o, l[0]));
        for outer in closed.iter().filter(|l| !within(l)) {
            let mut b = Block { name: format!("piece {}", pieces.len() + 1), ..Block::default() };
            b.lines.push((CUT.into(), outer.clone(), true));
            let inner = closed.iter().filter(|l| *l != outer && inside(outer, l[0]));
            b.lines.extend(inner.map(|l| (HOLE.into(), l.clone(), true)));
            pieces.push(b);
        }
    }
    if pieces.is_empty() {
        return Err("There is no closed outline in it, so there is nothing to cut".into());
    }
    let unit = match loose.says("Units").or_else(|| pieces[0].says("Units")).as_deref() {
        Some(u) if u.eq_ignore_ascii_case("english") => INCH,
        Some(u) if u.eq_ignore_ascii_case("metric") => 0.1,
        _ => unit.unwrap_or_else(|| {
            let all = pieces.iter().flat_map(|b| &b.lines).flat_map(|l| &l.1);
            let (lo, hi) = all.fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
            if (hi - lo).max_element() > 250.0 { 0.1 } else { 1.0 }
        }),
    };
    // shortcut: of a graded nest only the sample size is read; work the growth out of the others when people bring nests.
    let sample = loose.says("Sample Size").or_else(|| {
        let mut sizes: Vec<String> = pieces.iter().filter_map(|b| b.says("Size")).collect();
        sizes.dedup();
        sizes.get(sizes.len() / 2).cloned()
    });
    if let Some(s) = &sample
        && pieces.iter().any(|b| b.says("Size").as_ref() == Some(s))
    {
        pieces.retain(|b| b.says("Size").is_none_or(|t| t == *s));
    }
    let mut d = Design::default();
    d.sizes = vec![sample.unwrap_or_else(|| "One size".into())];
    for b in &pieces {
        let at = placed.get(&b.name).copied().unwrap_or_default() - b.at;
        if let Some(p) = piece(b, d.free_id(), unit, at) {
            let name = d.free_name(&p.name, p.id);
            d.pieces.push(Piece { name, ..p });
        }
    }
    if d.pieces.is_empty() {
        return Err("None of its outlines can be cut".into());
    }
    spread(&mut d);
    Ok(d.tidied())
}

/// The area within a line, positive when it runs counter-clockwise.
fn area(l: &[Vec2]) -> f32 {
    (0..l.len()).map(|i| l[i].perp_dot(l[(i + 1) % l.len()])).sum::<f32>() / 2.0
}

fn piece(b: &Block, id: u32, unit: f32, at: Vec2) -> Option<Piece> {
    let scaled = |l: Vec<Vec2>| -> Vec<Vec2> {
        let mut l: Vec<Vec2> = l.into_iter().map(|p| p * unit).collect();
        l.dedup_by(|a, b| a.distance(*b) < 0.01);
        l
    };
    let largest = |layer: &str| {
        let closed = b.on(layer).into_iter().filter(|l| l.1).map(|l| scaled(l.0)).filter(|l| l.len() > 2);
        closed.max_by(|a, b| area(a).abs().total_cmp(&area(b).abs()))
    };
    // It is drawn along where it is sewn. Without such a line, where it is cut has to do.
    let cut = largest(CUT);
    let mut line = largest(SEW).or_else(|| cut.clone())?;
    if area(&line) < 0.0 {
        line.reverse();
    }
    let off =
        |p: Vec2, l: &[Vec2]| (0..l.len()).map(|i| to_segment(p, l[i], l[(i + 1) % l.len()])).fold(f32::MAX, f32::min);
    let margin = cut.map_or(0.0, |cut| {
        // The middle one of many: allowances differ from edge to edge.
        let mut all: Vec<f32> = line.windows(2).map(|w| off((w[0] + w[1]) / 2.0, &cut)).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() / 2).copied().unwrap_or(0.0)
    });
    let dots = |layer: &str| -> Vec<Vec2> {
        b.dots.iter().filter(|d| d.0 == layer).map(|d| d.1 * unit).filter(|p| off(*p, &line) < 0.05).collect()
    };
    let mut turns = dots(TURN);
    let fold = b.on(FOLD).into_iter().map(|l| scaled(l.0)).find(|l| l.len() > 1);
    let mut inner: Vec<(Vec<Vec2>, bool, bool)> = vec![];
    for (layer, hole) in [(INNER, false), (HOLE, true)] {
        let all = b.on(layer).into_iter().map(|(l, c)| (scaled(l), c, hole && c));
        inner.extend(all.filter(|l| l.0.len() > 1 && length(&l.0) > 0.3));
    }
    let grain = b.on(GRAIN).into_iter().map(|l| scaled(l.0)).find(|l| l.len() > 1);
    let mut grain = grain.map(|l| l[l.len() - 1] - l[0]);

    // Half a piece, to be cut on folded cloth, is opened up, with the fold upright in the middle.
    let (mut mid, mut even) = (None, false);
    if let Some(f) = fold
        && let Some(whole) = unfolded(&line, f[0], f[f.len() - 1])
    {
        let (a, up) = (f[0], (f[f.len() - 1] - f[0]).normalize_or(Vec2::Y));
        let up = if up.y < 0.0 { -up } else { up };
        let turn = |v: Vec2| vec2(v.perp_dot(up), v.dot(up)); // the fold becomes the y axis
        let far = |p: &Vec2| turn(*p - a);
        line = whole.iter().map(far).collect();
        turns = turns.iter().map(far).flat_map(|p| [p, vec2(-p.x, p.y)]).collect();
        let half: Vec<_> = inner.iter().map(|(l, c, h)| (l.iter().map(far).collect::<Vec<_>>(), *c, *h)).collect();
        let other = half.iter().map(|(l, c, h)| (l.iter().map(|p| vec2(-p.x, p.y)).collect(), *c, *h));
        inner = half.iter().cloned().chain(other).collect();
        grain = grain.map(turn);
        (mid, even) = (Some(vec2(0.0, 0.0)), true);
        if area(&line) < 0.0 {
            line.reverse();
        }
    }
    let (lo, hi) = line.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let mid = mid.unwrap_or((lo + hi) / 2.0);
    let name = b.says("Piece Name").unwrap_or_else(|| b.name.clone()).to_lowercase();
    let points = |l: &[Vec2], closed: bool, turns: &[Vec2]| -> Vec<Point> {
        curves(l, closed, turns).into_iter().map(|p| Point { at: p.at - mid, ..p }).collect()
    };
    let grain = grain.filter(|g| g.length() > 0.1).map_or(0.0, |g| {
        let a = g.x.atan2(g.y).to_degrees();
        // A grain line has no top.
        if a > 90.0 {
            a - 180.0
        } else if a <= -90.0 {
            a + 180.0
        } else {
            a
        }
    });
    Some(Piece {
        lines: inner.iter().map(|(l, c, h)| Line { points: points(l, *c, &[]), closed: *c, hole: *h }).collect(),
        at: at * unit + mid,
        margin: (margin * 100.0).round() / 100.0,
        spot: guess(&name),
        grain: (grain * 10.0).round() / 10.0,
        even,
        ..Piece::new(id, &name, points(&line, true, &turns))
    })
}

/// A half and its mirror image across the line from `a` to `b`, which is part of its outline.
fn unfolded(line: &[Vec2], a: Vec2, b: Vec2) -> Option<Vec<Vec2>> {
    let n = line.len();
    let near = |p: Vec2| (0..n).min_by(|i, j| line[*i].distance(p).total_cmp(&line[*j].distance(p)));
    let (i, j) = (near(a)?, near(b)?);
    let way = (b - a).try_normalize()?;
    let off = |p: Vec2| (p - a).perp_dot(way).abs();
    if i == j || off(line[i]).max(off(line[j])) > 0.3 {
        return None;
    }
    // Round the outline from one end of the fold to the other, the way that leaves the fold.
    let go =
        |from: usize, to: usize| -> Vec<Vec2> { (0..=(to + n - from) % n).map(|k| line[(from + k) % n]).collect() };
    let (x, y) = (go(i, j), go(j, i));
    let out = |l: &[Vec2]| l.iter().map(|p| off(*p)).fold(0.0, f32::max);
    let half = if out(&x) > out(&y) { x } else { y };
    let mirror = |p: Vec2| {
        let d = p - a;
        a + way * d.dot(way) * 2.0 - d
    };
    let back = half[1..half.len() - 1].iter().rev().map(|p| mirror(*p));
    Some(half.iter().copied().chain(back).collect())
}

/// Where it is worn, going by what people call such pieces.
fn guess(name: &str) -> Spot {
    let has = |w: &str| name.contains(w);
    let left = has("left") || has("_l") || has("-l") || name.ends_with(" l");
    let of = |l: Spot, r: Spot| if left { l } else { r };
    if has("sleeve") || has("cuff") {
        of(Spot::LeftArm, Spot::RightArm)
    } else if has("hood") {
        of(Spot::LeftHead, Spot::RightHead)
    } else if has("leg") || has("pant") || has("trouser") {
        match (has("back"), left) {
            (false, true) => Spot::LeftLegFront,
            (false, false) => Spot::RightLegFront,
            (true, true) => Spot::LeftLegBack,
            (true, false) => Spot::RightLegBack,
        }
    } else if has("waist") || has("hem") {
        Spot::Waist
    } else if has("collar") || has("neck") || has("rib") {
        Spot::Neck
    } else if has("skirt") {
        if has("back") { Spot::SkirtBack } else { Spot::SkirtFront }
    } else if has("front") {
        Spot::Front
    } else if has("back") {
        Spot::Back
    } else {
        Spot::Aside
    }
}

/// Lay the pieces out in rows, unless none lies on another already.
pub fn spread(d: &mut Design) {
    let boxes: Vec<_> = d.pieces.iter().map(|p| (p.at, p.bounds())).map(|(at, (a, b))| (at + a, at + b)).collect();
    let meet = |a: &(Vec2, Vec2), b: &(Vec2, Vec2)| a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all();
    if !boxes.iter().enumerate().any(|(i, a)| boxes[..i].iter().any(|b| meet(a, b))) {
        return;
    }
    let (mut at, mut row) = (Vec2::ZERO, 0.0_f32);
    for p in &mut d.pieces {
        let (lo, hi) = p.bounds();
        let size = hi - lo;
        if at.x > 0.0 && at.x + size.x > 220.0 {
            at = vec2(0.0, at.y - row - 5.0);
            row = 0.0;
        }
        p.at = vec2(at.x - lo.x, at.y - hi.y);
        at.x += size.x + 5.0;
        row = row.max(size.y);
    }
}

/// A line of many short stretches as a few curves one can pull. Corners are where the file says, or where it bends.
fn curves(line: &[Vec2], closed: bool, turns: &[Vec2]) -> Vec<Point> {
    let n = line.len();
    let bends = |i: usize| {
        if !closed && (i == 0 || i == n - 1) {
            return true;
        }
        let (a, b, c) = (line[(i + n - 1) % n], line[i], line[(i + 1) % n]);
        (b - a).angle_to(c - b).abs() > 0.35 || turns.iter().any(|t| t.distance(b) < 0.03)
    };
    let mut corners: Vec<usize> = (0..n).filter(|i| bends(*i)).collect();
    if corners.is_empty() {
        corners = (0..4).map(|k| k * n / 4).collect(); // a ring
        corners.dedup();
    }
    let mut out: Vec<Point> = vec![];
    let count = corners.len();
    for (k, &from) in corners.iter().enumerate() {
        if !closed && k + 1 == count {
            break;
        }
        let to = corners[(k + 1) % count];
        let steps = if to > from { to - from } else { to + n - from };
        let part: Vec<Vec2> = (0..=steps).map(|s| line[(from + s) % n]).collect();
        for [a, b, c, _] in fitted(&part, 0) {
            let last = out.last_mut();
            match last {
                Some(l) if l.at == a => l.after = b - a,
                _ => out.push(Point { after: b - a, ..Point::new(a) }),
            }
            // The handle that ends here belongs to the next point, which comes with the next curve.
            out.push(Point { before: c, ..Point::new(Vec2::NAN) });
        }
    }
    joined(out, line, closed, &corners)
}

/// Curves were noted as start points, each followed by the handle that belongs to the next start.
fn joined(list: Vec<Point>, line: &[Vec2], closed: bool, corners: &[usize]) -> Vec<Point> {
    let mut out: Vec<Point> = vec![];
    let mut handle = None;
    for p in list {
        if p.at.is_nan() {
            handle = Some(p.before);
            continue;
        }
        let before = handle.take().map_or(Vec2::ZERO, |h: Vec2| h - p.at);
        out.push(Point { before, ..p });
    }
    let last = handle.take();
    if closed {
        if let (Some(h), Some(first)) = (last, out.first_mut()) {
            first.before = h - first.at;
        }
    } else if let Some(end) = corners.last().map(|c| line[*c]) {
        out.push(Point { before: last.map_or(Vec2::ZERO, |h| h - end), ..Point::new(end) });
    }
    for p in &mut out {
        for h in [&mut p.before, &mut p.after] {
            if h.length() < 0.01 {
                *h = Vec2::ZERO;
            }
        }
    }
    out
}

/// Curves through a line, as few as keep close to it: least squares, and a cut where the worst of it is.
fn fitted(p: &[Vec2], deep: u32) -> Vec<[Vec2; 4]> {
    let (a, d) = (p[0], p[p.len() - 1]);
    let straight = p.iter().map(|q| to_segment(*q, a, d)).fold(0.0, f32::max);
    if p.len() == 2 || straight < CLOSE / 3.0 {
        return vec![[a, a, d, d]];
    }
    let total = length(p);
    let mut walked = 0.0;
    let mut t: Vec<f32> = vec![0.0];
    for w in p.windows(2) {
        walked += w[0].distance(w[1]);
        t.push(walked / total);
    }
    // The way it sets out and arrives: its first two stretches, followed back to where they come from.
    let way = |a: Vec2, b: Vec2, c: Vec2| {
        let (near, next) = ((b - a).normalize_or_zero(), (c - b).normalize_or_zero());
        (near * 1.5 - next * 0.5).normalize_or(near)
    };
    let n = p.len();
    let (start, end) = (way(p[0], p[1], p[2]), way(p[n - 1], p[n - 2], p[n - 3]));
    let mut best = ([a, a, d, d], f32::MAX, p.len() / 2);
    for _ in 0..6 {
        let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (q, &t) in p.iter().zip(&t) {
            let s = 1.0 - t;
            let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            let (u, v, rest) = (start * b1, end * b2, *q - a * (b0 + b1) - d * (b2 + b3));
            (c00, c01, c11) = (c00 + u.dot(u), c01 + u.dot(v), c11 + v.dot(v));
            (x0, x1) = (x0 + u.dot(rest), x1 + v.dot(rest));
        }
        let det = c00 * c11 - c01 * c01;
        let third = a.distance(d) / 3.0;
        let (mut m, mut n) = (third, third);
        if det.abs() > 1e-9 {
            (m, n) = ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det);
        }
        if m < 0.01 || n < 0.01 || m.max(n) > total * 2.0 {
            (m, n) = (third, third);
        }
        let c = [a, a + start * m, d + end * n, d];
        let on = |t: f32| {
            let s = 1.0 - t;
            c[0] * s * s * s + c[1] * 3.0 * s * s * t + c[2] * 3.0 * s * t * t + c[3] * t * t * t
        };
        let worst = p.iter().zip(&t).enumerate().map(|(i, (q, t))| (i, on(*t).distance(*q)));
        let worst = worst.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        if worst.1 < best.1 {
            best = (c, worst.1, worst.0);
        }
        // Slide every point to where the curve passes it.
        for (q, t) in p.iter().zip(&mut t) {
            let s = 1.0 - *t;
            let way = ((c[1] - c[0]) * s * s + (c[2] - c[1]) * 2.0 * s * *t + (c[3] - c[2]) * *t * *t) * 3.0;
            *t = (*t + (*q - on(*t)).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
        }
    }
    if best.1 < CLOSE || deep > 8 || p.len() < 4 {
        return vec![best.0];
    }
    let cut = best.2.clamp(1, p.len() - 2);
    let mut out = fitted(&p[..=cut], deep + 1);
    out.extend(fitted(&p[cut..], deep + 1));
    out
}

// --- Writing ---------------------------------------------------------------------------------------

struct Writer(String);

impl Writer {
    fn pair(&mut self, code: i32, v: impl std::fmt::Display) {
        let _ = write!(self.0, "{code:>3}\r\n{v}\r\n");
    }

    fn point(&mut self, p: Vec2) {
        for (code, v) in [(10, p.x), (20, p.y), (30, 0.0)] {
            self.pair(code, format!("{:.3}", v * 10.0));
        }
    }

    fn start(&mut self, kind: &str, layer: &str) {
        self.pair(0, kind);
        self.pair(8, layer);
    }

    fn line(&mut self, layer: &str, l: &[Vec2], closed: bool) {
        self.start("POLYLINE", layer);
        self.pair(66, 1);
        self.point(Vec2::ZERO);
        self.pair(70, i32::from(closed));
        for p in l {
            self.start("VERTEX", layer);
            self.point(*p);
        }
        self.start("SEQEND", layer);
    }

    fn dot(&mut self, layer: &str, p: Vec2) {
        self.start("POINT", layer);
        self.point(p);
    }

    fn text(&mut self, at: Vec2, s: &str) {
        self.start("TEXT", CUT);
        self.point(at);
        self.pair(40, "5.0");
        self.pair(1, plain(s));
    }
}

/// DXF of this age knows one alphabet.
fn plain(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' }).collect()
}

/// Every piece in the sizes asked for, in millimetres.
pub fn write(d: &Design, sizes: &[usize], title: &str) -> String {
    let mut w = Writer(String::new());
    for (code, v) in [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (0, "ENDSEC")] {
        w.pair(code, v);
    }
    w.pair(0, "SECTION");
    w.pair(2, "BLOCKS");
    let mut names = vec![];
    for &n in sizes {
        let sized = d.sized(n);
        for p in &sized.pieces {
            let safe = |c: char| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' };
            let name: String = format!("{}_{}", p.name, d.sizes[n]).chars().map(safe).take(24).collect();
            let name = format!("{name}_{}", names.len() + 1);
            w.start("BLOCK", CUT);
            w.pair(2, &name);
            w.pair(70, 0);
            w.point(Vec2::ZERO);
            let mid = {
                let (lo, hi) = p.bounds();
                (lo + hi) / 2.0
            };
            let about = [
                format!("Piece Name: {}", p.name),
                format!("Size: {}", d.sizes[n]),
                "Quantity: 1".to_string(),
                format!("Material: {}", sized.fabrics[p.fabric].name),
            ];
            for (i, t) in about.iter().enumerate() {
                w.text(mid - vec2(0.0, i as f32 * 0.8), t);
            }
            w.line(CUT, &p.cut_line(), true);
            w.line(SEW, &p.outline(), true);
            let curved = |i: usize| {
                let before = p.points[(i + p.points.len() - 1) % p.points.len()].after;
                let q = &p.points[i];
                let smooth = (q.before.normalize_or_zero() + q.after.normalize_or_zero()).length() < 0.05;
                smooth && (q.before, q.after, before) != Default::default() && q.before != Vec2::ZERO
            };
            for (i, q) in p.points.iter().enumerate() {
                w.dot(if curved(i) { CURVE } else { TURN }, q.at);
            }
            for at in sized.notches(p.id) {
                w.dot(NOTCH, at);
            }
            let up = Vec2::from_angle((90.0 - p.grain).to_radians()) * 5.0;
            w.line(GRAIN, &[mid - up, mid + up], false);
            let mut edge = p.points.len();
            for l in &p.lines {
                let mut all: Vec<Vec2> = vec![];
                for e in edge..edge + l.edges() {
                    let more = p.line(e);
                    all.extend_from_slice(if all.is_empty() { &more } else { &more[1..] });
                }
                edge += l.edges();
                if l.closed {
                    all.pop();
                }
                w.line(if l.hole { HOLE } else { INNER }, &all, l.closed);
            }
            w.start("ENDBLK", CUT);
            names.push((name, p.at));
        }
    }
    w.pair(0, "ENDSEC");
    w.pair(0, "SECTION");
    w.pair(2, "ENTITIES");
    let about = [
        "ANSI/AAMA-292".to_string(),
        format!("Style Name: {title}"),
        format!("Sample Size: {}", d.sizes[d.base]),
        "Units: METRIC".into(),
        "Creation Program: Platen".into(),
    ];
    for (i, t) in about.iter().enumerate() {
        w.text(vec2(0.0, -(i as f32)), t);
    }
    for (name, at) in names {
        w.start("INSERT", CUT);
        w.pair(2, name);
        w.point(at);
    }
    w.pair(0, "ENDSEC");
    w.pair(0, "EOF");
    w.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sew::blocks;

    fn far(a: &[Vec2], b: &[Vec2]) -> f32 {
        let off = |p: &Vec2| (0..b.len()).map(|i| to_segment(*p, b[i], b[(i + 1) % b.len()])).fold(f32::MAX, f32::min);
        a.iter().map(off).fold(0.0, f32::max)
    }

    #[test]
    fn every_pattern_comes_back_from_a_dxf_as_it_was() {
        for name in blocks::ALL {
            let d = blocks::start(name).unwrap();
            let back = read(&write(&d, &(0..d.sizes.len()).collect::<Vec<_>>(), name)).unwrap();
            assert_eq!(back.pieces.len(), d.pieces.len(), "{name}");
            assert_eq!(back.sizes, [d.sizes[d.base].clone()]);
            for (p, q) in d.pieces.iter().zip(&back.pieces) {
                assert_eq!((&p.name, p.lines.len()), (&q.name, q.lines.len()));
                let at = |p: &Piece| -> Vec<Vec2> { p.outline().iter().map(|v| *v + p.at).collect() };
                let (a, b) = (at(p), at(q));
                assert!(far(&a, &b).max(far(&b, &a)) < 0.12, "{name} {}: {}", p.name, far(&a, &b));
                assert!((p.margin - q.margin).abs() < 0.05, "{name} {}: {} to {}", p.name, p.margin, q.margin);
                assert!(q.points.len() <= p.points.len() + 4, "{} points became {}", p.points.len(), q.points.len());
                assert!((p.grain - q.grain).abs() < 0.2 || (p.grain - q.grain).abs() > 179.8);
            }
        }
    }

    /// Entities as another program might write them: inches, half a piece on a fold, and the outline in parts.
    #[test]
    fn half_a_piece_on_a_fold_is_opened_up() {
        let line = |layer: &str, l: [(f32, f32); 2]| {
            let [(a, b), (c, d)] = l;
            format!("0\nLINE\n8\n{layer}\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n")
        };
        let sides = [
            [(0.0, 0.0), (10.0, 0.0)],
            [(10.0, 20.0), (10.0, 0.0)],
            [(10.0, 20.0), (0.0, 22.0)],
            [(0.0, 22.0), (0.0, 0.0)],
        ];
        let sides: String = sides.map(|s| line("1", s)).concat();
        let text = format!(
            "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nP1\n10\n0\n20\n0\n{sides}{}0\nTEXT\n8\n1\n1\nPiece Name: BACK\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nTEXT\n1\nUnits: ENGLISH\n0\nENDSEC\n0\nEOF\n",
            line("6", [(0.0, 0.0), (0.0, 22.0)])
        );
        let d = read(&text).unwrap();
        let p = &d.pieces[0];
        let (lo, hi) = p.bounds();
        assert_eq!((p.name.as_str(), p.spot, p.even, d.pieces.len()), ("back", Spot::Back, true, 1));
        assert!((hi - lo - vec2(50.8, 55.88)).length() < 0.01, "{lo} {hi}");
        assert!((lo.x + hi.x).abs() < 0.01 && p.symmetric());
    }

    #[test]
    fn nonsense_is_refused_in_words() {
        for bad in
            ["", "hello", "0\nSECTION\n2\nENTITIES\n0\nENDSEC", "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n0\nVERTEX\n10\nNaN"]
        {
            assert!(read(bad).is_err(), "{bad}");
        }
        // Cut off anywhere, it must not bring the window down.
        let whole = write(&blocks::start("T-shirt").unwrap(), &[0], "x");
        (0..whole.len()).step_by(997).for_each(|n| _ = read(&whole[..n]));
    }
}
