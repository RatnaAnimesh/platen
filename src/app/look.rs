//! One sheet of seamless paper: every colour in the window is worked out from the backdrop.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Response, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use egui::accesskit::Role;

#[derive(Clone, Copy)]
pub struct Look {
    pub paper: Color32,
    pub ink: Color32,
    /// Quieter text. Still readable: at least 4.5 to 1 on the paper.
    pub soft: Color32,
    /// Fills behind quiet buttons.
    pub wash: Color32,
    pub line: Color32,
    /// The swing tag and pop-ups.
    pub tag: Color32,
    pub stop: Color32,
    pub warn: Color32,
    pub good: Color32,
}

/// Process magenta: nothing else on the cloth is likely to be this colour.
pub const ACCENT: [u8; 3] = [0xE4, 0x00, 0x7C];

/// Paper rolls, named as photographers order them.
pub const PAPERS: &[(&str, [u8; 3])] = &[
    ("Sea mist", [0xC3, 0xD1, 0xD2]),
    ("Arctic", [0xEE, 0xF0, 0xF1]),
    ("Bone", [0xDD, 0xDA, 0xD3]),
    ("Blush", [0xE6, 0xC9, 0xC3]),
    ("Mango", [0xE8, 0xB5, 0x55]),
    ("Fern", [0x8F, 0xA8, 0x8B]),
    ("Lupin", [0x9C, 0xA6, 0xCF]),
    ("Storm", [0x6B, 0x75, 0x7C]),
    ("Cobalt", [0x2B, 0x4A, 0x97]),
    ("Charcoal", [0x2D, 0x2F, 0x33]),
];

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn hex(c: [u8; 3]) -> String {
    platen::print::hex(c)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let m = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8;
    Color32::from_rgb(m(0), m(1), m(2))
}

/// WCAG contrast, 1 to 21.
fn contrast(a: Color32, b: Color32) -> f32 {
    let [a, b] = [a, b].map(|c| {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| platen::art::LINEAR[v as usize]);
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    });
    a.max(b) / a.min(b)
}

impl Look {
    pub fn new(paper: [u8; 3]) -> Self {
        let on = rgb(paper);
        // One of black and white always reads at 4.5 or better.
        let dark = contrast(on, Color32::WHITE) >= 4.5;
        let pole = if dark { [255; 3] } else { [0; 3] };
        let tag = if dark { mix(paper, [0; 3], 0.22) } else { mix(paper, [255; 3], 0.74) };
        // Start from the tone that looks best and go on until it can be read, on paper and tag alike.
        let text = |from: [u8; 3], to: [u8; 3], t: f32| {
            let mut tones = (0..=20).map(|i| mix(from, to, t + (1.0 - t) * i as f32 / 20.0));
            let reads = |c: &Color32| contrast(*c, on).min(contrast(*c, tag)) >= 4.5;
            tones.clone().find(reads).unwrap_or(tones.next_back().unwrap())
        };
        Self {
            paper: on,
            ink: text(paper, pole, if dark { 0.95 } else { 0.88 }),
            soft: text(paper, pole, if dark { 0.74 } else { 0.62 }),
            wash: mix(paper, pole, if dark { 0.16 } else { 0.08 }),
            line: mix(paper, pole, if dark { 0.26 } else { 0.16 }),
            tag,
            stop: text(if dark { [0xFF, 0x8A, 0x7A] } else { [0xB8, 0x1E, 0x1E] }, pole, 0.0),
            warn: text(if dark { [0xFF, 0xC8, 0x5C] } else { [0x96, 0x5A, 0x00] }, pole, 0.0),
            good: text(if dark { [0x8F, 0xE0, 0xA8] } else { [0x1E, 0x70, 0x3E] }, pole, 0.0),
        }
    }

    /// The same tones for things standing on the tag or in a pop-up.
    pub fn on_tag(self) -> Self {
        let [r, g, b, _] = self.tag.to_array();
        let [ir, ig, ib, _] = self.ink.to_array();
        let t = |k| mix([r, g, b], [ir, ig, ib], k);
        Self { paper: self.tag, wash: t(0.07), line: t(0.15), ..self }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let paper = self.paper;
        let look = self.on_tag(); // egui's own widgets only appear there
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            v.dark_mode = look.ink.r() > 128;
            v.override_text_color = Some(look.ink);
            v.hyperlink_color = look.ink;
            v.window_fill = look.tag;
            v.panel_fill = paper;
            v.window_stroke = Stroke::new(1.0, look.line);
            v.window_corner_radius = CornerRadius::same(8);
            v.menu_corner_radius = CornerRadius::same(8);
            v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(46) };
            v.text_edit_bg_color = Some(look.wash);
            v.extreme_bg_color = look.wash;
            v.selection.bg_fill = rgb(ACCENT).gamma_multiply(0.35);
            v.selection.stroke = Stroke::new(1.5, rgb(ACCENT));
            for (w, fill) in [
                (&mut v.widgets.noninteractive, look.tag),
                (&mut v.widgets.inactive, look.wash),
                (&mut v.widgets.hovered, look.line),
                (&mut v.widgets.active, look.line),
                (&mut v.widgets.open, look.line),
            ] {
                (w.bg_fill, w.weak_bg_fill) = (fill, fill);
                w.bg_stroke = Stroke::NONE;
                w.fg_stroke = Stroke::new(1.5, look.ink);
                w.corner_radius = CornerRadius::same(5);
                w.expansion = 0.0;
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, look.line);
            s.spacing.item_spacing = vec2(8.0, 7.0);
            s.spacing.button_padding = vec2(11.0, 6.0);
            s.spacing.interact_size.y = 28.0;
            s.spacing.menu_margin = egui::Margin::same(14);
            s.interaction.tooltip_delay = 0.35;
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.5));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.0));
            s.text_styles.insert(egui::TextStyle::Heading, strong(19.0));
        });
    }
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::empty();
    let mut add = |name: &str, data: &'static [u8], family: FontFamily| {
        f.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_static(data)));
        f.families.insert(family, vec![name.into()]);
    };
    add("medium", include_bytes!("../../assets/fonts/Barlow-Medium.ttf"), FontFamily::Proportional);
    add("medium", include_bytes!("../../assets/fonts/Barlow-Medium.ttf"), FontFamily::Monospace);
    add("semibold", include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf"), FontFamily::Name("strong".into()));
    f
}

