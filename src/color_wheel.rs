//! The colour picker used everywhere: presets, a wheel with a draggable dot, and a
//! brightness bar.

use crate::icons;
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke,
    Ui, Vec2, pos2, vec2,
};

const DIAMETER: f32 = 200.0;
const COLUMNS: usize = 5;

/// Hue and saturation are the angle and distance from the middle of the wheel.
/// All values run from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn color(self) -> Color32 {
        let channel = |offset: f32| {
            let k = (offset + self.h * 6.0).rem_euclid(6.0);
            let level = self.v * (1.0 - self.s * k.min(4.0 - k).clamp(0.0, 1.0));
            (level * 255.0).round() as u8
        };
        Color32::from_rgb(channel(5.0), channel(3.0), channel(1.0))
    }
}

impl From<Color32> for Hsv {
    fn from(c: Color32) -> Self {
        let [r, g, b, _] = c.to_array().map(|v| v as f32 / 255.0);
        let v = r.max(g).max(b);
        let range = v - r.min(g).min(b);
        let h = if range == 0.0 {
            0.0
        } else if v == r {
            (g - b) / range
        } else if v == g {
            (b - r) / range + 2.0
        } else {
            (r - g) / range + 4.0
        };
        let s = if v == 0.0 { 0.0 } else { range / v };
        Self {
            h: (h / 6.0).rem_euclid(1.0),
            s,
            v,
        }
    }
}

/// Shows the picker. Returns whether the colour changed.
pub fn show(ui: &mut Ui, color: &mut Color32, presets: &[Color32]) -> bool {
    let before = *color;
    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
    ui.set_max_width(DIAMETER);

    let cell = (DIAMETER - 8.0 * (COLUMNS as f32 - 1.0)) / COLUMNS as f32;
    for row in presets.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            for preset in row {
                let size = vec2(cell, 28.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let center = rect.center();
                let ring = match (*preset == *color, response.hovered()) {
                    (true, _) => Stroke::new(2.5, Color32::WHITE),
                    (_, true) => Stroke::new(1.5, Color32::from_gray(190)),
                    _ => Stroke::new(1.0, Color32::from_gray(90)),
                };
                ui.painter().circle(center, 13.0, *preset, ring);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *color = *preset;
                }
            }
        });
    }

    // Grey has no hue and black has neither hue nor saturation, so remember where the
    // dot was rather than working it out from the colour each time.
    let memory = Id::unique("color-wheel");
    let remembered = ui.data(|d| d.get_temp::<Hsv>(memory));
    let mut hsv = remembered
        .filter(|h| h.color() == *color)
        .unwrap_or(Hsv::from(*color));
    let start = hsv;

    let (rect, response) = ui.allocate_exact_size(Vec2::splat(DIAMETER), Sense::click_and_drag());
    let radius = DIAMETER / 2.0 - 8.0;
    if let Some(p) = response.interact_pointer_pos() {
        let offset = p - rect.center();
        hsv.h = (offset.angle() / std::f32::consts::TAU).rem_euclid(1.0);
        hsv.s = (offset.length() / radius).min(1.0);
        // Choosing a colour on the wheel should show a colour, even starting from black.
        hsv.v = hsv.v.max(0.15);
    }
    paint_wheel(ui.painter(), rect.center(), radius);
    let dot = rect.center() + Vec2::angled(hsv.h * std::f32::consts::TAU) * hsv.s * radius;
    let full = Hsv { v: 1.0, ..hsv }.color();
    let size = if response.dragged() { 15.0 } else { 12.0 };
    paint_handle(ui.painter(), dot, size, full);
    response.on_hover_cursor(CursorIcon::PointingHand);

    let (bar, response) = ui.allocate_exact_size(vec2(DIAMETER, 26.0), Sense::click_and_drag());
    let track = bar.shrink2(vec2(12.0, 6.0));
    if let Some(p) = response.interact_pointer_pos() {
        hsv.v = ((p.x - track.min.x) / track.width()).clamp(0.0, 1.0);
    }
    paint_bar(ui.painter(), track, full);
    let handle = pos2(track.min.x + track.width() * hsv.v, track.center().y);
    paint_handle(ui.painter(), handle, 11.0, hsv.color());
    response
        .on_hover_text("Brightness")
        .on_hover_cursor(CursorIcon::ResizeHorizontal);

    if hsv != start {
        *color = hsv.color();
        ui.data_mut(|d| d.insert_temp(memory, hsv));
    }
    *color != before
}

