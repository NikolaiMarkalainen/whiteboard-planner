//! What notes carry besides plain text: tick boxes, a status flag, a due date, and
//! links to web pages and files.

use chrono::{Datelike, Days, Months, NaiveDate};
use eframe::egui::text::{CCursor, LayoutJob, TextFormat};
use eframe::egui::{Galley, Painter};

use super::*;
use crate::links;
use crate::planning::{self, Status};
use crate::writing;

const FOOTER_ROW: f32 = 16.0;
const FOOTER_FONT: f32 = 11.5;
const TARGET_ROW: f32 = 21.0;
const LATE: Color32 = Color32::from_rgb(158, 34, 36);
const TODAY: Color32 = Color32::from_rgb(160, 94, 32);

/// Something on a note that reacts to a click.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Spot {
    /// A tick box, by its line.
    Tick(usize),
    Flag,
    Target(String),
}

pub(super) fn is_note(card: &Card) -> bool {
    matches!(card.content, Content::Note { .. })
}

/// Room at the bottom of a note for its progress and due date.
pub(super) fn footer_height(card: &Card) -> f32 {
    if !is_note(card) {
        return 0.0;
    }
    let rows = planning::progress(&card.text).is_some() as u8 + card.due.is_some() as u8;
    rows as f32 * FOOTER_ROW
}

pub(super) fn targets_height(card: &Card) -> f32 {
    card.targets.len() as f32 * TARGET_ROW
}

/// Where a note's links are, one below the other above its pictures.
fn target_rects(card: &Card) -> Vec<Rect> {
    let rect = card.rect().shrink2(vec2(NOTE_PADDING.x - 4.0, 0.0));
    let bottom = rect.max.y - 20.0 - footer_height(card) - thumbs_height(card);
    let top = bottom - targets_height(card);
    (0..card.targets.len())
        .map(|i| {
            let min = pos2(rect.min.x, top + i as f32 * TARGET_ROW);
            Rect::from_min_size(min, vec2(rect.width(), TARGET_ROW - 3.0))
        })
        .collect()
}

/// A page marker sticking out at the right edge.
fn flag_rect(card: &Card) -> Option<Rect> {
    card.status.filter(|_| is_note(card))?;
    let corner = card.rect().right_top();
    Some(Rect::from_min_max(
        corner + vec2(-34.0, 5.0),
        corner + vec2(13.0, 23.0),
    ))
}

