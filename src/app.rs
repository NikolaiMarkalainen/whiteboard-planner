//! The window: toolbar, canvas, and everything you can do with the mouse and keyboard.

mod advice;
mod areas;
mod clipboard;
mod dropper;
mod keys;
mod notes;
mod search;
mod stamps;
mod strings;
mod updates;
mod write;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, FontId, Key, KeyboardShortcut, Modifiers,
    PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
    ViewportCommand, pos2, vec2,
};

use self::keys::Action;
use crate::board::{
    Board, CORK, Card, CardId, Content, Duck, Error, Ink, Lamp, Link, Material, NOTE_COLORS,
    PHOTO_BORDER, PHOTO_CAPTION, SLATE, Symbol, distance_to_segment,
};
use crate::color_wheel::{self, CHALK, INK, menu, readable_on};
use crate::duck::{self, Pose};
use crate::export;
use crate::icons;
use crate::photo;
use crate::physics::{Key as RopeKey, Physics, Squeeze};
use crate::picture;
use crate::planning;
use crate::sound::{Sound, Sounds};
use crate::surface::{self, Light, Surface};

const NOTE_SIZE: Vec2 = vec2(180.0, 180.0);
const PHOTO_WIDTH: f32 = 260.0;
const NOTE_PADDING: Vec2 = vec2(14.0, 30.0);
const TEXT_PADDING: Vec2 = vec2(6.0, 12.0);
const TEXT_WIDTH: f32 = 280.0;
const FONT_SIZE: f32 = 16.0;
const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 0.05..=5.0;
const UNDO_LIMIT: usize = 200;

/// The badge on a folded branch.
const FOLDED: Color32 = Color32::from_rgb(142, 30, 36);
const SELECTED: Color32 = Color32::from_rgb(40, 120, 240);
/// Thumbnails of images attached to a note.
const THUMB: f32 = 46.0;
const THUMB_GAP: f32 = 7.0;
/// Seconds that "Squeak!" floats up from the duck.
const SQUEAK_TIME: f64 = 0.9;
/// Seconds the duck is left alone before it dozes off.
const SLEEPY_AFTER: f64 = 30.0;
/// Seconds per breath while it sleeps.
const BREATH: f64 = 4.0;
const LIGHT_COLORS: [Color32; 10] = [
    Color32::from_rgb(255, 214, 150),
    Color32::from_rgb(255, 172, 84),
    Color32::from_rgb(255, 244, 226),
    Color32::from_rgb(214, 232, 255),
    Color32::from_rgb(255, 70, 60),
    Color32::from_rgb(255, 90, 180),
    Color32::from_rgb(170, 90, 255),
    Color32::from_rgb(70, 110, 255),
    Color32::from_rgb(40, 220, 210),
    Color32::from_rgb(90, 230, 90),
];
const PEN_COLORS: [Color32; 10] = [
    INK,
    CHALK,
    Color32::from_rgb(200, 30, 36),
    Color32::from_rgb(235, 130, 30),
    Color32::from_rgb(245, 210, 60),
    Color32::from_rgb(40, 140, 70),
    Color32::from_rgb(40, 100, 210),
    Color32::from_rgb(130, 60, 170),
    Color32::from_rgb(230, 90, 150),
    Color32::from_rgb(120, 124, 130),
];
const BOARDS: [(&str, Color32, Material); 7] = [
    ("Slate", SLATE, Material::Felt),
    ("Cork", CORK, Material::Cork),
    ("Dark cork", Color32::from_rgb(98, 76, 58), Material::Cork),
    (
        "Whiteboard",
        Color32::from_rgb(251, 250, 246),
        Material::Smooth,
    ),
    (
        "Chalkboard",
        Color32::from_rgb(44, 74, 60),
        Material::Chalkboard,
    ),
    ("Blue felt", Color32::from_rgb(52, 78, 120), Material::Felt),
    ("Red felt", Color32::from_rgb(128, 40, 46), Material::Felt),
];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    /// Drags a box around several things.
    Area,
    Pen,
    Text,
    Eraser,
    Stamp,
    /// Picks up a colour, and then gives way to the tool before it.
    Dropper,
}

#[derive(Clone, Copy, PartialEq)]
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

/// What a picture of the duck depends on.
#[derive(PartialEq)]
struct DuckPicture {
    size: usize,
    squeeze: f32,
    sleep: f32,
    pose: Pose,
    light: duck::Vec3,
}

/// What the current mouse drag is doing. Positions are in board coordinates.
enum Drag {
    None,
    Pan,
    Move {
        start: Pos2,
        cards: Vec<(CardId, Pos2)>,
        ink: Vec<(usize, Ink)>,
    },
    Resize {
        id: CardId,
        start: Pos2,
        size: Vec2,
    },
    String {
        from: CardId,
    },
    /// `add` keeps what was already selected.
    Select {
        start: Pos2,
        add: bool,
    },
    Draw {
        points: Vec<Pos2>,
    },
    Erase {
        last: Pos2,
    },
    /// Turning the duck; `start` is on the screen.
    Turn {
        start: Pos2,
        pose: Pose,
    },
    /// `offset` is from the pointer to the middle of the duck.
    Duck {
        offset: Vec2,
    },
    /// `offset` is from the pointer to the middle of the lamp.
    Lamp {
        offset: Vec2,
    },
    /// Moving sides of the frame. `sides` is -1, 0 or 1 for left/right and top/bottom.
    Frame {
        sides: Vec2,
        start: Pos2,
        area: Rect,
    },
}

/// Things that would lose unsaved work.
#[derive(Clone, Copy, PartialEq)]
enum Leave {
    New,
    Open,
    Quit,
    /// Quit, and start the new version.
    Restart,
}

enum Picked {
    Open(PathBuf),
    Save(PathBuf),
    Images(Vec<PathBuf>),
    Attachments(CardId, Vec<PathBuf>),
    Targets(CardId, Vec<PathBuf>),
    Export(PathBuf),
    Picture(PathBuf),
}

pub struct App {
    board: Board,
    /// The board as of the last undo step.
    committed: Board,
    saved: Board,
    undo: Vec<Board>,
    redo: Vec<Board>,
    /// Never goes backwards, not even on undo.
    next_id: CardId,
    path: Option<PathBuf>,

    view: View,
    canvas: Rect,
    fit_requested: bool,
    /// The view as last fitted. While it stays untouched, resizing the window refits it.
    fitted: Option<View>,
    selection: HashSet<CardId>,
    /// Selected drawings, as positions in `board.ink`.
    ink_selection: BTreeSet<usize>,
    selected_link: Option<(CardId, CardId)>,
    /// The card being typed in, and whether it still needs keyboard focus.
    editing: Option<(CardId, bool)>,
    drag: Drag,
    physics: Physics,
    surface: Surface,

    tool: Tool,
    before_dropper: Tool,
    sampled: dropper::Sampled,
    /// `None` picks dark or light to suit the board.
    pen_color: Option<Color32>,
    /// Pen and eraser sizes are in screen points, so zoom in for finer work.
    pen_width: f32,
    eraser_width: f32,
    text_size: f32,
    /// Colour for new notes.
    note_color: Color32,
    note_clear: bool,
    squeeze: Squeeze,
    duck_held: bool,
    /// The latest picture of the duck, and what it was drawn for.
    duck_picture: Option<(DuckPicture, TextureHandle)>,
    /// When the duck was last touched.
    duck_touched: Option<f64>,
    /// How sound asleep the duck is, from 0 to 1.
    sleep: f32,
    /// When the duck last squeaked.
    squeaked: Option<f64>,
    /// Colour the lamp gets when it is switched on.
    lamp_color: Color32,
    /// And whether it is seen from above then.
    lamp_above: bool,
    /// Whether the list of keys is open.
    show_keys: Option<keys::Window>,
    keys: keys::Keys,
    /// Or not seen at all, only its light.
    lamp_hidden: bool,
    /// The image opened large: its card, and which attachment (`None` is the photo itself).
    viewer: Option<(CardId, Option<usize>)>,

    textures: Textures,
    sounds: Sounds,
    /// When the pen was last heard.
    scratched: f64,
    /// The duck's latest question, and when it asked.
    asked: Option<(usize, f64)>,
    asking: bool,
    /// What the stamp tool stamps.
    loaded: stamps::Loaded,
    /// Colour for new areas.
    area_color: Color32,
    /// For the first string on a board; later ones match those already there.
    string_color: Color32,
    clip: clipboard::Clip,
    updates: updates::Updates,
    /// Only while the search bar is open.
    search: Option<search::Search>,
    flight: Option<search::Flight>,
    /// Only while the panel with text made from the board is open.
    write: Option<write::Write>,
    /// Kept up to date for due dates.
    today: chrono::NaiveDate,
    /// The web address being typed in the link menu.
    link_text: String,
    /// An open file dialog, running off the UI thread.
    dialog: Option<Receiver<Option<Picked>>>,
    /// A picture being drawn; receives what to say about it.
    exporting: Option<Receiver<String>>,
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
            view: View {
                pan: Vec2::ZERO,
                zoom: 1.0,
            },
            canvas: Rect::ZERO,
            fit_requested: true,
            fitted: None,
            selection: HashSet::new(),
            ink_selection: BTreeSet::new(),
            selected_link: None,
            editing: None,
            drag: Drag::None,
            physics: Physics::default(),
            surface: Surface::default(),
            tool: Tool::Select,
            before_dropper: Tool::Select,
            sampled: Default::default(),
            pen_color: None,
            pen_width: 4.0,
            eraser_width: 30.0,
            text_size: 26.0,
            note_color: NOTE_COLORS[0],
            note_clear: false,
            squeeze: Squeeze::default(),
            duck_held: false,
            duck_picture: None,
            squeaked: None,
            duck_touched: None,
            sleep: 0.0,
            lamp_color: LIGHT_COLORS[0],
            lamp_above: false,
            lamp_hidden: false,
            show_keys: None,
            keys: Default::default(),
            viewer: None,
            textures: Textures::default(),
            sounds: Sounds::default(),
            scratched: 0.0,
            asked: None,
            asking: false,
            loaded: Default::default(),
            area_color: NOTE_COLORS[2],
            string_color: strings::STRING,
            clip: Default::default(),
            updates: Default::default(),
            search: None,
            flight: None,
            write: None,
            today: planning::today(),
            link_text: String::new(),
            dialog: None,
            exporting: None,
            confirm: None,
            after_save: None,
            quitting: false,
            title: String::new(),
            status: String::new(),
        }
    }
}

/// Name of the setting that remembers whether the sounds are off.
const MUTED: &str = "muted";
/// And whether to look for updates at the start.
const UPDATES: &str = "updates";
/// And the keys that were changed.
const KEYS: &str = "keys";

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(MUTED, self.sounds.muted.to_string());
        storage.set_string(UPDATES, self.updates.at_start.to_string());
        storage.set_string(KEYS, self.keys.to_text());
    }

    fn on_exit(&mut self) {
        self.relaunch();
    }

    /// Only the window's size and place, and the settings above.
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

// Files, history and board changes.
impl App {
    /// Picks up settings from the last time the app ran.
    pub fn restore(&mut self, storage: Option<&dyn eframe::Storage>) {
        let muted = storage.and_then(|s| s.get_string(MUTED));
        self.sounds.muted = muted.is_some_and(|m| m == "true");
        let updates = storage.and_then(|s| s.get_string(UPDATES));
        self.updates.at_start = updates.is_none_or(|u| u != "false");
        let keys = storage.and_then(|s| s.get_string(KEYS));
        self.keys = keys::Keys::from_text(&keys.unwrap_or_default());
    }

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
            surface: std::mem::take(&mut self.surface),
            pen_color: self.pen_color,
            pen_width: self.pen_width,
            eraser_width: self.eraser_width,
            text_size: self.text_size,
            note_color: self.note_color,
            note_clear: self.note_clear,
            lamp_color: self.lamp_color,
            lamp_above: self.lamp_above,
            lamp_hidden: self.lamp_hidden,
            keys: self.keys.clone(),
            clip: std::mem::take(&mut self.clip),
            updates: std::mem::take(&mut self.updates),
            loaded: std::mem::take(&mut self.loaded),
            sounds: std::mem::take(&mut self.sounds),
            asked: self.asked,
            area_color: self.area_color,
            string_color: self.string_color,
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
        let name = name.map_or("Untitled.board".into(), |n| {
            n.to_string_lossy().into_owned()
        });
        let dialog = file_dialog()
            .add_filter("Whiteboard", &["board"])
            .set_file_name(name);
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

