//! PhotoCraft and VectorCraft as rooms of the window, with the garment standing next to them.

use super::bars::TAG;
use super::look::{small, solid, strong, word};
use super::{App, Editor, LinkState, Msg, View};
use eframe::egui::{self, Align, Button, FontId, Layout, Order, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use platen::craft::{self, Build};
use platen::desk::{Desk, Said};
use platen::link::{Event, Live, PHOTO, VECTOR};
use platen::project::free_name;
use std::collections::HashSet;
use std::path::Path;

/// An editor that has been opened in the window.
#[derive(Default)]
pub struct Room {
    /// None while tests drive the window: they have none to put it in.
    desk: Option<Desk>,
    ready: bool,
    /// Files to open as soon as it runs.
    next: Vec<String>,
    /// The files it was given. It may write over these and no others.
    pub open: HashSet<String>,
    pub unsaved: bool,
    at: Option<[f32; 4]>,
    shown: bool,
}

impl View {
    pub fn editor(self) -> Option<&'static Editor> {
        match self {
            View::Vector => Some(&VECTOR),
            View::Photo => Some(&PHOTO),
            _ => None,
        }
    }
}

impl App {
    /// Whether an editor opens inside the window on this computer.
    pub fn inside(&self, e: &Editor) -> Option<&'static Build> {
        craft::build(e).filter(|_| craft::HERE && !self.cannot.contains_key(e.name))
    }

    /// The editor with work in it that would be lost, if there is one.
    pub fn unsaved(&self) -> Option<&'static str> {
        self.rooms.iter().find(|r| r.1.unsaved).map(|r| *r.0)
    }

    /// Whether this project can be left. Says why not.
    pub fn may_leave(&mut self) -> bool {
        let held = self.unsaved();
        if let Some(name) = held {
            self.fail(format!("{name} has work you have not saved. Save it there first, or close it there"));
        }
        held.is_none()
    }

    pub fn open_inside(&mut self, editor: &'static Editor, file: &str) {
        self.view = if std::ptr::eq(editor, &VECTOR) { View::Vector } else { View::Photo };
        let name = file.strip_prefix("art/").unwrap_or(file).to_string();
        let room = self.rooms.entry(editor.name).or_default();
        if room.open.insert(name.clone()) {
            room.next.push(name);
        }
    }

    pub fn said(&mut self, editor: &'static Editor, said: Said) {
        let Some(room) = self.rooms.get_mut(editor.name) else { return };
        match said {
            Said::Ready { live } => {
                room.ready = true;
                let state = if live { LinkState::Live } else { LinkState::OnSave };
                self.links.insert(editor.name, (Live::idle(editor), state));
            }
            Said::Unsaved(on) => room.unsaved = on,
            Said::Draft { name, png } => {
                self.post.later(move || match image::load_from_memory_with_format(&png, image::ImageFormat::Png) {
                    Ok(i) => {
                        Msg::Link(editor.name, Event::Draft { file: format!("art/{name}"), image: i.into_rgba8() })
                    }
                    Err(e) => Msg::Failed(format!("{}: {e}", editor.name)),
                });
            }
            Said::Settled { name } => self.settle(&format!("art/{name}")),
            Said::Save { name, data } => self.keep(editor, &name, &data),
            Said::Key(what) => room.with(|d| d.key(&what)),
            Said::Link(url) => self.ctx.open_url(egui::OpenUrl::new_tab(url)),
            Said::Failed(why) if room.ready => self.fail(format!("{}: {why}", editor.name)),
            Said::Failed(why) => {
                room.desk = None;
                self.cannot.insert(editor.name, why);
            }
        }
    }

    /// Put what an editor saved with the project's artwork.
    fn keep(&mut self, editor: &'static Editor, said: &str, data: &[u8]) {
        let Some(name) = craft::name(said) else {
            return self.fail(format!("Platen keeps only artwork, so {said} was not saved"));
        };
        let art = self.dir.join("art");
        let known = self.rooms.get(editor.name).is_some_and(|r| r.open.contains(&name));
        let path = if known {
            art.join(&name)
        } else {
            let stem = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            free_name(&art, &stem, &platen::art::extension(Path::new(&name)))
        };
        // Beside it first: half a file in place of a whole one would lose somebody's work.
        let part = art.join(format!(".{name}.part"));
        let done = std::fs::create_dir_all(&art)
            .and_then(|()| std::fs::write(&part, data))
            .and_then(|()| std::fs::rename(&part, &path));
        if let Err(e) = done {
            let _ = std::fs::remove_file(&part);
            return self.fail(format!("Could not save {name}: {e}"));
        }
        if known {
            self.settle(&format!("art/{name}"));
        } else {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            self.say(format!("Saved {name} with the project’s artwork"), Some(path));
        }
    }

    /// Anything but the garment's column belongs to the editor.
    fn bench(full: Rect) -> Rect {
        Rect::from_min_max(full.min + vec2(0.0, 54.0), pos2(full.max.x - TAG - 34.0, full.max.y))
    }

    /// Where the garment stands while an editor is open.
    pub fn beside(full: Rect) -> Rect {
        let desk = Self::bench(full);
        let low = full.min.y + 54.0 + (full.height() - 54.0) * 0.56;
        Rect::from_min_max(pos2(desk.max.x + 14.0, desk.min.y), pos2(full.max.x - 14.0, low))
    }

    /// Draw the room of the editor that is open, and put its web view in place. Those of the others are put away.
    pub fn desks(&mut self, ui: &mut Ui, full: Rect, frame: &eframe::Frame) {
        let now = self.view.editor();
        for (name, room) in &mut self.rooms {
            if room.shown && now.is_none_or(|e| e.name != *name) {
                room.show(false);
            }
        }
        let Some((editor, build)) = now.and_then(|e| Some((e, craft::build(e)?))) else { return };
        let desk = Self::bench(full);
        ui.painter().rect_filled(desk, 0.0, egui::Color32::from_rgb(38, 38, 38));
        self.column(ui, full, editor);
        if build.find(&super::home::tools()).is_none() {
            return self.invite(ui, desk, build);
        }
        if let Some(why) = self.cannot.get(editor.name) {
            let why = why.chars().take(160).collect();
            return self.excuse(ui, desk, editor, why);
        }
        if !self.rooms.get(editor.name).is_some_and(|r| r.at.is_some()) {
            self.furnish(build, desk, frame);
        }
        // A web view lies on top of everything drawn here, so it steps aside for a panel that reaches over it.
        let covered = ui.ctx().memory(|m| {
            let above = m.areas().visible_layer_ids().into_iter().filter(|l| l.order != Order::Background);
            above.filter_map(|l| m.area_rect(l.id)).any(|r| r.intersects(desk))
        });
        let pressed = ui.input(|i| i.pointer.any_pressed());
        let room = self.rooms.get_mut(editor.name).expect("it was just furnished");
        room.place(desk);
        room.show(!covered);
        if pressed {
            room.with(|d| d.leave());
        }
        if room.ready {
            for name in std::mem::take(&mut room.next) {
                room.with(|d| d.open(&name));
            }
        }
        if covered || !room.ready {
            let text = if room.ready { editor.name.to_string() } else { format!("Opening {}…", editor.name) };
            let grey = egui::Color32::from_gray(150);
            ui.painter().text(desk.center(), egui::Align2::CENTER_CENTER, text, strong(17.0), grey);
        }
    }

    fn furnish(&mut self, build: &'static Build, desk: Rect, frame: &eframe::Frame) {
        let room = self.rooms.entry(build.editor.name).or_default();
        (room.at, room.shown) = (Some(corners(desk)), true);
        if cfg!(test) {
            return; // there is no window to put it in
        }
        let (post, editor) = (self.post.clone(), build.editor);
        let tell = move |s| post.send(Msg::Desk(editor, s));
        match Desk::new(frame, build, &super::home::tools(), &self.dir.join("art"), corners(desk), tell) {
            Ok(d) => room.desk = Some(d),
            Err(e) => self.fail(e),
        }
    }

    /// The editor has not been fetched yet.
    fn invite(&mut self, ui: &mut Ui, desk: Rect, build: &'static Build) {
        let look = self.look.on_tag();
        let name = build.editor.name;
        let what = if build.editor.native == "pcraft" { "painting and photos" } else { "shapes and lettering" };
        let card = Rect::from_center_size(desk.center(), vec2(400.0, 204.0));
        ui.painter().rect_filled(card, 8.0, look.paper);
        ui.scope_builder(UiBuilder::new().max_rect(card.shrink(26.0)), |ui| {
            ui.label(RichText::new(name).font(strong(24.0)).color(look.ink));
            ui.label(format!(
                "ArtCraft’s free editor for {what}. It opens right here, and what you save shows on the garment."
            ));
            ui.label(small(&look, "It runs on this computer. Nothing you draw is sent anywhere."));
            ui.add_space(8.0);
            if self.getting.contains(name) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Getting {name}…"));
                });
            } else if solid(ui, &look, &format!("Get {name} ({} MB)", build.size)).clicked() {
                self.getting.insert(name);
                self.post.later(move || Msg::GotEditor(build.editor, build.get(&super::home::tools()).map(|_| ())));
            }
        });
    }

    /// The editor does not run in here. Its makers' own app asks less of a computer.
    fn excuse(&mut self, ui: &mut Ui, desk: Rect, editor: &'static Editor, why: String) {
        let look = self.look.on_tag();
        let card = Rect::from_center_size(desk.center(), vec2(400.0, 230.0));
        ui.painter().rect_filled(card, 8.0, look.paper);
        ui.scope_builder(UiBuilder::new().max_rect(card.shrink(26.0)), |ui| {
            ui.label(RichText::new(format!("{} cannot run in here", editor.name)).font(strong(24.0)).color(look.ink));
            let old = cfg!(target_os = "macos") && std::ptr::eq(editor, &VECTOR);
            let needs = if old { "It needs macOS 13.3 or later, and" } else { "It needs" };
            ui.label(format!("{needs} graphics that a web page can use."));
            ui.label("Its own app may still work, and changes from there show on the garment too.");
            ui.add_space(4.0);
            if self.has(editor) {
                ui.label("You have it: what you open on the right opens there.");
            } else {
                self.missing(ui, editor);
            }
            ui.add_space(4.0);
            ui.add(egui::Label::new(small(&look, why)).truncate());
        });
    }

    pub fn got_editor(&mut self, editor: &'static Editor, done: Result<(), String>) {
        self.getting.remove(editor.name);
        if let Err(e) = done {
            self.fail(e);
        }
    }

    /// Under the garment: what can be opened, and how changes show.
    fn column(&mut self, ui: &mut Ui, full: Rect, editor: &'static Editor) {
        let look = self.look;
        let garment = Self::beside(full);
        let at = Rect::from_min_max(pos2(garment.min.x + 4.0, garment.max.y + 4.0), full.max - vec2(18.0, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
            egui::ScrollArea::vertical().id_salt("beside").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    for a in self.product().areas {
                        let on = self.area == a.name;
                        let font = if on { strong(14.5) } else { FontId::proportional(14.5) };
                        if word(ui, &look, a.name, font, on).clicked() {
                            self.face(a.name);
                        }
                    }
                });
                ui.add_space(4.0);
                let wide = |t: String, w: f32| Button::new(t).min_size(vec2(w, 30.0)).truncate();
                let area = self.area();
                let here: Vec<String> = {
                    let on = self.item().layers.iter().filter(|l| l.area == area.name);
                    on.filter(|l| editor.can(Path::new(&l.file))).map(|l| l.file.clone()).collect()
                };
                for file in here {
                    let name = Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    if ui.add(wide(format!("Open {name}"), ui.available_width())).clicked() {
                        self.edit(editor, &file);
                    }
                }
                let new = format!("New page for {}", area.name.to_lowercase());
                if ui.add(wide(new, ui.available_width())).clicked() {
                    self.create(editor);
                }
                ui.add_space(4.0);
                let note = match self.links.get(editor.name).map(|l| l.1) {
                    Some(LinkState::Live) => "Changes show here as you make them.",
                    Some(LinkState::OnSave) => "Changes show here when you save.",
                    _ => "",
                };
                ui.label(small(&look, note));
                if self.has(editor) && self.inside(editor).is_some() {
                    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                        let file = self.rooms.get(editor.name).and_then(|r| r.open.iter().next().cloned());
                        let file = file.map(|f| format!("art/{f}"));
                        let r = ui.add_enabled(file.is_some(), Button::new(format!("Open in the {} app", editor.name)));
                        let r = r.on_hover_text("The one installed on this computer, in a window of its own");
                        if let Some(f) = file.filter(|_| r.clicked()) {
                            self.edit_outside(editor, &f);
                        }
                    });
                }
            });
        });
    }
}

fn corners(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.width(), r.height()]
}

impl Room {
    #[cfg(test)]
    pub fn shown(&self) -> bool {
        self.shown
    }

    fn with(&self, act: impl FnOnce(&Desk)) {
        if let Some(d) = &self.desk {
            act(d);
        }
    }

    fn place(&mut self, desk: Rect) {
        let at = Some(corners(desk));
        if self.at != at {
            self.at = at;
            self.with(|d| d.place(corners(desk)));
        }
    }

    fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            self.with(|d| d.show(on));
        }
    }
}
