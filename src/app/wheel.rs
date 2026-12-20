//! The colour wheel: a ring of hues around a square that goes from white to the hue and down to black.

use super::look::{self, Look, rgb, strong};
use eframe::egui::{
    self, Color32, CursorIcon, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui::accesskit::Role;
use std::f32::consts::TAU;

/// Hue, saturation and value from 0 to 1, as Photoshop, Figma and the rest count them.
fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d == 0.0 {
        return [0.0, 0.0, max];
    }
    let turn = match max {
        m if m == r => (g - b) / d,
        m if m == g => (b - r) / d + 2.0,
        _ => (r - g) / d + 4.0,
    };
    [(turn / 6.0).rem_euclid(1.0), d / max, max]
}

pub fn from_hsv([h, s, v]: [f32; 3]) -> [u8; 3] {
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

/// Turning the hue of a white, grey or black shows nothing, so those get some colour first.
fn vivid([h, s, v]: [f32; 3]) -> [f32; 3] {
    if s < 0.05 || v < 0.12 { [h, 0.6, 0.85] } else { [h, s, v] }
}

/// The same colour some way round the ring.
pub fn turned(c: [u8; 3], by: f32) -> [u8; 3] {
    let [h, s, v] = vivid(to_hsv(c));
    from_hsv([(h + by).fract(), s, v])
}

/// Red is at the top, as on a painter's wheel.
fn ray(hue: f32) -> Vec2 {
    let (sin, cos) = (hue * TAU).sin_cos();
    vec2(sin, -cos)
}

fn knob(ui: &Ui, at: Pos2, color: [u8; 3]) {
    let p = ui.painter();
    p.circle(at, 8.0, rgb(color), Stroke::new(2.5, Color32::WHITE));
    p.circle_stroke(at, 9.75, Stroke::new(1.0, Color32::from_black_alpha(110)));
}

/// All hues, from red at the top round to red.
fn hues(mesh: &mut Mesh, middle: Pos2, inner: f32, outer: f32) {
    const STEPS: u32 = 120;
    let first = mesh.vertices.len() as u32;
    for i in 0..=STEPS {
        let hue = i as f32 / STEPS as f32;
        for r in [inner, outer] {
            mesh.colored_vertex(middle + ray(hue) * r, rgb(from_hsv([hue, 1.0, 1.0])));
        }
        if i > 0 {
            let n = first + i * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
}

/// What opens the wheel: a small one, around the colour there is now.
pub fn opener(ui: &mut Ui, look: &Look, color: [u8; 3], text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), strong(14.5), Color32::PLACEHOLDER);
    let (rect, r) = ui.allocate_exact_size(vec2(40.0 + galley.size().x, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let (p, middle) = (ui.painter(), rect.left_center() + vec2(16.0, 0.0));
    let mut mesh = Mesh::default();
    hues(&mut mesh, middle, 8.0, 15.0);
    p.add(Shape::mesh(mesh));
    p.circle(middle, 8.0, rgb(color), Stroke::new(1.5, look.paper));
    p.circle_stroke(middle, 15.0, Stroke::new(1.5, look.paper));
    let at = pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0);
    p.galley_with_override_text_color(at, galley, if r.hovered() { look.ink } else { look.soft });
    look::ring(ui, &r, 6);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Pick a colour by eye. True while it changes.
pub fn wheel(ui: &mut Ui, look: &Look, color: &mut [u8; 3]) -> bool {
    // Greys have no hue and black no saturation, so remember where the knobs were.
    let id = ui.scope_id().with("wheel");
    let kept = ui.data(|d| d.get_temp::<([u8; 3], [f32; 3])>(id)).filter(|k| k.0 == *color);
    let mut hsv = kept.map_or_else(|| to_hsv(*color), |k| k.1);

    let side = ui.available_width().min(216.0);
    let (rect, ring) =
        ui.vertical_centered(|ui| ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag())).inner;
    let (outer, inner, middle) = (side / 2.0, side / 2.0 - 22.0, rect.center());
    let square = Rect::from_center_size(middle, Vec2::splat(((inner - 9.0) * 2.0 / 2_f32.sqrt()).floor()));
    let shade = ui.interact(square, id.with("shade"), Sense::click_and_drag());

    let held = |r: &Response| r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked());
    if let Some(at) = held(&shade) {
        let t = ((at - square.min) / square.size()).clamp(Vec2::ZERO, Vec2::splat(1.0));
        (hsv[1], hsv[2]) = (t.x, 1.0 - t.y);
    } else if let Some(at) = held(&ring) {
        let d = at - middle;
        hsv = vivid([(d.x.atan2(-d.y) / TAU).rem_euclid(1.0), hsv[1], hsv[2]]);
    }
    let picked = from_hsv(hsv);
    let changed = (held(&shade).is_some() || held(&ring).is_some()) && picked != *color;
    if changed {
        *color = picked;
    }
    ui.data_mut(|d| d.insert_temp(id, (*color, hsv)));

    let mut mesh = Mesh::default();
    hues(&mut mesh, middle, inner, outer);
    let first = mesh.vertices.len() as u32;
    const CELLS: u32 = 16;
    for y in 0..=CELLS {
        for x in 0..=CELLS {
            let t = vec2(x as f32, y as f32) / CELLS as f32;
            mesh.colored_vertex(square.lerp_inside(t), rgb(from_hsv([hsv[0], t.x, 1.0 - t.y])));
            if x > 0 && y > 0 {
                let n = first + y * (CELLS + 1) + x;
                mesh.add_triangle(n, n - 1, n - CELLS - 1);
                mesh.add_triangle(n - 1, n - CELLS - 1, n - CELLS - 2);
            }
        }
    }
    let p = ui.painter();
    p.add(Shape::mesh(mesh));
    for r in [inner, outer] {
        // A mesh has hard edges, a stroke smooth ones. It is drawn around the circle, so start a little inside.
        p.circle_stroke(middle, r - 1.0, Stroke::new(2.0, look.paper));
    }
    knob(ui, middle + ray(hsv[0]) * (inner + outer) / 2.0, from_hsv([hsv[0], 1.0, 1.0]));
    knob(ui, pos2(square.left() + hsv[1] * square.width(), square.bottom() - hsv[2] * square.height()), *color);

    for (r, name) in [(ring, "Hue"), (shade, "Shade")] {
        r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, ui.is_enabled(), name));
        r.on_hover_cursor(CursorIcon::Crosshair);
    }
    changed
}

/// The same colour as a code, to type, paste or copy. True when a new one was entered.
pub fn code(ui: &mut Ui, color: &mut [u8; 3]) -> bool {
    let id = ui.scope_id().with("code");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| platen::print::hex(*color));
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(74.0).margin(vec2(8.0, 6.0)));
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Colour code"));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    } else {
        ui.data_mut(|d| d.remove_temp::<String>(id));
    }
    match crate::cli::hex(&text) {
        Some(new) if r.changed() && new != *color => {
            *color = new;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_wheel() {
        for i in 0..4096_u32 {
            let c = [i / 256, i / 16 % 16, i % 16].map(|v| (v * 17) as u8);
            assert_eq!(from_hsv(to_hsv(c)), c);
        }
        assert_eq!(from_hsv([0.5, 1.0, 1.0]), [0, 255, 255]);
        assert_eq!(turned([255, 0, 0], 1.0 / 3.0), [0, 255, 0]);
    }
}
