//! Fallback for other platforms (Linux): no cheap change counter, so the monitor
//! reads every tick and relies on hash dedupe; auto-paste is unavailable.

use std::sync::atomic::{AtomicI64, Ordering};

static TICK: AtomicI64 = AtomicI64::new(0);

pub fn change_count() -> i64 {
    TICK.fetch_add(1, Ordering::Relaxed)
}

pub fn should_ignore() -> bool {
    false
}

pub fn send_paste_keystroke() -> Result<(), String> {
    Err("auto-paste is not supported on this platform".into())
}

pub fn accessibility_trusted(_prompt: bool) -> bool {
    false
}

pub fn remember_foreground() -> Option<isize> {
    None
}

pub fn restore_foreground(_handle: Option<isize>) {}
