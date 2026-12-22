//! How the pieces of a garment meet, so that one design can run across them.
//!
//! Every piece is laid against the body piece it is sewn to, turned and moved but never stretched, so a
//! centimetre of artwork stays a centimetre of cloth on the sleeves too.

use crate::mesh::{Mesh, Panel};
use crate::products::Product;
use glam::{Vec2, vec2};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};

/// The front and the back are each printed with their own picture; the rest of the garment is shared out.
pub const BODY: [&str; 2] = ["front", "back"];
/// Farther than any garment reaches, cm.
const FAR: f32 = 1e4;

/// A piece of cloth as seen from the piece a design is placed on. Lengths are cm on the sized pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub panel: &'static str,
    /// Radians from this piece to the one the design is placed on.
    pub turn: f32,
    /// The middle of the seam, here and there.
    here: Vec2,
    there: Vec2,
    /// The part of the piece that takes ink.
    pub clip: (Vec2, Vec2),
}

impl Piece {
    /// The piece a design is placed on, printed inside a rectangle.
    pub fn itself(panel: &'static str, clip: (Vec2, Vec2)) -> Self {
        Self { panel, turn: 0.0, here: Vec2::ZERO, there: Vec2::ZERO, clip }
    }

    /// From the piece a design is placed on to this one.
    pub fn onto(&self, at: Vec2) -> Vec2 {
        Vec2::from_angle(-self.turn).rotate(at - self.there) + self.here
    }

    /// From this piece to the one a design is placed on.
    pub fn back(&self, at: Vec2) -> Vec2 {
        Vec2::from_angle(self.turn).rotate(at - self.here) + self.there
    }

    pub fn prints(&self, at: Vec2) -> bool {
        at.cmpge(self.clip.0).all() && at.cmple(self.clip.1).all()
    }
}

/// Everything a design placed on `panel` runs on to, that piece first.
pub fn pieces(product: &'static Product, panel: &'static str, size: usize) -> &'static [Piece] {
    type Known = HashMap<(&'static str, &'static str, usize), &'static [Piece]>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    let mut known = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Kept for good, as the catalogue is: a few hundred bytes for each garment, size and side.
    known.entry((product.id, panel, size)).or_insert_with(|| find(product, panel, size).leak())
}

fn find(product: &'static Product, panel: &'static str, size: usize) -> Vec<Piece> {
    let (mesh, scale) = (product.mesh(), product.scale(size));
    let mut mine = walk(product, panel, scale);
    if BODY.contains(&panel) {
        for other in BODY.iter().filter(|b| **b != panel && mesh.panel(b).is_some()) {
            let theirs = walk(product, other, scale);
            for (piece, (lo, hi)) in &mut mine {
                // Sewn to both: each side takes the half that hangs from it.
                let Some((_, (l, h))) = theirs.iter().find(|(p, _)| p.panel == piece.panel) else { continue };
                if *lo + *hi < l + h {
                    piece.clip.1.x = (*hi + l) / 2.0;
                } else {
                    piece.clip.0.x = (*lo + h) / 2.0;
                }
            }
        }
    }
    mine.into_iter().map(|(p, _)| p).collect()
}

/// Follow the seams outwards. With each piece comes the stretch of it, in x, that its seam takes up.
fn walk(product: &'static Product, start: &'static str, scale: Vec2) -> Vec<(Piece, (f32, f32))> {
    let all = (Vec2::splat(-FAR), Vec2::splat(FAR));
    let mut out = vec![(Piece::itself(start, all), (-FAR, FAR))];
    let mut next = VecDeque::from([0]);
    while let Some(i) = next.pop_front() {
        let (from, (lo, hi)) = out[i].clone();
        for (p, seam) in product.mesh().panels.iter().zip(around(product, from.panel)) {
            if BODY.contains(&p.name) || out.iter().any(|(o, _)| o.panel == p.name) {
                continue;
            }
            let seam: Vec<(Vec2, Vec2)> = seam
                .iter()
                .map(|(a, b)| (a * scale, b * scale))
                .filter(|(a, _)| (lo - 0.5..=hi + 0.5).contains(&a.x))
                .collect();
            let Some((turn, there, here, kept)) = fit(seam) else { continue };
            let xs = kept.iter().map(|k| k.1.x);
            let span = (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max));
            let piece = Piece { panel: p.name, turn: from.turn + turn, here, there: from.back(there), clip: all };
            out.push((piece, span));
            next.push_back(out.len() - 1);
        }
    }
    out
}