    fn pick_attachments(&mut self, ctx: &egui::Context, id: CardId) {
        let dialog = file_dialog().add_filter("Images", &photo::EXTENSIONS);
        self.pick(ctx, async move {
            let files = dialog.pick_files().await?;
            let paths = files.iter().map(|f| f.path().to_owned()).collect();
            Some(Picked::Attachments(id, paths))
        });
    }

    fn pick_images(&mut self, ctx: &egui::Context) {
        let dialog = file_dialog().add_filter("Images", &photo::EXTENSIONS);
        self.pick(ctx, async move {
            let files = dialog.pick_files().await?;
            Some(Picked::Images(
                files.iter().map(|f| f.path().to_owned()).collect(),
            ))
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
            Some(Picked::Attachments(id, paths)) => self.attach_files(ctx, id, &paths),
            Some(Picked::Targets(id, paths)) => {
                let targets = paths.iter().map(|p| p.display().to_string());
                self.add_targets(ctx, id, targets.collect());
            }
            Some(Picked::Picture(path)) => self.export_picture(ctx, path),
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
            Some(Picked::Export(
                dialog.pick_folder().await?.path().to_owned(),
            ))
        });
    }

    /// Asks where to put a picture or PDF of the board.
    fn pick_picture(&mut self, ctx: &egui::Context, kind: &'static str, ending: &'static str) {
        let dialog = file_dialog()
            .add_filter(kind, &[ending])
            .set_file_name(format!("{}.{ending}", self.name()));
        self.pick(ctx, async move {
            let mut path = dialog.save_file().await?.path().to_owned();
            if path.extension().is_none() && !path.with_extension(ending).exists() {
                path.set_extension(ending);
            }
            Some(Picked::Picture(path))
        });
    }

