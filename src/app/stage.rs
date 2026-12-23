//! The studio: the product on its paper, and everything you can do to it with the pointer.

use super::look::{self, ACCENT, rgb, strong};
use super::{App, Drag, Msg, Surface, View};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use egui::accesskit::Role;
use glam::Vec2;
use platen::project::{Item, Layer, WIDEST, decals};
use platen::render::{Camera, Guides, Hit, Renderer, Scene};

const FULL_UV: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };
/// Points around a corner that still count as the corner.
const CORNER: f32 = 13.0;

/// Where a point of the garment lies for the piece a layer is placed on, if the layer runs on to it.
fn on_anchor(item: &Item, l: &Layer, h: &Hit) -> Option<Vec2> {
    item.pieces(l).iter().find(|p| p.panel == h.panel).map(|p| p.back(h.at))
}

/// The frame around an all-over print. It may reach past the cloth, so it is drawn over the picture.
fn handles(p: &egui::Painter, frame: &[Pos2]) {
    if frame.len() == 4 {
        p.add(egui::Shape::closed_line(frame.to_vec(), egui::Stroke::new(1.0, rgb(ACCENT).gamma_multiply(0.6))));
        for c in frame {
            let r = Rect::from_center_size(*c, vec2(9.0, 9.0));
            p.rect(r, 0.0, Color32::WHITE, egui::Stroke::new(1.5, rgb(ACCENT)), egui::StrokeKind::Inside);
        }
    }
}

/// Pictures side by side, as large as there is room for, with a caption under each.
pub struct Rack {
    n: usize,
    across: usize,
    down: usize,
    /// How large each picture is.
    pub side: f32,
    cell: egui::Vec2,
    start: Pos2,
}

impl Rack {
    pub fn new(room: Rect, n: usize) -> Self {
        const CAPTION: f32 = 42.0;
        let room = room.expand2(vec2(10.0, 18.0));
        // As many across as makes the tiles largest.
        let tile = |across: usize| {
            let down = n.div_ceil(across);
            (room.width() / across as f32).min(room.height() / down as f32 - CAPTION)
        };
        let across = (1..=n).max_by(|a, b| tile(*a).total_cmp(&tile(*b))).unwrap_or(1);
        let side = tile(across).clamp(40.0, 460.0);
        let down = n.div_ceil(across);
        let cell = vec2((room.width() / across as f32).min(side * 1.15), side + CAPTION);
        Self { n, across, down, side, cell, start: room.center() - cell * vec2(across as f32, down as f32) / 2.0 }
    }

    fn rect(&self, i: usize) -> Rect {
        let (row, column) = (i / self.across, i % self.across);
        // The last row sits in the middle.
        let short = if row == self.down - 1 { (self.down * self.across - self.n) as f32 / 2.0 } else { 0.0 };
        Rect::from_min_size(self.start + self.cell * vec2(column as f32 + short, row as f32), self.cell)
    }

