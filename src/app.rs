//! The window: toolbar, canvas, and everything you can do with the mouse and keyboard.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, FontId, Key, KeyboardShortcut, Modifiers,
    PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
    ViewportCommand, pos2, vec2,
};

use crate::board::{Board, Card, CardId, Content, Error, Link, PHOTO_BORDER, PHOTO_CAPTION};
use crate::export;
use crate::photo;
use crate::physics::{Key as RopeKey, Physics};

const NOTE_SIZE: Vec2 = vec2(200.0, 130.0);
const PHOTO_WIDTH: f32 = 260.0;
const NOTE_PADDING: Vec2 = vec2(12.0, 18.0);
const FONT_SIZE: f32 = 16.0;
const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 0.05..=5.0;
const UNDO_LIMIT: usize = 200;

const CORK: Color32 = Color32::from_rgb(176, 132, 88);
const CORK_DOT: Color32 = Color32::from_rgb(156, 113, 72);
const STRING: Color32 = Color32::from_rgb(190, 24, 32);
const SELECTED: Color32 = Color32::from_rgb(40, 120, 240);
const INK: Color32 = Color32::from_rgb(35, 32, 28);
const NOTE_COLORS: [Color32; 5] = [
    Color32::from_rgb(253, 236, 140),
    Color32::from_rgb(250, 190, 200),
    Color32::from_rgb(180, 220, 250),
    Color32::from_rgb(195, 232, 175),
    Color32::from_rgb(248, 244, 234),
];

struct View {
    pan: Vec2,
    zoom: f32,
}

impl View {
    fn to_screen(&self, p: Pos2) -> Pos2 {
        (p.to_vec2() * self.zoom + self.pan).to_pos2()
    }
    fn to_world(&self, p: Pos2) -> Pos2 {
        ((p.to_vec2() - self.pan) / self.zoom).to_pos2()
    }
    fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }
    /// Zooms while keeping the point under `at` still.
    fn zoom_at(&mut self, at: Pos2, factor: f32) {
        let world = self.to_world(at);
        self.zoom = (self.zoom * factor).clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
        self.pan = at.to_vec2() - world.to_vec2() * self.zoom;
    }
}

/// What the current mouse drag is doing. Positions are in board coordinates.
enum Drag {
    None,
    Pan,
    Move { start: Pos2, cards: Vec<(CardId, Pos2)> },
    Resize { id: CardId, start: Pos2, size: Vec2 },
    String { from: CardId },
    Select { start: Pos2 },
}

/// Things that would lose unsaved work.
#[derive(Clone, Copy, PartialEq)]
enum Leave {
    New,
    Open,
    Quit,
}

enum Picked {
    Open(PathBuf),
    Save(PathBuf),
    Images(Vec<PathBuf>),
    Export(PathBuf),
}

pub struct App {
    board: Board,
    /// The board as of the last undo step.
    committed: Board,
    saved: Board,
    undo: Vec<Board>,
    redo: Vec<Board>,
    /// Never goes backwards, not even on undo, so textures can be keyed by id.
    next_id: CardId,
    path: Option<PathBuf>,

    view: View,
    canvas: Rect,
    fit_requested: bool,
    selection: HashSet<CardId>,
    selected_link: Option<Link>,
    /// The card being typed in, and whether it still needs keyboard focus.
    editing: Option<(CardId, bool)>,
    drag: Drag,
    physics: Physics,

