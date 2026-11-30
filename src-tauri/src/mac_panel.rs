//! macOS: turn the history window into a non-activating `NSPanel`.
//!
//! A plain `NSWindow` (what Tauri creates) cannot appear over another app's
//! full-screen Space, and showing it activates iClippy, stealing focus from the
//! app the user wants to paste into. A non-activating panel — what Spotlight,
//! Raycast and the Swift iClippy use — avoids both: it takes keyboard input while
//! the previous app stays active, so ⌘V lands there without any focus juggling.
//!
//! Tauri has no API for this, so the window's class is swapped at runtime for an
//! `NSPanel` subclass (the same technique as the `tauri-nspanel` plugin). This is
//! safe because NSPanel adds no instance variables over NSWindow.

use std::sync::OnceLock;

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{msg_send, sel};
use tauri::WebviewWindow;

const STYLE_NONACTIVATING_PANEL: usize = 1 << 7;
const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
/// NSStatusWindowLevel: above normal and full-screen windows.
const STATUS_WINDOW_LEVEL: isize = 25;

/// Borderless panels refuse keyboard focus by default; the search field needs it.
extern "C-unwind" fn can_become_key(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::YES
}

fn panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let superclass = AnyClass::get(c"NSPanel").expect("AppKit provides NSPanel");
        let mut builder = ClassBuilder::new(c"IClippyHistoryPanel", superclass)
            .expect("class name IClippyHistoryPanel is unused");
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                can_become_key as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    })
}

fn ns_window(window: &WebviewWindow) -> Option<&AnyObject> {
    let ptr = window.ns_window().ok()?;
    // SAFETY: Tauri returns a valid NSWindow pointer that lives as long as `window`.
    unsafe { (ptr as *const AnyObject).as_ref() }
}

/// Call once from `setup` (which runs on the main thread), after the window exists.
pub fn convert(window: &WebviewWindow) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    unsafe {
        AnyObject::set_class(ns_window, panel_class());
        let mask: usize = msg_send![ns_window, styleMask];
        let _: () = msg_send![ns_window, setStyleMask: mask | STYLE_NONACTIVATING_PANEL];
        let behavior: usize = msg_send![ns_window, collectionBehavior];
        let wanted = behavior | CAN_JOIN_ALL_SPACES | FULL_SCREEN_AUXILIARY;
        let _: () = msg_send![ns_window, setCollectionBehavior: wanted];
        let _: () = msg_send![ns_window, setLevel: STATUS_WINDOW_LEVEL];
        let _: () = msg_send![ns_window, setFloatingPanel: Bool::YES];
        let _: () = msg_send![ns_window, setHidesOnDeactivate: Bool::NO];
    }
}

/// Shows the panel and gives it the keyboard without activating the app.
/// Safe to call from any thread: AppKit work is hopped onto the main thread
/// (callers include the single-instance plugin, which runs on a tokio worker).
pub fn show_without_activating(window: &WebviewWindow) {
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        if let Some(ns_window) = ns_window(&target) {
            unsafe {
                let _: () =
                    msg_send![ns_window, makeKeyAndOrderFront: std::ptr::null::<AnyObject>()];
            }
        }
    });
}
