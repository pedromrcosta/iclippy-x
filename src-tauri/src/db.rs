//! SQLite history store.
//!
//! The schema is identical to the Swift (macOS-only) iClippy, so the same
//! `iclippy.sqlite` file can be opened by either app and copied between machines.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub type Result<T> = rusqlite::Result<T>;

/// Characters of text shown in the history list (the full text is kept in the DB).
const PREVIEW_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Image => "image",
        }
    }

    fn parse(s: &str) -> Kind {
        if s == "image" {
            Kind::Image
        } else {
            Kind::Text
        }
    }
}

/// Lightweight row for the history list — never carries image bytes.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSummary {
    pub id: i64,
    pub kind: Kind,
    pub preview: String,
    pub created_at: f64,
    pub last_used_at: f64,
}

/// A full clip, loaded only when it is pasted or its image is displayed.
#[derive(Debug, Clone)]
pub struct Clip {
    pub kind: Kind,
    pub text: Option<String>,
    pub image: Option<Vec<u8>>,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // Another process (e.g. the Swift app) may hold the file briefly.
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS clips (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                kind         TEXT NOT NULL,
                content      TEXT,
                image        BLOB,
                hash         TEXT NOT NULL UNIQUE,
                created_at   REAL NOT NULL,
                last_used_at REAL NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clips_last_used ON clips(last_used_at DESC);",
        )?;
        Ok(Self { conn })
    }

    /// Inserts a clip, or bumps `last_used_at` if identical content already exists.
    pub fn record(
        &self,
        kind: Kind,
        text: Option<&str>,
        image: Option<&[u8]>,
        hash: &str,
        at: f64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO clips (kind, content, image, hash, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at",
            params![kind.as_str(), text, image, hash, at],
        )?;
        Ok(())
    }

    /// Most recently used first. `query` filters text clips by substring
    /// (case-insensitive for ASCII; `%`, `_` and `\` are matched literally).
    pub fn summaries(&self, query: Option<&str>, limit: usize) -> Result<Vec<ClipSummary>> {
        // substr() keeps huge clips from being loaded just to show a preview.
        let base = "SELECT id, kind, substr(content, 1, 2000), created_at, last_used_at FROM clips";
        let map = |row: &rusqlite::Row| -> Result<ClipSummary> {
            let kind = Kind::parse(&row.get::<_, String>(1)?);
            let content: Option<String> = row.get(2)?;
            Ok(ClipSummary {
                id: row.get(0)?,
                kind,
                preview: match kind {
                    Kind::Text => preview(content.as_deref().unwrap_or("")),
                    Kind::Image => "Image".to_string(),
                },
                created_at: row.get(3)?,
                last_used_at: row.get(4)?,
            })
        };
        let limit = limit as i64;
        match query.filter(|q| !q.is_empty()) {
            Some(q) => {
                let sql = format!(
                    "{base} WHERE kind = 'text' AND content LIKE ?1 ESCAPE '\\'
                     ORDER BY last_used_at DESC LIMIT ?2"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let pattern = format!("%{}%", escape_like(q));
                let rows = stmt.query_map(params![pattern, limit], map)?;
                rows.collect()
            }
            None => {
                let sql = format!("{base} ORDER BY last_used_at DESC LIMIT ?1");
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit], map)?;
                rows.collect()
            }
        }
    }

    pub fn get(&self, id: i64) -> Result<Option<Clip>> {
        self.conn
            .query_row(
                "SELECT kind, content, image FROM clips WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Clip {
                        kind: Kind::parse(&row.get::<_, String>(0)?),
                        text: row.get(1)?,
                        image: row.get(2)?,
                    })
                },
            )
            .optional()
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM clips WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.execute("DELETE FROM clips", [])?;
        Ok(())
    }

    /// Keeps only the `limit` most recently used clips.
    pub fn trim(&self, limit: usize) -> Result<()> {
        self.conn.execute(
            "DELETE FROM clips WHERE id IN
               (SELECT id FROM clips ORDER BY last_used_at DESC LIMIT -1 OFFSET ?1)",
            params![limit as i64],
        )?;
        Ok(())
    }

    pub fn count(&self) -> Result<usize> {
        self.conn
            .query_row("SELECT COUNT(*) FROM clips", [], |r| r.get::<_, i64>(0))
            .map(|n| n as usize)
    }
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or_default()
}

