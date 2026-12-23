//! Products people add themselves: bringing in a model, then its name, its real size and where it takes print.

use super::home::Length;
use super::look::{self, Look, choose, small, solid, strong, word};
use super::pattern::Start;
use super::{App, Msg, View, home};
use eframe::egui::{self, Align, Button, DragValue, FontId, Layout, RichText, TextEdit, Ui, vec2};
use platen::own::{self, HEIGHTS, SIDES, STRETCHED, Side, Spot, Surface, Up};
use platen::project::Item;
use platen::sculta::{self, Sculta};
use platen::study::Level;
use std::path::PathBuf;

/// Working a product out again takes a moment, so a number only counts once you let go of it.
pub fn measure(ui: &mut Ui, look: &Look, name: &str, unit: Length, cm: f32, (least, most): (f32, f32)) -> Option<f32> {
    let id = ui.scope_id().with(name);
    let mut v = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(cm / unit.per);
    let r = ui
        .vertical(|ui| {
            ui.set_width(84.0);
            let label = ui.label(small(look, name)).id;
            let d = DragValue::new(&mut v).speed(0.1 / unit.per).range(least / unit.per..=most / unit.per);
            let d = d.suffix(format!(" {}", unit.unit)).max_decimals(2).min_decimals(1);
            ui.add_sized(vec2(84.0, 28.0), d).labelled_by(label)
        })
        .inner;
    if r.dragged() || r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|d| d.remove::<f32>(id));
    ((v * unit.per - cm).abs() > 0.004).then_some(v * unit.per)
}

/// Text that counts once you are done typing it.
pub fn naming(ui: &mut Ui, label: &str, now: &str, width: f32) -> Option<String> {
    let id = ui.scope_id().with(label);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.into());
    let r = ui.add(TextEdit::singleline(&mut text).char_limit(60).desired_width(width).margin(vec2(8.0, 6.0)));
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(label));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    (text != now).then_some(text)
}

/// What is on its way between the person, an AI chat and Sculta.
#[derive(Default)]
pub struct Recipes {
    wish: String,
    /// Why the last one could not be built.
    trouble: Option<String>,
    /// The panel closes while something is built. This brings it back.
    reopen: bool,
    getting: bool,
}

const WISH: &str = "What it is, and how large";

