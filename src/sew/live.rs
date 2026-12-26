//! The fitting room: a garment that hangs on a body while its pattern is being changed.
//!
//! The cloth lives on a thread of its own. It is told what changed and tells what it looks like now, and
//! rests when nothing moves.

use super::bake;
use super::body::{Body, CHEST, Form, HIPS, Pose, Side, WAIST};
use super::cloth::{Cloth, Fall, Garment, length};
use super::design::Design;
use super::person;
use super::place::Spot;
use super::trim::{self, Trims};
use crate::mesh::{Material, Mesh, Vertex};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// How fine the net is while one works, and when the garment is finished, cm.
pub const COARSE: f32 = 2.0;
pub const FINE: f32 = 1.05;

/// What to colour the cloth by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Map {
    #[default]
    Cloth,
    /// How far it is pulled, from not at all to a fifth longer.
    Stretch,
    /// The same against what the fabric is made for: whether it can be worn.
    Fit,
    /// How far it hangs off the body.
    Room,
    /// How hard it presses on the body.
    Press,
}

impl Map {
    pub const ALL: [(Self, &str); 5] = [
        (Map::Cloth, "Cloth"),
        (Map::Stretch, "Stretch"),
        (Map::Fit, "Tightness"),
        (Map::Room, "Room"),
        (Map::Press, "Pressure"),
    ];

    /// What the two ends of its scale mean.
    pub fn ends(self) -> (&'static str, &'static str) {
        match self {
            Map::Cloth => ("", ""),
            Map::Stretch => ("as cut", "+20%"),
            Map::Fit => ("loose", "too tight"),
            Map::Room => ("8 cm off", "touching"),
            Map::Press => ("none", "it digs in"),
        }
    }
}

/// What can be asked of it.
pub enum Order {
    /// The pattern is this now.
    Sew(Arc<Design>),
    /// Put it on again from the start.
    Again,
    Map(Map),
    Body(bool),
    /// Walk on the spot, or stand still again.
    Walk(bool),
    /// How the air moves, cm/s.
    Wind(Vec3),
    /// Hold these pieces just as they hang now.
    Freeze(Vec<u32>),
    /// Look inside: leave out what is in front of this, cm from the middle.
    Slice(Option<f32>),
    /// Pull the cloth at a vertex of the latest picture.
    Grab(Pull),
    Let,
    /// Sew this finely, starting from how the garment hangs now, and hand it over. Or stop once the flag is up.
    Finish(Arc<Design>, Arc<AtomicBool>, Done),
}

pub type Done = Box<dyn FnOnce(Result<Mesh, String>) + Send>;

#[derive(Clone, Copy, Debug)]
pub struct Pull {
    /// The piece, and the point of it.
    pub piece: u32,
    pub at: Vec2,
    /// Where to, in the space of the picture.
    pub to: Vec3,
}

/// The garment as it hangs now.
#[derive(Debug, Default)]
pub struct Look {
    /// The pattern it was sewn from. After a change the old one hangs there a little longer.
    pub design: Option<Arc<Design>>,
    pub mesh: Arc<Mesh>,
    /// The colour of each panel; none comes in the garment's.
    pub tints: Vec<Option<[u8; 3]>>,
    /// The space to show, which stays the same while the cloth only sways.
    pub frame: (Vec3, Vec3),
    /// The point of the wearer's space that is the middle of the picture.
    pub middle: Vec3,
    /// Colours stand for numbers, not for cloth.
    pub heat: bool,
    /// Mean and largest stretch.
    pub strain: (f32, f32),
    /// How far round the cloth is at the height of the chest, the waist and the hips, cm. None where there is none.
    pub girths: [Option<f32>; 3],
    pub moving: bool,
    /// Why it could not be cut as it is. The garment shown is the last one that could.
    pub trouble: Option<String>,
}

/// The name of the panel that is the body.
pub const SKIN: &str = "the body";
/// The colour of it.
const TAN: [u8; 3] = [0xC2, 0x98, 0x7E];

pub struct Tailor {
    tx: mpsc::Sender<Order>,
}

impl Tailor {
    /// `show` is called from the tailor's own thread. It ends when the tailor is dropped.
    pub fn start(show: impl Fn(Look) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || Room::default().work(&rx, show));
        Self { tx }
    }

    pub fn tell(&self, order: Order) {
        let _ = self.tx.send(order); // fails only while the window closes
    }
}

struct Work {
    design: Arc<Design>,
    garment: Garment,
    cloth: Cloth,
    trims: Trims,
}

