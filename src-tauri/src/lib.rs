//! iClippy X — 100% local clipboard history for macOS and Windows.
//!
//! No network code and no telemetry: the only outbound capability the webview
//! has is Tauri's own IPC (see the CSP in tauri.conf.json).

mod clipboard;
mod db;
#[cfg(target_os = "macos")]
mod mac_panel;
mod platform;
mod storage;

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use db::{ClipSummary, Database};
use storage::{DataLocation, Settings};

const PANEL: &str = "panel";
const SETTINGS: &str = "settings";
const LIST_LIMIT: usize = 300;
/// Time for the panel to disappear and focus to land back before ⌘V / Ctrl+V.
const PASTE_DELAY: Duration = Duration::from_millis(150);

struct AppState {
    db: Arc<Mutex<Database>>,
    settings: Arc<Mutex<Settings>>,
    location: DataLocation,
    /// Windows: the window that had focus before the panel opened.
    previous_foreground: Mutex<Option<isize>>,
}

type CmdResult<T> = Result<T, String>;

/// Diagnostic logging, compiled into debug builds only.
macro_rules! debug_log {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) {
            eprintln!("[iclippy] {}", format!($($arg)*));
        }
    };
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn list_clips(state: State<AppState>, query: String) -> CmdResult<Vec<ClipSummary>> {
    let db = state.db.lock().unwrap();
    db.summaries(Some(&query), LIST_LIMIT).map_err(err)
}

/// Image clips are fetched one at a time so the list itself stays small.
#[tauri::command]
fn clip_image(state: State<AppState>, id: i64) -> CmdResult<Option<String>> {
    let clip = state.db.lock().unwrap().get(id).map_err(err)?;
    Ok(clip.and_then(|c| c.image).map(|png| {
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    }))
}

#[tauri::command]
fn paste_clip(app: AppHandle, state: State<AppState>, id: i64) -> CmdResult<()> {
    let clip = state
        .db
        .lock()
        .unwrap()
        .get(id)
        .map_err(err)?
        .ok_or("That clip no longer exists")?;
    clipboard::write(&clip)?;

    let auto_paste = state.settings.lock().unwrap().auto_paste;
    hide_panel(&app);

    if auto_paste && platform::accessibility_trusted(false) {
        let app = app.clone();
        thread::spawn(move || {
            thread::sleep(PASTE_DELAY);
            let _ = app.run_on_main_thread(|| {
                if let Err(e) = platform::send_paste_keystroke() {
                    eprintln!("iClippy: auto-paste failed: {e}");
                }
            });
        });
    }
    Ok(())
}

#[tauri::command]
fn delete_clip(state: State<AppState>, id: i64) -> CmdResult<()> {
    state.db.lock().unwrap().delete(id).map_err(err)
}

#[tauri::command]
fn clear_history(app: AppHandle, state: State<AppState>) -> CmdResult<()> {
    state.db.lock().unwrap().clear().map_err(err)?;
    let _ = app.emit_to(PANEL, "history-changed", ());
    Ok(())
}

#[tauri::command]
fn close_panel(app: AppHandle) {
    hide_panel(&app);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsView {
    settings: Settings,
    launch_at_login: bool,
    accessibility_trusted: bool,
    platform: &'static str,
    data_dir: String,
    portable: bool,
    clip_count: usize,
}

#[tauri::command]
fn get_settings(app: AppHandle, state: State<AppState>) -> CmdResult<SettingsView> {
    Ok(SettingsView {
        settings: state.settings.lock().unwrap().clone(),
        launch_at_login: app.autolaunch().is_enabled().unwrap_or(false),
        accessibility_trusted: platform::accessibility_trusted(false),
        platform: std::env::consts::OS,
        data_dir: state.location.dir.display().to_string(),
        portable: state.location.portable,
        clip_count: state.db.lock().unwrap().count().map_err(err)?,
    })
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<AppState>,
    settings: Settings,
) -> CmdResult<Settings> {
    let mut new = settings;
    new.history_limit = new.history_limit.max(storage::MIN_HISTORY);
    let old = state.settings.lock().unwrap().clone();

    if let Err(e) = register_shortcut(&app, &new.shortcut) {
        let _ = register_shortcut(&app, &old.shortcut);
        return Err(e);
    }
    new.save(&state.location.settings_path()).map_err(err)?;
    state.db.lock().unwrap().trim(new.history_limit).map_err(err)?;
    *state.settings.lock().unwrap() = new.clone();
    Ok(new)
}

#[tauri::command]
fn set_launch_at_login(app: AppHandle, enabled: bool) -> CmdResult<bool> {
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable().map_err(err)?;
    } else {
        autolaunch.disable().map_err(err)?;
    }
    autolaunch.is_enabled().map_err(err)
}

/// macOS: shows the system "allow Accessibility" prompt. Windows: always true.
#[tauri::command]
fn request_accessibility() -> bool {
    platform::accessibility_trusted(true)
}

/// While recording a new shortcut, the current one must not fire.
#[tauri::command]
fn suspend_shortcut(app: AppHandle) -> CmdResult<()> {
    app.global_shortcut().unregister_all().map_err(err)
}

#[tauri::command]
fn resume_shortcut(app: AppHandle, state: State<AppState>) -> CmdResult<()> {
    let shortcut = state.settings.lock().unwrap().shortcut.clone();
    register_shortcut(&app, &shortcut)
}

#[tauri::command]
fn reveal_data_dir(state: State<AppState>) -> CmdResult<()> {
    let dir = &state.location.dir;
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    Command::new(opener).arg(dir).spawn().map_err(err)?;
    Ok(())
}

