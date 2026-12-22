//! What a pattern cutter does: cut a piece in two or join two, take cloth away in a dart, add some in a pleat, line a
//! piece, and sew up what obviously belongs together.

use super::cloth::{inside, length, resample};
use super::design::{Design, Line, Piece, Point, Run, Seam, nearest, slice};
use super::place::Spot;
use glam::{Vec2, Vec3, vec2};

type Done<T = ()> = Result<T, String>;

/// How cloth is laid in folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pleat {
    /// Folded under to one side, or to the other.
    Knife,
    KnifeBack,
    /// A panel that stands out, or one that lies behind.
    Box,
    Inverted,
}

impl Pleat {
    pub const ALL: [(Self, &str); 4] = [
        (Pleat::Knife, "Knife"),
        (Pleat::KnifeBack, "Knife, turned"),
        (Pleat::Box, "Box"),
        (Pleat::Inverted, "Inverted"),
    ];

    /// How much cloth it takes against its depth; where it is folded, as shares of that, and which way.
    fn plan(self) -> (f32, &'static [(f32, f32)]) {
        match self {
            Pleat::Knife => (2.0, &[(0.0, 180.0), (0.5, -180.0)]),
            Pleat::KnifeBack => (2.0, &[(0.0, -180.0), (0.5, 180.0)]),
            Pleat::Box => (4.0, &[(0.0, -180.0), (0.25, 180.0), (0.75, 180.0), (1.0, -180.0)]),
            Pleat::Inverted => (4.0, &[(0.0, 180.0), (0.25, -180.0), (0.75, -180.0), (1.0, 180.0)]),
        }
    }
}

/// A turn about one point that also moves it to another.
#[derive(Clone, Copy)]
struct Shift {
    from: Vec2,
    to: Vec2,
    turn: Vec2,
}

impl Shift {
    fn at(&self, p: Vec2) -> Vec2 {
        self.turn.rotate(p - self.from) + self.to
    }

    fn point(&self, p: &Point) -> Point {
        let r = |v: Vec2| if v == Vec2::ZERO { v } else { self.turn.rotate(v) };
        Point { at: self.at(p.at), before: r(p.before), after: r(p.after), ..*p }
    }
}

fn mirror(p: Vec2) -> Vec2 {
    vec2(-p.x, p.y)
}

fn turned(p: &Point) -> Point {
    Point { before: p.after, after: p.before, ..*p }
}

/// How far along a ray it meets a segment, and where on that.
fn meet(from: Vec2, way: Vec2, a: Vec2, b: Vec2) -> Option<(f32, f32)> {
    let (d, side) = (b - a, a - from);
    let k = way.perp_dot(d);
    if k.abs() < 1e-9 {
        return None;
    }
    let (along, on) = (side.perp_dot(d) / k, side.perp_dot(way) / k);
    (-1e-4..=1.0001).contains(&on).then_some((along, on))
}

impl Piece {
    /// The place on the outline nearest to a point: its edge, and how far along that.
    pub fn border(&self, p: Vec2) -> (usize, f32) {
        let all = (0..self.points.len()).map(|e| (e, nearest(&self.line(e), p)));
        let (e, (t, _)) = all.min_by(|a, b| a.1.1.total_cmp(&b.1.1)).expect("an outline has edges");
        (e, t)
    }

    /// Where a ray from inside, or from the outline, leaves the piece.
    fn exit(&self, from: Vec2, way: Vec2) -> Option<Vec2> {
        let o = self.outline();
        let hits = (0..o.len()).filter_map(|i| meet(from, way, o[i], o[(i + 1) % o.len()]));
        hits.map(|h| h.0).filter(|d| *d > 0.05).min_by(f32::total_cmp).map(|d| from + way * d)
    }

    /// A place on an edge, and the way into the piece there.
    pub fn inward(&self, edge: usize, t: f32) -> (Vec2, Vec2) {
        let line = self.line(edge);
        let at = |t: f32| slice(&line, 0.0, t.clamp(1e-3, 1.0)).last().copied().unwrap_or_default();
        (at(t), (at((t + 0.02).min(1.0)) - at((t - 0.02).max(0.0))).normalize_or(Vec2::X).perp())
    }

    fn middle(&self) -> Vec2 {
        let (lo, hi) = self.bounds();
        (lo + hi) / 2.0
    }

    /// The outline moved out, with its curves.
    fn wider(&self, by: f32) -> Vec<Point> {
        let n = self.points.len();
        let way = |a: Vec2, b: Vec2, c: Vec2| (b - a).try_normalize().unwrap_or((c - a).normalize_or_zero());
        let moved: Vec<Vec2> = (0..n)
            .map(|i| {
                let (p, q, r) = (&self.points[(i + n - 1) % n], &self.points[i], &self.points[(i + 1) % n]);
                let come = -way(q.at, q.at + q.before, p.at + p.after);
                let go = way(q.at, q.at + q.after, r.at + r.before);
                let (a, b) = (vec2(come.y, -come.x), vec2(go.y, -go.x));
                let both = a + b;
                q.at + both * (by / (both.length_squared() / 2.0).max(0.4))
            })
            .collect();
        (0..n)
            .map(|i| {
                let (p, q, r) = ((i + n - 1) % n, i, (i + 1) % n);
                let k = |a: usize, b: usize| {
                    moved[a].distance(moved[b]) / self.points[a].at.distance(self.points[b].at).max(1e-3)
                };
                let old = &self.points[q];
                Point { at: moved[q], before: old.before * k(p, q), after: old.after * k(q, r), ..*old }
            })
            .collect()
    }

    /// Keep what is left of a piece where all of it was on the body.
    fn stay(&mut self, (lo, hi): (Vec2, Vec2)) {
        let (a, b) = self.bounds();
        let back = matches!(self.spot, Spot::Back | Spot::SkirtBack | Spot::HandleBack);
        self.slide += vec2(((a.x + b.x) - (lo.x + hi.x)) / 2.0 * if back { -1.0 } else { 1.0 }, b.y - hi.y);
    }
}

impl Design {
    // --- Keeping things together ---------------------------------------------------------------

    /// Give the edges of a piece other numbers, or another piece. Seams on those that are gone go too.
    fn reseat(&mut self, id: u32, to: impl Fn(usize) -> Option<(u32, usize)>) {
        self.seams.retain_mut(|s| {
            [&mut s.a, &mut s.b].into_iter().all(|r| {
                if r.piece != id {
                    return true;
                }
                to(r.edge).map(|(p, e)| (r.piece, r.edge) = (p, e)).is_some()
            })
        });
    }

    /// Move whatever is fixed to points of a piece along with them.
    fn carry(&mut self, id: u32, to: impl Fn(Vec2) -> (u32, Vec2)) {
        let pins = self.pins.iter_mut().filter(|p| p.piece == id);
        pins.for_each(|p| (p.piece, p.at) = to(p.at));
        for t in &mut self.tacks {
            for end in [&mut t.a, &mut t.b].into_iter().filter(|e| e.0 == id) {
                *end = to(end.1);
            }
        }
    }

    fn unlink(&mut self, id: u32) -> (bool, Option<u32>) {
        let Some(p) = self.piece_mut(id) else { return (false, None) };
        let was = (std::mem::take(&mut p.even), p.twin.take());
        if let Some(t) = was.1.and_then(|t| self.piece_mut(t)) {
            t.twin = None;
        }
        was
    }

    /// Do something to a piece, and its mirror image to the other half or the twin. `f` is told whether it works in
    /// the mirror. What happens in the `middle` of an even piece happens once.
    fn both(&mut self, id: u32, middle: bool, f: impl Fn(&mut Self, u32, bool) -> Done) -> Done {
        let (even, twin) = self.unlink(id);
        f(self, id, false)?;
        if even {
            if !middle {
                f(self, id, true)?;
            }
            if let Some(p) = self.piece_mut(id) {
                p.even = p.symmetric();
            }
        }
        if let Some(t) = twin {
            f(self, t, true)?;
            for (a, b) in [(id, t), (t, id)] {
                self.piece_mut(a).ok_or("It is gone")?.twin = Some(b);
            }
        }
        Ok(())
    }

