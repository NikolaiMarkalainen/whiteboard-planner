//! Rubber stamps with words, and stickers.

use std::f32::consts::{PI, TAU};

use eframe::egui::epaint::TextShape;
use eframe::egui::{Painter, emath::Rot2};

use super::*;
use crate::board::Symbol;

const RED: Color32 = Color32::from_rgb(150, 30, 34);
const GREEN: Color32 = Color32::from_rgb(44, 98, 62);
const BLUE: Color32 = Color32::from_rgb(38, 70, 126);
const ORANGE: Color32 = Color32::from_rgb(176, 98, 34);
const YELLOW: Color32 = Color32::from_rgb(150, 118, 34);
const PINK: Color32 = Color32::from_rgb(150, 60, 90);
pub(super) const COLORS: [Color32; 10] = [
    RED,
    ORANGE,
    YELLOW,
    GREEN,
    Color32::from_rgb(36, 108, 110),
    BLUE,
    Color32::from_rgb(92, 62, 128),
    PINK,
    Color32::from_rgb(110, 70, 40),
    INK,
];
const WORDS: [(&str, Color32); 6] = [
    ("APPROVED", GREEN),
    ("REJECTED", RED),
    ("SOLVED", GREEN),
    ("URGENT", RED),
    ("ON HOLD", ORANGE),
    ("CONFIDENTIAL", INK),
];
const STICKERS: [(Symbol, Color32); 5] = [
    (Symbol::Arrow, RED),
    (Symbol::Question, BLUE),
    (Symbol::Exclamation, ORANGE),
    (Symbol::Check, GREEN),
    (Symbol::Cross, RED),
];
/// Height of a stamp with words, and its font as a part of that.
const STAMP: f32 = 38.0;
pub(super) const FONT: f32 = 0.46;

/// What a click with the stamp tool puts on the board.
#[derive(Clone)]
pub(super) struct Loaded {
    symbol: Symbol,
    text: String,
    pub(super) color: Color32,
}

impl Default for Loaded {
    fn default() -> Self {
        Self {
            symbol: Symbol::Words,
            text: "SOLVED".into(),
            color: GREEN,
        }
    }
}

/// The parts of a sticker, in a square from -0.5 to 0.5.
#[derive(Default)]
struct Drawing {
    strokes: Vec<Vec<Vec2>>,
    dots: Vec<Vec2>,
    /// A closed shape.
    outline: Vec<Vec2>,
}

fn drawing(symbol: Symbol) -> Drawing {
    let mut d = Drawing::default();
    match symbol {
        Symbol::Words => {}
        Symbol::Arrow => {
            // A shaft with a slight swing, like one drawn by hand.
            let shaft = (0..=16).map(|i| {
                let t = i as f32 / 16.0;
                vec2(-0.42 + 0.80 * t, 0.10 * (1.0 - t) - 0.13 * (t * PI).sin())
            });
            d.strokes.push(shaft.collect());
            d.strokes
                .push(vec![vec2(0.17, -0.25), vec2(0.39, 0.0), vec2(0.13, 0.21)]);
        }
        Symbol::Question => {
            let hook = (0..=20).map(|i| {
                let a = -PI + 1.42 * PI * i as f32 / 20.0;
                vec2(0.0, -0.2) + Vec2::angled(a) * 0.2
            });
            let mut hook: Vec<Vec2> = hook.collect();
            hook.extend([vec2(0.0, 0.07), vec2(0.0, 0.16)]);
            d.strokes.push(hook);
            d.dots.push(vec2(0.0, 0.38));
        }
        Symbol::Exclamation => {
            d.strokes.push(vec![vec2(0.0, -0.38), vec2(0.0, 0.13)]);
            d.dots.push(vec2(0.0, 0.38));
        }
        Symbol::Check => {
            d.strokes.push(vec![
                vec2(-0.32, 0.03),
                vec2(-0.09, 0.27),
                vec2(0.35, -0.28),
            ]);
        }
        Symbol::Cross => {
            d.strokes.push(vec![vec2(-0.27, -0.27), vec2(0.27, 0.27)]);
            d.strokes.push(vec![vec2(0.27, -0.27), vec2(-0.27, 0.27)]);
        }
        Symbol::Star => {
            let points = (0..10).map(|i| {
                let radius = if i % 2 == 0 { 0.4 } else { 0.19 };
                vec2(0.0, 0.02) + Vec2::angled(-PI / 2.0 + i as f32 * TAU / 10.0) * radius
            });
            d.outline = points.collect();
        }
        Symbol::Heart => {
            let points = (0..90).map(|i| {
                let a = i as f32 * TAU / 90.0;
                let x = 16.0 * a.sin().powi(3);
                let y = 13.0 * a.cos()
                    - 5.0 * (2.0 * a).cos()
                    - 2.0 * (3.0 * a).cos()
                    - (4.0 * a).cos();
                vec2(x, -y - 2.0) * 0.024
            });
            d.outline = points.collect();
        }
    }
    d
}

