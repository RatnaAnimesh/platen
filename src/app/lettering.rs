//! Words, typed straight onto the garment.

use super::bars::panel;
use super::look::{self, Look, chip, choose, small, strong, tick};
use super::{App, Msg, wheel};
use eframe::egui::{
    self, Button, Color32, ColorImage, CornerRadius, FontId, Rect, RectAlign, RichText, Sense, Slider, TextureHandle,
    Ui, pos2, vec2,
};
use egui::accesskit::Role;
use platen::project::{Layer, art_path, presets};
use platen::words::{self, Font, Lines, Style, Words};
use platen::{art, shelf};
use std::collections::HashMap;

/// Inks that go with nearly any cloth, before one gets the wheel out.
const INKS: [(&str, [u8; 3]); 8] = [
    ("Chalk", [0xF4, 0xF1, 0xE8]),
    ("Sand", [0xD9, 0xC6, 0x9E]),
    ("Gold", [0xC8, 0xA2, 0x5A]),
    ("Rust", [0xA6, 0x4B, 0x2A]),
    ("Wine", [0x6E, 0x1F, 0x2B]),
    ("Pine", [0x2C, 0x4A, 0x3A]),
    ("Navy", [0x1F, 0x2F, 0x4F]),
    ("Black", [0x22, 0x22, 0x24]),
];

/// How tall a font's name is drawn in the list, in points.
const SAMPLE: f32 = 22.0;

/// The fonts there are to choose from.
#[derive(Default)]
pub struct Case {
    /// Those with every letter of the text next to them.
    fonts: Option<(String, Vec<Font>)>,
    /// The text that fonts are being looked for.
    asked: Option<String>,
    find: String,
    /// Each font's name written in it. Empty until it has been drawn.
    samples: HashMap<String, Option<TextureHandle>>,
    /// What is in the files, and how each was when it was written.
    pub set: HashMap<String, (Words, u64)>,
    /// The text box should have the keyboard.
    type_now: bool,
}

impl App {
    /// Start with what the project's files say, except for those that are gone.
    pub fn open_case(&mut self) {
        self.case.set.clear();
        for (file, w) in &self.project.words {
            if let Some(path) = art_path(&self.dir, file).filter(|p| p.is_file()) {
                self.case.set.insert(file.clone(), (w.clone(), shelf::stamp(&path)));
            }
        }
    }

    /// Put words on this side, ready to be typed.
    pub fn write(&mut self) {
        let (area, item) = (self.area(), self.item());
        let [r, g, b] = item.ground(&item.color).map(|v| art::LINEAR[v as usize]);
        let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.18;
        let words = Words { ink: INKS[if dark { 0 } else { 7 }].1, ..Default::default() };
        let Some(set) = words.set() else { return };
        let mut l = item.place("", set.height / set.width, [0.0, 0.0, 1.0, 1.0], area);
        if let Some(p) = presets(item, area).into_iter().find(|p| ["Centre chest", "Upper back"].contains(&p.0)) {
            l.go_to([0.0, 0.0, 1.0, 1.0], area.size(item.large), p);
        }
        // Under what is there already, if there is room.
        let whole = [0.0, 0.0, 1.0, 1.0];
        let bottom = |o: &Layer| o.drawn(self.seen(o)).y / 2.0 - o.outline(self.seen(o), glam::Vec2::ZERO).0.y;
        let here = item.layers.iter().filter(|o| !o.hidden && o.area == area.name && !item.all_over(o));
        let under = here.map(bottom).fold(f32::MIN, f32::max) + 1.0;
        if under > 0.0 && under + l.height() <= area.size(item.large).y {
            l.align(whole, glam::vec2(0.0, under));
        }
        l.file = self.free_words();
        self.project.words.insert(l.file.clone(), words);
        self.project.item_mut().layers.push(l);
        self.select(Some(self.item().layers.len() - 1));
        self.face(area.name);
        self.case.type_now = true;
    }

    /// A file for words that neither the folder nor the project knows yet.
    pub fn free_words(&self) -> String {
        let free = |f: &String| !self.project.words.contains_key(f) && !self.dir.join(f).exists();
        (1..).map(|n| format!("art/Words {n}.svg")).find(free).expect("endless names")
    }