/// Where each piece of a garment is sewn to one of them. Searching for that takes a while, so once is enough.
fn around(product: &'static Product, panel: &'static str) -> &'static [Vec<(Vec2, Vec2)>] {
    type Known = HashMap<(&'static str, &'static str), &'static [Vec<(Vec2, Vec2)>]>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    let mut known = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    known.entry((product.id, panel)).or_insert_with(|| {
        let mesh = product.mesh();
        let near = mesh.panel(panel).expect("every piece is in the garment");
        // Thread and buttons are not printed on.
        let cloth = |p: &Panel| !crate::sew::trim::is_trim(p.name);
        let sewn = |p: &Panel| if cloth(p) { touching(&mesh, near, &edge(&mesh, p)) } else { vec![] };
        mesh.panels.iter().map(sewn).collect::<Vec<_>>().leak()
    })
}

fn part<'a>(mesh: &'a Mesh, p: &Panel) -> &'a [u32] {
    &mesh.indices[p.indices.start as usize..p.indices.end as usize]
}

/// The vertices along the edge of a piece.
fn edge(mesh: &Mesh, p: &Panel) -> Vec<u32> {
    let mut sides: HashSet<(u32, u32)> = HashSet::new();
    for t in part(mesh, p).chunks_exact(3) {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let side = (t[i].min(t[j]), t[i].max(t[j]));
            if !sides.remove(&side) {
                sides.insert(side); // what is left at the end belongs to one triangle
            }
        }
    }
    let mut out: Vec<u32> = sides.into_iter().flat_map(|(i, j)| [i, j]).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Pattern positions on both pieces wherever the edge of one is sewn to `a`.
fn touching(mesh: &Mesh, a: &Panel, edge: &[u32]) -> Vec<(Vec2, Vec2)> {
    // Sorted by x, so that only a thin slice of the piece has to be searched for each point.
    let mut body: Vec<u32> = part(mesh, a).to_vec();
    let x = |i: &u32| mesh.vertices[*i as usize].pos.x;
    body.sort_unstable_by(|i, j| x(i).total_cmp(&x(j)).then(i.cmp(j)));
    body.dedup();
    let within = |reach: f32| -> Vec<(Vec2, Vec2)> {
        edge.iter()
            .filter_map(|e| {
                let v = mesh.vertices[*e as usize];
                let far = |i: &u32| mesh.vertices[*i as usize].pos.distance_squared(v.pos);
                let from = body.partition_point(|i| x(i) < v.pos.x - reach);
                let near = body[from..].iter().take_while(|i| x(i) <= v.pos.x + reach);
                let n = near.min_by(|i, j| far(i).total_cmp(&far(j)))?;
                (far(n) < reach * reach).then(|| (mesh.vertices[*n as usize].uv, v.uv))
            })
            .collect()
    };
    let sewn = within(0.35);
    // A patch pocket lies on the cloth rather than meeting its edge.
    if sewn.len() < 3 { within(2.5) } else { sewn }
}

