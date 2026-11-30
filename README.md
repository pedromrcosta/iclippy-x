# iClippy X

[![CI](https://github.com/pedromrcosta/iclippy-x/actions/workflows/ci.yml/badge.svg)](https://github.com/pedromrcosta/iclippy-x/actions/workflows/ci.yml)

A **100% local** clipboard history manager for **macOS and Windows**, in the spirit of
[Ditto](https://sabrogden.github.io/Ditto/). Built with [Tauri 2](https://tauri.app): Rust does
the work, the UI is plain HTML/CSS/JS with no npm runtime dependencies. No network, no telemetry.

## Download

Get the latest installers from **[Releases](https://github.com/pedromrcosta/iclippy-x/releases/latest)**:

| System | File |
|---|---|
| macOS 11+ (Apple Silicon and Intel) | `iClippy.X_<version>_universal.dmg` |
| Windows 10/11 — installer | `iClippy.X_<version>_x64-setup.exe` or `.msi` |
| Windows — portable, no install | `iClippyX-<version>-windows-portable.zip` |

The builds are not signed with a paid certificate, so the OS warns on first launch:

- **macOS:** drag iClippy X to Applications, then right-click it → **Open** → **Open**
  (or System Settings → Privacy & Security → **Open Anyway**). For auto-paste, allow it under
  Privacy & Security → **Accessibility**.
- **Windows:** on the SmartScreen dialog click **More info** → **Run anyway**.

## Features

- 📋 Records text and images; ignores file copies
- 🔒 Never records content that password managers mark as private
  (`org.nspasteboard.ConcealedType` on macOS, `ExcludeClipboardContentFromMonitorProcessing` on Windows)
- ⚡ Global shortcut **⌥V / Alt+V** (configurable) opens a floating, searchable panel
- ⌨️ ↑↓ navigate · ↩ paste · ⌘/Ctrl+1–9 quick paste · ⌘/Ctrl+D delete · Esc close
- 🎯 Auto-paste into the app you were in (macOS needs Accessibility permission)
- 🚫 No duplicates — re-copying moves a clip to the top
- 💾 **Same SQLite schema as the Swift app** — the `iclippy.sqlite` file works with either
- 💼 **Portable mode** (like Ditto): put an empty `portable.txt` next to the app and data is
  kept in `iClippyData/` beside it — app + history on a USB stick
- 🛡️ No network: no HTTP/fs/shell plugins and a strict CSP (`connect-src` is Tauri IPC only)

## Where data lives

| Mode | macOS | Windows |
|---|---|---|
| Normal | `~/Library/Application Support/iClippy/` | `%APPDATA%\iClippy\` |
| Portable | `iClippyData/` next to `iClippy X.app` | `iClippyData\` next to `iClippy X.exe` |

The database schema is shared with the earlier macOS-only Swift iClippy, so an existing
`iclippy.sqlite` keeps working. Run only one of the two at a time — both would record every copy.

## Build

Requirements: Rust (stable), Node 18+; Windows additionally needs the MSVC build tools.
WebView2 ships with Windows 10/11.

```bash
npm install
npm test                         # Rust unit tests
npm run build                    # installers for the current OS
npx tauri build --bundles app    # macOS: just the .app
npx tauri dev                    # run in development
```

Outputs land in `src-tauri/target/release/bundle/`. On Windows, the bare
`src-tauri/target/release/iclippy-x.exe` plus a `portable.txt` is the portable build.

## Releasing

`ci.yml` runs the tests on macOS and Windows for every push. To publish a version:

```bash
# bump "version" in package.json, src-tauri/tauri.conf.json and src-tauri/Cargo.toml, then:
git tag v1.0.1 && git push origin v1.0.1
```

`release.yml` ([tauri-action](https://github.com/tauri-apps/tauri-action)) builds the universal
`.dmg`, the Windows NSIS `.exe` + `.msi` and the portable `.zip`, and attaches them to a
**draft** release — check the assets, then publish it.

Handy: `iClippy X --settings` opens the settings window of the running instance.

## How it works

```
src-tauri/src/
├── lib.rs          app wiring: commands, global shortcut, tray, panel show/hide
├── db.rs           SQLite store (schema identical to the Swift app)
├── clipboard.rs    300 ms change-counter poll, capture, PNG encode, write-back
├── storage.rs      normal vs portable data dir, settings.json
├── mac_panel.rs    macOS: swaps the window to a non-activating NSPanel
└── platform/       per-OS: change counter, privacy filters, ⌘V/Ctrl+V, focus
src/                panel (index.html) and settings UI — no framework, no bundler
```

**macOS panel:** a plain Tauri window can't appear over full-screen apps and steals focus
from the app you're pasting into. `mac_panel.rs` turns it into a non-activating `NSPanel`
(like Spotlight, Raycast and the Swift iClippy) so the previous app keeps focus.

**Windows focus:** the foreground window is remembered when the panel opens and restored
before `Ctrl+V` is sent with `SendInput`.

## License

[MIT](LICENSE) © 2026 Pedro Costa
