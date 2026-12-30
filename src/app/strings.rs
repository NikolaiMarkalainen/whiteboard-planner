//! Strings between cards: finding, painting, naming and colouring them.

use super::*;

pub(super) const STRING: Color32 = Color32::from_rgb(142, 30, 36);
const STRING_COLORS: [Color32; 10] = [
    STRING,
    Color32::from_rgb(235, 130, 30),
    Color32::from_rgb(240, 200, 60),
    Color32::from_rgb(50, 150, 80),
    Color32::from_rgb(40, 150, 170),
    Color32::from_rgb(40, 100, 210),
    Color32::from_rgb(130, 60, 170),
    Color32::from_rgb(230, 90, 150),
    CHALK,
    INK,
];
const LABELS: [&str; 5] = ["blocks", "leads to", "needs", "knows", "same as"];
const LABEL_FONT: f32 = 13.0;

impl App {
    pub(super) fn string_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<(CardId, CardId)> {
        let near = |l: &&Link| {
            let visible = !hidden.contains(&l.from) && !hidden.contains(&l.to);
            let on_label = || self.label_rect(l).is_some_and(|r| r.contains(p));
            let on_thread = |points: Vec<Pos2>| {
                let mut parts = points.windows(2);
                parts.any(|w| distance_to_segment(p, w[0], w[1]) < 6.0)
            };
            let points = self.string_on_screen((l.from, Some(l.to)));
            visible && (on_label() || points.is_some_and(on_thread))
        };
        self.board.links.iter().rev().find(near).map(Link::ends)
    }

    pub(super) fn string_on_screen(&self, key: RopeKey) -> Option<Vec<Pos2>> {
        let points = self.physics.points(key)?;
        Some(points.iter().map(|p| self.view.to_screen(*p)).collect())
    }

    /// The paper tag halfway along a string, a little below the arrow so it hangs.
    fn label_rect(&self, link: &Link) -> Option<Rect> {
        if link.label.trim().is_empty() {
            return None;
        }
        let points = self.string_on_screen((link.from, Some(link.to)))?;
        let zoom = self.view.zoom;
        // Close enough for a click, without laying out the text.
        let width = link.label.chars().count() as f32 * LABEL_FONT * 0.55 + 18.0;
        let center = points[points.len() / 2] + vec2(0.0, 17.0 * zoom);
        Some(Rect::from_center_size(center, vec2(width, 21.0) * zoom))
    }

    pub(super) fn paint_strings(&self, painter: &egui::Painter) {
        for link in &self.board.links {
            if let Some(points) = self.string_on_screen((link.from, Some(link.to))) {
                let color = match self.selected_link == Some(link.ends()) {
                    true => SELECTED,
                    false => link.color.unwrap_or(STRING),
                };
                self.paint_string(painter, points, color);
            }
        }
        // On top of every thread, so none runs through the words.
        for link in &self.board.links {
            let middle = self.string_on_screen((link.from, Some(link.to)));
            let middle = middle.map(|points| points[points.len() / 2]);
            if let Some((rect, middle)) = self.label_rect(link).zip(middle) {
                self.paint_label(painter, link, rect, middle);
            }
        }
    }

    fn paint_label(&self, painter: &egui::Painter, link: &Link, rect: Rect, middle: Pos2) {
        let zoom = self.view.zoom;
        if LABEL_FONT * zoom < 3.5 {
            return;
        }
        let font = FontId::proportional(LABEL_FONT * zoom);
        let galley = painter.layout_no_wrap(link.label.trim().to_owned(), font, INK);
        let rect = Rect::from_center_size(rect.center(), galley.size() + vec2(18.0, 5.0) * zoom);
        let selected = self.selected_link == Some(link.ends());
        let color = link.color.unwrap_or(STRING);
        let radius = 1.5 * zoom;
        let shadow = rect.translate(vec2(1.0, 2.5) * zoom);
        painter.rect_filled(shadow, radius, Color32::from_black_alpha(80));
        let edge = match selected {
            true => Stroke::new(2.0, SELECTED),
            false => Stroke::new(0.9 * zoom, color),
        };
        let paper = Color32::from_rgb(244, 241, 232);
        painter.rect(rect, radius, paper, edge, StrokeKind::Inside);
        // The hole it hangs from.
        let hole = pos2(middle.x, rect.min.y);
        painter.circle_filled(hole, 2.0 * zoom, color);
        painter.galley(rect.center() - galley.size() / 2.0, galley, INK);
    }