/// Tick boxes keep the width of the `[ ]` they stand for, so text wraps the same while
/// it is edited.
pub(super) fn text_job(card: &Card, zoom: f32, width: f32, ink: Color32) -> LayoutJob {
    let format = TextFormat {
        font_id: FontId::proportional(font_size(card) * zoom),
        color: ink,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    if !is_note(card) {
        job.append(&card.text, 0.0, format);
        return job;
    }
    for line in card.text.split_inclusive('\n') {
        let mut format = format.clone();
        let mut rest = line;
        if let Some((at, done)) = planning::tick_box(line) {
            let hidden = TextFormat {
                color: Color32::TRANSPARENT,
                ..format.clone()
            };
            job.append(&line[..at + 3], 0.0, hidden);
            rest = &line[at + 3..];
            if done {
                format.color = format.color.gamma_multiply(0.55);
                format.strikethrough = Stroke::new((1.2 * zoom).max(1.0), format.color);
            }
        }
        let mut from = 0;
        for address in links::find(rest) {
            let color = link_color(ink);
            let link = TextFormat {
                color,
                underline: Stroke::new(zoom.max(0.7), color),
                ..format.clone()
            };
            job.append(&rest[from..address.start], 0.0, format.clone());
            job.append(&rest[address.clone()], 0.0, link);
            from = address.end;
        }
        // The space after a box isn't struck through.
        let space = rest[from..].len() - rest[from..].trim_start_matches(' ').len();
        if from == 0 && space > 0 {
            let plain = TextFormat {
                strikethrough: Stroke::NONE,
                ..format.clone()
            };
            job.append(&rest[..space], 0.0, plain);
            from = space;
        }
        job.append(&rest[from..], 0.0, format);
    }
    job
}

/// Where the tick boxes are in laid out text: line, box and whether it is ticked.
fn tick_rects(card: &Card, galley: &Galley) -> Vec<(usize, Rect, bool)> {
    if !is_note(card) {
        return vec![];
    }
    let mut start = 0;
    let mut found = vec![];
    for (i, line) in card.text.split('\n').enumerate() {
        if let Some((at, done)) = planning::tick_box(line) {
            let first = start + line[..at].chars().count();
            let left = galley.pos_from_cursor(CCursor::new(first));
            let right = galley.pos_from_cursor(CCursor::new(first + 3));
            let size = Vec2::splat(left.height() * 0.74);
            let center = pos2((left.min.x + right.min.x) / 2.0, left.center().y);
            found.push((i, Rect::from_center_size(center, size), done));
        }
        start += line.chars().count() + 1;
    }
    found
}

fn paint_tick(painter: &Painter, r: Rect, done: bool, color: Color32) {
    let size = r.width();
    let fill = match done {
        true => Status::Done.color(),
        // Hardly any on a dark board, where a pale box looks like a ticked one.
        false => Color32::from_white_alpha(if color == CHALK { 12 } else { 120 }),
    };
    let edge = match done {
        true => fill,
        false => color.gamma_multiply(0.75),
    };
    let edge = Stroke::new((size * 0.1).max(0.8), edge);
    painter.rect(r, size * 0.1, fill, edge, StrokeKind::Inside);
    if done {
        let points = [vec2(0.22, 0.52), vec2(0.42, 0.73), vec2(0.79, 0.27)];
        let points = points.map(|p| r.min + p * size).to_vec();
        painter.line(points, Stroke::new((size * 0.14).max(1.0), Color32::WHITE));
    }
}

/// Blue that can be read wherever `ink` can.
fn link_color(ink: Color32) -> Color32 {
    match ink == CHALK {
        true => Color32::from_rgb(150, 195, 255),
        false => Color32::from_rgb(20, 66, 160),
    }
}

impl App {
    /// The colour of a card's text. On a note it has to suit the paper, or what is
    /// behind it if there is none.
    pub(super) fn ink_of(&self, card: &Card) -> Color32 {
        match card.content {
            Content::Note { .. } if card.clear => readable_on(self.behind(card)),
            Content::Note { color } => readable_on(color),
            _ => text_color(card),
        }
    }

    /// The note's text with its tick boxes. `area` is on the screen.
    pub(super) fn paint_text(&self, painter: &Painter, card: &Card, area: Rect) {
        let color = self.ink_of(card);
        let job = text_job(card, self.view.zoom, area.width(), color);
        let galley = painter.ctx().fonts_mut(|f| f.layout_job(job));
        let painter = painter.with_clip_rect(area.expand(2.0).intersect(painter.clip_rect()));
        for (_, rect, done) in tick_rects(card, &galley) {
            paint_tick(&painter, rect.translate(area.min.to_vec2()), done, color);
        }
        painter.galley(area.min, galley, color);
    }

    /// The status flag, links, progress and due date.
    pub(super) fn paint_extras(&self, painter: &Painter, card: &Card) {
        let zoom = self.view.zoom;
        let ink = self.ink_of(card);
        let readable = FOOTER_FONT * zoom > 3.0;
        for (rect, target) in target_rects(card).into_iter().zip(&card.targets) {
            let rect = self.view.rect(rect);
            let paper = ink.gamma_multiply(0.04);
            let edge = Stroke::new(zoom.clamp(0.5, 1.5), ink.gamma_multiply(0.2));
            painter.rect(rect, 2.0 * zoom, paper, edge, StrokeKind::Inside);
            if !readable {
                continue;
            }
            let icon = if links::is_web(target) { "↗" } else { "≡" };
            let mut job = LayoutJob::simple_singleline(
                format!("{icon} {}", links::name(target)),
                FontId::proportional(12.5 * zoom),
                link_color(ink),
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 10.0 * zoom);
            let galley = painter.ctx().fonts_mut(|f| f.layout_job(job));
            let at = pos2(
                rect.min.x + 5.0 * zoom,
                rect.center().y - galley.size().y / 2.0,
            );
            painter.galley(at, galley, ink);
        }

        let height = footer_height(card);
        let rect = card.rect();
        let mut row = Rect::from_min_size(
            pos2(rect.min.x + NOTE_PADDING.x, rect.max.y - 15.0 - height),
            vec2(rect.width() - 2.0 * NOTE_PADDING.x, FOOTER_ROW),
        );
        let font = FontId::proportional(FOOTER_FONT * zoom);
        if height > 0.0
            && readable
            && let Some((done, all)) = planning::progress(&card.text)
        {
            let area = self.view.rect(row);
            let text = format!("{done} of {all} done");
            let words = painter.text(
                area.left_center(),
                Align2::LEFT_CENTER,
                text,
                font.clone(),
                ink,
            );
            let mut bar = area.shrink2(vec2(0.0, 5.5 * zoom));
            bar.min.x = words.max.x + 8.0 * zoom;
            if bar.width() > 12.0 * zoom {
                painter.rect_filled(bar, bar.height(), ink.gamma_multiply(0.2));
                bar.set_width(bar.width() * done as f32 / all as f32);
                painter.rect_filled(bar, bar.height(), Status::Done.color());
            }
            row = row.translate(vec2(0.0, FOOTER_ROW));
        }
        if height > 0.0
            && readable
            && let Some(due) = card.due
        {
            let area = self.view.rect(row);
            let left = (due - self.today).num_days();
            let done = card.status == Some(Status::Done);
            let text = match done {
                true => format!("Was due {}", planning::date_name(due, self.today)),
                false => planning::due_text(due, self.today),
            };
            let urgent = match left {
                _ if done => None,
                ..0 => Some(LATE),
                0 => Some(TODAY),
                _ => None,
            };
            let color = if urgent.is_some() {
                Color32::WHITE
            } else {
                ink
            };
            let galley = painter.layout_no_wrap(text, font, color);
            let indent = if urgent.is_some() { 7.0 * zoom } else { 0.0 };
            let at = area.left_center() + vec2(indent, -galley.size().y / 2.0);
            if let Some(color) = urgent {
                let pill = Rect::from_min_size(at, galley.size());
                let pill = pill.expand2(vec2(7.0, 1.0) * zoom);
                painter.rect_filled(pill, 2.0 * zoom, color);
            }
            painter.galley(at, galley, color);
        }

        if let (Some(status), Some(flag)) = (card.status, flag_rect(card)) {
            let flag = self.view.rect(flag);
            let radius = 1.5 * zoom;
            let shadow = flag.translate(vec2(1.0, 2.0) * zoom);
            painter.rect_filled(shadow, radius, Color32::from_black_alpha(70));
            painter.rect_filled(flag, radius, status.color());

            if readable {
                let font = FontId::proportional(FOOTER_FONT * zoom);
                let color = Color32::WHITE;
                painter.text(
                    flag.center(),
                    Align2::CENTER_CENTER,
                    status.name(),
                    font,
                    color,
                );
            }
        }
    }

    fn is_late(&self, card: &Card) -> bool {
        let late = card.due.is_some_and(|due| due < self.today);
        late && card.status != Some(Status::Done) && is_note(card)
    }

    /// Fades a note towards the board while it waits for others, and says for which.
    pub(super) fn paint_waiting(&self, painter: &Painter, card: &Card) {
        if !is_note(card) {
            return;
        }
        let blockers = match card.is_done() {
            true => vec![],
            false => self.board.blockers(card.id),
        };
        let id = egui::Id::unique(("waiting", card.id));
        let ctx = painter.ctx();
        let fade = ctx.animate_bool_with_time(id, !blockers.is_empty(), 0.6);
        let zoom = self.view.zoom;
        let rect = self.view.rect(card.rect());
        let veil = self.board.color.gamma_multiply(0.26 * fade);
        painter.rect_filled(rect, 1.5 * zoom, veil);
        let Some(first) = blockers.first().filter(|_| FOOTER_FONT * zoom > 3.0) else {
            return;
        };
        let more = match blockers.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        let mut job = LayoutJob::simple_singleline(
            format!("Waiting for {}{more}", writing::title(first)),
            FontId::proportional(FOOTER_FONT * zoom),
            CHALK,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 34.0 * zoom);
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        // Hangs over the bottom edge, so it never covers what the note says.
        let size = galley.size() + vec2(14.0, 5.0) * zoom;
        let left = rect.left_bottom() + vec2(10.0 * zoom, -size.y * 0.35);
        let tag = Rect::from_min_size(left, size);
        painter.rect_filled(tag, 2.0 * zoom, Color32::from_rgb(52, 56, 62));
        let edge = Stroke::new(zoom.clamp(0.5, 1.5), Color32::from_white_alpha(60));
        painter.rect_stroke(tag, 2.0 * zoom, edge, StrokeKind::Inside);
        painter.galley(tag.center() - galley.size() / 2.0, galley, CHALK);
    }

    /// A thin red edge around late notes.
    pub(super) fn paint_late(&self, painter: &Painter, card: &Card) {
        if !self.is_late(card) {
            return;
        }
        let zoom = self.view.zoom;
        let glow = egui::Shadow {
            offset: [0, 0],
            blur: (5.0 * zoom).clamp(1.0, 30.0) as u8,
            spread: (2.5 * zoom).clamp(1.0, 20.0) as u8,
            color: LATE.gamma_multiply(0.9),
        };
        painter.add(glow.as_shape(self.view.rect(card.rect()), 2.0));
    }

    /// The tick box, flag or link under the pointer.
    pub(super) fn spot_at(
        &self,
        ctx: &egui::Context,
        p: Pos2,
        hidden: &HashSet<CardId>,
    ) -> Option<(CardId, Spot)> {
        let world = self.view.to_world(p);
        let on_flag = |c: &Card| flag_rect(c).is_some_and(|f| f.contains(world));
        let mut cards = self.board.cards.iter().rev();
        let card =
            cards.find(|c| !hidden.contains(&c.id) && (areas::touches(c, world) || on_flag(c)))?;
        if !is_note(card) {
            return None;
        }
        if on_flag(card) {
            return Some((card.id, Spot::Flag));
        }
        let target = target_rects(card).iter().position(|r| r.contains(world));
        if let Some(target) = target {
            return Some((card.id, Spot::Target(card.targets[target].clone())));
        }
        let area = self.view.rect(text_rect(card));
        if !area.contains(p) || card.text.is_empty() {
            return None;
        }
        let galley =
            ctx.fonts_mut(|f| f.layout_job(text_job(card, self.view.zoom, area.width(), INK)));
        let inside = p - area.min;
        let reach = 3.0 * self.view.zoom;
        for (line, rect, _) in tick_rects(card, &galley) {
            if rect.expand(reach).contains(inside.to_pos2()) {
                return Some((card.id, Spot::Tick(line)));
            }
        }
        let on_text = galley
            .rows
            .iter()
            .any(|r| r.rect().contains(inside.to_pos2()));
        let at = galley.cursor_from_pos(inside).index.0;
        let at = card
            .text
            .char_indices()
            .nth(at)
            .map_or(card.text.len(), |c| c.0);
        let address = links::find(&card.text)
            .into_iter()
            .find(|r| r.contains(&at))?;
        let address = links::address(&card.text[address]);
        on_text.then_some((card.id, Spot::Target(address)))
    }

    pub(super) fn click_spot(&mut self, ctx: &egui::Context, id: CardId, spot: Spot) {
        let Some(card) = self.board.card_mut(id) else {
            return;
        };
        match spot {
            Spot::Tick(line) => {
                planning::toggle(&mut card.text, line);
                self.sounds.play(Sound::Tick);
            }
            Spot::Flag => {
                card.status = card.status.map(Status::next);
                self.sounds.play(Sound::Paper);
            }
            Spot::Target(target) => {
                let told = links::open(ctx, &target, self.path.as_deref());
                self.status = told.unwrap_or_else(|| format!("Opening {}", links::name(&target)));
            }
        }
    }

    /// Notes among the selected cards.
    fn selected_notes(&mut self) -> impl Iterator<Item = &mut Card> {
        let selection = &self.selection;
        let cards = self.board.cards.iter_mut();
        cards.filter(|c| is_note(c) && selection.contains(&c.id))
    }

    /// Moves the selected notes one step on: no status, to do, doing, done.
    pub(super) fn cycle_status(&mut self) {
        let first = self.selected_notes().next().map(|c| c.status);
        if let Some(status) = first {
            let next = status.map_or(Status::Todo, Status::next);
            self.selected_notes().for_each(|c| c.status = Some(next));
        }
    }

    /// Adds tick boxes to the note and starts typing.
    pub(super) fn make_checklist(&mut self, ctx: &egui::Context, id: CardId) {
        if let Some(card) = self.board.card_mut(id) {
            planning::add_tick_boxes(&mut card.text);
            let cursor = CCursor::new(card.text.chars().count());
            // The editor would otherwise go back to where it was last time.
            let editor = editor_id(id);
            let state = egui::text_edit::TextEditState::load(ctx, editor);
            let mut state = state.unwrap_or_default();
            let cursor = egui::text::CCursorRange::one(cursor);
            state.cursor.set_char_range(Some(cursor));
            state.store(ctx, editor);
            self.editing = Some((id, true));
            self.fit_text(ctx, id);
        }
    }

    /// After Enter: the next line of a checklist gets a box as well.
    pub(super) fn continue_checklist(&mut self, ctx: &egui::Context, id: CardId, editor: egui::Id) {
        let state = egui::text_edit::TextEditState::load(ctx, editor);
        if let Some(mut state) = state
            && let Some(card) = self.board.card_mut(id).filter(|c| is_note(c))
            && let Some(cursor) = state.cursor.char_range().and_then(|r| r.single())
            && let Some(moved) = planning::continue_list(&mut card.text, cursor.index.0)
        {
            let cursor = egui::text::CCursorRange::one(CCursor::new(moved));
            state.cursor.set_char_range(Some(cursor));
            state.store(ctx, editor);
        }
    }

    pub(super) fn add_targets(&mut self, ctx: &egui::Context, id: CardId, targets: Vec<String>) {
        if let Some(card) = self.board.card_mut(id) {
            for target in targets {
                if !card.targets.contains(&target) {
                    card.targets.push(target);
                }
            }
            self.fit_text(ctx, id);
        }
    }

    pub(super) fn pick_targets(&mut self, ctx: &egui::Context, id: CardId) {
        let dialog = file_dialog().set_title("Choose files to link to");
        self.pick(ctx, async move {
            let files = dialog.pick_files().await?;
            let paths = files.iter().map(|f| f.path().to_owned()).collect();
            Some(Picked::Targets(id, paths))
        });
    }

    /// Buttons for the selected notes.
    pub(super) fn note_tools(&mut self, ui: &mut Ui) {
        let Some((status, due)) = self.selected_notes().next().map(|c| (c.status, c.due)) else {
            return;
        };
        let ctx = ui.ctx().clone();
        let mut new_status = status;
        let label = match status {
            Some(s) => icons::colored(ui, icons::FLAG, s.name(), Color32::WHITE),
            None => icons::label(ui, icons::FLAG, "Status"),
        };
        let mut button = Button::new(label);
        if let Some(status) = status {
            button = button.fill(status.color());
        }
        menu(ui, button, |ui| {
            for choice in [
                None,
                Some(Status::Todo),
                Some(Status::Doing),
                Some(Status::Done),
            ] {
                let name = choice.map_or("No status", Status::name);
                let color = choice.map_or(Color32::from_gray(70), Status::color);
                let text = egui::RichText::new(name).color(Color32::WHITE);
                let button = Button::new(text).fill(color).min_size(vec2(110.0, 26.0));
                if ui.add(button).clicked() {
                    new_status = choice;
                    ui.close();
                }
            }
            ui.weak("Or press S");
        });
        if new_status != status {
            self.selected_notes().for_each(|c| c.status = new_status);
        }

        let today = self.today;
        let mut new_due = due;
        let label = due.map_or("Due date".to_owned(), |d| planning::due_text(d, today));
        let label = icons::label(ui, icons::CALENDAR_BLANK, &label);
        menu(ui, Button::new(label), |ui| {
            if let Some(picked) = calendar(ui, due, today) {
                new_due = picked;
                ui.close();
            }
        });
        if new_due != due {
            self.selected_notes().for_each(|c| c.due = new_due);
            for id in self.selection.clone() {
                self.fit_text(&ctx, id);
            }
        }

        let Some(id) = self.single_selection() else {
            return;
        };
        let hint = self.hint(
            "Add tick boxes to the note. Enter adds the next one",
            Action::Checklist,
        );
        if ui
            .button(icons::label(ui, icons::LIST_CHECKS, "Checklist"))
            .on_hover_text(hint)
            .clicked()
        {
            self.make_checklist(&ctx, id);
        }
        self.link_menu(ui, id);
        let hint = "Attach an image. Or drop or paste one with the note selected";
        if icons::button(ui, true, icons::PAPERCLIP, hint).clicked() {
            self.pick_attachments(&ctx, id);
        }
    }

    fn link_menu(&mut self, ui: &mut Ui, id: CardId) {
        let ctx = ui.ctx().clone();
        let targets = self.board.card(id).map_or(vec![], |c| c.targets.clone());
        let mut typed = std::mem::take(&mut self.link_text);
        let (mut add, mut choose, mut remove) = (false, false, None);
        let label = icons::label(ui, icons::LINK, "Link");
        menu(ui, Button::new(label), |ui| {
            ui.set_width(300.0);
            for (i, target) in targets.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                    ui.add(egui::Label::new(links::name(target)).truncate())
                        .on_hover_text(target);
                });
            }
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut typed)
                    .hint_text("Web address")
                    .desired_width(230.0);
                let field = ui.add(field);
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                add = ui.button("Add").clicked() || enter;
            });
            choose = ui.button("Choose files...").clicked();
            if (add && !typed.trim().is_empty()) || choose {
                ui.close();
            }
        });
        if choose {
            self.pick_targets(&ctx, id);
        }
        if let (Some(i), Some(card)) = (remove, self.board.card_mut(id)) {
            card.targets.remove(i);
        }
        if add && !typed.trim().is_empty() {
            self.add_targets(&ctx, id, vec![links::address(&typed)]);
            typed.clear();
        }
        self.link_text = typed;
    }
}

