//! A pattern on its way to the cutting table: laid out on cloth, and on sheets of paper at its true size.

use crate::pdf::{Page, Pdf};
use crate::sew::cloth::inside;
use crate::sew::design::{Design, Piece, grown};
use glam::{Vec2, vec2};
use std::fmt::Write as _;

/// How wide cloth commonly comes, cm.
pub const BOLT: f32 = 150.0;
/// Room between pieces, cm.
const GAP: f32 = 0.6;
const INK: [u8; 3] = [0; 3];
const GREY: [u8; 3] = [120; 3];

/// Pieces laid out on one cloth, its grain running along the length.
pub struct Cut {
    pub fabric: usize,
    pub width: f32,
    pub length: f32,
    /// Size, piece, and where its own origin comes to lie; y runs along the cloth.
    pub pieces: Vec<(usize, usize, Vec2)>,
}

/// A piece with its grain upright.
fn upright(p: &Piece, l: &[Vec2]) -> Vec<Vec2> {
    let turn = Vec2::from_angle(p.grain.to_radians());
    l.iter().map(|v| turn.rotate(*v)).collect()
}

fn bounds(l: &[Vec2]) -> (Vec2, Vec2) {
    l.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)))
}

/// Lay out one garment in each of some sizes, cloth by cloth: tallest first, each as low as it goes.
// shortcut: pieces are packed by the boxes around them; nest their real shapes when people order cloth by this.
pub fn lay(d: &Design, sizes: &[usize], width: f32) -> Vec<Cut> {
    let sized: Vec<(usize, Design)> = sizes.iter().map(|n| (*n, d.sized(*n))).collect();
    let mut out = vec![];
    for fabric in 0..d.fabrics.len() {
        let mut all: Vec<(usize, usize, Vec2, Vec2)> = vec![];
        for (n, s) in &sized {
            for (i, p) in s.pieces.iter().enumerate().filter(|(_, p)| p.fabric == fabric) {
                let (lo, hi) = bounds(&upright(p, &p.cut_line()));
                all.push((*n, i, lo, hi - lo + GAP));
            }
        }
        if all.is_empty() {
            continue;
        }
        all.sort_by(|a, b| b.3.y.total_cmp(&a.3.y));
        let width = all.iter().map(|a| a.3.x).fold(width, f32::max);
        // How far the cloth is taken, from each place across it to the next.
        let mut line = vec![(0.0_f32, 0.0_f32), (width, f32::MAX)];
        let (mut pieces, mut length) = (vec![], 0.0_f32);
        for (n, i, lo, size) in all {
            let high = |x: f32| {
                let over = line.windows(2).filter(|w| w[0].0 < x + size.x - 1e-3 && w[1].0 > x + 1e-3);
                over.map(|w| w[0].1).fold(0.0, f32::max)
            };
            let spots = line.iter().map(|l| l.0).filter(|x| x + size.x <= width + 1e-3);
            let (x, y) = spots.map(|x| (x, high(x))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0.0, length));
            let end = x + size.x;
            let after = line.iter().rev().find(|l| l.0 <= end + 1e-3).map_or(0.0, |l| l.1);
            line.retain(|l| l.0 < x - 1e-3 || l.0 > end + 1e-3);
            line.push((x, y + size.y));
            if end < width - 1e-3 {
                line.push((end, after));
            }
            if !line.iter().any(|l| l.0 >= width - 1e-3) {
                line.push((width, f32::MAX));
            }
            line.sort_by(|a, b| a.0.total_cmp(&b.0));
            pieces.push((n, i, vec2(x, y) - lo));
            length = length.max(y + size.y);
        }
        out.push(Cut { fabric, width, length, pieces });
    }
    out
}

