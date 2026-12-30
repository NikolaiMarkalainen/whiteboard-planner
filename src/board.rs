//! The board itself: cards, the strings between them, and the `.board` file format.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use crate::duck::Pose;
use crate::planning::{self, Status};
use chrono::NaiveDate;
use eframe::egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};
use rusqlite::{Connection, OpenFlags, params};

pub type CardId = i64;
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// Marks a SQLite file as one of ours ("WBPL").
const APPLICATION_ID: i32 = 0x5742_504C;
/// 1: cards and strings. 2: adds board colour and texture, ink, and text boxes.
/// 3: adds images attached to notes. 4: adds the lamp,
/// and lets notes be any colour. 5: adds the duck.
/// 6: the duck can be anywhere, and turned.
/// 7: adds status, due dates and links on notes, labels and colours on strings, named
/// areas and stamps. 8: the lamp can be seen from above. 9: stamps have a background,
/// and notes can be without one.
const FORMAT_VERSION: i32 = 9;

/// What stamps with words are printed on, unless it is changed.
pub const PAPER: Color32 = Color32::from_rgb(246, 245, 241);

/// White border around a photo, and the strip under it for the caption.
pub const PHOTO_BORDER: f32 = 8.0;
pub const PHOTO_CAPTION: f32 = 32.0;

/// The standard note colours. Files before version 4 refer to them by position, so only
/// add to the end.
pub const NOTE_COLORS: [Color32; 10] = [
    Color32::from_rgb(236, 214, 142),
    Color32::from_rgb(220, 178, 182),
    Color32::from_rgb(164, 190, 208),
    Color32::from_rgb(178, 196, 158),
    Color32::from_rgb(242, 238, 227),
    Color32::from_rgb(220, 182, 138),
    Color32::from_rgb(204, 142, 128),
    Color32::from_rgb(184, 172, 204),
    Color32::from_rgb(154, 192, 186),
    Color32::from_rgb(194, 198, 202),
];

/// The board you start with.
pub const SLATE: Color32 = Color32::from_rgb(70, 76, 84);
pub const CORK: Color32 = Color32::from_rgb(164, 134, 102);

/// The standard colours used to be much brighter. Boards saved back then get the
/// calmer ones; colours picked by hand are left alone.
const BRIGHT_COLORS: [Color32; 10] = [
    Color32::from_rgb(255, 226, 92),
    Color32::from_rgb(255, 160, 188),
    Color32::from_rgb(132, 208, 250),
    Color32::from_rgb(172, 228, 126),
    Color32::from_rgb(250, 248, 240),
    Color32::from_rgb(255, 184, 96),
    Color32::from_rgb(255, 134, 122),
    Color32::from_rgb(204, 172, 246),
    Color32::from_rgb(120, 222, 208),
    Color32::from_rgb(206, 210, 216),
];
const BRIGHT_CORK: Color32 = Color32::from_rgb(186, 140, 94);

/// The same for stamps: before and after.
const BRIGHT_INKS: [(Color32, Color32); 8] = [
    (
        Color32::from_rgb(196, 26, 36),
        Color32::from_rgb(150, 30, 34),
    ),
    (
        Color32::from_rgb(238, 126, 24),
        Color32::from_rgb(176, 98, 34),
    ),
    (
        Color32::from_rgb(250, 200, 40),
        Color32::from_rgb(150, 118, 34),
    ),
    (
        Color32::from_rgb(28, 132, 66),
        Color32::from_rgb(44, 98, 62),
    ),
    (
        Color32::from_rgb(20, 150, 150),
        Color32::from_rgb(36, 108, 110),
    ),
    (
        Color32::from_rgb(30, 84, 180),
        Color32::from_rgb(38, 70, 126),
    ),
    (
        Color32::from_rgb(120, 60, 180),
        Color32::from_rgb(92, 62, 128),
    ),
    (
        Color32::from_rgb(236, 72, 128),
        Color32::from_rgb(150, 60, 90),
    ),
];

fn calmer_ink(color: Color32) -> Color32 {
    let found = BRIGHT_INKS.iter().find(|(bright, _)| *bright == color);
    found.map_or(color, |(_, calm)| *calm)
}

