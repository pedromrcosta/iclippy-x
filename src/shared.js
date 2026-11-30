// Helpers shared by both windows. Exposed on window.iclippy (no bundler).
(() => {
  const isMac = navigator.userAgent.includes("Mac");
  const ORDER = ["Control", "Alt", "Shift", "Super"];
  const MAC = { Control: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘" };
  const WIN = { Control: "Ctrl", Alt: "Alt", Shift: "Shift", Super: "Win" };
  const ALIASES = { Ctrl: "Control", Option: "Alt", Cmd: "Super", Command: "Super", Meta: "Super" };
  const KEYS = { Space: "Space", Enter: "↩", Escape: "Esc", Backquote: "`", Minus: "-", Equal: "=",
    BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'",
    Comma: ",", Period: ".", Slash: "/" };

  // "Alt+KeyV" → "⌥V" on macOS, "Alt+V" on Windows.
  function formatShortcut(shortcut) {
    const parts = shortcut.split("+");
    const key = parts.pop();
    const mods = parts.map((m) => ALIASES[m] || m)
      .sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b));
    const names = isMac ? MAC : WIN;
    const keyName = KEYS[key] || key.replace(/^Key/, "").replace(/^Digit/, "");
    const shown = mods.map((m) => names[m] || m);
    return isMac ? shown.join("") + keyName : [...shown, keyName].join("+");
  }

  // Builds a Tauri shortcut string from a keydown, or null for a lone modifier.
  function shortcutFromEvent(e) {
    if (["Shift", "Control", "Alt", "Meta", "OS"].includes(e.key)) return null;
    const mods = [];
    if (e.ctrlKey) mods.push("Control");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Super");
    return { shortcut: [...mods, e.code].join("+"), hasModifier: mods.length > 0 };
  }

  window.iclippy = { isMac, formatShortcut, shortcutFromEvent };
})();
