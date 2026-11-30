//! Where data lives, and the persisted settings.
//!
//! Normal mode: `<OS data dir>/iClippy/` — `~/Library/Application Support/iClippy`
//! on macOS (the same folder the Swift app uses) and `%APPDATA%\iClippy` on Windows.
//!
//! Portable mode (like Ditto's): if a file named `portable.txt` sits next to the
//! executable (next to the `.app` on macOS), data goes in `iClippyData/` beside it,
//! so the app and its history can travel together on a USB stick.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const PORTABLE_MARKER: &str = "portable.txt";
pub const DB_FILE: &str = "iclippy.sqlite";
const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone)]
pub struct DataLocation {
    pub dir: PathBuf,
    pub portable: bool,
}

impl DataLocation {
    pub fn db_path(&self) -> PathBuf {
        self.dir.join(DB_FILE)
    }

    pub fn settings_path(&self) -> PathBuf {
        self.dir.join(SETTINGS_FILE)
    }
}

/// The folder the user sees the app in: the executable's folder, or on macOS
/// the folder containing `Something.app` rather than `Contents/MacOS`.
pub fn install_dir(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    if dir.ends_with("Contents/MacOS") {
        let bundle = dir.parent()?.parent()?;
        if bundle.extension().is_some_and(|e| e == "app") {
            return bundle.parent().map(Path::to_path_buf);
        }
    }
    Some(dir.to_path_buf())
}

pub fn resolve(exe: &Path, os_data_dir: &Path) -> DataLocation {
    if let Some(dir) = install_dir(exe) {
        if dir.join(PORTABLE_MARKER).is_file() {
            return DataLocation {
                dir: dir.join("iClippyData"),
                portable: true,
            };
        }
    }
    DataLocation {
        dir: os_data_dir.join("iClippy"),
        portable: false,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Global shortcut in Tauri syntax, e.g. `Alt+KeyV` (⌥V on macOS, Alt+V on Windows).
    pub shortcut: String,
    /// Paste into the previously focused app after picking a clip.
    pub auto_paste: bool,
    pub history_limit: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: "Alt+KeyV".into(),
            auto_paste: true,
            history_limit: 500,
        }
    }
}

pub const MIN_HISTORY: usize = 50;

impl Settings {
    /// Missing or unreadable file → defaults (never blocks startup).
    pub fn load(path: &Path) -> Self {
        let mut s: Settings = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        s.history_limit = s.history_limit.max(MIN_HISTORY);
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        // Write-then-rename so a crash can't leave a half-written file.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn install_dir_unwraps_mac_bundle() {
        let exe = Path::new("/Volumes/USB/iClippy X.app/Contents/MacOS/iclippy-x");
        assert_eq!(install_dir(exe).unwrap(), Path::new("/Volumes/USB"));
    }

    #[test]
    fn install_dir_plain_exe() {
        let exe = Path::new("/opt/iclippy/iclippy-x");
        assert_eq!(install_dir(exe).unwrap(), Path::new("/opt/iclippy"));
    }

    #[test]
    fn portable_marker_switches_data_dir() {
        let usb = tempfile::tempdir().unwrap();
        let exe = usb.path().join("iClippy X.exe");
        let system = Path::new("/system/data");

        let normal = resolve(&exe, system);
        assert!(!normal.portable);
        assert_eq!(normal.dir, system.join("iClippy"));

        fs::write(usb.path().join(PORTABLE_MARKER), "").unwrap();
        let portable = resolve(&exe, system);
        assert!(portable.portable);
        assert_eq!(portable.dir, usb.path().join("iClippyData"));
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());

        let s = Settings {
            shortcut: "Control+Shift+KeyC".into(),
            auto_paste: false,
            history_limit: 2000,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }

    #[test]
    fn settings_tolerate_partial_and_bad_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"historyLimit": 3}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.shortcut, "Alt+KeyV");
        assert_eq!(s.history_limit, MIN_HISTORY);

        fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn shortcut_strings_from_the_recorder_parse() {
        for s in ["Alt+KeyV", "Control+Shift+KeyC", "Super+Alt+Digit1", "Control+Space", "Alt+F5"] {
            assert!(s.parse::<Shortcut>().is_ok(), "{s} should parse");
        }
        assert!("Alt+NotAKey".parse::<Shortcut>().is_err());
    }
}