    /// Bring the files up to what the project says, after typing as after undo.
    pub fn letter(&mut self) {
        let old = |f: &String, w: &Words| self.case.set.get(f).is_none_or(|s| s.0 != *w);
        let stale: Vec<_> =
            self.project.words.iter().filter(|(f, w)| old(f, w)).map(|(f, w)| (f.clone(), w.clone())).collect();
        for (file, words) in stale {
            let Some(path) = art_path(&self.dir, &file) else { continue };
            if let Some(set) = words.set() {
                // Whoever reads it meanwhile must not find half of it.
                let temp = path.with_extension("tmp");
                if let Err(e) = std::fs::write(&temp, set.svg).and_then(|()| std::fs::rename(&temp, &path)) {
                    self.fail(format!("Could not save your words: {e}"));
                }
            }
            self.case.set.insert(file.clone(), (words, shelf::stamp(&path)));
            self.load(&file);
        }
    }

    /// A file of words was changed by someone else: from now on it is a drawing like any other.
    /// Says whether that is so.
    pub fn redrawn(&mut self, file: &str) -> bool {
        let ours = art_path(&self.dir, file).map(|p| shelf::stamp(&p));
        let words = self.project.words.contains_key(file);
        if !words || self.case.set.get(file).map(|s| s.1) == ours {
            return !words;
        }
        self.project.words.remove(file);
        true
    }

    pub fn got_fonts(&mut self, text: String, fonts: Vec<Font>) {
        if self.case.asked.as_ref() == Some(&text) {
            self.case.asked = None;
        }
        self.case.fonts = Some((text, fonts));
    }

    pub fn got_sample(&mut self, name: String, picture: ColorImage) {
        let sample = self.ctx.load_texture(format!("font {name}"), picture, Default::default());
        self.case.samples.insert(name, Some(sample));
    }

