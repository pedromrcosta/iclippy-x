const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { isMac, formatShortcut, shortcutFromEvent } = window.iclippy;

const $ = (id) => document.getElementById(id);
let view = null;
let recording = false;

function render() {
  const s = view.settings;
  $("shortcut").textContent = recording ? "Press keys…" : formatShortcut(s.shortcut);
  $("shortcut").classList.toggle("recording", recording);

  $("auto-paste").checked = s.autoPaste;
  $("paste-hint").textContent = s.autoPaste
    ? `After you pick a clip, iClippy presses ${isMac ? "⌘V" : "Ctrl+V"} for you.`
    : `Clips are only copied; paste them yourself with ${isMac ? "⌘V" : "Ctrl+V"}.`;

  const needsAccess = isMac && s.autoPaste;
  $("accessibility-row").hidden = !needsAccess;
  $("accessibility-status").textContent = view.accessibilityTrusted
    ? "✓ Accessibility permission granted"
    : "⚠ Needs Accessibility permission to paste";
  $("accessibility-status").className = view.accessibilityTrusted ? "status-ok" : "status-warn";
  $("accessibility").hidden = view.accessibilityTrusted;

  $("launch").checked = view.launchAtLogin;
  $("limit").value = String(s.historyLimit);
  $("clip-count").textContent = `${view.clipCount} ${view.clipCount === 1 ? "clip" : "clips"} stored`;

  $("data-dir").textContent = view.dataDir;
  $("portable").hidden = !view.portable;
  $("portable-hint").textContent = view.portable
    ? "Portable mode: data lives next to the app."
    : "Tip: put an empty portable.txt next to the app to keep data beside it (USB-stick mode).";
}

function showShortcutError(message) {
  $("shortcut-error").textContent = message || "";
  $("shortcut-error").hidden = !message;
}

async function load() {
  view = await invoke("get_settings");
  render();
}

async function save(changes) {
  try {
    view.settings = await invoke("update_settings", { settings: { ...view.settings, ...changes } });
    showShortcutError(null);
  } catch (e) {
    showShortcutError(String(e));
  }
  render();
}

// ---- shortcut recorder
async function startRecording() {
  recording = true;
  showShortcutError(null);
  render();
  await invoke("suspend_shortcut");
}

async function stopRecording(shortcut) {
  recording = false;
  if (shortcut) await save({ shortcut });
  await invoke("resume_shortcut").catch((e) => showShortcutError(String(e)));
  render();
}

$("shortcut").addEventListener("click", () => (recording ? stopRecording(null) : startRecording()));

document.addEventListener("keydown", (e) => {
  if (!recording) return;
  e.preventDefault();
  if (e.key === "Escape") return stopRecording(null);
  const result = shortcutFromEvent(e);
  if (!result) return; // lone modifier: keep waiting
  if (!result.hasModifier) {
    showShortcutError("Use at least one modifier key (⌥/Alt, ⌃/Ctrl, ⇧/Shift or ⌘/Win).");
    return;
  }
  stopRecording(result.shortcut);
});

window.addEventListener("blur", () => {
  if (recording) stopRecording(null);
});

// ---- behaviour
$("auto-paste").addEventListener("change", async (e) => {
  await save({ autoPaste: e.target.checked });
  if (e.target.checked && isMac && !view.accessibilityTrusted) {
    view.accessibilityTrusted = await invoke("request_accessibility");
    render();
  }
});

$("accessibility").addEventListener("click", async () => {
  view.accessibilityTrusted = await invoke("request_accessibility");
  render();
});

$("launch").addEventListener("change", async (e) => {
  try {
    view.launchAtLogin = await invoke("set_launch_at_login", { enabled: e.target.checked });
  } catch (err) {
    e.target.title = `Couldn't update the login item: ${err}`;
  }
  render();
});

$("limit").addEventListener("change", (e) => save({ historyLimit: Number(e.target.value) }));

// ---- clear history: two clicks, no dialog needed
let disarm;
$("clear").addEventListener("click", async (e) => {
  const button = e.currentTarget;
  if (!button.classList.contains("armed")) {
    button.classList.add("armed");
    button.textContent = "Click again to delete all";
    disarm = setTimeout(() => {
      button.classList.remove("armed");
      button.textContent = "Clear History…";
    }, 4000);
    return;
  }
  clearTimeout(disarm);
  button.classList.remove("armed");
  button.textContent = "Clear History…";
  await invoke("clear_history");
  await load();
});

$("reveal").addEventListener("click", () => invoke("reveal_data_dir"));

// Coming back from System Settings → refresh the permission status.
window.addEventListener("focus", () => {
  if (!recording) load();
});
listen("settings-shown", load);
load();
