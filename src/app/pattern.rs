//! The cutting table: the flat pattern of a garment beside the garment itself, and the tools to change it.

use super::bars::TAG;
use super::look::{ACCENT, Look, choose, mark, rgb, small, strong, tick, word};
use super::stage::within;
use super::{App, Drag, Msg, View, wheel};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Modifiers, Pos2, Rect, Response, Sense, Shape,
    Slider, Stroke, Ui, UiBuilder, pos2, vec2,
};
use egui::accesskit::Role;
use glam::{Vec2, Vec3};
use platen::own::{self, Own};
use platen::project::Item;
use platen::render::{Hit, Scene};
use platen::sew::body::Form;
use platen::sew::cloth::{inside, resample};
use platen::sew::design::{Button, Design, Line, Piece, Pin, Point, Run, Stitch, Tack, Trim, nearest, slice};
use platen::sew::live::{self, Look as Worn, Map, Order, Pull, SKIN, Tailor};
use platen::study::Level;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Points of the screen around something that still count as it.
const NEAR: f32 = 8.0;
/// How high the bar under the garment is.
const FITTING: f32 = 108.0;
pub const BUTTON: Button = Button { size: 1.8, rgb: [58, 44, 36], snap: false };
/// The largest one can zoom in and out, points for a centimetre.
const ZOOM: (f32, f32) = (0.5, 120.0);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tool {
    #[default]
    Edit,
    Draw,
    Sew,
    Button,
    Measure,
}

const TOOLS: [(Tool, &str); 5] = [
    (Tool::Edit, "Edit"),
    (Tool::Draw, "Draw"),
    (Tool::Sew, "Sew"),
    (Tool::Button, "Buttons"),
    (Tool::Measure, "Measure"),
];

/// A place on an edge: the piece, the edge, and how far along it.
type Place = (u32, usize, f32);

/// What a drag on the garment does.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Hand {
    #[default]
    Turn,
    Pull,
    Pin,
    Tape,
}

/// What is chosen. A point says which line it is on; none is the outline.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Pick {
    #[default]
    None,
    Piece(u32),
    Edge(u32, usize),
    Point(u32, Option<usize>, usize),
    Print(u32, usize),
    Seam(usize),
    Tack(usize),
}

impl Pick {
    pub fn piece(self) -> Option<u32> {
        match self {
            Pick::Piece(id) | Pick::Edge(id, _) | Pick::Point(id, ..) | Pick::Print(id, _) => Some(id),
            Pick::None | Pick::Seam(_) | Pick::Tack(_) => None,
        }
    }

    /// Undo may have taken it away.
    fn there(self, d: &Design) -> bool {
        match self {
            Pick::None => true,
            Pick::Seam(n) => n < d.seams.len(),
            Pick::Tack(n) => n < d.tacks.len(),
            Pick::Piece(id) => d.piece(id).is_some(),
            Pick::Edge(id, e) => d.piece(id).is_some_and(|p| e < p.edges()),
            Pick::Print(id, n) => d.piece(id).is_some_and(|p| n < p.prints.len()),
            Pick::Point(id, l, n) => {
                let p = d.piece(id).filter(|p| l.is_none_or(|l| l < p.lines.len()));
                p.is_some_and(|p| n < p.list(l).len())
            }
        }
    }
}

/// What the pointer has hold of on the table.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Held {
    #[default]
    Nothing,
    Table,
    Piece {
        id: u32,
        from: Vec2,
        start: Vec2,
    },
    /// One point of a line, or the two ends of an edge.
    Points {
        id: u32,
        line: Option<usize>,
        was: [(usize, Vec2); 2],
        start: Vec2,
    },
    Handle {
        id: u32,
        line: Option<usize>,
        n: usize,
        after: bool,
    },
    Print {
        id: u32,
        n: usize,
        from: Vec2,
        start: Vec2,
    },
    PrintSize {
        id: u32,
        n: usize,
    },
    Pen,
    Tape,
}

/// What lies under the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Under {
    Nothing,
    Handle(u32, Option<usize>, usize, bool),
    PrintCorner(u32, usize),
    Print(u32, usize),
    Point(u32, Option<usize>, usize),
    Edge(u32, usize, f32),
    Piece(u32),
}

type Sewn = Result<(String, Own), String>;

/// What is going on at the table, none of which is saved.
#[derive(Default)]
pub struct Table {
    /// Who sews, for which product of the project, and the number of their pictures. A product is known by its name as
    /// well: undo may put another in the same place.
    tailor: Option<Tailor>,
    pub on: Option<(usize, String)>,
    pub serial: u32,
    pub look: Option<Arc<Worn>>,
    /// The pattern and size last looked at, and what the tailor was told because of it.
    seen: Option<(Arc<Design>, usize)>,
    pub told: Option<(u64, Vec<Option<[u8; 3]>>)>,
    pub map: Map,
    alone: bool,
    hand: Hand,
    /// The piece and the place on it being pulled, and where that was, in the wearer's space.
    pull: Option<(u32, Vec2, Vec3)>,
    /// A tape held against the garment or the body: both ends, in the wearer's space.
    pub tape: Option<[Vec3; 2]>,
    /// The wearer walks; the wind, m/s; how much is cut away to look inside; and the pieces that are held.
    pub walks: bool,
    wind: f32,
    open: f32,
    pub frozen: Vec<u32>,

    pub tool: Tool,
    pub pick: Pick,
    held: Held,
    /// The middle of the table as one sees it, and points for a centimetre. None fits everything.
    view: Option<(Vec2, f32)>,
    pen: Vec<Point>,
    /// The piece the pen draws on, if not a new one.
    on_piece: Option<u32>,
    /// Where the chosen edge was pressed, as a share of it.
    pub along: f32,
    /// The edges of a seam that is still being made: those on one side, and on the other.
    rows: [Vec<Place>; 2],
    side: usize,
    /// Where a button goes through, until it is said where it is sewn on.
    place: Option<(u32, Vec2)>,
    /// A tape laid on the table.
    pub ruler: Option<[Vec2; 2]>,
    /// A picture under the pieces to draw after, its middle and its width in cm.
    // shortcut: it is not saved with the project; do so when people come back to half a traced pattern.
    pub under: Option<(egui::TextureHandle, Vec2, f32)>,
    pub every_size: bool,

    /// The pattern being sewn for good and the flag that calls it off, and what came back, with what it was called.
    pub finishing: Option<(u64, Arc<AtomicBool>)>,
    done: Option<(String, Sewn)>,
    /// A pattern that cannot be sewn. It is not tried again until it changes.
    hopeless: Option<u64>,
    /// Export as soon as everything is sewn.
    pub export: bool,
}

impl Table {
    /// On to another garment.
    pub fn clear(&mut self) {
        *self = Self {
            along: 0.5,
            serial: self.serial + 1,
            map: self.map,
            alone: self.alone,
            finishing: self.finishing.take(),
            done: self.done.take(),
            export: self.export,
            ..Self::default()
        };
    }

    /// Show all of the table again.
    pub fn fit(&mut self) {
        self.view = None;
    }

    pub fn hold_still(&mut self, id: u32, held: bool) {
        self.frozen.retain(|i| *i != id);
        if held {
            self.frozen.push(id);
        }
        self.tell(Order::Freeze(self.frozen.clone()));
    }

    pub fn tell(&self, order: Order) {
        if let Some(t) = &self.tailor {
            t.tell(order);
        }
    }
}

/// The table as it lies in the window.
#[derive(Clone, Copy)]
pub struct Sheet {
    rect: Rect,
    mid: Vec2,
    zoom: f32,
}

impl Sheet {
    pub fn at(&self, p: Vec2) -> Pos2 {
        self.rect.center() + vec2(p.x - self.mid.x, self.mid.y - p.y) * self.zoom
    }

    pub fn middle(&self) -> Vec2 {
        self.mid
    }

    fn back(&self, p: Pos2) -> Vec2 {
        let d = (p - self.rect.center()) / self.zoom;
        self.mid + Vec2::new(d.x, -d.y)
    }
}

/// How the window is shared out: the table, and the room for the garment.
pub fn halves(full: Rect) -> (Rect, Rect) {
    let all = Rect::from_min_max(full.min + vec2(24.0, 62.0), full.max - vec2(TAG + 36.0, 24.0));
    let x = all.min.x + (all.width() * 0.54).round();
    (
        Rect::from_min_max(all.min, pos2(x, all.max.y)),
        Rect::from_min_max(pos2(x + 10.0, all.min.y), pos2(all.max.x, all.max.y - FITTING)),
    )
}

/// The inside of some closed lines, holes left out: strips between every two heights at which a line bends.
fn fill(lines: &[Vec<Pos2>], color: Color32) -> Shape {
    let mut heights: Vec<f32> = lines.iter().flatten().map(|p| p.y).collect();
    heights.sort_by(f32::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 0.3);
    let sides = || lines.iter().flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])));
    let mut m = egui::Mesh::default();
    for h in heights.windows(2) {
        let mid = (h[0] + h[1]) / 2.0;
        let x = |(a, b): (Pos2, Pos2), y: f32| a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0);
        let mut across: Vec<_> = sides().filter(|(a, b)| (a.y > mid) != (b.y > mid)).collect();
        across.sort_by(|a, b| x(*a, mid).total_cmp(&x(*b, mid)));
        for two in across.chunks_exact(2) {
            let n = m.vertices.len() as u32;
            for (s, y) in [(two[0], h[0]), (two[1], h[0]), (two[1], h[1]), (two[0], h[1])] {
                m.colored_vertex(pos2(x(s, y), y), color);
            }
            m.add_triangle(n, n + 1, n + 2);
            m.add_triangle(n, n + 2, n + 3);
        }
    }
    Shape::mesh(m)
}