/// Lowercase hex SHA-256 — the same dedupe key the Swift app uses for text.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut out: String = trimmed.chars().take(PREVIEW_CHARS).collect();
    if trimmed.chars().nth(PREVIEW_CHARS).is_some() {
        out.push('…');
    }
    out
}

fn escape_like(query: &str) -> String {
    query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(db: &Database, s: &str, hash: &str, at: f64) {
        db.record(Kind::Text, Some(s), None, hash, at).unwrap();
    }

    #[test]
    fn records_and_reads_back_text() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "hello world", "h1", 1.0);
        let items = db.summaries(None, 300).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, Kind::Text);
        assert_eq!(items[0].preview, "hello world");
    }

    #[test]
    fn duplicate_is_stored_once_and_bumped_to_top() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "first", "h1", 1.0);
        text(&db, "second", "h2", 2.0);
        text(&db, "first", "h1", 3.0);
        let items = db.summaries(None, 300).unwrap();
        let previews: Vec<_> = items.iter().map(|i| i.preview.as_str()).collect();
        assert_eq!(previews, ["first", "second"]);
    }

    #[test]
    fn search_is_substring_and_case_insensitive() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "Deploy the orders-service", "h1", 1.0);
        text(&db, "groceries: milk, eggs", "h2", 2.0);
        assert_eq!(db.summaries(Some("orders"), 300).unwrap().len(), 1);
        assert_eq!(db.summaries(Some("ORDERS"), 300).unwrap().len(), 1);
        assert!(db.summaries(Some("nomatch"), 300).unwrap().is_empty());
    }

    #[test]
    fn like_wildcards_are_literal() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "100% done", "h1", 1.0);
        text(&db, "100 percent done", "h2", 2.0);
        let items = db.summaries(Some("100%"), 300).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].preview, "100% done");
    }

    #[test]
    fn image_round_trips_without_appearing_in_summaries() {
        let db = Database::open_in_memory().unwrap();
        let png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        db.record(Kind::Image, None, Some(&png), "img", 1.0).unwrap();
        let summary = &db.summaries(None, 300).unwrap()[0];
        assert_eq!(summary.kind, Kind::Image);
        let clip = db.get(summary.id).unwrap().unwrap();
        assert_eq!(clip.image.as_deref(), Some(png.as_slice()));
    }

    #[test]
    fn delete_removes_one_clip() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "keep", "h1", 1.0);
        text(&db, "remove", "h2", 2.0);
        let id = db.summaries(None, 300).unwrap()[0].id;
        db.delete(id).unwrap();
        let items = db.summaries(None, 300).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].preview, "keep");
    }

    #[test]
    fn clear_empties_history() {
        let db = Database::open_in_memory().unwrap();
        text(&db, "a", "h1", 1.0);
        text(&db, "b", "h2", 2.0);
        db.clear().unwrap();
        assert_eq!(db.count().unwrap(), 0);
    }

    #[test]
    fn trim_keeps_most_recent() {
        let db = Database::open_in_memory().unwrap();
        for i in 0..10 {
            text(&db, &format!("clip {i}"), &format!("h{i}"), i as f64);
        }
        db.trim(3).unwrap();
        let previews: Vec<_> = db
            .summaries(None, 300)
            .unwrap()
            .into_iter()
            .map(|i| i.preview)
            .collect();
        assert_eq!(previews, ["clip 9", "clip 8", "clip 7"]);
    }

    #[test]
    fn long_text_preview_is_truncated() {
        let db = Database::open_in_memory().unwrap();
        text(&db, &"x".repeat(1000), "h1", 1.0);
        let p = &db.summaries(None, 300).unwrap()[0].preview;
        assert_eq!(p.chars().count(), PREVIEW_CHARS + 1);
        assert!(p.ends_with('…'));
    }

    #[test]
    fn text_hash_matches_swift_app() {
        // Swift: SHA256.hash(data: Data("hello".utf8)) as lowercase hex.
        assert_eq!(
            sha256_hex(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn opens_file_created_with_swift_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("iclippy.sqlite");
        {
            let db = Database::open(&path).unwrap();
            text(&db, "persisted", "h1", 1.0);
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(db.summaries(None, 300).unwrap()[0].preview, "persisted");
    }
}