    /// Draws the picture in the background, since a large one takes a few seconds.
    fn export_picture(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.status = "Drawing the picture...".into();
        let (tx, rx) = channel();
        let (board, ctx) = (self.board.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = picture::export(&board, &path);
            let _ = tx.send(match result {
                Ok(path) => format!("Exported {}", path.display()),
                Err(e) => format!("Couldn't export {}: {e}", path.display()),
            });
            ctx.request_repaint();
        });
        self.exporting = Some(rx);
    }

    fn poll_export(&mut self) {
        let Some(rx) = &self.exporting else { return };
        self.status = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => "The picture couldn't be drawn".into(),
            Ok(status) => status,
        };
        self.exporting = None;
    }

    pub fn with_board(board: Board) -> Self {
        let mut app = Self::default();
        app.replace_board(board, None);
        app
    }

    /// Draws only the board, with `corner` in the top left corner of the screen.
    pub fn pose(&mut self, ui: &mut Ui, screen: Rect, corner: Pos2, zoom: f32) {
        self.canvas = screen;
        self.view = View {
            pan: -corner.to_vec2() * zoom,
            zoom,
        };
        // No hints for whoever is using the mouse.
        self.tool = Tool::Pen;
        let hidden = self.board.hidden();
        // Until the strings hang still.
        for _ in 0..240 {
            self.simulate(ui, &hidden);
        }
        self.render_duck(ui.ctx());
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        self.paint(&painter, None, &hidden);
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
            Leave::Quit | Leave::Restart => {
                if leave == Leave::Restart {
                    self.restart();
                }
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Records an undo step once the user has finished what they were doing.
    fn commit(&mut self) {
        if self.board != self.committed {
            self.undo
                .push(std::mem::replace(&mut self.committed, self.board.clone()));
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
            self.ink_selection.clear();
        }
    }

    fn center(&self) -> Pos2 {
        self.view.to_world(self.canvas.center())
    }

    fn add_card(&mut self, center: Pos2, size: Vec2, text: String, content: Content) -> CardId {
        let id = self.next_id;
        self.next_id += 1;
        let pos = center - size / 2.0;
        let rect = Rect::from_min_size(pos, size);
        let mut card = Card::new(id, rect, text, content);
        card.clear = self.note_clear && notes::is_note(&card);
        self.board.cards.push(card);
        self.select_only(id);
        self.selected_link = None;
        id
    }

    fn add_note(&mut self, center: Pos2) -> CardId {
        let id = self.add_card(
            center,
            NOTE_SIZE,
            String::new(),
            Content::Note {
                color: self.note_color,
            },
        );
        self.editing = Some((id, true));
        self.sounds.play(Sound::Pin);
        id
    }

    fn pen_color(&self) -> Color32 {
        self.pen_color.unwrap_or(readable_on(self.board.color))
    }

    fn add_text(&mut self, at: Pos2) {
        let size = vec2(TEXT_WIDTH, self.text_size * 1.3 + 2.0 * TEXT_PADDING.y);
        let center = at + vec2(size.x / 2.0 - TEXT_PADDING.x, 0.0);
        let content = Content::Text {
            color: self.pen_color(),
            size: self.text_size,
        };
        let id = self.add_card(center, size, String::new(), content);
        self.editing = Some((id, true));
        self.tool = Tool::Select;
    }

    /// Text boxes that were left empty would be invisible, so they are removed.
    fn drop_empty_text(&mut self) {
        let editing = self.editing.map(|(id, _)| id);
        let empty = |c: &&Card| {
            matches!(c.content, Content::Text { .. })
                && c.text.trim().is_empty()
                && editing != Some(c.id)
        };
        let ids: HashSet<CardId> = self
            .board
            .cards
            .iter()
            .filter(empty)
            .map(|c| c.id)
            .collect();
        if !ids.is_empty() {
            self.board.remove_cards(&ids);
            self.selection.retain(|id| !ids.contains(id));
        }
    }

    /// Adds a note tied to `parent`, below it and beside any existing children.
    fn add_branch(&mut self, parent: CardId) {
        let children: Vec<CardId> = self
            .board
            .links
            .iter()
            .filter(|l| l.from == parent)
            .map(|l| l.to)
            .collect();
        let right = self
            .board
            .cards
            .iter()
            .filter(|c| children.contains(&c.id))
            .map(|c| c.rect().right())
            .reduce(f32::max);
        let Some(card) = self.board.card_mut(parent) else {
            return;
        };
        card.collapsed = false;
        let x = right.map_or(card.rect().center().x, |r| r + 40.0 + NOTE_SIZE.x / 2.0);
        let center = pos2(x, card.rect().bottom() + 80.0 + NOTE_SIZE.y / 2.0);
        let id = self.add_note(center);
        self.tie(parent, id);
        let screen = self.view.to_screen(center);
        if !self.canvas.shrink(60.0).contains(screen) {
            self.view.pan += self.canvas.center() - screen;
        }
    }

    fn add_image(&mut self, data: Vec<u8>, center: Pos2) -> Result<(), Error> {
        let [w, h] = photo::decode(&data)?.resolution();
        let height = PHOTO_WIDTH * h as f32 / w as f32;
        let size = vec2(
            PHOTO_WIDTH + 2.0 * PHOTO_BORDER,
            height + PHOTO_BORDER + PHOTO_CAPTION,
        );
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

    /// The note that added images belong to: the one being typed in, or the only one
    /// selected.
    fn attach_target(&self) -> Option<CardId> {
        let id = self.editing.map(|(id, _)| id).or(self.single_selection())?;
        let card = self.board.card(id)?;
        matches!(card.content, Content::Note { .. }).then_some(id)
    }

    fn attach(&mut self, ctx: &egui::Context, id: CardId, data: Vec<u8>) -> Result<(), Error> {
        photo::decode(&data)?;
        if let Some(card) = self.board.card_mut(id) {
            card.attachments.push(Arc::new(data));
            self.fit_text(ctx, id);
            self.status = "Attached to the note. Click the thumbnail to enlarge it.".into();
        }
        Ok(())
    }

    fn attach_files(&mut self, ctx: &egui::Context, id: CardId, paths: &[PathBuf]) {
        for path in paths {
            let data = std::fs::read(path).map_err(Error::from);
            if let Err(e) = data.and_then(|data| self.attach(ctx, id, data)) {
                self.status = format!("Couldn't attach {}: {e}", path.display());
            }
        }
    }

    /// Images from outside go onto the selected note, or else onto the board.
    fn receive_files(&mut self, ctx: &egui::Context, paths: &[PathBuf], at: Pos2) {
        let (images, others): (Vec<_>, Vec<_>) =
            paths.iter().cloned().partition(|p| photo::is_image(p));
        let target = self.attach_target();
        match target {
            Some(id) => self.attach_files(ctx, id, &images),
            None => self.add_files(&images, at),
        }
        if !others.is_empty() {
            let id = target.unwrap_or_else(|| {
                let content = Content::Note {
                    color: self.note_color,
                };
                self.add_card(at, NOTE_SIZE, String::new(), content)
            });
            let targets = others.iter().map(|p| p.display().to_string());
            self.add_targets(ctx, id, targets.collect());
            self.status = "Linked from the note. Click the name to open it.".into();
        }
    }

    fn delete_selected(&mut self) {
        if let Some(link) = self.selected_link.take() {
            self.board.links.retain(|l| l.ends() != link);
        }
        // A collapsed card stands for its whole branch.
        let doomed = self.with_collapsed_branches(self.selection.clone());
        self.board.remove_cards(&doomed);
        let mut index = 0;
        self.board.ink.retain(|_| {
            index += 1;
            !self.ink_selection.contains(&(index - 1))
        });
        self.clear_selection();
        self.editing = None;
    }

    fn with_collapsed_branches(&self, mut ids: HashSet<CardId>) -> HashSet<CardId> {
        let collapsed = self
            .board
            .cards
            .iter()
            .filter(|c| c.collapsed && ids.contains(&c.id));
        let inside: Vec<CardId> = collapsed
            .flat_map(|c| self.board.descendants(c.id))
            .collect();
        ids.extend(inside);
        ids
    }

    /// The board with its frame, lamp and duck.
    pub fn extent(&self) -> Rect {
        let mut bounds = self.board.area.expand(surface::FRAME);
        if !surface::tray_items(self.board.area, self.board.material).is_empty() {
            bounds.max.y += surface::TRAY;
        }
        if let Some(lamp) = self.board.lamp.filter(|l| !l.hidden) {
            let (back, reach) = self.lamp_head(lamp);
            let head = Rect::from_two_pos(lamp.pos, back).expand(reach);
            bounds = bounds.union(head);
        }
        if let Some(duck) = self.duck() {
            let size = Vec2::splat(surface::DUCK * 2.0);
            bounds = bounds.union(Rect::from_center_size(duck, size));
        }
        bounds
    }

    fn fit(&mut self) {
        let bounds = self.extent();
        let scale = self.canvas.shrink(14.0).size() / bounds.size();
        self.view.zoom = scale.min_elem().clamp(*ZOOM_RANGE.start(), 1.5);
        self.view.pan = self.canvas.center().to_vec2() - bounds.center().to_vec2() * self.view.zoom;
    }
}

// User interface.
impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.poll_dialog(&ctx);
        self.poll_export();
        self.today = planning::today();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Leave::Quit);
        }
        if self.confirm.is_none() && self.viewer.is_none() && self.show_keys.is_none() {
            self.shortcuts(&ctx);
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            // The top row only just fits a small window.
            ui.spacing_mut().button_padding.x = 6.0;
            ui.horizontal_wrapped(|ui| self.toolbar(ui));
            ui.separator();
            // A row of its own, always there, so selecting things never moves the board.
            ui.horizontal_wrapped(|ui| self.tool_row(ui));
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{:.0}%", self.view.zoom * 100.0));
                let hint = "Find a word on the board and fly to it (Ctrl+F)";
                if ui.button(icons::label(ui, icons::MAGNIFYING_GLASS, "Find")).on_hover_text(hint).clicked() {
                    self.open_search();
                }
                let hint = self.hint("Show the whole board", Action::Fit);
                if ui.button(icons::label(ui, icons::CORNERS_OUT, "Fit")).on_hover_text(hint).clicked() {
                    self.fit_requested = true;
                }
                self.keys_button(ui);
                ui.separator();
                let words = match self.status.as_str() {
                    "" => match self.tool {
                        Tool::Select => "Scroll to move, Ctrl+scroll to zoom. Drag from a pin to tie a string, or drag the frame to resize the board.",
                        Tool::Area => "Drag a box around notes and drawings, then drag any of them to move them all. Ctrl adds to the selection.",
                        Tool::Pen => "Drag to draw. Middle-drag or scroll to move. Esc when done.",
                        Tool::Text => "Click where the text should go.",
                        Tool::Stamp => "Click to stamp, as often as you like. Esc when done.",
                        Tool::Dropper => "Click anything to pick up its colour, for the pen or for what is selected. Esc to cancel.",
                        Tool::Eraser => "Drag over drawings to rub them out. Cards and strings are safe. Esc when done.",
                    },
                    status => status,
                };
                let words = words.to_owned();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.update_menu(ui);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(words).truncate());
                    });
                });
            });
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas(ui));
        self.search_bar(&ctx);
        self.write_panel(&ctx);
        self.view_image(&ctx);
        self.keys_dialog(&ctx);
        self.confirm_dialog(&ctx);

        self.drop_empty_text();
        if self.editing.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            self.board.grow();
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
        let at = ctx
            .input(|i| i.pointer.latest_pos())
            .filter(|p| self.canvas.contains(*p));
        let at = at.map_or(self.center(), |p| self.view.to_world(p));
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::PasteImage(img) = event {
                let target = self.attach_target();
                let result = photo::encode_png(&img).and_then(|data| match target {
                    Some(id) => self.attach(ctx, id, data),
                    None => self.add_image(data, at),
                });
                if let Err(e) = result {
                    self.status = format!("Couldn't paste the image: {e}");
                }
            }
        }
        if pressed(CTRL, Key::F) {
            self.open_search();
        }
        if pressed(Modifiers::NONE, Key::F1) {
            self.show_keys = Some(keys::Window::default());
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        let dropped: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_owned()).collect();
        self.receive_files(ctx, &dropped, at);

        if self.editing.is_some() || ctx.text_edit_focused() {
            return; // Everything below belongs to the text editor while typing.
        }
        if pressed(CTRL_SHIFT, Key::Z) || pressed(CTRL, Key::Y) {
            self.step_history(false);
        } else if pressed(CTRL, Key::Z) {
            self.step_history(true);
        } else if pressed(CTRL, Key::D) {
            self.duplicate();
        } else if pressed(CTRL, Key::A) {
            let hidden = self.board.hidden();
            let ids = self.board.cards.iter().map(|c| c.id);
            self.selection = ids.filter(|id| !hidden.contains(id)).collect();
            self.ink_selection = (0..self.board.ink.len()).collect();
        } else if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace)
        {
            self.delete_selected();
        } else if self.search.is_some() && pressed(Modifiers::NONE, Key::Escape) {
            self.search = None;
        } else if self.write.is_some() && pressed(Modifiers::NONE, Key::Escape) {
            self.write = None;
        } else if pressed(Modifiers::NONE, Key::Escape) {
            self.clear_selection();
            self.selected_link = None;
            self.asking = false;
            self.drag = Drag::None;
            self.tool = Tool::Select;
        } else if let Some(action) = self.keys.pressed(ctx) {
            self.act(ctx, action);
        }

        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Copy = event {
                self.copy(ctx);
            } else if let egui::Event::Cut = event {
                self.cut(ctx);
            } else if let egui::Event::Paste(text) = event {
                if self.paste_cards(&text, at) {
                    continue;
                }
                match photo::paths_in_text(&text) {
                    Some(paths) => self.receive_files(ctx, &paths, at),
                    None => {
                        let content = Content::Note {
                            color: self.note_color,
                        };
                        let id = self.add_card(at, NOTE_SIZE, text.trim().into(), content);
                        self.fit_text(ctx, id);
                    }
                }
            }
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Select => self.tool = Tool::Select,
            Action::SelectArea => self.tool = Tool::Area,
            Action::Pen => self.tool = Tool::Pen,
            Action::Text => self.tool = Tool::Text,
            Action::Eraser => self.tool = Tool::Eraser,
            Action::Stamp => self.tool = Tool::Stamp,
            Action::Dropper => self.take_dropper(),
            Action::Lamp => self.toggle_lamp(),
            Action::Duck => self.toggle_duck(),
            Action::Write => self.toggle_write(),
            Action::Fit => self.fit_requested = true,
            Action::Status => self.cycle_status(),
            Action::Note => {
                self.add_note(self.center());
            }
            Action::Area => self.add_area(),
            Action::Checklist => {
                if let Some(id) = self.attach_target() {
                    self.make_checklist(ctx, id);
                }
            }
            Action::Branch => {
                if let Some(id) = self.single_selection() {
                    self.add_branch(id);
                }
            }
        }
        self.swallow_typing(ctx);
    }

    /// Stops the "n" of the N shortcut from ending up in the new note.
    fn swallow_typing(&self, ctx: &egui::Context) {
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
    }

    fn clear_selection(&mut self) {
        self.selection.clear();
        self.ink_selection.clear();
    }

    fn select_only(&mut self, id: CardId) {
        self.clear_selection();
        self.selection.insert(id);
    }

    /// The area around everything selected, if that is more than one thing.
    fn selection_bounds(&self) -> Option<Rect> {
        let cards = self
            .board
            .cards
            .iter()
            .filter(|c| self.selection.contains(&c.id));
        let ink = self
            .ink_selection
            .iter()
            .filter_map(|i| self.board.ink.get(*i));
        let several = self.selection.len() + self.ink_selection.len() > 1;
        let bounds = cards.map(Card::rect).chain(ink.map(|i| i.bounds));
        bounds.reduce(|a, b| a.union(b)).filter(|_| several)
    }

    fn single_selection(&self) -> Option<CardId> {
        (self.selection.len() == 1).then(|| self.selection.iter().next().copied())?
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if icons::button(ui, true, icons::FILE_PLUS, "New board (Ctrl+N)").clicked() {
            self.try_leave(&ctx, Leave::New);
        }
        if icons::button(ui, true, icons::FOLDER_OPEN, "Open (Ctrl+O)").clicked() {
            self.try_leave(&ctx, Leave::Open);
        }
        if icons::button(ui, true, icons::FLOPPY_DISK, "Save (Ctrl+S)").clicked() {
            self.save(&ctx);
        }
        if icons::button(ui, true, icons::FLOPPY_DISK_BACK, "Save as (Ctrl+Shift+S)").clicked() {
            self.save_as(&ctx);
        }
        let label = icons::label(ui, icons::EXPORT, "");
        let export = menu(ui, Button::new(label), |ui| {
            if ui
                .button(icons::label(ui, icons::IMAGE, "Picture (PNG)"))
                .clicked()
            {
                self.pick_picture(&ctx, "Picture", "png");
                ui.close();
            }
            if ui
                .button(icons::label(ui, icons::FILE_PDF, "PDF"))
                .clicked()
            {
                self.pick_picture(&ctx, "PDF", "pdf");
                ui.close();
            }
            let hint = "Markdown and image files that Claude can read";
            if ui
                .button(icons::label(ui, icons::FILE_TEXT, "Text and images"))
                .on_hover_text(hint)
                .clicked()
            {
                self.export(&ctx);
                ui.close();
            }
        });
        icons::named(export, "Export as a picture, PDF or text");
        let mut open = self.write.is_some();
        let hint = self.hint("Make a status report, a document or a question for an AI from the board, or from what is selected", Action::Write);
        let button = ui
            .toggle_value(
                &mut open,
                icons::keyed(
                    ui,
                    icons::NOTE_PENCIL,
                    "Write",
                    &self.keys.name(Action::Write),
                ),
            )
            .on_hover_text(hint);
        if button.clicked() {
            self.toggle_write();
        }
        ui.separator();
        let button = ui
            .button(icons::keyed(
                ui,
                icons::PLUS,
                "Add note",
                &self.keys.name(Action::Note),
            ))
            .on_hover_text(self.hint("Or double-click the board", Action::Note));
        if button.clicked() {
            self.add_note(self.center());
        }
        self.note_color_menu(ui);
        self.thread_color_menu(ui);
        let hint = "Add images. Or drop files, or paste with Ctrl+V";
        if icons::button(ui, true, icons::IMAGE, hint).clicked() {
            self.pick_images(&ctx);
        }
        let hint = self.hint("Add a named part of the board that carries what is on it. Goes around the selection, if there is one", Action::Area);
        let button = ui
            .button(icons::keyed(
                ui,
                icons::BOUNDING_BOX,
                "Area",
                &self.keys.name(Action::Area),
            ))
            .on_hover_text(hint);
        if button.clicked() {
            self.add_area();
        }
        self.stamp_menu(ui);
        self.board_menu(ui);
        let hint = "Expand the board on all sides. Or drag any side of the frame";
        if icons::button(ui, true, icons::ARROWS_OUT, hint).clicked() {
            self.board.area = self.board.area.expand2(vec2(400.0, 250.0));
            self.fit_requested = true;
        }
        let mut lit = self.board.lamp.is_some();
        let hint = self.hint(
            "Lamp: light the board with a lamp you can drag around",
            Action::Lamp,
        );
        let button = ui.toggle_value(
            &mut lit,
            icons::keyed(ui, icons::LAMP, "", &self.keys.name(Action::Lamp)),
        );
        if icons::named(button, &hint).clicked() {
            self.toggle_lamp();
        }
        self.lamp_menu(ui);
        let mut out = self.board.duck.is_some();
        let hint = self.hint("Duck: a rubber duck to talk your problems through with. Click it for a question, hold to squeeze it, drag to move it, right-drag to turn it", Action::Duck);
        let button = ui.toggle_value(
            &mut out,
            icons::keyed(ui, icons::BIRD, "", &self.keys.name(Action::Duck)),
        );
        if icons::named(button, &hint).clicked() {
            self.toggle_duck();
        }
        let mut sound = !self.sounds.muted;
        let icon = match sound {
            true => icons::SPEAKER_HIGH,
            false => icons::SPEAKER_SLASH,
        };
        let hint = "Sound: squeaks, pins and pen scratches";
        icons::named(
            ui.toggle_value(&mut sound, icons::label(ui, icon, "")),
            hint,
        );
        self.sounds.muted = !sound;
        ui.separator();
        let can_undo = !self.undo.is_empty() || self.board != self.committed;
        if icons::button(ui, can_undo, icons::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)").clicked() {
            self.step_history(true);
        }
        let can_redo = !self.redo.is_empty();
        if icons::button(ui, can_redo, icons::ARROW_U_UP_RIGHT, "Redo (Ctrl+Shift+Z)").clicked() {
            self.step_history(false);
        }
    }

    /// The tools, and what can be done with whatever is selected.
    fn tool_row(&mut self, ui: &mut Ui) {
        for (tool, key, icon, name, hint) in [
            (
                Tool::Select,
                Action::Select,
                icons::CURSOR,
                "Select",
                "Move and connect things",
            ),
            (
                Tool::Area,
                Action::SelectArea,
                icons::SELECTION,
                "Select area",
                "Drag a box around notes and drawings, then move them together",
            ),
            (
                Tool::Pen,
                Action::Pen,
                icons::PENCIL_SIMPLE,
                "Pen",
                "Draw on the board",
            ),
            (
                Tool::Text,
                Action::Text,
                icons::TEXT_T,
                "Text",
                "Write straight on the board",
            ),
            (
                Tool::Eraser,
                Action::Eraser,
                icons::ERASER,
                "Eraser",
                "Rub out drawings",
            ),
        ] {
            let label = icons::keyed(ui, icon, name, &self.keys.name(key));
            let button = ui.selectable_value(&mut self.tool, tool, label);
            button.on_hover_text(self.hint(hint, key));
        }
        let hint = self.hint("Pick up a colour from anything on the board, even a photo. It goes to what is selected, or else to the pen", Action::Dropper);
        let label = icons::keyed(
            ui,
            icons::EYEDROPPER,
            "Pick colour",
            &self.keys.name(Action::Dropper),
        );
        let picking = self.tool == Tool::Dropper;
        let button = ui.selectable_label(picking, label).on_hover_text(hint);
        if button.clicked() {
            self.take_dropper();
        }
        self.tool_options(ui);
        if !matches!(self.tool, Tool::Select | Tool::Area | Tool::Dropper) {
            return; // Drawing and writing leave the selection alone.
        }
        let anything = !self.selection.is_empty() || !self.ink_selection.is_empty();
        if anything || self.selected_link.is_some() {
            ui.separator();
        }
        self.note_tools(ui);
        self.string_tools(ui);
        self.area_tools(ui);
        if let Some(id) = self.single_selection() {
            let button = ui
                .button(icons::keyed(
                    ui,
                    icons::TREE_STRUCTURE,
                    "Branch",
                    &self.keys.name(Action::Branch),
                ))
                .on_hover_text(self.hint("Add a note tied to this one", Action::Branch));
            if button.clicked() {
                self.add_branch(id);
            }
            let has_children = self.board.has_children(id);
            if let Some(card) = self.board.card_mut(id)
                && (has_children || card.collapsed)
            {
                let (icon, name) = match card.collapsed {
                    true => (icons::CARET_DOWN, "Unfold the branch"),
                    false => (icons::CARET_UP, "Fold the branch"),
                };
                if icons::button(ui, true, icon, name).clicked() {
                    card.collapsed = !card.collapsed;
                }
            }
        }
        if anything && icons::button(ui, true, icons::COPY, "Duplicate (Ctrl+D)").clicked() {
            self.duplicate();
        }
        if (anything || self.selected_link.is_some())
            && icons::button(ui, true, icons::TRASH, "Delete (Del)").clicked()
        {
            self.delete_selected();
        }
    }

    /// Colour, direction and shadows of the lamp, while it is on.
    fn lamp_menu(&mut self, ui: &mut Ui) {
        let area = self.board.area;
        let Some(lamp) = &mut self.board.lamp else {
            return;
        };
        let label = icons::colored(ui, icons::SUN, "Light", readable_on(lamp.color));
        let mut placed = false;
        menu(ui, Button::new(label).fill(lamp.color), |ui| {
            if color_wheel::show(ui, &mut lamp.color, &LIGHT_COLORS) {
                self.lamp_color = lamp.color;
            }
            ui.separator();
            let mut shown = !lamp.hidden;
            let hint = "Without it only the light stays, and nothing is covered";
            if ui
                .checkbox(&mut shown, "Show the lamp")
                .on_hover_text(hint)
                .changed()
            {
                lamp.hidden = !shown;
                self.lamp_hidden = !shown;
            }
            ui.add_enabled_ui(shown, |ui| {
                ui.horizontal(|ui| {
                    for (above, name) in [(false, "Desk lamp"), (true, "Seen from above")] {
                        if ui.selectable_value(&mut lamp.above, above, name).clicked() {
                            self.lamp_above = above;
                        }
                    }
                })
            });
            ui.label("Shine from");
            let rows = [
                ["Top left", "Top", "Top right"],
                ["Left", "Middle", "Right"],
                ["Bottom left", "Bottom", "Bottom right"],
            ];
            // Just outside the frame, so the light rakes across the whole board.
            let around = area.expand(45.0);
            egui::Grid::new("directions")
                .spacing(Vec2::splat(4.0))
                .show(ui, |ui| {
                    for (y, row) in rows.into_iter().enumerate() {
                        for (x, name) in row.into_iter().enumerate() {
                            let part = vec2(x as f32, y as f32) / 2.0;
                            let pos = around.min + part * around.size();
                            let button = Button::new(egui::RichText::new(name).size(11.0))
                                .selected(lamp.pos.distance(pos) < 1.0)
                                .min_size(vec2(64.0, 26.0));
                            if ui.add(button).clicked() {
                                lamp.pos = pos;
                                placed = true;
                            }
                        }
                        ui.end_row();
                    }
                });
            ui.label("Shadow length");
            ui.add(egui::Slider::new(&mut lamp.shadows, 0.3..=4.0).show_value(false));
        });
        self.fit_requested |= placed;
    }

    /// Colour of the selected notes, and of new ones.
    fn note_color_menu(&mut self, ui: &mut Ui) {
        let is_selected = |c: &Card| self.selection.contains(&c.id);
        let selected = self.board.cards.iter().filter(|c| is_selected(c));
        let selected = selected.filter_map(|c| match c.content {
            Content::Note { color } => Some(color),
            _ => None,
        });
        let mut picked = selected.last().unwrap_or(self.note_color);
        let mut notes = self
            .board
            .cards
            .iter()
            .filter(|c| is_selected(c) && notes::is_note(c));
        let mut clear = notes.next_back().map_or(self.note_clear, |c| c.clear);
        let before = (picked, clear);
        let label = icons::colored(ui, icons::NOTE, "Notes", readable_on(picked));
        menu(ui, Button::new(label).fill(picked), |ui| {
            let hint = "No paper, only the text on the board";
            ui.checkbox(&mut clear, "Transparent").on_hover_text(hint);
            ui.add_space(4.0);
            color_wheel::show(ui, &mut picked, &NOTE_COLORS);
        });
        if (picked, clear) == before {
            return;
        }
        (self.note_color, self.note_clear) = (picked, clear);
        for card in &mut self.board.cards {
            if self.selection.contains(&card.id)
                && let Content::Note { color } = &mut card.content
            {
                // Only what was changed, so notes that differ stay different.
                if picked != before.0 {
                    *color = picked;
                }
                if clear != before.1 {
                    card.clear = clear;
                }
            }
        }
    }

    /// Shows an image as large as the window allows.
    fn view_image(&mut self, ctx: &egui::Context) {
        let Some((id, index)) = self.viewer else {
            return;
        };
        let Some(card) = self.board.card(id) else {
            self.viewer = None;
            return;
        };
        let data = match (&card.content, index) {
            (Content::Image(data), None) => Some(data.clone()),
            (_, Some(i)) => card.attachments.get(i).cloned(),
            _ => None,
        };
        let Some(data) = data else {
            self.viewer = None;
            return;
        };
        let count = card.attachments.len();
        let room = ctx.content_rect().size() - vec2(80.0, 130.0);
        let texture = self.textures.get(ctx, &data);
        let (mut step, mut remove, mut move_out, mut close) = (0, false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("viewer")).show(ctx, |ui| {
            match texture {
                Some(texture) => {
                    let size = texture.resolution_vec2();
                    // Small pictures are enlarged a little, but not into a blur.
                    let scale = (room / size).min_elem().min(3.0);
                    let image = egui::Image::new((texture.id(), size * scale));
                    ui.horizontal(|ui| {
                        // Centre pictures narrower than the row of buttons.
                        ui.add_space(((410.0 - size.x * scale) / 2.0).max(0.0));
                        close = ui.add(image.sense(Sense::click())).clicked();
                    });
                }
                None => {
                    ui.label("This image can't be read.");
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(i) = index {
                    if count > 1 {
                        if ui.button("Previous").clicked() {
                            step = count - 1;
                        }
                        ui.label(format!("{} of {count}", i + 1));
                        if ui.button("Next").clicked() {
                            step = 1;
                        }
                        ui.separator();
                    }
                    let hint = "Turn it into a photo card of its own";
                    move_out = ui.button("Move to board").on_hover_text(hint).clicked();
                    remove = ui.button("Remove").clicked();
                }
                close |= ui.button("Close").clicked();
            });
        });
        if let Some(i) = index
            && count > 1
        {
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                step = 1;
            } else if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                step = count - 1;
            }
            self.viewer = Some((id, Some((i + step) % count)));
        }
        if let Some(i) = index
            && (remove || move_out)
            && let Some(card) = self.board.card_mut(id)
        {
            card.attachments.remove(i);
            let beside = card.rect().right_center() + vec2(PHOTO_WIDTH / 2.0 + 40.0, 0.0);
            if move_out && let Err(e) = self.add_image(data.to_vec(), beside) {
                self.status = format!("Couldn't move the image: {e}");
            }
            close = true;
        }
        if close || modal.should_close() {
            self.viewer = None;
        }
    }

    fn board_menu(&mut self, ui: &mut Ui) {
        let label = icons::label(ui, icons::CHALKBOARD, "Board");
        menu(ui, Button::new(label), |ui| {
            for (name, color, material) in BOARDS {
                let current = (self.board.color, self.board.material) == (color, material);
                if ui.selectable_label(current, name).clicked() {
                    (self.board.color, self.board.material) = (color, material);
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                for material in Material::ALL {
                    ui.selectable_value(
                        &mut self.board.material,
                        material,
                        format!("{material:?}"),
                    );
                }
            });
            color_wheel::show(
                ui,
                &mut self.board.color,
                &BOARDS.map(|(_, color, _)| color),
            );
        });
    }

    /// Colour and size of the current tool, or of the selected text boxes.
    fn tool_options(&mut self, ui: &mut Ui) {
        let mut color = self.pen_color();
        let mut size = self.text_size;
        let selected = |c: &&Card| self.selection.contains(&c.id);
        let text = self
            .board
            .cards
            .iter()
            .filter(selected)
            .find_map(|c| match c.content {
                Content::Text { color, size } => Some((color, size)),
                _ => None,
            });
        let arranging = matches!(self.tool, Tool::Select | Tool::Area);
        let restyle_text = arranging && text.is_some();
        let ink = self
            .ink_selection
            .first()
            .and_then(|i| self.board.ink.get(*i));
        // Selected drawings take on the colour too, but have no text size.
        let text = text.or(ink.map(|i| (i.color, self.text_size)));
        let restyle = arranging && text.is_some();
        if let Some(style) = text.filter(|_| restyle) {
            (color, size) = style;
        }
        let before = (color, size);

        if restyle || matches!(self.tool, Tool::Pen | Tool::Text) {
            color_wheel::button(ui, (icons::PALETTE, "Colour"), &mut color, &PEN_COLORS);
        }
        match self.tool {
            Tool::Pen => {
                ui.add(egui::Slider::new(&mut self.pen_width, 1.0..=40.0).text("Width"));
            }
            Tool::Eraser => {
                ui.add(egui::Slider::new(&mut self.eraser_width, 6.0..=150.0).text("Size"));
            }
            Tool::Text => {
                ui.add(egui::Slider::new(&mut size, 10.0..=120.0).text("Size"));
            }
            Tool::Select | Tool::Area if restyle_text => {
                ui.add(egui::Slider::new(&mut size, 10.0..=120.0).text("Size"));
            }
            Tool::Stamp => self.stamp_options(ui),
            Tool::Select | Tool::Area | Tool::Dropper => {}
        }

        if (color, size) == before {
            return;
        }
        if color != before.0 {
            self.pen_color = Some(color);
        }
        self.text_size = size;
        if restyle {
            if color != before.0 {
                for i in &self.ink_selection {
                    if let Some(ink) = self.board.ink.get_mut(*i) {
                        *ink = ink.recolored(color);
                    }
                }
            }
            let mut changed = vec![];
            for card in self
                .board
                .cards
                .iter_mut()
                .filter(|c| self.selection.contains(&c.id))
            {
                if let Content::Text { color: c, size: s } = &mut card.content {
                    if color != before.0 {
                        *c = color;
                    }
                    if size != before.1 {
                        *s = size;
                    }
                    changed.push(card.id);
                }
            }
            for id in changed {
                self.fit_text(ui.ctx(), id);
            }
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
        (4.2 * self.view.zoom).clamp(2.5, 10.0)
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let resized = self.canvas != rect;
        self.canvas = rect;
        let untouched = self.fitted == Some(self.view);
        if std::mem::take(&mut self.fit_requested) || (resized && untouched) {
            self.fit();
            self.fitted = Some(self.view);
        }
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));

        if response.contains_pointer() {
            let (scroll, zoom, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta(),
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            self.view.pan += scroll;
            if zoom != 1.0
                && let Some(pointer) = pointer
            {
                self.view.zoom_at(pointer, zoom);
            }
        }

        self.fly(ui);
        let hidden = self.board.hidden();
        self.selection.retain(|id| !hidden.contains(id));
        self.pointer(ui, &response, &hidden);
        // Recomputed because the pointer may just have changed the board.
        let hidden = self.board.hidden();
        self.simulate(ui, &hidden);
        self.render_duck(ui.ctx());
        let pointer = ui.input(|i| i.pointer.latest_pos());
        self.paint(ui.painter(), pointer, &hidden);
        self.editor(ui, &hidden);
    }

    fn card_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<&Card> {
        let world = self.view.to_world(p);
        let mut cards = self.board.cards.iter().rev();
        cards.find(|c| !hidden.contains(&c.id) && areas::touches(c, world))
    }

    fn pin_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<CardId> {
        let reach = self.pin_radius() + 4.0;
        let mut cards = self.board.cards.iter().rev();
        cards
            .find(|c| {
                !hidden.contains(&c.id)
                    && self.shows_pin(c)
                    && self.view.to_screen(c.pin()).distance(p) <= reach
            })
            .map(|c| c.id)
    }

    /// The drawing under the pointer.
    fn ink_at(&self, p: Pos2) -> Option<usize> {
        let world = self.view.to_world(p);
        let reach = 5.0 / self.view.zoom;
        let near =
            |ink: &Ink| ink.bounds.distance_to_pos(world) <= reach && ink.distance(world) <= reach;
        self.board.ink.iter().rposition(near)
    }

    /// The image under the pointer that a click would enlarge.
    fn image_at(&self, p: Pos2, hidden: &HashSet<CardId>) -> Option<(CardId, Option<usize>)> {
        let card = self.card_at(p, hidden)?;
        let world = self.view.to_world(p);
        let index = thumbs(card).iter().position(|r| r.contains(world))?;
        Some((card.id, Some(index)))
    }

    /// Plain text, areas and stamps look plain until one is selected or tied to something.
    fn shows_pin(&self, card: &Card) -> bool {
        matches!(card.content, Content::Note { .. } | Content::Image(_))
            || self.selection.contains(&card.id)
            || self
                .board
                .links
                .iter()
                .any(|l| l.from == card.id || l.to == card.id)
    }

    /// Which sides of the frame are under the pointer, if any.
    fn frame_at(&self, p: Pos2) -> Option<Vec2> {
        let inner = self.view.rect(self.board.area);
        let width = (surface::FRAME * self.view.zoom).max(8.0);
        if !inner.expand(width).contains(p) || inner.contains(p) {
            return None;
        }
        let side = |v: f32, min: f32, max: f32| {
            if v < min {
                -1.0
            } else if v > max {
                1.0
            } else {
                0.0
            }
        };
        Some(vec2(
            side(p.x, inner.min.x, inner.max.x),
            side(p.y, inner.min.y, inner.max.y),
        ))
    }

    /// The back end of the lamp's head, and how far it reaches around the line from
    /// there to the bulb.
    fn lamp_head(&self, lamp: Lamp) -> (Pos2, f32) {
        match lamp.above {
            true => (lamp.pos, surface::LAMP_ABOVE),
            false => {
                let back = surface::lamp_back(self.board.area, lamp.pos, 1.0);
                (back, surface::LAMP)
            }
        }
    }

    /// The middle of the lamp, if the pointer is on its head.
    fn lamp_at(&self, p: Pos2) -> Option<Pos2> {
        let lamp = self.board.lamp.filter(|l| !l.hidden)?;
        let (back, reach) = self.lamp_head(lamp);
        let reach = (reach * self.view.zoom).max(12.0);
        let lamp = lamp.pos;
        let (from, to) = (self.view.to_screen(lamp), self.view.to_screen(back));
        (distance_to_segment(p, from, to) <= reach).then_some(lamp)
    }

    /// The middle of the duck.
    fn duck(&self) -> Option<Pos2> {
        let duck = self.board.duck?;
        Some(match duck.perched {
            true => surface::perch(self.board.area, duck.pos),
            false => duck.pos,
        })
    }

    /// The middle of the duck, if the pointer is on it.
    fn duck_at(&self, p: Pos2) -> Option<Pos2> {
        let duck = self.duck()?;
        let size = Vec2::splat((surface::DUCK * self.view.zoom).max(12.0) * 1.8);
        Rect::from_center_size(self.view.to_screen(duck), size)
            .contains(p)
            .then_some(duck)
    }

    fn toggle_duck(&mut self) {
        let area = self.board.area;
        let spot = area.max - Vec2::splat(surface::DUCK * 1.3);
        self.board.duck = match self.board.duck {
            Some(_) => None,
            None => Some(Duck {
                pos: surface::perch(area, spot),
                perched: true,
                pose: Pose::default(),
            }),
        };
        // Make room for it above the board, unless the view was moved by hand.
        self.fit_requested |= self.fitted == Some(self.view);
    }

    /// Squashes the duck while it is held, and lets it bounce back.
    fn squeeze_duck(&mut self, ui: &Ui, response: &egui::Response) {
        let (origin, time, dt) = ui.input(|i| {
            let origin = i
                .pointer
                .press_origin()
                .filter(|_| i.pointer.primary_down());
            (origin, i.time, i.stable_dt)
        });
        let pressed = matches!(self.drag, Drag::None)
            && matches!(self.tool, Tool::Select | Tool::Area)
            && response.is_pointer_button_down_on()
            && origin.is_some_and(|p| self.duck_at(p).is_some());
        let held = pressed || matches!(self.drag, Drag::Duck { .. });
        self.doze(ui, held || matches!(self.drag, Drag::Turn { .. }));
        if held && self.squeeze.amount < 0.3 && self.squeaked.is_none_or(|t| time - t > 0.3) {
            self.squeaked = Some(time);
            self.sounds.play(Sound::Squeak);
        }
        if self.squeaked.is_some_and(|t| time - t > SQUEAK_TIME) && !held {
            self.squeaked = None;
        }
        if held {
            self.duck_held = true;
        } else if std::mem::take(&mut self.duck_held) && self.squeeze.amount > 0.6 {
            self.sounds.play(Sound::Wheeze);
        }
        let moving = self.squeeze.update(held, dt);
        if moving || self.squeaked.is_some_and(|t| time - t <= SQUEAK_TIME) {
            ui.ctx().request_repaint();
        }
    }

    /// Lets the duck fall asleep when nobody touches it, and wakes it up when they do.
    fn doze(&mut self, ui: &Ui, touched: bool) {
        if self.board.duck.is_none() {
            (self.duck_touched, self.sleep) = (None, 0.0);
            return;
        }
        let (time, dt, focused) = ui.input(|i| (i.time, i.stable_dt.min(0.05), i.focused));
        if touched {
            self.duck_touched = Some(time);
        }
        let left = SLEEPY_AFTER - (time - *self.duck_touched.get_or_insert(time));
        self.sleep = match left > 0.0 {
            true => (self.sleep - dt * 5.0).max(0.0),
            false => (self.sleep + dt * 0.5).min(1.0),
        };
        let next = if self.sleep.fract() != 0.0 {
            Duration::ZERO
        } else if left > 0.0 {
            Duration::from_secs_f64(left)
        } else if focused {
            // Breathing is slow, so a few frames are plenty.
            Duration::from_millis(80)
        } else {
            return;
        };
        ui.ctx().request_repaint_after(next);
    }

    fn paint_snore(&self, painter: &egui::Painter) {
        let (Some(duck), true) = (self.duck(), self.sleep == 1.0) else {
            return;
        };
        let zoom = self.view.zoom;
        let time = painter.ctx().input(|i| i.time) / BREATH;
        for i in 0..3 {
            let t = (time + i as f64 / 3.0).fract() as f32;
            let sway = (t * 7.0 + i as f32).sin() * 0.05;
            let offset = vec2(0.42 + 0.45 * t + sway, -0.75 - 0.6 * t) * surface::DUCK;
            let font = FontId::proportional((14.0 + 20.0 * t) * zoom);
            let fade = (t * 5.0).min(1.0) * (1.0 - t);
            let p = self.view.to_screen(duck) + offset * zoom;
            let shade = Color32::from_black_alpha(150).gamma_multiply(fade);
            let color = Color32::from_rgb(190, 215, 255).gamma_multiply(fade);
            let below = p + Vec2::splat(1.5);
            painter.text(below, Align2::CENTER_CENTER, "z", font.clone(), shade);
            painter.text(p, Align2::CENTER_CENTER, "z", font, color);
        }
    }

    /// Draws the duck again if it was squeezed, or the light or zoom changed.
    fn render_duck(&mut self, ctx: &egui::Context) {
        let (Some(duck), Some(Duck { pose, .. })) = (self.duck(), self.board.duck) else {
            return;
        };
        // Finer than the screen, but coarser while it moves and is drawn every frame.
        let changing = self.squeeze.amount.fract() != 0.0 || self.sleep.fract() != 0.0;
        let resting = matches!(self.drag, Drag::None) && !changing;
        let detail = if resting { 1.4 } else { 0.75 };
        let points = 2.0 * duck::EXTENT * surface::DUCK * self.view.zoom;
        let pixels = (points * ctx.pixels_per_point() * detail / 16.0).ceil() as usize * 16;
        let picture = DuckPicture {
            size: pixels.clamp(32, if resting { 512 } else { 256 }),
            squeeze: self.squeeze.amount,
            // Eases in and out.
            sleep: self.sleep * self.sleep * (3.0 - 2.0 * self.sleep),
            pose,
            light: surface::light_on_duck(self.view.to_screen(duck), self.light()),
        };
        if self
            .duck_picture
            .as_ref()
            .is_some_and(|(p, _)| *p == picture)
        {
            return;
        }
        let image = duck::render(
            picture.size,
            picture.squeeze,
            picture.sleep,
            pose,
            picture.light,
        );
        let options = egui::TextureOptions::LINEAR;
        match &mut self.duck_picture {
            Some((last, texture)) => {
                texture.set(image, options);
                *last = picture;
            }
            None => self.duck_picture = Some((picture, ctx.load_texture("duck", image, options))),
        }
    }

    fn paint_duck(&self, painter: &egui::Painter, shadow: bool) {
        let (Some(duck), Some((_, picture))) = (self.duck(), &self.duck_picture) else {
            return;
        };
        let (center, zoom) = (self.view.to_screen(duck), self.view.zoom);
        let phase = painter.ctx().input(|i| i.time) / BREATH * std::f64::consts::TAU;
        let breath = 0.012 * (1.0 - phase.cos() as f32) * self.sleep;
        let picture = picture.id();
        if shadow {
            surface::paint_duck_shadow(painter, center, zoom, self.light(), breath, picture);
        } else {
            let lamp = self.board.lamp;
            let lamp = lamp.map(|l| (self.view.to_screen(l.pos), l.color));
            surface::paint_duck(painter, center, zoom, lamp, breath, picture);
        }
    }

    fn paint_squeak(&self, painter: &egui::Painter) {
        let squeaked = self.squeaked.filter(|_| !self.asking);
        let (Some(duck), Some(start)) = (self.duck(), squeaked) else {
            return;
        };
        let t = ((painter.ctx().input(|i| i.time) - start) / SQUEAK_TIME) as f32;
        if t >= 1.0 {
            return;
        }
        let zoom = self.view.zoom;
        let p = self.view.to_screen(duck)
            + vec2(-0.95 * surface::DUCK, -0.7 * surface::DUCK - 40.0 * t) * zoom;
        let font = FontId::proportional((36.0 * zoom).max(12.0));
        let fade = 1.0 - t * t;
        let shade = Color32::from_black_alpha(170).gamma_multiply(fade);
        let color = Color32::from_rgb(255, 226, 90).gamma_multiply(fade);
        let below = p + Vec2::splat(1.5);
        painter.text(below, Align2::CENTER_CENTER, "Squeak!", font.clone(), shade);
        painter.text(p, Align2::CENTER_CENTER, "Squeak!", font, color);
    }

    fn toggle_lamp(&mut self) {
        let area = self.board.area;
        self.board.lamp = match self.board.lamp {
            Some(_) => None,
            None => Some(Lamp {
                pos: pos2(area.min.x + area.width() * 0.42, area.min.y + 110.0),
                color: self.lamp_color,
                shadows: 1.0,
                above: self.lamp_above,
                hidden: self.lamp_hidden,
            }),
        };
    }

    fn light(&self) -> Light {
        Light {
            lamp: self.board.lamp.map(|l| self.view.to_screen(l.pos)),
            shadows: self.board.lamp.map_or(1.0, |l| l.shadows),
            longest: 46.0 * self.view.zoom,
        }
    }

    /// The marker, chalk or eraser under the pointer. `Some(None)` is the eraser.
    fn tray_item_at(&self, p: Pos2) -> Option<Option<Color32>> {
        let world = self.view.to_world(p);
        let items = surface::tray_items(self.board.area, self.board.material);
        items
            .iter()
            .find(|(r, _)| r.expand(5.0).contains(world))
            .map(|(_, color)| *color)
    }

    fn pick_up(&mut self, item: Option<Color32>) {
        self.tool = if item.is_some() {
            Tool::Pen
        } else {
            Tool::Eraser
        };
        self.pen_color = item.or(self.pen_color);
    }

    /// Pen and eraser. These follow every mouse event rather than one position per
    /// frame, so fast strokes stay smooth.
    fn draw(&mut self, ui: &Ui, response: &egui::Response) {
        self.ink_selection.clear(); // Drawings are about to be added or split.
        let radius = self.eraser_width / 2.0 / self.view.zoom;
        for event in ui.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    let at = self.view.to_world(pos);
                    if !pressed {
                        self.finish_drawing();
                    } else if !response.contains_pointer() {
                        // Pressed on something in front of the board.
                    } else if let Some(item) = self.tray_item_at(pos) {
                        self.pick_up(item);
                    } else {
                        self.drag = match self.tool {
                            Tool::Eraser => {
                                self.board.erase(at, at, radius);
                                Drag::Erase { last: at }
                            }
                            _ => Drag::Draw { points: vec![at] },
                        };
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    let at = self.view.to_world(pos);
                    match &mut self.drag {
                        Drag::Draw { points } => {
                            if points
                                .last()
                                .is_none_or(|p| p.distance(at) * self.view.zoom > 1.0)
                            {
                                points.push(at);
                                let time = ui.input(|i| i.time);
                                if time - self.scratched > 0.12 {
                                    self.scratched = time;
                                    self.sounds.play(Sound::Pen);
                                }
                            }
                        }
                        Drag::Erase { last } => {
                            let from = std::mem::replace(last, at);
                            self.board.erase(from, at, radius);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.finish_drawing();
        }
    }

    fn finish_drawing(&mut self) {
        if matches!(self.drag, Drag::Draw { .. } | Drag::Erase { .. })
            && let Drag::Draw { points } = std::mem::replace(&mut self.drag, Drag::None)
        {
            let width = self.pen_width / self.view.zoom;
            self.board
                .ink
                .push(Ink::new(points, self.pen_color(), width));
        }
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
        let corner = stamps::corners(card)[2];
        Rect::from_center_size(self.view.to_screen(corner), Vec2::splat(12.0))
    }

    fn pointer(&mut self, ui: &Ui, response: &egui::Response, hidden: &HashSet<CardId>) {
        let modifiers = ui.input(|i| i.modifiers);
        let pointer = response.interact_pointer_pos();
        let drawing = matches!(self.tool, Tool::Pen | Tool::Eraser);
        if drawing || matches!(self.drag, Drag::Draw { .. } | Drag::Erase { .. }) {
            self.draw(ui, response);
        }

        if response.drag_started()
            && !(drawing && response.drag_started_by(PointerButton::Primary))
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let primary = response.drag_started_by(PointerButton::Primary);
            let turn = response.drag_started_by(PointerButton::Secondary)
                && self.duck_at(origin).is_some();
            self.drag = match self.board.duck.filter(|_| turn) {
                Some(duck) => Drag::Turn {
                    start: origin,
                    pose: duck.pose,
                },
                None => self.begin_drag(origin, primary, modifiers, hidden),
            };
        }
        self.squeeze_duck(ui, response);
        self.update_question(ui);
        if response.dragged()
            && let Some(p) = pointer
        {
            let world = self.view.to_world(p);
            match &self.drag {
                Drag::Pan => self.view.pan += response.drag_delta(),
                Drag::Move { start, cards, ink } => {
                    for (i, original) in ink {
                        if let Some(ink) = self.board.ink.get_mut(*i) {
                            *ink = original.moved(world - *start);
                        }
                    }
                    for (id, pos) in cards {
                        if let Some(card) = self.board.card_mut(*id) {
                            card.pos = *pos + (world - *start);
                        }
                    }
                }
                Drag::Resize { id, start, size } => {
                    if let Some(card) = self.board.card_mut(*id) {
                        if let Content::Stamp { .. } = card.content {
                            // It may be turned, so it grows evenly around its middle.
                            let center = card.rect().center();
                            let from = start.distance(center).max(1.0);
                            let least = 20.0 / size.min_elem();
                            card.size = *size * (world.distance(center) / from).max(least);
                            card.pos = center - card.size / 2.0;
                        } else {
                            card.size = resized(&card.content, *size, world - *start);
                        }
                    }
                }
                Drag::Duck { offset } => {
                    if let Some(duck) = &mut self.board.duck {
                        // It hops onto the frame when it comes close.
                        let spot = world + *offset;
                        let edge = surface::perch(self.board.area, spot);
                        duck.perched = edge.distance(spot) < 40.0;
                        duck.pos = if duck.perched { edge } else { spot };
                    }
                }
                Drag::Turn { start, pose } => {
                    if let Some(duck) = &mut self.board.duck {
                        let by = (p - *start) * 0.012;
                        duck.pose = Pose {
                            turn: pose.turn + by.x,
                            tip: pose.tip + by.y,
                        };
                    }
                }
                Drag::Lamp { offset } => {
                    if let Some(lamp) = &mut self.board.lamp {
                        lamp.pos = world + *offset;
                    }
                }
                Drag::Frame { sides, start, area } => {
                    // The frame can't be pushed past what is on the board.
                    let keep = self.board.bounds().map(|b| b.expand(30.0));
                    let keep =
                        keep.unwrap_or(Rect::from_center_size(area.center(), vec2(300.0, 200.0)));
                    let moved = world - *start;
                    let mut new = *area;
                    if sides.x < 0.0 {
                        new.min.x = (area.min.x + moved.x).min(keep.min.x);
                    } else if sides.x > 0.0 {
                        new.max.x = (area.max.x + moved.x).max(keep.max.x);
                    }
                    if sides.y < 0.0 {
                        new.min.y = (area.min.y + moved.y).min(keep.min.y);
                    } else if sides.y > 0.0 {
                        new.max.y = (area.max.y + moved.y).max(keep.max.y);
                    }
                    self.board.area = new;
                }
                Drag::None
                | Drag::String { .. }
                | Drag::Select { .. }
                | Drag::Draw { .. }
                | Drag::Erase { .. } => {}
            }
        }
        if response.drag_stopped() {
            let drag = std::mem::replace(&mut self.drag, Drag::None);
            if let Some(p) = pointer {
                self.finish_drag(ui.ctx(), drag, p, hidden);
            }
        }

        if response.clicked() || response.drag_started() {
            self.asking = false;
        }
        if self.tool == Tool::Dropper {
            if response.clicked()
                && let Some(p) = pointer
                && let Some(color) = self.color_at(p, hidden)
            {
                self.drop_color(color);
            }
        } else if drawing {
            // Clicks were handled by the pen or eraser.
        } else if pointer.is_some_and(|p| self.lamp_at(p).or(self.duck_at(p)).is_some()) {
            // The lamp is only for dragging, and `squeeze_duck` does the squeezing.
            if response.clicked() && pointer.is_some_and(|p| self.lamp_at(p).is_none()) {
                self.ask(ui.input(|i| i.time));
            }
        } else if let Some(p) = pointer
            && let Some(item) = self.tray_item_at(p)
        {
            if response.clicked() {
                self.pick_up(item);
            }
        } else if self.tool == Tool::Text {
            if response.clicked()
                && let Some(p) = pointer
            {
                self.add_text(self.view.to_world(p));
            }
        } else if self.tool == Tool::Stamp {
            if response.clicked()
                && let Some(p) = pointer
            {
                self.press_stamp(ui.ctx(), self.view.to_world(p));
            }
        } else if response.clicked()
            && !modifiers.command
            && let Some(p) = pointer
            && self
                .pin_at(p, hidden)
                .or(self.ink_at(p).map(|_| 0))
                .is_none()
            && let Some((id, spot)) = self.spot_at(ui.ctx(), p, hidden)
        {
            // The second half of a double-click shouldn't open a page twice.
            if !response.double_clicked() || !matches!(spot, notes::Spot::Target(_)) {
                self.click_spot(ui.ctx(), id, spot);
            }
        } else if response.clicked()
            && let Some(p) = pointer
            && self.pin_at(p, hidden).is_none()
            && let Some(image) = self.image_at(p, hidden)
        {
            self.viewer = Some(image);
            self.select_only(image.0);
        } else if response.double_clicked()
            && let Some(p) = pointer
        {
            let on_photo = |c: &Card| {
                matches!(c.content, Content::Image(_))
                    && photo_rect(c).contains(self.view.to_world(p))
            };
            let sticker = |c: &Card| match c.content {
                Content::Stamp { symbol, .. } => symbol != Symbol::Words,
                _ => false,
            };
            let card = self.card_at(p, hidden);
            match card.map(|c| (c.id, on_photo(c), sticker(c))) {
                Some((id, true, _)) => self.viewer = Some((id, None)),
                Some((_, _, true)) => {}
                Some((id, ..)) => self.editing = Some((id, true)),
                None => {
                    self.add_note(self.view.to_world(p));
                }
            }
        } else if response.clicked()
            && let Some(p) = pointer
        {
            let card = self
                .pin_at(p, hidden)
                .or(self.card_at(p, hidden).map(|c| c.id));
            // Drawings lie on top of cards, but not over their pins.
            let ink = self.ink_at(p).filter(|_| self.pin_at(p, hidden).is_none());
            let card = card.filter(|_| ink.is_none());
            // Strings are drawn over cards, but a card is the likelier target there.
            self.selected_link = if card.is_none() && ink.is_none() {
                self.string_at(p, hidden)
            } else {
                None
            };
            if card.is_none() && ink.is_none() {
                self.physics
                    .push(self.view.to_world(p), 1.0 / self.view.zoom);
            }
            if !modifiers.command {
                self.clear_selection();
            }
            if let Some(i) = ink
                && !self.ink_selection.remove(&i)
            {
                self.ink_selection.insert(i);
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
            let icon = match &self.drag {
                Drag::Pan
                | Drag::Move { .. }
                | Drag::Lamp { .. }
                | Drag::Duck { .. }
                | Drag::Turn { .. } => CursorIcon::Grabbing,
                Drag::None
                    if matches!(self.tool, Tool::Select | Tool::Area)
                        && self.lamp_at(p).or(self.duck_at(p)).is_some() =>
                {
                    CursorIcon::Grab
                }
                Drag::Resize { .. } => CursorIcon::ResizeNwSe,
                Drag::String { .. } | Drag::Select { .. } => CursorIcon::Crosshair,
                Drag::Frame { sides, .. } => resize_cursor(*sides),
                Drag::Draw { .. } | Drag::Erase { .. } => CursorIcon::None,
                Drag::None if self.tool == Tool::Dropper => CursorIcon::Crosshair,
                Drag::None if self.tray_item_at(p).is_some() => CursorIcon::PointingHand,
                Drag::None if drawing || self.tool == Tool::Stamp => CursorIcon::None,
                Drag::None if self.tool == Tool::Text => CursorIcon::Text,
                Drag::None if self.ink_at(p).is_some() => CursorIcon::Move,
                Drag::None if self.tool == Tool::Area => {
                    let inside = |b: Rect| b.contains(self.view.to_world(p));
                    if self.selection_bounds().is_some_and(inside) {
                        CursorIcon::Move
                    } else {
                        CursorIcon::Crosshair
                    }
                }
                Drag::None if self.pin_at(p, hidden).is_some() => CursorIcon::Crosshair,
                Drag::None if on_handle => CursorIcon::ResizeNwSe,
                Drag::None if self.spot_at(ui.ctx(), p, hidden).is_some() => {
                    CursorIcon::PointingHand
                }
                Drag::None if self.image_at(p, hidden).is_some() => CursorIcon::ZoomIn,
                Drag::None if self.card_at(p, hidden).is_some() => CursorIcon::Default,
                Drag::None => self.frame_at(p).map_or(CursorIcon::Default, resize_cursor),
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
        if let Some(lamp) = self.lamp_at(origin) {
            return Drag::Lamp {
                offset: lamp - start,
            };
        }
        if let Some(duck) = self.duck_at(origin) {
            return Drag::Duck {
                offset: duck - start,
            };
        }
        if self.tool == Tool::Area {
            let on_selected = self
                .card_at(origin, hidden)
                .is_some_and(|c| self.selection.contains(&c.id))
                || self
                    .ink_at(origin)
                    .is_some_and(|i| self.ink_selection.contains(&i))
                || self.selection_bounds().is_some_and(|b| b.contains(start));
            if !on_selected || modifiers.command {
                return Drag::Select {
                    start,
                    add: modifiers.command,
                };
            }
            return self.begin_move(start, false);
        }
        if let Some(from) = self.pin_at(origin, hidden) {
            return Drag::String { from };
        }
        if let Some(card) = self.single_selection().and_then(|id| self.board.card(id))
            && self.resize_handle(card).contains(origin)
        {
            return Drag::Resize {
                id: card.id,
                start,
                size: card.size,
            };
        }
        if let Some(i) = self.ink_at(origin) {
            if !self.ink_selection.contains(&i) {
                self.clear_selection();
                self.ink_selection.insert(i);
            }
            return self.begin_move(start, modifiers.command);
        }
        let Some(id) = self.card_at(origin, hidden).map(|c| c.id) else {
            return match self.frame_at(origin) {
                Some(sides) => Drag::Frame {
                    sides,
                    start,
                    area: self.board.area,
                },
                None if modifiers.shift => Drag::Select {
                    start,
                    add: modifiers.command,
                },
                None => Drag::Pan,
            };
        };
        if !self.selection.contains(&id) {
            self.select_only(id);
            self.selected_link = None;
        }
        self.begin_move(start, modifiers.command)
    }

    /// Everything that goes along with the selection: cards, and drawings by position.
    fn carried(&self, branches: bool) -> (HashSet<CardId>, BTreeSet<usize>) {
        let mut cards = self.selection.clone();
        if branches {
            for id in &self.selection {
                cards.extend(self.board.descendants(*id));
            }
        }
        let mut ink = self.ink_selection.clone();
        self.add_contents(&mut cards, &mut ink);
        (self.with_collapsed_branches(cards), ink)
    }

    /// Picks up everything selected, and with `branches` also what hangs below it.
    fn begin_move(&mut self, start: Pos2, branches: bool) -> Drag {
        let (moving, ink) = self.carried(branches);
        self.board.raise(&moving);
        let cards = self.board.cards.iter().filter(|c| moving.contains(&c.id));
        Drag::Move {
            start,
            cards: cards.map(|c| (c.id, c.pos)).collect(),
            ink: ink
                .iter()
                .map(|i| (*i, self.board.ink[*i].clone()))
                .collect(),
        }
    }

    fn finish_drag(&mut self, ctx: &egui::Context, drag: Drag, p: Pos2, hidden: &HashSet<CardId>) {
        match drag {
            Drag::String { from } => {
                let target = self
                    .pin_at(p, hidden)
                    .or(self.card_at(p, hidden).map(|c| c.id));
                match target {
                    Some(to) => {
                        if self.tie(from, to) {
                            self.sounds.play(Sound::Pin);
                        }
                    }
                    None if self.canvas.contains(p) => {
                        if let Some(card) = self.board.card_mut(from) {
                            card.collapsed = false;
                        }
                        let below = vec2(0.0, NOTE_SIZE.y / 2.0);
                        let id = self.add_note(self.view.to_world(p) + below);
                        self.tie(from, id);
                    }
                    None => {}
                }
            }
            Drag::Select { start, add } => {
                if !add {
                    self.clear_selection();
                }
                let area = Rect::from_two_pos(start, self.view.to_world(p));
                let cards = self.board.cards.iter();
                let cards = cards.filter(|c| {
                    // An area only counts when the box goes all the way around it.
                    let inside = match c.is_area() {
                        true => area.contains_rect(c.rect()),
                        false => area.intersects(c.rect()),
                    };
                    inside && !hidden.contains(&c.id)
                });
                self.selection.extend(cards.map(|c| c.id));
                let ink = self.board.ink.iter().enumerate();
                let ink = ink.filter(|(_, ink)| ink.points.iter().any(|p| area.contains(*p)));
                self.ink_selection.extend(ink.map(|(i, _)| i));
            }
            Drag::Resize { id, .. } => self.fit_text(ctx, id),
            Drag::Move { cards, .. } if !cards.is_empty() => self.sounds.play(Sound::Pin),
            _ => {}
        }
    }

    /// Makes a note tall enough for its text, and a text box exactly as tall as its text.
    fn fit_text(&mut self, ctx: &egui::Context, id: CardId) {
        let Some(card) = self.board.card_mut(id) else {
            return;
        };
        if let Content::Stamp { .. } = card.content {
            return self.fit_stamp(ctx, id);
        }
        let padding = padding(card);
        let width = card.size.x - 2.0 * padding.x;
        let job = notes::text_job(card, 1.0, width, INK);
        let height = ctx.fonts_mut(|f| f.layout_job(job).size().y);
        // A little spare room, since wrapping can differ slightly between zoom levels.
        let height = height + 2.0 * padding.y + 4.0 + below_text(card);
        match card.content {
            Content::Note { .. } => card.size.y = card.size.y.max(height),
            Content::Text { .. } => card.size.y = height,
            _ => {}
        }
    }

    fn paint(&mut self, painter: &egui::Painter, pointer: Option<Pos2>, hidden: &HashSet<CardId>) {
        let zoom = self.view.zoom;
        let area = self.view.rect(self.board.area);
        let light = self.light();
        self.surface
            .paint_wall(painter, self.canvas, area, (self.view.pan, zoom), light);
        let ripple = |p: Pos2| self.physics.ripple_offset(self.view.to_world(p)) * zoom;
        let ripple: Option<&dyn Fn(Pos2) -> Vec2> = if self.physics.rippling() {
            Some(&ripple)
        } else {
            None
        };
        self.surface.paint_board(
            painter,
            (area, self.canvas),
            (self.view.pan, zoom),
            (self.board.color, self.board.material),
            ripple,
            light,
        );
        surface::paint_frame(painter, area, zoom, self.board.material, light);
        let grabbed = match self.drag {
            Drag::Frame { sides, .. } => Some(sides),
            Drag::None if self.tool == Tool::Select => pointer
                .filter(|p| self.canvas.contains(*p) && self.card_at(*p, hidden).is_none())
                .filter(|p| {
                    self.tray_item_at(*p).is_none()
                        && self.lamp_at(*p).or(self.duck_at(*p)).is_none()
                })
                .and_then(|p| self.frame_at(p)),
            _ => None,
        };
        if let Some(sides) = grabbed {
            surface::highlight_frame(painter, area, zoom, sides);
        }
        let to_screen = |r: Rect| self.view.rect(r);
        surface::paint_tray(
            painter,
            self.board.area,
            self.board.material,
            zoom,
            &to_screen,
            light,
        );
        let moving: HashSet<CardId> = match &self.drag {
            Drag::Move { cards, .. } => cards.iter().map(|(id, _)| *id).collect(),
            _ => HashSet::new(),
        };

        for card in self.board.cards.iter().filter(|c| !hidden.contains(&c.id)) {
            let rect = self.view.rect(card.rect());
            if !rect.expand(20.0).intersects(self.canvas) {
                continue;
            }
            let radius = 2.0 * zoom;
            let lifted = moving.contains(&card.id);
            let editing = self.editing.is_some_and(|(id, _)| id == card.id);
            let text_area = self.view.rect(text_rect(card));
            match &card.content {
                Content::Note { color } => {
                    self.paint_late(painter, card);
                    if card.clear {
                        surface::paint_clear_note(painter, rect, *color, zoom);
                    } else {
                        surface::paint_note(painter, rect, *color, zoom, lifted, light);
                    }
                }
                Content::Text { .. } => {}
                Content::Area { color } => self.paint_area(painter, card, *color),
                Content::Stamp { .. } => self.paint_stamp(painter, card, editing),
                Content::Image(data) => {
                    surface::paint_photo_card(painter, rect, zoom, lifted, light);
                    let area = self.view.rect(photo_rect(card));
                    let texture = self.textures.get(painter.ctx(), data);
                    match texture {
                        Some(texture) => {
                            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                            painter.image(texture.id(), area, uv, Color32::WHITE);
                            let edge =
                                Stroke::new(zoom.clamp(0.5, 2.0), Color32::from_black_alpha(90));
                            painter.rect_stroke(area, 0.0, edge, StrokeKind::Inside);
                        }
                        None => {
                            let font = FontId::proportional(FONT_SIZE * zoom);
                            painter.text(
                                area.center(),
                                Align2::CENTER_CENTER,
                                "Unreadable image",
                                font,
                                INK,
                            );
                        }
                    }
                }
            }
            for (thumb, data) in thumbs(card).into_iter().zip(&card.attachments) {
                let area = self.view.rect(thumb);
                let backing = area.expand(2.0 * zoom);
                let shadow = backing.translate(vec2(1.0, 2.0) * zoom);
                painter.rect_filled(shadow, 2.0 * zoom, Color32::from_black_alpha(70));
                painter.rect_filled(backing, 1.5 * zoom, Color32::WHITE);
                if let Some(texture) = self.textures.get(painter.ctx(), data) {
                    // Crop to a square around the middle.
                    let size = texture.resolution_vec2();
                    let part = Vec2::splat(size.min_elem()) / size;
                    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
                    painter.image(texture.id(), area, uv, Color32::WHITE);
                }
            }
            // Text too small to read is slow to draw and only adds noise.
            let plain = !matches!(card.content, Content::Area { .. } | Content::Stamp { .. });
            if plain && !editing && font_size(card) * zoom > 3.0 {
                self.paint_text(painter, card, text_area);
            }
            self.paint_extras(painter, card);
            self.paint_waiting(painter, card);
            if card.collapsed {
                let count = self.board.descendants(card.id).len();
                let font = FontId::proportional((14.0 * zoom).max(9.0));
                let at = rect.center_bottom();
                let galley = painter.layout_no_wrap(format!("+{count}"), font, Color32::WHITE);
                let badge = Rect::from_center_size(at, galley.size() + vec2(12.0, 4.0));
                painter.rect_filled(badge, badge.height() / 2.0, FOLDED);
                painter.galley(badge.center() - galley.size() / 2.0, galley, Color32::WHITE);
            }
            if self.selection.contains(&card.id) {
                let stroke = Stroke::new(2.0, SELECTED);
                if let Content::Stamp { .. } = card.content {
                    let corners = stamps::corners(card).map(|p| self.view.to_screen(p));
                    painter.add(Shape::closed_line(corners.to_vec(), stroke));
                } else {
                    painter.rect_stroke(rect, radius, stroke, StrokeKind::Outside);
                }
                if self.selection.len() == 1 {
                    let handle = self.resize_handle(card);
                    painter.rect_filled(handle, 2.0, Color32::WHITE);
                    painter.rect_stroke(handle, 2.0, stroke, StrokeKind::Inside);
                }
            }
        }

        for (i, ink) in self.board.ink.iter().enumerate() {
            if self.view.rect(ink.bounds).intersects(self.canvas) {
                if self.ink_selection.contains(&i) {
                    let halo = SELECTED.gamma_multiply(0.45);
                    self.paint_ink(painter, &ink.points, halo, ink.width * zoom + 8.0);
                }
                self.paint_ink(painter, &ink.points, ink.color, ink.width * zoom);
            }
        }
        if let Drag::Draw { points } = &self.drag {
            self.paint_ink(painter, points, self.pen_color(), self.pen_width);
        }

        self.paint_strings(painter);
        for card in self.board.cards.iter().filter(|c| !hidden.contains(&c.id)) {
            if self.shows_pin(card) {
                let pin = self.view.to_screen(card.pin());
                surface::paint_pin(painter, pin, self.pin_radius(), light);
            }
        }
        self.paint_duck(painter, true);
        let lamp = self.board.lamp;
        if let Some(l) = lamp {
            let pos = self.view.to_screen(l.pos);
            surface::paint_lamplight(painter, self.canvas, pos, zoom, l.color, area);
        }
        self.paint_duck(painter, false);
        if let Some(l) = lamp.filter(|l| !l.hidden) {
            let pos = self.view.to_screen(l.pos);
            let paint = match l.above {
                true => surface::paint_lamp_above,
                false => surface::paint_lamp,
            };
            paint(painter, pos, area, zoom, l.color);
        }
        self.paint_found(painter, hidden);
        self.paint_squeak(painter);
        self.paint_question(painter);
        self.paint_snore(painter);

        if let Some(bounds) = self.selection_bounds() {
            let r = self.view.rect(bounds).expand(8.0);
            let corners = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ];
            painter.extend(Shape::dashed_line(
                &corners,
                Stroke::new(1.5, SELECTED),
                7.0,
                5.0,
            ));
        }
        if let Some(p) = pointer {
            match self.drag {
                _ if !self.canvas.contains(p) => {}
                Drag::None | Drag::Draw { .. } if self.tool == Tool::Pen => {
                    painter.circle_filled(p, self.pen_width / 2.0, self.pen_color());
                }
                Drag::None | Drag::Erase { .. } if self.tool == Tool::Eraser => {
                    let r = self.eraser_width / 2.0;
                    painter.circle_filled(p, r, Color32::from_white_alpha(50));
                    painter.circle_stroke(p, r, Stroke::new(3.0, Color32::from_black_alpha(90)));
                    painter.circle_stroke(p, r, Stroke::new(1.0, Color32::WHITE));
                }
                Drag::None if self.tool == Tool::Stamp => self.paint_loaded(painter, p),
                Drag::None if self.tool == Tool::Dropper => self.paint_dropper(painter, p, hidden),
                Drag::String { from } => {
                    self.paint_loose_string(painter, from);
                }
                Drag::Select { start, .. } => {
                    let area = Rect::from_two_pos(self.view.to_screen(start), p);
                    painter.rect_filled(area, 0.0, SELECTED.gamma_multiply(0.15));
                    painter.rect_stroke(area, 0.0, Stroke::new(1.0, SELECTED), StrokeKind::Inside);
                }
                _ => {}
            }
        }
        if self.board.cards.is_empty() && self.board.ink.is_empty() && self.tool == Tool::Select {
            let text = "Double-click to add a note\nDrop or paste images anywhere";
            let font = FontId::proportional(22.0);
            let color = readable_on(self.board.color);
            painter.text(area.center(), Align2::CENTER_CENTER, text, font, color);
        }
    }

    fn paint_ink(&self, painter: &egui::Painter, points: &[Pos2], color: Color32, width: f32) {
        let points: Vec<Pos2> = points.iter().map(|p| self.view.to_screen(*p)).collect();
        // Round ends.
        painter.circle_filled(points[0], width / 2.0, color);
        painter.circle_filled(points[points.len() - 1], width / 2.0, color);
        if points.len() > 1 {
            painter.line(points, Stroke::new(width, color));
        }
    }

    /// The text box laid over the card being edited.
    fn editor(&mut self, ui: &mut Ui, hidden: &HashSet<CardId>) {
        let Some((id, focus)) = self.editing else {
            return;
        };
        let ink = self.board.cards.iter().find(|c| c.id == id);
        let ink = ink.map_or(INK, |c| self.ink_of(c));
        let zoom = self.view.zoom;
        let Some(card) = self.board.card_mut(id).filter(|_| !hidden.contains(&id)) else {
            self.editing = None;
            return;
        };
        let area = self.view.rect(text_rect(card));
        let (color, size) = (ink, font_size(card));
        let edit = match card.content {
            Content::Note { .. } => egui::TextEdit::multiline(&mut card.text),
            Content::Text { .. } => egui::TextEdit::multiline(&mut card.text)
                .hint_text(egui::RichText::new("Type here").color(color.gamma_multiply(0.5))),
            Content::Area { .. } => egui::TextEdit::singleline(&mut card.text).hint_text("Name"),
            Content::Stamp { .. } => egui::TextEdit::singleline(&mut card.text)
                .hint_text("Words")
                .align(Align2::CENTER_CENTER),
            Content::Image(_) => egui::TextEdit::singleline(&mut card.text).hint_text("Caption"),
        };
        let edit = edit
            .id(editor_id(id))
            .font(FontId::proportional(size * zoom))
            .text_color(color)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_rows(1)
            .desired_width(area.width());
        let response = ui
            .scope(|ui| {
                ui.visuals_mut().text_cursor.stroke.color = color;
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
        if response.changed() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.continue_checklist(ui.ctx(), id, response.id);
        }
        self.fit_text(ui.ctx(), id);
    }
}

fn editor_id(id: CardId) -> egui::Id {
    egui::Id::unique(("card-text", id))
}

fn file_dialog() -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
}

fn resize_cursor(sides: Vec2) -> CursorIcon {
    match (sides.x != 0.0, sides.y != 0.0) {
        (true, true) if sides.x == sides.y => CursorIcon::ResizeNwSe,
        (true, true) => CursorIcon::ResizeNeSw,
        (true, false) => CursorIcon::ResizeHorizontal,
        _ => CursorIcon::ResizeVertical,
    }
}

fn padding(card: &Card) -> Vec2 {
    match card.content {
        Content::Text { .. } => TEXT_PADDING,
        _ => NOTE_PADDING,
    }
}

fn font_size(card: &Card) -> f32 {
    match card.content {
        Content::Text { size, .. } => size,
        Content::Area { .. } => areas::TITLE_FONT,
        Content::Stamp { .. } => card.size.y * stamps::FONT,
        _ => FONT_SIZE,
    }
}

fn text_color(card: &Card) -> Color32 {
    match card.content {
        Content::Text { color, .. } | Content::Stamp { color, .. } => color,
        _ => INK,
    }
}

/// The picture itself on a photo card.
fn photo_rect(card: &Card) -> Rect {
    let mut rect = card.rect().shrink(PHOTO_BORDER);
    rect.max.y = card.rect().max.y - PHOTO_CAPTION;
    rect
}

fn thumb_columns(card: &Card) -> usize {
    let width = card.size.x - 2.0 * NOTE_PADDING.x;
    ((width + THUMB_GAP) / (THUMB + THUMB_GAP)).floor().max(1.0) as usize
}

fn thumbs_height(card: &Card) -> f32 {
    card.attachments.len().div_ceil(thumb_columns(card)) as f32 * (THUMB + THUMB_GAP)
}

/// Room taken at the bottom of a note by what it carries besides text.
fn below_text(card: &Card) -> f32 {
    thumbs_height(card) + notes::targets_height(card) + notes::footer_height(card)
}

/// Where a note's attached images are drawn: in rows along its bottom.
fn thumbs(card: &Card) -> Vec<Rect> {
    let columns = thumb_columns(card);
    let left = card.rect().min.x + NOTE_PADDING.x;
    let bottom = card.rect().max.y - 18.0 - notes::footer_height(card);
    let top = bottom - thumbs_height(card) + THUMB_GAP;
    (0..card.attachments.len())
        .map(|i| {
            let cell = vec2((i % columns) as f32, (i / columns) as f32);
            let min = pos2(left, top) + cell * (THUMB + THUMB_GAP);
            Rect::from_min_size(min, Vec2::splat(THUMB))
        })
        .collect()
}

/// Decoded images, one per image file in memory.
#[derive(Default)]
struct Textures(HashMap<usize, (Arc<Vec<u8>>, Option<TextureHandle>)>);

impl Textures {
    /// `None` if the image can't be read.
    fn get(&mut self, ctx: &egui::Context, data: &Arc<Vec<u8>>) -> Option<TextureHandle> {
        // The address is a safe key because holding on to the data keeps it from being reused.
        let key = Arc::as_ptr(data) as usize;
        let entry = self.0.entry(key).or_insert_with(|| {
            let options =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let texture = photo::decode(data).ok();
            let texture = texture.map(|img| ctx.load_texture(format!("image-{key}"), img, options));
            (data.clone(), texture)
        });
        entry.1.clone()
    }
}

fn text_rect(card: &Card) -> Rect {
    let rect = card.rect();
    match card.content {
        Content::Area { .. } => areas::title_rect(card),
        Content::Stamp { .. } => rect.shrink2(rect.size() * vec2(0.02, 0.14)),
        Content::Note { .. } | Content::Text { .. } => {
            let mut rect = rect.shrink2(padding(card));
            rect.max.y -= below_text(card);
            rect
        }
        Content::Image(_) => Rect::from_min_max(
            pos2(
                rect.left() + PHOTO_BORDER,
                rect.bottom() - PHOTO_CAPTION + 6.0,
            ),
            rect.max - vec2(PHOTO_BORDER, 4.0),
        ),
    }
}

/// Photos keep their proportions; notes can be any shape.
fn resized(content: &Content, size: Vec2, delta: Vec2) -> Vec2 {
    match content {
        Content::Note { .. } => (size + delta).max(vec2(80.0, 60.0)),
        Content::Area { .. } => (size + delta).max(vec2(140.0, 90.0)),
        // Handled where the pointer moves.
        Content::Stamp { .. } => size,
        // The height follows from the text once the drag ends.
        Content::Text { .. } => vec2((size.x + delta.x).max(60.0), size.y),
        Content::Image(_) => {
            let border = vec2(2.0 * PHOTO_BORDER, PHOTO_BORDER + PHOTO_CAPTION);
            let photo = size - border;
            let width = (photo.x + delta.x).max(40.0);
            vec2(width, width * photo.y / photo.x) + border
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