/// Black or white, whichever can be read on it.
fn over(c: [u8; 3]) -> Color32 {
    let [r, g, b] = c.map(f32::from);
    if r * 0.3 + g * 0.59 + b * 0.11 > 125.0 { Color32::from_gray(24) } else { Color32::from_gray(245) }
}

/// The handles one can pull: those of the chosen point, or the two of the chosen edge.
fn handles(p: &Piece, pick: Pick) -> Vec<(Option<usize>, usize, bool)> {
    let all = match pick {
        Pick::Point(_, line, n) => vec![(line, n, false), (line, n, true)],
        Pick::Edge(_, e) => p.ends(e).map_or(vec![], |(line, a, b)| vec![(line, a, true), (line, b, false)]),
        _ => vec![],
    };
    let used = |(line, n, after): &(Option<usize>, usize, bool)| {
        let q = &p.list(*line)[*n];
        (if *after { q.after } else { q.before }) != Vec2::ZERO
    };
    all.into_iter().filter(used).collect()
}

fn tip(p: &Piece, (line, n, after): (Option<usize>, usize, bool)) -> Vec2 {
    let q = &p.list(line)[n];
    q.at + if after { q.after } else { q.before }
}

/// The lines of a piece: its outline, and those on it.
fn lists(p: &Piece) -> impl Iterator<Item = Option<usize>> {
    std::iter::once(None).chain((0..p.lines.len()).map(Some))
}

/// What is at a place of the table. Only the chosen piece shows its points and edges.
fn under(d: &Design, pick: Pick, at: Vec2, near: f32) -> Under {
    if let Some(p) = pick.piece().and_then(|id| d.piece(id)) {
        let q = at - p.at;
        if let Some((l, n, after)) = handles(p, pick).into_iter().find(|h| tip(p, *h).distance(q) < near) {
            return Under::Handle(p.id, l, n, after);
        }
        if let Pick::Print(id, n) = pick {
            let b = &p.prints[n];
            let half = b.size / 2.0;
            let off = q - (b.top - Vec2::new(0.0, half.y));
            if (off.abs() - half).abs().max_element() < near {
                return Under::PrintCorner(id, n);
            }
            if off.abs().cmple(half).all() {
                return Under::Print(id, n);
            }
        }
        let points = lists(p).flat_map(|l| p.list(l).iter().enumerate().map(move |(n, q)| (l, n, q.at)));
        let close = points.map(|(l, n, a)| (a.distance(q), l, n)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, l, n)) = close.filter(|c| c.0 < near) {
            return Under::Point(p.id, l, n);
        }
        if let Some((e, t)) = edge_at(p, q, near) {
            return Under::Edge(p.id, e, t);
        }
        if inside(&p.outline(), q) {
            return Under::Piece(p.id);
        }
    }
    let hit = d.pieces.iter().rev().find(|p| inside(&p.outline(), at - p.at) || edge_at(p, at - p.at, near).is_some());
    hit.map_or(Under::Nothing, |p| Under::Piece(p.id))
}

/// The nearest edge of a piece, and how far along it.
fn edge_at(p: &Piece, at: Vec2, near: f32) -> Option<(usize, f32)> {
    let all = (0..p.edges()).map(|e| (e, nearest(&p.line(e), at)));
    all.min_by(|a, b| a.1.1.total_cmp(&b.1.1)).filter(|e| e.1.1 < near).map(|(e, (t, _))| (e, t))
}

/// The nearest edge of any piece: which, and how far along it.
fn any_edge(d: &Design, at: Vec2, near: f32) -> Option<Place> {
    let all = d.pieces.iter().flat_map(|p| (0..p.edges()).map(move |e| (p.id, e, nearest(&p.line(e), at - p.at))));
    all.min_by(|a, b| a.2.1.total_cmp(&b.2.1)).filter(|e| e.2.1 < near).map(|(p, e, (t, _))| (p, e, t))
}

fn seam_color(n: usize) -> Color32 {
    rgb(wheel::from_hsv([(n as f32 * 0.618).fract(), 0.85, 0.72]))
}

impl App {
    /// The pattern of the garment on show, if it has one.
    pub fn design(&self) -> Option<&Arc<Design>> {
        self.item().own.as_ref()?.design.as_ref()
    }

    /// Change the pattern. The product and the garment follow.
    pub fn change(&mut self, f: impl FnOnce(&mut Design)) {
        self.project.item_mut().redesign(f);
    }