impl Work {
    /// Cut and sewn, and hanging as an earlier state of it does.
    fn new(design: Arc<Design>, spacing: f32, old: Option<&Work>) -> Result<Self, String> {
        let design = design.worn().map_or(design, Arc::new);
        if design.pieces.is_empty() {
            return Err("Every piece is left out".into());
        }
        let mut garment = design.cut();
        let mut cloth = Cloth::sew(&mut garment, spacing)?;
        if let Some(old) = old {
            let same = design.same(&old.design);
            // A piece that was put somewhere else starts from there.
            let stays = |i: &usize| {
                let was = &old.design.pieces[*i];
                let now = design.piece(was.id);
                now.is_some_and(|p| (p.spot, p.slide, p.out) == (was.spot, was.slide, was.out))
            };
            cloth.follow(&old.cloth, |i| same.get(i).copied().flatten().filter(stays));
        }
        design.hold(&mut cloth);
        for t in design.tacks.iter().filter(|t| !t.open) {
            if let (Some(a), Some(b)) = (design.index(t.a.0), design.index(t.b.0)) {
                cloth.tie((a, t.a.1), (b, t.b.1));
            }
        }
        let trims = Trims::new(&design, &cloth);
        Ok(Self { design, garment, cloth, trims })
    }

    /// Add what is sewn on to a mesh of the cloth.
    fn trim(&self, mesh: &mut Mesh) {
        if self.trims.is_empty() {
            return;
        }
        // The points of the pattern come first in each panel.
        let mut light = vec![1.0; self.cloth.uv.len()];
        for (p, cut) in mesh.panels.iter().zip(&self.cloth.pieces) {
            let on = &mesh.indices[p.indices.start as usize..p.indices.end as usize];
            let first = on.iter().min().map_or(0, |i| *i as usize);
            cut.verts.clone().zip(first..).for_each(|(i, k)| light[i] = mesh.vertices[k].ao.x);
        }
        self.trims.bake(&self.design, &self.cloth, |i| light[i], mesh);
    }

    /// Sewn, and put on. It hangs in a coarse net first, which is quick and does not tangle, and goes on from there.
    fn dressed(design: Arc<Design>, body: &Body, spacing: f32) -> Result<Self, String> {
        let mut coarse = Self::new(design.clone(), spacing.max(COARSE), None)?;
        coarse.cloth.drape(body);
        if spacing >= COARSE { Ok(coarse) } else { Self::new(design, spacing, Some(&coarse)) }
    }

    /// Nobody lets sleeves hang over their hands. They are pushed up to the wrists, and gather along the forearms.
    fn push_up(&mut self, body: &Body) {
        let figure = body.figure();
        let (mut held, mut slid) = (vec![], vec![]);
        for (n, spot) in [Spot::LeftArm, Spot::RightArm].into_iter().enumerate() {
            let [elbow, wrist] = [1, 2].map(|k| Side::mirror(n, figure.sides[n].joints[k]) * figure.s);
            let down = (wrist - elbow).normalize();
            let mut on: BTreeMap<usize, bool> = BTreeMap::new();
            for (p, cut) in self.design.pieces.iter().zip(&self.cloth.pieces).filter(|(p, _)| p.spot == spot) {
                let rib = self.design.fabrics[p.fabric].material == Material::Rib;
                cut.verts.clone().for_each(|i| *on.entry(self.cloth.particle[i]).or_default() |= rib);
            }
            let along = |i: usize| (self.cloth.pos[i] - wrist).dot(down);
            let end = on.keys().map(|i| along(*i)).fold(f32::MIN, f32::max);
            let up = end - 0.5;
            if up <= 0.0 {
                continue; // short enough
            }
            let holds = |i: usize, rib: bool| rib || along(i) > end - 2.0;
            let off = |i: usize| self.cloth.pos[i] - wrist - down * along(i);
            let round: Vec<Vec3> = on.iter().filter(|(i, rib)| holds(**i, **rib)).map(|(i, _)| off(*i)).collect();
            let aside = round.iter().sum::<Vec3>() / round.len() as f32;
            for (i, rib) in on {
                let (was, t) = (self.cloth.pos[i], along(i));
                if holds(i, rib) {
                    let off = (off(i) - aside).clamp_length_max(if rib { 4.2 } else { 5.0 });
                    held.push((i, was, wrist + down * (t - up) + off));
                } else {
                    slid.push((i, down * -up * (1.0 - (end - t - 6.0) / 38.0).clamp(0.0, 1.0)));
                }
            }
        }
        for step in 1..=20_u8 {
            self.cloth.held.extend(held.iter().map(|(i, was, to)| (*i, was.lerp(*to, f32::from(step) / 20.0))));
            slid.iter().for_each(|(i, by)| self.cloth.pos[*i] += *by / 20.0);
            self.cloth.fall(body, Fall::SWAY, 0.03);
        }
    }

    /// Let it come to rest where it hangs, and bake it, unless it is called off.
    fn finish(mut self, off: &AtomicBool) -> Result<Mesh, String> {
        for how in [[Fall::DROP; 5], [Fall::SETTLE; 5]].into_iter().flatten() {
            if off.load(Ordering::Relaxed) {
                return Err("It is not wanted any more".into());
            }
            self.cloth.fall(&self.design.body, how, 0.16);
        }
        self.cloth.smooth(2);
        Ok(self.baked().0)
    }

