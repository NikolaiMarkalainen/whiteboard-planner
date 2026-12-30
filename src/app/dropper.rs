//! The eyedropper: picks up a colour from anything on the board.

use super::*;

/// The image last picked from, kept because decoding it for every move would be slow.
#[derive(Default)]
pub(super) struct Sampled(Option<(Arc<Vec<u8>>, Option<egui::ColorImage>)>);

impl Sampled {
    /// The pixel at a place in the image, from 0 to 1 in both directions.
    fn pixel(&mut self, data: &Arc<Vec<u8>>, at: Vec2) -> Option<Color32> {
        if !self.0.as_ref().is_some_and(|(d, _)| Arc::ptr_eq(d, data)) {
            self.0 = Some((data.clone(), photo::decode(data).ok()));
        }
        let image = self.0.as_ref()?.1.as_ref()?;
        let [width, height] = image.resolution();
        let x = (at.x * width as f32) as usize;
        let y = (at.y * height as f32) as usize;
        let pixel = image
            .pixels()
            .get(y.min(height - 1) * width + x.min(width - 1))?;
        Some(pixel.to_opaque())
    }
}

impl App {
    pub(super) fn take_dropper(&mut self) {
        if self.tool != Tool::Dropper {
            self.before_dropper = self.tool;
            self.tool = Tool::Dropper;
        }
    }

    /// The colour of what is under the pointer, without light and shadow. Notes give
    /// the colour they were given, and photos the exact pixel.
    pub(super) fn color_at(&mut self, p: Pos2, hidden: &HashSet<CardId>) -> Option<Color32> {
        if let Some(ends) = self.string_at(p, hidden) {
            let link = self.board.links.iter().find(|l| l.ends() == ends)?;
            return Some(link.color.unwrap_or(strings::STRING));
        }
        if let Some(ink) = self.ink_at(p) {
            return Some(self.board.ink[ink].color);
        }
        let world = self.view.to_world(p);
        let Some(card) = self.card_at(p, hidden) else {
            let on_board = self.board.area.contains(world);
            return on_board.then_some(self.board.color);
        };
        let within = |r: Rect| (world - r.min) / r.size();
        if let Some(i) = thumbs(card).iter().position(|r| r.contains(world)) {
            // Thumbnails are cropped to a square around the middle.
            let (data, at) = (card.attachments[i].clone(), within(thumbs(card)[i]));
            self.sampled.pixel(&data, Vec2::splat(0.5))?;
            let size = self.sampled.0.as_ref()?.1.as_ref()?.resolution();
            let size = vec2(size[0] as f32, size[1] as f32);
            let part = Vec2::splat(size.min_elem()) / size;
            return self
                .sampled
                .pixel(&data, Vec2::splat(0.5) + (at - Vec2::splat(0.5)) * part);
        }
        match &card.content {
            Content::Note { color }
            | Content::Text { color, .. }
            | Content::Area { color }
            | Content::Stamp { color, .. } => Some(*color),
            Content::Image(data) => {
                let photo = photo_rect(card);
                if !photo.contains(world) {
                    return Some(Color32::WHITE);
                }
                let (data, at) = (data.clone(), within(photo));
                self.sampled.pixel(&data, at)
            }
        }
    }

    /// Gives the colour to whatever is selected, or else to the tool used before.
    pub(super) fn drop_color(&mut self, color: Color32) {
        let hex = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
        self.tool = self.before_dropper;
        let selected = !self.selection.is_empty() || !self.ink_selection.is_empty();
        if self.selected_link.is_some() {
            self.set_thread_color(color);
        }
        for i in &self.ink_selection {
            if let Some(ink) = self.board.ink.get_mut(*i) {
                *ink = ink.recolored(color);
            }
        }
        for card in &mut self.board.cards {
            if self.selection.contains(&card.id)
                && let Content::Note { color: c }
                | Content::Text { color: c, .. }
                | Content::Area { color: c }
                | Content::Stamp { color: c, .. } = &mut card.content
            {
                *c = color;
            }
        }
        if selected || self.selected_link.is_some() {
            self.status = format!("Coloured the selection {hex}");
            return;
        }
        if self.tool == Tool::Stamp {
            self.loaded.color = color;
            self.status = format!("The stamp is now {hex}");
            return;
        }
        self.pen_color = Some(color);
        if self.tool != Tool::Text {
            self.tool = Tool::Pen;
        }
        self.status = format!("The pen is now {hex}");
    }

    /// The colour about to be picked, beside the pointer.
    pub(super) fn paint_dropper(
        &mut self,
        painter: &egui::Painter,
        p: Pos2,
        hidden: &HashSet<CardId>,
    ) {
        let Some(color) = self.color_at(p, hidden) else {
            return;
        };
        let center = p + vec2(26.0, -26.0);
        painter.circle_filled(center, 19.0, Color32::from_black_alpha(110));
        painter.circle_filled(center, 17.0, Color32::WHITE);
        painter.circle_filled(center, 14.0, color);
    }
}