    /// The number of the point of the outline at a place, which is added if there is none.
    fn stop(&mut self, id: u32, at: Vec2) -> usize {
        let Some(p) = self.piece(id) else { return 0 };
        let (e, t) = p.border(at);
        let (n, long) = (p.points.len(), p.length(e));
        if t * long < 0.15 {
            e
        } else if (1.0 - t) * long < 0.15 {
            (e + 1) % n
        } else {
            self.insert(id, e, t);
            e + 1
        }
    }

    fn known(&self, id: u32) -> Done<&Piece> {
        self.piece(id).ok_or_else(|| "It is gone".into())
    }

    /// Nothing is sewn to these edges any more. What they were sewn to is taken up by the seams on either side.
    fn close(&mut self, id: u32, edges: &[usize]) {
        for e in edges {
            while let Some(n) = self.seams.iter().position(|s| [s.a, s.b].iter().any(|r| (r.piece, r.edge) == (id, *e)))
            {
                let s = self.seams.remove(n);
                let gone = if (s.a.piece, s.a.edge) == (id, *e) { s.b } else { s.a };
                let half = (gone.from + gone.to) / 2.0;
                for r in self.seams.iter_mut().flat_map(|s| [&mut s.a, &mut s.b]) {
                    if (r.piece, r.edge) == (gone.piece, gone.edge) {
                        for v in [&mut r.from, &mut r.to] {
                            if (*v - gone.from).abs() < 2e-3 || (*v - gone.to).abs() < 2e-3 {
                                *v = half;
                            }
                        }
                    }
                }
            }
        }
    }

    // --- Lengths and lines ---------------------------------------------------------------------

    /// Divide an edge into equal parts.
    pub fn divide(&mut self, id: u32, edge: usize, parts: usize) {
        let Some(line) = self.piece(id).map(|p| p.line(edge)) else { return };
        for k in 1..parts {
            let at = slice(&line, 0.0, k as f32 / parts as f32).last().copied().unwrap_or_default();
            let Some(p) = self.piece(id) else { return };
            let all = (0..p.edges()).map(|e| (e, nearest(&p.line(e), at)));
            if let Some((e, (t, _))) = all.min_by(|a, b| a.1.1.total_cmp(&b.1.1))
                && (0.03..0.97).contains(&t)
            {
                self.split(id, e, t);
            }
        }
    }

    /// Make an edge as long as this by moving its second end.
    pub fn stretch(&mut self, id: u32, edge: usize, to: f32) {
        let Some((line, a, b)) = self.piece(id).and_then(|p| p.ends(edge)) else { return };
        // Its curve grows with it, so one round is nearly right and a few are.
        for _ in 0..4 {
            let Some(p) = self.piece(id) else { return };
            let k = to.max(0.5) / p.length(edge).max(1e-3);
            let (from, end) = (p.list(line)[a], p.list(line)[b]);
            self.move_point(id, line, b, from.at + (end.at - from.at) * k);
            self.alter(id, |p| {
                p.list_mut(line)[a].after *= k;
                p.list_mut(line)[b].before *= k;
            });
        }
    }

    /// Draw a line from a place on an edge straight across to the other side.
    pub fn rule(&mut self, id: u32, edge: usize, t: f32) -> Done {
        let p = self.known(id)?;
        let (from, way) = p.inward(edge, t);
        let to = p.exit(from, way).ok_or("It leads nowhere")?;
        let middle = p.even && from.x.abs() < 0.3 && to.x.abs() < 0.3;
        self.both(id, middle, |d, id, over| {
            let points = [from, to].map(|v| Point::new(if over { mirror(v) } else { v })).to_vec();
            d.piece_mut(id).ok_or("It is gone")?.lines.push(Line { points, closed: false, hole: false });
            Ok(())
        })
    }

    /// Move the outline out, or in.
    pub fn widen(&mut self, id: u32, by: f32) -> Done {
        let p = self.known(id)?;
        let new = Piece { points: p.wider(by), ..p.clone() };
        let (lo, hi) = new.bounds();
        let (a, b) = p.bounds();
        if ((hi - lo) - (b - a)).dot(Vec2::splat(by.signum())) <= 0.0 || (hi - lo).min_element() < 0.5 {
            return Err("There is no room to make it that much smaller".into());
        }
        self.alter(id, |p| p.points = new.points);
        Ok(())
    }

    /// Draw the outline again on the piece, this far inside.
    pub fn trace_inside(&mut self, id: u32, by: f32) {
        self.alter(id, |p| {
            let points = p.wider(-by).iter().map(|q| Point::new(q.at).with(q.before, q.after)).collect();
            p.lines.push(Line { points, closed: true, hole: false });
        });
    }

    /// Turn a piece round, as it is cut and as it is worn.
    pub fn turn(&mut self, id: u32, degrees: f32) {
        let (_, _) = self.unlink(id);
        let Some(p) = self.piece_mut(id) else { return };
        let mid = p.middle();
        let s = Shift { from: mid, to: mid, turn: Vec2::from_angle(degrees.to_radians()) };
        for q in p.points.iter_mut().chain(p.lines.iter_mut().flat_map(|l| &mut l.points)) {
            *q = s.point(q);
        }
        for q in &mut p.prints {
            let half = vec2(0.0, q.size.y / 2.0);
            q.top = s.at(q.top - half) + half;
        }
        p.grain = (p.grain - degrees + 540.0).rem_euclid(360.0) - 180.0;
        self.carry(id, |v| (id, s.at(v)));
    }

    /// Turn a piece over, left to right.
    pub fn flip(&mut self, id: u32) {
        let (even, _) = self.unlink(id);
        let Some(p) = self.piece(id) else { return };
        let (n, mut new) = (p.points.len(), p.mirrored());
        (new.spot, new.slide, new.even) = (p.spot, p.slide, even);
        for r in self.seams.iter_mut().flat_map(|s| [&mut s.a, &mut s.b]).filter(|r| r.piece == id && r.edge < n) {
            *r = Run { edge: n - 1 - r.edge, from: 1.0 - r.from, to: 1.0 - r.to, ..*r };
        }
        *self.piece_mut(id).expect("it was there") = new;
        self.carry(id, |v| (id, mirror(v)));
    }

    // --- Cutting and joining -------------------------------------------------------------------

