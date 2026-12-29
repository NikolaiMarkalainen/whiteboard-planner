//! Writes a board as Markdown plus image files, for Claude and other tools (or
//! people) that can't open a `.board` file.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use eframe::egui::{Color32, ColorImage, Pos2, Rect};

use crate::board::{Board, Card, CardId, Content, Error, Link, NOTE_COLORS, Symbol};
use crate::photo;
use crate::planning::{self, Status};

const COLOR_NAMES: [&str; 10] = [
    "yellow",
    "pink",
    "blue",
    "green",
    "white",
    "orange",
    "red",
    "purple",
    "turquoise",
    "grey",
];

/// Creates `board.md` and an `images` folder inside `dir`. Returns the Markdown path.
pub fn export(board: &Board, name: &str, dir: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(dir)?;
    let mut images = vec![];
    for card in &board.cards {
        let photo = match &card.content {
            Content::Image(data) => Some((String::new(), data)),
            _ => None,
        };
        let attached = card.attachments.iter().enumerate();
        let attached = attached.map(|(i, data)| (format!("-attachment-{}", i + 1), data));
        for (suffix, data) in photo.into_iter().chain(attached) {
            let (extension, bytes) = photo::for_export(data);
            let file = format!("images/card-{}{suffix}.{extension}", card.id);
            std::fs::create_dir_all(dir.join("images"))?;
            std::fs::write(dir.join(&file), bytes)?;
            images.push((card.id, file));
        }
    }
    let mut text = markdown(board, name, &images);
    if let Some((image, area, scale)) = picture(board) {
        std::fs::write(dir.join("drawing.png"), photo::encode_png(&image)?)?;
        let _ = write!(
            text,
            "\n## Drawing\n\n{} pen strokes were drawn on the board. The picture shows them with \
             every card as a grey box in its real place (use the positions above to tell which \
             is which). Its top-left corner is at {:.0}, {:.0} and one pixel is {scale:.2} units.\n\n\
             ![Drawing](drawing.png)\n",
            board.ink.len(),
            area.min.x,
            area.min.y,
        );
    }
    let path = dir.join("board.md");
    std::fs::write(&path, text)?;
    Ok(path)
}

/// The pen strokes, with cards as boxes for context: the image, the board area it
/// covers, and the board units per pixel. `None` if nothing was drawn.
fn picture(board: &Board) -> Option<(ColorImage, Rect, f32)> {
    if board.ink.is_empty() {
        return None;
    }
    let boxes = board.cards.iter().map(Card::rect);
    let area = boxes
        .chain(board.ink.iter().map(|i| i.bounds))
        .reduce(|a, b| a.union(b))?
        .expand(20.0);
    let scale = (area.size().max_elem() / 1600.0).max(0.5);
    let size = (area.size() / scale).ceil();
    let (width, height) = (size.x as usize, size.y as usize);
    let mut pixels = vec![board.color; width * height];
    let mut fill = |min: Pos2, max: Pos2, color: Color32, inside: &dyn Fn(Pos2) -> bool| {
        let (min, max) = ((min - area.min) / scale, (max - area.min) / scale);
        for y in min.y.max(0.0) as usize..(max.y.ceil().max(0.0) as usize).min(height) {
            for x in min.x.max(0.0) as usize..(max.x.ceil().max(0.0) as usize).min(width) {
                let p = area.min + eframe::egui::vec2(x as f32 + 0.5, y as f32 + 0.5) * scale;
                if inside(p) {
                    pixels[y * width + x] = color;
                }
            }
        }
    };
    for card in &board.cards {
        let rect = card.rect();
        fill(rect.min, rect.max, Color32::from_gray(205), &|_| true);
        let inner = rect.shrink(2.0 * scale);
        fill(rect.min, rect.max, Color32::from_gray(90), &|p| {
            !inner.contains(p)
        });
    }
    for ink in &board.ink {
        let radius = (ink.width / 2.0).max(scale);
        let mut dab = |c: Pos2| {
            let reach = eframe::egui::Vec2::splat(radius);
            fill(c - reach, c + reach, ink.color, &|p| {
                p.distance(c) <= radius
            });
        };
        dab(ink.points[0]);
        for w in ink.points.windows(2) {
            let steps = (w[0].distance(w[1]) / (radius * 0.5)).ceil().max(1.0) as usize;
            for step in 1..=steps {
                dab(w[0].lerp(w[1], step as f32 / steps as f32));
            }
        }
    }
    Some((ColorImage::new([width, height], pixels), area, scale))
}

