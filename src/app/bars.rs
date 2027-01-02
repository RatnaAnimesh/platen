//! What stands around the garment: the project, the products, and where, which colour, what size.

use super::look::{self, PAPERS, chip, choose, small, solid, strong, tick, word};
use super::{App, Drag, View, home, wheel};
use eframe::egui::{
    self, Align, Button, Color32, DragValue, FontId, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, Response,
    RichText, Sense, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use platen::export::Want;
use platen::link::{EDITORS, PHOTO, PHOTOSHOP, SITE};
use platen::print;
use platen::products::{PRODUCTS, Product};
use platen::project::{Dye, Item};
use platen::sew::body::Form;
use platen::update;
use platen::{craft, designer};
use std::path::Path;
use std::sync::atomic::Ordering;

const GUIDE: &str = "https://github.com/RatnaAnimesh/platen/blob/main/docs/guide.md";
pub const TAG: f32 = 312.0;
const LEFT: f32 = 168.0;
const TOP: f32 = 58.0;
const FOOT: f32 = 104.0;

/// The part of the window the product has to itself.
pub fn room(full: Rect) -> Rect {
    Rect::from_min_max(full.min + vec2(LEFT, TOP), full.max - vec2(TAG + 34.0, FOOT))
}

/// Show a file or folder in Finder, Explorer or whatever there is.
pub fn reveal(path: &Path) {
    let mut c;
    if cfg!(target_os = "macos") {
        c = std::process::Command::new("/usr/bin/open");
        if path.is_file() {
            c.arg("-R");
        }
        c.arg(path);
    } else if cfg!(windows) {
        c = std::process::Command::new("explorer");
        c.arg(path);
    } else {
        c = std::process::Command::new("xdg-open");
        c.arg(if path.is_file() { path.parent().unwrap_or(path) } else { path });
    }
    let _ = c.spawn();
}

/// Text as part of a web address.
fn escape(text: &str) -> String {
    let byte = |b: u8| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") };
    text.bytes().map(byte).collect()
}

/// A pop-up that stays while you use what is in it.
pub fn panel<R>(r: &Response, align: RectAlign, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Popup::menu(r)
        .align(align)
        .gap(8.0)
        .width(width)
        .layout(Layout::top_down(Align::Min))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width);
            add(ui)
        })
        .map(|r| r.inner)
}

fn row(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(text).frame_when_inactive(false).min_size(vec2(ui.available_width(), 28.0)).right_text(""))
}

impl App {
    pub fn bars(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        self.header(ui, full, room);
        self.catalogue(ui, full);
        self.footer(ui, full, room);
    }