    /// Cut a piece in two along an open line on it, and sew the two together again there if asked to.
    pub fn cut_along(&mut self, id: u32, l: usize, sew: bool) -> Done<u32> {
        let p = self.known(id)?.clone();
        let line = p
            .lines
            .get(l)
            .filter(|l| !l.closed && l.points.len() > 1)
            .ok_or("Only an open line cuts a piece in two")?;
        let end = |at: Vec2, back: Vec2| {
            let (e, t) = p.border(at);
            let on = *slice(&p.line(e), 0.0, t.max(1e-4)).last().expect("an edge has ends");
            // One that stops short goes on the way it was going.
            if on.distance(at) < 0.4 { on } else { p.exit(at, (at - back).normalize_or(Vec2::Y)).unwrap_or(on) }
        };
        let q = &line.points;
        let ends = [end(q[0].at, q[1].at), end(q[q.len() - 1].at, q[q.len() - 2].at)];
        let (even, twin) = self.unlink(id);
        let middle = even && q.iter().all(|q| q.at.x.abs() < 0.3);
        let start = p.points.len() + p.lines[..l].iter().map(Line::edges).sum::<usize>();
        let gone = start..start + line.edges();
        self.reseat(id, |e| (!gone.contains(&e)).then_some((id, if e >= gone.end { e - gone.len() } else { e })));
        self.piece_mut(id).expect("it is there").lines.remove(l);

        self.stop(id, ends[0]);
        let j = self.stop(id, ends[1]);
        let i = self.stop(id, ends[0]); // the second may have moved the first along
        let all = self.piece(id).expect("it is there").clone();
        let n = all.points.len();
        let count = (j + n - i) % n;
        if count == 0 {
            return Err("The line starts and ends in the same place".into());
        }
        let mids: Vec<Point> = q[1..q.len() - 1].iter().map(|q| Point::new(q.at).with(q.before, q.after)).collect();
        let (first, last) = (q[0].after, q[q.len() - 1].before);
        let plain = |q: Point| q.like(&Point { raw: true, ..Point::new(Vec2::ZERO) });
        let ring = |from: usize, k: usize| all.points[(from + k) % n];
        let (mut a, mut b) = (vec![], vec![]);
        a.push(Point { before: first, ..ring(i, 0) });
        a.extend((1..count).map(|k| ring(i, k)));
        a.push(plain(Point { after: last, ..ring(i, count) }));
        a.extend(mids.iter().rev().map(|q| plain(turned(q))));
        b.push(plain(Point { after: first, ..ring(i, 0) }));
        b.extend(mids.iter().map(|q| plain(*q)));
        b.push(Point { before: last, ..ring(j, 0) });
        b.extend((1..n - count).map(|k| ring(j, k)));

        let new = self.free_id();
        let edges = mids.len() + 1;
        let mut parts = [
            Piece { points: a, lines: vec![], prints: vec![], ..all.clone() },
            Piece { id: new, points: b, lines: vec![], prints: vec![], ..all.clone() },
        ];
        let shapes = parts.each_ref().map(Piece::outline);
        let side = |v: Vec2| usize::from(!inside(&shapes[0], v) && inside(&shapes[1], v));
        // Old edge to new: the outline first, then every line, which goes to the side it is on.
        let mut to = vec![(0, 0); n];
        (0..count).for_each(|k| to[(i + k) % n] = (0, k));
        (0..n - count).for_each(|k| to[(j + k) % n] = (1, edges + k));
        let mut more = parts.each_ref().map(|p| p.points.len());
        for l in &all.lines {
            let s = side(l.points.iter().map(|q| q.at).sum::<Vec2>() / l.points.len() as f32);
            to.extend((0..l.edges()).map(|k| (s, more[s] + k)));
            more[s] += l.edges();
            parts[s].lines.push(l.clone());
        }
        for q in &all.prints {
            parts[side(q.top - vec2(0.0, q.size.y / 2.0))].prints.push(q.clone());
        }
        let ids = [id, new];
        self.reseat(id, |e| to.get(e).map(|(s, e)| (ids[*s], *e)));
        self.carry(id, |v| (ids[side(v)], v));
        for p in &mut parts {
            p.stay(all.bounds());
        }
        let [mut a, mut b] = parts;
        let apart = (b.middle() - a.middle()).normalize_or(Vec2::X) * 1.5;
        (a.at, b.at) = (a.at - apart, b.at + apart);
        if middle {
            // Two halves of an even piece are each other's mirror image.
            (a.twin, b.twin) = (Some(new), Some(id));
            let name =
                |x: f32| if (x > 0.0) == matches!(a.spot, Spot::Back | Spot::SkirtBack) { "right" } else { "left" };
            let names = [a.middle().x, b.middle().x].map(|x| self.free_name(&format!("{} {}", name(x), all.name), id));
            [a.name, b.name] = names;
        } else {
            b.name = self.free_name(&all.name, new);
        }
        let at = self.index(id).expect("it is there");
        self.pieces[at] = a;
        self.pieces.insert(at + 1, b);
        if sew {
            for k in 0..edges {
                self.seams.push(Seam::new(Run::whole(id, count + edges - 1 - k), Run::whole(new, k).turned()));
            }
        }
        // The same line on a twin cuts that as well.
        if let Some(t) = twin.filter(|t| self.piece(*t).is_some_and(|p| l < p.lines.len())) {
            self.cut_along(t, l, sew)?;
        }
        Ok(new)
    }

    /// Make one piece of the two a seam joins.
    pub fn merge(&mut self, seam: usize) -> Done<u32> {
        let s = *self.seams.get(seam).ok_or("It is gone")?;
        let whole = |r: Run| r.from.min(r.to) < 0.01 && r.from.max(r.to) > 0.99;
        let (p, q) = (self.known(s.a.piece)?.clone(), self.known(s.b.piece)?.clone());
        let (na, nb, i, j) = (p.points.len(), q.points.len(), s.a.edge, s.b.edge);
        if p.id == q.id || i >= na || j >= nb || !whole(s.a) || !whole(s.b) {
            return Err("Two pieces become one where whole edges of theirs are sewn together".into());
        }
        if (s.a.from < s.a.to) == (s.b.from < s.b.to) {
            return Err("One of them would lie inside out".into());
        }
        self.unlink(p.id);
        self.unlink(q.id);
        self.seams.remove(seam);
        let (a0, a1) = (p.points[i].at, p.points[(i + 1) % na].at);
        let (b0, b1) = (q.points[j].at, q.points[(j + 1) % nb].at);
        let turn = Vec2::from_angle((b1 - b0).angle_to(a0 - a1));
        let shift = Shift { from: (b0 + b1) / 2.0, to: (a0 + a1) / 2.0, turn };
        let theirs = |k: usize| shift.point(&q.points[(j + 1 + k) % nb]);
        let mut points = p.points[..=i].to_vec();
        points[i] = Point { at: points[i].at, before: points[i].before, ..theirs(0) };
        points.extend((1..nb - 1).map(theirs));
        let next = if i + 1 < na { points.len() } else { 0 };
        points.extend(&p.points[i + 1..]);
        points[next].before = theirs(nb - 1).before;
        let (n, own) = (points.len(), p.edges() - na);
        self.reseat(p.id, |e| match e {
            e if e >= na => Some((p.id, e - na + n)),
            e if e == i => None,
            e => Some((p.id, if e > i { e + nb - 2 } else { e })),
        });
        self.reseat(q.id, |e| match e {
            e if e >= nb => Some((p.id, e - nb + n + own)),
            e if e == j => None,
            e => Some((p.id, i + (e + nb - j - 1) % nb)),
        });
        self.carry(q.id, |v| (p.id, shift.at(v)));
        let mut new = Piece { points, ..p.clone() };
        new.lines.extend(
            q.lines.iter().map(|l| Line { points: l.points.iter().map(|p| shift.point(p)).collect(), ..l.clone() }),
        );
        new.prints.extend(q.prints.iter().map(|q| {
            let half = vec2(0.0, q.size.y / 2.0);
            platen_print(q, shift.at(q.top - half) + half)
        }));
        new.stay(p.bounds());
        *self.piece_mut(p.id).expect("it is there") = new;
        self.pieces.retain(|o| o.id != q.id);
        self.heal(p.id);
        if let Some(p) = self.piece_mut(p.id) {
            p.even = p.symmetric();
        }
        Ok(p.id)
    }