fn calmer(color: Color32) -> Color32 {
    match BRIGHT_COLORS.iter().position(|c| *c == color) {
        Some(i) => NOTE_COLORS[i],
        None => color,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Note {
        color: Color32,
    },
    /// The original encoded file. Shared, so undo snapshots don't copy images.
    Image(Arc<Vec<u8>>),
    /// Plain text straight on the board.
    Text {
        color: Color32,
        size: f32,
    },
    /// A named part of the board, which carries what is on it. Its text is the name.
    Area {
        color: Color32,
    },
    Stamp {
        symbol: Symbol,
        color: Color32,
        /// Clockwise, in radians.
        turn: f32,
        /// Nothing to see through it.
        background: Option<Color32>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    /// The card's text in a frame, like a rubber stamp.
    Words,
    Arrow,
    Question,
    Exclamation,
    Check,
    Cross,
    Star,
    Heart,
}

impl Symbol {
    /// Files refer to these by position, so only add to the end.
    pub const ALL: [Self; 8] = [
        Self::Words,
        Self::Arrow,
        Self::Question,
        Self::Exclamation,
        Self::Check,
        Self::Cross,
        Self::Star,
        Self::Heart,
    ];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: CardId,
    pub pos: Pos2,
    pub size: Vec2,
    pub text: String,
    pub collapsed: bool,
    pub content: Content,
    /// A note without paper.
    pub clear: bool,
    /// Images clipped to a note, shown as thumbnails.
    pub attachments: Vec<Arc<Vec<u8>>>,
    pub status: Option<Status>,
    pub due: Option<NaiveDate>,
    /// Web addresses and files, opened by clicking them.
    pub targets: Vec<String>,
}

impl Card {
    pub fn new(id: CardId, rect: Rect, text: String, content: Content) -> Self {
        Self {
            id,
            pos: rect.min,
            size: rect.size(),
            text,
            collapsed: false,
            content,
            clear: false,
            attachments: vec![],
            status: None,
            due: None,
            targets: vec![],
        }
    }

    /// Marked as done, or a checklist with every box ticked and no other status.
    pub fn is_done(&self) -> bool {
        match self.status {
            Some(status) => status == Status::Done,
            None => planning::progress(&self.text).is_some_and(|(done, all)| done == all),
        }
    }

    pub fn is_area(&self) -> bool {
        matches!(self.content, Content::Area { .. })
    }
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }

    /// Where strings attach.
    pub fn pin(&self) -> Pos2 {
        pos2(self.pos.x + self.size.x / 2.0, self.pos.y + 11.0)
    }
}

/// A string from a parent card to a child card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: CardId,
    pub to: CardId,
    pub label: String,
    /// `None` is the usual red.
    pub color: Option<Color32>,
}

impl Link {
    pub fn ends(&self) -> (CardId, CardId) {
        (self.from, self.to)
    }
}

/// A line drawn with the pen. Never modified once made, so copies share the points.
#[derive(Clone, Debug)]
pub struct Ink(Arc<InkData>);

#[derive(Debug, PartialEq)]
pub struct InkData {
    pub points: Vec<Pos2>,
    pub color: Color32,
    pub width: f32,
    pub bounds: Rect,
}

impl Ink {
    /// `points` must not be empty. A single point is a dot.
    pub fn new(points: Vec<Pos2>, color: Color32, width: f32) -> Self {
        let bounds = Rect::from_points(&points).expand(width / 2.0);
        Self(Arc::new(InkData {
            points,
            color,
            width,
            bounds,
        }))
    }

    pub fn moved(&self, by: Vec2) -> Self {
        let points = self.points.iter().map(|p| *p + by).collect();
        Self::new(points, self.color, self.width)
    }

    pub fn recolored(&self, color: Color32) -> Self {
        Self::new(self.points.clone(), color, self.width)
    }

    /// Distance from `p` to the edge of the line; negative on the line itself.
    pub fn distance(&self, p: Pos2) -> f32 {
        let ends = self
            .points
            .windows(2)
            .map(|w| distance_to_segment(p, w[0], w[1]));
        let nearest = ends.fold(self.points[0].distance(p), f32::min);
        nearest - self.width / 2.0
    }

    /// What is left after rubbing out a circle, or `None` if it wasn't touched.
    fn erase(&self, center: Pos2, radius: f32) -> Option<Vec<Ink>> {
        let radius = radius + self.width / 2.0;
        if self.bounds.distance_to_pos(center) > radius {
            return None;
        }
        if let [dot] = self.points[..] {
            return (dot.distance(center) < radius).then(Vec::new);
        }
        let mut pieces = vec![];
        let mut piece: Vec<Pos2> = vec![];
        let mut touched = false;
        for w in self.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            match inside_circle(a, b, center, radius) {
                None => {
                    if piece.is_empty() {
                        piece.push(a);
                    }
                    piece.push(b);
                }
                Some((enter, leave)) => {
                    touched = true;
                    if enter > 0.0 {
                        if piece.is_empty() {
                            piece.push(a);
                        }
                        piece.push(a.lerp(b, enter));
                    }
                    pieces.push(std::mem::take(&mut piece));
                    if leave < 1.0 {
                        piece = vec![a.lerp(b, leave), b];
                    }
                }
            }
        }
        pieces.push(piece);
        // Drop crumbs too short to see as anything but specks.
        let length = |p: &[Pos2]| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        pieces.retain(|p| length(p) > self.width * 0.25);
        touched.then(|| {
            pieces
                .into_iter()
                .map(|p| Ink::new(p, self.color, self.width))
                .collect()
        })
    }
}

