//! The few things that differ per OS. Each module exposes the same functions:
//!
//! - `change_count()`        cheap counter that changes whenever the clipboard does
//! - `should_ignore()`       true for files and content marked private by password managers
//! - `send_paste_keystroke()` ⌘V / Ctrl+V into the focused app
//! - `accessibility_trusted(prompt)` whether keystrokes may be sent (macOS permission)
//! - `remember_foreground()` / `restore_foreground()` hand focus back after the panel closes

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(any(target_os = "macos", windows)))]
mod other;
#[cfg(not(any(target_os = "macos", windows)))]
pub use other::*;