    /// Edges next to each other that are sewn together and lie on each other are no edges.
    fn heal(&mut self, id: u32) {
        loop {
            let Some(p) = self.piece(id) else { return };
            let n = p.points.len();
            let hit = self.seams.iter().find_map(|s| {
                let (a, b) = (s.a, s.b);
                if a.piece != id || b.piece != id || a.edge >= n || b.edge >= n || n < 5 {
                    return None;
                }
                let first = if (a.edge + 1) % n == b.edge { a.edge } else { b.edge };
                let next = (first + 1) % n == a.edge.max(b.edge) || (first + 1) % n == a.edge.min(b.edge);
                let far = p.points[first].at.distance(p.points[(first + 2) % n].at);
                (next && far < 0.5).then_some(first)
            });
            let Some(e) = hit else { return };
            let (f, last) = ((e + 1) % n, (e + 2) % n);
            let p = self.piece_mut(id).expect("it is there");
            p.points[e] = Point { at: p.points[e].at, before: p.points[e].before, ..p.points[last] };
            let gone = [f, last];
            let mut at = 0;
            p.points.retain(|_| (!gone.contains(&at), at += 1).0);
            // An edge is known by the point it starts at; the one that started at `last` starts at `e` now.
            let place = |k: usize| k - gone.iter().filter(|g| **g < k).count();
            self.reseat(id, |k| match k {
                k if k >= n => Some((id, k - 2)),
                k if k == e || k == f => None,
                k if k == last => Some((id, place(e))),
                k => Some((id, place(k))),
            });
        }
    }

    /// Open a half that was drawn on a fold up into the whole piece.
    pub fn unfold(&mut self, id: u32, edge: usize) -> Done {
        let p = self.known(id)?.clone();
        let n = p.points.len();
        if edge >= n || p.bezier(edge).is_some_and(|b| b[0] != b[1] || b[2] != b[3]) {
            return Err("Cloth is folded along a straight edge".into());
        }
        self.unlink(id);
        let (a, b) = (p.points[edge].at, p.points[(edge + 1) % n].at);
        // The fold comes to stand on the middle of the piece, the shorter way round.
        let up = if (b - a).y > 0.0 { Vec2::Y } else { Vec2::NEG_Y };
        let shift = Shift {
            from: (a + b) / 2.0,
            to: vec2(0.0, (a.y + b.y) / 2.0),
            turn: Vec2::from_angle((b - a).angle_to(up)),
        };
        let half: Vec<Point> = (0..n).map(|k| shift.point(&p.points[(edge + 1 + k) % n])).collect();
        let over = |q: &Point| Point { at: mirror(q.at), before: mirror(q.after), after: mirror(q.before), ..*q };
        let mut points = half.clone();
        points[0].before = mirror(half[0].after);
        points[n - 1] = Point { after: mirror(half[n - 1].before), ..half[n - 1] }.like_edge(&half[n - 2]);
        // An edge of the other half starts where it ended.
        points.extend((1..n - 1).rev().map(|k| over(&half[k]).like_edge(&half[k - 1])));
        self.reseat(id, |e| match e {
            e if e >= n => Some((id, e - n + 2 * n - 2)),
            e if e == edge => None,
            e => Some((id, (e + n - edge - 1) % n)),
        });
        self.carry(id, |v| (id, shift.at(v)));
        let p = self.piece_mut(id).expect("it is there");
        let old = p.bounds();
        p.points = points;
        for q in p.lines.iter_mut().flat_map(|l| &mut l.points) {
            *q = shift.point(q);
        }
        p.even = p.symmetric();
        let (lo, hi) = p.bounds();
        p.at.x += (old.0.x + old.1.x - lo.x - hi.x) / 2.0;
        p.slide.x = 0.0;
        Ok(())
    }

    // --- Taking cloth away, and adding some ----------------------------------------------------

    /// Sew a wedge out of an edge.
    pub fn dart(&mut self, id: u32, edge: usize, t: f32, width: f32, depth: f32) -> Done {
        let p = self.known(id)?;
        let (long, half) = (p.length(edge), width / 2.0);
        if edge >= p.points.len() || t * long < half + 0.3 || (1.0 - t) * long < half + 0.3 {
            return Err("There is no room for a dart that wide here".into());
        }
        let (mid, way) = p.inward(edge, t);
        let line = p.line(edge);
        let at = |t: f32| *slice(&line, 0.0, t).last().expect("an edge has ends");
        let (a, b, tip) = (at(t - half / long), at(t + half / long), mid + way * depth);
        if !inside(&p.outline(), tip) {
            return Err("The dart is deeper than the piece".into());
        }
        let middle = mid.x.abs() < 0.3 && tip.x.abs() < 0.3;
        self.both(id, middle, |d, id, over| {
            let [a, b, tip] = if over { [mirror(b), mirror(a), mirror(tip)] } else { [a, b, tip] };
            d.stop(id, a);
            d.stop(id, b);
            let from = d.stop(id, a);
            let p = d.piece_mut(id).ok_or("It is gone")?;
            let n = p.points.len();
            p.points[from].after = Vec2::ZERO;
            p.points[(from + 1) % n].before = Vec2::ZERO;
            let edge = p.points[from];
            d.close(id, &[from]);
            d.reseat(id, |e| Some((id, if e > from { e + 1 } else { e })));
            let p = d.piece_mut(id).ok_or("It is gone")?;
            p.points.insert(from + 1, Point::new(tip).like_edge(&edge));
            d.seams.push(Seam::new(Run::whole(id, from), Run::whole(id, from + 1).turned()));
            Ok(())
        })
    }

    /// Sew a wedge out of the middle of a piece, pointed at both ends.
    pub fn inner_dart(&mut self, id: u32, at: Vec2, width: f32, long: f32) -> Done {
        let p = self.known(id)?;
        let half = vec2(width, long) / 2.0;
        let corners = [vec2(0.0, -half.y), vec2(half.x, 0.0), vec2(0.0, half.y), vec2(-half.x, 0.0)].map(|v| at + v);
        let outline = p.outline();
        if !corners.iter().all(|c| inside(&outline, *c)) {
            return Err("The dart is larger than the piece".into());
        }
        let middle = at.x.abs() < 0.3;
        self.both(id, middle, |d, id, over| {
            let p = d.piece_mut(id).ok_or("It is gone")?;
            let first = p.edges();
            let points = corners.map(|c| Point::new(if over { mirror(c) } else { c })).to_vec();
            p.lines.push(Line { points, closed: true, hole: true });
            for (a, b) in [(0, 3), (1, 2)] {
                d.seams.push(Seam::new(Run::whole(id, first + a), Run::whole(id, first + b).turned()));
            }
            Ok(())
        })
    }

    /// Open a piece along a line from one place on its outline to another, by so much at either end. The part that
    /// `way` points to moves.
    fn open_up(&mut self, id: u32, a: Vec2, b: Vec2, way: Vec2, by: [f32; 2]) -> Done<Shift> {
        self.stop(id, a);
        let ib = self.stop(id, b);
        let ia = self.stop(id, a);
        let p = self.known(id)?.clone();
        let n = p.points.len();
        if ia == ib {
            return Err("The line starts and ends in the same place".into());
        }
        let arc = |from: usize, to: usize| (0..=(to + n - from) % n).map(move |k| (from + k) % n);
        let off = |i: usize| (p.points[i].at - a).dot(way);
        let sum: f32 = arc(ia, ib).map(off).sum();
        let (s, e) = if sum > 0.0 { (ia, ib) } else { (ib, ia) };
        // It turns about where it does not open, so that the cut keeps its length.
        let half = ((by[1] - by[0]) / 2.0 / a.distance(b)).clamp(-0.7, 0.7).asin() * (b - a).perp_dot(way).signum();
        let (mid, wide, half) = ((a + b) / 2.0, (by[0] + by[1]) / 2.0, Vec2::from_angle(half));
        let shift = Shift { from: mid, to: mid + half.rotate(way) * wide, turn: half.rotate(half) };
        let (keep, moves) = ((s + n - e) % n, (e + n - s) % n);
        let mut points: Vec<Point> = arc(e, s).map(|i| p.points[i]).collect();
        points[0].before = Vec2::ZERO;
        points[keep].after = Vec2::ZERO;
        points.extend(arc(s, e).map(|i| shift.point(&p.points[i])));
        points[keep + 1].before = Vec2::ZERO;
        points.last_mut().expect("it has points").after = Vec2::ZERO;
        let new = points.len();
        self.reseat(id, |k| {
            if k >= n {
                return Some((id, k - n + new));
            }
            let from = (k + n - e) % n;
            Some((id, if from < keep { from } else { keep + 1 + (k + n - s) % n }))
        });
        debug_assert_eq!(new, keep + moves + 2);
        let moved = |v: Vec2| if (v - a).dot(way) > 1e-3 { shift.at(v) } else { v };
        self.carry(id, |v| (id, moved(v)));
        let p = self.piece_mut(id).expect("it is there");
        p.points = points;
        for q in p.lines.iter_mut().flat_map(|l| &mut l.points).filter(|q| (q.at - a).dot(way) > 1e-3) {
            *q = shift.point(q);
        }
        for q in &mut p.prints {
            let high = vec2(0.0, q.size.y / 2.0);
            q.top = moved(q.top - high) + high;
        }
        // What brings the two parts level again, each half as far.
        Ok(Shift { from: mid, to: mid - way * (wide / 2.0), turn: vec2(half.x, -half.y) })
    }

