//! Named areas: parts of the board with a title, which carry whatever is on them.

use super::*;

pub(super) const HEADER: f32 = 40.0;
pub(super) const TITLE_FONT: f32 = 17.0;
const EDGE: f32 = 9.0;

/// The strip that an area is picked up by, and the title written on it.
pub(super) fn title_rect(card: &Card) -> Rect {
    let left_top = card.pos + vec2(16.0, 9.0);
    let width = (card.size.x - 32.0).max(40.0);
    Rect::from_min_size(left_top, vec2(width, HEADER - 14.0))
}

/// Whether a point is on something you can take hold of. The inside of an area is as
/// good as empty board, so notes can be added and boxes dragged there.
pub(super) fn touches(card: &Card, p: Pos2) -> bool {
    let rect = card.rect();
    if !card.is_area() {
        return stamps::touches(card, p);
    }
    let mut inside = rect.shrink(EDGE);
    inside.min.y = rect.min.y + HEADER;
    rect.contains(p) && !inside.contains(p)
}

/// Leaves room for the title above the cards.
pub(super) fn around_cards(bounds: Rect) -> Rect {
    let mut rect = bounds.expand(30.0);
    rect.min.y -= HEADER - 6.0;
    rect
}

impl App {
    /// An area around whatever is selected, or else an empty one in the middle.
    pub(super) fn add_area(&mut self) {
        let around = self.bounds_of(&self.selection, &self.ink_selection);
        let rect = match around {
            Some(bounds) => around_cards(bounds),
            None => Rect::from_center_size(self.center(), vec2(520.0, 360.0)),
        };
        let color = self.area_color;
        let content = Content::Area { color };
        let id = self.add_card(rect.center(), rect.size(), String::new(), content);
        self.board.raise(&HashSet::new());
        self.editing = Some((id, true));
    }

    fn bounds_of(&self, cards: &HashSet<CardId>, ink: &BTreeSet<usize>) -> Option<Rect> {
        let board = &self.board;
        let cards = board.cards.iter().filter(|c| cards.contains(&c.id));
        let ink = ink.iter().filter_map(|i| board.ink.get(*i));
        let bounds = cards.map(Card::rect).chain(ink.map(|i| i.bounds));
        bounds.reduce(|a, b| a.union(b))
    }

    /// Adds what lies on the given areas, and on areas on those.
    pub(super) fn add_contents(&self, cards: &mut HashSet<CardId>, ink: &mut BTreeSet<usize>) {
        let areas = self.board.cards.iter().filter(|c| c.is_area());
        let mut areas: Vec<&Card> = areas.collect();
        while let Some(i) = areas.iter().position(|a| cards.contains(&a.id)) {
            let area = areas.swap_remove(i);
            cards.extend(self.board.contents(area));
            let rect = area.rect();
            let on = |(_, ink): &(usize, &Ink)| rect.contains(ink.bounds.center());
            ink.extend(self.board.ink.iter().enumerate().filter(on).map(|(i, _)| i));
        }
    }

    pub(super) fn paint_area(&self, painter: &egui::Painter, card: &Card, color: Color32) {
        let zoom = self.view.zoom;
        let rect = self.view.rect(card.rect());
        let radius = 3.0 * zoom;
        let dark = readable_on(self.board.color) == CHALK;
        let pale = color.lerp_to_gamma(Color32::WHITE, 0.4);
        let tint = pale.gamma_multiply(if dark { 0.12 } else { 0.24 });
        painter.rect_filled(rect, radius, tint);
        let line = Stroke::new(
            (1.6 * zoom).max(1.0),
            color.lerp_to_gamma(Color32::BLACK, 0.12),
        );
        let shade = Stroke::new(line.width, Color32::from_black_alpha(60));
        let below = rect.translate(vec2(0.8, 1.6) * zoom);
        painter.rect_stroke(below, radius, shade, StrokeKind::Inside);
        painter.rect_stroke(rect, radius, line, StrokeKind::Inside);

        let title = self.view.rect(title_rect(card));
        let editing = self.editing.is_some_and(|(id, _)| id == card.id);
        let text = match card.text.trim() {
            "" if editing => "",
            "" => "Untitled",
            text => text,
        };
        let font = FontId::proportional(TITLE_FONT * zoom);
        let ink = readable_on(self.board.color);
        let galley = painter.layout_no_wrap(text.to_owned(), font, ink);
        if editing {
            // Paper to type on, whatever the board looks like.
            let paper = title.expand2(vec2(8.0, 1.0) * zoom);
            painter.rect_filled(paper, 2.0 * zoom, CHALK);
        }
        if !editing && TITLE_FONT * zoom > 3.0 {
            let clip = title.expand2(vec2(4.0, 6.0) * zoom);
            let at = pos2(title.min.x, title.center().y - galley.size().y / 2.0);
            let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
            painter.galley(at, galley, ink);
        }
    }

    /// Colour of the selected areas and stamps.
    pub(super) fn area_tools(&mut self, ui: &mut Ui) {
        let picked = |c: &Card| match c.content {
            Content::Area { color } => Some((color, true)),
            Content::Stamp { color, .. } => Some((color, false)),
            _ => None,
        };
        let mut cards = self.board.cards.iter();
        let first = cards.find_map(|c| picked(c).filter(|_| self.selection.contains(&c.id)));
        let Some((mut color, area)) = first else {
            return;
        };
        let presets = if area { &NOTE_COLORS } else { &stamps::COLORS };
        if color_wheel::button(ui, (icons::PALETTE, "Colour"), &mut color, presets) {
            for card in &mut self.board.cards {
                if self.selection.contains(&card.id)
                    && let Content::Area { color: c } | Content::Stamp { color: c, .. } =
                        &mut card.content
                {
                    *c = color;
                }
            }
            if area {
                self.area_color = color;
            }
        }
        let selected = |c: &&Card| self.selection.contains(&c.id);
        let mut stamps = self.board.cards.iter().filter(selected);
        let first = stamps.find_map(|c| match c.content {
            Content::Stamp { background, .. } => Some(background),
            _ => None,
        });
        if let Some(mut picked) = first
            && stamps::background_button(ui, &mut picked)
        {
            for card in &mut self.board.cards {
                if self.selection.contains(&card.id)
                    && let Content::Stamp { background, .. } = &mut card.content
                {
                    *background = picked;
                }
            }
        }
        if let Some(id) = self.single_selection()
            && let Some(card) = self.board.card_mut(id)
            && let Content::Stamp { turn, .. } = &mut card.content
        {
            let mut degrees = turn.to_degrees();
            let slider = egui::Slider::new(&mut degrees, -180.0..=180.0);
            let slider = slider.suffix("°").fixed_decimals(0).text("Turn");
            if ui.add(slider).changed() {
                *turn = degrees.to_radians();
            }
        }
    }
}