    /// The garment as it hangs, lit, around the middle of the picture; and where that is.
    fn baked(&self) -> (Mesh, Vec3) {
        let mut mesh = bake::mesh(&self.garment, &self.cloth, &hems(&self.design), None);
        let mid = middle(mesh.bounds());
        crate::shade::occlude(&mut mesh, 22.0);
        self.trim(&mut mesh);
        mesh.vertices.iter_mut().for_each(|v| v.pos -= mid);
        (mesh, mid)
    }
}

impl Work {
    /// How long a tape round it is at a height, sleeves aside.
    fn girth(&self, y: f32) -> Option<f32> {
        let mut at: Vec<Vec2> = vec![];
        for (p, cut) in self.design.pieces.iter().zip(&self.cloth.pieces) {
            if matches!(p.spot, Spot::LeftArm | Spot::RightArm | Spot::Aside) {
                continue;
            }
            for t in &self.cloth.tris[cut.tris.clone()] {
                let c = t.map(|i| self.cloth.pos[self.cloth.particle[i]]);
                for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
                    if (a.y > y) != (b.y > y) {
                        at.push(a.lerp(b, (y - a.y) / (b.y - a.y)).xz());
                    }
                }
            }
        }
        // It lies on what stands out farthest, and spans the rest.
        at.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let half = |points: &mut dyn Iterator<Item = &Vec2>| {
            let mut out: Vec<Vec2> = vec![];
            for p in points {
                while let [.., a, b] = out[..]
                    && (b - a).perp_dot(*p - b) <= 0.0
                {
                    out.pop();
                }
                out.push(*p);
            }
            length(&out)
        };
        let round = half(&mut at.iter()) + half(&mut at.iter().rev());
        (round > 20.0).then_some(round)
    }
}

#[derive(Default)]
struct Room {
    on: Option<Work>,
    map: Map,
    body: bool,
    skin: Option<(Body, Vec<Vertex>, Vec<u32>)>,
    /// How the body stands now. It is dressed standing straight, and only then takes its pose.
    stand: Option<Body>,
    /// Seconds it has walked.
    walk: Option<f32>,
    wind: Vec3,
    frozen: Vec<u32>,
    slice: Option<f32>,
    pull: Option<usize>,
    /// The space it takes up. The picture is centred on the middle of it.
    frame: Option<(Vec3, Vec3)>,
    /// Simulated seconds since it was last sewn. The seams pull together first.
    age: f32,
    /// How long it has hardly moved.
    still: f32,
    /// Seconds since the pattern changed. How it hangs then still comes from how it hung before: folded under
    /// somewhere, or caught on a shoulder. So it is put on afresh once nobody is changing it, elsewhere and out of
    /// sight, and eased into that.
    changed: Option<f32>,
    fresh: Option<mpsc::Receiver<Result<Work, String>>>,
    next: Option<Work>,
    trouble: Option<String>,
}

