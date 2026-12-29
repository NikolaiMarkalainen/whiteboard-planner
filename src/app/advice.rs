//! Rubber duck debugging: explaining a problem to the duck, which only asks questions.

use super::*;

const QUESTIONS: [&str; 14] = [
    "What did you expect to happen?",
    "And what happened instead?",
    "What changed since it last worked?",
    "Can you make it happen again?",
    "Explain it to me one line at a time.",
    "What are you assuming without having checked?",
    "Did you read the whole error message?",
    "Is it really running the code you just changed?",
    "What is the smallest example that still goes wrong?",
    "What have you already ruled out?",
    "Which part are you least sure about?",
    "What would you tell a friend to try?",
    "Quack. Could it be a typo?",
    "When did you last take a break?",
];
/// Seconds a question stays, unless something else is clicked first.
const PATIENCE: f64 = 25.0;
const POP: f64 = 0.22;

impl App {
    pub(super) fn ask(&mut self, time: f64) {
        let next = self.asked.map_or(0, |(i, _)| (i + 1) % QUESTIONS.len());
        self.asked = Some((next, time));
        self.asking = true;
    }

    #[cfg(test)]
    pub(super) fn question(&self) -> Option<&'static str> {
        self.asked
            .filter(|_| self.asking)
            .map(|(i, _)| QUESTIONS[i])
    }

    pub(super) fn update_question(&mut self, ui: &Ui) {
        let Some((_, since)) = self.asked.filter(|_| self.asking) else {
            return;
        };
        let left = since + PATIENCE - ui.input(|i| i.time);
        if left <= 0.0 || self.board.duck.is_none() {
            self.asking = false;
        } else if left > PATIENCE - POP {
            ui.ctx().request_repaint();
        } else {
            let left = Duration::from_secs_f64(left);
            ui.ctx().request_repaint_after(left);
        }
    }

    /// The question in a speech bubble, always large enough to read.
    pub(super) fn paint_question(&self, painter: &egui::Painter) {
        let (Some(duck), Some((index, since))) = (self.duck(), self.asked) else {
            return;
        };
        if !self.asking {
            return;
        }
        let t = ((painter.ctx().input(|i| i.time) - since) / POP).clamp(0.0, 1.0) as f32;
        // Pops up a little too large, then settles.
        let grown = 1.0 + 0.7 * (t - 1.0).powi(3) + 0.35 * (t - 1.0).powi(2) * t * 2.0;
        let size = (19.0 * self.view.zoom.clamp(0.85, 1.6)) * grown.max(0.3);
        let text = painter.layout(
            QUESTIONS[index].to_owned(),
            FontId::proportional(size),
            INK,
            size * 13.5,
        );
        let hint = match index {
            0 => "Click me again for another question",
            _ => "",
        };
        let hint = painter.layout_no_wrap(
            hint.to_owned(),
            FontId::proportional(size * 0.62),
            Color32::from_gray(120),
        );
        let gap = if index == 0 { size * 0.4 } else { 0.0 };
        let hint_height = if index == 0 { hint.size().y } else { 0.0 };
        let inner = vec2(
            text.size().x.max(hint.size().x),
            text.size().y + gap + hint_height,
        );
        let bubble = inner + vec2(1.6, 1.1) * size;

        let reach = surface::DUCK * self.view.zoom;
        let middle = self.view.to_screen(duck);
        let room = self.canvas.shrink(10.0);
        let above = middle.y - reach * 1.05 - size * 1.1 - bubble.y >= room.min.y;
        let (tip, center_y) = match above {
            true => {
                let tip = middle.y - reach * 0.9;
                (tip, tip - size * 1.1 - bubble.y / 2.0)
            }
            false => {
                let tip = middle.y + reach * 0.95;
                (tip, tip + size * 1.1 + bubble.y / 2.0)
            }
        };
        let left = room.min.x + bubble.x / 2.0;
        let right = (room.max.x - bubble.x / 2.0).max(left);
        let center = pos2((middle.x - bubble.x * 0.3).clamp(left, right), center_y);
        let rect = Rect::from_center_size(center, bubble);
        let radius = size * 0.8;
        let paper = Color32::from_rgb(255, 254, 249);

        let shadow = egui::Shadow {
            offset: [2, 5],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        painter.add(shadow.as_shape(rect, radius));
        // The tail points at the duck, from wherever the bubble ended up.
        let inset = radius + size * 0.5;
        let root = middle.x.clamp(rect.min.x + inset, rect.max.x - inset);
        let edge = if above {
            rect.max.y - 1.0
        } else {
            rect.min.y + 1.0
        };
        let tail = vec![
            pos2(root - size * 0.5, edge),
            pos2(root + size * 0.5, edge),
            pos2(middle.x, tip),
        ];
        painter.add(Shape::convex_polygon(tail, paper, Stroke::NONE));
        painter.rect_filled(rect, radius, paper);
        let mut at = rect.center() - inner / 2.0;
        let height = text.size().y;
        painter.galley(at, text, INK);
        at.y += height + gap;
        painter.galley(at, hint, INK);
    }
}