/// A line with round joints and ends.
fn paint_stroke(painter: &Painter, points: &[Pos2], width: f32, color: Color32) {
    // Piece by piece, because a single line grows spikes at sharp corners.
    for w in points.windows(2) {
        painter.line_segment([w[0], w[1]], Stroke::new(width, color));
    }
    for p in points {
        painter.circle_filled(*p, width / 2.0, color);
    }
}

/// Drawn straight on the board, as if with a broad marker.
fn paint_sticker(painter: &Painter, rect: Rect, symbol: Symbol, color: Color32, turn: f32) {
    let rot = Rot2::from_angle(turn);
    let size = rect.width();
    let place = |p: &Vec2| rect.center() + rot * (*p * size);
    let drawing = drawing(symbol);
    let width = 0.06 * size;
    for stroke in &drawing.strokes {
        let points: Vec<Pos2> = stroke.iter().map(place).collect();
        paint_stroke(painter, &points, width, color);
    }
    for dot in &drawing.dots {
        painter.circle_filled(place(dot), width * 0.68, color);
    }
    if !drawing.outline.is_empty() {
        let mut points: Vec<Pos2> = drawing.outline.iter().map(place).collect();
        points.push(points[0]);
        paint_stroke(painter, &points, width * 0.8, color);
    }
}