impl Room {
    fn work(mut self, rx: &mpsc::Receiver<Order>, show: impl Fn(Look)) {
        let mut moving = false;
        loop {
            // At rest it waits, and uses nothing.
            let first = if moving { None } else { Some(rx.recv()) };
            let mut orders = vec![];
            match first {
                Some(Err(_)) => return,
                Some(Ok(o)) => orders.push(o),
                None => {}
            }
            loop {
                match rx.try_recv() {
                    Ok(o) => orders.push(o),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
            // While a point is dragged the pattern changes many times over: only the latest counts.
            let last = orders.iter().rposition(|o| matches!(o, Order::Sew(_)));
            for (i, o) in orders.into_iter().enumerate() {
                if !matches!(o, Order::Sew(_)) || Some(i) == last {
                    moving |= self.take(o);
                }
            }
            let began = Instant::now();
            if moving {
                moving = self.step(1.0 / 30.0);
            }
            if let Some(look) = self.look(moving) {
                show(look);
            }
            // No faster than life, or it would be over before one saw it.
            if moving {
                std::thread::sleep(Duration::from_secs_f32(1.0 / 60.0).saturating_sub(began.elapsed()));
            }
        }
    }

    /// Whether the cloth may move because of it.
    fn take(&mut self, order: Order) -> bool {
        match order {
            Order::Sew(design) => match Work::new(design, COARSE, self.on.as_ref()) {
                Ok(new) => {
                    self.age = match &self.on {
                        None => 0.0,
                        // New pieces start flat, and new seams have some way to go.
                        Some(old) if new.design.pieces.iter().any(|p| old.design.piece(p.id).is_none()) => 0.0,
                        Some(old) if old.design.seams.len() != new.design.seams.len() => 0.3,
                        Some(_) => self.age.clamp(0.0, GATHERED),
                    };
                    let other = |old: &Work| old.design.stamp() != new.design.stamp();
                    // What is held as it hangs would not hang like that any more.
                    if self.on.as_ref().is_some_and(|old| other(old) || self.unsettled()) && self.frozen.is_empty() {
                        self.changed = Some(0.0);
                    }
                    (self.on, self.trouble, self.pull, self.next) = (Some(new), None, None, None);
                    self.breathe();
                }
                Err(e) => {
                    self.trouble = Some(e);
                    return false;
                }
            },
            Order::Finish(design, off, done) => {
                let there = self.age > 2.5 && self.stand == Some(design.body) && !self.unsettled();
                let worn = self.on.as_ref().filter(|_| there);
                let new = worn.map(|w| Work::new(design.clone(), FINE, Some(w)));
                std::thread::spawn(move || {
                    let body = design.body;
                    done(new.unwrap_or_else(|| Work::dressed(design, &body, FINE)).and_then(|w| w.finish(&off)));
                });
                return false;
            }
            Order::Again => {
                let Some(old) = self.on.take() else { return false };
                (self.stand, self.changed) = (None, None);
                return self.take(Order::Sew(old.design));
            }
            Order::Map(m) => {
                self.map = m;
                return false;
            }
            Order::Body(on) => {
                self.body = on;
                return false;
            }
            Order::Slice(at) => {
                self.slice = at;
                return false;
            }
            Order::Walk(on) => self.walk = on.then_some(0.0),
            Order::Wind(w) => {
                self.wind = w;
                self.breathe();
            }
            Order::Freeze(ids) => {
                let old = std::mem::replace(&mut self.frozen, ids);
                (self.changed, self.next) = (None, None);
                // Letting go of some means finding out again what else is held.
                if old.iter().any(|i| !self.frozen.contains(i)) {
                    let Some(design) = self.on.as_ref().map(|w| w.design.clone()) else { return false };
                    let age = self.age;
                    self.take(Order::Sew(design));
                    self.age = age;
                }
                self.breathe();
            }
            Order::Grab(p) => {
                let Some(w) = &mut self.on else { return false };
                if let Some(new) = self.next.take() {
                    w.cloth = new.cloth;
                }
                let start = || w.design.index(p.piece).and_then(|i| w.cloth.nearest(i, p.at));
                self.pull = self.pull.or_else(start);
                if let Some(i) = self.pull {
                    w.cloth.held.insert(i, p.to + self.frame.map_or(Vec3::ZERO, middle));
                }
            }
            Order::Let => {
                if let (Some(i), Some(w)) = (self.pull.take(), &mut self.on) {
                    w.cloth.held.remove(&i);
                    w.design.hold(&mut w.cloth);
                }
            }
        }
        self.still = 0.0;
        true
    }

    /// Tell the cloth of the air and of what is held.
    fn breathe(&mut self) {
        if let Some(w) = &mut self.on {
            w.cloth.wind = self.wind;
            for i in self.frozen.iter().filter_map(|id| w.design.index(*id)) {
                w.cloth.freeze(i);
            }
        }
    }

    /// Whether it does not hang yet as its pattern alone says.
    fn unsettled(&self) -> bool {
        self.changed.is_some() || self.next.is_some()
    }

    /// Have it put on afresh, `dt` later than last time, unless it is being changed still.
    fn renew(&mut self, dt: f32) {
        let (Some(w), Some(t)) = (&self.on, &mut self.changed) else { return };
        *t += dt;
        match self.fresh.as_ref().map(|rx| rx.try_recv()) {
            None if *t > 0.4 => {
                let (tx, rx) = mpsc::channel();
                let d = w.design.clone();
                std::thread::spawn(move || {
                    let body = d.body;
                    _ = tx.send(Work::dressed(d, &body, COARSE));
                });
                self.fresh = Some(rx);
            }
            None | Some(Err(mpsc::TryRecvError::Empty)) => {}
            Some(done) => {
                self.fresh = None;
                // One that was changed meanwhile is put on once more.
                match done {
                    Ok(Ok(new)) if new.design.stamp() == w.design.stamp() => {
                        (self.next, self.changed) = (Some(new), None)
                    }
                    Ok(Ok(_)) => {}
                    _ => self.changed = None,
                }
            }
        }
    }

    /// Whether it goes on moving.
    fn step(&mut self, dt: f32) -> bool {
        let stands = self.on.as_ref().is_some_and(|w| self.stand == Some(w.design.body));
        if stands && self.walk.is_none() && self.pull.is_none() {
            self.renew(dt);
        }
        let Some(w) = &mut self.on else { return false };
        if let Some(new) = self.next.take() {
            if w.cloth.ease(&new.cloth) < 0.1 {
                w.cloth = new.cloth;
                self.breathe();
            } else {
                self.next = Some(new);
            }
            (self.age, self.still) = (2.6, 0.0);
            return true;
        }
        let mut goal = w.design.body;
        if let Some(t) = &mut self.walk {
            *t += dt;
            goal.pose = Pose::walk(*t);
        }
        let dressed = self.stand.filter(|b| b.form == goal.form);
        let from = dressed.unwrap_or(goal.rest());
        let to = match from.away(&goal) {
            _ if dressed.is_none() && self.age < 2.5 => from,
            far if far <= dt => goal,
            far => from.toward(&goal, dt / far),
        };
        if dressed.is_some() || self.age >= 2.5 {
            self.stand = Some(to);
        }
        let busy = to != goal || self.walk.is_some() || self.wind != Vec3::ZERO;
        let how = match self.age {
            a if a < GATHERED => Fall::GATHER,
            a if a < 2.5 => Fall::DROP,
            _ if busy => Fall::SWAY,
            _ => Fall::SETTLE,
        };
        w.cloth.sway(&from, &to, how, dt);
        self.age += dt;
        if busy {
            // It comes to rest once the body has.
            (self.age, self.still) = (self.age.min(6.0), 0.0);
            return true;
        }
        self.still = if w.cloth.unrest() < 1.2 { self.still + dt } else { 0.0 };
        // Knit creeps for ever. Nobody needs to watch that.
        (self.still < 0.3 && self.age < 9.0) || self.pull.is_some() || self.age < GATHERED || self.changed.is_some()
    }

    fn look(&mut self, moving: bool) -> Option<Look> {
        let heat = self.map != Map::Cloth;
        let Some(w) = &self.on else {
            return self.trouble.clone().map(|e| Look { trouble: Some(e), ..Look::default() });
        };
        let (d, c) = (&w.design, &w.cloth);
        let numbers = self.numbers(w);
        let mut mesh = bake::mesh(&w.garment, c, &hems(d), heat.then_some(&numbers));
        let mut tints: Vec<_> = d.pieces.iter().map(|p| d.fabrics[p.fabric].rgb).collect();
        if !heat {
            w.trim(&mut mesh);
            tints.extend(mesh.panels[d.pieces.len()..].iter().map(|p| trim::tint(p.name)));
        }
        let (lo, hi) = mesh.bounds();
        // Let it sway, but follow when it grows out of the picture or shrinks in it.
        let fits = |f: &(Vec3, Vec3)| {
            let (size, room) = (hi - lo, f.1 - f.0);
            lo.cmpge(f.0).all() && hi.cmple(f.1).all() && room.x < size.x * 1.3 + 8.0 && room.y < size.y * 1.3 + 8.0
        };
        let frame = self.frame.filter(fits).unwrap_or((lo - 3.0, hi + 3.0));
        self.frame = Some(frame);
        // The body stays whole, so that one sees how far the cloth is from it.
        if let Some(z) = self.slice {
            behind(&mut mesh, z);
        }
        if self.body && d.body.form == Form::Person {
            let body = self.stand.unwrap_or(d.body.rest());
            let (_, skin, on) = match self.skin.take().filter(|s| s.0 == body) {
                Some(s) => self.skin.insert(s),
                None => {
                    let (v, i) = body.skin();
                    self.skin.insert((body, v, i))
                }
            };
            let mut skin = skin.clone();
            if body.is_grown() {
                let figure = body.figure();
                let near = mesh.around(&figure.ends());
                person::tuck(&mut skin, &figure, false, |from, way| near.raycast(from, way).map(|hit| hit.2));
            }
            tints.push(Some(join(&mut mesh, &skin, on, body.is_grown())));
        }
        let girths = [CHEST, WAIST, HIPS].map(|y| w.girth(y * d.body.scale()));
        let mid = middle(frame);
        mesh.vertices.iter_mut().for_each(|v| v.pos -= mid);
        let trouble = self.trouble.clone();
        let frame = (frame.0 - mid, frame.1 - mid);
        let (design, mesh) = (Some(d.clone()), Arc::new(mesh));
        Some(Look { design, mesh, tints, frame, middle: mid, heat, strain: c.strain(), girths, moving, trouble })
    }

    /// The map's number at every point of the pattern, 0 to 1.
    fn numbers(&self, w: &Work) -> Vec<f32> {
        let (d, c) = (&w.design, &w.cloth);
        match self.map {
            Map::Cloth => vec![],
            Map::Stretch => c.stretched().iter().map(|s| ((s.z - 1.0) / 0.2).clamp(0.0, 1.0)).collect(),
            Map::Fit => {
                let s = c.stretched();
                let mut out = vec![0.0; s.len()];
                for (p, cut) in d.pieces.iter().zip(&c.pieces) {
                    let limit = d.fabrics[p.fabric].limit();
                    cut.verts.clone().for_each(|i| out[i] = ((s[i].z - 1.0) / limit).clamp(0.0, 1.0));
                }
                out
            }
            Map::Room => {
                let figure = self.stand.unwrap_or(d.body.rest()).figure();
                let off = |p: Vec3| figure.sample(p, 10.0).map_or(10.0, |s| s.0);
                c.particle.iter().map(|i| (1.0 - (off(c.pos[*i]) - 0.6) / 8.0).clamp(0.0, 1.0)).collect()
            }
            Map::Press => {
                let mut out = vec![0.0; c.uv.len()];
                for (p, cut) in d.pieces.iter().zip(&c.pieces) {
                    // What pushes back is as much more as the cloth is heavier. A waistband that holds up trousers
                    // presses with about 1 kPa.
                    let heavy = d.fabrics[p.fabric].weight / 1000.0 / 100.0;
                    cut.verts.clone().for_each(|i| out[i] = (c.press[c.particle[i]] * heavy / 1000.0).clamp(0.0, 1.0));
                }
                out
            }
        }
    }
}

/// Add a body to the garment on it, and say what colour it is.
fn join(mesh: &mut Mesh, skin: &[Vertex], on: &[u32], person: bool) -> [u8; 3] {
    let (first, base) = (mesh.indices.len() as u32, mesh.vertices.len() as u32);
    mesh.vertices.extend_from_slice(skin);
    mesh.indices.extend(on.iter().map(|i| i + base));
    // A mannequin is grey all over.
    let (what, rgb) = if person { (Material::Skin, TAN) } else { (Material::Paper, [0xB9, 0xB4, 0xAE]) };
    bake::finish_panel(mesh, SKIN, what, first, Vec2::ZERO);
    rgb
}

/// The garment on whoever it was cut for, standing at ease, to take a picture of.
pub fn worn(d: &Arc<Design>, spacing: f32) -> Result<Look, String> {
    let rest = d.body.rest();
    let ease = Body { pose: Pose::EASE, ..rest };
    let mut w = Work::dressed(d.clone(), &rest, spacing)?;
    let at = |i: u8| rest.toward(&ease, f32::from(i) / 20.0);
    (0..20).for_each(|i| w.cloth.sway(&at(i), &at(i + 1), Fall::SWAY, 0.03));
    w.push_up(&ease);
    (0..5).for_each(|_| w.cloth.fall(&ease, Fall::SETTLE, 0.16));
    w.cloth.smooth(2);
    let (mut mesh, was) = w.baked();
    let mut tints: Vec<_> = w.design.pieces.iter().map(|p| w.design.fabrics[p.fabric].rgb).collect();
    tints.extend(mesh.panels[tints.len()..].iter().map(|p| trim::tint(p.name)));
    // Hands are wider than the figure's, which is all the cloth knows of. What would come through it stays under it.
    let (mut skin, on) = ease.skin();
    person::tuck(&mut skin, &ease.figure(), true, |from, way| mesh.raycast(from - was, way).map(|hit| hit.2));
    let mut frame = mesh.bounds();
    if frame.1.y + was.y > CHEST {
        frame.1.y = frame.1.y.max(31.0 * ease.scale() - was.y); // with the head
    }
    let shift = middle(frame);
    let middle = shift + was;
    mesh.vertices.iter_mut().for_each(|v| v.pos -= shift);
    skin.iter_mut().for_each(|v| v.pos -= middle);
    let frame = (frame.0 - shift, frame.1 - shift);
    tints.push(Some(join(&mut mesh, &skin, &on, ease.is_grown())));
    Ok(Look { design: Some(w.design.clone()), mesh: Arc::new(mesh), tints, frame, middle, ..Look::default() })
}

/// Cut away of a mesh what is in front of a plane.
fn behind(m: &mut Mesh, z: f32) {
    let old = std::mem::take(&mut m.indices);
    for p in &mut m.panels {
        let first = m.indices.len() as u32;
        for t in old[p.indices.start as usize..p.indices.end as usize].chunks_exact(3) {
            // Walk round the triangle and keep what lies behind, with new corners where it crosses.
            let mut kept: Vec<u32> = vec![];
            for (i, j) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (m.vertices[i as usize], m.vertices[j as usize]);
                if a.pos.z < z {
                    kept.push(i);
                }
                if (a.pos.z < z) != (b.pos.z < z) {
                    let k = (z - a.pos.z) / (b.pos.z - a.pos.z);
                    kept.push(m.vertices.len() as u32);
                    m.vertices.push(Vertex {
                        pos: a.pos.lerp(b.pos, k),
                        normal: a.normal.lerp(b.normal, k),
                        uv: a.uv.lerp(b.uv, k),
                        ao: a.ao.lerp(b.ao, k),
                        ..a
                    });
                }
            }
            (2..kept.len()).for_each(|n| m.indices.extend([kept[0], kept[n - 1], kept[n]]));
        }
        p.indices = first..m.indices.len() as u32;
    }
}

/// A walk that goes round and round: the garment as it is at the start, and where every corner of it and the way that
/// faces is at each step after that. The last step leads back to the start.
pub struct Walk {
    pub mesh: Mesh,
    pub steps: Vec<Vec<(Vec3, Vec3)>>,
    /// Seconds from one to the next.
    pub every: f32,
}

/// Dress a person, let them walk a while, and record one round of it, `steps` to it.
pub fn walk(d: &Arc<Design>, spacing: f32, steps: usize) -> Result<Walk, String> {
    let rest = d.body.rest();
    let mut w = Work::dressed(d.clone(), &rest, spacing)?;
    let at = |t: f32| Body { pose: Pose::walk(t), ..rest };
    let every = Pose::ROUND / steps as f32;
    let (warm, mut t) = (steps * 2, 0.0);
    for _ in 0..warm {
        w.cloth.sway(&at(t), &at(t + every), Fall::SWAY, every);
        t += every;
    }
    let (mesh, mid) = w.baked();
    let mut out = Walk { mesh, steps: vec![], every };
    for _ in 0..steps {
        w.cloth.sway(&at(t), &at(t + every), Fall::SWAY, every);
        t += every;
        let mut m = bake::mesh(&w.garment, &w.cloth, &hems(&w.design), None);
        w.trim(&mut m);
        out.steps.push(m.vertices.iter().map(|v| (v.pos - mid, v.normal)).collect());
    }
    // It never comes back to quite the same folds. The last step does.
    if let Some(last) = out.steps.last_mut() {
        *last = out.mesh.vertices.iter().map(|v| (v.pos, v.normal)).collect();
    }
    Ok(out)
}

/// Seconds the seams take to pull together.
const GATHERED: f32 = 0.8;

/// What turns in the middle of the picture. A garment hangs around the middle of the body, left and right.
fn middle((lo, hi): (Vec3, Vec3)) -> Vec3 {
    Vec3::new(0.0, (lo.y + hi.y) / 2.0, (lo.z + hi.z) / 2.0)
}

fn hems(d: &Design) -> Vec<f32> {
    d.pieces.iter().map(|p| d.fabrics[p.fabric].hem()).collect()
}

/// Sew a garment and let it come to rest, ready to be shown and printed on.
pub fn finish(d: &Arc<Design>, spacing: f32) -> Result<Mesh, String> {
    finish_unless(d, spacing, &AtomicBool::new(false))
}

/// The same, but it stops once the flag is up.
pub fn finish_unless(d: &Arc<Design>, spacing: f32, off: &AtomicBool) -> Result<Mesh, String> {
    Work::dressed(d.clone(), &d.body, spacing)?.finish(off)
}

#[cfg(test)]
mod tests {
    use super::super::blocks;
    use super::*;