    pub fn press(&self, ui: &Ui, i: usize, name: &str) -> Response {
        let r = ui.interact(self.rect(i), ui.scope_id().with(("tile", i)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, name));
        r.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Where a point of the screen falls in the picture, 0..1.
pub fn within(full: Rect, p: Pos2) -> Vec2 {
    let q = (p - full.min) / full.size();
    Vec2::new(q.x, q.y)
}

impl App {
    pub fn stage(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        // The paper goes all the way to the window's edges; the product stands in what is free.
        let r = ui.interact(full, ui.scope_id().with("stage"), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(Role::Canvas, true, format!("{} preview", self.product().name)));
        self.moving(ui);
        match self.view {
            View::Colours | View::Sizes => self.grid(ui, full, room),
            View::Designer if self.shelf.open => {
                ui.painter().rect_filled(full, 0.0, self.look.paper);
                self.album(ui, room);
            }
            View::Designer => self.sketches(ui, full, room),
            _ => {
                let window = {
                    let (a, b) = (within(full, room.min), within(full, room.max));
                    [a.x, a.y, b.x, b.y]
                };
                let item = self.item().clone();
                let dye = item.color.clone();
                let mut s = self.scene(&item, &dye, self.camera);
                (s.window, s.unfold, s.focus) = (window, ease(self.unfold), self.area().panel);
                s.backdrop = Some(self.project.backdrop);
                self.pointer(ui, full, &r, &s, &item);
                // Handling the pointer may have moved something: draw it where it is now.
                let item = self.item();
                let place = |l: &Layer| {
                    let a = item.product().area(&l.area)?;
                    Some(l.outline(self.seen(l), a.top * item.scale()))
                };
                let chosen = self.selected.and_then(|i| item.layers.get(i));
                let dropping = ui.input(|i| !i.raw.hovered_files.is_empty());
                let over = chosen.filter(|l| !l.hidden && item.all_over(l)).cloned();
                if over.is_none()
                    && (self.setup || chosen.is_some() || r.hovered() && self.drag == Drag::None || dropping)
                {
                    let a = self.area();
                    s.guides = Some(Guides {
                        panel: a.panel,
                        area: item.rect(a),
                        inside: a.inside,
                        moving: matches!(self.drag, Drag::Move { .. }),
                        selected: chosen.filter(|l| !l.hidden).and_then(place),
                        accent: ACCENT,
                    });
                }
                s.camera = self.camera;
                // Layers may have moved since the scene was made; their pictures have not changed.
                let which = |l: &Layer| item.layers.iter().position(|o| std::ptr::eq(o, l));
                let look = |l: &Layer| self.looks.get(&(self.project.current, which(l)?, item.color.rgb)).copied();
                s.decals = decals(item, look);
                let frame = over.map(|l| self.corners(full, &s, &l).0);
                self.paint(ui, full, s);
                if let Some(frame) = frame {
                    handles(&ui.painter().with_clip_rect(full), &frame);
                }
                if self.rough() {
                    let (at, font) = (pos2(room.center().x, room.min.y + 6.0), FontId::proportional(14.0));
                    ui.painter().text(at, Align2::CENTER_TOP, "Sewing it finely…", font, self.look.soft);
                }
                if dropping {
                    let text = format!("Drop to print on the {}", self.area().name.to_lowercase());
                    ui.painter().text(
                        pos2(room.center().x, room.min.y + 6.0),
                        Align2::CENTER_TOP,
                        text,
                        strong(17.0),
                        self.look.ink,
                    );
                }
            }
        }
        self.dropped(ui, full, room);
    }

    /// Ease the turntable, and unfold or fold the garment.
    pub fn moving(&mut self, ui: &Ui) {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        if let Some(g) = self.goal {
            let k = 1.0 - (-dt * 11.0).exp();
            let c = &mut self.camera;
            c.yaw += (g.yaw - c.yaw) * k;
            c.pitch += (g.pitch - c.pitch) * k;
            c.zoom += (g.zoom - c.zoom) * k;
            c.pan += (g.pan - c.pan) * k;
            let off = (g.yaw - c.yaw).abs()
                + (g.pitch - c.pitch).abs()
                + (g.zoom - c.zoom).abs()
                + g.pan.distance(c.pan) * 0.05;
            if off < 0.002 {
                (self.camera, self.goal) = (g, None);
            }
            ui.ctx().request_repaint();
        }
        let to = if self.view == View::Flat { 1.0 } else { 0.0 };
        if self.unfold != to {
            let step = dt / 0.55;
            self.unfold = if to > self.unfold { (self.unfold + step).min(to) } else { (self.unfold - step).max(to) };
            ui.ctx().request_repaint();
        }
    }

    fn hit(&self, full: Rect, s: &Scene, p: Pos2) -> Option<Hit> {
        self.r.pick(s, full.aspect_ratio(), within(full, p))
    }

    fn on_screen(&self, full: Rect, s: &Scene, panel: &str, at: Vec2) -> Option<Pos2> {
        let q = self.r.locate(s, full.aspect_ratio(), panel, at)?;
        Some(full.min + vec2(q.x, q.y) * full.size())
    }

    /// The corners of a layer's drawn part and its middle, as far as they can be seen.
    fn corners(&self, full: Rect, s: &Scene, l: &Layer) -> (Vec<Pos2>, Option<Pos2>) {
        let item = self.item();
        let Some(a) = item.product().area(&l.area) else { return (vec![], None) };
        let top = a.top * item.scale();
        let pieces = item.pieces(l);
        // An all-over print may end in mid-air. There, go by how the middle of its piece lies.
        let base = top - Vec2::new(0.0, a.size(item.large).y / 2.0);
        let air = || {
            const R: f32 = 8.0;
            let see = |x, y| self.on_screen(full, s, a.panel, base + Vec2::new(x, y));
            let (x, y) = ((see(R, 0.0)? - see(-R, 0.0)?) / (2.0 * R), (see(0.0, R)? - see(0.0, -R)?) / (2.0 * R));
            Some((see(0.0, 0.0)?, x, y))
        };
        let air = if item.all_over(l) { air() } else { None };
        let see = |at: Vec2| {
            let cloth = pieces.iter().find_map(|p| {
                let there = p.onto(at);
                if p.prints(there) || !item.all_over(l) { self.on_screen(full, s, p.panel, there) } else { None }
            });
            let d = at - base;
            cloth.or_else(|| air.map(|(o, x, y)| o + x * d.x + y * d.y))
        };
        let (c, half, angle) = l.outline(self.seen(l), top);
        let turn = Vec2::from_angle(angle);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let corners = corners.iter().filter_map(|(x, y)| see(c + turn.rotate(half * Vec2::new(*x, *y)))).collect();
        (corners, see(c))
    }

    /// The topmost artwork under a point of the cloth.
    fn layer_at(&self, item: &Item, hit: &Hit) -> Option<usize> {
        item.layers.iter().enumerate().rev().find_map(|(n, l)| {
            let a = item.product().area(&l.area)?;
            let pieces = item.pieces(l);
            let p = pieces.iter().find(|p| p.panel == hit.panel && a.inside == hit.inside && !l.hidden)?;
            // Where front and back share a sleeve, each is under the pointer on its own half only.
            let here = !item.all_over(l) || p.prints(hit.at);
            (here && l.covers(self.seen(l), a.top * item.scale(), p.back(hit.at), 0.15)).then_some(n)
        })
    }

    fn pointer(&mut self, ui: &Ui, full: Rect, r: &Response, s: &Scene, item: &Item) {
        // Handles of the selected artwork, where they can be seen.
        let chosen = self.selected.and_then(|i| item.layers.get(i)).filter(|l| !l.hidden);
        let (corners, centre) = chosen.map(|l| self.corners(full, s, l)).unwrap_or_default();
        let near = |p: Pos2| corners.iter().map(|c| c.distance(p)).fold(f32::MAX, f32::min);

        if let Some(p) = r.hover_pos().filter(|_| self.drag == Drag::None) {
            let under = self.hit(full, s, p);
            let icon = match (near(p), centre) {
                (d, Some(_)) if d < CORNER => CursorIcon::ResizeNwSe,
                (d, Some(c)) if d < CORNER * 2.2 && c.distance(p) > corners[0].distance(c) => CursorIcon::Alias,
                _ if under.as_ref().and_then(|h| self.layer_at(item, h)).is_some() => CursorIcon::Move,
                _ if self.setup && under.is_some() => CursorIcon::Crosshair,
                _ => CursorIcon::Grab,
            };
            ui.ctx().set_cursor_icon(icon);
            self.zoom(ui);
        }

        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let other = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down() || i.modifiers.shift);
            let under = self.hit(full, s, p);
            let on = under.as_ref().and_then(|h| self.layer_at(item, h));
            let layer = self.selected.and_then(|i| item.layers.get(i));
            self.drag = match (layer, centre) {
                _ if other && on.is_none() => Drag::Pan,
                (Some(l), Some(c)) if near(p) < CORNER => {
                    Drag::Size { centre: c, reach: c.distance(p).max(4.0), width: l.width }
                }
                (Some(l), Some(c)) if near(p) < CORNER * 2.2 && on.is_none() => {
                    Drag::Rotate { centre: c, from: (p - c).angle(), angle: l.angle }
                }
                _ => match (on, under) {
                    (Some(n), Some(h)) => {
                        self.select(Some(n));
                        let l = &item.layers[n];
                        Drag::Move { grab: on_anchor(item, l, &h).unwrap_or(h.at), from: Vec2::new(l.x, l.y) }
                    }
                    _ => Drag::Turn,
                },
            };
            self.goal = None;
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            self.dragging(ui, full, r, s, p);
        }
        if r.drag_stopped() {
            self.drag = Drag::None;
        }
        if r.double_clicked() {
            self.face(self.area().name);
        } else if r.clicked()
            && let Some(p) = r.interact_pointer_pos()
        {
            let under = self.hit(full, s, p);
            let on = under.as_ref().and_then(|h| self.layer_at(item, h));
            self.select(on);
            if self.setup && on.is_none() && self.view == View::Worn {
                if let Some(h) = under {
                    self.mark(h.pos);
                }
                return;
            }
            // Clicking bare cloth makes it the place new art goes.
            if on.is_none()
                && let Some(a) =
                    under.and_then(|h| item.product().areas.iter().find(|a| a.panel == h.panel && a.inside == h.inside))
            {
                self.area = a.name;
            }
        }
    }