    /// Do something to the pattern that may not be possible. Then it stays as it is, and one is told why.
    pub fn attempt<T>(&mut self, f: impl FnOnce(&mut Design) -> Result<T, String>) -> Option<T> {
        let mut d = Design::clone(self.design()?);
        match f(&mut d) {
            Ok(done) => {
                self.change(|old| *old = d);
                Some(done)
            }
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    pub fn open_pattern(&mut self) {
        (self.selected, self.setup, self.view) = (None, false, View::Pattern);
        self.table.view = None;
        self.goal = Some(Default::default());
    }

    // --- Keeping up ----------------------------------------------------------------------------

    fn garment(&self, n: usize) -> Option<(usize, String)> {
        Some((n, self.project.items[n].own.as_ref()?.name.clone()))
    }

    /// Tell the tailor what changed. Called while the table is on show.
    fn consult(&mut self) {
        let Some(design) = self.design().cloned() else { return };
        let size = self.product().size_index(&self.item().size).min(design.sizes.len() - 1);
        let on = self.garment(self.project.current);
        if self.table.tailor.is_none() || self.table.on != on {
            self.table.clear();
            let (post, n) = (self.post.clone(), self.table.serial);
            let t = Tailor::start(move |look| post.send(Msg::Worn(n, look)));
            t.tell(Order::Map(self.table.map));
            t.tell(Order::Body(!self.table.alone));
            (self.table.tailor, self.table.on) = (Some(t), on);
        }
        if self.table.seen.as_ref().is_some_and(|(d, s)| Arc::ptr_eq(d, &design) && *s == size) {
            return;
        }
        let sized = design.sized(size);
        let now = (sized.stamp(), sized.fabrics.iter().map(|f| f.rgb).collect());
        self.table.seen = Some((design, size));
        if self.table.told.as_ref() != Some(&now) {
            self.table.told = Some(now);
            self.table.tell(Order::Sew(Arc::new(sized)));
        }
    }

    pub fn worn(&mut self, n: u32, look: Worn) {
        if n == self.table.serial {
            self.table.look = Some(Arc::new(look));
        }
    }

    pub fn sewn(&mut self, old: String, done: Sewn) {
        self.table.done = Some((old, done));
    }

    /// A changed pattern makes a changed product. Before the change is noted for undo.
    pub fn catch_up(&mut self) {
        if self.item().own.as_ref().is_some_and(Own::behind) {
            self.project.item_mut().alter(|_| ());
        }
    }

    /// Have garments whose pattern changed sewn for good, once nobody is at the table. After changes are noted for undo:
    /// this is not one.
    pub fn finish(&mut self) {
        if self.view != View::Pattern && (self.table.walks || self.table.wind > 0.0) {
            // Nobody is looking.
            (self.table.walks, self.table.wind) = (false, 0.0);
            self.table.tell(Order::Walk(false));
            self.table.tell(Order::Wind(Vec3::ZERO));
        }
        if let Some((stamp, off)) = &self.table.finishing {
            // Changed or removed meanwhile: do not keep people waiting for what they will not see.
            let wanted = |i: &Item| i.own.as_ref().and_then(|o| o.design.as_ref()).is_some_and(|d| d.stamp() == *stamp);
            if !self.project.items.iter().any(wanted) {
                off.store(true, Ordering::Relaxed);
            }
        }
        if let Some((old, done)) = self.table.done.take() {
            let off = self.table.finishing.take().is_some_and(|f| f.1.load(Ordering::Relaxed));
            let at = self.project.items.iter().position(|i| i.product == old);
            match (done, at) {
                (Ok((id, new)), Some(n)) => {
                    // Unless it was changed meanwhile: then it is sewn once more.
                    if self.project.items[n].sewn(&id, &new) {
                        self.history.amend(&self.project);
                    }
                }
                (Err(e), Some(n)) if !off => {
                    let own = self.project.items[n].own.as_ref();
                    self.table.hopeless = own.and_then(|o| o.design.as_ref()).map(|d| d.stamp());
                    let name = own.map_or(String::new(), |o| o.name.clone());
                    self.fail(format!("“{name}” cannot be sewn the way it is. {e}"));
                }
                _ => {} // it was changed or removed
            }
        }
        let waits = |i: &Item| {
            let own = i.own.as_ref().filter(|o| o.stale());
            let d = own.and_then(|o| o.design.as_ref());
            d.is_some_and(|d| self.table.hopeless.is_none() || self.table.hopeless != Some(d.stamp()))
        };
        let next = self.project.items.iter().position(waits);
        if next.is_none() && std::mem::take(&mut self.table.export) {
            return self.start_export();
        }
        let Some(n) =
            next.filter(|_| self.table.finishing.is_none() && (self.view != View::Pattern || self.table.export))
        else {
            return;
        };
        let item = &self.project.items[n];
        let (old, dir, post) = (item.product.clone(), self.dir.clone(), self.post.clone());
        let Some((own, d)) = item.own.clone().and_then(|o| Some((o.clone(), o.design?))) else { return };
        let off = Arc::new(AtomicBool::new(false));
        self.table.finishing = Some((d.stamp(), off.clone()));
        let done = move |mesh: Result<_, String>| {
            post.send(Msg::Sewn(old, mesh.and_then(|m| own::resew(&dir, &own, m))));
        };
        match &self.table.tailor {
            // Whoever has it hanging in front of them need not start again from flat pieces.
            Some(t) if self.table.on == self.garment(n) && self.table.told.is_some() => {
                t.tell(Order::Finish(d, off, Box::new(done)))
            }
            _ => _ = std::thread::spawn(move || done(live::finish_unless(&d, live::FINE, &off))),
        }
    }

    /// Whether the garment on show is still the rough one.
    pub fn rough(&self) -> bool {
        self.table.finishing.is_some() && self.item().own.as_ref().is_some_and(Own::stale)
    }

    /// Whether the export has to wait for the tailor. It starts by itself when everything is sewn.
    pub fn wait_for_tailor(&mut self) -> bool {
        self.catch_up();
        let open = |i: &Item| {
            i.own.as_ref().is_some_and(Own::stale) && (self.want.patterns || i.layers.iter().any(|l| !l.hidden))
        };
        let wait = self.project.items.iter().any(open) && self.table.hopeless.is_none() && !self.table.export;
        if wait {
            self.table.export = true;
            self.say("The garment is being sewn. The export starts by itself after that.".into(), None);
        }
        wait
    }

    // --- The room ------------------------------------------------------------------------------

    pub fn pattern(&mut self, ui: &mut Ui, full: Rect) {
        self.consult();
        let Some(design) = self.design().cloned() else { return };
        if !self.table.pick.there(&design) {
            self.table.pick = Pick::None;
        }
        let (table, body) = halves(full);
        self.dressed(ui, full, body);
        self.cutting(ui, table);
    }

    /// The table as it is on show.
    pub fn sheet(&self, rect: Rect) -> Sheet {
        let (mid, zoom) = self.table.view.unwrap_or_else(|| {
            let d = self.design();
            let bounds = d.iter().flat_map(|d| &d.pieces).map(|p| (p.at, p.bounds()));
            let (lo, hi) =
                bounds.fold((Vec2::MAX, Vec2::MIN), |(a, b), (at, (lo, hi))| (a.min(at + lo), b.max(at + hi)));
            let size = (hi - lo).max(Vec2::splat(10.0)) + 6.0;
            ((lo + hi) / 2.0, (rect.width() / size.x).min((rect.height() - 70.0) / size.y).clamp(ZOOM.0, ZOOM.1))
        });
        Sheet { rect, mid, zoom }
    }

    fn cutting(&mut self, ui: &mut Ui, rect: Rect) {
        let look = self.look.on_tag();
        let r = ui.interact(rect, ui.scope_id().with("table"), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(Role::Canvas, true, "Cutting table"));
        let mut sheet = self.sheet(rect);
        if let Some(p) = r.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let k = pinch * (scroll * 0.0035).exp();
            if k != 1.0 {
                // Whatever is under the pointer stays there.
                let at = sheet.back(p);
                sheet.zoom = (sheet.zoom * k).clamp(ZOOM.0, ZOOM.1);
                sheet.mid += at - sheet.back(p);
                self.table.view = Some((sheet.mid, sheet.zoom));
            }
        }
        match self.table.tool {
            Tool::Edit => self.edit_table(ui, &r, sheet),
            Tool::Draw => self.draw_table(ui, &r, sheet),
            Tool::Sew => self.sew_table(&r, sheet),
            Tool::Button => self.button_table(&r, sheet),
            Tool::Measure => self.measure_table(ui, &r, sheet),
        }
        // What the pointer did may have moved something or changed the view.
        let sheet = self.sheet(rect);
        self.paint_table(ui, &r, sheet);

        let at = Rect::from_min_size(rect.min + vec2(12.0, 10.0), vec2(rect.width() - 24.0, 34.0));
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
            let mut tool = self.table.tool;
            if choose(ui, &look, &mut tool, &TOOLS) {
                self.take_tool(tool);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if word(ui, &look, "Fit", FontId::proportional(14.0), false).clicked() {
                    self.table.view = None;
                }
            });
        });
        let hint = match (self.table.tool, self.table.side, self.table.pen.len(), self.table.on_piece) {
            (Tool::Edit, ..) if self.table.pick == Pick::None => "Press a piece to change it. Scroll to zoom.",
            (Tool::Edit, ..) => "Drag points and edges. Double-click an edge to add a point.",
            (Tool::Draw, _, 0, _) => "Click for corners, drag for curves. On a piece, this draws a line on it.",
            (Tool::Draw, _, _, None) => "Click the first point to close the piece. Esc gives up.",
            (Tool::Draw, ..) => "Click the first point to close it, or press Enter to leave it open.",
            (Tool::Sew, 0, ..) if self.table.rows[0].is_empty() && cfg!(target_os = "macos") => {
                "Press an edge, then the edge it is sewn to, here or on the body. For several in a row, hold Cmd."
            }
            (Tool::Sew, 0, ..) if self.table.rows[0].is_empty() => {
                "Press an edge, then the edge it is sewn to, here or on the body. For several in a row, hold Ctrl."
            }
            (Tool::Sew, 0, ..) => "Press the next edge, and the last one of this side without the key.",
            (Tool::Sew, ..) => "Now press the other edge. With Shift, only as far as the shorter one goes.",
            (Tool::Button, ..) if self.table.place.is_some() => "Now press the place it is sewn on.",
            (Tool::Button, ..) => "Press where the button goes through the cloth, or one that is there.",
            (Tool::Measure, ..) => "Drag from one place to another. It holds on to points.",
        };
        let at = pos2(rect.min.x + 16.0, rect.max.y - 12.0);
        let hint = ui.painter().layout(hint.into(), FontId::proportional(13.0), look.soft, rect.width() - 32.0);
        let hint_at = at - vec2(0.0, hint.size().y);
        let behind = Rect::from_min_size(hint_at, hint.size()).expand2(vec2(6.0, 3.0));
        ui.painter().rect_filled(behind, 4.0, look.paper.gamma_multiply(0.85));
        ui.painter().galley(hint_at, hint, look.soft);
    }

    pub fn take_tool(&mut self, tool: Tool) {
        let t = &mut self.table;
        (t.tool, t.on_piece, t.held) = (tool, None, Held::Nothing);
        (t.rows, t.side, t.place, t.ruler) = Default::default();
        t.pen.clear();
        if tool != Tool::Edit {
            t.pick = Pick::None;
        }
    }

    // --- Changing shapes -----------------------------------------------------------------------

    fn edit_table(&mut self, ui: &Ui, r: &Response, sheet: Sheet) {
        let Some(d) = self.design().cloned() else { return };
        let near = NEAR / sheet.zoom;
        if let Some(p) = r.hover_pos().filter(|_| self.table.held == Held::Nothing) {
            ui.ctx().set_cursor_icon(match under(&d, self.table.pick, sheet.back(p), near) {
                Under::Nothing => CursorIcon::Grab,
                Under::Handle(..) | Under::Point(..) => CursorIcon::Crosshair,
                Under::PrintCorner(..) => CursorIcon::ResizeNwSe,
                Under::Edge(..) => CursorIcon::PointingHand,
                Under::Print(..) | Under::Piece(_) => CursorIcon::Move,
            });
        }
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            self.hold(&d, sheet.back(p), near, ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down()));
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            let (free, straight) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
            self.drag_table(&d, sheet, sheet.back(p), r.drag_delta(), free, straight);
        }
        if r.drag_stopped() {
            self.table.held = Held::Nothing;
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
            let hit = under(&d, self.table.pick, sheet.back(p), near);
            if r.double_clicked() {
                match hit {
                    Under::Edge(id, e, t) => {
                        self.change(|d| d.split(id, e, t));
                        // The new point comes right after the one the edge starts at.
                        let start = d.piece(id).and_then(|p| p.ends(e));
                        self.table.pick = start.map_or(Pick::Piece(id), |(l, n, _)| Pick::Point(id, l, n + 1));
                        return;
                    }
                    Under::Point(id, l, n) => return self.change(|d| d.round_point(id, l, n)),
                    _ => {}
                }
            }
            if let Under::Edge(_, _, t) = hit {
                // The middle is where most things go.
                self.table.along = if (t - 0.5).abs() < 0.04 { 0.5 } else { t.clamp(0.01, 0.99) };
            }
            self.table.pick = match hit {
                Under::Nothing => Pick::None,
                Under::Handle(id, l, n, _) | Under::Point(id, l, n) => Pick::Point(id, l, n),
                Under::PrintCorner(id, n) | Under::Print(id, n) => Pick::Print(id, n),
                Under::Edge(id, e, _) => Pick::Edge(id, e),
                Under::Piece(id) => Pick::Piece(id),
            };
        }
    }

    /// Something has been taken hold of.
    fn hold(&mut self, d: &Design, start: Vec2, near: f32, table: bool) {
        let hit = if table { Under::Nothing } else { under(d, self.table.pick, start, near) };
        let spot = |id: u32, l: Option<usize>, n: usize| d.piece(id).map_or(Vec2::ZERO, |p| p.list(l)[n].at);
        (self.table.held, self.table.pick) = match hit {
            Under::Nothing => (Held::Table, self.table.pick),
            Under::Handle(id, line, n, after) => (Held::Handle { id, line, n, after }, self.table.pick),
            Under::PrintCorner(id, n) => (Held::PrintSize { id, n }, self.table.pick),
            Under::Print(id, n) => {
                let from = d.piece(id).map_or(Vec2::ZERO, |p| p.prints[n].top);
                (Held::Print { id, n, from, start }, self.table.pick)
            }
            Under::Point(id, line, n) => {
                let was = [(n, spot(id, line, n)); 2];
                (Held::Points { id, line, was, start }, Pick::Point(id, line, n))
            }
            Under::Edge(id, e, _) => {
                let (line, a, b) = d.piece(id).and_then(|p| p.ends(e)).unwrap_or_default();
                let was = [(a, spot(id, line, a)), (b, spot(id, line, b))];
                (Held::Points { id, line, was, start }, Pick::Edge(id, e))
            }
            Under::Piece(id) => {
                let from = d.piece(id).map_or(Vec2::ZERO, |p| p.at);
                (Held::Piece { id, from, start }, Pick::Piece(id))
            }
        };
    }

    fn drag_table(&mut self, d: &Design, sheet: Sheet, at: Vec2, moved: egui::Vec2, free: bool, straight: bool) {
        let level = |v: Vec2| {
            let along = if v.x.abs() > v.y.abs() { Vec2::new(v.x, 0.0) } else { Vec2::new(0.0, v.y) };
            if straight { along } else { v }
        };
        match self.table.held {
            Held::Nothing | Held::Pen | Held::Tape => {}
            Held::Table => {
                self.table.view = Some((sheet.mid + Vec2::new(-moved.x, moved.y) / sheet.zoom, sheet.zoom));
            }
            Held::Piece { id, from, start } => {
                self.settle_view(sheet);
                self.change(|d| _ = d.piece_mut(id).map(|p| p.at = from + level(at - start)));
            }
            Held::Points { id, line, was, start } => {
                self.settle_view(sheet);
                let Some(p) = d.piece(id) else { return };
                let mut by = level(at - start);
                let [(a, from), (b, other)] = was;
                if a == b {
                    let to = if free { from + by } else { snapped(p, line, a, from + by, NEAR * 0.7 / sheet.zoom) };
                    return self.change(|d| d.move_point(id, line, a, to));
                }
                // An edge across the middle of an even piece has nowhere to go but up and down.
                if p.even && from.distance(Vec2::new(-other.x, other.y)) < 0.2 {
                    by.x = 0.0;
                }
                self.change(|d| {
                    d.move_point(id, line, a, from + by);
                    d.move_point(id, line, b, other + by);
                });
            }
            Held::Handle { id, line, n, after } => {
                let Some(p) = d.piece(id) else { return };
                let to = level(at - p.at - p.list(line)[n].at);
                self.change(|d| d.move_handle(id, line, n, after, to, free));
            }
            Held::Print { id, n, from, start } => {
                let mut to = from + level(at - start);
                if to.x.abs() < 0.5 && !free {
                    to.x = 0.0; // the centre line is where most prints belong
                }
                self.change(|d| _ = d.piece_mut(id).map(|p| p.prints[n].top = to));
            }
            Held::PrintSize { id, n } => self.change(|d| {
                let Some(p) = d.piece_mut(id) else { return };
                let (q, b) = (at - p.at, &mut p.prints[n]);
                let size = Vec2::new((q.x - b.top.x).abs() * 2.0, b.top.y - q.y);
                b.size = size.clamp(Vec2::splat(2.0), Vec2::splat(120.0));
            }),
        }
    }

    /// Fitted to its content, the table would move along with what is dragged on it.
    fn settle_view(&mut self, sheet: Sheet) {
        self.table.view = Some((sheet.mid, sheet.zoom));
    }

    // --- Drawing -------------------------------------------------------------------------------

    fn draw_table(&mut self, ui: &Ui, r: &Response, sheet: Sheet) {
        let Some(d) = self.design().cloned() else { return };
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let first = self.table.pen.first().map(|p| p.at);
        let closes = |p: Pos2| first.is_some_and(|f| sheet.at(f).distance(p) < NEAR * 1.3);
        let pressed = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        if let Some(p) = r.interact_pointer_pos().filter(|_| pressed) {
            self.settle_view(sheet);
            if closes(p) && self.table.pen.len() > 2 {
                return self.finish_line(true);
            }
            let at = sheet.back(p);
            if self.table.pen.is_empty() {
                self.table.on_piece = d.pieces.iter().rev().find(|p| inside(&p.outline(), at - p.at)).map(|p| p.id);
            }
            let last = self.table.pen.last().map(|q| q.at);
            let at = match last.filter(|_| ui.input(|i| i.modifiers.shift)) {
                Some(l) if (at - l).x.abs() > (at - l).y.abs() => Vec2::new(at.x, l.y),
                Some(l) => Vec2::new(l.x, at.y),
                None => at,
            };
            self.table.pen.push(Point::new(at));
            self.table.held = Held::Pen;
        }
        if r.dragged()
            && self.table.held == Held::Pen
            && let (Some(p), Some(last)) = (r.interact_pointer_pos(), self.table.pen.last_mut())
        {
            let pull = sheet.back(p) - last.at;
            (last.after, last.before) =
                if pull.length() * sheet.zoom > 4.0 { (pull, -pull) } else { (Vec2::ZERO, Vec2::ZERO) };
        }
        if !r.is_pointer_button_down_on() {
            self.table.held = Held::Nothing;
        }
    }

    /// What was drawn becomes a piece, or a line on one.
    fn finish_line(&mut self, closed: bool) {
        let points = std::mem::take(&mut self.table.pen);
        let on = self.table.on_piece.take();
        if points.len() < if closed { 3 } else { 2 } {
            return;
        }
        match on {
            Some(id) => self.change(|d| {
                d.alter(id, |p| {
                    let points = points.into_iter().map(|q| Point { at: q.at - p.at, ..q }).collect();
                    p.lines.push(Line { points, closed, hole: false });
                });
            }),
            None if closed => self.add_piece(points),
            None => {}
        }
        let pick = on.map_or(self.table.pick, Pick::Piece);
        self.take_tool(Tool::Edit);
        self.table.pick = pick;
    }

    /// A new piece, drawn where it is to lie on the table.
    pub fn add_piece(&mut self, mut points: Vec<Point>) {
        let (lo, hi) = points.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), q| (a.min(q.at), b.max(q.at)));
        let mid = (lo + hi) / 2.0;
        points.iter_mut().for_each(|q| q.at -= mid);
        let mut new = 0;
        self.change(|d| {
            new = d.free_id();
            let name = d.free_name("piece", new);
            d.pieces.push(Piece { at: mid, ..Piece::new(new, &name, points) });
        });
        self.take_tool(Tool::Edit);
        self.table.pick = Pick::Piece(new);
    }

    // --- Sewing --------------------------------------------------------------------------------

    fn sew_table(&mut self, r: &Response, sheet: Sheet) {
        let Some(d) = self.design().cloned() else { return };
        if r.dragged() {
            self.drag_table_only(r, sheet);
        }
        let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) else { return };
        let hit = any_edge(&d, sheet.back(p), NEAR * 1.6 / sheet.zoom);
        self.sew_press(&d, hit, r.ctx.input(|i| i.modifiers));
    }

    /// An edge was pressed, here or on the body. With the command key held more of that side follow.
    fn sew_press(&mut self, d: &Design, hit: Option<Place>, keys: Modifiers) {
        let t = &mut self.table;
        t.pick = Pick::None;
        let known = |h: &Place| t.rows.iter().flatten().any(|r| (r.0, r.1) == (h.0, h.1));
        let Some(here) = hit.filter(|h| !known(h)) else {
            (t.rows, t.side) = Default::default();
            return;
        };
        if t.rows[0].is_empty()
            && let Some(n) = d.seams_at(here.0, here.1, here.2).next()
        {
            t.pick = Pick::Seam(n);
            return;
        }
        t.rows[t.side].push(here);
        t.side += usize::from(!keys.command);
        if t.side < 2 {
            return;
        }
        t.side = 0;
        let [a, b] = std::mem::take(&mut t.rows);
        let n = d.seams.len();
        self.change(|d| match (&a[..], &b[..]) {
            ([a], [b]) => sew_both(d, *a, *b, keys.shift),
            _ => sew_rows(d, &a, &b),
        });
        if self.design().is_some_and(|d| d.seams.len() > n) {
            self.table.pick = Pick::Seam(n);
        }
    }

    // --- Buttons and the tape ------------------------------------------------------------------

    fn button_table(&mut self, r: &Response, sheet: Sheet) {
        let Some(d) = self.design().cloned() else { return };
        if r.dragged() {
            self.drag_table_only(r, sheet);
        }
        let Some(at) = r.interact_pointer_pos().filter(|_| r.clicked()).map(|p| sheet.back(p)) else { return };
        let near = NEAR * 1.6 / sheet.zoom;
        let lies = |(id, q): (u32, Vec2)| d.piece(id).is_some_and(|p| (p.at + q).distance(at) < near);
        let there = d.tacks.iter().position(|t| lies(t.a) || lies(t.b));
        let on = d.pieces.iter().rev().find(|p| inside(&p.outline(), at - p.at)).map(|p| (p.id, at - p.at));
        self.table.pick = match (self.table.place.take(), there, on) {
            (None, Some(n), _) => Pick::Tack(n),
            (None, None, on) => {
                self.table.place = on;
                Pick::None
            }
            (Some(a), _, Some(b)) => {
                // The next one is like the last.
                let button = d.tacks.last().map_or(Some(BUTTON), |t| t.button);
                self.change(|d| d.tacks.push(Tack { a, b, button, open: false }));
                Pick::Tack(d.tacks.len())
            }
            (Some(_), _, None) => Pick::None,
        };
    }

    fn measure_table(&mut self, ui: &Ui, r: &Response, sheet: Sheet) {
        let Some(d) = self.design().cloned() else { return };
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let hold = |at: Vec2| {
            let all = d.pieces.iter().flat_map(|p| lists(p).flat_map(|l| p.list(l)).map(|q| p.at + q.at));
            let near = all.min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
            near.filter(|q| q.distance(at) < NEAR / sheet.zoom).unwrap_or(at)
        };
        let press = ui.input(|i| i.pointer.press_origin()).filter(|_| r.drag_started());
        if let Some(p) = press {
            let table = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down());
            self.table.held = if table { Held::Table } else { Held::Tape };
            if !table {
                self.table.ruler = Some([hold(sheet.back(p)); 2]);
            }
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            match (self.table.held, &mut self.table.ruler) {
                (Held::Tape, Some(t)) => t[1] = hold(sheet.back(p)),
                _ => self.drag_table_only(r, sheet),
            }
        }
        if r.drag_stopped() {
            self.table.held = Held::Nothing;
        }
        if r.clicked() {
            self.table.ruler = None;
        }
    }

    fn drag_table_only(&mut self, r: &Response, sheet: Sheet) {
        let moved = r.drag_delta();
        self.table.view = Some((sheet.mid + Vec2::new(-moved.x, moved.y) / sheet.zoom, sheet.zoom));
    }

    /// The next edge that is pressed is sewn to this one.
    pub fn start_seam(&mut self, at: Place) {
        (self.table.rows, self.table.side) = ([vec![at], vec![]], 1);
    }

    /// Take away whatever is chosen.
    pub fn remove_picked(&mut self) {
        let pick = self.table.pick;
        self.table.pick = match pick {
            Pick::None => return,
            Pick::Piece(_) | Pick::Seam(_) | Pick::Tack(_) => Pick::None,
            Pick::Edge(id, _) | Pick::Point(id, ..) | Pick::Print(id, _) => Pick::Piece(id),
        };
        let last = self.design().is_some_and(|d| d.pieces.len() == 1);
        self.change(|d| match pick {
            Pick::None => {}
            Pick::Piece(id) if !last => d.remove_piece(id),
            Pick::Piece(_) => {}
            Pick::Seam(n) => _ = d.seams.remove(n),
            Pick::Tack(n) => _ = d.tacks.remove(n),
            Pick::Point(id, l, n) => d.remove_point(id, l, n),
            Pick::Print(id, n) => _ = d.piece_mut(id).map(|p| p.prints.remove(n)),
            // Of the outline an edge cannot go; a line on the piece can.
            Pick::Edge(id, e) => {
                if let Some(l) = d.piece(id).and_then(|p| p.ends(e)).and_then(|e| e.0) {
                    d.remove_line(id, l);
                }
            }
        });
    }

    pub fn table_keys(&mut self, ui: &Ui) {
        let hit = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        let none = Modifiers::NONE;
        if hit(none, Key::Escape) {
            let t = &self.table;
            let idle = t.pen.is_empty() && t.rows[0].is_empty() && t.place.is_none() && t.ruler.is_none();
            let tool = if idle { Tool::Edit } else { t.tool };
            self.take_tool(tool);
            self.table.pick = Pick::None;
        } else if hit(none, Key::Enter) && self.table.on_piece.is_some() {
            self.finish_line(false);
        } else if (hit(none, Key::Delete) || hit(none, Key::Backspace)) && self.table.pen.pop().is_none() {
            self.remove_picked();
        }
        for (k, x, y) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, 1.0),
            (Key::ArrowDown, 0.0, -1.0),
        ] {
            for (m, step) in [(none, 0.1), (Modifiers::SHIFT, 1.0)] {
                if hit(m, k) {
                    self.nudge(Vec2::new(x, y) * step);
                }
            }
        }
    }

    fn nudge(&mut self, by: Vec2) {
        let pick = self.table.pick;
        self.change(|d| match pick {
            Pick::Piece(id) => _ = d.piece_mut(id).map(|p| p.at += by),
            Pick::Print(id, n) => _ = d.piece_mut(id).map(|p| p.prints[n].top += by),
            Pick::Point(id, l, n) => {
                let Some(at) = d.piece(id).map(|p| p.list(l)[n].at) else { return };
                d.move_point(id, l, n, at + by);
            }
            Pick::Edge(id, e) => {
                let Some(p) = d.piece(id) else { return };
                let Some((l, a, b)) = p.ends(e) else { return };
                let (from, to) = (p.list(l)[a].at, p.list(l)[b].at);
                d.move_point(id, l, a, from + by);
                d.move_point(id, l, b, to + by);
            }
            Pick::Tack(n) => {
                let t = &mut d.tacks[n];
                (t.a.1, t.b.1) = (t.a.1 + by, t.b.1 + by);
            }
            Pick::None | Pick::Seam(_) => {}
        });
    }

    // --- The picture of it ---------------------------------------------------------------------

    fn paint_table(&self, ui: &Ui, r: &Response, sheet: Sheet) {
        let Some(d) = self.design() else { return };
        let look = self.look.on_tag();
        ui.painter().rect_filled(sheet.rect, 8.0, look.paper);
        let p = ui.painter().with_clip_rect(sheet.rect.shrink(1.0));
        if let Some((picture, mid, wide)) = &self.table.under {
            let size = picture.resolution_vec2();
            let half = Vec2::new(*wide, -wide * size.y / size.x) / 2.0;
            let on = Rect::from_two_pos(sheet.at(*mid - half), sheet.at(*mid + half));
            p.image(picture.id(), on, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        self.grid_lines(&p, &look, sheet);
        for piece in &d.pieces {
            self.paint_piece(&p, &look, d, piece, sheet);
        }
        self.paint_sewn(&p, d, sheet);
        let unit = self.settings.length();
        let tag = |at: Pos2, text: String| {
            let g = p.layout_no_wrap(text, strong(13.0), look.tag);
            let box_ = Rect::from_center_size(at, g.size() + vec2(10.0, 5.0));
            p.rect_filled(box_, 4.0, look.ink);
            p.galley(box_.min + vec2(5.0, 2.5), g, look.tag);
        };
        // The chosen edge says how long it is. So do both sides of a point.
        if let Some(piece) = self.table.pick.piece().and_then(|id| d.piece(id)) {
            let edges: Vec<usize> = match self.table.pick {
                Pick::Edge(_, e) => vec![e],
                Pick::Point(_, l, n) => (0..piece.edges())
                    .filter(|e| piece.ends(*e).is_some_and(|x| x.0 == l && (x.1 == n || x.2 == n)))
                    .collect(),
                _ => vec![],
            };
            for e in edges {
                let line = piece.line(e);
                let mid = slice(&line, 0.0, 0.5).last().copied().unwrap_or_default();
                let away = (mid - middle(piece)).normalize_or(Vec2::Y);
                let off = vec2(away.x, -away.y) * 20.0;
                tag(sheet.at(piece.at + mid) + off, unit.text(piece.length(e)));
            }
        }
        if self.table.tool == Tool::Sew {
            self.paint_seams(&p, &look, d, r, sheet, tag);
        }
        if let Some([a, b]) = self.table.ruler.filter(|_| self.table.tool == Tool::Measure) {
            let ends = [sheet.at(a), sheet.at(b)];
            p.line_segment(ends, Stroke::new(2.0, rgb(ACCENT)));
            ends.iter().for_each(|e| _ = p.circle_filled(*e, 4.0, rgb(ACCENT)));
            let by = (b - a).abs();
            let more = if by.min_element() > 0.05 {
                format!(" ({} × {})", unit.number(by.x), unit.number(by.y))
            } else {
                String::new()
            };
            tag(ends[0].lerp(ends[1], 0.5) - vec2(0.0, 16.0), unit.text(a.distance(b)) + &more);
        }
        if !self.table.pen.is_empty() {
            let stroke = Stroke::new(2.0, rgb(ACCENT));
            let pen = &self.table.pen;
            for w in pen.windows(2) {
                p.add(bezier(
                    sheet,
                    Vec2::ZERO,
                    [w[0].at, w[0].at + w[0].after, w[1].at + w[1].before, w[1].at],
                    stroke,
                ));
            }
            let last = pen[pen.len() - 1];
            if let Some(to) = r.hover_pos().filter(|_| self.table.held != Held::Pen) {
                let to = sheet.back(to);
                let thin = Stroke::new(1.0, rgb(ACCENT));
                p.add(bezier(sheet, Vec2::ZERO, [last.at, last.at + last.after, to, to], thin));
            }
            for (n, q) in pen.iter().enumerate() {
                p.circle(sheet.at(q.at), if n == 0 { 5.5 } else { 3.5 }, look.tag, stroke);
            }
            if last.after != Vec2::ZERO {
                let ends = [sheet.at(last.at + last.before), sheet.at(last.at + last.after)];
                p.line_segment(ends, Stroke::new(1.0, rgb(ACCENT)));
                ends.iter().for_each(|e| _ = p.circle_filled(*e, 3.0, rgb(ACCENT)));
            }
        }
    }

    /// Ten centimetres a square, and one when there is room for it.
    fn grid_lines(&self, p: &egui::Painter, look: &Look, sheet: Sheet) {
        for (step, tone) in [(1.0, 0.3), (10.0, 0.75)] {
            if step * sheet.zoom < 9.0 {
                continue;
            }
            let stroke = Stroke::new(1.0, look.line.gamma_multiply(tone));
            let (a, b) = (sheet.back(sheet.rect.min) / step, sheet.back(sheet.rect.max) / step);
            for x in a.x.ceil() as i32..=b.x.floor() as i32 {
                p.vline(sheet.at(Vec2::new(x as f32 * step, 0.0)).x, sheet.rect.y_range(), stroke);
            }
            for y in b.y.ceil() as i32..=a.y.floor() as i32 {
                p.hline(sheet.rect.x_range(), sheet.at(Vec2::new(0.0, y as f32 * step)).y, stroke);
            }
        }
    }

    fn paint_piece(&self, p: &egui::Painter, look: &Look, d: &Design, piece: &Piece, sheet: Sheet) {
        let on = |v: Vec2| sheet.at(piece.at + v);
        let mine = self.table.pick.piece() == Some(piece.id);
        let cloth = d.fabrics[piece.fabric].rgb.unwrap_or(self.item().color.rgb);
        let pen = over(cloth);
        let outline: Vec<Pos2> = piece.outline().into_iter().map(on).collect();
        let closed = |l: &Line| Piece { points: l.points.clone(), lines: vec![], ..piece.clone() }.outline();
        let holes = piece.lines.iter().filter(|l| l.hole && l.closed);
        let holes: Vec<Vec<Pos2>> = holes.map(|l| closed(l).into_iter().map(on).collect()).collect();
        if piece.margin > 0.0 {
            let cut = piece.cut_line().into_iter().map(on).collect();
            p.add(Shape::closed_line(cut, Stroke::new(1.0, look.soft.gamma_multiply(0.6))));
        }
        if self.table.every_size {
            for n in (0..d.sizes.len()).filter(|n| *n != d.base) {
                if let Some(q) = d.sized(n).piece(piece.id) {
                    let line = q.outline().into_iter().map(on).collect();
                    p.add(Shape::closed_line(line, Stroke::new(1.0, look.soft)));
                }
            }
        }
        // What is left out only shows where it would be.
        let tone = if piece.off { rgb(cloth).gamma_multiply(0.25) } else { rgb(cloth) };
        let pen = if piece.off { look.soft } else { pen };
        // Of a picture to draw after nothing may be hidden.
        let tone = if self.table.under.is_some() { tone.gamma_multiply(0.45) } else { tone };
        p.add(fill(&std::iter::once(outline.clone()).chain(holes).collect::<Vec<_>>(), tone));
        self.paint_prints(p, piece, sheet, pen);
        let stroke = if mine { Stroke::new(2.0, rgb(ACCENT)) } else { Stroke::new(1.3, look.ink) };
        p.add(Shape::closed_line(outline, stroke));
        for e in piece.points.len()..piece.edges() {
            let folded = piece.ends(e).is_some_and(|(l, i, _)| piece.list(l)[i].fold != 0.0);
            if let Some(b) = piece.bezier(e).filter(|_| !folded) {
                p.add(bezier(sheet, piece.at, b, Stroke::new(1.2, pen)));
            }
        }
        // What is elastic looks gathered.
        for e in (0..piece.edges()).filter(|e| piece.ends(*e).is_some_and(|(l, i, _)| piece.list(l)[i].elastic < 0.999))
        {
            let line: Vec<Pos2> = piece.line(e).into_iter().map(on).collect();
            p.add(Shape::dashed_line(&line, Stroke::new(4.0, rgb(ACCENT).gamma_multiply(0.55)), 3.0, 4.0));
        }
        let (lo, hi) = piece.bounds();
        let state = match (piece.off, self.table.frozen.contains(&piece.id)) {
            (true, _) => " (left out)",
            (_, true) => " (held)",
            _ => "",
        };
        let title = format!("{}{state}", piece.name);
        let mut name = p.layout_no_wrap(title.clone(), FontId::proportional(13.0), pen);
        let room = (hi - lo) * sheet.zoom;
        let mut at = on(middle(piece));
        if name.size().x > room.x * 0.95 || name.size().y > room.y || piece.prints.len() == 1 && room.y < 120.0 {
            // Beside it on the table, away from the other pieces.
            name = p.layout_no_wrap(title, FontId::proportional(13.0), look.soft);
            let off = 12.0 + piece.margin * sheet.zoom;
            let high = piece.at.y > d.pieces.iter().map(|q| q.at.y).sum::<f32>() / d.pieces.len() as f32;
            at.y = if high { on(hi).y - off } else { on(lo).y + off };
        } else if let Some(end) = piece.prints.iter().map(|q| q.top.y - q.size.y).reduce(f32::min) {
            at.y = (on(Vec2::new(0.0, end)).y + 14.0).min(on(lo).y - 14.0); // the print has the middle
        }
        p.galley(at - name.size() / 2.0, name, pen);
        if !mine || self.table.tool != Tool::Edit {
            return;
        }
        let way = Vec2::from_angle((90.0 - piece.grain).to_radians()) * (hi - lo).min_element().min(20.0) * 0.25;
        let from = Vec2::new(lo.x + (hi.x - lo.x) * 0.2, (lo.y + hi.y) / 2.0);
        let way = on(from + way) - on(from - way);
        p.arrow(on(from) - way / 2.0, way, Stroke::new(1.2, pen));
        if let Pick::Edge(_, e) = self.table.pick
            && let Some(b) = piece.bezier(e)
        {
            p.add(bezier(sheet, piece.at, b, Stroke::new(4.0, rgb(ACCENT))));
            let at = slice(&piece.line(e), 0.0, self.table.along).last().copied().unwrap_or(b[0]);
            p.circle(on(at), 6.0, Color32::WHITE, Stroke::new(2.5, rgb(ACCENT)));
        }
        for l in lists(piece) {
            for (n, q) in piece.list(l).iter().enumerate() {
                let chosen = self.table.pick == Pick::Point(piece.id, l, n);
                let (fill, side) = if chosen { (rgb(ACCENT), 10.0) } else { (Color32::WHITE, 7.0) };
                let spot = Rect::from_center_size(on(q.at), vec2(side, side));
                let round = if q.before == Vec2::ZERO && q.after == Vec2::ZERO { 0.0 } else { side / 2.0 };
                p.rect(spot, round, fill, Stroke::new(1.5, rgb(ACCENT)), egui::StrokeKind::Inside);
            }
        }
        for h in handles(piece, self.table.pick) {
            let (a, b) = (on(piece.list(h.0)[h.1].at), on(tip(piece, h)));
            p.line_segment([a, b], Stroke::new(1.0, rgb(ACCENT)));
            p.circle_filled(b, 4.0, rgb(ACCENT));
        }
    }

    /// Where it takes print, with the artwork that is there.
    fn paint_prints(&self, p: &egui::Painter, piece: &Piece, sheet: Sheet, pen: Color32) {
        let item = self.item();
        let mine = self.table.pick.piece() == Some(piece.id);
        let on = |v: Vec2| sheet.at(piece.at + v);
        for a in item.product().areas.iter().filter(|a| a.panel == piece.name) {
            // shortcut: artwork printed all over is left out here; clip it to the piece when people ask to see it.
            for l in item.layers.iter().filter(|l| !l.hidden && l.area == a.name && !item.all_over(l)) {
                let Some(thumb) = self.art.get(&l.file).and_then(|s| s.thumb.as_ref()) else { continue };
                let (c, half, angle) = l.outline([0.0, 0.0, 1.0, 1.0], a.top);
                let mut m = egui::Mesh::with_texture(thumb.id());
                for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let at = c + Vec2::from_angle(angle).rotate(half * Vec2::new(x * 2.0 - 1.0, 1.0 - y * 2.0));
                    let v = egui::epaint::Vertex { pos: on(at), uv: pos2(x, y), color: Color32::WHITE };
                    m.vertices.push(v);
                }
                m.indices = vec![0, 1, 2, 0, 2, 3];
                p.add(Shape::mesh(m));
            }
        }
        for (n, b) in piece.prints.iter().enumerate() {
            let chosen = self.table.pick == Pick::Print(piece.id, n);
            let half = Vec2::new(b.size.x / 2.0, 0.0);
            let r = Rect::from_min_max(on(b.top - half), on(b.top + half - Vec2::new(0.0, b.size.y)));
            let stroke = Stroke::new(
                if chosen { 2.0 } else { 1.0 },
                if chosen { rgb(ACCENT) } else { pen.gamma_multiply(0.45) },
            );
            let line = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(Shape::dashed_line(&line, stroke, 5.0, 4.0));
            let name = p.layout_no_wrap(b.name.clone(), FontId::proportional(11.5), stroke.color);
            if mine && name.size().x + 8.0 < r.width() {
                p.galley(r.min + vec2(5.0, 3.0), name, stroke.color);
            }
            if chosen {
                for c in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
                    let c = Rect::from_center_size(c, vec2(9.0, 9.0));
                    p.rect(c, 0.0, Color32::WHITE, Stroke::new(1.5, rgb(ACCENT)), egui::StrokeKind::Inside);
                }
            }
        }
    }

    /// Folds, tape, thread, binding, zips and buttons.
    fn paint_sewn(&self, p: &egui::Painter, d: &Design, sheet: Sheet) {
        let thread = |cloth: [u8; 3]| d.thread.map_or(over(cloth), rgb);
        let sewn = |piece: &Piece, line: &[Vec2], stitch: Stitch, trim: Option<Trim>, zip: bool| {
            let on = |l: Vec<Vec2>| -> Vec<Pos2> { l.into_iter().map(|q| sheet.at(piece.at + q)).collect() };
            if let Some(t) = trim {
                let wide = (t.width * sheet.zoom).clamp(2.0, 14.0);
                p.add(Shape::line(on(line.to_vec()), Stroke::new(wide, rgb(t.rgb))));
            }
            if zip {
                p.add(Shape::dashed_line(&on(line.to_vec()), Stroke::new(5.0, Color32::from_gray(120)), 1.5, 1.5));
            }
            let rows: &[f32] = match stitch {
                Stitch::None => &[],
                Stitch::Single | Stitch::Zigzag => &[0.5],
                Stitch::Double => &[0.3, 0.9],
            };
            let cloth = d.fabrics[piece.fabric].rgb.unwrap_or(self.item().color.rgb);
            for by in rows {
                let stroke = Stroke::new(if stitch == Stitch::Zigzag { 2.5 } else { 1.2 }, thread(cloth));
                p.add(Shape::dashed_line(&on(beside(line, by.max(3.0 / sheet.zoom))), stroke, 4.0, 2.5));
            }
        };
        for piece in d.pieces.iter().filter(|p| !p.off) {
            for e in 0..piece.edges() {
                let Some((l, i, _)) = piece.ends(e) else { continue };
                let q = &piece.list(l)[i];
                let line = piece.line(e);
                sewn(piece, &line, q.stitch, q.trim, false);
                let on: Vec<Pos2> = line.iter().map(|v| sheet.at(piece.at + *v)).collect();
                if q.tape {
                    p.add(Shape::line(on.clone(), Stroke::new(4.0, Color32::from_gray(200).gamma_multiply(0.8))));
                }
                if q.fold != 0.0 {
                    // Long dashes, as on a paper pattern. How far it is folded is on its tag.
                    let cloth = d.fabrics[piece.fabric].rgb.unwrap_or(self.item().color.rgb);
                    p.add(Shape::dashed_line(&on, Stroke::new(2.0, over(cloth)), 10.0, 5.0));
                }
            }
        }
        for s in &d.seams {
            for r in [&s.a, &s.b] {
                if let Some(piece) = d.piece(r.piece) {
                    let line = slice(&piece.line(r.edge), r.from.min(r.to), r.from.max(r.to));
                    sewn(piece, &line, s.stitch, s.trim, s.zip.is_some());
                }
            }
        }
        let place = |(id, q): (u32, Vec2)| d.piece(id).map(|p| sheet.at(p.at + q));
        for (n, t) in d.tacks.iter().enumerate() {
            let (Some(a), Some(b)) = (place(t.a), place(t.b)) else { continue };
            let chosen = self.table.pick == Pick::Tack(n);
            let stroke = Stroke::new(if chosen { 2.5 } else { 1.2 }, if chosen { rgb(ACCENT) } else { Color32::WHITE });
            if a.distance(b) > 3.0 {
                p.extend(Shape::dashed_line(&[a, b], Stroke::new(1.2, rgb(ACCENT)), 4.0, 4.0));
            }
            let (size, tone) = t.button.map_or((0.8, thread([255; 3])), |b| (b.size, rgb(b.rgb)));
            p.circle_filled(b, 3.0, tone);
            p.circle(a, (size / 2.0 * sheet.zoom).max(4.0), tone, stroke);
        }
        if let Some(at) = self.table.place.and_then(place) {
            p.circle(at, 6.0, Color32::WHITE, Stroke::new(2.5, rgb(ACCENT)));
        }
    }

    fn paint_seams(
        &self,
        p: &egui::Painter,
        look: &Look,
        d: &Design,
        r: &Response,
        sheet: Sheet,
        tag: impl Fn(Pos2, String),
    ) {
        let unit = self.settings.length();
        let run = |r: &Run| -> Vec<Pos2> {
            let Some(piece) = d.piece(r.piece) else { return vec![] };
            let mut l = slice(&piece.line(r.edge), r.from.min(r.to), r.from.max(r.to));
            if r.to < r.from {
                l.reverse();
            }
            l.into_iter().map(|q| sheet.at(piece.at + q)).collect()
        };
        let half = |l: &[Pos2]| l.get(l.len() / 2).copied().unwrap_or_default();
        let here = r.hover_pos().and_then(|p| any_edge(d, sheet.back(p), NEAR * 1.6 / sheet.zoom));
        let rows = &self.table.rows;
        let over = here.and_then(|(q, e, t)| d.seams_at(q, e, t).next()).filter(|_| rows[0].is_empty());
        for (n, s) in d.seams.iter().enumerate() {
            let chosen = self.table.pick == Pick::Seam(n) || over == Some(n);
            let (a, b) = (run(&s.a), run(&s.b));
            let c = seam_color(n);
            for l in [&a, &b] {
                p.add(Shape::line(l.clone(), Stroke::new(if chosen { 6.0 } else { 3.5 }, c)));
                p.circle_filled(l[0], if chosen { 6.0 } else { 4.0 }, c); // these two ends come together
            }
            if chosen {
                p.line_segment([a[0], b[0]], Stroke::new(1.5, c));
                p.line_segment([a[a.len() - 1], b[b.len() - 1]], Stroke::new(1.5, c));
                for (l, r) in [(&a, &s.a), (&b, &s.b)] {
                    tag(half(l) + vec2(0.0, -16.0), unit.text(d.run_length(r)));
                }
            }
        }
        let show = |(q, e, t): Place, thick: f32| {
            let mut free = d.free_run(q, e, t);
            if t > (free.from + free.to) / 2.0 {
                free = free.turned();
            }
            let l = run(&free);
            p.add(Shape::line(l.clone(), Stroke::new(thick, rgb(ACCENT))));
            p.circle_filled(l[0], thick, rgb(ACCENT));
            tag(half(&l) + vec2(0.0, -16.0), unit.text(d.run_length(&free)));
            l[0]
        };
        let [start, _] = [&rows[0], &rows[1]].map(|r| r.iter().map(|t| show(*t, 5.0)).collect::<Vec<_>>());
        let start = start.first().copied().filter(|_| self.table.side == 1);
        let end = here.filter(|h| over.is_none() && rows.iter().flatten().all(|t| (t.0, t.1) != (h.0, h.1)));
        let end = end.map(|h| show(h, 4.0)).or(r.hover_pos());
        if let (Some(a), Some(b)) = (start, end) {
            p.line_segment([a, b], Stroke::new(1.5, look.ink));
        }
    }

    // --- On the body ---------------------------------------------------------------------------

    fn dressed(&mut self, ui: &mut Ui, full: Rect, at: Rect) {
        let r = ui.interact(full, ui.scope_id().with("body"), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(Role::Canvas, true, format!("{} on the body", self.product().name)));
        self.moving(ui);
        let item = self.item().clone();
        let mut s = self.scene(&item, &item.color, self.camera);
        let (a, b) = (within(full, at.min), within(full, at.max));
        s.window = [a.x, a.y, b.x, b.y];
        s.backdrop = Some(self.project.backdrop);
        let look = self.table.look.clone().filter(|l| !l.mesh.panels.is_empty());
        s.live.clone_from(&look);
        if let Some(look) = &look {
            self.wear(ui, full, &r, &s, look);
        }
        s.camera = self.camera;
        self.paint(ui, full, s.clone());
        let Some(look) = look else {
            ui.painter().text(at.center(), Align2::CENTER_CENTER, "Sewing…", strong(16.0), self.look.ink);
            return;
        };
        if let Some(d) = self.design() {
            for n in &d.pins {
                let Some(piece) = d.piece(n.piece) else { continue };
                if let Some(q) = self.r.locate(&s, full.aspect_ratio(), &piece.name, n.at) {
                    let q = full.min + vec2(q.x, q.y) * full.size();
                    ui.painter().circle(q, 5.0, rgb(ACCENT), Stroke::new(1.5, Color32::WHITE));
                }
            }
        }
        // A seam in the making, and the tape.
        let edges = self.table.rows.iter().flatten().map(|t| (t.0, t.1));
        for (id, e) in edges {
            let Some(piece) = self.design().and_then(|d| d.piece(id)) else { continue };
            let spots = resample(&piece.line(e), 14).into_iter();
            for q in spots.filter_map(|q| self.r.locate(&s, full.aspect_ratio(), &piece.name, q)) {
                ui.painter().circle_filled(full.min + vec2(q.x, q.y) * full.size(), 3.0, rgb(ACCENT));
            }
        }
        if let Some(ends) = self.table.tape.filter(|_| self.table.hand == Hand::Tape) {
            let [a, b] = ends.map(|p| {
                let q = self.r.project(&s, full.aspect_ratio(), p - look.middle);
                full.min + vec2(q.x, q.y) * full.size()
            });
            ui.painter().line_segment([a, b], Stroke::new(2.0, rgb(ACCENT)));
            [a, b].iter().for_each(|e| _ = ui.painter().circle_filled(*e, 4.0, rgb(ACCENT)));
            let on = self.look.on_tag();
            let long = self.settings.length().text(ends[0].distance(ends[1]));
            let g = ui.painter().layout_no_wrap(long, strong(13.0), on.tag);
            let box_ = Rect::from_center_size(a.lerp(b, 0.5) - vec2(0.0, 16.0), g.size() + vec2(10.0, 5.0));
            ui.painter().rect_filled(box_, 4.0, on.ink);
            ui.painter().galley(box_.min + vec2(5.0, 2.5), g, on.tag);
        }
        self.fitting(ui, at, &look);
    }

    fn wear(&mut self, ui: &Ui, full: Rect, r: &Response, s: &Scene, look: &Worn) {
        let aspect = full.aspect_ratio();
        let hit = |app: &Self, p: Pos2| app.r.pick(s, aspect, within(full, p)).filter(|h| h.panel != SKIN);
        let piece =
            |app: &Self, h: &Hit| app.design().and_then(|d| d.pieces.iter().find(|p| p.name == h.panel)).map(|p| p.id);
        if let Some(p) = r.hover_pos().filter(|_| self.drag == Drag::None && self.table.pull.is_none()) {
            self.zoom(ui);
            let on = self.table.hand != Hand::Turn && hit(self, p).is_some();
            ui.ctx().set_cursor_icon(if on { CursorIcon::Crosshair } else { CursorIcon::Grab });
        }
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let other = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down() || i.modifiers.shift);
            (self.drag, self.goal) = (if other { Drag::Pan } else { Drag::Turn }, None);
            // The tape may lie on the body as well as on the cloth.
            let start = self.r.pick(s, aspect, within(full, p)).filter(|_| self.table.hand == Hand::Tape && !other);
            if let Some(h) = start {
                (self.drag, self.table.tape) = (Drag::None, Some([h.pos + look.middle; 2]));
                self.table.held = Held::Tape;
            }
            if let Some(h) = hit(self, p).filter(|_| self.table.hand == Hand::Pull && !other)
                && let Some(id) = piece(self, &h)
            {
                (self.drag, self.table.pull) = (Drag::None, Some((id, h.at, h.pos + look.middle)));
            }
        }
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            match self.table.pull {
                Some((piece, at, from)) => {
                    let to = self.r.pull(s, aspect, from - look.middle, within(full, p));
                    self.table.tell(Order::Grab(Pull { piece, at, to }));
                }
                None if self.table.held == Held::Tape => {
                    if let (Some(h), Some(t)) = (self.r.pick(s, aspect, within(full, p)), &mut self.table.tape) {
                        t[1] = h.pos + look.middle;
                    }
                }
                None => self.dragging(ui, full, r, s, p),
            }
        }
        if r.drag_stopped() {
            (self.drag, self.table.held) = (Drag::None, Held::Nothing);
            if self.table.pull.take().is_some() {
                self.table.tell(Order::Let);
            }
        }
        if r.double_clicked() {
            return self.face(self.area().name);
        }
        let Some(h) = r.interact_pointer_pos().filter(|_| r.clicked()).map(|p| hit(self, p)) else { return };
        let on = h.as_ref().and_then(|h| piece(self, h));
        match (self.table.hand, h, on) {
            (Hand::Pin, Some(h), Some(id)) => {
                let pin = Pin { piece: id, at: h.at, to: h.pos + look.middle };
                self.change(|d| {
                    let before = d.pins.len();
                    d.pins.retain(|n| n.piece != id || n.at.distance(h.at) > 3.0);
                    if d.pins.len() == before {
                        d.pins.push(pin);
                    }
                });
            }
            (Hand::Tape, ..) => self.table.tape = None,
            (_, h, on) if self.table.tool == Tool::Sew => {
                let Some(d) = self.design().cloned() else { return };
                let on = h.zip(on).and_then(|(h, id)| {
                    let (e, t) = edge_at(d.piece(id)?, h.at, 3.0)?;
                    Some((id, e, t))
                });
                self.sew_press(&d, on, ui.input(|i| i.modifiers));
            }
            _ if self.table.tool == Tool::Edit => self.table.pick = on.map_or(Pick::None, Pick::Piece),
            _ => {}
        }
    }

    /// What can be done to the garment as it hangs, and how it is doing.
    fn fitting(&mut self, ui: &mut Ui, at: Rect, worn: &Worn) {
        let look = self.look.on_tag();
        let top = Rect::from_min_max(at.min, pos2(at.max.x, at.min.y + 46.0));
        if let Some(why) = &worn.trouble {
            ui.painter().rect_filled(top, 8.0, look.paper);
            let top = top.shrink2(vec2(12.0, 5.0));
            ui.scope_builder(UiBuilder::new().max_rect(top), |ui| {
                ui.horizontal_top(|ui| {
                    mark(ui, &look, Level::Stop);
                    ui.add(egui::Label::new(egui::RichText::new(why).color(look.ink)).wrap());
                });
            });
        }
        let low = Rect::from_min_max(pos2(at.min.x, at.max.y - 6.0), pos2(at.max.x, at.max.y + FITTING));
        ui.painter().rect_filled(low, 8.0, look.paper);
        // The garment must not turn when something here is missed.
        ui.interact(low, ui.scope_id().with("fitting"), Sense::click_and_drag());
        let low = low.shrink2(vec2(10.0, 7.0));
        ui.scope_builder(UiBuilder::new().max_rect(low), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.horizontal(|ui| {
                let hands = [(Hand::Turn, "Turn"), (Hand::Pull, "Pull"), (Hand::Pin, "Pin"), (Hand::Tape, "Tape")];
                choose(ui, &look, &mut self.table.hand, &hands);
                let mut body = !self.table.alone;
                if tick(ui, &look, &mut body, "Body").changed() {
                    self.table.alone = !body;
                    self.table.tell(Order::Body(body));
                }
            });
            ui.horizontal(|ui| {
                let name = ui.label(small(&look, "Show")).id;
                let shown = Map::ALL.iter().find(|m| m.0 == self.table.map).map_or("", |m| m.1);
                let was = self.table.map;
                let list = egui::ComboBox::from_id_salt("map").selected_text(shown).width(96.0).show_ui(ui, |ui| {
                    for (m, text) in Map::ALL {
                        ui.selectable_value(&mut self.table.map, m, text);
                    }
                });
                list.response.labelled_by(name);
                if self.table.map != was {
                    self.table.tell(Order::Map(self.table.map));
                }
                let (a, b) = self.table.map.ends();
                if b.is_empty() {
                    return;
                }
                ui.label(small(&look, a));
                let (r, _) = ui.allocate_exact_size(vec2(54.0, 10.0), Sense::hover());
                let mut m = egui::Mesh::default();
                // The same five tones as in the shader.
                let tones = [[231, 236, 238], [173, 220, 205], [244, 206, 89], [231, 115, 56], [134, 25, 61]];
                for (i, c) in tones.iter().enumerate() {
                    let x = r.min.x + r.width() * i as f32 / 4.0;
                    m.colored_vertex(pos2(x, r.min.y), rgb(*c));
                    m.colored_vertex(pos2(x, r.max.y), rgb(*c));
                    if i > 0 {
                        let n = i as u32 * 2;
                        m.add_triangle(n - 2, n - 1, n);
                        m.add_triangle(n - 1, n, n + 1);
                    }
                }
                ui.painter().add(Shape::mesh(m));
                ui.label(small(&look, b));
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = 48.0;
                let person = self.design().is_some_and(|d| d.body.form == Form::Person);
                if person && tick(ui, &look, &mut self.table.walks, "Walk").changed() {
                    self.table.tell(Order::Walk(self.table.walks));
                }
                let name = ui.label(small(&look, "Wind")).id;
                let wind = Slider::new(&mut self.table.wind, 0.0..=12.0).show_value(false);
                if ui.add(wind).labelled_by(name).changed() {
                    // From the front, and a little from the side.
                    self.table.tell(Order::Wind(Vec3::new(0.35, 0.0, -0.94) * self.table.wind * 100.0));
                }
                let name = ui.label(small(&look, "Cut open")).id;
                let open = Slider::new(&mut self.table.open, 0.0..=1.0).show_value(false);
                if ui.add(open).labelled_by(name).changed() {
                    let (back, front) = (worn.frame.0.z + worn.middle.z, worn.frame.1.z + worn.middle.z);
                    let at = (self.table.open > 0.01).then_some(front + (back - front) * self.table.open);
                    self.table.tell(Order::Slice(at));
                }
            });
        });
    }
}

