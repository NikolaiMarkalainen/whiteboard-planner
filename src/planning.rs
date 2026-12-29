//! Planning on notes: how far along they are, when they are due, and tick boxes in
//! their text. A line that starts with `[ ]` or `[x]` is a tick box.

use chrono::{Datelike, NaiveDate};
use eframe::egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Todo,
    Doing,
    Done,
}

impl Status {
    pub const ALL: [Self; 3] = [Self::Todo, Self::Doing, Self::Done];

    pub fn name(self) -> &'static str {
        match self {
            Self::Todo => "To do",
            Self::Doing => "Doing",
            Self::Done => "Done",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Todo => Color32::from_rgb(92, 112, 140),
            Self::Doing => Color32::from_rgb(246, 156, 40),
            Self::Done => Color32::from_rgb(46, 146, 80),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Todo => Self::Doing,
            Self::Doing => Self::Done,
            Self::Done => Self::Todo,
        }
    }
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// "Fri 2 Jan", with the year only when it isn't this one.
pub fn date_name(date: NaiveDate, today: NaiveDate) -> String {
    let format = match date.year() == today.year() {
        true => "%a %-d %b",
        false => "%-d %b %Y",
    };
    date.format(format).to_string()
}

/// What to write on a note about its due date.
pub fn due_text(due: NaiveDate, today: NaiveDate) -> String {
    match (due - today).num_days() {
        -1 => "1 day late".into(),
        days if days < 0 => format!("{} days late", -days),
        0 => "Due today".into(),
        1 => "Due tomorrow".into(),
        _ => format!("Due {}", date_name(due, today)),
    }
}

/// Where the tick box is on a line, in bytes, and whether it is ticked.
pub fn tick_box(line: &str) -> Option<(usize, bool)> {
    let text = line.trim_start();
    let text = ["- ", "* "]
        .iter()
        .find_map(|bullet| text.strip_prefix(bullet))
        .unwrap_or(text);
    let done = match text.get(..3)? {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    let separate = text[3..].is_empty() || text[3..].starts_with(char::is_whitespace);
    separate.then_some((line.len() - text.len(), done))
}

/// Ticks or unticks the box on a line, counted from the top.
pub fn toggle(text: &mut String, line: usize) {
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let end = text[start..].find('\n').map_or(text.len(), |n| start + n);
    if let Some((at, done)) = tick_box(&text[start..end]) {
        let mark = start + at + 1;
        text.replace_range(mark..mark + 1, if done { " " } else { "x" });
    }
}

/// How many boxes are ticked, and how many there are. `None` without boxes.
pub fn progress(text: &str) -> Option<(usize, usize)> {
    let boxes: Vec<bool> = text
        .lines()
        .filter_map(tick_box)
        .map(|(_, done)| done)
        .collect();
    let done = boxes.iter().filter(|done| **done).count();
    (!boxes.is_empty()).then_some((done, boxes.len()))
}

/// Turns the lines under the title into tick boxes, or adds another box if they
/// already are.
pub fn add_tick_boxes(text: &mut String) {
    let plain = |line: &&str| !line.trim().is_empty() && tick_box(line).is_none();
    let has_title = text.lines().next().is_none_or(|l| tick_box(l).is_none());
    if !text.lines().skip(has_title as usize).any(|l| plain(&l)) {
        let end = text.trim_end().len();
        text.truncate(end);
        text.push_str(if end == 0 { "[ ] " } else { "\n[ ] " });
        return;
    }
    let lines =
        text.lines()
            .enumerate()
            .map(|(i, line)| match (i > 0 || !has_title) && plain(&line) {
                true => format!("[ ] {}", line.trim_start_matches(['-', '*', ' '])),
                false => line.to_owned(),
            });
    *text = lines.collect::<Vec<_>>().join("\n");
}

/// After Enter in a checklist: starts the new line with a box too, or ends the list if
/// the line above was left empty. Takes and returns the cursor, counted in characters.
pub fn continue_list(text: &mut String, cursor: usize) -> Option<usize> {
    let at = text.char_indices().nth(cursor).map_or(text.len(), |c| c.0);
    let above = text[..at].strip_suffix('\n')?;
    let start = above.rfind('\n').map_or(0, |n| n + 1);
    let line = &above[start..];
    let (indent, _) = tick_box(line)?;
    if line[indent + 3..].trim().is_empty() {
        let removed = text[start..at].chars().count();
        text.replace_range(start..at, "");
        return Some(cursor - removed);
    }
    let new = format!("{}[ ] ", &line[..indent]);
    text.insert_str(at, &new);
    Some(cursor + new.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_found_ticked_and_counted() {
        assert_eq!(tick_box("[ ] Buy cork"), Some((0, false)));
        assert_eq!(tick_box("  - [x] Pins"), Some((4, true)));
        assert_eq!(tick_box("[x]"), Some((0, true)));
        for other in ["", "[", "[x]y", "[y] no", "see [x] there", "ä[ ]"] {
            assert_eq!(tick_box(other), None, "{other}");
        }
        let mut text = "Ostokset äö\n[ ] Korkki\n\n- [x] Nastat\n".to_owned();
        assert_eq!(progress(&text), Some((1, 2)));
        toggle(&mut text, 1);
        toggle(&mut text, 3);
        toggle(&mut text, 0); // Not a box.
        assert_eq!(text, "Ostokset äö\n[x] Korkki\n\n- [ ] Nastat\n");
        assert_eq!(progress("Nothing here"), None);
    }

    #[test]
    fn notes_become_checklists() {
        let list = |text: &str| {
            let mut text = text.to_owned();
            add_tick_boxes(&mut text);
            text
        };
        assert_eq!(list(""), "[ ] ");
        assert_eq!(list("Shopping"), "Shopping\n[ ] ");
        assert_eq!(list("Shopping\nMilk\n- Tea"), "Shopping\n[ ] Milk\n[ ] Tea");
        assert_eq!(list("Shopping\n[x] Milk"), "Shopping\n[x] Milk\n[ ] ");
        assert_eq!(list("[x] Milk\nTea"), "[x] Milk\n[ ] Tea");
    }

    #[test]
    fn enter_continues_a_list_until_a_line_is_left_empty() {
        let mut text = "Työ\n- [x] Yksi\n".to_owned();
        let end = text.chars().count();
        let cursor = continue_list(&mut text, end).unwrap();
        assert_eq!(text, "Työ\n- [x] Yksi\n- [ ] ");
        assert_eq!(cursor, text.chars().count());
        text.push('\n');
        let cursor = continue_list(&mut text, cursor + 1).unwrap();
        assert_eq!(text, "Työ\n- [x] Yksi\n");
        assert_eq!(cursor, text.chars().count());
        assert_eq!(continue_list(&mut "plain\n".to_owned(), 6), None);
        assert_eq!(continue_list(&mut "[ ] a".to_owned(), 5), None);
    }

    #[test]
    fn due_dates_read_naturally() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let text = |due| due_text(due, day(29));
        assert_eq!(text(day(27)), "2 days late");
        assert_eq!(text(day(28)), "1 day late");
        assert_eq!(text(day(29)), "Due today");
        assert_eq!(text(day(30)), "Due tomorrow");
        assert_eq!(text(day(31)), "Due Thu 31 Dec");
        assert_eq!(
            text(NaiveDate::from_ymd_opt(2027, 1, 4).unwrap()),
            "Due 4 Jan 2027"
        );
    }
}
