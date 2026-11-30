//! Clipboard capture (background polling thread) and write-back.
//!
//! Neither macOS nor a portable Windows build gets a reliable push notification
//! here, so a thread checks the OS change counter every 300 ms — a single
//! integer read — and only touches clipboard contents when it moves.

use std::borrow::Cow;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use arboard::{Clipboard, ImageData};
use image::{ImageFormat, RgbaImage};

use crate::db::{self, Clip, Database, Kind};
use crate::platform;

const POLL_INTERVAL: Duration = Duration::from_millis(300);
/// Screenshots of very large displays are kept; anything beyond this is skipped.
const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum Capture {
    Text(String),
    Image(Vec<u8>),
}

impl Capture {
    pub fn hash(&self) -> String {
        match self {
            Capture::Text(t) => db::sha256_hex(t.as_bytes()),
            Capture::Image(png) => db::sha256_hex(png),
        }
    }

    pub fn store(&self, db: &Database, history_limit: usize) -> db::Result<()> {
        let hash = self.hash();
        match self {
            Capture::Text(t) => db.record(Kind::Text, Some(t), None, &hash, db::now())?,
            Capture::Image(png) => db.record(Kind::Image, None, Some(png), &hash, db::now())?,
        }
        db.trim(history_limit)
    }
}

/// Starts the monitor. `on_change` runs after each newly stored clip.
pub fn spawn_monitor(
    db: Arc<Mutex<Database>>,
    history_limit: impl Fn() -> usize + Send + 'static,
    on_change: impl Fn() + Send + 'static,
) {
    thread::Builder::new()
        .name("clipboard-monitor".into())
        .spawn(move || {
            let mut clipboard = match Clipboard::new() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("iClippy: clipboard unavailable, history disabled: {e}");
                    return;
                }
            };
            let mut last_count = platform::change_count();
            let mut last_hash = String::new();
            loop {
                thread::sleep(POLL_INTERVAL);
                let count = platform::change_count();
                if count == last_count {
                    continue;
                }
                last_count = count;
                if platform::should_ignore() {
                    continue;
                }
                let Some(capture) = read(&mut clipboard) else {
                    continue;
                };
                let hash = capture.hash();
                if hash == last_hash {
                    continue;
                }
                last_hash = hash;
                let result = capture.store(&db.lock().unwrap(), history_limit());
                match result {
                    Ok(()) => on_change(),
                    Err(e) => eprintln!("iClippy: could not save clip: {e}"),
                }
            }
        })
        .expect("failed to start clipboard monitor");
}

/// Text wins over images (same rule as the Swift app); blank text is ignored.
pub fn read(clipboard: &mut Clipboard) -> Option<Capture> {
    if let Ok(text) = clipboard.get_text() {
        if !text.trim().is_empty() {
            return Some(Capture::Text(text));
        }
    }
    let image = clipboard.get_image().ok()?;
    if image.bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    encode_png(&image).map(Capture::Image)
}

pub fn encode_png(image: &ImageData) -> Option<Vec<u8>> {
    let rgba = RgbaImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.bytes.to_vec(),
    )?;
    let mut png = Vec::new();
    rgba.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).ok()?;
    Some(png)
}

pub fn decode_png(png: &[u8]) -> Option<ImageData<'static>> {
    let rgba = image::load_from_memory_with_format(png, ImageFormat::Png)
        .ok()?
        .into_rgba8();
    Some(ImageData {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        bytes: Cow::Owned(rgba.into_raw()),
    })
}

/// Puts a stored clip back on the system clipboard.
pub fn write(clip: &Clip) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| e.to_string())?;
    match clip.kind {
        Kind::Text => clipboard
            .set_text(clip.text.clone().unwrap_or_default())
            .map_err(|e| e.to_string()),
        Kind::Image => {
            let png = clip.image.as_deref().ok_or("image clip has no data")?;
            let image = decode_png(png).ok_or("stored image is not a valid PNG")?;
            clipboard.set_image(image).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip_preserves_pixels() {
        let original = ImageData {
            width: 2,
            height: 1,
            bytes: Cow::Owned(vec![255, 0, 0, 255, 0, 0, 255, 128]),
        };
        let png = encode_png(&original).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        let back = decode_png(&png).unwrap();
        assert_eq!((back.width, back.height), (2, 1));
        assert_eq!(back.bytes, original.bytes);
    }

    #[test]
    fn mismatched_dimensions_are_rejected() {
        let bad = ImageData {
            width: 10,
            height: 10,
            bytes: Cow::Owned(vec![0; 4]),
        };
        assert!(encode_png(&bad).is_none());
    }

    #[test]
    fn capture_store_dedupes_and_trims() {
        let db = Database::open_in_memory().unwrap();
        Capture::Text("a".into()).store(&db, 50).unwrap();
        Capture::Text("a".into()).store(&db, 50).unwrap();
        assert_eq!(db.count().unwrap(), 1);
        for i in 0..60 {
            Capture::Text(format!("clip {i}")).store(&db, 50).unwrap();
        }
        assert_eq!(db.count().unwrap(), 50);
    }
}