    /// Where a line from an edge straight across the piece ends.
    fn crossing(&self, id: u32, edge: usize, t: f32) -> Done<(Vec2, Vec2, Vec2)> {
        let p = self.known(id)?;
        if edge >= p.points.len() {
            return Err("Cloth is added from an edge of the outline".into());
        }
        let (a, inward) = p.inward(edge, t);
        // Straight down or across where that is nearly so: pleats hang along the grain.
        let level = |v: Vec2| if v.x.abs() < 0.17 { vec2(0.0, v.y.signum()) } else { v };
        let inward = level(inward);
        let b = p.exit(a, inward).ok_or("There is no cloth to open here")?;
        // On an even piece the part toward its side moves.
        let way = inward.perp();
        let way = if p.even && way.x * a.x < 0.0 { -way } else { way };
        Ok((a, b, way))
    }

    /// Add cloth along a line from an edge across the piece: so much here, and so much where it ends.
    pub fn spread(&mut self, id: u32, edge: usize, t: f32, by: [f32; 2]) -> Done {
        let (a, b, way) = self.crossing(id, edge, t)?;
        let middle = a.x.abs() < 0.3 && b.x.abs() < 0.3;
        self.opened(id, (a, b, way), by, middle, |_, _, _, _| ())
    }

    fn opened(
        &mut self,
        id: u32,
        (a, b, way): (Vec2, Vec2, Vec2),
        by: [f32; 2],
        middle: bool,
        then: impl Fn(&mut Self, u32, [Vec2; 2], Vec2),
    ) -> Done {
        let centred = middle && self.known(id)?.even;
        self.both(id, middle, |d, id, over| {
            let [a, b, way] = if over { [a, b, way].map(mirror) } else { [a, b, way] };
            let back = d.open_up(id, a, b, way, by)?;
            then(d, id, [a, b], way);
            if centred {
                let p = d.piece_mut(id).ok_or("It is gone")?;
                for q in p.points.iter_mut().chain(p.lines.iter_mut().flat_map(|l| &mut l.points)) {
                    *q = back.point(q);
                }
                for q in p.prints.iter_mut().filter(|q| q.top.x.abs() > 0.3) {
                    let half = vec2(0.0, q.size.y / 2.0);
                    q.top = back.at(q.top - half) + half;
                }
                d.carry(id, |v| (id, back.at(v)));
            }
            Ok(())
        })
    }

    /// Lay an edge in pleats, evenly along it.
    pub fn pleat(&mut self, id: u32, edge: usize, count: usize, depth: f32, kind: Pleat) -> Done {
        let p = self.known(id)?;
        let line = p.line(edge);
        let (takes, folds) = kind.plan();
        let mut at: Vec<Vec2> =
            (0..count).filter_map(|k| slice(&line, 0.0, (k as f32 + 0.5) / count as f32).last().copied()).collect();
        if p.length(edge) < count as f32 * depth * takes / 2.0 {
            return Err("There is no room for that many pleats this deep".into());
        }
        let even = p.even;
        if even {
            // Its other half gets the other half of them. The outermost go first, as they move nothing else.
            let own = p.pair_of(edge) == Some(edge);
            at.retain(|v| !own || v.x > -0.3);
            at.sort_by(|a, b| b.x.abs().total_cmp(&a.x.abs()));
        } else {
            at.reverse();
        }
        for a in at {
            let (e, t) = self.known(id)?.border(a);
            let (a, b, way) = self.crossing(id, e, t)?;
            // What lies behind on the edge stays, so that the places before it do too.
            let along = (slice(&line, 0.0, 1.0)[line.len() - 1] - line[0]).normalize_or_zero();
            let way = if !even && way.dot(along) < 0.0 { -way } else { way };
            let middle = even && a.x.abs() < 0.3 && b.x.abs() < 0.3;
            self.opened(id, (a, b, way), [depth * takes; 2], middle, |d, id, [a, b], way| {
                let Some(p) = d.piece_mut(id) else { return };
                for (share, fold) in folds {
                    let by = way * (depth * takes * share);
                    let points = vec![Point { fold: *fold, ..Point::new(a + by) }, Point::new(b + by)];
                    p.lines.push(Line { points, closed: false, hole: false });
                }
                // The new stretch of the edge is sewn down in folds, on each other and on the cloth beside them.
                let (e, _) = p.border(a + way * (depth * takes / 2.0));
                let (n, line) = (p.points.len(), p.line(e));
                let ahead = (line[line.len() - 1] - line[0]).dot(way) > 0.0;
                let from_a = |s: f32| if ahead { s } else { 1.0 - s };
                let part = |from: f32, to: f32| Run { from: from_a(from), to: from_a(to), ..Run::whole(id, e) };
                // A run as long as the pleat is deep on the edge before it, or after, toward the fold.
                let beside = |before: bool| {
                    let e = if before == ahead { (e + n - 1) % n } else { (e + 1) % n };
                    let k = depth / p.length(e);
                    let (far, near) = if before == ahead { (1.0 - k, 1.0) } else { (k, 0.0) };
                    (k < 1.0).then_some(Run { from: far, to: near, ..Run::whole(id, e) })
                };
                let mut laid = if takes < 3.0 {
                    vec![Seam::new(part(0.0, 0.5), part(1.0, 0.5))]
                } else {
                    vec![Seam::new(part(0.0, 0.25), part(0.5, 0.25)), Seam::new(part(0.5, 0.75), part(1.0, 0.75))]
                };
                laid.extend(beside(true).map(|r| Seam::new(part(1.0 / takes, 0.0), r)));
                laid.extend(beside(false).filter(|_| takes > 3.0).map(|r| Seam::new(part(0.75, 1.0), r)));
                d.seams.extend(laid);
            })?;
        }
        Ok(())
    }

    // --- More cloth on top of it ---------------------------------------------------------------

    /// The same piece again underneath, sewn on all round and along the lines on it.
    pub fn line_with(&mut self, id: u32) -> Option<u32> {
        let n = self.piece(id)?.edges();
        let new = self.copy(id, false)?;
        let name = format!("{} lining", self.piece(id)?.name);
        let name = self.free_name(&name, new);
        let own = |r: &Run| r.piece == new;
        self.seams.retain(|s| !(own(&s.a) && own(&s.b)));
        let layer = self.piece(id)?.layer - 1;
        let q = self.piece_mut(new)?;
        (q.layer, q.name) = (layer, name);
        self.seams.extend((0..n).map(|e| Seam::new(Run::whole(id, e), Run::whole(new, e))));
        Some(new)
    }

