//! Rubber stamps with words, and stickers.

use std::f32::consts::{PI, TAU};

use eframe::egui::epaint::TextShape;
use eframe::egui::{Mesh, Painter, emath::Rot2};

use super::*;
use crate::board::Symbol;

const RED: Color32 = Color32::from_rgb(196, 26, 36);
const GREEN: Color32 = Color32::from_rgb(28, 132, 66);
const BLUE: Color32 = Color32::from_rgb(30, 84, 180);
const ORANGE: Color32 = Color32::from_rgb(238, 126, 24);
const YELLOW: Color32 = Color32::from_rgb(250, 200, 40);
const PINK: Color32 = Color32::from_rgb(236, 72, 128);
pub(super) const COLORS: [Color32; 10] = [
    RED,
    ORANGE,
    YELLOW,
    GREEN,
    Color32::from_rgb(20, 150, 150),
    BLUE,
    Color32::from_rgb(120, 60, 180),
    PINK,
    Color32::from_rgb(110, 70, 40),
    INK,
];
const WORDS: [(&str, Color32); 8] = [
    ("SOLVED", GREEN),
    ("TOP SECRET", RED),
    ("URGENT", RED),
    ("APPROVED", GREEN),
    ("REJECTED", RED),
    ("SUSPECT", INK),
    ("IDEA", BLUE),
    ("ON HOLD", ORANGE),
];
const STICKERS: [(Symbol, Color32); 7] = [
    (Symbol::Arrow, RED),
    (Symbol::Question, BLUE),
    (Symbol::Exclamation, ORANGE),
    (Symbol::Check, GREEN),
    (Symbol::Cross, RED),
    (Symbol::Star, YELLOW),
    (Symbol::Heart, PINK),
];
/// Height of a stamp with words, and its font as a part of that.
const STAMP: f32 = 58.0;
pub(super) const FONT: f32 = 0.58;