impl std::ops::Deref for Ink {
    type Target = InkData;
    fn deref(&self) -> &InkData {
        &self.0
    }
}

impl PartialEq for Ink {
    fn eq(&self, other: &Self) -> bool {
        // Boards are compared every frame, so avoid walking every point.
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

pub fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The part of a line inside a circle, as fractions along the line.
fn inside_circle(a: Pos2, b: Pos2, center: Pos2, radius: f32) -> Option<(f32, f32)> {
    let (d, f) = (b - a, a - center);
    let (qa, qb, qc) = (d.length_sq(), f.dot(d), f.length_sq() - radius * radius);
    if qa < f32::EPSILON {
        return (qc < 0.0).then_some((0.0, 1.0));
    }
    let root = (qb * qb - qa * qc).max(0.0).sqrt();
    let (enter, leave) = ((-qb - root) / qa, (-qb + root) / qa);
    (root > 0.0 && leave > 0.0 && enter < 1.0).then_some((enter.max(0.0), leave.min(1.0)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    Cork,
    Felt,
    Chalkboard,
    Smooth,
}

impl Material {
    pub const ALL: [Self; 4] = [Self::Cork, Self::Felt, Self::Chalkboard, Self::Smooth];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    /// The surface inside the frame.
    pub area: Rect,
    pub color: Color32,
    pub material: Material,
    /// Back to front.
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
    pub ink: Vec<Ink>,
    /// Only if it is switched on.
    pub lamp: Option<Lamp>,
    /// Only if it is out.
    pub duck: Option<Duck>,
}

/// The rubber duck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duck {
    pub pos: Pos2,
    /// Standing on the frame, wherever that moves to.
    pub perched: bool,
    pub pose: Pose,
}

/// Its brightness is how bright the colour is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub pos: Pos2,
    pub color: Color32,
    /// Length of the shadows it casts; 1 is normal, more is like a lamp held lower.
    pub shadows: f32,
    /// Looks like a round shade seen from above, and not like a desk lamp.
    pub above: bool,
    /// Only its light and shadows are there, so it covers nothing.
    pub hidden: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            area: Rect::from_center_size(Pos2::ZERO, vec2(1400.0, 800.0)),
            color: SLATE,
            material: Material::Felt,
            cards: vec![],
            links: vec![],
            ink: vec![],
            lamp: None,
            duck: None,
        }
    }
}