    /// Wait for a picture of it.
    fn until(rx: &mpsc::Receiver<Look>, ok: impl Fn(&Look) -> bool) -> Look {
        let began = Instant::now();
        loop {
            let look = rx.recv_timeout(Duration::from_secs(60)).expect("the tailor went quiet");
            if ok(&look) {
                return look;
            }
            assert!(began.elapsed() < Duration::from_secs(120), "that never happened");
        }
    }

    #[test]
    fn sleeves_end_at_the_wrists_of_whoever_wears_them() {
        let d = Arc::new(blocks::start("Hoodie").unwrap());
        let look = worn(&d, 3.0).unwrap();
        let (figure, scale) = (Body { pose: Pose::EASE, ..d.body.rest() }.figure(), d.body.scale());
        let skin = look.mesh.panels.iter().find(|p| p.name == SKIN).expect("somebody wears it");
        assert_eq!(skin.material, Material::Skin);
        for (n, name) in ["left cuff", "right cuff"].into_iter().enumerate() {
            let cuff = look.mesh.panels.iter().find(|p| trim::owner(p.name) == name).expect("it has cuffs");
            let [elbow, wrist] = [1, 2].map(|k| Side::mirror(n, figure.sides[n].joints[k]) * scale);
            let on = &look.mesh.indices[cuff.indices.start as usize..cuff.indices.end as usize];
            let end = on
                .iter()
                .map(|i| (look.mesh.vertices[*i as usize].pos + look.middle - wrist).dot((wrist - elbow).normalize()))
                .fold(f32::MIN, f32::max);
            assert!((-1.5..3.0).contains(&end), "the {name} ends {end:.1} cm past the wrist");
        }
        let top = look.mesh.vertices.iter().map(|v| v.pos.y).fold(f32::MIN, f32::max);
        assert!(top <= look.frame.1.y, "the head is cut off");
    }