    /// Closer or farther, by the wheel or with two fingers.
    pub fn zoom(&mut self, ui: &Ui) {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let k = pinch * (scroll * 0.0035).exp();
        if k != 1.0 {
            self.goal = None;
            self.camera.zoom = (self.camera.zoom * k).clamp(0.5, 14.0);
            if self.camera.zoom <= 1.0 {
                self.camera.pan *= 0.8;
            }
        }
    }

    pub fn dragging(&mut self, ui: &Ui, full: Rect, r: &Response, s: &Scene, p: Pos2) {
        let d = r.drag_delta();
        let free = ui.input(|i| i.modifiers.alt);
        let selected = self.selected;
        match self.drag {
            Drag::None => {}
            Drag::Turn if self.view == View::Flat => self.pan(full, s, d),
            Drag::Turn => {
                self.camera.yaw += d.x * 0.009;
                self.camera.pitch = (self.camera.pitch + d.y * 0.006).clamp(-0.35, 1.1);
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            Drag::Pan => self.pan(full, s, d),
            Drag::Move { grab, from } => {
                let layer = selected.and_then(|i| self.item().layers.get(i));
                let seen = layer.map(|l| self.seen(l));
                let under = self.hit(full, s, p).and_then(|h| on_anchor(self.item(), layer?, &h));
                let Some(l) = selected.and_then(|i| self.project.item_mut().layers.get_mut(i)) else {
                    return;
                };
                if let (Some(at), Some(seen)) = (under, seen) {
                    (l.x, l.y) = (from.x + at.x - grab.x, from.y - (at.y - grab.y));
                    let off = l.outline(seen, Vec2::ZERO).0.x;
                    if off.abs() < 0.45 && !free {
                        l.x -= off; // the centre line is where most prints belong
                    }
                }
            }
            Drag::Size { centre, reach, width } => {
                let seen = selected.and_then(|i| self.item().layers.get(i)).map(|l| self.seen(l));
                let Some(l) = selected.and_then(|i| self.project.item_mut().layers.get_mut(i)) else {
                    return;
                };
                if let Some(seen) = seen {
                    // Grow about the middle of what is drawn, not of the file.
                    let before = l.outline(seen, Vec2::ZERO).0;
                    l.width = (width * centre.distance(p) / reach).clamp(0.5, WIDEST);
                    let after = l.outline(seen, Vec2::ZERO).0;
                    (l.x, l.y) = (l.x + before.x - after.x, l.y - before.y + after.y);
                }
            }
            Drag::Rotate { centre, from, angle } => {
                let seen = selected.and_then(|i| self.item().layers.get(i)).map(|l| self.seen(l));
                let Some(l) = selected.and_then(|i| self.project.item_mut().layers.get_mut(i)) else {
                    return;
                };
                if let Some(seen) = seen {
                    let before = l.outline(seen, Vec2::ZERO).0;
                    let mut a = angle + ((p - centre).angle() - from).to_degrees();
                    let square = (a / 90.0).round() * 90.0;
                    if (a - square).abs() < 2.5 && !free {
                        a = square;
                    }
                    l.angle = (a + 180.0).rem_euclid(360.0) - 180.0;
                    let after = l.outline(seen, Vec2::ZERO).0;
                    (l.x, l.y) = (l.x + before.x - after.x, l.y - before.y + after.y);
                }
            }
        }
    }

    fn pan(&mut self, full: Rect, s: &Scene, d: egui::Vec2) {
        let part = (s.window[3] - s.window[1]) * full.height();
        let cm =
            Renderer::distance(s, full.aspect_ratio()) / self.camera.zoom * 2.0 * (platen::render::FOV / 2.0).tan()
                / part;
        self.camera.pan += Vec2::new(-d.x, d.y) * cm;
    }

    fn dropped(&mut self, ui: &Ui, full: Rect, room: Rect) {
        let files = ui.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let paths = files.iter().map(|f| f.path().to_path_buf()).collect();
        // The Designer has nowhere to put a picture, but can learn from it.
        if self.view == View::Designer {
            return self.show_pictures(paths);
        }
        let mut spot = self.spot();
        // Where it lands says where it goes, when the system tells us where that was.
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|p| room.contains(*p));
        if let (false, Some(p)) = (matches!(self.view, View::Colours | View::Sizes), at)
            && let Some(s) = self.stage.as_ref().and_then(|s| s.drawn.as_ref())
            && let Some(h) = self.hit(full, s, p)
            && let Some(a) = self.product().areas.iter().find(|a| a.panel == h.panel && a.inside == h.inside)
        {
            spot.area = a.name;
            let top = a.top * self.item().scale();
            let (lo, hi) = self.item().rect(a);
            if h.at.cmpge(lo).all() && h.at.cmple(hi).all() {
                spot.at = Some(Vec2::new(h.at.x - top.x, top.y - h.at.y));
            }
        }
        self.post.send(Msg::Picked { paths, spot });
    }