    /// A patch in the shape of a closed line, sewn on along it except at one edge: that one, or else the highest.
    pub fn patch(&mut self, id: u32, l: usize, open: Option<usize>) -> Done<u32> {
        let p = self.known(id)?.clone();
        let line = p.lines.get(l).filter(|l| l.closed && l.points.len() > 2).ok_or("A patch needs a closed line")?;
        let new = self.free_id();
        let (lo, hi) = Piece { points: line.points.clone(), ..p.clone() }.bounds();
        let mid = (lo + hi) / 2.0;
        let points: Vec<Point> = line.points.iter().map(|q| Point::new(q.at - mid).with(q.before, q.after)).collect();
        let n = points.len();
        let mut q = Piece::new(new, &self.free_name("patch", new), points.clone());
        let back = q.points[0].at != points[0].at;
        (q.fabric, q.spot, q.grain, q.even, q.out) = (p.fabric, p.spot, p.grain, q.symmetric(), p.out + 1.6);
        // It hangs where the line does.
        let (a, b) = p.bounds();
        let across = mid.x - (a.x + b.x) / 2.0;
        let behind = matches!(p.spot, Spot::Back | Spot::SkirtBack | Spot::HandleBack);
        q.slide = p.slide + vec2(if behind { -across } else { across }, hi.y - b.y);
        q.at = p.at + vec2(mid.x, a.y - p.margin * 2.0 - (hi.y - lo.y) / 2.0 - 4.0);
        let first = p.points.len() + p.lines[..l].iter().map(Line::edges).sum::<usize>();
        let on = |e: usize| if back { (2 * n - 2 - e) % n } else { e };
        let high = |e: &usize| slice(&q.line(*e), 0.0, 0.5).last().map_or(f32::MIN, |v| v.y);
        let open = open.or_else(|| (0..n).max_by(|a, b| high(a).total_cmp(&high(b))).map(on));
        for e in (0..n).filter(|e| Some(on(*e)) != open) {
            let onto = Run::whole(id, first + on(e));
            self.seams.push(Seam::new(Run::whole(new, e), if back { onto.turned() } else { onto }));
        }
        self.pieces.push(q);
        Ok(new)
    }

    /// Put the pieces of another garment on the table too, to be worn over this one.
    pub fn wear_over(&mut self, other: &Self) {
        let (ids, cloths) = (self.free_id(), self.fabrics.len());
        let top = self.pieces.iter().map(|p| p.layer).max().unwrap_or(0) + 1;
        let low = other.pieces.iter().map(|p| p.layer).min().unwrap_or(0);
        self.fabrics.extend(other.fabrics.iter().cloned());
        for p in &other.pieces {
            let id = p.id + ids;
            let q = Piece { id, name: self.free_name(&p.name, id), twin: p.twin.map(|t| t + ids), ..p.clone() };
            self.pieces.push(Piece { fabric: p.fabric + cloths, layer: (p.layer - low + top).min(9), ..q });
        }
        let to = |r: Run| Run { piece: r.piece + ids, ..r };
        self.seams.extend(other.seams.iter().map(|s| Seam { a: to(s.a), b: to(s.b), ..*s }));
        self.tacks.extend(other.tacks.iter().map(|t| super::design::Tack {
            a: (t.a.0 + ids, t.a.1),
            b: (t.b.0 + ids, t.b.1),
            ..*t
        }));
        crate::dxf::spread(self);
    }

    // --- Sewing more than two edges at once ----------------------------------------------------

    /// Join two rows of edges, start to start, each part as long a share of its row as the other.
    pub fn sew_many(&mut self, a: &[Run], b: &[Run]) {
        let row = |l: &[Run]| -> Vec<(f32, f32, Run)> {
            let all: f32 = l.iter().map(|r| self.run_length(r)).sum::<f32>().max(1e-3);
            let mut at = 0.0;
            l.iter().map(|r| (at, (at += self.run_length(r) / all, at).1, *r)).collect()
        };
        let rows = [row(a), row(b)];
        let mut stops: Vec<f32> = rows.iter().flatten().flat_map(|r| [r.0, r.1]).collect();
        stops.sort_by(f32::total_cmp);
        stops.dedup_by(|a, b| *a - *b < 2e-3);
        let part = |row: &[(f32, f32, Run)], lo: f32, hi: f32| {
            let (from, to, r) = *row.iter().find(|r| (r.0..r.1).contains(&((lo + hi) / 2.0)))?;
            let at = |v: f32| r.at(((v - from) / (to - from)).clamp(0.0, 1.0));
            Some(Run { from: at(lo), to: at(hi), ..r })
        };
        for w in stops.windows(2) {
            if let (Some(a), Some(b)) = (part(&rows[0], w[0], w[1]), part(&rows[1], w[0], w[1])) {
                self.seams.push(Seam::new(a, b));
            }
        }
    }

    /// Where every free edge of the outlines starts on the body, a few points each.
    fn worn_edges(&self) -> Vec<(u32, usize, Vec<Vec3>)> {
        let cut = self.cut();
        let free =
            |p: &Piece, e: usize| !self.seams.iter().any(|s| [s.a, s.b].iter().any(|r| (r.piece, r.edge) == (p.id, e)));
        let all = self.pieces.iter().zip(&cut.pieces).filter(|(p, _)| p.spot != Spot::Aside && !p.off);
        all.flat_map(|(p, c)| {
            let edges = (0..p.points.len()).filter(|e| free(p, *e) && p.length(*e) > 1.0);
            edges
                .map(|e| (p.id, e, resample(&p.line(e), 8).into_iter().map(|q| (c.place)(q)).collect()))
                .collect::<Vec<_>>()
        })
        .collect()
    }

    /// Sew what goes round a neck, a waist, an arm or a leg to itself at the sides.
    fn close_tubes(&mut self) {
        let free =
            |p: &Piece, e: usize| !self.seams.iter().any(|s| [s.a, s.b].iter().any(|r| (r.piece, r.edge) == (p.id, e)));
        let round = |p: &&Piece| {
            use Spot::*;
            matches!(p.spot, Neck | Waist | LeftArm | RightArm | LeftLeg | RightLeg) && !p.off
        };
        let sides = self.pieces.iter().filter(round).filter_map(|p| {
            let up = (0..p.points.len()).filter(|e| free(p, *e)).filter_map(|e| {
                let line = p.line(e);
                let way = line[line.len() - 1] - line[0];
                (way.y.abs() > way.x.abs()).then(|| (e, (line[0].x + line[line.len() - 1].x) / 2.0))
            });
            let up: Vec<(usize, f32)> = up.collect();
            let (a, b) =
                (up.iter().min_by(|a, b| a.1.total_cmp(&b.1))?.0, up.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0);
            let (la, lb) = (p.length(a), p.length(b));
            (a != b && (la - lb).abs() < la.max(lb) * 0.06)
                .then(|| Seam::new(Run::whole(p.id, a), Run::whole(p.id, b).turned()))
        });
        let sides: Vec<Seam> = sides.collect();
        self.seams.extend(sides);
    }