/// What a click with the stamp tool puts on the board.
#[derive(Clone)]
pub(super) struct Loaded {
    symbol: Symbol,
    text: String,
    color: Color32,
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
    /// An outline to fill, as seen from the middle.
    filled: Vec<Vec2>,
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
            d.filled = points.collect();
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
            d.filled = points.collect();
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

fn paint_sticker(painter: &Painter, rect: Rect, symbol: Symbol, color: Color32, turn: f32) {
    let rot = Rot2::from_angle(turn);
    let size = rect.width();
    let place = |by: Vec2| move |p: &Vec2| rect.center() + rot * (*p * size) + by;
    let drawing = drawing(symbol);
    let width = 0.13 * size;
    let border = 0.09 * size;
    // From the bottom up: a soft shadow, the white edge it was cut out with, the colour.
    let drop = vec2(0.018, 0.035) * size;
    let layers = [
        (drop, border * 1.15, Color32::from_black_alpha(75)),
        (Vec2::ZERO, border, Color32::from_rgb(252, 251, 247)),
        (Vec2::ZERO, 0.0, color),
    ];
    for (i, (by, extra, color)) in layers.into_iter().enumerate() {
        let place = place(by);
        for stroke in &drawing.strokes {
            let points: Vec<Pos2> = stroke.iter().map(&place).collect();
            if i == 0 {
                // Without the round joints, which would show where they overlap.
                painter.line(rounded(points), Stroke::new(width + extra, color));
            } else {
                paint_stroke(painter, &points, width + extra, color);
            }
        }
        for dot in &drawing.dots {
            if i > 0 {
                painter.circle_filled(place(dot), width * 0.62 + extra / 2.0, color);
            }
        }
        if !drawing.filled.is_empty() {
            let points: Vec<Pos2> = drawing.filled.iter().map(&place).collect();
            let mut mesh = Mesh::default();
            mesh.colored_vertex(rect.center() + by, color);
            for p in &points {
                mesh.colored_vertex(*p, color);
            }
            let count = points.len() as u32;
            for i in 0..count {
                mesh.add_triangle(0, 1 + i, 1 + (i + 1) % count);
            }
            painter.add(Shape::mesh(mesh));
            let mut edge = points.clone();
            edge.push(points[0]);
            // Also rounds the points off.
            let width = extra + 0.045 * size;
            match i {
                0 => _ = painter.line(rounded(edge), Stroke::new(width, color)),
                _ => paint_stroke(painter, &edge, width, color),
            }
        }
    }
}

/// Cuts the corners off a line until it bends gently everywhere.
fn rounded(mut points: Vec<Pos2>) -> Vec<Pos2> {
    for _ in 0..3 {
        let mut smooth = vec![points[0]];
        for w in points.windows(2) {
            smooth.extend([w[0].lerp(w[1], 0.25), w[0].lerp(w[1], 0.75)]);
        }
        smooth.push(points[points.len() - 1]);
        points = smooth;
    }
    points
}

/// The width a stamp with these words needs, for its height.
fn words_width(ctx: &egui::Context, text: &str, height: f32) -> f32 {
    let font = FontId::proportional(FONT * STAMP);
    let text = shown(text);
    let width = ctx.fonts_mut(|f| f.layout_no_wrap(text, font, INK).size().x);
    (width / STAMP + 0.75) * height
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
    // Rubber never presses evenly, so the ink is thinner in places.
    let inking = |i: usize| {
        let noise = ((i * 7919 + text.len() * 31) % 101) as f32 / 100.0;
        color.gamma_multiply(0.62 + 0.38 * noise)
    };
    for (inset, width) in [(0.03, 0.065), (0.135, 0.025)] {
        let half = rect.size() / 2.0 - Vec2::splat(inset * height);
        let outline = rounded_outline(half, 0.14 * height);
        let mut mesh = Mesh::default();
        let count = outline.len() as u32;
        for (i, (p, normal)) in outline.into_iter().enumerate() {
            let color = inking(i);
            mesh.colored_vertex(center + rot * p, color);
            mesh.colored_vertex(center + rot * (p - normal * width * height), color);
        }
        for i in 0..count {
            let (a, b) = (2 * i, 2 * ((i + 1) % count));
            mesh.add_triangle(a, a + 1, b);
            mesh.add_triangle(a + 1, b, b + 1);
        }
        painter.add(Shape::mesh(mesh));
    }
    let font = FontId::proportional(FONT * height);
    if font.size < 3.0 {
        return;
    }
    // Bold, by printing it several times slightly apart.
    let ink = color.gamma_multiply(0.93);
    let galley = painter.layout_no_wrap(shown(text), font, ink);
    let weight = 0.013 * height;
    for by in [
        vec2(-1.0, -0.5),
        vec2(1.0, -0.5),
        vec2(-1.0, 0.5),
        vec2(1.0, 0.5),
    ] {
        let at = center + rot * (by * weight - galley.size() / 2.0);
        painter.add(TextShape::new(at, galley.clone(), ink).with_angle(turn));
    }
}

/// Points along a rectangle with round corners, and which way is out at each.
fn rounded_outline(half: Vec2, radius: f32) -> Vec<(Vec2, Vec2)> {
    let mut points = vec![];
    let corners = [
        vec2(1.0, -1.0),
        vec2(1.0, 1.0),
        vec2(-1.0, 1.0),
        vec2(-1.0, -1.0),
    ];
    for (i, corner) in corners.into_iter().enumerate() {
        let middle = corner * (half - Vec2::splat(radius));
        for step in 0..=6 {
            let out = Vec2::angled((i as f32 - 1.0 + step as f32 / 6.0) * PI / 2.0);
            points.push((middle + out * radius, out));
        }
        // Points along the side too, for the uneven ink.
        let next = corners[(i + 1) % 4] * (half - Vec2::splat(radius));
        let out = Vec2::angled(i as f32 * PI / 2.0);
        for step in 1..14 {
            points.push((middle.lerp(next, step as f32 / 14.0) + out * radius, out));
        }
    }
    points
}

trait Lerp {
    fn lerp(self, to: Self, t: f32) -> Self;
}

impl Lerp for Vec2 {
    fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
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
            _ => paint_sticker(painter, rect, symbol, color, turn),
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
            Symbol::Arrow => Vec2::splat(120.0),
            _ => Vec2::splat(84.0),
        };
        // Nobody stamps perfectly straight.
        let wobble = ((self.next_id * 37) % 11 - 6) as f32;
        let turn = match symbol {
            Symbol::Words => wobble * 0.028,
            Symbol::Arrow => 0.0,
            _ => wobble * 0.02,
        };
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
            Button::new("Stamps").selected(self.tool == Tool::Stamp),
            |ui| {
                ui.set_width(330.0);
                egui::Grid::new("words")
                    .spacing(vec2(8.0, 8.0))
                    .show(ui, |ui| {
                        for (i, (text, color)) in WORDS.into_iter().enumerate() {
                            let (rect, response) = shelf(ui, vec2(155.0, 46.0));
                            let height = 32.0;
                            let size = vec2(words_width(ui.ctx(), text, height), height);
                            let rect = Rect::from_center_size(rect.center(), size);
                            paint_words(ui.painter(), rect, text, color, -0.03);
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
                ui.weak("Double-click a stamp on the board to change its words.");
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
        color_wheel::button(ui, "Colour", &mut self.loaded.color, &COLORS);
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