/// A month to pick a day from. Returns the new choice once something is clicked.
fn calendar(ui: &mut Ui, due: Option<NaiveDate>, today: NaiveDate) -> Option<Option<NaiveDate>> {
    let mut picked = None;
    ui.horizontal(|ui| {
        let quick = [("Today", 0), ("Tomorrow", 1), ("In a week", 7)];
        for (name, days) in quick {
            if ui.button(name).clicked() {
                picked = Some(today.checked_add_days(Days::new(days)));
            }
        }
        if due.is_some() && ui.button("No date").clicked() {
            picked = Some(None);
        }
    });
    ui.separator();
    let memory = egui::Id::unique(("calendar", due));
    let shown = ui.data(|d| d.get_temp::<NaiveDate>(memory));
    let shown = shown.unwrap_or(due.unwrap_or(today));
    let first = shown.with_day(1).unwrap_or(shown);
    let mut turned = None;
    ui.horizontal(|ui| {
        if icons::button(ui, true, icons::CARET_LEFT, "Previous month").clicked() {
            turned = first.checked_sub_months(Months::new(1));
        }
        if icons::button(ui, true, icons::CARET_RIGHT, "Next month").clicked() {
            turned = first.checked_add_months(Months::new(1));
        }
        ui.strong(first.format("%B %Y").to_string());
    });
    if let Some(month) = turned {
        ui.data_mut(|d| d.insert_temp(memory, month));
    }
    egui::Grid::new("days")
        .spacing(Vec2::splat(3.0))
        .show(ui, |ui| {
            for name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
                ui.vertical_centered(|ui| ui.weak(name));
            }
            ui.end_row();
            let before = first.weekday().num_days_from_monday() as u64;
            // Always six weeks, so the menu keeps its size.
            for cell in 0..42 {
                let day = first
                    .checked_add_days(Days::new(cell))
                    .and_then(|d| d.checked_sub_days(Days::new(before)));
                if let Some(day) = day {
                    let mut text = egui::RichText::new(day.day().to_string());
                    if day == today {
                        text = text.strong().underline();
                    } else if day.month() != first.month() {
                        text = text.weak();
                    }
                    let button = Button::new(text)
                        .selected(due == Some(day))
                        .min_size(vec2(34.0, 26.0));
                    if ui.add(button).clicked() {
                        picked = Some(Some(day));
                    }
                }
                if cell % 7 == 6 {
                    ui.end_row();
                }
            }
        });
    picked
}