    // --- Pictures ------------------------------------------------------------------------------

    /// Draw a scene into a surface, unless it already shows exactly that.
    fn refresh(&mut self, slot: usize, w: u32, h: u32, scene: Scene) -> egui::TextureId {
        let filter = eframe::wgpu::FilterMode::Linear;
        let main = slot == usize::MAX;
        let old = if main { self.stage.as_ref() } else { self.tiles.get(slot) };
        if old.is_none_or(|o| (o.canvas.width, o.canvas.height) != (w, h)) {
            let canvas = self.r.canvas_beside(w, h, if main { None } else { self.tiles.first().map(|t| &t.canvas) });
            let mut gpu = self.gpu.renderer.write();
            let id = match old.map(|o| o.id) {
                Some(id) => {
                    gpu.update_egui_texture_from_wgpu_texture(&self.gpu.device, &canvas.view(), filter, id);
                    id
                }
                None => gpu.register_native_texture(&self.gpu.device, &canvas.view(), filter),
            };
            let new = Surface { canvas, id, drawn: None };
            if main {
                self.stage = Some(new);
            } else if slot < self.tiles.len() {
                self.tiles[slot] = new;
            } else {
                self.tiles.push(new);
            }
        }
        let s = if main { self.stage.as_mut().unwrap() } else { &mut self.tiles[slot] };
        if s.drawn.as_ref() != Some(&scene) {
            self.r.draw(&s.canvas, &scene);
            s.drawn = Some(scene);
        }
        s.id
    }