/// What is drawn of a piece: lines (closed ones end where they start), how thick in points, and whether in grey.
fn drawing(d: &Design, p: &Piece) -> Vec<(Vec<Vec2>, f32, bool)> {
    let ring = |l: Vec<Vec2>| {
        let first = l.first().copied();
        l.into_iter().chain(first).collect::<Vec<_>>()
    };
    let mut out = vec![(ring(p.cut_line()), 1.2, false), (ring(p.outline()), 0.5, true)];
    for e in p.points.len()..p.edges() {
        let hole = p.ends(e).and_then(|e| e.0).is_some_and(|l| p.lines[l].hole);
        out.push((p.line(e), if hole { 1.2 } else { 0.5 }, !hole));
    }
    let outline = p.outline();
    let cut = grown(&outline, p.margin.max(0.3));
    for at in d.notches(p.id) {
        // A nick from the edge of the cloth to where it is sewn.
        let near = cut.iter().min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))).copied().unwrap_or(at);
        let way = (near - at).normalize_or_zero();
        out.push((vec![at, at + way * p.margin.max(0.3)], 0.8, false));
    }
    let (lo, hi) = p.bounds();
    let up = Vec2::from_angle((90.0 - p.grain).to_radians());
    let (mid, half) = ((lo + hi) / 2.0, ((hi - lo).min_element() * 0.3).min(12.0));
    let (a, b) = (mid - up * half, mid + up * half);
    let side = up.perp() * 0.5;
    out.extend([(vec![a, b], 0.6, false), (vec![b - up + side, b, b - up - side], 0.6, false)]);
    for q in &p.prints {
        let (x, y) = (q.size.x / 2.0, q.size.y);
        let [a, b] = [vec2(-x, 0.0), vec2(x, 0.0)].map(|v| q.top + v);
        out.push((vec![a, b, b - vec2(0.0, y), a - vec2(0.0, y), a], 0.3, true));
    }
    for l in &mut out {
        l.0 = upright(p, &l.0);
    }
    out
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A layout at its true size, for a plotter or a laser cutter.
pub fn svg(d: &Design, cut: &Cut) -> String {
    let (w, h) = (cut.width, cut.length);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}cm\" height=\"{h:.2}cm\" viewBox=\"0 0 {w:.2} {h:.2}\">\n\
         <rect width=\"{w:.2}\" height=\"{h:.2}\" fill=\"none\" stroke=\"#999\" stroke-width=\"0.05\"/>\n"
    );
    for (n, i, at) in &cut.pieces {
        let sized = d.sized(*n);
        let p = &sized.pieces[*i];
        let name = escaped(&format!("{} {}", p.name, d.sizes[*n]));
        let _ = writeln!(s, "<g fill=\"none\" stroke-linejoin=\"round\"><title>{name}</title>");
        for (line, thick, grey) in drawing(&sized, p) {
            let points: Vec<String> =
                line.iter().map(|v| *v + *at).map(|v| format!("{:.3},{:.3}", v.x, h - v.y)).collect();
            let tone = if grey { "#888" } else { "#000" };
            let wide = thick * 0.035;
            let _ =
                writeln!(s, "<polyline points=\"{}\" stroke=\"{tone}\" stroke-width=\"{wide:.3}\"/>", points.join(" "));
        }
        let (lo, hi) = bounds(&upright(p, &p.outline()));
        let mid = (lo + hi) / 2.0 + *at;
        let _ = writeln!(
            s,
            "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"sans-serif\" font-size=\"1.4\" fill=\"#000\">{name}</text></g>",
            mid.x + 0.8,
            h - mid.y
        );
    }
    s + "</svg>\n"
}

/// Sheets to print at home and glue together.
pub fn sheets(d: &Design, size: usize, title: &str) -> Vec<u8> {
    let mut pdf = Pdf::default();
    pages(d, size, title).into_iter().for_each(|p| pdf.page(p.1));
    pdf.finish()
}