    /// Sew what obviously belongs together: free edges that are as long as each other and close on the body, then open
    /// rings such as an armhole and the top of a sleeve. Says how many seams that made.
    pub fn sew_up(&mut self) -> usize {
        let before = self.seams.len();
        self.close_tubes();
        let edges = self.worn_edges();
        // The inside of one leg is not sewn to the other.
        let low = super::body::CROTCH * self.body.scale() - 6.0;
        let left = |id: u32| {
            self.piece(id).and_then(|p| match p.spot {
                Spot::LeftLegFront | Spot::LeftLegBack | Spot::LeftLeg => Some(true),
                Spot::RightLegFront | Spot::RightLegBack | Spot::RightLeg => Some(false),
                _ => None,
            })
        };
        let other_leg = |a: &(u32, usize, Vec<Vec3>), b: &(u32, usize, Vec<Vec3>)| {
            let apart = left(a.0).zip(left(b.0)).is_some_and(|(a, b)| a != b);
            apart && a.2.iter().any(|p| p.y < low)
        };
        let mut pairs = vec![];
        for (i, a) in edges.iter().enumerate() {
            for b in edges[i + 1..].iter().filter(|b| b.0 != a.0) {
                let run = |x: &(u32, usize, Vec<Vec3>)| self.run_length(&Run::whole(x.0, x.1));
                let (la, lb) = (run(a), run(b));
                let gaps = || a.2.iter().zip(b.2.iter().rev()).map(|(p, q)| p.distance(*q));
                let apart = gaps().sum::<f32>() / a.2.len() as f32;
                if gaps().fold(0.0, f32::max) > 18.0 || other_leg(a, b) {
                    continue;
                }
                let uneven = (la - lb).abs() / la.max(lb);
                // Long edges start farther from each other than short ones do.
                if uneven < 0.06 && apart < 10.0 + la * 0.2 {
                    pairs.push((apart / la.sqrt() + uneven * 30.0, (a.0, a.1), (b.0, b.1)));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used: Vec<(u32, usize)> = vec![];
        for (_, a, b) in pairs {
            if !used.contains(&a) && !used.contains(&b) {
                used.extend([a, b]);
                self.seams.push(Seam::new(Run::whole(a.0, a.1), Run::whole(b.0, b.1).turned()));
            }
        }
        while self.join_rings() {}
        self.seams.len() - before
    }

    /// Free edges that follow each other round an opening, across the seams between them.
    fn rings(&self) -> Vec<Vec<(u32, usize)>> {
        let free: Vec<(u32, usize)> = self.worn_edges().into_iter().map(|e| (e.0, e.1)).collect();
        // The edge that starts where this one ends: past every seam there, on the piece at the other side.
        let next = |(id, e): (u32, usize)| {
            let (mut id, mut e) = (id, (e + 1) % self.piece(id)?.points.len());
            for _ in 0..12 {
                if free.contains(&(id, e)) {
                    return Some((id, e));
                }
                let there = |r: &Run| (r.piece, r.edge) == (id, e) && r.from.min(r.to) < 0.01;
                let other = self.seams.iter().find_map(|s| {
                    let (mine, other) = if there(&s.a) {
                        (s.a, s.b)
                    } else if there(&s.b) {
                        (s.b, s.a)
                    } else {
                        return None;
                    };
                    Some((other, if mine.from < mine.to { other.from } else { other.to }))
                });
                let (r, at) = other?;
                if at < 0.99 {
                    return None;
                }
                (id, e) = (r.piece, (r.edge + 1) % self.piece(r.piece)?.points.len());
            }
            None
        };
        let (mut out, mut seen): (Vec<Vec<_>>, Vec<(u32, usize)>) = (vec![], vec![]);
        for start in &free {
            if seen.contains(start) {
                continue;
            }
            let (mut ring, mut at) = (vec![*start], *start);
            while let Some(n) = next(at).filter(|n| !ring.contains(n)) {
                ring.push(n);
                at = n;
            }
            if next(at) == Some(*start) {
                seen.extend(&ring);
                out.push(ring);
            }
        }
        out
    }

    fn join_rings(&mut self) -> bool {
        let rings = self.rings();
        let edges = self.worn_edges();
        let run = |r: &[(u32, usize)]| -> Vec<Run> { r.iter().map(|e| Run::whole(e.0, e.1)).collect() };
        let long = |r: &[(u32, usize)]| run(r).iter().map(|r| self.run_length(r)).sum::<f32>();
        // A point of a ring, by its share.
        let point = |r: &[(u32, usize)], t: f32| -> Vec3 {
            let (all, mut at) = (long(r), t.rem_euclid(1.0) * long(r));
            for e in r {
                let l = self.run_length(&Run::whole(e.0, e.1));
                if at <= l || all < 1e-3 {
                    let p = &edges.iter().find(|x| (x.0, x.1) == *e).expect("it is free").2;
                    let k = (at / l.max(1e-3) * 8.0).clamp(0.0, 7.999);
                    return p[k as usize].lerp(p[k as usize + 1], k.fract());
                }
                at -= l;
            }
            Vec3::ZERO
        };
        let knit = |r: &[(u32, usize)]| {
            r.iter().filter_map(|e| self.piece(e.0)).all(|p| self.fabrics[p.fabric].stretch[0] >= 30.0)
        };
        let mut best: Option<(f32, usize, usize, f32)> = None;
        for (i, a) in rings.iter().enumerate() {
            for (j, b) in rings.iter().enumerate().skip(i + 1) {
                if a.iter().any(|x| b.iter().any(|y| x.0 == y.0)) {
                    continue; // two ends of the same tube
                }
                let (la, lb) = (long(a), long(b));
                let least = if knit(if la < lb { a } else { b }) { 0.55 } else { 0.9 };
                if la.min(lb) < la.max(lb) * least {
                    continue;
                }
                for k in 0..48 {
                    let turn = k as f32 / 48.0;
                    let off = (0..12).map(|s| s as f32 / 12.0);
                    let off = off.map(|s| point(a, s).distance(point(b, turn - s))).sum::<f32>() / 12.0;
                    if off < 12.0 + la * 0.08 && best.is_none_or(|b| off < b.0) {
                        best = Some((off, i, j, turn));
                    }
                }
            }
        }
        let Some((_, i, j, turn)) = best else { return false };
        // The second one is gone round backwards, from where the first one starts.
        let mut back: Vec<Run> = run(&rings[j]).iter().rev().map(|r| r.turned()).collect();
        let all: f32 = back.iter().map(|r| self.run_length(r)).sum();
        let mut skip = (1.0 - turn).rem_euclid(1.0) * all;
        // Where an end of an edge is near, that is what was meant.
        let mut ends = vec![0.0];
        for r in &back {
            ends.push(ends[ends.len() - 1] + self.run_length(r));
        }
        if let Some(e) = ends.iter().find(|e| (*e - skip).abs() < all * 0.05) {
            skip = e % all;
        }
        while let Some(l) = back.first().map(|r| self.run_length(r)).filter(|l| *l <= skip + 0.01) {
            skip -= l;
            back.rotate_left(1);
        }
        if skip > 0.2 {
            let r = back[0];
            let cut = r.at(skip / self.run_length(&r));
            back[0] = Run { from: cut, ..r };
            back.push(Run { to: cut, ..r });
        }
        self.sew_many(&run(&rings[i]), &back);
        true
    }
}

fn platen_print(q: &super::design::Print, top: Vec2) -> super::design::Print {
    super::design::Print { top, ..q.clone() }
}

impl Point {
    pub fn with(self, before: Vec2, after: Vec2) -> Self {
        Self { before, after, ..self }
    }

    /// Its edge is made as that of another point is, but lies flat.
    fn like_edge(self, edge: &Point) -> Self {
        Self { fold: 0.0, ..self.like(edge) }
    }
}

/// How long a polyline is between two of its points, for callers that have only those.
pub fn between(line: &[Vec2], a: Vec2, b: Vec2) -> f32 {
    (nearest(line, a).0 - nearest(line, b).0).abs() * length(line)
}

#[cfg(test)]
mod tests {
    use super::super::blocks;
    use super::super::design::area;
    use super::*;

    /// A square 20 across with its middle at the middle, as the only piece.
    fn square() -> Design {
        let corners = [vec2(-10.0, -10.0), vec2(10.0, -10.0), vec2(10.0, 10.0), vec2(-10.0, 10.0)];
        let mut d = Design::default();
        d.pieces = vec![Piece::new(1, "square", corners.map(Point::new).to_vec())];
        d
    }

    fn size(d: &Design) -> f32 {
        d.pieces.iter().map(|p| area(&p.outline()).abs()).sum()
    }

    /// Every seam leads to edges that are there.
    fn sound(d: &Design) {
        for r in d.seams.iter().flat_map(|s| [s.a, s.b]) {
            let p = d.piece(r.piece).expect("a seam's piece is there");
            assert!(r.edge < p.edges(), "edge {} of {}, which has {}", r.edge, p.name, p.edges());
        }
        for p in &d.pieces {
            assert!(area(&p.outline()) > 0.0, "{} runs the wrong way round", p.name);
        }
    }

    #[test]
    fn a_piece_cut_in_two_and_joined_again_is_the_same() {
        let mut d = square();
        let line = [vec2(-10.0, 0.0), vec2(0.0, 3.0), vec2(10.0, 0.0)].map(Point::new).to_vec();
        d.pieces[0].lines.push(Line { points: line, closed: false, hole: false });
        let new = d.cut_along(1, 0, true).unwrap();
        sound(&d);
        assert_eq!((d.pieces.len(), d.seams.len()), (2, 2));
        assert!((size(&d) - 400.0).abs() < 0.1, "{}", size(&d));
        for s in &d.seams {
            assert!((d.run_length(&s.a) - d.run_length(&s.b)).abs() < 0.01);
        }
        assert!(d.piece(new).is_some());
        assert_eq!(d.merge(0), Ok(1));
        sound(&d);
        assert_eq!((d.pieces.len(), d.seams.len()), (1, 0));
        assert!((size(&d) - 400.0).abs() < 0.1, "{}", size(&d));
    }

    #[test]
    fn cutting_the_front_down_the_middle_keeps_what_is_sewn_to_it() {
        let mut d = blocks::start("T-shirt").unwrap();
        let (id, before) = (d.pieces.iter().find(|p| p.name == "front").unwrap().id, d.checks().len());
        let (seams, was) = (d.seams.len(), size(&d));
        let (lo, hi) = d.piece(id).unwrap().bounds();
        let line = [vec2(0.0, lo.y), vec2(0.0, hi.y - 20.0)].map(Point::new).to_vec();
        d.piece_mut(id).unwrap().lines = vec![Line { points: line, closed: false, hole: false }];
        let new = d.cut_along(id, 0, false).unwrap();
        sound(&d);
        assert!(d.seams.len() >= seams, "{} seams, before {seams}", d.seams.len());
        assert!((size(&d) - was).abs() < 1.0);
        assert_eq!(d.piece(id).unwrap().twin, Some(new));
        assert_eq!(d.checks().len(), before, "{:?}", d.checks());
    }

    #[test]
    fn a_dart_takes_its_width_out_of_an_edge() {
        let mut d = square();
        d.dart(1, 0, 0.5, 3.0, 8.0).unwrap();
        sound(&d);
        assert_eq!((d.pieces[0].points.len(), d.seams.len()), (7, 1));
        assert!((size(&d) - (400.0 - 12.0)).abs() < 0.1, "{}", size(&d));
        let s = d.seams[0];
        assert!((d.run_length(&s.a) - d.run_length(&s.b)).abs() < 0.01);
        assert!(d.dart(1, 0, 0.5, 30.0, 8.0).is_err());
        assert!(d.dart(1, 3, 0.5, 3.0, 80.0).is_err());
        d.inner_dart(1, vec2(0.0, 5.0), 2.0, 6.0).unwrap();
        sound(&d);
        assert_eq!(d.seams.len(), 3);
    }

    #[test]
    fn pleats_make_a_piece_wider_and_its_edge_as_long_as_before() {
        for (kind, takes, seams) in [(Pleat::Knife, 2.0, 2), (Pleat::Box, 4.0, 4)] {
            let mut d = square();
            d.pleat(1, 2, 3, 1.0, kind).unwrap();
            sound(&d);
            let (lo, hi) = d.pieces[0].bounds();
            assert!((hi.x - lo.x - 20.0 - 3.0 * takes).abs() < 0.1, "{kind:?}: {}", hi.x - lo.x);
            assert_eq!(d.seams.len(), 3 * seams);
            assert!(square().pleat(1, 2, 9, 3.0, kind).is_err());
            for s in &d.seams {
                assert!((d.run_length(&s.a) - d.run_length(&s.b)).abs() < 0.02, "{kind:?}: {s:?}");
            }
        }
    }

    #[test]
    fn spreading_and_unfolding_keep_an_even_piece_even() {
        let mut d = square();
        d.pieces[0].even = true;
        d.spread(1, 0, 0.5, [6.0, 0.0]).unwrap();
        sound(&d);
        let p = &d.pieces[0];
        assert!(p.even && p.symmetric(), "{:?}", p.points);
        assert!((p.length(0) + p.length(1) - 26.0).abs() < 0.1 || (size(&d) - 460.0).abs() < 1.0, "{}", size(&d));

        let mut d = square();
        d.pieces[0].points[2].after = vec2(-3.0, 2.0);
        let was = size(&d);
        d.unfold(1, 1).unwrap();
        sound(&d);
        assert!(d.pieces[0].even, "{:?}", d.pieces[0].points);
        assert!((size(&d) - 2.0 * was).abs() < 0.5, "{} from {was}", size(&d));
        assert_eq!(d.pieces[0].points.len(), 6);
    }

    #[test]
    fn a_piece_turned_over_or_round_is_as_large_and_as_sewn() {
        let mut d = blocks::start("Tote bag").unwrap();
        let (id, was, seams) = (d.pieces[0].id, size(&d), d.seams.len());
        let long: Vec<f32> = d.seams.iter().map(|s| d.run_length(&s.a)).collect();
        d.flip(id);
        d.turn(id, 30.0);
        sound(&d);
        assert_eq!(d.seams.len(), seams);
        assert!((size(&d) - was).abs() < was * 1e-3);
        for (s, l) in d.seams.iter().zip(long) {
            assert!((d.run_length(&s.a) - l).abs() < 0.05);
        }
    }

    #[test]
    fn an_edge_gets_the_length_it_is_given() {
        let mut d = square();
        d.stretch(1, 0, 27.5);
        assert!((d.pieces[0].length(0) - 27.5).abs() < 0.02);
        d.widen(1, 1.0).unwrap();
        d.divide(1, 1, 4);
        assert_eq!(d.pieces[0].points.len(), 7);
        d.rule(1, 0, 0.5).unwrap();
        d.trace_inside(1, 2.0);
        assert_eq!(d.pieces[0].lines.len(), 2);
        assert!(d.widen(1, -30.0).is_err());
        sound(&d);
    }

    #[test]
    fn linings_and_patches_are_sewn_on() {
        let mut d = square();
        d.trace_inside(1, 5.0);
        let patch = d.patch(1, 0, None).unwrap();
        sound(&d);
        assert_eq!(d.seams.len(), 3);
        for s in &d.seams {
            assert!((d.run_length(&s.a) - d.run_length(&s.b)).abs() < 0.01);
        }
        assert!((area(&d.piece(patch).unwrap().outline()) - 100.0).abs() < 0.1);
        // Round the outline, and along the line where it is quilted.
        d.line_with(1).unwrap();
        assert_eq!(d.seams.len(), 11);
        sound(&d);
    }

    /// What it would take a person to sew, in how many seams that is: which edges meet.
    fn joins(d: &Design) -> Vec<((u32, usize), (u32, usize))> {
        let end = |r: &Run| (r.piece, r.edge);
        let mut all: Vec<_> = d.seams.iter().map(|s| (end(&s.a).min(end(&s.b)), end(&s.a).max(end(&s.b)))).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    #[test]
    fn loose_pieces_are_sewn_up_as_a_person_would() {
        for name in ["T-shirt", "Long sleeve", "Tank top", "Crewneck", "Joggers", "Shorts"] {
            let whole = blocks::start(name).unwrap();
            let mut d = whole.clone();
            d.seams.clear();
            d.sew_up();
            sound(&d);
            let (want, got) = (joins(&whole), joins(&d));
            assert_eq!(got, want, "{name}");
        }
    }
}