    pub(super) fn paint_string(&self, painter: &egui::Painter, points: Vec<Pos2>, color: Color32) {
        let width = (1.9 * self.view.zoom).clamp(1.0, 5.0);
        // An arrowhead halfway along shows which card is the branch.
        let middle = points.len() / 2;
        let along = (points[middle + 1] - points[middle - 1]).normalized();
        let tip = points[middle] + along * width * 2.5;
        let back = tip - along * width * 5.0;
        let side = along.rot90() * width * 2.0;
        let long_enough = points[0].distance(points[points.len() - 1]) > 40.0;
        surface::paint_thread(painter, points, color, width, self.light());
        if long_enough {
            let head = vec![tip, back + side, back - side];
            painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
        }
    }

    /// The string being pulled out of a pin.
    pub(super) fn paint_loose_string(&self, painter: &egui::Painter, from: CardId) {
        if let Some(points) = self.string_on_screen((from, None)) {
            self.paint_string(painter, points, self.thread_color());
        }
    }

    /// The colour of new strings: what most strings on the board have.
    pub(super) fn thread_color(&self) -> Color32 {
        let colors = || self.board.links.iter().map(|l| l.color.unwrap_or(STRING));
        let count = |color| colors().filter(|c| *c == color).count();
        // The first of equals, so it doesn't jump around.
        let most = colors().rev().max_by_key(|c| count(*c));
        most.unwrap_or(self.string_color)
    }

    /// Ties two cards together in the current colour.
    pub(super) fn tie(&mut self, from: CardId, to: CardId) -> bool {
        let color = self.thread_color();
        let tied = self.board.link(from, to);
        if tied && let Some(link) = self.board.link_mut((from, to)) {
            link.color = Some(color).filter(|c| *c != STRING);
        }
        tied
    }

    /// Colours the selected string. With none selected, colours all strings, except
    /// those that were given a colour of their own.
    pub(super) fn set_thread_color(&mut self, color: Color32) {
        let stored = Some(color).filter(|c| *c != STRING);
        if let Some(ends) = self.selected_link {
            if let Some(link) = self.board.link_mut(ends) {
                link.color = stored;
            }
            return;
        }
        let before = self.thread_color();
        for link in &mut self.board.links {
            if link.color.unwrap_or(STRING) == before {
                link.color = stored;
            }
        }
        self.string_color = color;
    }

    pub(super) fn thread_color_menu(&mut self, ui: &mut Ui) {
        let mut links = self.board.links.iter();
        let selected = links.find(|l| self.selected_link == Some(l.ends()));
        let mut color = match selected {
            Some(link) => link.color.unwrap_or(STRING),
            None => self.thread_color(),
        };
        if color_wheel::button(
            ui,
            (icons::LINE_SEGMENT, "Thread"),
            &mut color,
            &STRING_COLORS,
        ) {
            self.set_thread_color(color);
        }
    }

    /// Name and direction of the selected string.
    pub(super) fn string_tools(&mut self, ui: &mut Ui) {
        let Some(link) = self
            .selected_link
            .and_then(|ends| self.board.link_mut(ends))
        else {
            return;
        };
        let field = egui::TextEdit::singleline(&mut link.label)
            .id(egui::Id::unique("string-label"))
            .hint_text("Write on the string")
            .desired_width(150.0);
        ui.add(field);
        menu(ui, Button::new("Suggestions"), |ui| {
            for label in LABELS {
                if ui.button(label).clicked() {
                    link.label = label.into();
                    ui.close();
                }
            }
        });

        if ui
            .button(icons::label(ui, icons::ARROWS_LEFT_RIGHT, "Turn around"))
            .on_hover_text("Point the arrow the other way")
            .clicked()
        {
            std::mem::swap(&mut link.from, &mut link.to);
            self.selected_link = Some(link.ends());
        }
    }
}
