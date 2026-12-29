//! Reading images from files, drops and the clipboard.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use eframe::egui::ColorImage;
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::board::Error;

pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Textures are scaled down to this; the board file keeps the full original.
const MAX_TEXTURE_SIDE: u32 = 2048;

/// Decodes an image the right way up (phones store rotation separately).
pub fn decode(data: &[u8]) -> Result<ColorImage, Error> {
    let mut decoder = ImageReader::new(Cursor::new(data))
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    if img.width().max(img.height()) > MAX_TEXTURE_SIDE {
        img = img.thumbnail(MAX_TEXTURE_SIDE, MAX_TEXTURE_SIDE);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

pub fn encode_png(img: &ColorImage) -> Result<Vec<u8>, Error> {
    let bytes = img
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let rgba = image::RgbaImage::from_raw(
        img.resolution()[0] as u32,
        img.resolution()[1] as u32,
        bytes,
    )
    .ok_or("the clipboard image is incomplete")?;
    let mut out = Cursor::new(Vec::new());
    rgba.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// The file extension and bytes to export. Formats other tools rarely read become PNG;
/// anything else, readable or not, is passed through untouched.
pub fn for_export(data: &[u8]) -> (&'static str, Vec<u8>) {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    match image::guess_format(data) {
        Ok(Png) => ("png", data.to_vec()),
        Ok(Jpeg) => ("jpg", data.to_vec()),
        Ok(Gif) => ("gif", data.to_vec()),
        Ok(WebP) => ("webp", data.to_vec()),
        _ => match decode(data).and_then(|img| encode_png(&img)) {
            Ok(png) => ("png", png),
            Err(_) => ("bin", data.to_vec()),
        },
    }
}

/// Whether a file is a picture, going by its name.
pub fn is_image(path: &Path) -> bool {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    path.is_file() && ending.is_some_and(|e| EXTENSIONS.contains(&e.as_str()))
}

/// File managers put copied files on the clipboard as text. Returns the
/// paths if they are all the text contains.
pub fn paths_in_text(text: &str) -> Option<Vec<PathBuf>> {
    let paths: Vec<PathBuf> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|line| match line.strip_prefix("file://") {
            Some(uri) => {
                let path = percent_decode(uri);
                // Windows file links look like file:///C:/photo.png
                let path = if cfg!(windows) {
                    path.trim_start_matches('/')
                } else {
                    &path
                };
                PathBuf::from(path)
            }
            None => PathBuf::from(line),
        })
        .collect();
    // Only a file manager writes `file://`; other text may merely look like a path.
    let copied = text.trim_start().starts_with("file://");
    let usable = |p: &PathBuf| p.is_absolute() && p.exists() && (copied || is_image(p));
    (!paths.is_empty() && paths.iter().all(usable)).then_some(paths)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        if bytes[i] == b'%'
            && let (Some(hi), Some(lo)) = (hex(bytes.get(i + 1)), hex(bytes.get(i + 2)))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn png_round_trip() {
        let img = ColorImage::filled([5, 3], Color32::from_rgb(10, 200, 30));
        let back = decode(&encode_png(&img).unwrap()).unwrap();
        assert_eq!(
            (back.resolution(), back.pixels()),
            (img.resolution(), img.pixels())
        );
        assert!(decode(b"not an image").is_err());
    }

    #[test]
    fn recognises_copied_files_but_not_prose() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kuva ä.png");
        std::fs::write(&path, "").unwrap();
        let folder = dir.path().display().to_string().replace('\\', "/");
        let folder = folder.trim_start_matches('/');
        let uri = format!("file:///{folder}/kuva%20%C3%A4.png\r\n");
        assert_eq!(paths_in_text(&uri), Some(vec![path]));
        assert_eq!(paths_in_text("look at /tmp/nope.png"), None);
        assert_eq!(paths_in_text(""), None);
    }
}
