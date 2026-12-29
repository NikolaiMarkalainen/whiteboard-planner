//! Web addresses and files that notes point to.

use std::path::{Path, PathBuf};

use eframe::egui;

/// Kinds of file that open straight away. A board can come from someone else, so
/// anything that might be a program only has its folder shown.
const DOCUMENTS: [&str; 45] = [
    "pdf", "txt", "md", "csv", "tsv", "json", "xml", "yaml", "yml", "toml", "log", "rtf", "doc",
    "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "odp", "epub", "png", "jpg", "jpeg", "gif",
    "webp", "bmp", "svg", "tif", "tiff", "heic", "mp3", "wav", "ogg", "flac", "m4a", "mp4", "mkv",
    "mov", "webm", "avi", "psd", "zip", "board",
];

pub fn is_web(target: &str) -> bool {
    let lower = target.to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Where the web addresses are in some text, in bytes.
pub fn find(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut found = vec![];
    for word in text.split_whitespace() {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let lead = word.len() - word.trim_start_matches(['(', '<', '"', '\'']).len();
        let end = ['.', ',', ';', ':', '!', '?', ')', '>', '"', '\''];
        let address = word[lead..].trim_end_matches(end);
        let rest = ["https://", "http://", "www."]
            .iter()
            .find_map(|p| address.strip_prefix(p));
        if rest.is_some_and(|r| !r.is_empty()) {
            found.push(start + lead..start + lead + address.len());
        }
    }
    found
}

/// Completes an address typed without the `https://`.
pub fn address(typed: &str) -> String {
    let typed = typed.trim();
    match is_web(typed) || Path::new(typed).is_absolute() {
        true => typed.to_owned(),
        false => format!("https://{typed}"),
    }
}

/// A short name to show for a web address or file.
pub fn name(target: &str) -> String {
    if is_web(target) {
        let address = target.split_once("://").map_or(target, |(_, rest)| rest);
        let address = address.strip_prefix("www.").unwrap_or(address);
        return address.trim_end_matches('/').to_owned();
    }
    let file = Path::new(target).file_name();
    file.map_or(target.to_owned(), |f| f.to_string_lossy().into_owned())
}

/// The file, or one with the same name next to the board in case both have moved.
fn locate(target: &str, board: Option<&Path>) -> Option<PathBuf> {
    let path = PathBuf::from(target);
    let beside = board?.parent()?.join(path.file_name()?);
    [path, beside].into_iter().find(|p| p.exists())
}

fn is_document(path: &Path) -> bool {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    path.is_file() && ending.is_some_and(|e| DOCUMENTS.contains(&e.as_str()))
}

/// Opens a web address or file with the program the system uses for it. Returns
/// something to tell the user, if there is anything to tell.
pub fn open(ctx: &egui::Context, target: &str, board: Option<&Path>) -> Option<String> {
    if is_web(target) {
        ctx.open_url(egui::OpenUrl::new_tab(target));
        return None;
    }
    // Merely looking for a file on a network share would contact that computer.
    if target.starts_with(r"\\") || target.starts_with("//") {
        return Some(format!(
            "{target} is on another computer, so it wasn't opened"
        ));
    }
    let Some(path) = locate(target, board) else {
        return Some(format!("Couldn't find {target}"));
    };
    let (path, note) = match path.is_dir() || is_document(&path) {
        true => (path, None),
        false => {
            let note = format!("{} might be a program, so here is its folder", name(target));
            (path.parent()?.to_owned(), Some(note))
        }
    };
    match open::that_detached(&path) {
        Ok(()) => note,
        Err(e) => Some(format!("Couldn't open {}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_web_addresses_in_text() {
        let text = "Näe (https://example.com/a_(b)?x=1), www.test.fi. Not http:// or awww.no";
        let found: Vec<&str> = find(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://example.com/a_(b)?x=1", "www.test.fi"]);
    }

    #[test]
    fn names_and_addresses() {
        assert_eq!(name("https://www.example.com/plan/"), "example.com/plan");
        assert_eq!(name("/home/me/Plan v2.pdf"), "Plan v2.pdf");
        assert_eq!(address(" example.com "), "https://example.com");
        assert_eq!(address("HTTP://example.com"), "HTTP://example.com");
    }

    #[test]
    fn only_documents_open_directly_and_moved_files_are_found_by_the_board() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["plan.PDF", "game.exe", "run.sh", "plain"] {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        let documents = ["plan.PDF", "game.exe", "run.sh", "plain"]
            .map(|file| is_document(&dir.path().join(file)));
        assert_eq!(documents, [true, false, false, false]);
        let board = dir.path().join("x.board");
        let found = locate("/gone/plan.PDF", Some(&board));
        assert_eq!(found, Some(dir.path().join("plan.PDF")));
        assert_eq!(locate("/gone/other.pdf", Some(&board)), None);
    }
}