/// The turn and the two centres that best lay the second points on the first, and the pairs that agree.
/// Nothing if they do not fit together flat, like a handle that arches from one end to the other.
#[allow(clippy::type_complexity)]
fn fit(mut pairs: Vec<(Vec2, Vec2)>) -> Option<(f32, Vec2, Vec2, Vec<(Vec2, Vec2)>)> {
    let most = pairs.len();
    for _ in 0..6 {
        if pairs.len() < 3 || pairs.len() * 10 < most * 6 {
            return None;
        }
        let n = pairs.len() as f32;
        let (a, b) = pairs.iter().fold((Vec2::ZERO, Vec2::ZERO), |(a, b), p| (a + p.0 / n, b + p.1 / n));
        let turn = pairs.iter().fold(Vec2::ZERO, |t, p| {
            let (x, y) = (p.0 - a, p.1 - b);
            t + vec2(y.dot(x), y.perp_dot(x))
        });
        let turn = turn.y.atan2(turn.x);
        let off = |p: &(Vec2, Vec2)| (Vec2::from_angle(turn).rotate(p.1 - b) + a - p.0).length();
        let mut all: Vec<f32> = pairs.iter().map(off).collect();
        all.sort_by(f32::total_cmp);
        // Where two edges of one piece meet, a point may have been paired with the wrong end of it.
        let limit = (all[all.len() / 2] * 3.0).max(1.0);
        if all[all.len() - 1] <= limit {
            let rms = (all.iter().map(|o| o * o).sum::<f32>() / n).sqrt();
            // A collar is a straight strip on a curved neckline; an arching handle is far worse.
            return (rms < 6.0).then_some((turn, a, b, pairs));
        }
        pairs.retain(|p| off(p) <= limit);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::products::{Method, PRODUCTS};

    fn sewn() -> impl Iterator<Item = &'static Product> {
        PRODUCTS.iter().filter(|p| p.methods.contains(&Method::AllOver))
    }

    #[test]
    fn artwork_meets_itself_at_every_seam() {
        for p in sewn() {
            for (size, side) in (0..p.sizes.len()).flat_map(|s| BODY.map(|b| (s, b))) {
                let (mesh, scale) = (p.mesh(), p.scale(size));
                for piece in pieces(p, side, size).iter().skip(1) {
                    let n = mesh.panels.iter().position(|q| q.name == piece.panel).unwrap();
                    let seam = &around(p, side)[n];
                    let mut off: Vec<f32> = seam
                        .iter()
                        .filter(|(_, b)| piece.prints(*b * scale))
                        .map(|(a, b)| piece.back(*b * scale).distance(*a * scale))
                        .collect();
                    off.sort_by(f32::total_cmp);
                    let most = match piece.panel {
                        "collar" => 5.0,    // a straight strip on a curved neckline
                        "waistband" => 4.0, // a sixth shorter than the cloth gathered into it
                        _ => 1.7,
                    };
                    let middle = off.get(off.len() / 2).copied().unwrap_or(0.0);
                    assert!(middle < most, "{} {side} to {}: {middle} cm apart", p.id, piece.panel);
                }
            }
        }
    }

    #[test]
    fn front_and_back_share_the_garment_without_gap_or_overlap() {
        for p in sewn() {
            let sides = BODY.map(|b| pieces(p, b, p.base));
            for panel in p.mesh().panels.iter().filter(|n| !n.name.contains("handle")) {
                for i in 0..=20 {
                    let x = panel.uv_min.x + (panel.uv_max.x - panel.uv_min.x) * (i as f32 + 0.37) / 21.0;
                    let here = |s: &&[Piece]| s.iter().any(|q| q.panel == panel.name && q.prints(vec2(x, 1.0)));
                    let n = sides.iter().filter(|s| here(s)).count();
                    assert_eq!(n, 1, "{} {} at {x}", p.id, panel.name);
                }
            }
        }
    }

    #[test]
    fn a_sleeve_print_stays_on_its_sleeve() {
        let hoodie = crate::products::find("hoodie").unwrap();
        let names: Vec<_> = pieces(hoodie, "left sleeve", hoodie.base).iter().map(|p| p.panel).collect();
        assert_eq!(names, ["left sleeve", "left cuff"]);
        let p = &pieces(hoodie, "front", hoodie.base)[1];
        let at = vec2(3.0, -7.0);
        assert!(p.back(p.onto(at)).distance(at) < 1e-3);
    }
}