    #[test]
    fn what_is_worn_over_something_wide_covers_it() {
        let mut d = blocks::start("Boxy T-shirt").unwrap();
        d.wear_over(&blocks::start("Crewneck").unwrap());
        let w = Work::dressed(Arc::new(d), &Body::default(), COARSE).unwrap();
        let (mesh, mid) = w.baked();
        let (mut under, mut all) = (0, 0);
        for (i, side) in (0..40 * 40 * 2).map(|i| (i / 2, if i % 2 == 0 { 1.0 } else { -1.0 })) {
            // From the front and the back, between the chest and the hips.
            let at =
                Vec3::new((i % 40) as f32 * 0.7 - 14.0, CHEST + (HIPS + 6.0 - CHEST) * (i / 40) as f32 / 40.0, 0.0);
            let from = at - mid + Vec3::Z * 100.0 * side;
            if let Some((panel, ..)) = mesh.raycast(from, -Vec3::Z * side) {
                let name = trim::owner(mesh.panels[panel].name);
                all += 1;
                under += usize::from(w.design.pieces.iter().any(|p| p.name == name && p.layer == 0));
            }
        }
        assert!(all > 3000 && under * 100 < all, "of {all} places {under} show what is underneath");
        // A tape goes round the outside of it all.
        assert!(w.girth(CHEST).unwrap() > 105.0);
    }

