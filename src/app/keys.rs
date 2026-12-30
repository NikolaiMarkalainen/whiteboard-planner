//! The list of keys, opened with F1.

use super::*;

/// Keep these in step with `App::shortcuts` and the table in README.md.
const TOOLS: [(&str, &str); 7] = [
    ("V", "Select"),
    ("M", "Select area"),
    ("P", "Pen"),
    ("T", "Text"),
    ("E", "Eraser"),
    ("K", "Stamps"),
    ("I", "Pick colour"),
];
const BOARD: [(&str, &str); 6] = [
    ("N", "New note"),
    ("A", "Named area"),
    ("L", "Lamp"),
    ("Q", "Rubber duck"),
    ("W", "Write panel"),
    ("F", "Show the whole board"),
];
const NOTE: [(&str, &str); 5] = [
    ("S", "Next status"),
    ("C", "Checklist"),
    ("B", "Add a branch"),
    ("Ctrl+D", "Duplicate"),
    ("Del", "Delete"),
];
const FILES: [(&str, &str); 8] = [
    ("Ctrl+S", "Save"),
    ("Ctrl+O", "Open"),
    ("Ctrl+N", "New board"),
    ("Ctrl+F", "Find"),
    ("Ctrl+A", "Select everything"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Y", "Redo"),
    ("Esc", "Back to Select"),
];

impl App {
    pub(super) fn keys_button(&mut self, ui: &mut Ui) {
        let label = icons::label(ui, icons::KEYBOARD, "Keys");
        if ui.button(label).on_hover_text("All keys (F1)").clicked() {
            self.show_keys = true;
        }
    }

    pub(super) fn keys_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_keys {
            return;
        }
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(22.0);
        let modal = egui::Modal::new(egui::Id::unique("keys")).frame(frame);
        let modal = modal.show(ctx, |ui| {
            ui.set_width(440.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 56.0;
                ui.vertical(|ui| {
                    list(ui, "Tools", &TOOLS);
                    ui.add_space(12.0);
                    list(ui, "On the board", &BOARD);
                });
                ui.vertical(|ui| {
                    list(ui, "Selected note", &NOTE);
                    ui.add_space(12.0);
                    list(ui, "Files and editing", &FILES);
                });
            });
            ui.add_space(12.0);
            ui.button("Close").clicked()
        });
        let again = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1));
        if modal.inner || modal.should_close() || again {
            self.show_keys = false;
        }
    }
}

fn list(ui: &mut Ui, title: &str, keys: &[(&str, &str)]) {
    ui.strong(title);
    ui.add_space(2.0);
    egui::Grid::new(title)
        .num_columns(2)
        .min_col_width(24.0)
        .spacing(vec2(14.0, 7.0))
        .show(ui, |ui| {
            for (key, does) in keys {
                egui::Frame::new()
                    .fill(ui.visuals().widgets.inactive.bg_fill)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(7, 2))
                    .show(ui, |ui| ui.monospace(*key));
                ui.label(*does);
                ui.end_row();
            }
        });
}