    textures: HashMap<CardId, Option<TextureHandle>>,
    /// An open file dialog, running off the UI thread.
    dialog: Option<Receiver<Option<Picked>>>,
    confirm: Option<Leave>,
    after_save: Option<Leave>,
    quitting: bool,
    title: String,
    status: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            board: Board::default(),
            committed: Board::default(),
            saved: Board::default(),
            undo: vec![],
            redo: vec![],
            next_id: 1,
            path: None,
            view: View { pan: Vec2::ZERO, zoom: 1.0 },
            canvas: Rect::ZERO,
            fit_requested: true,
            selection: HashSet::new(),
            selected_link: None,
            editing: None,
            drag: Drag::None,
            physics: Physics::default(),
            textures: HashMap::new(),
            dialog: None,
            confirm: None,
            after_save: None,
            quitting: false,
            title: String::new(),
            status: String::new(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

// Files, history and board changes.
impl App {
    fn dirty(&self) -> bool {
        self.board != self.saved
    }

    fn replace_board(&mut self, board: Board, path: Option<PathBuf>) {
        *self = Self {
            next_id: board.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1,
            committed: board.clone(),
            saved: board.clone(),
            board,
            path,
            canvas: self.canvas,
            title: std::mem::take(&mut self.title),
            ..Self::default()
        };
    }

    pub fn open(&mut self, path: PathBuf) {
        match Board::load(&path) {
            Ok(board) => self.replace_board(board, Some(path)),
            Err(e) => self.status = format!("Couldn't open {}: {e}", path.display()),
        }
    }

    fn save(&mut self, ctx: &egui::Context) {
        match self.path.clone() {
            Some(path) => self.save_to(ctx, path),
            None => self.save_as(ctx),
        }
    }

    fn save_as(&mut self, ctx: &egui::Context) {
        let name = self.path.as_deref().and_then(Path::file_name);
        let name = name.map_or("Untitled.board".into(), |n| n.to_string_lossy().into_owned());
        let dialog = file_dialog().add_filter("Whiteboard", &["board"]).set_file_name(name);
        self.pick(ctx, async move {
            let mut path = dialog.save_file().await?.path().to_owned();
            // Append only when there is no extension, so the dialog's own overwrite
            // question always covers the file we actually write.
            if path.extension().is_none() && !path.with_extension("board").exists() {
                path.set_extension("board");
            }
            Some(Picked::Save(path))
        });
    }

    fn save_to(&mut self, ctx: &egui::Context, path: PathBuf) {
        match self.board.save(&path) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.saved = self.board.clone();
                self.path = Some(path);
                if let Some(leave) = self.after_save.take() {
                    self.leave(ctx, leave);
                }
            }
            Err(e) => {
                self.after_save = None;
                self.status = format!("Couldn't save {}: {e}", path.display());
            }
        }
    }

    fn pick_images(&mut self, ctx: &egui::Context) {
        let dialog = file_dialog().add_filter("Images", &photo::EXTENSIONS);
        self.pick(ctx, async move {
            let files = dialog.pick_files().await?;
            Some(Picked::Images(files.iter().map(|f| f.path().to_owned()).collect()))
        });
    }

