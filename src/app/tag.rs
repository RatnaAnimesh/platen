//! The swing tag: what is printed here, how, and whether it will come out right.

use super::bars::{TAG, panel};
use super::look::{self, Look, chip, choose, mark, small, solid, strong, tick, word};
use super::pattern::Start;
use super::{App, LinkState, View, wheel};
use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, DragValue, FontId, Layout, Rect, RectAlign, RichText, Sense, Shape,
    Stroke, Ui, UiBuilder, pos2, vec2,
};
use platen::link::{self, Editor, ILLUSTRATOR, PHOTO, PHOTOSHOP, SITE, VECTOR};
use platen::prep::Edges;
use platen::products::Method;
use platen::project::{Layer, WIDEST, presets};
use platen::study::{self, Level};
use platen::{designer, export};
use std::path::Path;

/// Cut corners and an eyelet, like the tag on a new shirt.
fn cardboard(ui: &Ui, look: &Look, rect: Rect) {
    const CUT: f32 = 30.0;
    let (a, b) = (rect.min, rect.max);
    let shape = |d: f32| {
        vec![
            pos2(a.x + CUT, a.y + d),
            pos2(b.x - CUT, a.y + d),
            pos2(b.x, a.y + CUT + d),
            pos2(b.x, b.y - 5.0 + d),
            pos2(b.x - 5.0, b.y + d),
            pos2(a.x + 5.0, b.y + d),
            pos2(a.x, b.y - 5.0 + d),
            pos2(a.x, a.y + CUT + d),
        ]
    };
    let p = ui.painter();
    for (d, dark) in [(5.0, 9), (3.0, 12), (1.5, 16)] {
        p.add(Shape::convex_polygon(shape(d), Color32::from_black_alpha(dark), Stroke::NONE));
    }
    p.add(Shape::convex_polygon(shape(0.0), look.tag, Stroke::NONE));
    let eye = pos2(rect.center().x, a.y + 19.0);
    p.circle_filled(eye, 7.0, look.paper);
    p.circle_stroke(eye, 8.5, Stroke::new(2.5, look.line));
}

