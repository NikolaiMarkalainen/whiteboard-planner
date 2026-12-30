//! The panel that turns the board, or what is selected on it, into text to copy or to
//! ask Claude about.

use super::*;
use crate::claude::{self, Asking};
use crate::writing::{self, QUESTIONS};

/// The question whose answer becomes things to do.
const NEXT_STEPS: &str = "Next steps";
/// Notes made from an answer.
const WIDTH: f32 = 220.0;
const GAP: f32 = 26.0;
/// Above the first of them, for the title of their area.
const HEADROOM: f32 = 60.0;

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
    /// A question Claude is working on.
    asking: Option<Asking>,
    /// What Claude said, or why it couldn't. Shown in place of the text.
    answer: Option<Result<String, String>>,
    /// The question that was sent.
    asked: String,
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
                asking: None,
                answer: None,
                asked: String::new(),
            }),
        };
    }

    /// Sends the text on show to Claude.
    pub(super) fn ask_claude(&mut self, ctx: &egui::Context, program: Option<PathBuf>) {
        let Some(write) = &mut self.write else { return };
        let Some(program) = program else {
            write.answer = Some(Err(claude::MISSING.into()));
            return;
        };
        write.asked = write.question.clone();
        let ctx = ctx.clone();
        match Asking::start(&program, write.text.clone(), move || ctx.request_repaint()) {
            Ok(asking) => write.asking = Some(asking),
            Err(problem) => write.answer = Some(Err(problem)),
        }
    }

    /// Turns the answer into notes on an area of their own, beside everything else.
    pub(super) fn place_answer(&mut self, ctx: &egui::Context) {
        let Some(write) = &self.write else { return };
        let Some(Ok(answer)) = &write.answer else {
            return;
        };
        let ideas = writing::ideas(answer, &self.board);
        if ideas.is_empty() {
            return;
        }
        let name = QUESTIONS.iter().find(|(_, q)| *q == write.asked);
        let name = name.map_or("Answer", |(name, _)| name);
        let to_do = name == NEXT_STEPS;
        let title = format!("Claude: {name}");

        let corner = match self.board.bounds() {
            Some(bounds) => bounds.right_top() + vec2(90.0, HEADROOM),
            None => self.board.area.min + vec2(90.0, HEADROOM),
        };
        let columns = (ideas.len() as f32).sqrt().ceil().min(4.0) as usize;
        let color = self.note_color;
        let mut y = corner.y;
        let mut bounds = Rect::NOTHING;
        let count = ideas.len();
        for row in ideas.chunks(columns) {
            let mut bottom = y;
            for (column, idea) in row.iter().enumerate() {
                let min = pos2(corner.x + column as f32 * (WIDTH + GAP), y);
                let size = vec2(WIDTH, 110.0);
                let center = min + size / 2.0;
                let content = Content::Note { color };
                let id = self.add_card(center, size, idea.text.clone(), content);
                self.fit_text(ctx, id);
                if let Some(card) = self.board.card_mut(id) {
                    card.status = to_do.then_some(planning::Status::Todo);
                    bottom = bottom.max(card.rect().max.y);
                    bounds = bounds.union(card.rect());
                }
                if let Some(about) = idea.about {
                    self.tie(about, id);
                }
            }
            y = bottom + GAP;
        }
        let rect = areas::around_cards(bounds);
        let content = Content::Area {
            color: self.area_color,
        };
        self.add_card(rect.center(), rect.size(), title, content);
        self.board.raise(&HashSet::new());
        self.board.grow();
        self.fit_requested = true;
        self.sounds.play(Sound::Pin);
        self.status = match count {
            1 => "Added 1 note. Ctrl+Z takes it away again".into(),
            n => format!("Added {n} notes. Ctrl+Z takes them away again"),
        };
        self.write = None;
    }

    /// As if Claude had answered one of the ready-made questions.
    #[cfg(test)]
    pub(super) fn show_answer(&mut self, question: usize, answer: &str) {
        self.toggle_write();
        if let Some(write) = &mut self.write {
            write.kind = Kind::ForAi;
            write.asked = QUESTIONS[question].1.into();
            write.answer = Some(Ok(answer.into()));
        }
    }

    #[cfg(test)]
    pub(super) fn answer(&self) -> Option<&str> {
        match self.write.as_ref()?.answer.as_ref()? {
            Ok(text) | Err(text) => Some(text),
        }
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
        if let Some(answer) = write.asking.as_ref().and_then(Asking::poll) {
            write.answer = Some(answer);
            write.asking = None;
            write.copied = false;
        }
        let (mut close, mut ask, mut place) = (false, false, false);
        egui::Area::new(egui::Id::unique("write"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(canvas.right_top() + vec2(-16.0, down))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(430.0_f32.min(canvas.width() - 60.0));
                    ui.horizontal(|ui| {
                        for (kind, icon, name, hint) in [
                            (Kind::Report, icons::CHART_BAR, "Status report", "What is late, going on and done"),
                            (Kind::Document, icons::FILE_TEXT, "Document", "All the words, with areas as chapters"),
                            (Kind::ForAi, icons::SPARKLE, "Ask an AI", "The whole board with a question, to paste into Claude or another AI"),
                        ] {
                            ui.selectable_value(&mut write.kind, kind, icons::label(ui, icon, name))
                                .on_hover_text(hint);
                        }
                    });
                    let answer = write.answer.as_ref().filter(|_| write.kind == Kind::ForAi);
                    let useful = answer.is_some_and(Result::is_ok);
                    let answer = answer.map(|(Ok(text) | Err(text))| text.clone());
                    let answered = answer.is_some();
                    if write.kind == Kind::ForAi && !answered {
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
                            let mut text = answer.as_deref().unwrap_or(&write.text);
                            let field = egui::TextEdit::multiline(&mut text)
                                .id(egui::Id::unique("write-text"))
                                .desired_width(f32::INFINITY);
                            ui.add(field);
                        });
                    ui.horizontal(|ui| {
                        let label = if write.copied { "Copied" } else { "Copy" };
                        if ui.button(icons::label(ui, icons::COPY, label)).clicked() {
                            ctx.copy_text(answer.as_ref().unwrap_or(&write.text).clone());
                            write.copied = true;
                        }
                        let hint = "Makes a note of each point, tied to the note it is about";
                        if useful {
                            place = ui.button(icons::label(ui, icons::NOTE, "Add as notes")).on_hover_text(hint).clicked();
                        }
                        if answered {
                            if ui.button(icons::label(ui, icons::ARROW_COUNTER_CLOCKWISE, "Ask again")).clicked() {
                                write.answer = None;
                                write.copied = false;
                            }
                        } else if write.asking.is_some() {
                            if ui.button(icons::label(ui, icons::STOP, "Stop")).clicked() {
                                write.asking = None;
                            }
                            ui.spinner();
                        } else if write.kind == Kind::ForAi {
                            let hint = "Sends the text above to Claude through Claude Code on this computer, using your own account";
                            ask = ui.button(icons::label(ui, icons::SPARKLE, "Ask Claude")).on_hover_text(hint).clicked();
                        }
                        close = ui.button("Close").on_hover_text("Esc").clicked();
                        if !answered {
                        ui.weak(match selected {
                            0 => "From the whole board".into(),
                            1 => "From the selected card".into(),
                            n => format!("From the {n} selected cards"),
                        });
                        }
                    });
                });
            });
        if ask {
            self.ask_claude(ctx, claude::find());
        }
        if place {
            self.place_answer(ctx);
        }
        if close {
            self.write = None;
        }
    }
}