    pub fn lettering(&mut self, ui: &mut Ui, file: &str) {
        let look = self.look.on_tag();
        let Some(old) = self.project.words.get(file).cloned() else { return };
        let mut w = old.clone();
        // Find the fonts while the first words are being typed.
        if self.case.asked.is_none() && self.case.fonts.as_ref().is_none_or(|f| f.0 != w.text) {
            self.case.asked = Some(w.text.clone());
            let text = w.text.clone();
            self.post.later(move || Msg::Fonts(text.clone(), words::fonts(&text)));
        }

        let text = egui::TextEdit::multiline(&mut w.text).hint_text("Type your words").desired_rows(2);
        let r = ui.add(text.desired_width(f32::INFINITY).margin(vec2(9.0, 7.0)).font(FontId::proportional(17.0)));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Your words"));
        if std::mem::take(&mut self.case.type_now) {
            r.request_focus();
        }
        let many = w.text.trim_end().contains('\n');

        let button = Button::new(RichText::new(&w.font).font(strong(15.0))).right_text("Font");
        let r = ui.add(button.min_size(vec2(ui.available_width(), 32.0)));
        r.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, format!("Font: {}", w.font)));
        panel(&r, RectAlign::LEFT_START, 280.0, |ui| self.fonts(ui, &look, &mut w));
        let fonts = self.case.fonts.as_ref().map_or(&[][..], |f| &f.1);
        let here = fonts.iter().find(|f| f.name == w.font);
        if let Some(f) = here {
            let shown = nearest(&f.weights, w.weight);
            let mut to = shown;
            if f.weights.len() > 1 {
                let options: Vec<_> = f.weights.iter().map(|w| (*w, words::weight(*w))).collect();
                choose(ui, &look, &mut to, &options);
            }
            if to != shown {
                w.weight = to;
            }
            if f.slants {
                tick(ui, &look, &mut w.slant, "Slanted");
            }
        } else if !fonts.is_empty() {
            ui.label(small(
                &look,
                "This font is not on this computer. What is written stays as it is until you change it.",
            ));
        }

        ui.add_space(4.0);
        ui.label(RichText::new("Look").font(strong(15.0)));
        let styles = [
            (Style::Plain, "Plain"),
            (Style::Outline, "Outline"),
            (Style::Hollow, "Hollow"),
            (Style::Shadow, "Shadow"),
        ];
        choose(ui, &look, &mut w.style, &styles);
        let two = matches!(w.style, Style::Outline | Style::Shadow);
        ui.horizontal(|ui| {
            ink(ui, &look, "Letters", &mut w.ink);
            if two {
                ink(ui, &look, if w.style == Style::Shadow { "Shadow" } else { "Outline" }, &mut w.second);
            }
        });
        ui.spacing_mut().slider_width = 132.0;
        let slide = |ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, name: &str| {
            ui.add(Slider::new(v, range).show_value(false).text(name))
        };
        if w.style != Style::Plain {
            slide(ui, &mut w.thick, 1.0..=20.0, if w.style == Style::Shadow { "Distance" } else { "Thickness" });
        }

        ui.add_space(4.0);
        ui.label(RichText::new("Shape").font(strong(15.0)));
        slide(ui, &mut w.bend, -1.0..=1.0, "Curve").on_hover_text("To the right over the top, to the left underneath");
        if w.bend.abs() < 0.03 {
            w.bend = 0.0; // straight is hard to hit
        }
        slide(ui, &mut w.apart, -10.0..=60.0, "Between letters");
        if many {
            slide(ui, &mut w.lead, 0.0..=120.0, "Between lines");
            let lines =
                [(Lines::Left, "Left"), (Lines::Centre, "Centre"), (Lines::Right, "Right"), (Lines::Block, "Block")];
            choose(ui, &look, &mut w.lines, &lines);
        }
        if w != old {
            self.project.reword(file, w);
        }
    }

    /// Every font there is, each written in itself.
    fn fonts(&mut self, ui: &mut Ui, look: &Look, w: &mut Words) {
        let find = egui::TextEdit::singleline(&mut self.case.find).hint_text("Find a font");
        let r = ui.add(find.desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Find a font"));
        let wanted = self.case.find.trim().to_lowercase();
        let Some((_, all)) = &self.case.fonts else {
            ui.label(small(look, "Looking for your fonts…"));
            return;
        };
        let shown: Vec<Font> = all.iter().filter(|f| f.name.to_lowercase().contains(&wanted)).cloned().collect();
        if shown.is_empty() {
            ui.label(small(look, "None of your fonts is called that and has these letters."));
        }
        let tint = look.ink;
        egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, true]).show_rows(
            ui,
            34.0,
            shown.len(),
            |ui, rows| {
                for f in &shown[rows] {
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                    let on = f.name == w.font;
                    r.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, on, &f.name));
                    if on || r.hovered() || r.has_focus() {
                        let fill = if on { look.line } else { look.wash };
                        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                    }
                    let at = rect.left_center() + vec2(8.0, 0.0);
                    match self.case.samples.get(&f.name) {
                        Some(Some(t)) => {
                            let size = t.resolution_vec2() / 2.0;
                            let size = size * (260.0 / size.x).min(28.0 / size.y).min(1.0);
                            let place = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
                            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                            ui.painter().image(t.id(), place, uv, tint);
                        }
                        Some(None) => {}
                        None => {
                            self.case.samples.insert(f.name.clone(), None);
                            let f = f.clone();
                            self.post.later(move || Msg::Sample(f.name.clone(), sample(&f)));
                        }
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&f.name).clicked() {
                        w.font.clone_from(&f.name);
                        w.weight = nearest(&f.weights, w.weight);
                    }
                }
            },
        );
    }
}

/// A font's name in white, twice as large as it is shown.
fn sample(f: &Font) -> ColorImage {
    let words = Words {
        text: f.name.clone(),
        font: f.name.clone(),
        weight: nearest(&f.weights, 400),
        ink: [255; 3],
        ..Default::default()
    };
    let drawn = words.set().and_then(|s| {
        let wide = (s.width / 100.0 * SAMPLE * 2.0).ceil().clamp(1.0, 1200.0);
        art::read_svg(s.svg.as_bytes(), None, wide as u32).ok()
    });
    drawn.map_or(ColorImage::filled([1, 1], Color32::TRANSPARENT), |i| {
        ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
    })
}

fn nearest(weights: &[u16], to: u16) -> u16 {
    weights.iter().copied().min_by_key(|w| w.abs_diff(to)).unwrap_or(to)
}

/// A colour to press, and what it is for.
fn ink(ui: &mut Ui, look: &Look, name: &str, color: &mut [u8; 3]) {
    let r = chip(ui, look, *color, 28.0, false, &format!("{name}: {}. Press to change it.", look::hex(*color)));
    panel(&r, RectAlign::BOTTOM_START, 230.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (n, c) in INKS {
                if chip(ui, look, c, 20.0, *color == c, n).clicked() {
                    *color = c;
                }
            }
        });
        ui.add_space(2.0);
        let _ = wheel::wheel(ui, look, color) | wheel::code(ui, color);
    });
    ui.label(name);
}