/// The pages and their names. They overlap by their margins.
fn pages(d: &Design, size: usize, title: &str) -> Vec<(String, Page)> {
    const PAPER: Vec2 = vec2(21.0, 29.7);
    const EDGE: f32 = 1.2;
    let room = PAPER - EDGE * 2.0;
    let sized = d.sized(size);
    let mut front = Page::new(PAPER.x, PAPER.y);
    front.text(2.0, 2.6, 22.0, true, INK, title);
    front.text(2.0, 3.5, 11.0, false, INK, &format!("Pattern in size {}, true size", d.sizes[size]));
    let how = [
        "Print every page at 100 %, not fitted to the paper.",
        "Measure the square below first: it is 10 cm a side. If it is not, the scale was changed.",
        "Cut each page along its frame on two sides, and glue it over the next: A1 beside A2, B1 below A1.",
        "Cut along the thick line. The thin grey line is where it is sewn.",
        "Arrows show the grain. Short lines across the edge are notches: they meet when it is sewn.",
    ];
    for (i, t) in how.iter().enumerate() {
        front.text(2.0, 5.0 + i as f32 * 0.6, 10.0, false, INK, t);
    }
    front.rect(2.0, 9.0, 10.0, 10.0, None, Some(INK));
    front.text(5.6, 14.1, 11.0, false, INK, "10 × 10 cm");
    let list = sized.pieces.iter().enumerate();
    front.text(13.0, 9.4, 10.0, true, INK, "Pieces, each cut once");
    for (i, p) in list.take(30).enumerate().map(|(n, (_, p))| (n, p)) {
        let text = format!("{}, {}", p.name, sized.fabrics[p.fabric].name);
        front.text(13.0, 10.1 + i as f32 * 0.55, 9.0, false, INK, &text);
    }
    let mut out = vec![(String::new(), front)];

    for (k, cut) in lay(d, &[size], room.x * 5.0).iter().enumerate() {
        let lines: Vec<(Vec<Vec2>, f32, bool)> = cut
            .pieces
            .iter()
            .flat_map(|(_, i, at)| {
                let all = drawing(&sized, &sized.pieces[*i]).into_iter();
                all.map(|(l, t, g)| (l.iter().map(|v| vec2(v.x + at.x, cut.length - v.y - at.y)).collect(), t, g))
            })
            .collect();
        let (across, down) = ((cut.width / room.x).ceil() as usize, (cut.length / room.y).ceil() as usize);
        for y in 0..down {
            for x in 0..across {
                let from = vec2(x as f32, y as f32) * room - EDGE;
                let on =
                    |w: &[Vec2], lo: Vec2, hi: Vec2| w[0].min(w[1]).cmplt(hi).all() && w[0].max(w[1]).cmpgt(lo).all();
                let meets = |w: &[Vec2]| on(w, from, from + PAPER);
                let here = || lines.iter().filter(|l| l.0.windows(2).any(meets));
                let (lo, hi) = (from + EDGE, from + EDGE + room);
                let full = |v: &Vec2| v.cmpge(lo).all() && v.cmple(hi).all();
                // Paper with nothing of a piece within its frame is wasted.
                let blank = |l: &(Vec<Vec2>, f32, bool)| {
                    !l.0.windows(2).any(|w| on(w, lo, hi))
                        && !(l.0[0] == l.0[l.0.len() - 1] && inside(&l.0, (lo + hi) / 2.0))
                };
                if lines.iter().all(blank) {
                    continue;
                }
                let mut page = Page::new(PAPER.x, PAPER.y);
                page.rect(EDGE, EDGE, room.x, room.y, None, Some(GREY));
                let name = format!("{}{}", char::from(b'A' + (y % 26) as u8), x + 1);
                let cloth = &d.fabrics[cut.fabric].name;
                let mark = if k == 0 { String::new() } else { format!("{}-", k + 1) };
                let name = format!("{mark}{name}");
                page.text(EDGE + 0.2, EDGE + 0.9, 18.0, true, GREY, &name);
                page.text(EDGE + 0.2, EDGE + 1.4, 7.0, false, GREY, &format!("{title}, {cloth}"));
                for (l, thick, grey) in here() {
                    for w in l.windows(2).filter(|w| meets(w)) {
                        let [a, b] = [w[0] - from, w[1] - from];
                        page.line((a.x, a.y), (b.x, b.y), *thick, if *grey { GREY } else { INK });
                    }
                }
                for (_, i, at) in &cut.pieces {
                    let p = &sized.pieces[*i];
                    let (lo, hi) = bounds(&upright(p, &p.outline()));
                    let mid = (lo + hi) / 2.0 + *at;
                    let mid = vec2(mid.x, cut.length - mid.y);
                    if full(&mid) {
                        let at = mid - from;
                        page.text(at.x + 0.7, at.y, 12.0, true, INK, &p.name);
                        page.text(at.x + 0.7, at.y + 0.5, 9.0, false, INK, &format!("Size {}", d.sizes[size]));
                    }
                }
                out.push((name, page));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sew::blocks;

    #[test]
    fn nothing_lies_on_anything_else_and_the_cloth_is_wide_enough() {
        for name in blocks::ALL {
            let d = blocks::start(name).unwrap();
            let sizes: Vec<usize> = (0..d.sizes.len()).collect();
            for which in [&sizes[..], &[d.base]] {
                let cuts = lay(&d, which, BOLT);
                assert_eq!(cuts.iter().map(|c| c.pieces.len()).sum::<usize>(), d.pieces.len() * which.len(), "{name}");
                for c in &cuts {
                    let mut boxes: Vec<(Vec2, Vec2)> = vec![];
                    let mut cloth = 0.0;
                    for (n, i, at) in &c.pieces {
                        let p = &d.sized(*n).pieces[*i];
                        let (lo, hi) = bounds(&upright(p, &p.cut_line()));
                        let (lo, hi) = (lo + *at, hi + *at);
                        assert!(lo.min_element() > -0.01 && hi.x < c.width + 0.01 && hi.y < c.length + 0.01, "{name}");
                        assert!(!boxes.iter().any(|b| lo.cmplt(b.1).all() && b.0.cmplt(hi).all()), "{name} overlaps");
                        boxes.push((lo, hi));
                        cloth += (hi - lo).element_product();
                    }
                    // Wasteful it must not be either. One garment alone may leave a strip, and what is wider than half
                    // of the cloth can only lie in rows of its own.
                    let rows = boxes.iter().all(|b| (b.1.x - b.0.x) * 2.0 > c.width);
                    let tight = boxes.iter().map(|b| b.1.y - b.0.y + GAP).sum::<f32>() + GAP;
                    let used = cloth / (c.width * c.length);
                    assert!(
                        which.len() == 1 || if rows { c.length <= tight + 0.01 } else { used > 0.5 },
                        "{name}: {used}, {} long",
                        c.length
                    );
                }
            }
        }
    }

    #[test]
    fn it_prints_on_a_handful_of_pages() {
        let d = blocks::start("T-shirt").unwrap();
        let pages = pages(&d, d.base, "Tee");
        assert!((15..60).contains(&pages.len()), "{} pages", pages.len());
        // The collar takes three sheets. The one in the middle has nothing on it but long lines.
        let named = |n: &str| pages.iter().any(|p| p.0 == n);
        assert!(named("A1") && named("2-A1") && named("2-A2") && named("2-A3"));
        let cut = &lay(&d, &[d.base], BOLT)[0];
        let svg = svg(&d, cut);
        assert!(svg.contains("width=\"150.00cm\"") && svg.contains("<title>front L</title>") && !svg.contains("NaN"));
    }
}