// ---------------------------------------------------------------- panel & shortcut

fn register_shortcut(app: &AppHandle, shortcut: &str) -> CmdResult<()> {
    let parsed: Shortcut = shortcut
        .parse()
        .map_err(|e| format!("“{shortcut}” is not a valid shortcut: {e}"))?;
    let manager = app.global_shortcut();
    manager.unregister_all().map_err(err)?;
    manager
        .on_shortcut(parsed, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                toggle_panel(app);
            }
        })
        .map_err(|e| format!("Could not register the shortcut (is another app using it?): {e}"))
}

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window(PANEL) else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        hide_panel(app);
    } else {
        show_panel(app, &panel);
    }
}

fn show_panel(app: &AppHandle, panel: &WebviewWindow) {
    *app.state::<AppState>().previous_foreground.lock().unwrap() = platform::remember_foreground();
    place_on_cursor_monitor(panel);
    // macOS: non-activating panel, so the app being pasted into keeps focus.
    #[cfg(target_os = "macos")]
    mac_panel::show_without_activating(panel);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = panel.show();
        let _ = panel.set_focus();
    }
    let _ = app.emit_to(PANEL, "panel-shown", ());
    debug_log!(
        "show_panel: visible={:?} focused={:?} pos={:?}",
        panel.is_visible(),
        panel.is_focused(),
        panel.outer_position()
    );
}

/// Hides the panel and hands focus back to the app the user was in.
/// (macOS never took focus away — the panel is non-activating.)
fn hide_panel(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window(PANEL) {
        let _ = panel.hide();
    }
    let previous = app.state::<AppState>().previous_foreground.lock().unwrap().take();
    platform::restore_foreground(previous);
}

/// Centres the panel (slightly above middle) on the screen the mouse is on.
fn place_on_cursor_monitor(panel: &WebviewWindow) {
    let monitor = panel
        .cursor_position()
        .ok()
        .and_then(|p| panel.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| panel.current_monitor().ok().flatten());
    let (Some(monitor), Ok(size)) = (monitor, panel.outer_size()) else {
        let _ = panel.center();
        return;
    };
    let origin = monitor.position();
    let screen = monitor.size();
    let x = origin.x + (screen.width as i32 - size.width as i32) / 2;
    let y = origin.y + (screen.height as i32 - size.height as i32) / 2 - (screen.height as i32 / 12);
    let _ = panel.set_position(PhysicalPosition::new(x, y));
}

fn show_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit_to(SETTINGS, "settings-shown", ());
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Clipboard History", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit iClippy", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &settings, &separator, &quit])?;

    let builder = TrayIconBuilder::with_id("main")
        .tooltip("iClippy")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(panel) = app.get_webview_window(PANEL) {
                    show_panel(app, &panel);
                }
            }
            "settings" => show_settings(app),
            "quit" => app.exit(0),
            _ => {}
        });

    // macOS: monochrome template icon that adapts to light/dark menu bars.
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(tauri::image::Image::from_bytes(include_bytes!(
        "../icons/tray-template.png"
    ))?);
    #[cfg(not(target_os = "macos"))]
    let builder = match app.default_window_icon() {
        Some(icon) => builder.icon(icon.clone()),
        None => builder,
    };

    builder.build(app)?;
    Ok(())
}

// ---------------------------------------------------------------- entry point

pub fn run() {
    tauri::Builder::default()
        // Launching a second copy just opens the history of the running one
        // (or its settings, with `--settings`).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--settings") {
                show_settings(app);
            } else if let Some(panel) = app.get_webview_window(PANEL) {
                show_panel(app, &panel);
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let exe = std::env::current_exe()?;
            let location = storage::resolve(&exe, &app.path().data_dir()?);
            std::fs::create_dir_all(&location.dir)?;

            let db = Arc::new(Mutex::new(Database::open(&location.db_path())?));
            let mut settings = Settings::load(&location.settings_path());
            if let Err(e) = register_shortcut(app.handle(), &settings.shortcut) {
                eprintln!("iClippy: {e}; falling back to the default shortcut");
                settings.shortcut = Settings::default().shortcut;
                let _ = register_shortcut(app.handle(), &settings.shortcut);
            }
            let settings = Arc::new(Mutex::new(settings));

            let limit = settings.clone();
            let handle = app.handle().clone();
            clipboard::spawn_monitor(
                db.clone(),
                move || limit.lock().unwrap().history_limit,
                move || {
                    let _ = handle.emit_to(PANEL, "history-changed", ());
                },
            );

            app.manage(AppState {
                db,
                settings,
                location,
                previous_foreground: Mutex::new(None),
            });
            build_tray(app.handle())?;
            #[cfg(target_os = "macos")]
            if let Some(panel) = app.get_webview_window(PANEL) {
                mac_panel::convert(&panel);
            }
            if std::env::args().any(|a| a == "--settings") {
                show_settings(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::Focused(_) | WindowEvent::CloseRequested { .. }) {
                debug_log!("window {} event {:?}", window.label(), event);
            }
            match event {
            // Windows are reused: closing just hides them.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            // Clicking anywhere else dismisses the panel, like a popover.
            WindowEvent::Focused(false) if window.label() == PANEL => {
                let _ = window.hide();
            }
            _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_clips,
            clip_image,
            paste_clip,
            delete_clip,
            clear_history,
            close_panel,
            get_settings,
            update_settings,
            set_launch_at_login,
            request_accessibility,
            suspend_shortcut,
            resume_shortcut,
            reveal_data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running iClippy");
}