impl App {
    pub fn tag(&mut self, ui: &mut Ui, full: Rect) {
        let paper = self.look;
        let most = full.max.y - 24.0 - (full.min.y + 62.0);
        let id = ui.scope_id().with("tag height");
        let known = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(most);
        let tall = known.min(most);
        let rect = Rect::from_min_size(pos2(full.max.x - TAG - 24.0, full.min.y + 62.0), vec2(TAG, tall));
        cardboard(ui, &paper, rect);
        // The garment must not turn when the tag is dragged across.
        ui.interact(rect, ui.scope_id().with("tag"), Sense::click_and_drag());
        let inner = Rect::from_min_max(rect.min + vec2(20.0, 40.0), rect.max - vec2(14.0, 12.0));
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            let out = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(TAG - 42.0);
                match self.selected.filter(|i| *i < self.item().layers.len()) {
                    _ if self.view == View::Pattern => self.pattern_tag(ui),
                    _ if self.view == View::Designer && self.shelf.open => self.album_tag(ui),
                    _ if self.view == View::Designer => self.designer_tag(ui),
                    Some(n) => self.artwork(ui, n),
                    None if self.setup && self.item().own.is_some() => self.set_up(ui),
                    None => self.place_tag(ui),
                }
                ui.add_space(6.0);
            });
            let want = out.content_size.y + 54.0;
            if (want - known).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(id, want));
                ui.ctx().request_repaint();
            }
        });
    }

    /// Nothing chosen: what is on this side, and ways to put something there.
    fn place_tag(&mut self, ui: &mut Ui) {
        let look = self.look.on_tag();
        let area = self.area();
        ui.label(RichText::new(area.name).font(strong(22.0)));
        let l = self.settings.length();
        let room = area.size(self.item().large);
        ui.label(small(&look, format!("Prints up to {} × {}", l.number(room.x), l.text(room.y))));
        if area.sizes.len() > 1 {
            let mut large = self.item().large;
            if tick(ui, &look, &mut large, "Printer takes oversize prints").changed() {
                self.project.item_mut().large = large;
            }
        }
        ui.add_space(6.0);
        let here: Vec<usize> =
            self.item().layers.iter().enumerate().filter(|(_, l)| l.area == area.name).map(|(n, _)| n).collect();
        for n in &here {
            let layer = self.item().layers[*n].clone();
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
            let name = self.called(&layer.file);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, format!("Edit {name}")));
            let hot = r.hovered() || r.has_focus();
            ui.painter().rect_filled(rect, CornerRadius::same(6), if hot { look.line } else { look.wash });
            self.thumb(ui, &layer, Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(40.0, 40.0)));
            let p = ui.painter().with_clip_rect(rect.shrink(6.0));
            p.text(rect.min + vec2(56.0, 9.0), egui::Align2::LEFT_TOP, &name, strong(15.0), look.ink);
            let about = if layer.hidden { "Hidden" } else { layer.method.name() };
            p.text(rect.min + vec2(56.0, 28.0), egui::Align2::LEFT_TOP, about, FontId::proportional(13.0), look.soft);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.select(Some(*n));
            }
        }
        if here.is_empty() {
            ui.label("Nothing printed here yet. Drop artwork on the product, paste it, or start something new.");
            ui.add_space(4.0);
        }
        if solid(ui, &look, "Add artwork…").clicked() {
            self.pick("Add artwork", self.spot());
        }
        if ui.button("Write words…").clicked() {
            self.write();
        }
        if designer::suits(self.item()) && ui.button("Design one for me…").clicked() {
            self.open_designer();
        }
        if self.design().is_some() {
            if ui.button("Change its pattern…").clicked() {
                self.open_pattern();
            }
        } else if self.item().own.is_some() {
            if ui.button("Size and print areas…").clicked() {
                self.enter_setup();
            }
        } else if let Some(name) = platen::sew::blocks::of(self.product().id)
            && self.bringing == 0
        {
            let r = ui.button("Change its pattern…");
            if r.on_hover_text("Adds a copy that is yours, with the artwork that is on this one").clicked() {
                self.tailor(Start::Block(name));
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Draw something new").font(strong(15.0)));
        ui.label(small(&look, "Opens a blank page exactly this size. What you draw shows here as you work."));
        for (what, free, adobe) in
            [("Shapes and lettering", &VECTOR, &ILLUSTRATOR), ("Painting and photos", &PHOTO, &PHOTOSHOP)]
        {
            for e in [free, adobe].into_iter().filter(|e| self.offers(e)).collect::<Vec<_>>() {
                let button = Button::new(format!("{what} in {}", e.name));
                if ui.add(button.min_size(vec2(ui.available_width(), 32.0))).clicked() {
                    self.create(e);
                }
            }
            if !self.offers(free) && !self.offers(adobe) {
                self.missing(ui, free);
            }
        }
    }

    pub fn missing(&mut self, ui: &mut Ui, e: &'static Editor) {
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(RichText::new(format!("Get {}, it is free", e.name)).underline(), SITE);
            if ui.link(RichText::new("or locate it").underline()).clicked() {
                self.pick_editor(e);
            }
        });
    }

    fn thumb(&self, ui: &Ui, l: &Layer, rect: Rect) {
        let item = self.item();
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), look::rgb(item.ground(&item.color)));
        let Some((t, seen)) =
            self.art.get(&l.file).and_then(|s| Some((s.thumb.as_ref()?, s.art.as_ref()?.study.visible)))
        else {
            return;
        };
        let mut uv = Rect::from_min_max(pos2(seen[0], seen[1]), pos2(seen[2], seen[3]));
        let size = t.resolution_vec2() * uv.size();
        if l.flip {
            (uv.min.x, uv.max.x) = (uv.max.x, uv.min.x);
        }
        let fit = rect.shrink(rect.height() * 0.07);
        let k = (fit.width() / size.x).min(fit.height() / size.y);
        p.image(t.id(), Rect::from_center_size(rect.center(), size * k), uv, Color32::WHITE);
    }

    fn artwork(&mut self, ui: &mut Ui, n: usize) {
        let look = self.look.on_tag();
        let layer = self.item().layers[n].clone();
        let area = self.area();
        let path = Path::new(&layer.file);
        let editors: Vec<_> = link::editors_for(path).filter(|e| self.offers(e)).collect();
        ui.horizontal(|ui| {
            ui.set_height(28.0);
            if word(ui, &look, area.name, FontId::proportional(14.5), false)
                .on_hover_text("Everything on this side")
                .clicked()
            {
                self.selected = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = word(ui, &look, "More", FontId::proportional(14.5), false);
                panel(&r, RectAlign::BOTTOM_END, 190.0, |ui| {
                    let wide = |t: &str| {
                        Button::new(t.to_string()).frame_when_inactive(false).min_size(vec2(190.0, 28.0)).right_text("")
                    };
                    if self.project.words.contains_key(&layer.file) {
                        let r = ui.add(wide("Turn into a drawing"));
                        if r.on_hover_text("To change its letters one by one. They can no longer be typed").clicked() {
                            self.project.words.remove(&layer.file);
                            ui.close();
                        }
                    }
                    if ui.add(wide("Replace file…")).clicked() {
                        let spot = super::Spot { replace: Some(n), ..self.spot() };
                        self.pick("Replace artwork", spot);
                        ui.close();
                    }
                    if ui.add(wide("Duplicate")).clicked() {
                        self.again(n, area);
                        ui.close();
                    }
                    if !self.item().all_over(&layer) {
                        for a in self.product().areas.iter().filter(|a| a.name != area.name) {
                            if ui.add(wide(&format!("Also on the {}", a.name.to_lowercase()))).clicked() {
                                self.again(n, a);
                                ui.close();
                            }
                        }
                    }
                    if ui.add(wide("Mirror")).clicked() {
                        let seen = self.seen(&layer);
                        self.project.item_mut().layers[n].mirror(seen);
                        ui.close();
                    }
                    if ui.add(wide(if layer.hidden { "Show" } else { "Hide" })).clicked() {
                        self.project.item_mut().layers[n].hidden = !layer.hidden;
                        ui.close();
                    }
                    if self.item().layers.len() > 1 && ui.add(wide("Print on top")).clicked() {
                        let l = self.project.item_mut().layers.remove(n);
                        self.project.item_mut().layers.push(l);
                        self.looks.clear();
                        self.selected = Some(self.item().layers.len() - 1);
                        ui.close();
                    }
                    if ui.add(wide("Remove")).clicked() {
                        self.remove(n);
                        ui.close();
                    }
                });
            });
        });
        if n >= self.item().layers.len() || self.selected != Some(n) {
            return; // just removed or moved
        }

        let words = self.project.words.contains_key(&layer.file);
        if words {
            self.lettering(ui, &layer.file);
        } else {
            self.source(ui, &layer, &editors);
        }
        let layer = self.item().layers[n].clone(); // typing changes how wide it is
        if let Some(e) = self.art.get(&layer.file).and_then(|s| s.error.clone()) {
            ui.horizontal_top(|ui| {
                mark(ui, &look, Level::Stop);
                ui.add(egui::Label::new(e).wrap());
            });
        }
        let Some(known) = self.known(&layer.file).cloned() else {
            if self.art.get(&layer.file).is_some_and(|s| s.loading) {
                ui.label(small(&look, "Opening the artwork…"));
            }
            return;
        };

        if known.study.plain.is_some() && !self.item().all_over(&layer) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                mark(ui, &look, Level::Warn);
                ui.vertical(|ui| {
                    ui.label("It will print as a box");
                    ui.add(egui::Label::new(small(&look, "The plain background is part of the picture.")).wrap());
                    ui.horizontal_wrapped(|ui| {
                        let one = ui.button("Remove it").on_hover_text("Up to the edge of the drawing");
                        let all = ui.button("Holes too").on_hover_text("Also inside it, as in the middle of an O");
                        if one.clicked() || all.clicked() {
                            self.cut_out(&layer.file, all.clicked());
                        }
                    });
                });
            });
        }
        let mut l = layer.clone();
        ui.add_space(5.0);
        self.checks(ui, &mut l, &known.study);
        ui.add_space(8.0);
        let wrap = self.placing(ui, &mut l, known.study.visible);
        ui.add_space(8.0);
        self.printing(ui, &mut l);
        if l != layer {
            self.project.item_mut().layers[n] = l;
        }
        if wrap {
            self.project.item_mut().wrap(n, known.study.visible);
            self.looks.clear(); // it may have gained a layer, and they are known by their number
        }
    }

    /// What a drawing is and where it can be changed.
    fn source(&mut self, ui: &mut Ui, layer: &Layer, editors: &[&'static Editor]) {
        let look = self.look.on_tag();
        let path = Path::new(&layer.file);
        let state = editors.iter().find_map(|e| self.links.get(e.name)).map(|l| l.1);
        let draft = self.art.get(&layer.file).is_some_and(|s| s.draft.is_some());
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
            self.thumb(ui, layer, rect);
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.add(egui::Label::new(RichText::new(stem(&layer.file)).font(strong(17.0))).truncate());
                for e in editors {
                    if ui.button(format!("Edit in {}", e.name)).clicked() {
                        self.edit(e, &layer.file);
                    }
                }
            });
        });
        if editors.is_empty() {
            self.missing(ui, link::editor_for(path));
        }
        let note = match state {
            Some(LinkState::Opening) => Some("Opening…"),
            Some(LinkState::Live) if draft => Some("Showing your unsaved changes."),
            Some(LinkState::Live) => Some("Linked. Changes show here as you make them."),
            Some(LinkState::OnSave) => Some("Changes show here when you save."),
            None => None,
        };
        if let Some(t) = note {
            ui.label(small(&look, t));
        }
    }

    /// Words go by what they say, and everything else by the name of its file.
    fn called(&self, file: &str) -> String {
        self.project.words.get(file).map_or_else(|| stem(file), |w| w.title().into())
    }

    /// Returns whether to print it over the whole garment, which takes more than this layer.
    fn placing(&mut self, ui: &mut Ui, l: &mut Layer, seen: [f32; 4]) -> bool {
        let look = self.look.on_tag();
        ui.label(RichText::new("Placement").font(strong(15.0)));
        let (area, item) = (self.area(), self.item().clone());
        let spots = presets(&item, area);
        let mut wrap = false;
        if !spots.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.spacing_mut().button_padding.x = 8.0;
                for p in spots {
                    if ui.add(Button::new(RichText::new(p.0).size(14.0))).clicked() {
                        l.go_to(seen, area.size(item.large), p);
                    }
                }
                if item.product().methods.contains(&Method::AllOver) {
                    wrap = ui.add(Button::new(RichText::new("Whole garment").size(14.0))).clicked();
                }
            });
        }
        let unit = self.settings.length();
        let drawn = l.drawn(seen);
        let top = area.top * item.scale();
        let (c, half, _) = l.outline(seen, top);
        let collar = export::collar(item.product(), area).filter(|_| !area.inside).map(|y| y * item.scale().y);
        let from = collar.unwrap_or(top.y);
        let field = |ui: &mut Ui, name: &str, cm: f32, step: f32| -> Option<f32> {
            let mut v = cm / unit.per;
            let before = v;
            ui.vertical(|ui| {
                ui.set_width(118.0);
                ui.label(small(&look, name));
                let d = DragValue::new(&mut v)
                    .speed(step / unit.per)
                    .suffix(format!(" {}", unit.unit))
                    .max_decimals(2)
                    .min_decimals(1);
                ui.add_sized(vec2(118.0, 28.0), d);
            });
            (v != before).then_some(v * unit.per)
        };
        ui.horizontal(|ui| {
            if let Some(w) = field(ui, "Width", drawn.x, 0.1) {
                let k = w.clamp(0.5, WIDEST) / drawn.x;
                let (mid, up) = (c - top, half.y);
                l.width *= k;
                l.align(seen, glam::vec2(mid.x, -(mid.y + up)));
            }
            if let Some(h) = field(ui, "Height", drawn.y, 0.1) {
                let (mid, up) = (c - top, half.y);
                l.width *= h.clamp(0.5, WIDEST) / drawn.y;
                l.align(seen, glam::vec2(mid.x, -(mid.y + up)));
            }
        });
        ui.horizontal(|ui| {
            let name = if collar.is_some() { "Below the collar" } else { "From the top" };
            let now = from - (c.y + half.y);
            if let Some(v) = field(ui, name, now, 0.1) {
                l.y += v - now;
            }
            if let Some(v) = field(ui, "Right of centre", c.x, 0.1) {
                l.x += v - c.x;
            }
        });
        ui.horizontal(|ui| {
            ui.label(small(&look, "Turn"));
            let mut a = l.angle;
            if ui.add(DragValue::new(&mut a).speed(0.5).suffix("°").max_decimals(1).range(-180.0..=180.0)).changed() {
                let before = l.outline(seen, glam::Vec2::ZERO).0;
                l.angle = a;
                let after = l.outline(seen, glam::Vec2::ZERO).0;
                (l.x, l.y) = (l.x + before.x - after.x, l.y - before.y + after.y);
            }
        });
        wrap
    }

    fn printing(&mut self, ui: &mut Ui, l: &mut Layer) {
        let look = self.look.on_tag();
        let product = self.product();
        ui.label(RichText::new("Printed with").font(strong(15.0)));
        if product.methods.len() > 1 {
            let inside = self.area().inside;
            let fits = |m: &&Method| **m != Method::AllOver || !inside;
            let options: Vec<(Method, &str)> = product.methods.iter().filter(fits).map(|m| (*m, m.name())).collect();
            choose(ui, &look, &mut l.method, &options);
        }
        ui.label(small(&look, l.method.about()));
        if l.method == Method::Screen {
            let inks = self.inks(l);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (i, ink) in inks.iter().enumerate() {
                    let i = i as u8;
                    let shown = *l.prep.swaps.get(&i).unwrap_or(ink);
                    let r = chip(
                        ui,
                        &look,
                        shown,
                        26.0,
                        false,
                        &format!("{}. Press to change this ink.", look::hex(shown)),
                    );
                    panel(&r, RectAlign::BOTTOM_START, 230.0, |ui| {
                        let mut c = shown;
                        if wheel::wheel(ui, &look, &mut c) | wheel::code(ui, &mut c) {
                            l.prep.swaps.insert(i, c);
                        }
                        if l.prep.swaps.contains_key(&i) && ui.button("Back to the original").clicked() {
                            l.prep.swaps.remove(&i);
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                let n = inks.len() as u8;
                let mut to = n;
                if ui.add_enabled(n > 1, Button::new("Fewer inks")).clicked() {
                    to -= 1;
                }
                if ui.add_enabled(n < 12, Button::new("More inks")).clicked() {
                    to += 1;
                }
                if to != n {
                    l.prep.inks = to;
                    l.prep.swaps.clear();
                }
            });
            tick(ui, &look, &mut l.prep.blend, "Blend inks with dots")
                .on_hover_text("Mixes neighbouring inks so that gradients survive");
        }
        if product.is_cloth() && !matches!(l.method, Method::Embroidery | Method::AllOver) {
            tick(ui, &look, &mut l.prep.knockout, "Let the garment show through").on_hover_text(
                "Leaves out ink wherever the art is the garment’s own colour. Softer to wear, and cheaper.",
            );
        }
        if !l.method.limits().translucent && l.method != Method::Embroidery {
            ui.label(small(&look, "Fades and soft edges"));
            choose(
                ui,
                &look,
                &mut l.prep.edges,
                &[(Edges::Keep, "As drawn"), (Edges::Halftone, "Dots"), (Edges::Harden, "Crisp")],
            );
        }
    }

    fn checks(&mut self, ui: &mut Ui, l: &mut Layer, seen: &study::Study) {
        let look = self.look.on_tag();
        let item = self.item().clone();
        let found = study::check(seen, l, &item, &item.color);
        let worst = found.iter().map(|f| f.level).max().unwrap_or(Level::Good);
        let verdict = match worst {
            Level::Good => "Ready to print",
            Level::Warn => "Will print, with a few things to know",
            Level::Stop => "Not ready to print",
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            if worst == Level::Good {
                mark(ui, &look, worst);
            }
            // The details of what is fine are there for whoever wants them.
            let fine: Vec<_> = found.iter().filter(|f| f.level == Level::Good).map(|f| f.title.as_str()).collect();
            let r = ui.label(RichText::new(verdict).font(strong(15.0)));
            if !fine.is_empty() {
                r.on_hover_text(fine.join("\n"));
            }
        });
        for f in found.iter().filter(|f| f.level > Level::Good) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                mark(ui, &look, f.level);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(egui::Label::new(&f.title).wrap());
                    ui.add(egui::Label::new(small(&look, &f.detail)).wrap());
                    ui.horizontal_wrapped(|ui| {
                        for (name, fix) in &f.fix {
                            if ui.add(Button::new(RichText::new(*name).size(14.0))).clicked() {
                                study::repair(fix, seen, l, &item);
                            }
                        }
                    });
                });
            });
        }
        // Colours not on show right now.
        let others: Vec<&str> = item
            .lineup
            .iter()
            .filter(|d| **d != item.color && item.product().is_cloth())
            .filter(|d| !seen.histogram.bins.is_empty() && study::shows(seen, l, &item, d) < 0.35)
            .map(|d| d.name.as_str())
            .collect();
        if !others.is_empty() {
            ui.horizontal_top(|ui| {
                mark(ui, &look, Level::Warn);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(format!("Also hard to see on {}", others.join(", "))).wrap());
                    if ui.link(RichText::new("Compare colours").underline()).clicked() {
                        self.view = View::Colours;
                    }
                });
            });
        }
    }
}

fn stem(file: &str) -> String {
    Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}