/// A seam, and the same one on the other side of the body.
fn sew_both(d: &mut Design, a: Place, b: Place, same: bool) {
    let (x, y) = (d.across(a), d.across(b));
    d.sew(a, b, same);
    if let (Some(x), Some(y)) = (x, y) {
        let free = |d: &Design, p: Place| d.seams_at(p.0, p.1, p.2).next().is_none();
        if free(d, x) && free(d, y) {
            d.sew(x, y, same);
        }
    }
}

/// The same with several edges in a row on either side. Each row begins at the end of its first edge that was pressed.
fn sew_rows(d: &mut Design, a: &[Place], b: &[Place]) {
    let row = |d: &Design, places: &[Place]| {
        let mut out: Vec<Run> = vec![];
        for (id, e, t) in places {
            let free = d.free_run(*id, *e, *t);
            let end = |r: &Run, t: f32| {
                let line = d.piece(r.piece).map_or(vec![], |p| p.line(r.edge));
                slice(&line, 0.0, t).last().copied().unwrap_or_default()
            };
            // On the same piece the next one goes on from there. On another it begins where it was pressed.
            let back = match out.last().filter(|l| l.piece == *id) {
                Some(l) => {
                    let from = end(l, l.to);
                    end(&free, free.to).distance(from) < end(&free, free.from).distance(from)
                }
                None => *t > (free.from + free.to) / 2.0,
            };
            out.push(if back { free.turned() } else { free });
        }
        out
    };
    let across = |r: &[Place]| r.iter().map(|p| d.across(*p)).collect::<Option<Vec<Place>>>();
    let other = across(a).zip(across(b));
    let (x, y) = (row(d, a), row(d, b));
    d.sew_many(&x, &y);
    if let Some((a, b)) = other
        && a.iter().chain(&b).all(|p| d.seams_at(p.0, p.1, p.2).next().is_none())
    {
        let (x, y) = (row(d, &a), row(d, &b));
        d.sew_many(&x, &y);
    }
}