    pub fn paint(&mut self, ui: &Ui, full: Rect, scene: Scene) {
        let ppp = ui.ctx().pixels_per_point();
        let px = |v: f32| (v * ppp).round().max(1.0) as u32;
        let id = self.refresh(usize::MAX, px(full.width()), px(full.height()), scene);
        ui.painter().image(id, full, FULL_UV, Color32::WHITE);
    }

    /// A picture in the rack, and what it is.
    pub fn tile(&mut self, ui: &Ui, rack: &Rack, i: usize, r: &Response, scene: Scene, name: (&str, FontId)) -> Pos2 {
        // The tiles of another view would only sit in memory.
        for t in self.tiles.drain(rack.n.min(self.tiles.len())..) {
            self.gpu.renderer.write().free_texture(&t.id);
        }
        let (rect, side) = (rack.rect(i), rack.side);
        let px = (side * ui.ctx().pixels_per_point()).round() as u32;
        let id = self.refresh(i, px, px, scene);
        let picture = Rect::from_center_size(pos2(rect.center().x, rect.min.y + side / 2.0), vec2(side, side));
        let picture = picture.expand(if r.hovered() || r.has_focus() { side * 0.02 } else { 0.0 });
        ui.painter().image(id, picture, FULL_UV, Color32::WHITE);
        let mid = pos2(rect.center().x, rect.min.y + side + 2.0);
        ui.painter().text(mid, Align2::CENTER_TOP, name.0, name.1, self.look.ink);
        mid + vec2(0.0, 18.0)
    }