fn paint_wheel(painter: &Painter, center: Pos2, radius: f32) {
    const SPOKES: u32 = 96;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::WHITE);
    for i in 0..SPOKES {
        let h = i as f32 / SPOKES as f32;
        let edge = center + Vec2::angled(h * std::f32::consts::TAU) * radius;
        mesh.colored_vertex(edge, Hsv { h, s: 1.0, v: 1.0 }.color());
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SPOKES);
    }
    painter.circle_filled(
        center + vec2(0.0, 2.0),
        radius + 2.0,
        Color32::from_black_alpha(90),
    );
    painter.add(Shape::mesh(mesh));
    painter.circle_stroke(center, radius, Stroke::new(2.0, Color32::from_gray(60)));
}

fn paint_bar(painter: &Painter, track: Rect, color: Color32) {
    painter.rect_filled(track.expand(1.5), 9.0, Color32::from_gray(60));
    // Rounded ends in the end colours, with the gradient between them.
    let r = track.height() / 2.0;
    let ends = CornerRadius::same(r as u8);
    painter.rect_filled(
        track.with_max_x(track.min.x + 2.0 * r),
        ends,
        Color32::BLACK,
    );
    painter.rect_filled(track.with_min_x(track.max.x - 2.0 * r), ends, color);
    let middle = track.shrink2(vec2(r, 0.0));
    let mut mesh = Mesh::default();
    mesh.colored_vertex(middle.left_top(), Color32::BLACK);
    mesh.colored_vertex(middle.right_top(), color);
    mesh.colored_vertex(middle.right_bottom(), color);
    mesh.colored_vertex(middle.left_bottom(), Color32::BLACK);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

fn paint_handle(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_filled(
        center + vec2(0.0, 1.5),
        radius + 1.5,
        Color32::from_black_alpha(110),
    );
    painter.circle_filled(center, radius, Color32::WHITE);
    painter.circle_filled(center, radius - 3.0, color);
}

/// A toolbar button in the current colour that opens the picker.
pub fn button(
    ui: &mut Ui,
    (icon, label): (&str, &str),
    color: &mut Color32,
    presets: &[Color32],
) -> bool {
    let text = icons::colored(ui, icon, label, readable_on(*color));
    let mut changed = false;
    menu(ui, egui::Button::new(text).fill(*color), |ui| {
        changed = show(ui, color, presets);
    });
    changed
}

/// A toolbar menu that stays open while you pick things in it.
pub fn menu(ui: &mut Ui, button: egui::Button<'_>, add: impl FnOnce(&mut Ui)) -> egui::Response {
    use egui::containers::menu::{MenuButton, MenuConfig};
    let close = egui::PopupCloseBehavior::CloseOnClickOutside;
    let config = MenuConfig::new().close_behavior(close);
    MenuButton::from_button(button).config(config).ui(ui, add).0
}

pub const INK: Color32 = Color32::from_rgb(35, 32, 28);
pub const CHALK: Color32 = Color32::from_rgb(245, 243, 236);

/// Dark or light, whichever stands out on `background`.
pub fn readable_on(background: Color32) -> Color32 {
    let [r, g, b, _] = background.to_array().map(f32::from);
    let brightness = 0.3 * r + 0.59 * g + 0.11 * b;
    if brightness > 110.0 { INK } else { CHALK }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_trip_through_the_wheel() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let color = Color32::from_rgb(r, g, b);
                    assert_eq!(Hsv::from(color).color(), color);
                }
            }
        }
        assert_eq!(
            Hsv {
                h: 1.0 / 3.0,
                s: 1.0,
                v: 1.0
            }
            .color(),
            Color32::from_rgb(0, 255, 0)
        );
    }
}