/// A line moved to its left, which on an outline is inward.
fn beside(line: &[Vec2], by: f32) -> Vec<Vec2> {
    (0..line.len())
        .map(|i| {
            let way = line[(i + 1).min(line.len() - 1)] - line[i.saturating_sub(1)];
            line[i] + way.normalize_or_zero().perp() * by
        })
        .collect()
}

fn middle(p: &Piece) -> Vec2 {
    let (lo, hi) = p.bounds();
    (lo + hi) / 2.0
}

fn bezier(sheet: Sheet, at: Vec2, b: [Vec2; 4], stroke: Stroke) -> egui::epaint::CubicBezierShape {
    let points = b.map(|v| sheet.at(at + v));
    egui::epaint::CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke)
}

/// Level with a neighbour, or straight above one, when it nearly is.
fn snapped(p: &Piece, line: Option<usize>, n: usize, to: Vec2, near: f32) -> Vec2 {
    let list = p.list(line);
    let sides = [(n + list.len() - 1) % list.len(), (n + 1) % list.len()].map(|i| list[i].at);
    let mut to = to;
    for s in sides {
        if (s.x - to.x).abs() < near {
            to.x = s.x;
        }
        if (s.y - to.y).abs() < near {
            to.y = s.y;
        }
    }
    to
}

/// What "Add your own…" starts from.
pub enum Start {
    Block(&'static str),
    Blank,
    File(PathBuf),
}

impl Start {
    fn design(self) -> Result<(String, Design), String> {
        match self {
            Start::Block(name) => {
                let d = platen::sew::blocks::start(name).ok_or_else(|| format!("There is no pattern called {name}"))?;
                Ok((format!("My {}", name.to_lowercase().replace("t-shirt", "T-shirt")), d))
            }
            Start::Blank => Ok(("My garment".into(), Design::default())),
            Start::File(path) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                Ok((name, platen::dxf::open(&path)?))
            }
        }
    }
}

impl App {
    /// Cut a garment and add it to the project. Sewing it for the first time takes a few seconds.
    pub fn tailor(&mut self, start: Start) {
        self.bringing += 1;
        let project = self.dir.clone();
        let post = self.post.clone();
        std::thread::spawn(move || {
            let own = start.design().and_then(|(name, d)| own::tailor(&project, &name, d));
            post.send(Msg::Brought { own, project });
        });
    }
}
