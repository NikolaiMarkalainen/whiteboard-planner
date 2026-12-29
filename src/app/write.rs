//! The panel that turns the board, or what is selected on it, into text to copy.

use super::*;
use crate::writing::{self, QUESTIONS};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Report,
    Document,
    ForAi,
}

pub(super) struct Write {
    kind: Kind,
    question: String,
    /// The text on show, and what it was made from.
    text: String,
    made_from: Option<(Kind, String, Board)>,
    copied: bool,
}

impl App {
    pub(super) fn toggle_write(&mut self) {
        self.write = match self.write {
            Some(_) => None,
            None => Some(Write {
                kind: Kind::Report,
                question: QUESTIONS[0].1.into(),
                text: String::new(),
                made_from: None,
                copied: false,
            }),
        };
    }

    #[cfg(test)]
    pub(super) fn written(&self) -> &str {
        self.write.as_ref().map_or("", |w| &w.text)
    }

    /// The board with only the selected cards and what lies on them, or all of it.
    fn board_to_write(&self) -> Board {
        let mut board = self.board.clone();
        if !self.selection.is_empty() {
            let (ids, _) = self.carried(false);
            board.cards.retain(|c| ids.contains(&c.id));
            let inside = |l: &Link| ids.contains(&l.from) && ids.contains(&l.to);
            board.links.retain(inside);
        }
        board
    }

    pub(super) fn write_panel(&mut self, ctx: &egui::Context) {
        if self.write.is_none() {
            return;
        }
        let board = self.board_to_write();
        let (name, today, canvas) = (self.name(), self.today, self.canvas);
        let selected = self.selection.len();
        // Below the search bar, if that is open too.
        let down = if self.search.is_some() { 64.0 } else { 12.0 };
        let Some(write) = &mut self.write else { return };
        let mut close = false;
        egui::Area::new(egui::Id::unique("write"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(canvas.right_top() + vec2(-16.0, down))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(430.0_f32.min(canvas.width() - 60.0));
                    ui.horizontal(|ui| {
                        for (kind, name, hint) in [
                            (Kind::Report, "Status report", "What is late, going on and done"),
                            (Kind::Document, "Document", "All the words, with areas as chapters"),
                            (Kind::ForAi, "Ask an AI", "The whole board with a question, to paste into Claude or another AI"),
                        ] {
                            ui.selectable_value(&mut write.kind, kind, name)
                                .on_hover_text(hint);
                        }
                    });
                    if write.kind == Kind::ForAi {
                        ui.horizontal_wrapped(|ui| {
                            for (name, question) in QUESTIONS {
                                let chosen = write.question == question;
                                if ui.selectable_label(chosen, name).clicked() {
                                    write.question = question.into();
                                }
                            }
                        });
                        let field = egui::TextEdit::multiline(&mut write.question)
                            .id(egui::Id::unique("write-question"))
                            .hint_text("Or ask something of your own")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY);
                        ui.add(field);
                    }
                    let same = write.made_from.as_ref().is_some_and(|(kind, question, from)| {
                        (*kind, question) == (write.kind, &write.question) && *from == board
                    });
                    if !same {
                        write.text = match write.kind {
                            Kind::Report => writing::report(&board, &name, today),
                            Kind::Document => writing::document(&board, &name),
                            Kind::ForAi => writing::for_ai(&board, &name, &write.question, today),
                        };
                        write.made_from = Some((write.kind, write.question.clone(), board));
                        write.copied = false;
                    }
                    let height = (canvas.height() - 260.0).clamp(80.0, 380.0);
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .show(ui, |ui| {
                            // Can be selected, but not changed.
                            let mut text = write.text.as_str();
                            let field = egui::TextEdit::multiline(&mut text)
                                .id(egui::Id::unique("write-text"))
                                .desired_width(f32::INFINITY);
                            ui.add(field);
                        });
                    ui.horizontal(|ui| {
                        let label = if write.copied { "Copied" } else { "Copy" };
                        if ui.button(label).clicked() {
                            ctx.copy_text(write.text.clone());
                            write.copied = true;
                        }
                        close = ui.button("Close").on_hover_text("Esc").clicked();
                        ui.weak(match selected {
                            0 => "From the whole board".into(),
                            1 => "From the selected card".into(),
                            n => format!("From the {n} selected cards"),
                        });
                    });
                });
            });
        if close {
            self.write = None;
        }
    }
}