    #[test]
    fn how_it_hangs_comes_from_its_pattern_alone() {
        let (tx, rx) = mpsc::channel();
        let t = Tailor::start(move |l| _ = tx.send(l));
        t.tell(Order::Sew(Arc::new(blocks::start("T-shirt").unwrap())));
        until(&rx, |l| !l.moving);
        // Followed from how the shirt hung, the hoodie would be caught below the shoulders, stretched ten times over.
        let d = Arc::new(blocks::start("Hoodie").unwrap());
        t.tell(Order::Sew(d.clone()));
        let hung = until(&rx, |l| !l.moving && l.design.as_ref().is_some_and(|l| l.stamp() == d.stamp()));
        assert!(hung.strain.1 < 1.0, "a side of the net is stretched to {:.1} times its length", hung.strain.1 + 1.0);
        let fresh = Work::dressed(d.clone(), &d.body, COARSE).unwrap().baked().0.bounds();
        let now = hung.mesh.bounds();
        let (tall, was) = (now.1.y - now.0.y, fresh.1.y - fresh.0.y);
        assert!((tall - was).abs() < 2.0, "{tall} cm tall, not {was}");
    }

    #[test]
    fn a_walk_moves_legs_and_cloth_and_ends_where_it_began() {
        let d = Arc::new(blocks::start("Shorts").unwrap());
        let w = walk(&d, COARSE * 1.3, 8).unwrap();
        assert_eq!(w.steps.len(), 8);
        let far = |n: usize| {
            let all = w.steps[n].iter().zip(&w.mesh.vertices);
            all.map(|(to, v)| to.0.distance(v.pos)).fold(0.0, f32::max)
        };
        assert!(far(7) < 1e-4, "{}", far(7));
        // Half a round on, the other leg is in front.
        assert!((4.0..60.0).contains(&far(3)), "{}", far(3));
    }