fn color_name(color: Color32) -> String {
    match NOTE_COLORS.iter().position(|c| *c == color) {
        Some(i) => COLOR_NAMES[i].into(),
        None => format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b()),
    }
}

pub fn markdown(board: &Board, name: &str, images: &[(CardId, String)]) -> String {
    let mut out = format!(
        "# Whiteboard: {name}\n\n\
         A pinboard of {} cards joined by {} strings. A string runs from a parent card to a \
         branch of it; words written on a string are in quotes. Positions are x, y of the top-left corner; x grows rightwards and y \
         grows downwards, so nearby cards were probably placed together on purpose.\n\n\
         ## Outline\n\n",
        board.cards.len(),
        board.links.len(),
    );
    // Reading order: top to bottom, then left to right.
    let mut cards: Vec<&Card> = board.cards.iter().collect();
    cards.sort_by(|a, b| {
        a.pos
            .y
            .total_cmp(&b.pos.y)
            .then(a.pos.x.total_cmp(&b.pos.x))
    });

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
    let list = |ends: Vec<(CardId, &Link)>| match ends.is_empty() {
        true => "none".to_owned(),
        false => ends
            .iter()
            .map(|(id, link)| {
                let label = link.label.trim();
                let label = match label.is_empty() {
                    true => String::new(),
                    false => format!(" \"{label}\""),
                };
                let color = link.color.map(color_name);
                let color = color.map_or(String::new(), |c| format!(" ({c} string)"));
                format!("#{id}{label}{color}")
            })
            .collect::<Vec<_>>()
            .join(", "),
    };
    for card in &cards {
        let parents = board.links.iter().filter(|l| l.to == card.id);
        let parents = parents.map(|l| (l.from, l)).collect();
        let branches = board.links.iter().filter(|l| l.from == card.id);
        let branches = branches.map(|l| (l.to, l)).collect();
        let kind = match &card.content {
            Content::Note { color } => format!("{} note", color_name(*color)),
            Content::Image(_) => "image".into(),
            Content::Text { .. } => "plain text".into(),
            Content::Area { .. } => "named area".into(),
            Content::Stamp { symbol, .. } => format!("stamp ({symbol:?})").to_lowercase(),
        };
        let _ = write!(
            out,
            "\n### Card #{}\n\n- Type: {kind}\n- Position: {:.0}, {:.0} (size {:.0} x {:.0})\n\
             - Parents: {}\n- Branches: {}\n",
            card.id,
            card.pos.x,
            card.pos.y,
            card.size.x,
            card.size.y,
            list(parents),
            list(branches),
        );
        if card.is_area() {
            let inside = board.contents(card).map(|id| format!("#{id}"));
            let inside = inside.collect::<Vec<_>>().join(", ");
            let _ = writeln!(
                out,
                "- Contains: {}",
                if inside.is_empty() {
                    "nothing"
                } else {
                    &inside
                }
            );
        }
        if let Some(status) = card.status {
            let _ = writeln!(out, "- Status: {}", status.name().to_lowercase());
        }
        if let Some(due) = card.due {
            let late = due < planning::today() && card.status != Some(Status::Done);
            let late = if late { " (late)" } else { "" };
            let _ = writeln!(out, "- Due: {due}{late}");
        }
        if let Some((done, all)) = planning::progress(&card.text) {
            let _ = writeln!(out, "- Checklist: {done} of {all} done");
        }
        for target in &card.targets {
            let _ = writeln!(out, "- Link: <{target}>");
        }
        if card.collapsed {
            out.push_str("- Branches are collapsed on the board\n");
        }
        for (_, file) in images.iter().filter(|(id, _)| *id == card.id) {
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
        let again = if seen.insert(card.id) {
            ""
        } else {
            " (see above)"
        };
        let _ = writeln!(out, "{indent}- #{} {}{again}", card.id, title(card));
        if again.is_empty() {
            let is_child = |c: &&&Card| {
                board
                    .links
                    .iter()
                    .any(|l| (l.from, l.to) == (card.id, c.id))
            };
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
        Content::Image(_) => format!("[image] {title}"),
        Content::Area { .. } => format!("[area] {title}"),
        Content::Stamp { symbol, .. } if symbol != Symbol::Words => {
            format!("[{symbol:?} sticker]").to_lowercase()
        }
        Content::Stamp { .. } => format!("[stamp] {title}"),
        _ => title,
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
        let rect = Rect::from_min_size(pos2(0.0, id as f32 * 100.0), vec2(200.0, 130.0));
        let color = NOTE_COLORS[2];
        Card::new(id, rect, text.into(), Content::Note { color })
    }

    #[test]
    fn exports_outline_text_and_images() {
        let png = photo::encode_png(&ColorImage::filled([4, 4], Color32::RED)).unwrap();
        let mut photo = note(3, "Evidence");
        photo.content = Content::Image(Arc::new(png.clone()));
        let mut board = Board::default();
        let mut root = note(1, "Root");
        root.attachments = vec![Arc::new(png.clone()); 2];
        board.cards = vec![note(2, "Child\n```\ncode"), photo, root, note(4, "")];
        board.link(1, 2);
        board.link(2, 3);
        board.link(1, 3);
        board.links[2].label = "blocks".into();
        board.links[2].color = Some(Color32::from_rgb(1, 2, 255));
        let card = board.card_mut(4).unwrap();
        card.text = "[x] One\n[ ] Two".into();
        card.status = Some(Status::Doing);
        card.due = "2001-02-03".parse().ok();
        card.targets = vec!["https://example.com".into()];

        let dir = tempfile::tempdir().unwrap();
        let path = export(&board, "Case", &dir.path().join("out")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(
                "- #1 Root\n  - #2 Child\n    - #3 [image] Evidence\n  \
                 - #3 [image] Evidence (see above)\n- #4 [x] One\n"
            ),
            "{text}"
        );
        assert!(text.contains("````text\nChild\n```\ncode\n````"), "{text}");
        assert!(
            text.contains("- Parents: #2, #1 \"blocks\" (#0102ff string)\n")
                && text.contains("- Type: blue note")
        );
        assert!(
            text.contains(
                "- Status: doing\n- Due: 2001-02-03 (late)\n- Checklist: 1 of 2 done\n\
                 - Link: <https://example.com>\n"
            ),
            "{text}"
        );
        assert!(text.contains("![Card #3](images/card-3.png)"));
        assert!(text.contains("![Card #1](images/card-1-attachment-2.png)"));
        assert!(
            dir.path()
                .join("out/images/card-1-attachment-2.png")
                .exists()
        );
        assert_eq!(
            std::fs::read(dir.path().join("out/images/card-3.png")).unwrap(),
            png
        );
    }

    #[test]
    fn drawings_become_a_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut board = Board::default();
        assert!(picture(&board).is_none());
        let line = vec![pos2(0.0, 0.0), pos2(100.0, 0.0)];
        board
            .ink
            .push(crate::board::Ink::new(line, Color32::BLUE, 6.0));
        let path = export(&board, "Ink", dir.path()).unwrap();
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("(drawing.png)")
        );
        let png = std::fs::read(dir.path().join("drawing.png")).unwrap();
        let image = photo::decode(&png).unwrap();
        let [w, h] = image.resolution();
        assert_eq!(image.pixels()[h / 2 * w + w / 2], Color32::BLUE);
        assert_eq!(image.pixels()[0], board.color);
    }

    #[test]
    fn loops_appear_once_and_terminate() {
        let mut board = Board::default();
        board.cards = vec![note(1, "A"), note(2, "B"), note(3, "C")];
        for (from, to) in [(1, 2), (2, 3), (3, 1)] {
            board.link(from, to);
        }
        let text = markdown(&board, "Loop", &[]);
        assert!(
            text.contains("- #1 A\n  - #2 B\n    - #3 C\n      - #1 A (see above)\n\n"),
            "{text}"
        );
    }
}
