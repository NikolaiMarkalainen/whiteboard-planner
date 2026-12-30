//! Finding cards by their text, and flying to them.

use super::*;
use crate::links;

/// Seconds it takes to fly to a card.
const FLIGHT: f64 = 0.55;
const FOUND: Color32 = Color32::from_rgb(255, 196, 0);

pub(super) struct Search {
    text: String,
    /// The matches the view last flew to: which text, and which one of them.
    shown: Option<(String, usize)>,
    focus: bool,
}

pub(super) struct Flight {
    from: View,
    to: View,
    start: f64,
}

fn matches(card: &Card, wanted: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(wanted);
    has(&card.text) || card.targets.iter().any(|t| has(&links::name(t)))
}

impl App {
    pub(super) fn open_search(&mut self) {
        let text = self.search.take().map_or(String::new(), |s| s.text);
        self.search = Some(Search {
            text,
            shown: None,
            focus: true,
        });
    }

    /// Cards that match, from top to bottom.
    pub(super) fn found(&self) -> Vec<CardId> {
        let wanted = self.search.as_ref().map(|s| s.text.trim().to_lowercase());
        let Some(wanted) = wanted.filter(|w| !w.is_empty()) else {
            return vec![];
        };
        let cards = self.board.cards.iter();
        let mut found: Vec<&Card> = cards.filter(|c| matches(c, &wanted)).collect();
        found.sort_by(|a, b| {
            let by_row = a.pos.y.total_cmp(&b.pos.y);
            by_row.then(a.pos.x.total_cmp(&b.pos.x))
        });
        found.iter().map(|c| c.id).collect()
    }

    pub(super) fn search_bar(&mut self, ctx: &egui::Context) {
        let found = self.found();
        let Some(search) = &mut self.search else {
            return;
        };
        let typed = search.text.trim().to_owned();
        // Something new was typed, or the board has changed under the search.
        let index = search.shown.as_ref().filter(|(t, _)| *t == typed);
        let mut index = index.map(|(_, i)| *i);
        let (mut step, mut close) = (0, false);
        let corner = self.canvas.right_top() + vec2(-16.0, 12.0);
        egui::Area::new(egui::Id::unique("search"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(corner)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let field = egui::TextEdit::singleline(&mut search.text)
                            .id(egui::Id::unique("search-text"))
                            .hint_text("Find on the board")
                            .desired_width(200.0);
                        let field = ui.add(field);
                        let (enter, back) =
                            ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                        if field.lost_focus() && enter {
                            step = if back { -1 } else { 1 };
                            field.request_focus();
                        }
                        if std::mem::take(&mut search.focus) {
                            field.request_focus();
                        }
                        let count = match (typed.is_empty(), found.len()) {
                            (true, _) => String::new(),
                            (_, 0) => "Nothing found".into(),
                            (_, all) => {
                                format!("{} of {all}", index.unwrap_or(0).min(all - 1) + 1)
                            }
                        };
                        ui.add_sized([92.0, 18.0], egui::Label::new(count));
                        if icons::button(ui, true, icons::CARET_LEFT, "Previous (Shift+Enter)")
                            .clicked()
                        {
                            step = -1;
                        }
                        if icons::button(ui, true, icons::CARET_RIGHT, "Next (Enter)").clicked() {
                            step = 1;
                        }
                        close = icons::button(ui, true, icons::X, "Close (Esc)").clicked();
                    });
                });
            });

        if close {
            self.search = None;
            return;
        }
        if found.is_empty() {
            return;
        }
        let count = found.len() as i32;
        let go = match index {
            None => Some(0),
            Some(i) if step != 0 => Some((i as i32 + step).rem_euclid(count) as usize),
            Some(_) => None,
        };
        if let Some(go) = go {
            index = Some(go);
            let shown = index.map(|i| (typed, i));
            search.shown = shown;
            self.fly_to(ctx, found[go]);
        }
    }

    /// Unfolds the branches a card is hidden in, selects it and moves the view there.
    pub(super) fn fly_to(&mut self, ctx: &egui::Context, id: CardId) {
        while self.board.hidden().contains(&id) {
            let folded = self.board.cards.iter().filter(|c| c.collapsed);
            let above = folded
                .map(|c| c.id)
                .find(|c| self.board.descendants(*c).contains(&id));
            let Some(card) = above.and_then(|above| self.board.card_mut(above)) else {
                break;
            };
            card.collapsed = false;
        }
        let Some(card) = self.board.card(id) else {
            return;
        };
        let rect = card.rect();
        let room = self.canvas.size() / (rect.size() + Vec2::splat(60.0));
        // Close enough to read, without zooming out if it already is.
        let zoom = self.view.zoom.clamp(1.0, 1.8).min(room.min_elem());
        let to = View {
            zoom,
            pan: self.canvas.center().to_vec2() - rect.center().to_vec2() * zoom,
        };
        self.select_only(id);
        self.selected_link = None;
        self.flight = Some(Flight {
            from: self.view,
            to,
            start: ctx.input(|i| i.time),
        });
    }

    /// Moves the view along, until it arrives or the user moves it.
    pub(super) fn fly(&mut self, ui: &Ui) {
        let Some(flight) = &self.flight else { return };
        let (time, moved) = ui.input(|i| {
            let scrolled = i.smooth_scroll_delta() != Vec2::ZERO || i.zoom_delta() != 1.0;
            (i.time, scrolled || i.pointer.any_down())
        });
        if moved {
            self.flight = None;
            return;
        }
        let t = ((time - flight.start) / FLIGHT).clamp(0.0, 1.0) as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        let (from, to) = (flight.from, flight.to);
        let zoom = from.zoom * (to.zoom / from.zoom).powf(eased);
        // Follows the middle of the view, so the path is straight on the board.
        let middle = self.canvas.center();
        let at = from.to_world(middle).lerp(to.to_world(middle), eased);
        self.view = View {
            zoom,
            pan: middle.to_vec2() - at.to_vec2() * zoom,
        };
        if t >= 1.0 {
            self.view = to;
            self.flight = None;
        }
        ui.ctx().request_repaint();
    }

    /// A yellow ring around everything found.
    pub(super) fn paint_found(&self, painter: &egui::Painter, hidden: &HashSet<CardId>) {
        for id in self.found() {
            if let Some(card) = self.board.card(id).filter(|c| !hidden.contains(&c.id)) {
                let rect = self.view.rect(card.rect()).expand(5.0);
                let ring = Stroke::new(3.0, FOUND);
                painter.rect_stroke(rect, 5.0, ring, StrokeKind::Outside);
            }
        }
    }
}