    fn pick(
        &mut self,
        ctx: &egui::Context,
        dialog: impl Future<Output = Option<Picked>> + Send + 'static,
    ) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(pollster::block_on(dialog));
            ctx.request_repaint();
        });
        self.dialog = Some(rx);
    }

    fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.dialog else { return };
        let picked = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.status = "The file dialog couldn't be opened".into();
                None
            }
            Ok(picked) => picked,
        };
        self.dialog = None;
        match picked {
            Some(Picked::Open(path)) => self.open(path),
            Some(Picked::Save(path)) => self.save_to(ctx, path),
            Some(Picked::Images(paths)) => self.add_files(&paths, self.center()),
            Some(Picked::Export(folder)) => self.export_into(&folder),
            None => self.after_save = None,
        }
    }

    fn name(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_stem);
        name.map_or("Untitled".into(), |n| n.to_string_lossy().into_owned())
    }

    fn export(&mut self, ctx: &egui::Context) {
        let dialog = file_dialog().set_title("Choose where to put the exported folder");
        self.pick(ctx, async move {
            Some(Picked::Export(dialog.pick_folder().await?.path().to_owned()))
        });
    }

    fn export_into(&mut self, folder: &Path) {
        let dir = folder.join(format!("{}-export", self.name()));
        self.status = match export::export(&self.board, &self.name(), &dir) {
            Ok(path) => format!("Exported {}", path.display()),
            Err(e) => format!("Couldn't export to {}: {e}", dir.display()),
        };
    }

    /// Does something that discards the board, asking first if it has unsaved changes.
    fn try_leave(&mut self, ctx: &egui::Context, leave: Leave) {
        if self.dirty() {
            self.confirm = Some(leave);
        } else {
            self.leave(ctx, leave);
        }
    }

    fn leave(&mut self, ctx: &egui::Context, leave: Leave) {
        match leave {
            Leave::New => self.replace_board(Board::default(), None),
            Leave::Open => {
                let dialog = file_dialog().add_filter("Whiteboard", &["board"]);
                self.pick(ctx, async move {
                    Some(Picked::Open(dialog.pick_file().await?.path().to_owned()))
                });
            }
            Leave::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Records an undo step once the user has finished what they were doing.
    fn commit(&mut self) {
        if self.board != self.committed {
            self.undo.push(std::mem::replace(&mut self.committed, self.board.clone()));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn step_history(&mut self, back: bool) {
        self.commit();
        let (from, to) = match back {
            true => (&mut self.undo, &mut self.redo),
            false => (&mut self.redo, &mut self.undo),
        };
        if let Some(board) = from.pop() {
            to.push(std::mem::replace(&mut self.board, board.clone()));
            self.committed = board;
            self.editing = None;
            self.selected_link = None;
            self.drag = Drag::None;
            let board = &self.board;
            self.selection.retain(|id| board.card(*id).is_some());
        }
    }

    fn center(&self) -> Pos2 {
        self.view.to_world(self.canvas.center())
    }

    fn add_card(&mut self, center: Pos2, size: Vec2, text: String, content: Content) -> CardId {
        let id = self.next_id;
        self.next_id += 1;
        let pos = center - size / 2.0;
        self.board.cards.push(Card { id, pos, size, text, collapsed: false, content });
        self.selection = HashSet::from([id]);
        self.selected_link = None;
        id
    }

    fn add_note(&mut self, center: Pos2) -> CardId {
        let id = self.add_card(center, NOTE_SIZE, String::new(), Content::Note { color: 0 });
        self.editing = Some((id, true));
        id
    }

    /// Adds a note tied to `parent`, below it and beside any existing children.
    fn add_branch(&mut self, parent: CardId) {
        let children: Vec<CardId> =
            self.board.links.iter().filter(|l| l.from == parent).map(|l| l.to).collect();
        let right = self
            .board
            .cards
            .iter()
            .filter(|c| children.contains(&c.id))
            .map(|c| c.rect().right())
            .reduce(f32::max);
        let Some(card) = self.board.card_mut(parent) else { return };
        card.collapsed = false;
        let x = right.map_or(card.rect().center().x, |r| r + 40.0 + NOTE_SIZE.x / 2.0);
        let center = pos2(x, card.rect().bottom() + 80.0 + NOTE_SIZE.y / 2.0);
        let id = self.add_note(center);
        self.board.link(parent, id);
        let screen = self.view.to_screen(center);
        if !self.canvas.shrink(60.0).contains(screen) {
            self.view.pan += self.canvas.center() - screen;
        }
    }

    fn add_image(&mut self, data: Vec<u8>, center: Pos2) -> Result<(), Error> {
        let [w, h] = photo::decode(&data)?.resolution();
        let height = PHOTO_WIDTH * h as f32 / w as f32;
        let size = vec2(PHOTO_WIDTH + 2.0 * PHOTO_BORDER, height + PHOTO_BORDER + PHOTO_CAPTION);
        self.add_card(center, size, String::new(), Content::Image(Arc::new(data)));
        Ok(())
    }

    fn add_files(&mut self, paths: &[PathBuf], at: Pos2) {
        let mut added = HashSet::new();
        for path in paths {
            let offset = Vec2::splat(30.0 * added.len() as f32);
            let result = std::fs::read(path)
                .map_err(Error::from)
                .and_then(|data| self.add_image(data, at + offset));
            match result {
                Ok(()) => added.extend(self.selection.iter().copied()),
                Err(e) => self.status = format!("Couldn't add {}: {e}", path.display()),
            }
        }
        if !added.is_empty() {
            self.selection = added;
        }
    }

    fn delete_selected(&mut self) {
        if let Some(link) = self.selected_link.take() {
            self.board.links.retain(|l| *l != link);
        }
        // A collapsed card stands for its whole branch.
        let doomed = self.with_collapsed_branches(self.selection.clone());
        self.board.remove_cards(&doomed);
        self.selection.clear();
        self.editing = None;
    }

    fn with_collapsed_branches(&self, mut ids: HashSet<CardId>) -> HashSet<CardId> {
        let collapsed = self.board.cards.iter().filter(|c| c.collapsed && ids.contains(&c.id));
        let inside: Vec<CardId> = collapsed.flat_map(|c| self.board.descendants(c.id)).collect();
        ids.extend(inside);
        ids
    }

    fn fit(&mut self) {
        let hidden = self.board.hidden();
        let visible = self.board.cards.iter().filter(|c| !hidden.contains(&c.id));
        let Some(bounds) = visible.map(Card::rect).reduce(|a, b| a.union(b)) else {
            self.view = View { pan: self.canvas.center().to_vec2(), zoom: 1.0 };
            return;
        };
        let scale = self.canvas.shrink(40.0).size() / bounds.size();
        self.view.zoom = scale.min_elem().clamp(*ZOOM_RANGE.start(), 1.5);
        self.view.pan = self.canvas.center().to_vec2() - bounds.center().to_vec2() * self.view.zoom;
    }
}

// User interface.
impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.poll_dialog(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Leave::Quit);
        }
        if self.confirm.is_none() {
            self.shortcuts(&ctx);
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| self.toolbar(ui));
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{:.0}%", self.view.zoom * 100.0));
                ui.separator();
                ui.label(match self.status.as_str() {
                    "" => "Scroll to move, Ctrl+scroll to zoom. Drag from a pin to tie a string.",
                    status => status,
                });
            });
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas(ui));
        self.confirm_dialog(&ctx);

        if self.editing.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            self.commit();
        }
        let name = self.name();
        let mark = if self.dirty() { "*" } else { "" };
        let title = format!("{name}{mark} - Whiteboard Planner");
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |modifiers, key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        const CTRL: Modifiers = Modifiers::COMMAND;
        const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        if pressed(CTRL_SHIFT, Key::S) {
            self.save_as(ctx);
        } else if pressed(CTRL, Key::S) {
            self.save(ctx);
        } else if pressed(CTRL, Key::O) {
            self.try_leave(ctx, Leave::Open);
        } else if pressed(CTRL, Key::N) {
            self.try_leave(ctx, Leave::New);
        }
        if self.editing.is_some() {
            return; // Everything below belongs to the text editor while typing.
        }
        if pressed(CTRL_SHIFT, Key::Z) || pressed(CTRL, Key::Y) {
            self.step_history(false);
        } else if pressed(CTRL, Key::Z) {
            self.step_history(true);
        } else if pressed(CTRL, Key::A) {
            let hidden = self.board.hidden();
            let ids = self.board.cards.iter().map(|c| c.id);
            self.selection = ids.filter(|id| !hidden.contains(id)).collect();
        } else if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace)
        {
            self.delete_selected();
        } else if pressed(Modifiers::NONE, Key::Escape) {
            self.selection.clear();
            self.selected_link = None;
            self.drag = Drag::None;
        } else if pressed(Modifiers::NONE, Key::F) {
            self.fit_requested = true;
        } else if pressed(Modifiers::NONE, Key::N) {
            self.add_note(self.center());
            self.swallow_typing(ctx);
        } else if pressed(Modifiers::NONE, Key::B)
            && let Some(id) = self.single_selection()
        {
            self.add_branch(id);
            self.swallow_typing(ctx);
        }

        let at = ctx.input(|i| i.pointer.latest_pos()).filter(|p| self.canvas.contains(*p));
        let at = at.map_or(self.center(), |p| self.view.to_world(p));
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PasteImage(img) => {
                    let result = photo::encode_png(&img).and_then(|data| self.add_image(data, at));
                    if let Err(e) = result {
                        self.status = format!("Couldn't paste the image: {e}");
                    }
                }
                egui::Event::Paste(text) => match photo::paths_in_text(&text) {
                    Some(paths) => self.add_files(&paths, at),
                    None => {
                        let content = Content::Note { color: 0 };
                        let id = self.add_card(at, NOTE_SIZE, text.trim().into(), content);
                        self.grow_note(ctx, id);
                    }
                },
                _ => {}
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let dropped: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_owned()).collect();
        self.add_files(&dropped, at);
    }

    /// Stops the "n" of the N shortcut from ending up in the new note.
    fn swallow_typing(&self, ctx: &egui::Context) {
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
    }

    fn single_selection(&self) -> Option<CardId> {
        (self.selection.len() == 1).then(|| self.selection.iter().next().copied())?
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ui.button("New").on_hover_text("Ctrl+N").clicked() {
            self.try_leave(&ctx, Leave::New);
        }
        if ui.button("Open").on_hover_text("Ctrl+O").clicked() {
            self.try_leave(&ctx, Leave::Open);
        }
        if ui.button("Save").on_hover_text("Ctrl+S").clicked() {
            self.save(&ctx);
        }
        if ui.button("Save as").on_hover_text("Ctrl+Shift+S").clicked() {
            self.save_as(&ctx);
        }
        let hint = "Markdown and image files that Claude can read";
        if ui.button("Export").on_hover_text(hint).clicked() {
            self.export(&ctx);
        }
        ui.separator();
        if ui.button("Add note").on_hover_text("N, or double-click the board").clicked() {
            self.add_note(self.center());
        }
        if ui.button("Add images").on_hover_text("Or drop files, or paste with Ctrl+V").clicked() {
            self.pick_images(&ctx);
        }
        ui.separator();
        let can_undo = !self.undo.is_empty() || self.board != self.committed;
        if ui.add_enabled(can_undo, Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
            self.step_history(true);
        }
        let can_redo = !self.redo.is_empty();
        if ui.add_enabled(can_redo, Button::new("Redo")).on_hover_text("Ctrl+Shift+Z").clicked() {
            self.step_history(false);
        }
        if ui.button("Fit").on_hover_text("Show the whole board (F)").clicked() {
            self.fit_requested = true;
        }

        if let Some(id) = self.single_selection() {
            ui.separator();
            if ui.button("Add branch").on_hover_text("B").clicked() {
                self.add_branch(id);
            }
            let has_children = self.board.has_children(id);
            if let Some(card) = self.board.card_mut(id)
                && (has_children || card.collapsed)
            {
                let label = if card.collapsed { "Expand" } else { "Collapse" };
                if ui.button(label).clicked() {
                    card.collapsed = !card.collapsed;
                }
            }
        }
        let is_note = |c: &&mut Card| matches!(c.content, Content::Note { .. });
        let selection = &self.selection;
        let mut notes: Vec<&mut Card> =
            self.board.cards.iter_mut().filter(|c| selection.contains(&c.id)).filter(is_note).collect();
        if !notes.is_empty() {
            for (i, fill) in NOTE_COLORS.into_iter().enumerate() {
                if ui.add(Button::new("").fill(fill).min_size(Vec2::splat(20.0))).clicked() {
                    for note in &mut notes {
                        note.content = Content::Note { color: i as u8 };
                    }
                }
            }
        }
        if (!self.selection.is_empty() || self.selected_link.is_some())
            && ui.button("Delete").on_hover_text("Del").clicked()
        {
            self.delete_selected();
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(leave) = self.confirm else { return };
        let modal = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.heading("Save changes to this board?");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.confirm = None;
                    self.after_save = Some(leave);
                    self.save(ctx);
                }
                if ui.button("Don't save").clicked() {
                    self.confirm = None;
                    self.leave(ctx, leave);
                }
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
            });
        });
        if modal.should_close() {
            self.confirm = None;
        }
    }

    fn pin_radius(&self) -> f32 {
        (6.0 * self.view.zoom).clamp(3.0, 14.0)
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.canvas = rect;
        if std::mem::take(&mut self.fit_requested) {
            self.fit();
        }
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));

        if response.contains_pointer() {
            let (scroll, zoom, pointer) =
                ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
            self.view.pan += scroll;
            if zoom != 1.0 && let Some(pointer) = pointer {
                self.view.zoom_at(pointer, zoom);
            }
        }

        let hidden = self.board.hidden();
        self.selection.retain(|id| !hidden.contains(id));
        self.pointer(ui, &response, &hidden);
        // Recomputed because the pointer may just have changed the board.
        let hidden = self.board.hidden();
        self.simulate(ui, &hidden);
        self.paint(ui, &hidden);
        self.editor(ui, &hidden);
    }

    fn card_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<&Card> {
        let world = self.view.to_world(p);
        let mut cards = self.board.cards.iter().rev();
        cards.find(|c| !hidden.contains(&c.id) && c.rect().contains(world))
    }

    fn pin_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<CardId> {
        let reach = self.pin_radius() + 4.0;
        let mut cards = self.board.cards.iter().rev();
        cards
            .find(|c| !hidden.contains(&c.id) && self.view.to_screen(c.pin()).distance(p) <= reach)
            .map(|c| c.id)
    }

    fn string_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<Link> {
        let near = |l: &&Link| {
            let visible = !hidden.contains(&l.from) && !hidden.contains(&l.to);
            visible
                && self.string_on_screen((l.from, Some(l.to))).is_some_and(|points| {
                    points.windows(2).any(|w| distance_to_segment(p, w[0], w[1]) < 6.0)
                })
        };
        self.board.links.iter().rev().find(near).copied()
    }

    fn string_on_screen(&self, key: RopeKey) -> Option<Vec<Pos2>> {
        let points = self.physics.points(key)?;
        Some(points.iter().map(|p| self.view.to_screen(*p)).collect())
    }

    /// Lets the visible strings follow their cards and swing.
    fn simulate(&mut self, ui: &Ui, hidden: &HashSet<CardId>) {
        let mut strings = vec![];
        for link in &self.board.links {
            if let (Some(from), Some(to)) = (self.board.card(link.from), self.board.card(link.to))
                && !hidden.contains(&from.id)
                && !hidden.contains(&to.id)
            {
                strings.push(((from.id, Some(to.id)), from.pin(), to.pin()));
            }
        }
        if let Drag::String { from } = self.drag
            && let Some(card) = self.board.card(from)
            && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        {
            strings.push(((from, None), card.pin(), self.view.to_world(p)));
        }
        if self.physics.update(&strings, ui.input(|i| i.stable_dt)) {
            ui.ctx().request_repaint();
        }
    }

    fn resize_handle(&self, card: &Card) -> Rect {
        Rect::from_center_size(self.view.rect(card.rect()).max, Vec2::splat(12.0))
    }

    fn pointer(&mut self, ui: &Ui, response: &egui::Response, hidden: &HashSet<CardId>) {
        let modifiers = ui.input(|i| i.modifiers);
        let pointer = response.interact_pointer_pos();

        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let primary = response.drag_started_by(PointerButton::Primary);
            self.drag = self.begin_drag(origin, primary, modifiers, hidden);
        }
        if response.dragged()
            && let Some(p) = pointer
        {
            let world = self.view.to_world(p);
            match &self.drag {
                Drag::Pan => self.view.pan += response.drag_delta(),
                Drag::Move { start, cards } => {
                    for (id, pos) in cards {
                        if let Some(card) = self.board.card_mut(*id) {
                            card.pos = *pos + (world - *start);
                        }
                    }
                }
                Drag::Resize { id, start, size } => {
                    if let Some(card) = self.board.card_mut(*id) {
                        card.size = resized(&card.content, *size, world - *start);
                    }
                }
                Drag::None | Drag::String { .. } | Drag::Select { .. } => {}
            }
        }
        if response.drag_stopped() {
            let drag = std::mem::replace(&mut self.drag, Drag::None);
            if let Some(p) = pointer {
                self.finish_drag(ui.ctx(), drag, p, hidden);
            }
        }

        if response.double_clicked()
            && let Some(p) = pointer
        {
            match self.card_at(p, hidden).map(|c| c.id) {
                Some(id) => self.editing = Some((id, true)),
                None => {
                    self.add_note(self.view.to_world(p));
                }
            }
        } else if response.clicked()
            && let Some(p) = pointer
        {
            let card = self.pin_at(p, hidden).or(self.card_at(p, hidden).map(|c| c.id));
            // Strings are drawn over cards, but a card is the likelier target there.
            self.selected_link =
                if card.is_none() { self.string_at(p, hidden) } else { None };
            if card.is_none() {
                self.physics.push(self.view.to_world(p), 1.0 / self.view.zoom);
            }
            if !modifiers.command {
                self.selection.clear();
            }
            if let Some(id) = card {
                if !self.selection.remove(&id) {
                    self.selection.insert(id);
                }
                self.board.raise(&HashSet::from([id]));
            }
        }

        if let Some(p) = response.hover_pos() {
            let on_handle = self
                .single_selection()
                .and_then(|id| self.board.card(id))
                .is_some_and(|c| self.resize_handle(c).contains(p));
            let icon = match self.drag {
                Drag::Pan | Drag::Move { .. } => CursorIcon::Grabbing,
                Drag::Resize { .. } => CursorIcon::ResizeNwSe,
                Drag::String { .. } | Drag::Select { .. } => CursorIcon::Crosshair,
                Drag::None if self.pin_at(p, hidden).is_some() => CursorIcon::Crosshair,
                Drag::None if on_handle => CursorIcon::ResizeNwSe,
                Drag::None => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    fn begin_drag(
        &mut self,
        origin: Pos2,
        primary: bool,
        modifiers: Modifiers,
        hidden: &HashSet<CardId>,
    ) -> Drag {
        let start = self.view.to_world(origin);
        if !primary {
            return Drag::Pan;
        }
        if let Some(from) = self.pin_at(origin, hidden) {
            return Drag::String { from };
        }
        if let Some(card) = self.single_selection().and_then(|id| self.board.card(id))
            && self.resize_handle(card).contains(origin)
        {
            return Drag::Resize { id: card.id, start, size: card.size };
        }
        let Some(id) = self.card_at(origin, hidden).map(|c| c.id) else {
            return if modifiers.shift { Drag::Select { start } } else { Drag::Pan };
        };
        if !self.selection.contains(&id) {
            self.selection = HashSet::from([id]);
            self.selected_link = None;
        }
        let mut moving = self.with_collapsed_branches(self.selection.clone());
        if modifiers.command {
            for id in &self.selection {
                moving.extend(self.board.descendants(*id));
            }
        }
        self.board.raise(&moving);
        let cards = self.board.cards.iter().filter(|c| moving.contains(&c.id));
        Drag::Move { start, cards: cards.map(|c| (c.id, c.pos)).collect() }
    }

    fn finish_drag(
        &mut self,
        ctx: &egui::Context,
        drag: Drag,
        p: Pos2,
        hidden: &HashSet<CardId>,
    ) {
        match drag {
            Drag::String { from } => {
                let target = self.pin_at(p, hidden).or(self.card_at(p, hidden).map(|c| c.id));
                match target {
                    Some(to) => {
                        self.board.link(from, to);
                    }
                    None if self.canvas.contains(p) => {
                        if let Some(card) = self.board.card_mut(from) {
                            card.collapsed = false;
                        }
                        let below = vec2(0.0, NOTE_SIZE.y / 2.0);
                        let id = self.add_note(self.view.to_world(p) + below);
                        self.board.link(from, id);
                    }
                    None => {}
                }
            }
            Drag::Select { start } => {
                let area = Rect::from_two_pos(start, self.view.to_world(p));
                let cards = self.board.cards.iter();
                self.selection = cards
                    .filter(|c| !hidden.contains(&c.id) && area.intersects(c.rect()))
                    .map(|c| c.id)
                    .collect();
            }
            Drag::Resize { id, .. } => self.grow_note(ctx, id),
            _ => {}
        }
    }

    /// Makes a note tall enough for its text.
    fn grow_note(&mut self, ctx: &egui::Context, id: CardId) {
        if let Some(card) = self.board.card_mut(id)
            && matches!(card.content, Content::Note { .. })
        {
            let width = card.size.x - 2.0 * NOTE_PADDING.x;
            let font = FontId::proportional(FONT_SIZE);
            let text = card.text.clone();
            let height = ctx.fonts_mut(|f| f.layout(text, font, INK, width).size().y);
            // A little spare room, since wrapping can differ slightly between zoom levels.
            card.size.y = card.size.y.max(height + 2.0 * NOTE_PADDING.y + 4.0);
        }
    }

    fn paint(&mut self, ui: &Ui, hidden: &HashSet<CardId>) {
        let painter = ui.painter();
        let zoom = self.view.zoom;
        painter.rect_filled(self.canvas, 0.0, CORK);
        self.paint_dots(painter);

        for card in self.board.cards.iter().filter(|c| !hidden.contains(&c.id)) {
            let rect = self.view.rect(card.rect());
            if !rect.expand(20.0).intersects(self.canvas) {
                continue;
            }
            let radius = 2.0 * zoom;
            let shadow = rect.translate(vec2(3.0, 4.0) * zoom);
            painter.rect_filled(shadow, radius, Color32::from_black_alpha(60));
            let editing = self.editing.is_some_and(|(id, _)| id == card.id);
            let text_area = self.view.rect(text_rect(card));
            match &card.content {
                Content::Note { color } => {
                    let fill = NOTE_COLORS[*color as usize % NOTE_COLORS.len()];
                    painter.rect_filled(rect, radius, fill);
                }
                Content::Image(data) => {
                    painter.rect_filled(rect, radius, Color32::from_rgb(250, 250, 246));
                    let mut area = card.rect().shrink(PHOTO_BORDER);
                    area.max.y = card.rect().max.y - PHOTO_CAPTION;
                    let area = self.view.rect(area);
                    let texture = self.textures.entry(card.id).or_insert_with(|| {
                        let options = egui::TextureOptions::LINEAR
                            .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                        let img = photo::decode(data).ok()?;
                        Some(ui.ctx().load_texture(format!("card-{}", card.id), img, options))
                    });
                    match texture {
                        Some(texture) => {
                            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                            painter.image(texture.id(), area, uv, Color32::WHITE);
                        }
                        None => {
                            let font = FontId::proportional(FONT_SIZE * zoom);
                            painter.text(area.center(), Align2::CENTER_CENTER, "Unreadable image", font, INK);
                        }
                    }
                }
            }
            // Text too small to read is slow to draw and only adds noise.
            if !editing && FONT_SIZE * zoom > 3.0 {
                let font = FontId::proportional(FONT_SIZE * zoom);
                let galley = painter.layout(card.text.clone(), font, INK, text_area.width());
                painter.with_clip_rect(text_area.expand(2.0).intersect(self.canvas)).galley(
                    text_area.min,
                    galley,
                    INK,
                );
            }
            if card.collapsed {
                let count = self.board.descendants(card.id).len();
                let font = FontId::proportional((14.0 * zoom).max(9.0));
                let at = rect.center_bottom();
                let galley = painter.layout_no_wrap(format!("+{count}"), font, Color32::WHITE);
                let badge = Rect::from_center_size(at, galley.size() + vec2(12.0, 4.0));
                painter.rect_filled(badge, badge.height() / 2.0, STRING);
                painter.galley(badge.center() - galley.size() / 2.0, galley, Color32::WHITE);
            }
            if self.selection.contains(&card.id) {
                let stroke = Stroke::new(2.0, SELECTED);
                painter.rect_stroke(rect, radius, stroke, StrokeKind::Outside);
                if self.selection.len() == 1 {
                    let handle = self.resize_handle(card);
                    painter.rect_filled(handle, 2.0, Color32::WHITE);
                    painter.rect_stroke(handle, 2.0, stroke, StrokeKind::Inside);
                }
            }
        }

        for link in &self.board.links {
            if let Some(points) = self.string_on_screen((link.from, Some(link.to))) {
                let color = if self.selected_link == Some(*link) { SELECTED } else { STRING };
                self.paint_string(painter, points, color);
            }
        }
        for card in self.board.cards.iter().filter(|c| !hidden.contains(&c.id)) {
            let center = self.view.to_screen(card.pin());
            let r = self.pin_radius();
            painter.circle_filled(center + Vec2::splat(r * 0.3), r, Color32::from_black_alpha(80));
            painter.circle_filled(center, r, Color32::from_rgb(214, 40, 44));
            painter.circle_filled(center - Vec2::splat(r * 0.3), r * 0.3, Color32::from_white_alpha(170));
        }

        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            match self.drag {
                Drag::String { from } => {
                    if let Some(points) = self.string_on_screen((from, None)) {
                        self.paint_string(painter, points, STRING);
                    }
                }
                Drag::Select { start } => {
                    let area = Rect::from_two_pos(self.view.to_screen(start), p);
                    painter.rect_filled(area, 0.0, SELECTED.gamma_multiply(0.15));
                    painter.rect_stroke(area, 0.0, Stroke::new(1.0, SELECTED), StrokeKind::Inside);
                }
                _ => {}
            }
        }
        if self.board.cards.is_empty() {
            let text = "Double-click to add a note\nDrop or paste images anywhere";
            let font = FontId::proportional(22.0);
            painter.text(self.canvas.center(), Align2::CENTER_CENTER, text, font, INK);
        }
    }

    fn paint_dots(&self, painter: &egui::Painter) {
        let mut step = 40.0 * self.view.zoom;
        while step < 28.0 {
            step *= 2.0;
        }
        let first = |pan: f32, min: f32| min + (pan - min).rem_euclid(step);
        let mut y = first(self.view.pan.y, self.canvas.top());
        while y < self.canvas.bottom() {
            let mut x = first(self.view.pan.x, self.canvas.left());
            while x < self.canvas.right() {
                let dot = pos2(x, y);
                let offset = self.physics.ripple_offset(self.view.to_world(dot));
                painter.circle_filled(dot + offset * self.view.zoom, 1.5, CORK_DOT);
                x += step;
            }
            y += step;
        }
    }

    fn paint_string(&self, painter: &egui::Painter, points: Vec<Pos2>, color: Color32) {
        let width = (2.5 * self.view.zoom).clamp(1.2, 6.0);
        // An arrowhead halfway along shows which card is the branch.
        let middle = points.len() / 2;
        let along = (points[middle + 1] - points[middle - 1]).normalized();
        let tip = points[middle] + along * width * 2.5;
        let back = tip - along * width * 5.0;
        let side = along.rot90() * width * 2.0;
        let long_enough = points[0].distance(points[points.len() - 1]) > 40.0;
        painter.line(points, Stroke::new(width, color));
        if long_enough {
            let head = vec![tip, back + side, back - side];
            painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
        }
    }

    /// The text box laid over the card being edited.
    fn editor(&mut self, ui: &mut Ui, hidden: &HashSet<CardId>) {
        let Some((id, focus)) = self.editing else { return };
        let zoom = self.view.zoom;
        let Some(card) = self.board.card_mut(id).filter(|_| !hidden.contains(&id)) else {
            self.editing = None;
            return;
        };
        let area = self.view.rect(text_rect(card));
        let is_note = matches!(card.content, Content::Note { .. });
        let edit = match is_note {
            true => egui::TextEdit::multiline(&mut card.text),
            false => egui::TextEdit::singleline(&mut card.text).hint_text("Caption"),
        };
        let edit = edit
            .id(egui::Id::unique(("card-text", id)))
            .font(FontId::proportional(FONT_SIZE * zoom))
            .text_color(INK)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_rows(1)
            .desired_width(area.width());
        let response = ui
            .scope(|ui| {
                ui.visuals_mut().text_cursor.stroke.color = INK;
                ui.visuals_mut().selection.bg_fill = Color32::from_rgb(150, 190, 250);
                ui.put(area, edit)
            })
            .inner;
        if focus {
            response.request_focus();
            self.editing = Some((id, false));
        } else if !response.has_focus() {
            self.editing = None;
        }
        self.grow_note(ui.ctx(), id);
    }
}

fn file_dialog() -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
}

fn text_rect(card: &Card) -> Rect {
    let rect = card.rect();
    match card.content {
        Content::Note { .. } => rect.shrink2(NOTE_PADDING),
        Content::Image(_) => Rect::from_min_max(
            pos2(rect.left() + PHOTO_BORDER, rect.bottom() - PHOTO_CAPTION + 6.0),
            rect.max - vec2(PHOTO_BORDER, 4.0),
        ),
    }
}

/// Photos keep their proportions; notes can be any shape.
fn resized(content: &Content, size: Vec2, delta: Vec2) -> Vec2 {
    match content {
        Content::Note { .. } => (size + delta).max(vec2(80.0, 60.0)),
        Content::Image(_) => {
            let border = vec2(2.0 * PHOTO_BORDER, PHOTO_BORDER + PHOTO_CAPTION);
            let photo = size - border;
            let width = (photo.x + delta.x).max(40.0);
            vec2(width, width * photo.y / photo.x) + border
        }
    }
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