impl App {
    /// Ask for a 3D model without holding up the window.
    fn pick_model(&self) {
        let (post, spot) = (self.post.clone(), self.spot());
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new().set_title("Choose a 3D model");
            let d = d.add_filter("3D model", &["glb", "gltf", "sculta"]);
            if let Some(path) = d.pick_file() {
                post.send(Msg::Picked { paths: vec![path], spot });
            }
        });
    }

    fn pick_pattern(&self) {
        let (post, spot) = (self.post.clone(), self.spot());
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new().set_title("Choose a pattern").add_filter("Pattern", &["dxf"]);
            if let Some(path) = d.pick_file() {
                post.send(Msg::Picked { paths: vec![path], spot });
            }
        });
    }

    /// Make a product of a 3D model. Shading it takes a few seconds.
    pub fn bring(&mut self, path: PathBuf, project: PathBuf) {
        if sculta::readable(&path) {
            return match std::fs::read_to_string(&path) {
                Ok(recipe) => self.build(recipe, &path.file_stem().unwrap_or_default().to_string_lossy()),
                Err(e) => self.fail(format!("{}: {e}", path.display())),
            };
        }
        self.bringing += 1;
        self.post.later(move || Msg::Brought { own: own::import(&project, &path), project });
    }

    pub fn brought(&mut self, own: Result<own::Own, String>, project: &std::path::Path) {
        self.bringing -= 1;
        match own {
            Err(e) => self.fail(e),
            Ok(own) if project == self.dir => {
                let art = &self.art;
                let seen =
                    |f: &str| art.get(f).and_then(|s| s.art.as_ref()).map_or([0.0, 0.0, 1.0, 1.0], |a| a.study.visible);
                let sewn = own.design.is_some();
                self.project.add(Item::own(own), seen);
                if sewn { self.open_pattern() } else { self.enter_setup() }
            }
            Ok(_) => {} // the person has moved on to another project
        }
    }

    /// A chat's answer may be pasted anywhere but in a text field.
    pub fn paste_recipe(&mut self, ui: &Ui) {
        let wish = egui::Id::unique(WISH);
        let typing = ui.ctx().text_edit_focused();
        if typing && ui.ctx().memory(|m| m.focused()) != Some(wish) {
            return;
        }
        let found = ui.input_mut(|i| {
            let text = |e: &egui::Event| if let egui::Event::Paste(t) = e { sculta::recipe(t) } else { None };
            let n = i.events.iter().position(|e| text(e).is_some())?;
            text(&i.events.remove(n))
        });
        if let Some(recipe) = found {
            let name = sculta::name(&recipe).unwrap_or("My product").to_string();
            self.build(recipe, &name);
        } else if !typing && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
            self.fail("There is no recipe in what you copied, and no picture".into());
        }
    }

    /// Build a recipe: a new shape for the product being set up, if that came from one, or else a new product.
    fn build(&mut self, recipe: String, name: &str) {
        let Some(sculta) = Sculta::find(&home::tools()) else {
            return self.fail("Recipes need Sculta, a free program. “Add your own…” gets it for you".into());
        };
        let old = Some(&self.item().product).filter(|id| self.setup && own::recipe(&self.dir, id).is_some()).cloned();
        let (project, name) = (self.dir.clone(), name.to_string());
        (self.recipes.trouble, self.toast, self.bringing) = (None, None, self.bringing + 1);
        self.post.later(move || Msg::Built { own: own::build(&project, &name, &recipe, &sculta), project, old });
    }

    pub fn built(&mut self, own: Result<own::Own, String>, project: &std::path::Path, old: Option<String>) {
        let at = old.and_then(|old| self.project.items.iter().position(|i| i.product == old));
        match (own, at) {
            (Err(e), _) => {
                self.bringing -= 1;
                (self.recipes.trouble, self.recipes.reopen) = (Some(e), at.is_none());
            }
            // shortcut: earlier shapes stay in the products folder, as undo needs them; sweep it when folders grow.
            (Ok(own), Some(n)) if project == self.dir => {
                self.bringing -= 1;
                self.project.items[n].reshape(own);
                self.looks.clear(); // a layer may have gone with its area, and they are known by their number
                self.face(self.area().name);
            }
            (own, _) => self.brought(own, project),
        }
    }

    pub fn got_sculta(&mut self, done: Result<(), String>) {
        self.recipes.getting = false;
        if let Err(e) = done {
            self.fail(e);
        }
    }

    /// Have a chat write a recipe: what to ask it, and where its answer goes.
    fn recipes(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        ui.reset_style(); // a menu's buttons look like text
        ui.label(RichText::new("No model? Describe it").font(strong(15.0)));
        let Some(sculta) = Sculta::find(&home::tools()) else {
            ui.label("An AI chat you already use writes a recipe, and Sculta, a free program, builds it here.");
            if self.recipes.getting {
                ui.label(small(&look, "Getting Sculta…"));
            } else if ui.button("Get Sculta").clicked() {
                self.recipes.getting = true;
                let (post, tools) = (self.post.clone(), home::tools());
                std::thread::spawn(move || post.send(Msg::GotSculta(Sculta::get(&tools).map(|_| ()))));
            }
            ui.label(small(&look, "3 MB, from its makers on GitHub."));
            ui.hyperlink_to(RichText::new("What is Sculta?").underline(), sculta::SITE);
            return;
        };
        let label = ui.label(small(&look, WISH)).id;
        let text = TextEdit::multiline(&mut self.recipes.wish).id(egui::Id::unique(WISH)).char_limit(2000);
        let text = text.hint_text("A steel water bottle, 24 cm tall and 7 cm wide").desired_rows(2);
        ui.add(text.desired_width(f32::INFINITY).margin(vec2(8.0, 6.0))).labelled_by(label);
        ui.add_enabled_ui(!self.recipes.wish.trim().is_empty(), |ui| {
            if ui.button("Copy what to ask").clicked() {
                match sculta.ask(&self.recipes.wish) {
                    Ok(text) => {
                        ui.ctx().copy_text(text);
                        self.say("Copied. Paste it into any AI chat, then copy its answer.".into(), None);
                    }
                    Err(e) => self.fail(e),
                }
            }
        });
        if ui.button("Paste its answer").clicked() {
            self.setup = false; // it is for a new product
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        self.trouble(ui);
    }

    fn trouble(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let Some(why) = &self.recipes.trouble else { return };
        ui.horizontal_top(|ui| {
            look::mark(ui, &look, Level::Warn);
            let short: String = why.chars().take(200).collect();
            ui.add(egui::Label::new(small(&look, format!("It could not be built: {short}"))).wrap());
        });
        if ui.button("Copy what to tell the chat").clicked() {
            ui.ctx().copy_text(format!(
                "Sculta could not build that:\n\n{why}\n\nAnswer with the whole recipe, corrected."
            ));
            self.say("Copied. Paste it into the chat, then copy its new answer.".into(), None);
        }
    }

    pub fn enter_setup(&mut self) {
        (self.selected, self.view, self.setup) = (None, View::Worn, true);
        self.face(self.area().name);
    }

    /// The end of the catalogue: your own, and how to add more.
    pub fn own_products(&mut self, ui: &mut Ui) {
        let look = self.look;
        let all: Vec<_> = self.project.items.iter().filter(|i| i.own.is_some()).map(Item::product).collect();
        for p in all {
            self.in_catalogue(ui, p);
        }
        ui.add_space(6.0);
        if self.bringing > 0 {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(small(&look, "Adding your product…"));
            });
            return;
        }
        let r = word(ui, &look, "Add your own…", FontId::proportional(15.0), false);
        if std::mem::take(&mut self.recipes.reopen) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r));
        }
        super::bars::panel(&r, egui::RectAlign::RIGHT_START, 290.0, |ui| {
            let look = self.look.on_tag();
            ui.label(RichText::new("Sew a garment").font(strong(16.0)));
            ui.label("Start from a pattern and change anything: every piece, seam, cloth and size.");
            let mut start = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.spacing_mut().button_padding.x = 8.0;
                for name in platen::sew::blocks::ALL {
                    if ui.add(Button::new(RichText::new(*name).size(14.0))).clicked() {
                        start = Some(Start::Block(name));
                    }
                }
                if ui.add(Button::new(RichText::new("Empty table").size(14.0))).clicked() {
                    start = Some(Start::Blank);
                }
            });
            if ui.button("Open a pattern file…").clicked() {
                self.pick_pattern();
                ui.close();
            }
            ui.label(small(
                &look,
                "A DXF (AAMA or ASTM), which pattern programs can save. You can also drop it on the window.",
            ));
            if let Some(start) = start {
                self.tailor(start);
                ui.close();
            }
            ui.add_space(6.0);
            ui.separator();
            ui.label(RichText::new("Or add a solid product").font(strong(16.0)));
            ui.label("A bottle, a phone case, a box: anything solid, from a 3D model of it.");
            if solid(ui, &look, "Choose a 3D model…").clicked() {
                self.pick_model();
                ui.close();
            }
            ui.label(small(&look, "A GLB or glTF file. You can also drop it on the window."));
            ui.add_space(6.0);
            self.recipes(ui);
        });
    }

    /// Someone pressed the product: the print goes there.
    pub fn mark(&mut self, at: glam::Vec3) {
        let item = self.project.item();
        let Some(own) = &item.own else { return };
        let Some(mut spot) = own.press(at) else { return };
        let now = self.area().size(false);
        if now.cmple(spot.size.into()).all() {
            spot.size = now.into(); // it fits there as it is
        }
        self.put(Some(self.area), spot);
    }

    /// Move a print area, or add one, and go on with that one.
    fn put(&mut self, old: Option<&str>, spot: Spot) {
        let name = self.project.item_mut().put_area(old, spot);
        self.area = self.product().area(&name).map_or("", |a| a.name);
    }

    /// The tag while a product is being set up.
    pub fn set_up(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let Some(own) = self.item().own.clone() else { return };
        let unit = self.settings.length();
        let which = self.project.current;
        // What is half typed belongs to this product and no other.
        ui.push_id(self.product().id, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Your product").font(strong(22.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if solid(ui, &look, "Done").clicked() {
                        self.setup = false;
                    }
                });
            });
            if let Some(name) = naming(ui, "Product name", &own.name, f32::INFINITY) {
                let name = self.project.free_product(&name, which);
                self.project.item_mut().alter(|o| o.name = name);
            }

            ui.add_space(6.0);
            ui.label(RichText::new("How large is it really?").font(strong(15.0)));
            let of = if own.sizes.len() > 1 { format!(" in size {}", own.sizes[0].0) } else { String::new() };
            ui.label(small(&look, format!("Measure one side of the real thing{of}. The others follow.")));
            let have = own.measures();
            ui.horizontal(|ui| {
                for (name, cm) in [("Width", have.x), ("Height", have.y), ("Depth", have.z)] {
                    if let Some(to) = measure(ui, &look, name, unit, cm, HEIGHTS) {
                        self.project.item_mut().grow(to / cm);
                    }
                }
            });
            if ui.button("Stand it another way").clicked() {
                let now = Up::ALL.iter().position(|u| u.0 == own.up).unwrap_or(0);
                self.project.item_mut().alter(|o| o.stand(Up::ALL[(now + 1) % Up::ALL.len()].0));
                self.face(self.product().areas[0].name);
            }

            if own::recipe(&self.dir, &self.item().product).is_some() {
                ui.add_space(6.0);
                ui.label(RichText::new("Shape").font(strong(15.0)));
                ui.label(small(&look, "Tell the chat what to change, and copy its answer. Your artwork stays on."));
                if self.bringing > 0 {
                    ui.label(small(&look, "Building…"));
                } else if ui.button("Paste its new recipe").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                }
                self.trouble(ui);
            }

            ui.add_space(6.0);
            ui.label(RichText::new("Surface").font(strong(15.0)));
            let mut surface = own.surface;
            if choose(ui, &look, &mut surface, &Surface::ALL) {
                self.project.item_mut().alter(|o| o.surface = surface);
            }

            ui.add_space(6.0);
            self.print_areas(ui, &own, unit);
            ui.add_space(6.0);
            self.sizes(ui, &own, unit);

            ui.add_space(8.0);
            if ui.button("Remove this product").clicked() {
                self.project.remove(which);
                self.setup = false;
                self.looks.clear(); // they are known by their number
                self.face(self.area().name);
                self.say("Removed. Undo brings it back.".into(), None);
            }
        });
    }

    fn print_areas(&mut self, ui: &mut Ui, own: &own::Own, unit: Length) {
        let look = self.look.on_tag();
        let area = self.area();
        ui.label(RichText::new("Where it is printed").font(strong(15.0)));
        ui.label(small(&look, "Press the product where the middle of the print goes."));
        let mut current = area.name;
        let names: Vec<(&str, &str)> = self.product().areas.iter().map(|a| (a.name, a.name)).collect();
        if names.len() > 1 && choose(ui, &look, &mut current, &names) {
            self.face(current);
            return;
        }
        let Some(spot) = own.areas.iter().find(|a| a.name == area.name) else { return };
        ui.horizontal(|ui| {
            for (n, name) in ["Print width", "Print height"].into_iter().enumerate() {
                if let Some(to) = measure(ui, &look, name, unit, spot.size[n], SIDES) {
                    let mut size = spot.size;
                    size[n] = to;
                    self.put(Some(area.name), Spot { size, ..spot.clone() });
                }
            }
        });
        for (bad, text) in [
            (area.stretch > STRETCHED, "The surface curves both ways here. A smaller area bends the print less."),
            (area.cover < 0.98, "Part of this area hangs over an edge or a hole. Make it smaller, or move it."),
        ] {
            if bad {
                ui.horizontal_top(|ui| {
                    look::mark(ui, &look, Level::Warn);
                    ui.add(egui::Label::new(small(&look, text)).wrap());
                });
            }
        }
        if own.areas.len() > 1 && ui.button("Do not print here").clicked() {
            self.project.item_mut().alter(|o| o.areas.retain(|a| a.name != area.name));
            self.face(self.product().areas[0].name);
        }
        let more: Vec<_> = Side::ALL.iter().filter(|s| own.areas.iter().all(|a| a.name != s.1)).collect();
        if own.areas.len() == own::PANELS.len() || more.is_empty() {
            return;
        }
        ui.label(small(&look, "Also print on the"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.spacing_mut().button_padding.x = 8.0;
            for (side, name) in more {
                let name = name.to_lowercase();
                if ui.add(Button::new(RichText::new(&name).size(14.0))).clicked() {
                    match own.suggest(*side) {
                        Some(to) => {
                            self.put(None, to);
                            self.face(self.area);
                        }
                        None => self.fail(format!("There is nowhere to print on the {name}")),
                    }
                }
            }
        });
    }

    fn sizes(&mut self, ui: &mut Ui, own: &own::Own, unit: Length) {
        let look = self.look.on_tag();
        ui.label(RichText::new("Sizes").font(strong(15.0)));
        if own.sizes.len() > 1 {
            for (n, (name, high)) in own.sizes.iter().enumerate() {
                ui.push_id(n, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(to) = naming(ui, &format!("Name of size {}", n + 1), name, 72.0) {
                            let others = |t: &str| own.sizes.iter().enumerate().any(|(i, s)| i != n && s.0 == t);
                            let to = own::free(if to.trim().is_empty() { name } else { to.trim() }, others);
                            self.project.item_mut().alter(|o| o.sizes[n].0 = to);
                        }
                        // They stay in order, or the row you are dragging would jump.
                        let least = if n == 0 { HEIGHTS.0 } else { own.sizes[n - 1].1 };
                        let most = own.sizes.get(n + 1).map_or(HEIGHTS.1, |s| s.1);
                        if let Some(to) = measure(ui, &look, "cm high", unit, *high, (least, most)) {
                            self.project.item_mut().alter(|o| o.sizes[n].1 = to);
                        }
                        if word(ui, &look, "Remove", FontId::proportional(14.0), false).clicked() {
                            self.project.item_mut().alter(|o| _ = o.sizes.remove(n));
                        }
                    });
                });
            }
        }
        if own.sizes.len() < 8 && ui.button("Add a larger size").clicked() {
            self.project.item_mut().alter(|o| {
                if let [one] = &mut o.sizes[..]
                    && one.0 == own::ONE_SIZE
                {
                    one.0 = "Size 1".into();
                }
                let name = own::free(&format!("Size {}", o.sizes.len() + 1), |t| o.sizes.iter().any(|s| s.0 == t));
                let high = o.sizes.last().map_or(20.0, |s| s.1) * 1.25;
                o.sizes.push((name, high.min(HEIGHTS.1)));
            });
        }
    }
}