    #[test]
    fn the_tailor_follows_changes_and_then_rests() {
        let (tx, rx) = mpsc::channel();
        let t = Tailor::start(move |l| _ = tx.send(l));
        let mut d = blocks::start("Tank top").unwrap();
        t.tell(Order::Sew(Arc::new(d.clone())));
        let hung = until(&rx, |l| !l.moving);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "it goes on working when nothing moves");
        assert!(hung.mesh.panels.iter().map(|p| p.name).eq(d.pieces.iter().map(|p| p.name.as_str())));
        assert!(hung.strain.0 < 0.06, "stretched by {}", hung.strain.0);

        // A longer front and back: the garment grows where it hangs.
        let tall = |l: &Look| l.mesh.bounds().1.y - l.mesh.bounds().0.y;
        for id in [1, 2] {
            let at = d.piece(id).unwrap().points[0].at;
            d.move_point(id, None, 0, at - Vec2::Y * 20.0); // the other corner of the hem goes along
        }
        t.tell(Order::Sew(Arc::new(d.clone())));
        let longer = until(&rx, |l| !l.moving);
        assert!((tall(&longer) - tall(&hung) - 20.0).abs() < 2.0, "{} to {}", tall(&hung), tall(&longer));

        // A pattern that cannot be cut is explained, and the last good one stays up.
        let mut bad = d.clone();
        let p = &mut bad.pieces[0].points;
        let n = p.len();
        (p[1].at, p[n - 1].at) = (p[n - 1].at, p[1].at);
        t.tell(Order::Sew(Arc::new(bad)));
        let look = until(&rx, |l| l.trouble.is_some());
        assert_eq!(look.mesh.panels.len(), d.pieces.len());

        t.tell(Order::Map(Map::Fit));
        let look = until(&rx, |l| l.heat);
        assert!(look.mesh.vertices.iter().all(|v| (0.0..=1.0).contains(&v.edge.x)));

        t.tell(Order::Body(true));
        assert!(until(&rx, |l| l.mesh.panels.len() > d.pieces.len()).mesh.panel(SKIN).is_some());
    }
}