impl Board {
    pub fn card(&self, id: CardId) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn card_mut(&mut self, id: CardId) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }

    /// Connects two cards. Ignores self-links and pairs that are already connected.
    pub fn link(&mut self, from: CardId, to: CardId) -> bool {
        let connected = self
            .links
            .iter()
            .any(|l| (l.from, l.to) == (from, to) || (l.from, l.to) == (to, from));
        if from == to || connected {
            return false;
        }
        self.links.push(Link {
            from,
            to,
            label: String::new(),
            color: None,
        });
        true
    }

    pub fn remove_cards(&mut self, ids: &HashSet<CardId>) {
        self.cards.retain(|c| !ids.contains(&c.id));
        self.links
            .retain(|l| !ids.contains(&l.from) && !ids.contains(&l.to));
    }

    /// Rubs out ink along a line, splitting strokes where the eraser crosses them.
    pub fn erase(&mut self, from: Pos2, to: Pos2, radius: f32) {
        let steps = (from.distance(to) / (radius * 0.5))
            .ceil()
            .clamp(1.0, 1000.0) as usize;
        for step in 0..=steps {
            let center = from.lerp(to, step as f32 / steps as f32);
            if self
                .ink
                .iter()
                .any(|i| i.bounds.distance_to_pos(center) <= radius + i.width)
            {
                let left = |ink: &Ink| ink.erase(center, radius).unwrap_or(vec![ink.clone()]);
                self.ink = self.ink.iter().flat_map(left).collect();
            }
        }
    }

    /// Everything on the board, or `None` if it is empty.
    pub fn bounds(&self) -> Option<Rect> {
        let hidden = self.hidden();
        let cards = self
            .cards
            .iter()
            .filter(|c| !hidden.contains(&c.id))
            .map(Card::rect);
        cards
            .chain(self.ink.iter().map(|i| i.bounds))
            .reduce(|a, b| a.union(b))
    }

    /// Extends the board so that everything on it fits inside the frame.
    pub fn grow(&mut self) {
        if let Some(bounds) = self.bounds() {
            self.area = self.area.union(bounds.expand(30.0));
        }
    }

    pub fn has_children(&self, id: CardId) -> bool {
        self.links.iter().any(|l| l.from == id)
    }

    /// Everything below `id`, not including `id`, even if strings form a loop.
    pub fn descendants(&self, id: CardId) -> HashSet<CardId> {
        let mut found = HashSet::new();
        let mut queue = vec![id];
        while let Some(parent) = queue.pop() {
            for link in self.links.iter().filter(|l| l.from == parent) {
                if link.to != id && found.insert(link.to) {
                    queue.push(link.to);
                }
            }
        }
        found
    }

    /// The unfinished cards that `id` waits for, going by the words on its strings.
    pub fn blockers(&self, id: CardId) -> Vec<&Card> {
        let before = self.links.iter().filter_map(|l| {
            let words = l.label.trim().to_lowercase();
            match words.as_str() {
                "blocks" if l.to == id => Some(l.from),
                "needs" | "waits for" | "blocked by" | "depends on" if l.from == id => Some(l.to),
                _ => None,
            }
        });
        let cards = before.filter_map(|id| self.card(id));
        cards.filter(|c| !c.is_done()).collect()
    }

    /// Cards tucked away inside a collapsed branch.
    pub fn hidden(&self) -> HashSet<CardId> {
        let mut hidden = HashSet::new();
        for card in self.cards.iter().filter(|c| c.collapsed) {
            // A hidden card must not hide the one that hides it (possible in loops).
            if !hidden.contains(&card.id) {
                hidden.extend(self.descendants(card.id));
            }
        }
        hidden
    }

    /// Cards lying on a named area.
    pub fn contents(&self, area: &Card) -> impl Iterator<Item = CardId> {
        let (id, rect) = (area.id, area.rect());
        let cards = self.cards.iter();
        let inside = cards.filter(move |c| c.id != id && rect.contains(c.rect().center()));
        inside.map(|c| c.id)
    }

    pub fn link_mut(&mut self, ends: (CardId, CardId)) -> Option<&mut Link> {
        self.links.iter_mut().find(|l| l.ends() == ends)
    }

    /// Raises cards to the front, keeping their relative order. Named areas stay
    /// behind everything else.
    pub fn raise(&mut self, ids: &HashSet<CardId>) {
        self.cards
            .sort_by_key(|c| (!c.is_area(), ids.contains(&c.id)));
    }

    /// Writes to a temporary file first, so a failed save never damages the old one.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let name = path.file_name().ok_or("Not a file name")?.to_string_lossy();
        let temp = path.with_file_name(format!(".{name}.tmp"));
        if temp.exists() {
            std::fs::remove_file(&temp)?;
        }
        let result = self
            .write(&temp)
            .and_then(|()| Ok(std::fs::rename(&temp, &path)?));
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }

    fn write(&self, path: &Path) -> Result<(), Error> {
        let mut db = Connection::open(path)?;
        db.pragma_update(None, "application_id", APPLICATION_ID)?;
        db.pragma_update(None, "user_version", FORMAT_VERSION)?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE cards (
                id INTEGER PRIMARY KEY, z INTEGER NOT NULL,
                x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL,
                text TEXT NOT NULL, collapsed INTEGER NOT NULL,
                color INTEGER NOT NULL, image BLOB, font_size REAL,
                status INTEGER, due TEXT, -- like 2026-12-31
                area INTEGER NOT NULL, stamp INTEGER, turn REAL, background INTEGER, clear INTEGER NOT NULL
            );
            CREATE TABLE targets (
                card INTEGER NOT NULL REFERENCES cards(id), position INTEGER NOT NULL,
                target TEXT NOT NULL, PRIMARY KEY (card, position)
            );
            CREATE TABLE duck (x REAL NOT NULL, y REAL NOT NULL, perched INTEGER NOT NULL,
                turn REAL NOT NULL, tip REAL NOT NULL);
            CREATE TABLE lamp (x REAL NOT NULL, y REAL NOT NULL, color INTEGER NOT NULL,
                shadows REAL NOT NULL, above INTEGER NOT NULL);
            CREATE TABLE attachments (
                card INTEGER NOT NULL REFERENCES cards(id), position INTEGER NOT NULL,
                image BLOB NOT NULL, PRIMARY KEY (card, position)
            );
            CREATE TABLE board (
                color INTEGER NOT NULL, material INTEGER NOT NULL,
                x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL
            );
            CREATE TABLE ink (
                z INTEGER PRIMARY KEY, color INTEGER NOT NULL, width REAL NOT NULL,
                points BLOB NOT NULL -- x, y pairs of little-endian 32-bit floats
            );
            CREATE TABLE links (
                parent INTEGER NOT NULL REFERENCES cards(id),
                child INTEGER NOT NULL REFERENCES cards(id),
                label TEXT NOT NULL, color INTEGER,
                PRIMARY KEY (parent, child)
            );",
        )?;
        for (z, c) in self.cards.iter().enumerate() {
            let (color, image, font_size) = match &c.content {
                Content::Note { color }
                | Content::Area { color }
                | Content::Stamp { color, .. } => (pack(*color), None, None),
                Content::Image(data) => (0, Some(data.as_slice()), None),
                Content::Text { color, size } => (pack(*color), None, Some(*size)),
            };
            let (stamp, turn, background) = match c.content {
                Content::Stamp {
                    symbol,
                    turn,
                    background,
                    ..
                } => (
                    position(&Symbol::ALL, &symbol),
                    Some(turn),
                    background.map(pack),
                ),
                _ => (None, None, None),
            };
            tx.execute(
                "INSERT INTO cards VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11,
 ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    c.id,
                    z as i64,
                    c.pos.x,
                    c.pos.y,
                    c.size.x,
                    c.size.y,
                    c.text,
                    c.collapsed,
                    color,
                    image,
                    font_size,
                    c.status.and_then(|s| position(&Status::ALL, &s)),
                    c.due.map(|d| d.to_string()),
                    c.is_area(),
                    stamp,
                    turn,
                    background,
                    c.clear
                ],
            )?;
        }
        for c in &self.cards {
            for (position, image) in c.attachments.iter().enumerate() {
                tx.execute(
                    "INSERT INTO attachments VALUES (?1, ?2, ?3)",
                    params![c.id, position as i64, image.as_slice()],
                )?;
            }
            for (position, target) in c.targets.iter().enumerate() {
                tx.execute(
                    "INSERT INTO targets VALUES (?1, ?2, ?3)",
                    params![c.id, position as i64, target],
                )?;
            }
        }
        if let Some(Duck { pos, perched, pose }) = self.duck {
            tx.execute(
                "INSERT INTO duck VALUES (?1, ?2, ?3, ?4, ?5)",
                params![pos.x, pos.y, perched, pose.turn, pose.tip],
            )?;
        }
        if let Some(Lamp {
            pos,
            color,
            shadows,
            above,
            hidden,
        }) = self.lamp
        {
            // Together in one number, which version 0.2.0 can read as well.
            let look = u8::from(above) + 2 * u8::from(hidden);
            tx.execute(
                "INSERT INTO lamp VALUES (?1, ?2, ?3, ?4, ?5)",
                params![pos.x, pos.y, pack(color), shadows, look],
            )?;
        }
        for l in &self.links {
            tx.execute(
                "INSERT INTO links VALUES (?1, ?2, ?3, ?4)",
                params![l.from, l.to, l.label, l.color.map(pack)],
            )?;
        }

        let (min, size) = (self.area.min, self.area.size());
        tx.execute(
            "INSERT INTO board VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                pack(self.color),
                position(&Material::ALL, &self.material),
                min.x,
                min.y,
                size.x,
                size.y
            ],
        )?;
        for (z, ink) in self.ink.iter().enumerate() {
            let points: Vec<u8> = ink
                .points
                .iter()
                .flat_map(|p| [p.x, p.y])
                .flat_map(f32::to_le_bytes)
                .collect();
            tx.execute(
                "INSERT INTO ink VALUES (?1, ?2, ?3, ?4)",
                params![z as i64, pack(ink.color), ink.width, points],
            )?;
        }
        tx.commit()?;
        db.close().map_err(|(_, e)| e)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, Error> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let pragma =
            |name: &str| db.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i32>(0));
        if pragma("application_id")? != APPLICATION_ID {
            return Err("this is not a whiteboard file".into());
        }
        let version = pragma("user_version")?;
        if version > FORMAT_VERSION {
            return Err("this board was made with a newer version of the app".into());
        }
        let font_size = if version >= 2 { "font_size" } else { "NULL" };
        let paper = format!("CASE stamp WHEN 0 THEN {} END", pack(PAPER));
        let planning = match version {
            9.. => "status, due, area, stamp, turn, background, clear",
            7.. => &format!("status, due, area, stamp, turn, {paper}, 0"),
            _ => "NULL, NULL, 0, NULL, NULL, NULL, 0",
        };
        let cards = db
            .prepare(&format!(
                "SELECT id, x, y, w, h, text, collapsed, color, image, {font_size}, {planning}
                 FROM cards ORDER BY z"
            ))?
            .query_map([], |r| {
                let image: Option<Vec<u8>> = r.get(8)?;
                let font_size: Option<f32> = r.get(9)?;
                let status: Option<u8> = r.get(10)?;
                let due: Option<String> = r.get(11)?;
                let stamp: Option<u8> = r.get(13)?;
                Ok(Card {
                    attachments: vec![],
                    targets: vec![],
                    id: r.get(0)?,
                    pos: pos2(r.get(1)?, r.get(2)?),
                    size: vec2(r.get(3)?, r.get(4)?),
                    text: r.get(5)?,
                    collapsed: r.get(6)?,
                    clear: r.get(16)?,
                    status: status.and_then(|s| Status::ALL.get(s as usize).copied()),
                    due: due.and_then(|d| d.parse().ok()),
                    content: match (image, font_size) {
                        _ if r.get(12)? => Content::Area {
                            color: calmer(unpack(r.get(7)?)),
                        },
                        _ if stamp.is_some() => Content::Stamp {
                            symbol: stamp
                                .and_then(|s| Symbol::ALL.get(s as usize).copied())
                                .unwrap_or(Symbol::Words),
                            color: calmer_ink(unpack(r.get(7)?)),
                            turn: r.get(14)?,
                            background: r.get::<_, Option<_>>(15)?.map(unpack),
                        },
                        (Some(data), _) => Content::Image(Arc::new(data)),
                        (_, Some(size)) => Content::Text {
                            color: unpack(r.get(7)?),
                            size,
                        },
                        _ if version >= 4 => Content::Note {
                            color: calmer(unpack(r.get(7)?)),
                        },
                        _ => {
                            let index = r.get::<_, u8>(7)? as usize;
                            Content::Note {
                                color: NOTE_COLORS[index % NOTE_COLORS.len()],
                            }
                        }
                    },
                })
            })?
            .collect::<Result<_, _>>()?;
        let links = db
            .prepare(match version >= 7 {
                true => "SELECT parent, child, label, color FROM links ORDER BY rowid",
                false => "SELECT parent, child, '', NULL FROM links ORDER BY rowid",
            })?
            .query_map([], |r| {
                Ok(Link {
                    from: r.get(0)?,
                    to: r.get(1)?,
                    label: r.get(2)?,
                    color: r.get::<_, Option<u32>>(3)?.map(unpack),
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut board = Self {
            cards,
            links,
            ..Self::default()
        };
        if version >= 7 {
            let mut query =
                db.prepare("SELECT card, target FROM targets ORDER BY card, position")?;
            let mut rows = query.query([])?;
            while let Some(r) = rows.next()? {
                if let Some(card) = board.card_mut(r.get(0)?) {
                    card.targets.push(r.get(1)?);
                }
            }
        }
        if version >= 5 {
            let columns = match version {
                5 => "x, y, 1, 0.0, 0.0",
                _ => "x, y, perched, turn, tip",
            };
            let mut query = db.prepare(&format!("SELECT {columns} FROM duck"))?;
            let mut rows = query.query([])?;
            if let Some(r) = rows.next()? {
                board.duck = Some(Duck {
                    pos: pos2(r.get(0)?, r.get(1)?),
                    perched: r.get(2)?,
                    pose: Pose {
                        turn: r.get(3)?,
                        tip: r.get(4)?,
                    },
                });
            }
        }
        if version >= 4 {
            let above = if version >= 8 { "above" } else { "0" };
            let query = format!("SELECT x, y, color, shadows, {above} FROM lamp");
            let mut query = db.prepare(&query)?;
            let mut rows = query.query([])?;
            if let Some(r) = rows.next()? {
                let look: u8 = r.get(4)?;
                board.lamp = Some(Lamp {
                    pos: pos2(r.get(0)?, r.get(1)?),
                    color: unpack(r.get(2)?),
                    shadows: r.get(3)?,
                    above: look & 1 != 0,
                    hidden: look & 2 != 0,
                });
            }
        }
        if version >= 3 {
            let mut query =
                db.prepare("SELECT card, image FROM attachments ORDER BY card, position")?;
            let mut rows = query.query([])?;
            while let Some(r) = rows.next()? {
                if let Some(card) = board.card_mut(r.get(0)?) {
                    card.attachments.push(Arc::new(r.get(1)?));
                }
            }
        }
        if version >= 2 {
            let (color, material, area): (u32, u8, Rect) =
                db.query_row("SELECT color, material, x, y, w, h FROM board", [], |r| {
                    let min = pos2(r.get(2)?, r.get(3)?);
                    let area = Rect::from_min_size(min, vec2(r.get(4)?, r.get(5)?));
                    Ok((r.get(0)?, r.get(1)?, area))
                })?;
            board.area = area;
            board.color = match unpack(color) {
                BRIGHT_CORK => CORK,
                color => color,
            };
            board.material = Material::ALL
                .get(material as usize)
                .copied()
                .unwrap_or(Material::Cork);
            let mut query = db.prepare("SELECT points, color, width FROM ink ORDER BY z")?;
            let mut rows = query.query([])?;
            while let Some(r) = rows.next()? {
                let bytes: Vec<u8> = r.get(0)?;
                let number = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                let points: Vec<Pos2> = bytes
                    .chunks_exact(8)
                    .map(|b| pos2(number(b), number(&b[4..])))
                    .collect();
                if !points.is_empty() {
                    board
                        .ink
                        .push(Ink::new(points, unpack(r.get(1)?), r.get(2)?));
                }
            }
        } else {
            board.grow();
        }
        Ok(board)
    }
}

/// Choices from a fixed list are stored as their position in it.
fn position<T: PartialEq>(all: &[T], one: &T) -> Option<i64> {
    all.iter().position(|a| a == one).map(|i| i as i64)
}

/// Colours are stored as 0xRRGGBB.
fn pack(c: Color32) -> u32 {
    u32::from_be_bytes([0, c.r(), c.g(), c.b()])
}

fn unpack(c: u32) -> Color32 {
    let [_, r, g, b] = c.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: CardId) -> Card {
        let rect = Rect::from_min_size(pos2(id as f32 * 10.5, -3.25), vec2(200.0, 120.0));
        let color = NOTE_COLORS[2];
        Card::new(id, rect, format!("Kortti {id} äö"), Content::Note { color })
    }

    fn board(links: &[(CardId, CardId)]) -> Board {
        let mut b = Board {
            cards: (1..=6).map(note).collect(),
            ..Board::default()
        };
        for &(from, to) in links {
            assert!(b.link(from, to));
        }
        b
    }

    #[test]
    fn save_and_load_round_trip_and_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("case.board");
        let mut b = board(&[(1, 2), (2, 3)]);
        b.cards[3].content = Content::Image(Arc::new(vec![1, 2, 3]));
        b.cards[0].collapsed = true;
        b.cards[0].clear = true;
        b.cards[0].status = Some(Status::Doing);
        b.cards[0].due = NaiveDate::from_ymd_opt(2027, 1, 31);
        b.cards[0].targets = vec!["https://example.com/ä".into(), "/tmp/plan.pdf".into()];
        b.cards[4].content = Content::Area {
            color: NOTE_COLORS[3],
        };
        b.cards[5].content = Content::Stamp {
            symbol: Symbol::Star,
            color: NOTE_COLORS[6],
            turn: -0.25,
            background: Some(Color32::from_rgb(7, 8, 9)),
        };
        b.links[1].label = "leads to".into();
        b.links[1].color = Some(Color32::from_rgb(4, 5, 6));
        b.duck = Some(Duck {
            pos: pos2(-7.0, 88.5),
            perched: false,
            pose: Pose {
                turn: 1.25,
                tip: -0.5,
            },
        });
        b.lamp = Some(Lamp {
            pos: pos2(12.0, -34.5),
            color: Color32::from_rgb(9, 80, 255),
            shadows: 1.5,
            above: true,
            hidden: true,
        });
        b.cards[1].attachments = vec![Arc::new(vec![9]), Arc::new(vec![8, 7])];
        b.cards[2].content = Content::Text {
            color: Color32::from_rgb(1, 2, 3),
            size: 31.5,
        };
        (b.color, b.material) = (Color32::from_rgb(250, 251, 252), Material::Felt);
        b.area = Rect::from_min_size(pos2(-10.0, -20.0), vec2(3000.0, 2000.0));
        b.ink.push(Ink::new(
            vec![pos2(1.5, -2.0), pos2(3.0, 4.0)],
            Color32::RED,
            2.5,
        ));
        b.save(&path).unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        b.cards.swap(0, 2);
        b.save(&path).unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn opens_older_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.board");
        let mut b = board(&[(1, 2)]);
        b.lamp = Some(Lamp {
            pos: pos2(5.0, 6.0),
            color: Color32::WHITE,
            shadows: 1.0,
            above: false,
            hidden: false,
        });
        let plain = b.cards[0].content.clone();
        b.cards[0].content = Content::Stamp {
            symbol: Symbol::Words,
            color: Color32::BLACK,
            turn: 0.0,
            background: Some(PAPER),
        };
        b.save(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch("ALTER TABLE cards DROP COLUMN background; ALTER TABLE cards DROP COLUMN clear; PRAGMA user_version = 8;")
            .unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        drop(db);
        b.cards[0].content = plain;
        b.save(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "ALTER TABLE cards DROP COLUMN background; ALTER TABLE cards DROP COLUMN clear;
             ALTER TABLE lamp DROP COLUMN above; PRAGMA user_version = 7;",
        )
        .unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        db.execute_batch(
            "DROP TABLE targets;
             ALTER TABLE cards DROP COLUMN status; ALTER TABLE cards DROP COLUMN due;
             ALTER TABLE cards DROP COLUMN area; ALTER TABLE cards DROP COLUMN stamp;
             ALTER TABLE cards DROP COLUMN turn; ALTER TABLE links DROP COLUMN label;
             ALTER TABLE links DROP COLUMN color; PRAGMA user_version = 6;",
        )
        .unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        db.execute_batch(
            "DROP TABLE duck; CREATE TABLE duck (x REAL NOT NULL, y REAL NOT NULL);
             INSERT INTO duck VALUES (3.0, 4.0); PRAGMA user_version = 5;",
        )
        .unwrap();
        let duck = Board::load(&path).unwrap().duck.unwrap();
        assert_eq!((duck.pos, duck.perched), (pos2(3.0, 4.0), true));
        db.execute_batch("DROP TABLE duck; PRAGMA user_version = 4;")
            .unwrap();
        assert_eq!(Board::load(&path).unwrap().duck, None);
        db.execute_batch("DROP TABLE lamp; UPDATE cards SET color = 2; PRAGMA user_version = 3;")
            .unwrap();
        b.lamp = None;
        assert_eq!(Board::load(&path).unwrap(), b);
        db.execute_batch("DROP TABLE attachments; PRAGMA user_version = 2;")
            .unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        db.execute_batch(
            "DROP TABLE board; DROP TABLE ink; ALTER TABLE cards DROP COLUMN font_size;
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(db);
        assert_eq!(Board::load(&path).unwrap(), b);
    }

    #[test]
    fn eraser_splits_lines_and_leaves_the_rest_alone() {
        let mut b = Board::default();
        let line = |y| Ink::new(vec![pos2(0.0, y), pos2(100.0, y)], Color32::RED, 2.0);
        b.ink = vec![
            line(0.0),
            line(50.0),
            Ink::new(vec![pos2(50.0, 5.0)], Color32::RED, 2.0),
        ];
        b.erase(pos2(50.0, 0.0), pos2(50.0, 0.0), 9.0);
        let ends: Vec<_> = b
            .ink
            .iter()
            .map(|i| (i.points[0].x.round(), i.points[1].x.round()))
            .collect();
        assert_eq!(ends, [(0.0, 40.0), (60.0, 100.0), (0.0, 100.0)]);
        // A quick swipe leaves no gaps.
        b.erase(pos2(-50.0, 0.0), pos2(150.0, 0.0), 9.0);
        assert_eq!(b.ink, [line(50.0)]);
    }

    #[test]
    fn bright_standard_colours_become_calmer_but_picked_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bright.board");
        let picked = Color32::from_rgb(255, 0, 200);
        let mut b = board(&[]);
        b.color = BRIGHT_CORK;
        b.cards[0].content = Content::Note {
            color: BRIGHT_COLORS[6],
        };
        b.cards[1].content = Content::Note { color: picked };
        b.save(&path).unwrap();
        let b = Board::load(&path).unwrap();
        assert_eq!(b.color, CORK);
        assert_eq!(
            b.cards[0].content,
            Content::Note {
                color: NOTE_COLORS[6]
            }
        );
        assert_eq!(b.cards[1].content, Content::Note { color: picked });
    }

    #[test]
    fn load_rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.board");
        assert!(Board::load(&path).is_err());
        assert!(!path.exists());
        std::fs::write(&path, "just some text, definitely not a database").unwrap();
        assert!(Board::load(&path).is_err());
    }

    #[test]
    fn links_ignore_duplicates_and_self() {
        let mut b = board(&[(1, 2)]);
        assert!(!b.link(1, 2) && !b.link(2, 1) && !b.link(1, 1));
        b.remove_cards(&HashSet::from([2]));
        assert!(b.links.is_empty());
    }

    #[test]
    fn collapsing_hides_the_branch_but_never_everything() {
        let mut b = board(&[(1, 2), (2, 3), (3, 1)]);
        b.cards[0].collapsed = true;
        assert_eq!(b.hidden(), HashSet::from([2, 3]));
        b.cards[1].collapsed = true;
        assert_eq!(b.hidden(), HashSet::from([2, 3]));
    }
}