/// A ring around whatever the keyboard is on.
pub fn ring(ui: &Ui, r: &Response, round: u8) {
    if r.has_focus() {
        let stroke = Stroke::new(2.0, rgb(ACCENT));
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(round + 2), stroke, StrokeKind::Outside);
    }
}

/// A word you can press: lists and tabs. The chosen one is darker, not boxed.
pub fn word(ui: &mut Ui, look: &Look, text: &str, font: FontId, on: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), font, Color32::PLACEHOLDER);
    let (rect, r) = ui.allocate_exact_size(galley.size() + vec2(12.0, 8.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, text));
    let color = if on || r.hovered() { look.ink } else { look.soft };
    ui.painter().galley_with_override_text_color(rect.min + vec2(6.0, 4.0), galley, color);
    ring(ui, &r, 4);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row of choices of which one holds.
pub fn choose<T: PartialEq + Copy>(ui: &mut Ui, look: &Look, value: &mut T, options: &[(T, &str)]) -> bool {
    let before = *value;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal_wrapped(|ui| {
            for (v, text) in options {
                let on = value == v;
                let galley =
                    ui.painter().layout_no_wrap((*text).into(), FontId::proportional(14.0), Color32::PLACEHOLDER);
                let (rect, r) = ui.allocate_exact_size(galley.size() + vec2(15.0, 10.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, text));
                let fill = if on {
                    look.ink
                } else if r.hovered() {
                    look.line
                } else {
                    look.wash
                };
                ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                let color = if on { look.paper } else { look.ink };
                ui.painter().galley_with_override_text_color(rect.min + vec2(7.5, 5.0), galley, color);
                ring(ui, &r, 5);
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *value = *v;
                }
            }
        });
    });
    *value != before
}

/// The one action that matters most here.
pub fn solid(ui: &mut Ui, look: &Look, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), strong(15.0), Color32::PLACEHOLDER);
    let (rect, r) = ui.allocate_exact_size(galley.size() + vec2(30.0, 15.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let fill = if r.hovered() && ui.is_enabled() { look.ink.gamma_multiply(0.88) } else { look.ink };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, look.paper);
    ring(ui, &r, 6);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A box to tick, outlined so that it shows on any paper.
pub fn tick(ui: &mut Ui, look: &Look, on: &mut bool, text: impl Into<egui::RichText>) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for w in [&mut w.inactive, &mut w.hovered] {
            (w.bg_fill, w.bg_stroke) = (Color32::TRANSPARENT, Stroke::new(1.5, look.soft));
        }
        ui.checkbox(on, text.into())
    })
    .inner
}

/// A square of cloth.
pub fn chip(ui: &mut Ui, look: &Look, color: [u8; 3], side: f32, on: bool, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, name));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), rgb(color));
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, look.ink.gamma_multiply(0.22)), StrokeKind::Inside);
    if on {
        p.rect_stroke(rect.expand(3.0), CornerRadius::same(6), Stroke::new(2.0, look.ink), StrokeKind::Inside);
    }
    ring(ui, &r, 6);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

/// Status marks differ in shape as well as colour.
pub fn mark(ui: &mut Ui, look: &Look, level: platen::study::Level) {
    use platen::study::Level::*;
    let (rect, r) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    let (name, tone) = match level {
        Good => {
            let pts = vec![c + vec2(-5.0, 0.0), c + vec2(-1.5, 4.0), c + vec2(5.5, -4.5)];
            p.add(egui::Shape::line(pts, Stroke::new(2.0, look.good)));
            return r.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Good"));
        }
        Warn => {
            let pts = vec![c + vec2(0.0, -7.0), c + vec2(7.5, 6.0), c + vec2(-7.5, 6.0)];
            p.add(egui::Shape::convex_polygon(pts, look.warn, Stroke::NONE));
            ("Warning", look.tag)
        }
        Stop => {
            p.circle_filled(c, 7.5, look.stop);
            ("Problem", look.tag)
        }
    };
    let y = if level == Warn { 1.0 } else { 0.0 };
    p.text(pos2(c.x, c.y + y), Align2::CENTER_CENTER, "!", strong(11.0), tone);
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
}

pub fn small(look: &Look, text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).size(13.0).color(look.soft)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_readable_on_every_paper() {
        // The paper rolls, and whatever a person might mix for themselves.
        let mixed = (0..216).map(|i| [i / 36 * 51, i / 6 % 6 * 51, i % 6 * 51].map(|v: i32| v as u8));
        for c in PAPERS.iter().map(|p| p.1).chain(mixed) {
            let l = Look::new(c);
            for (what, t) in [("ink", l.ink), ("soft", l.soft), ("stop", l.stop), ("warn", l.warn), ("good", l.good)] {
                assert!(contrast(t, l.paper) >= 4.5, "{c:?} {what} on paper {}", contrast(t, l.paper));
                assert!(contrast(t, l.tag) >= 4.5, "{c:?} {what} on tag {}", contrast(t, l.tag));
            }
        }
    }
}
