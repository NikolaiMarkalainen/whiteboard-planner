//! Copying cards and drawings, with the strings between them.

use super::*;

/// Things copied from a board.
#[derive(Clone, Default)]
pub(super) struct Clip {
    cards: Vec<Card>,
    links: Vec<Link>,
    ink: Vec<Ink>,
    /// What went on the system clipboard, to tell whether that has changed since.
    text: String,
}

impl Clip {
    fn center(&self) -> Pos2 {
        let cards = self.cards.iter().map(Card::rect);
        let bounds = cards.chain(self.ink.iter().map(|i| i.bounds));
        let bounds = bounds.reduce(|a, b| a.union(b));
        bounds.map_or(Pos2::ZERO, |b| b.center())
    }
}

impl App {
    /// The selection, along with whatever is folded into it or lies on it.
    fn clip_selection(&self) -> Clip {
        let (ids, ink) = self.carried(false);
        let board = &self.board;
        let cards: Vec<Card> = board
            .cards
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();
        let texts = cards.iter().map(|c| c.text.trim());
        let texts: Vec<&str> = texts.filter(|t| !t.is_empty()).collect();
        let text = match texts.is_empty() {
            true => "Whiteboard cards".into(),
            false => texts.join("\n\n"),
        };
        let inside = |l: &&Link| ids.contains(&l.from) && ids.contains(&l.to);
        Clip {
            links: board.links.iter().filter(inside).cloned().collect(),
            ink: ink.iter().map(|i| board.ink[*i].clone()).collect(),
            cards,
            text,
        }
    }

    #[cfg(test)]
    pub(super) fn clip_text(&self) -> &str {
        &self.clip.text
    }

    /// Returns whether there was anything to copy.
    pub(super) fn copy(&mut self, ctx: &egui::Context) -> bool {
        if self.selection.is_empty() && self.ink_selection.is_empty() {
            return false;
        }
        self.clip = self.clip_selection();
        ctx.copy_text(self.clip.text.clone());
        true
    }

    pub(super) fn cut(&mut self, ctx: &egui::Context) {
        if self.copy(ctx) {
            // Everything that was copied goes, not only the selection itself.
            let (cards, ink) = self.carried(false);
            (self.selection, self.ink_selection) = (cards, ink);
            self.delete_selected();
        }
    }

    pub(super) fn duplicate(&mut self) {
        let clip = self.clip_selection();
        let at = clip.center() + Vec2::splat(30.0);
        self.put(clip, at);
    }

    /// Pastes copied cards if that is what `text` from the clipboard stands for.
    pub(super) fn paste_cards(&mut self, text: &str, at: Pos2) -> bool {
        // Windows turns line breaks into two characters on the way.
        let same = |a: &str, b: &str| a.lines().eq(b.lines());
        let ours = !self.clip.text.is_empty() && same(&self.clip.text, text);
        if ours {
            self.put(self.clip.clone(), at);
        }
        ours
    }

    fn put(&mut self, clip: Clip, center: Pos2) {
        let by = center - clip.center();
        self.clear_selection();
        self.selected_link = None;
        let mut new_ids = HashMap::new();
        for mut card in clip.cards {
            new_ids.insert(card.id, self.next_id);
            card.id = self.next_id;
            card.pos += by;
            self.next_id += 1;
            self.selection.insert(card.id);
            self.board.cards.push(card);
        }
        for mut link in clip.links {
            if let (Some(from), Some(to)) = (new_ids.get(&link.from), new_ids.get(&link.to)) {
                (link.from, link.to) = (*from, *to);
                self.board.links.push(link);
            }
        }
        for ink in clip.ink {
            self.ink_selection.insert(self.board.ink.len());
            self.board.ink.push(ink.moved(by));
        }
        // Puts named areas at the back again.
        self.board.raise(&self.selection);
    }
}