    /// Every colour it is sold in, or every size, side by side.
    fn grid(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        let look = self.look;
        ui.painter().rect_filled(full, 0.0, look.paper);
        let item = self.item().clone();
        let product = item.product();
        let sizes = self.view == View::Sizes;
        let n = if sizes { product.sizes.len() } else { item.lineup.len() };
        let rack = Rack::new(room, n);
        let a = self.area();
        let camera = self.goal.unwrap_or(Camera { pan: Vec2::ZERO, zoom: 1.0, ..self.camera });
        let camera =
            Camera { yaw: if self.drag == Drag::None && self.goal.is_none() { a.yaw } else { camera.yaw }, ..camera };
        let far = |size: &str| {
            let i = Item { size: size.into(), ..item.clone() };
            Renderer::distance(&platen::project::scene(&i, camera, |_| None), 1.0)
        };
        let furthest = product.sizes.iter().map(|s| far(s.name)).fold(1.0, f32::max);
        for i in 0..n {
            let (one, dye) = if sizes {
                (Item { size: product.sizes[i].name.into(), ..item.clone() }, item.color.clone())
            } else {
                (item.clone(), item.lineup[i].clone())
            };
            // All sizes from the same distance, so that bigger looks bigger.
            let zoom = if sizes { far(&one.size) / furthest } else { 1.0 };
            let scene = self.scene(&one, &dye, Camera { zoom: zoom * 1.13, ..camera });
            let name = if sizes { one.size.clone() } else { dye.name.clone() };
            let on = if sizes { one.size == item.size } else { dye == item.color };
            let r = rack.press(ui, i, &name);
            let font = if on { strong(15.0) } else { FontId::proportional(15.0) };
            let under = self.tile(ui, &rack, i, &r, scene, (&name, font));
            let (note, tone) = if sizes { (self.size_note(&one, i), look.soft) } else { self.colour_note(&one, &dye) };
            ui.painter().text(under, Align2::CENTER_TOP, note, FontId::proportional(13.0), tone);
            if r.clicked() {
                let current = self.project.item_mut();
                (current.size, current.color) = (one.size, dye);
                self.view = View::Worn;
            }
        }
        if n < 2 && !sizes {
            let at = pos2(room.center().x, room.max.y + 14.0);
            ui.painter().text(
                at,
                Align2::CENTER_BOTTOM,
                "Add more garment colours below to compare them here.",
                FontId::proportional(14.5),
                look.soft,
            );
        }
    }

    fn size_note(&self, item: &Item, i: usize) -> String {
        let s = &item.product().sizes[i];
        if s.width < 2.0 {
            return item.product().blank.into();
        }
        let l = self.settings.length();
        format!("{} × {}", l.number(s.width), l.text(s.length))
    }

    /// How well the design reads on a colour, in words.
    fn colour_note(&self, item: &Item, dye: &platen::project::Dye) -> (String, Color32) {
        let worst = item
            .layers
            .iter()
            .filter(|l| !l.hidden)
            .filter_map(|l| Some((l, self.known(&l.file)?)))
            .filter(|(_, a)| !a.study.histogram.bins.is_empty())
            .map(|(l, a)| platen::study::shows(&a.study, l, item, dye))
            .fold(f32::MAX, f32::min);
        match worst {
            f32::MAX => (String::new(), self.look.soft),
            w if w < 0.35 => ("Hard to see".into(), self.look.stop),
            w if w < 0.94 => (format!("{:.0}% blends in", (1.0 - w) * 100.0), self.look.warn),
            _ => ("Reads clearly".into(), self.look.good),
        }
    }

    pub fn toast(&mut self, ui: &mut Ui, full: Rect) {
        let Some(t) = &self.toast else { return };
        let stay = if t.bad || t.show.is_some() { 9.0 } else { 4.5 };
        let left = stay - t.at.elapsed().as_secs_f32();
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(left));
        let (look, show) = (self.look, t.show.clone());
        let mut close = false;
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(super::bars::room(full).center().x - full.center().x, -112.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::new().fill(look.ink).corner_radius(7).inner_margin(egui::Margin::symmetric(16, 10)).show(
                    ui,
                    |ui| {
                        ui.set_max_width(460.0);
                        ui.horizontal(|ui| {
                            if t.bad {
                                look::mark(
                                    ui,
                                    &look::Look { stop: look.paper, tag: look.ink, ..look },
                                    platen::study::Level::Stop,
                                );
                            }
                            ui.add(egui::Label::new(egui::RichText::new(&t.text).color(look.paper)).wrap());
                            if let Some(path) = &show {
                                let text =
                                    egui::RichText::new("Show files").font(strong(14.5)).color(look.paper).underline();
                                if ui.add(egui::Button::new(text).frame(false)).clicked() {
                                    super::bars::reveal(path);
                                    close = true;
                                }
                            }
                            let x = egui::RichText::new("Dismiss").color(look.paper.gamma_multiply(0.75));
                            close |= ui.add(egui::Button::new(x).frame(false)).clicked();
                        });
                    },
                );
            });
        if close {
            self.toast = None;
        }
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A dot for whatever already has art on it.
pub fn dot(ui: &Ui, at: Pos2) {
    ui.painter().circle_filled(at, 2.5, rgb(ACCENT));
}
