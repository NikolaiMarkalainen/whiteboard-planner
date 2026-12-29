//! Writes a board as Markdown plus image files, for Claude and other tools (or
//! people) that can't open a `.board` file.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::board::{Board, Card, CardId, Content, Error};
use crate::photo;

const COLOR_NAMES: [&str; 5] = ["yellow", "pink", "blue", "green", "white"];

/// Creates `board.md` and an `images` folder inside `dir`. Returns the Markdown path.
pub fn export(board: &Board, name: &str, dir: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(dir)?;
    let mut images = vec![];
    for card in &board.cards {
        if let Content::Image(data) = &card.content {
            let (extension, bytes) = photo::for_export(data);
            let file = format!("images/card-{}.{extension}", card.id);
            std::fs::create_dir_all(dir.join("images"))?;
            std::fs::write(dir.join(&file), bytes)?;
            images.push((card.id, file));
        }
    }
    let path = dir.join("board.md");
    std::fs::write(&path, markdown(board, name, &images))?;
    Ok(path)
}

fn markdown(board: &Board, name: &str, images: &[(CardId, String)]) -> String {
    let mut out = format!(
        "# Whiteboard: {name}\n\n\
         A pinboard of {} cards joined by {} strings. A string runs from a parent card to a \
         branch of it. Positions are x, y of the top-left corner; x grows rightwards and y \
         grows downwards, so nearby cards were probably placed together on purpose.\n\n\
         ## Outline\n\n",
        board.cards.len(),
        board.links.len(),
    );
    // Reading order: top to bottom, then left to right.
    let mut cards: Vec<&Card> = board.cards.iter().collect();
    cards.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y).then(a.pos.x.total_cmp(&b.pos.x)));

    let mut seen = HashSet::new();
    let is_branch = |c: &Card| board.links.iter().any(|l| l.to == c.id);
    let roots = cards.iter().filter(|c| !is_branch(c));
    // The second pass picks up loops, which have no root.
    for card in roots.chain(&cards) {
        if !seen.contains(&card.id) {
            outline(board, &cards, card, &mut seen, &mut out);
        }
    }

    out.push_str("\n## Cards\n");
    let list = |ids: Vec<CardId>| match ids.is_empty() {
        true => "none".to_owned(),
        false => ids.iter().map(|id| format!("#{id}")).collect::<Vec<_>>().join(", "),
    };
    for card in &cards {
        let parents = board.links.iter().filter(|l| l.to == card.id).map(|l| l.from).collect();
        let branches = board.links.iter().filter(|l| l.from == card.id).map(|l| l.to).collect();
        let kind = match &card.content {
            Content::Note { color } => {
                format!("{} note", COLOR_NAMES[*color as usize % COLOR_NAMES.len()])
            }
            Content::Image(_) => "image".into(),
        };
        let _ = write!(
            out,
            "\n### Card #{}\n\n- Type: {kind}\n- Position: {:.0}, {:.0} (size {:.0} x {:.0})\n\
             - Parents: {}\n- Branches: {}\n",
            card.id, card.pos.x, card.pos.y, card.size.x, card.size.y,
            list(parents), list(branches),
        );
        if card.collapsed {
            out.push_str("- Branches are collapsed on the board\n");
        }
        if let Some((_, file)) = images.iter().find(|(id, _)| *id == card.id) {
            let _ = write!(out, "\n![Card #{}]({file})\n", card.id);
        }
        if !card.text.trim().is_empty() {
            let fence = fence(&card.text);
            let _ = write!(out, "\n{fence}text\n{}\n{fence}\n", card.text.trim_end());
        }
    }
    out
}

/// One bullet per card, indented under its parent. Cards reachable in several
/// ways are expanded once and only mentioned after that.
fn outline(
    board: &Board,
    cards: &[&Card],
    root: &Card,
    seen: &mut HashSet<CardId>,
    out: &mut String,
) {
    let mut stack = vec![(root, 0)];
    while let Some((card, depth)) = stack.pop() {
        let indent = "  ".repeat(depth);
        let again = if seen.insert(card.id) { "" } else { " (see above)" };
        let _ = writeln!(out, "{indent}- #{} {}{again}", card.id, title(card));
        if again.is_empty() {
            let is_child = |c: &&&Card| board.links.iter().any(|l| (l.from, l.to) == (card.id, c.id));
            stack.extend(cards.iter().rev().filter(is_child).map(|c| (*c, depth + 1)));
        }
    }
}

fn title(card: &Card) -> String {
    let line = card.text.lines().map(str::trim).find(|l| !l.is_empty());
    let mut title: String = line.unwrap_or("(no text)").chars().take(80).collect();
    if line.is_some_and(|l| l.chars().count() > 80) {
        title.push_str("...");
    }
    match card.content {
        Content::Note { .. } => title,
        Content::Image(_) => format!("[image] {title}"),
    }
}

/// A code fence longer than any run of backticks in the text.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, ColorImage, pos2, vec2};
    use std::sync::Arc;

    fn note(id: CardId, text: &str) -> Card {
        Card {
            id,
            pos: pos2(0.0, id as f32 * 100.0),
            size: vec2(200.0, 130.0),
            text: text.into(),
            collapsed: false,
            content: Content::Note { color: 2 },
        }
    }

    #[test]
    fn exports_outline_text_and_images() {
        let png = photo::encode_png(&ColorImage::filled([4, 4], Color32::RED)).unwrap();
        let mut photo = note(3, "Evidence");
        photo.content = Content::Image(Arc::new(png.clone()));
        let mut board = Board::default();
        board.cards = vec![note(2, "Child\n```\ncode"), photo, note(1, "Root"), note(4, "")];
        board.link(1, 2);
        board.link(2, 3);
        board.link(1, 3);

        let dir = tempfile::tempdir().unwrap();
        let path = export(&board, "Case", &dir.path().join("out")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(
                "- #1 Root\n  - #2 Child\n    - #3 [image] Evidence\n  \
                 - #3 [image] Evidence (see above)\n- #4 (no text)\n"
            ),
            "{text}"
        );
        assert!(text.contains("````text\nChild\n```\ncode\n````"), "{text}");
        assert!(text.contains("- Parents: #2, #1\n") && text.contains("- Type: blue note"));
        assert!(text.contains("![Card #3](images/card-3.png)"));
        assert_eq!(std::fs::read(dir.path().join("out/images/card-3.png")).unwrap(), png);
    }

    #[test]
    fn loops_appear_once_and_terminate() {
        let mut board = Board::default();
        board.cards = vec![note(1, "A"), note(2, "B"), note(3, "C")];
        for (from, to) in [(1, 2), (2, 3), (3, 1)] {
            board.link(from, to);
        }
        let text = markdown(&board, "Loop", &[]);
        assert!(text.contains("- #1 A\n  - #2 B\n    - #3 C\n      - #1 A (see above)\n\n"), "{text}");
    }
}