/// Spaced out a little, as capitals on printed forms are.
fn words(ctx: &egui::Context, text: &str, height: f32, color: Color32) -> Arc<egui::Galley> {
    let format = egui::text::TextFormat {
        font_id: FontId::proportional(FONT * height),
        extra_letter_spacing: 0.05 * height,
        color,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(&shown(text), 0.0, format);
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// The width a stamp with these words needs, for its height.
fn words_width(ctx: &egui::Context, text: &str, height: f32) -> f32 {
    let width = words(ctx, text, STAMP, INK).size().x;
    (width / STAMP + 0.65) * height
}

fn shown(text: &str) -> String {
    match text.trim() {
        "" => "STAMP".into(),
        text => text.to_uppercase(),
    }
}

fn paint_words(painter: &Painter, rect: Rect, text: &str, color: Color32, turn: f32) {
    let rot = Rot2::from_angle(turn);
    let (center, height) = (rect.center(), rect.height());
    let line = 0.045 * height;
    let frame = rect.shrink(line / 2.0);
    let corners = [
        frame.left_top(),
        frame.right_top(),
        frame.right_bottom(),
        frame.left_bottom(),
    ];
    let corners = corners.map(|p| center + rot * (p - center));
    let paper = Color32::from_rgb(246, 245, 241);
    let edge = Stroke::new(line, color);
    painter.add(Shape::convex_polygon(corners.to_vec(), paper, edge));
    if FONT * height < 3.0 {
        return;
    }
    // Printed twice, a hair apart, for a slightly heavier letter.
    let galley = words(painter.ctx(), text, height, color);
    for by in [-0.007, 0.007] {
        let at = center + rot * (vec2(by * height, 0.0) - galley.size() / 2.0);
        painter.add(TextShape::new(at, galley.clone(), color).with_angle(turn));
    }
}

pub(super) fn turn_of(card: &Card) -> f32 {
    match card.content {
        Content::Stamp { turn, .. } => turn,
        _ => 0.0,
    }
}

/// Whether a point is on the card, allowing for a stamp being turned.
pub(super) fn touches(card: &Card, p: Pos2) -> bool {
    let center = card.rect().center();
    let straight = Rot2::from_angle(-turn_of(card)) * (p - center);
    card.rect().contains(center + straight)
}

/// The corners of a card where they really are, clockwise from the top left.
pub(super) fn corners(card: &Card) -> [Pos2; 4] {
    let rect = card.rect();
    let rot = Rot2::from_angle(turn_of(card));
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    corners.map(|p| rect.center() + rot * (p - rect.center()))
}

impl App {
    pub(super) fn paint_stamp(&self, painter: &Painter, card: &Card, editing: bool) {
        let Content::Stamp {
            symbol,
            color,
            turn,
        } = card.content
        else {
            return;
        };
        let rect = self.view.rect(card.rect());
        match symbol {
            // The words are typed straight.
            Symbol::Words if editing => {
                let edge = Stroke::new(2.0, color);
                painter.rect(rect, 4.0, CHALK, edge, StrokeKind::Inside);
            }
            Symbol::Words => paint_words(painter, rect, &card.text, color, turn),
            _ => {
                // Dark ink would vanish on a dark board.
                let dark = readable_on(self.board.color) == CHALK;
                let lighter = if dark { 0.35 } else { 0.0 };
                let color = color.lerp_to_gamma(Color32::WHITE, lighter);
                paint_sticker(painter, rect, symbol, color, turn);
            }
        }
    }

    /// The card a click at this spot would make.
    fn loaded_card(&self, ctx: &egui::Context, at: Pos2) -> Card {
        let Loaded {
            symbol,
            text,
            color,
        } = self.loaded.clone();
        let size = match symbol {
            Symbol::Words => vec2(words_width(ctx, &text, STAMP), STAMP),
            Symbol::Arrow => Vec2::splat(72.0),
            _ => Vec2::splat(44.0),
        };
        let turn = 0.0;
        let content = Content::Stamp {
            symbol,
            color,
            turn,
        };
        Card::new(
            self.next_id,
            Rect::from_center_size(at, size),
            text,
            content,
        )
    }

    pub(super) fn press_stamp(&mut self, ctx: &egui::Context, at: Pos2) {
        let card = self.loaded_card(ctx, at);
        self.next_id += 1;
        self.clear_selection();
        self.selected_link = None;
        self.board.cards.push(card);
        self.sounds.play(Sound::Stamp);
    }

    /// The stamp that follows the pointer.
    pub(super) fn paint_loaded(&self, painter: &Painter, at: Pos2) {
        let card = self.loaded_card(painter.ctx(), self.view.to_world(at));
        let mut painter = painter.clone();
        painter.multiply_opacity(0.65);
        self.paint_stamp(&painter, &card, false);
    }

    /// Keeps the frame around the words when they change.
    pub(super) fn fit_stamp(&mut self, ctx: &egui::Context, id: CardId) {
        if let Some(card) = self.board.card_mut(id)
            && let Content::Stamp {
                symbol: Symbol::Words,
                ..
            } = card.content
        {
            let center = card.rect().center();
            let size = vec2(words_width(ctx, &card.text, card.size.y), card.size.y);
            // Unchanged words shouldn't make a new undo step out of rounding.
            if (size - card.size).length() > 0.5 {
                (card.pos, card.size) = (center - size / 2.0, size);
            }
        }
    }

    pub(super) fn stamp_menu(&mut self, ui: &mut Ui) {
        let mut picked = None;
        menu(
            ui,
            Button::new(icons::label(ui, icons::STAMP, "Stamps"))
                .selected(self.tool == Tool::Stamp),
            |ui| {
                ui.set_width(330.0);
                egui::Grid::new("words")
                    .spacing(vec2(8.0, 8.0))
                    .show(ui, |ui| {
                        for (i, (text, color)) in WORDS.into_iter().enumerate() {
                            let (rect, response) = shelf(ui, vec2(155.0, 46.0));
                            let height = 28.0;
                            let size = vec2(words_width(ui.ctx(), text, height), height);
                            let rect = Rect::from_center_size(rect.center(), size);
                            paint_words(ui.painter(), rect, text, color, 0.0);
                            if response.clicked() {
                                picked = Some((Symbol::Words, text, color));
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for (symbol, color) in STICKERS {
                        let (rect, response) = shelf(ui, Vec2::splat(42.0));
                        paint_sticker(ui.painter(), rect.shrink(3.0), symbol, color, 0.0);
                        if response.clicked() {
                            picked = Some((symbol, "", color));
                        }
                    }
                });
                ui.weak("K takes the last stamp again. Double-click one on the board to change its words.");
                if picked.is_some() {
                    ui.close();
                }
            },
        );
        if let Some((symbol, text, color)) = picked {
            let text = text.into();
            self.loaded = Loaded {
                symbol,
                text,
                color,
            };
            self.tool = Tool::Stamp;
        }
    }

    pub(super) fn stamp_options(&mut self, ui: &mut Ui) {
        color_wheel::button(
            ui,
            (icons::PALETTE, "Colour"),
            &mut self.loaded.color,
            &COLORS,
        );
        if self.loaded.symbol == Symbol::Words {
            let field = egui::TextEdit::singleline(&mut self.loaded.text)
                .hint_text("Words")
                .desired_width(150.0);
            ui.add(field);
        }
    }
}

/// A place in the menu for a stamp, on paper so that dark ones show.
fn shelf(ui: &mut Ui, size: Vec2) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let paper = match response.hovered() {
        true => Color32::WHITE,
        false => Color32::from_rgb(226, 220, 206),
    };
    ui.painter().rect_filled(rect, 6.0, paper);
    (rect, response.on_hover_cursor(CursorIcon::PointingHand))
}