    pub fn header(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        let look = self.look;
        // With the title bar gone, this strip is what moves the window.
        let strip = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + 46.0));
        let grip = ui.interact(strip, ui.scope_id().with("grip"), Sense::click_and_drag());
        if grip.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if grip.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }

        let left = if cfg!(target_os = "macos") { 84.0 } else { 22.0 };
        let at = Rect::from_min_max(full.min + vec2(left, 9.0), pos2(room.center().x - 120.0, full.min.y + 46.0));
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
            let mut name = self.project.name.clone();
            let most = if full.width() < 1200.0 { 9 } else { 26 };
            if name.chars().count() > most {
                name = name.chars().take(most - 1).collect::<String>() + "…";
            }
            let r = word(ui, &look, &name, strong(17.0), true).on_hover_text("Projects");
            panel(&r, RectAlign::BOTTOM_START, 270.0, |ui| self.projects(ui));
            let (undo, redo) = self.history.can();
            ui.add_enabled_ui(undo, |ui| {
                if word(ui, &look, "Undo", FontId::proportional(14.0), false).clicked() {
                    self.history.undo(&mut self.project);
                    self.select(self.selected);
                }
            });
            if redo && word(ui, &look, "Redo", FontId::proportional(14.0), false).clicked() {
                self.history.redo(&mut self.project);
                self.select(self.selected);
            }
        });

        let left = if full.width() < 1200.0 { 142.0 } else { 132.0 };
        let at = Rect::from_min_size(pos2(room.center().x - left, full.min.y + 11.0), vec2(560.0, 34.0));
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
            let mut v = self.view;
            let mut product = vec![(View::Worn, "3D"), (View::Flat, "Flat"), (View::Colours, "Colours")];
            if self.product().sizes.len() > 1 {
                product.push((View::Sizes, "Sizes"));
            }
            if self.design().is_some() {
                product.push((View::Pattern, "Pattern"));
            }
            if designer::suits(self.item()) {
                product.push((View::Designer, "Designer"));
            }
            choose(ui, &look, &mut v, &product);
            // Places to make what goes on it.
            if craft::HERE {
                ui.add_space(8.0);
                choose(ui, &look, &mut v, &[(View::Vector, "VectorCraft"), (View::Photo, "PhotoCraft")]);
            }
            if v != self.view {
                self.view = v;
                self.drag = Drag::None;
                if v == View::Pattern {
                    self.open_pattern();
                } else if v == View::Designer {
                    self.open_designer();
                } else if v == View::Flat {
                    self.goal = Some(Default::default());
                } else {
                    self.face(self.area().name);
                }
            }
        });

        let at =
            Rect::from_min_max(pos2(full.max.x - 440.0, full.min.y + 9.0), pos2(full.max.x - 24.0, full.min.y + 46.0));
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)), |ui| {
            let text = self.export.as_ref().map_or("Export".to_string(), |e| format!("Exporting {:.0}%", e.0 * 100.0));
            let r = solid(ui, &look, &text);
            panel(&r, RectAlign::BOTTOM_END, 300.0, |ui| self.export_panel(ui));
            let paper = word(ui, &look, "Backdrop", FontId::proportional(14.5), false);
            panel(&paper, RectAlign::BOTTOM_END, 226.0, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    for (name, c) in PAPERS {
                        if chip(ui, &look, *c, 32.0, self.project.backdrop == *c, name).clicked() {
                            self.project.backdrop = *c;
                        }
                    }
                });
                ui.add_space(2.0);
                ui.label(small(&look, "Or mix your own"));
                wheel::wheel(ui, &look.on_tag(), &mut self.project.backdrop);
                wheel::code(ui, &mut self.project.backdrop);
            });
            // In a small window there is no room for both, and an update may be the answer.
            if self.newer.is_none() || full.width() >= 1200.0 {
                let say = word(ui, &look, "Feedback", FontId::proportional(14.5), false);
                panel(&say, RectAlign::BOTTOM_END, 300.0, |ui| self.feedback_panel(ui));
            }
            if let Some((version, place)) = self.newer.clone() {
                let r = word(ui, &look, "Restart to update", strong(14.5), true);
                let about = format!("Platen {version} is installed. It starts now, or the next time you open Platen.");
                if r.on_hover_text(about).clicked() {
                    self.restart(&place);
                }
            }
        });
    }

    /// What can be done without a button, on one card.
    pub fn show_help(&mut self, ui: &Ui) {
        if !self.help {
            return;
        }
        let look = self.look.on_tag();
        let cmd = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        let lines = [
            ("Turn the product", "Drag the background".to_string()),
            ("Straighten it up", "Double-click".into()),
            ("Move closer, or aside", "Scroll, or Shift and drag".into()),
            ("Move artwork", "Drag it. Alt lets go of the centre line".into()),
            ("Resize or turn artwork", "Drag a corner, or just outside one".into()),
            ("Nudge it 1 mm, or 1 cm", "Arrow keys, or with Shift".into()),
            ("Make another, or remove it", format!("{cmd} D, or Delete")),
            ("Add artwork", format!("{cmd} O, {cmd} V, or drop a file")),
            ("Undo, redo", format!("{cmd} Z, Shift {cmd} Z")),
            ("Switch view", format!("{cmd} 1 to {cmd} 6")),
            ("Export", format!("{cmd} E")),
            ("Show this card", "?".into()),
        ];
        let frame = egui::Frame::popup(ui.style()).inner_margin(22);
        let shown = egui::Modal::new(egui::Id::unique("help")).frame(frame).show(ui.ctx(), |ui| {
            ui.label(RichText::new("Keys and gestures").font(strong(20.0)));
            ui.add_space(6.0);
            egui::Grid::new("keys").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                for (what, how) in lines {
                    ui.label(small(&look, what));
                    ui.label(how);
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let done = solid(ui, &look, "Close").clicked();
                ui.hyperlink_to(RichText::new("Read the whole guide").underline(), GUIDE);
                done
            })
            .inner
        });
        self.help = !(shown.inner || shown.should_close());
    }

    /// Asks about a newer version when Platen has just been opened.
    pub fn offer_update(&mut self, ui: &Ui) {
        let Some((version, wanted)) = self.offer.clone() else { return };
        let look = self.look.on_tag();
        let (mut now, mut later) = (false, false);
        let frame = egui::Frame::popup(ui.style()).inner_margin(22);
        let shown = egui::Modal::new(egui::Id::unique("offer")).frame(frame).show(ui.ctx(), |ui| {
            ui.set_width(330.0);
            ui.label(RichText::new(format!("Platen {version} is out")).font(strong(20.0)));
            ui.add_space(4.0);
            if wanted {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Getting it. Platen then opens again by itself.");
                });
            } else {
                ui.label(format!(
                    "You have {}. Your work is saved, and Platen opens again by itself.",
                    update::VERSION
                ));
            }
            let news = format!("{}/releases/tag/v{version}", update::SITE);
            ui.hyperlink_to(RichText::new("See what is new").underline(), news);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                now = !wanted && solid(ui, &look, "Update now").clicked();
                let r = word(ui, &look, "Later", FontId::proportional(15.0), false);
                later = r.on_hover_text("You get it the next time you open Platen").clicked();
            });
        });
        if later || shown.should_close() {
            self.offer = None;
        } else if now {
            match self.newer.clone() {
                Some((_, place)) => self.restart(&place),
                None => self.offer = Some((version, true)),
            }
        }
    }

    /// Closing the window would lose what an editor in it has not saved.
    pub fn ask_to_close(&mut self, ui: &Ui) {
        if ui.input(|i| i.viewport().close_requested()) && self.unsaved().is_some() && self.closing != Some(true) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = Some(false);
        }
        let (Some(false), Some(name)) = (self.closing, self.unsaved()) else { return };
        let look = self.look.on_tag();
        let frame = egui::Frame::popup(ui.style()).inner_margin(22);
        let shown = egui::Modal::new(egui::Id::unique("closing")).frame(frame).show(ui.ctx(), |ui| {
            ui.set_width(330.0);
            ui.label(RichText::new(format!("{name} has unsaved work")).font(strong(20.0)));
            ui.label("It is lost when Platen closes. Everything else is saved.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if solid(ui, &look, "Go back").clicked() {
                    self.closing = None;
                }
                if word(ui, &look, "Close anyway", FontId::proportional(15.0), false).clicked() {
                    self.closing = Some(true);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if shown.should_close() {
            self.closing = None;
        }
    }

    fn feedback_panel(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(RichText::new("What do you think of Platen?").font(strong(16.0)));
        ui.label(small(&look, "What annoyed you, what is missing, what you liked."));
        // Any longer, and in some scripts it would not fit in a link.
        let text = egui::TextEdit::multiline(&mut self.feedback).char_limit(800).desired_rows(5);
        let r = ui.add(text.desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Your feedback"));
        let view =
            ["3D", "Flat", "Colours", "Sizes", "VectorCraft", "PhotoCraft", "Pattern", "Designer"][self.view as usize];
        let gpu = self.gpu.adapter.get_info().name;
        let (version, os) = (update::VERSION, std::env::consts::OS);
        // What someone calls a product of their own is nobody else's business.
        let what = if self.item().own.is_some() { "Own product" } else { self.product().name };
        let about = format!("Platen {version}, {os}, {gpu}. {what} in {view}");
        ui.label(small(&look, format!("Goes with it: {about}.")));
        let said = !self.feedback.trim().is_empty();
        ui.add_enabled_ui(said, |ui| {
            if solid(ui, &look, "Post on GitHub").clicked() {
                let url = format!(
                    "{}/issues/new?template=feedback.yml&what={}&about={}",
                    update::SITE,
                    escape(self.feedback.trim()),
                    escape(&about)
                );
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            ui.label(small(&look, "Everyone can read it there. Needs a free account; you can add pictures."));
            if ui.button("Copy to send in a chat").clicked() {
                ui.ctx().copy_text(format!("{}\n\n({about})", self.feedback.trim()));
                self.say("Copied. Paste it to whoever sent you Platen.".into(), None);
            }
        });
    }

    fn projects(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.label(small(&look, "Project name"));
        ui.add(egui::TextEdit::singleline(&mut self.project.name).desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
        ui.add_space(4.0);
        if row(ui, "New project").clicked() && self.may_leave() {
            let made = home::create("Untitled");
            self.open_project(made);
        }
        if row(ui, "Open a project folder…").clicked() && self.may_leave() {
            self.pick_project();
        }
        if row(ui, "Show this project’s files").clicked() {
            reveal(&self.dir);
        }
        if row(ui, "Keys and gestures").clicked() {
            self.help = true;
            ui.close();
        }
        let others: Vec<_> = home::projects().into_iter().filter(|p| *p != self.dir).take(8).collect();
        if !others.is_empty() {
            ui.add_space(4.0);
            ui.label(small(&look, "Recent"));
            for p in others {
                let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if row(ui, &name).clicked() && self.may_leave() {
                    self.open_project(home::open(&p));
                }
            }
        }
        ui.add_space(4.0);
        ui.separator();
        let mut inches = self.settings.inches;
        ui.horizontal(|ui| {
            ui.label("Measure in");
            if choose(ui, &look, &mut inches, &[(false, "cm"), (true, "inches")]) {
                self.settings.inches = inches;
                self.settings.save();
            }
        });
        for e in EDITORS {
            // Adobe makes nothing for Linux.
            if !self.has(e) && self.inside(e).is_none() && !(e.adobe && cfg!(target_os = "linux")) {
                ui.horizontal(|ui| {
                    ui.label(small(&look, format!("{} not found.", e.name)));
                    if !e.adobe {
                        ui.hyperlink_to(RichText::new("Get it free").underline(), SITE);
                    }
                    if ui.link(RichText::new("Locate…").underline()).clicked() {
                        self.pick_editor(e);
                    }
                });
            }
        }
    }

    /// How many to have made, and what it comes to.
    fn order_panel(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let item = self.project.item_mut();
        let sizes = item.product().sizes;
        // In a panel, what can be pressed has no box until you point at it. These are to be typed in.
        ui.visuals_mut().widgets.inactive.weak_bg_fill = look.wash;
        ui.label(RichText::new(format!("How many, {}", item.product().name.to_lowercase())).font(strong(15.0)));
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            egui::Grid::new("order").num_columns(sizes.len() + 1).spacing([5.0, 5.0]).show(ui, |ui| {
                ui.label("");
                for s in sizes {
                    ui.add_sized([42.0, 18.0], egui::Label::new(small(&look, s.name)));
                }
                ui.end_row();
                for d in &item.lineup {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        let [r, g, b] = d.rgb;
                        ui.painter().rect(rect, 4, Color32::from_rgb(r, g, b), (1.0, look.line), StrokeKind::Inside);
                        ui.scope(|ui| {
                            ui.set_width(84.0);
                            ui.add(egui::Label::new(&d.name).truncate());
                        });
                    });
                    for s in sizes {
                        let mut n = item.order.of(&d.name, s.name);
                        let what = format!("{}, {}", d.name, s.name);
                        let r = ui.add_sized([42.0, 26.0], DragValue::new(&mut n).range(0..=99_999).speed(0.1));
                        ui.ctx().accesskit_node_builder(r.id, |b| b.set_label(what.clone()));
                        if r.on_hover_text(what).changed() {
                            item.order.set(&d.name, s.name, n);
                        }
                    }
                    ui.end_row();
                }
            });
        });
        ui.separator();
        ui.label(RichText::new("What it costs").font(strong(15.0)));
        ui.label(small(&look, "Type what your shop asks, in your own money."));
        let o = &mut item.order;
        egui::Grid::new("costs").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
            let fields = [
                (&mut o.blank, "Blank", "One garment with nothing on it"),
                (&mut o.print, "Printing", "Printing one"),
                (&mut o.once, "Once", "However many there are: screens, setting up, delivery"),
                (&mut o.price, "You sell at", "What somebody pays for one"),
            ];
            for (n, (value, name, about)) in fields.into_iter().enumerate() {
                ui.label(name).on_hover_text(about);
                let r = ui.add_sized([74.0, 28.0], DragValue::new(value).range(0.0..=1e7).speed(0.1).max_decimals(2));
                ui.ctx().accesskit_node_builder(r.id, |b| b.set_label(name));
                r.on_hover_text(about);
                if n % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        let pieces = platen::order::pieces(item);
        let s = item.order.sums(pieces);
        ui.add_space(4.0);
        if pieces == 0 {
            ui.label(small(&look, "Say how many you want and the sum appears here."));
            return;
        }
        let many = if pieces == 1 { "1 piece".into() } else { format!("{pieces} pieces") };
        let cost = if s.cost > 0.0 { format!(" for {:.2}, or {:.2} each", s.cost, s.each) } else { String::new() };
        ui.label(RichText::new(many + &cost).font(strong(15.0)));
        if item.order.price > 0.0 {
            let end = if s.left < 0.0 {
                format!("Sold out, you are {:.2} short.", -s.left)
            } else {
                format!("Sold out, {:.2} is left over.", s.left)
            };
            let even = s.even.filter(|_| s.cost > 0.0).map(|n| format!(" It has paid for itself after {n}."));
            ui.label(end + &even.unwrap_or_default());
        }
        ui.label(small(&look, "The numbers of pieces go on the spec sheet for the shop. The money does not."));
    }

    fn export_panel(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        if let Some((done, what, stop)) = &self.export {
            ui.add(egui::ProgressBar::new(*done).fill(look.ink).desired_height(8.0));
            ui.label(small(&look, what.clone()));
            if ui.button("Stop").clicked() {
                stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let lines: [(fn(&mut Want) -> &mut bool, &str, &str); 6] = [
            (|w| &mut w.mockups, "Mockups", "Every product, colour and side"),
            (|w| &mut w.spin, "To share", "A page your friends can turn round, and a moving picture"),
            (|w| &mut w.prints, "Print files", "PNG at true size, 300 DPI"),
            (|w| &mut w.films, "Screen-print films", "A PDF with one page per ink"),
            (|w| &mut w.spec, "Spec sheet", "Sizes, positions and inks for the shop"),
            (|w| &mut w.patterns, "Patterns", "DXF, PDF, cutting layouts and 3D of garments you sewed"),
        ];
        let sewn = self.project.items.iter().any(|i| i.own.as_ref().is_some_and(|o| o.design.is_some()));
        ui.visuals_mut().indent_has_left_vline = false;
        for (field, name, about) in lines.into_iter().filter(|l| sewn || l.1 != "Patterns") {
            tick(ui, &look, field(&mut self.want), RichText::new(name).font(strong(15.0)));
            ui.indent(name, |ui| {
                ui.label(small(&look, about));
                if name == "Print files" {
                    // These are the only files that differ from one garment size to the next.
                    for i in self.project.items.iter().filter(|i| print::all_over(i).next().is_some()) {
                        let (what, size) = (i.product().name, &i.size);
                        ui.label(small(
                            &look,
                            format!("{what}: all-over pieces are cut for size {size}, the one on show"),
                        ));
                    }
                }
                if name == "Mockups" && self.want.mockups {
                    choose(ui, &look, &mut self.want.size, &[(1200, "1200 px"), (2000, "2000 px"), (4000, "4000 px")]);
                    let shapes = [(1.0, "Square"), (1.25, "Post"), (16.0 / 9.0, "Story")];
                    choose(ui, &look, &mut self.want.tall, &shapes);
                    tick(ui, &look, &mut self.want.photo, "Like a photo").on_hover_text(
                        "Soft studio light, real shadows and the weave of the cloth. Takes a second or two for each picture",
                    );
                    let worn = |i: &Item| match &i.own {
                        Some(o) => o.design.as_ref().is_some_and(|d| d.body.form == Form::Person),
                        None => matches!(i.product().id, "tee" | "long" | "crew" | "hoodie"),
                    };
                    if self.project.items.iter().any(worn) {
                        tick(ui, &look, &mut self.want.worn, "Worn by someone").on_hover_text(
                            "One more picture of every garment and colour. It is sewn and put on for that, which takes a while",
                        );
                    }
                    tick(ui, &look, &mut self.want.clear, "No background");
                }
            });
        }
        let w = &self.want;
        let any = w.mockups || w.spin || w.prints || w.films || w.spec;
        ui.add_enabled_ui(any, |ui| {
            if solid(ui, &look, "Export everything ticked").clicked() {
                self.start_export();
            }
        });
        ui.separator();
        let here = self.area().name.to_lowercase();
        let r = ui.add_enabled(
            self.has(&PHOTO) || self.has(&PHOTOSHOP),
            Button::new("Fill a PSD mockup…").frame_when_inactive(false),
        );
        let r = r.on_hover_text(format!("Puts the {here} print into a Photoshop mockup’s smart object"));
        if r.on_disabled_hover_text("This needs Photoshop, or PhotoCraft, which is free").clicked() {
            self.fill_psd();
        }
    }

    /// The range, as a plain list. A dot marks products that already carry art.
    fn catalogue(&mut self, ui: &mut Ui, full: Rect) {
        let at =
            Rect::from_min_max(full.min + vec2(24.0, TOP + 26.0), pos2(full.min.x + LEFT + 20.0, full.max.y - FOOT));
        ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            egui::ScrollArea::vertical().id_salt("catalogue").auto_shrink([false, true]).show(ui, |ui| {
                for p in PRODUCTS {
                    self.in_catalogue(ui, p);
                }
                self.own_products(ui);
            });
        });
    }

    pub fn in_catalogue(&mut self, ui: &mut Ui, p: &'static Product) {
        let on = self.product().id == p.id;
        let mut name = p.name.to_string();
        if name.chars().count() > 15 {
            name = name.chars().take(14).collect::<String>() + "…";
        }
        let r = word(ui, &self.look, &name, strong(19.0), on);
        let used = self.project.items.iter().any(|i| i.product == p.id && i.layers.iter().any(|l| !l.hidden));
        if used {
            super::stage::dot(ui, r.rect.left_center() - vec2(3.0, -1.0));
        }
        let about = if name == p.name { p.blank.to_string() } else { format!("{}. {}", p.name, p.blank) };
        if r.on_hover_text(about).clicked() {
            self.show_product(p);
        }
    }

    fn footer(&mut self, ui: &mut Ui, full: Rect, room: Rect) {
        let look = self.look;
        let product = self.product();
        // Sides of the product, under the product.
        if matches!(self.view, View::Worn | View::Flat) && product.areas.len() > 1 {
            let width: f32 = product.areas.iter().map(|a| a.name.len() as f32 * 7.2 + 16.0).sum();
            let at = Rect::from_center_size(pos2(room.center().x, full.max.y - 82.0), vec2(width, 30.0));
            ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for a in product.areas {
                    let on = self.area == a.name;
                    if word(ui, &look, a.name, if on { strong(15.0) } else { FontId::proportional(15.0) }, on).clicked()
                    {
                        self.face(a.name);
                        if self.selected.is_some_and(|i| self.item().layers.get(i).is_none_or(|l| l.area != a.name)) {
                            self.selected = None;
                        }
                    }
                }
            });
        }
        // The designer picks the cloth as well.
        if self.view != View::Designer {
            let at =
                Rect::from_min_max(pos2(full.min.x + 28.0, full.max.y - 58.0), pos2(room.max.x, full.max.y - 14.0));
            ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                let item = self.project.item_mut();
                let fits = ((at.width() * 0.44) / 37.0) as usize;
                for d in item.lineup.iter().take(fits.max(3)) {
                    if chip(ui, &look, d.rgb, 28.0, *d == item.color, &d.name).clicked() {
                        item.color = d.clone();
                    }
                }
                let more = item.lineup.len().saturating_sub(fits.max(3));
                let text = if more > 0 { format!("+{more} more") } else { "Colour wheel".into() };
                let mut r = wheel::opener(ui, &look, item.color.rgb, &text);
                // This moves along when a colour is added. Its panel must not, least of all while you drag in it.
                (r.id, r.interact_rect) = (egui::Id::unique("edit colours"), at);
                panel(&r, RectAlign::TOP_START, 292.0, |ui| self.colours(ui));
            });
        }
        {
            let sizes = if product.sizes.len() > 1 { product.sizes } else { &[] };
            let width: f32 = sizes.iter().map(|s| s.name.len() as f32 * 9.0 + 14.0).sum();
            let at = Rect::from_min_max(
                pos2(room.max.x - width - 100.0, full.max.y - 58.0),
                pos2(room.max.x, full.max.y - 14.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for s in sizes.iter().rev() {
                    let on = self.item().size == s.name;
                    let r = word(ui, &look, s.name, if on { strong(15.0) } else { FontId::proportional(15.0) }, on);
                    let l = self.settings.length();
                    let about = format!("{} wide, {} long. Prints keep their size.", l.text(s.width), l.text(s.length));
                    if r.on_hover_text(about).clicked() {
                        self.project.item_mut().size = s.name.into();
                    }
                }
                ui.add_space(14.0);
                let n = platen::order::pieces(self.item());
                let text = if n > 0 { format!("Order: {n}") } else { "Order…".into() };
                let r = word(ui, &look, &text, FontId::proportional(15.0), n > 0);
                let wide = 128.0 + product.sizes.len() as f32 * 47.0;
                panel(&r, RectAlign::TOP_END, wide.max(330.0), |ui| self.order_panel(ui));
            });
        }
    }

    /// Which colours it is sold in.
    fn colours(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let product = self.product();
        let title = if product.is_cloth() { "Garment colours" } else { "Colours" };
        ui.label(RichText::new(title).font(strong(16.0)));
        ui.label(small(&look, "Pick every colour you will sell."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for c in product.colors {
                let dye = Dye::from(c);
                let on = self.item().lineup.contains(&dye);
                if chip(ui, &look, c.rgb, 30.0, on, c.name).clicked() {
                    self.toggle(dye);
                }
            }
            let own: Vec<Dye> = self.item().lineup.iter().filter(|d| self.own(d)).cloned().collect();
            for d in own {
                if chip(ui, &look, d.rgb, 30.0, true, &d.name).clicked() {
                    self.project.item_mut().color = d;
                }
            }
        });
        ui.add_space(2.0);
        let own = self.own(&self.item().color);
        ui.label(small(&look, if own { "Mixing your own colour" } else { "Or mix your own" }));
        let mut c = self.item().color.rgb;
        let mut mixed = wheel::wheel(ui, &look, &mut c);
        ui.horizontal(|ui| {
            mixed |= wheel::code(ui, &mut c);
            if own && ui.button("Mix another").clicked() {
                self.mix(wheel::turned(c, 0.12), true);
            }
            if own && ui.button("Remove").clicked() {
                self.toggle(self.item().color.clone());
            }
        });
        if mixed {
            self.mix(c, false);
        }
    }

    /// Whether a colour was mixed here, rather than picked from the product's own.
    fn own(&self, dye: &Dye) -> bool {
        !self.product().colors.iter().any(|c| Dye::from(c) == *dye)
    }

    /// Give the product a mixed colour, at once on screen. One mixed before changes, unless it is to be `another`.
    fn mix(&mut self, rgb: [u8; 3], another: bool) {
        let old = self.item().color.clone();
        let change = self.own(&old) && !another;
        // Artwork that depends on the garment's colour stays up while it is prepared for the new one.
        let which = self.project.current;
        let here = |k: &(usize, usize, [u8; 3])| k.0 == which && k.2 == old.rgb;
        let up: Vec<_> = self.looks.iter().filter(|(k, _)| here(k)).map(|(k, v)| ((k.0, k.1, rgb), *v)).collect();
        self.looks.retain(|k, _| !(change && here(k)));
        self.looks.extend(up);
        let dye = Dye { name: look::hex(rgb), rgb, heather: false };
        let item = self.project.item_mut();
        match item.lineup.iter().position(|d| change && *d == old) {
            Some(i) => item.lineup[i] = dye.clone(),
            None if item.lineup.contains(&dye) => {}
            None => item.lineup.push(dye.clone()),
        }
        item.color = dye;
    }

    fn toggle(&mut self, dye: Dye) {
        let item = self.project.item_mut();
        match item.lineup.iter().position(|d| *d == dye) {
            Some(i) if item.lineup.len() > 1 => {
                item.lineup.remove(i);
                if item.color == dye {
                    item.color = item.lineup[0].clone();
                }
            }
            Some(_) => {}
            None => {
                item.lineup.push(dye.clone());
                item.color = dye;
            }
        }
    }
}
