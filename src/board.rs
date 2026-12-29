//! The board itself: cards, the strings between them, and the `.board` file format.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use rusqlite::{Connection, OpenFlags, params};

pub type CardId = i64;
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// Marks a SQLite file as one of ours ("WBPL").
const APPLICATION_ID: i32 = 0x5742_504C;
const FORMAT_VERSION: i32 = 1;

/// White border around a photo, and the strip under it for the caption.
pub const PHOTO_BORDER: f32 = 8.0;
pub const PHOTO_CAPTION: f32 = 32.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Note { color: u8 },
    /// The original encoded file. Shared, so undo snapshots don't copy images.
    Image(Arc<Vec<u8>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: CardId,
    pub pos: Pos2,
    pub size: Vec2,
    pub text: String,
    pub collapsed: bool,
    pub content: Content,
}

impl Card {
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }

    /// Where strings attach.
    pub fn pin(&self) -> Pos2 {
        pos2(self.pos.x + self.size.x / 2.0, self.pos.y + 7.0)
    }
}

/// A string from a parent card to a child card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: CardId,
    pub to: CardId,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// Back to front.
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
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
        self.links.push(Link { from, to });
        true
    }

    pub fn remove_cards(&mut self, ids: &HashSet<CardId>) {
        self.cards.retain(|c| !ids.contains(&c.id));
        self.links
            .retain(|l| !ids.contains(&l.from) && !ids.contains(&l.to));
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

    /// Raises cards to the front, keeping their relative order.
    pub fn raise(&mut self, ids: &HashSet<CardId>) {
        self.cards.sort_by_key(|c| ids.contains(&c.id));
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
                color INTEGER NOT NULL, image BLOB
            );
            CREATE TABLE links (
                parent INTEGER NOT NULL REFERENCES cards(id),
                child INTEGER NOT NULL REFERENCES cards(id),
                PRIMARY KEY (parent, child)
            );",
        )?;
        for (z, c) in self.cards.iter().enumerate() {
            let (color, image) = match &c.content {
                Content::Note { color } => (*color, None),
                Content::Image(data) => (0, Some(data.as_slice())),
            };
            tx.execute(
                "INSERT INTO cards VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    c.id, z as i64, c.pos.x, c.pos.y, c.size.x, c.size.y, c.text, c.collapsed,
                    color, image
                ],
            )?;
        }
        for l in &self.links {
            tx.execute("INSERT INTO links VALUES (?1, ?2)", params![l.from, l.to])?;
        }
        tx.commit()?;
        db.close().map_err(|(_, e)| e)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, Error> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let pragma = |name: &str| db.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i32>(0));
        if pragma("application_id")? != APPLICATION_ID {
            return Err("this is not a whiteboard file".into());
        }
        if pragma("user_version")? > FORMAT_VERSION {
            return Err("this board was made with a newer version of the app".into());
        }
        let cards = db
            .prepare("SELECT id, x, y, w, h, text, collapsed, color, image FROM cards ORDER BY z")?
            .query_map([], |r| {
                let image: Option<Vec<u8>> = r.get(8)?;
                Ok(Card {
                    id: r.get(0)?,
                    pos: pos2(r.get(1)?, r.get(2)?),
                    size: vec2(r.get(3)?, r.get(4)?),
                    text: r.get(5)?,
                    collapsed: r.get(6)?,
                    content: match image {
                        Some(data) => Content::Image(Arc::new(data)),
                        None => Content::Note { color: r.get(7)? },
                    },
                })
            })?
            .collect::<Result<_, _>>()?;
        let links = db
            .prepare("SELECT parent, child FROM links ORDER BY rowid")?
            .query_map([], |r| Ok(Link { from: r.get(0)?, to: r.get(1)? }))?
            .collect::<Result<_, _>>()?;
        Ok(Self { cards, links })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: CardId) -> Card {
        Card {
            id,
            pos: pos2(id as f32 * 10.5, -3.25),
            size: vec2(200.0, 120.0),
            text: format!("Kortti {id} äö"),
            collapsed: false,
            content: Content::Note { color: 2 },
        }
    }

    fn board(links: &[(CardId, CardId)]) -> Board {
        let mut b = Board { cards: (1..=4).map(note).collect(), links: vec![] };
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
        b.save(&path).unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        b.cards.swap(0, 2);
        b.save(&path).unwrap();
        assert_eq!(Board::load(&path).unwrap(), b);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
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
