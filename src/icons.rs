//! Icons for buttons, from the Phosphor set (<https://phosphoricons.com>, MIT licence).

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Ui};
pub use egui_phosphor::regular::*;

const FAMILY: &str = "phosphor";
const SIZE: f32 = 17.0;

/// Needed once per context, before the first icon is drawn.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_font_bytes_as_family(
        &mut fonts,
        FAMILY,
        egui_phosphor::Variant::Regular.font_bytes(),
    );
    ctx.set_fonts(fonts);
}

/// An icon with words after it, in whatever colour the button gives them.
pub fn label(ui: &Ui, icon: &str, words: &str) -> LayoutJob {
    colored(ui, icon, words, Color32::PLACEHOLDER)
}

pub fn colored(ui: &Ui, icon: &str, words: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut add = |text: &str, space: f32, font_id: FontId| {
        let format = TextFormat {
            font_id,
            color,
            valign: Align::Center,
            ..Default::default()
        };
        job.append(text, space, format);
    };
    add(
        icon,
        0.0,
        FontId::new(SIZE, FontFamily::Name(FAMILY.into())),
    );
    if !words.is_empty() {
        add(words, 5.0, egui::TextStyle::Button.resolve(ui.style()));
    }
    job
}

/// A button with only an icon. `name` says what it does, for the hint and for screen
/// readers.
pub fn button(ui: &mut Ui, enabled: bool, icon: &str, name: &str) -> egui::Response {
    let button = egui::Button::new(label(ui, icon, ""));
    let response = ui.add_enabled(enabled, button);
    named(response, name)
}

/// A label with the key that does the same, faint after it. Long ones are left to the
/// hint, because the toolbar has no room for them.
pub fn keyed(ui: &Ui, icon: &str, words: &str, key: &str) -> LayoutJob {
    let mut job = label(ui, icon, words);
    if key.chars().count() > 3 {
        return job;
    }
    let format = TextFormat {
        font_id: FontId::monospace(10.5),
        color: ui.visuals().text_color().gamma_multiply(0.7),
        valign: Align::Center,
        ..Default::default()
    };
    job.append(key, 5.0, format);
    job
}

/// Gives a button that shows only an icon its hint and its name for screen readers.
pub fn named(response: egui::Response, name: &str) -> egui::Response {
    let info = || egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), name);
    response.widget_info(info);
    response.on_hover_text(name).on_disabled_hover_text(name)
}
