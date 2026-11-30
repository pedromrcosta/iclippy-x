const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { isMac } = window.iclippy;

const search = document.getElementById("search");
const list = document.getElementById("list");
const empty = document.getElementById("empty");
const errorBox = document.getElementById("error");
const count = document.getElementById("count");

let items = [];
let selected = 0;
const images = new Map(); // id → data URL, so thumbnails load once

document.getElementById("hints").textContent = isMac
  ? "↩ paste · ⌘1–9 quick · ⌘D delete · esc close"
  : "Enter paste · Ctrl+1–9 quick · Ctrl+D delete · Esc close";

const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "short" });
function relative(seconds) {
  const diff = seconds - Date.now() / 1000;
  for (const [unit, size] of [["day", 86400], ["hour", 3600], ["minute", 60]]) {
    if (Math.abs(diff) >= size) return rtf.format(Math.round(diff / size), unit);
  }
  return rtf.format(0, "second");
}

function showError(e) {
  errorBox.textContent = String(e);
  errorBox.hidden = false;
  setTimeout(() => (errorBox.hidden = true), 5000);
}

async function refresh() {
  try {
    items = await invoke("list_clips", { query: search.value });
  } catch (e) {
    showError(e);
    return;
  }
  selected = Math.min(selected, Math.max(items.length - 1, 0));
  render();
}

function render() {
  list.replaceChildren(...items.map(row));
  empty.hidden = items.length > 0;
  empty.textContent = search.value ? "No matches" : "Nothing copied yet";
  count.textContent = `${items.length} ${items.length === 1 ? "item" : "items"}`;
  list.children[selected]?.scrollIntoView({ block: "nearest" });
}

// Clipboard content is untrusted: it only ever enters the DOM via textContent / img.src.
function row(item, index) {
  const li = document.createElement("li");
  li.className = "row" + (index === selected ? " selected" : "");
  li.setAttribute("role", "option");

  const badge = document.createElement("span");
  badge.className = "badge";
  if (index < 9) badge.textContent = (isMac ? "⌘" : "^") + (index + 1);

  const body = document.createElement("div");
  body.className = "body";
  if (item.kind === "image") {
    body.classList.add("image");
    const img = document.createElement("img");
    img.alt = "Image";
    body.append(img);
    loadImage(item.id, img);
  } else {
    body.textContent = item.preview;
  }

  const time = document.createElement("span");
  time.className = "time";
  time.textContent = relative(item.lastUsedAt);

  const del = document.createElement("button");
  del.className = "delete";
  del.title = "Delete";
  del.setAttribute("aria-label", "Delete clip");
  del.textContent = "×";
  del.addEventListener("click", (e) => {
    e.stopPropagation();
    remove(index);
  });

  li.append(badge, body, time, del);
  li.addEventListener("click", () => paste(index));
  li.addEventListener("mousemove", () => select(index, false));
  return li;
}

async function loadImage(id, img) {
  if (!images.has(id)) {
    try {
      images.set(id, await invoke("clip_image", { id }));
    } catch {
      return;
    }
  }
  if (images.get(id)) img.src = images.get(id);
}

function select(index, scroll = true) {
  if (index === selected || index < 0 || index >= items.length) return;
  list.children[selected]?.classList.remove("selected");
  selected = index;
  list.children[selected]?.classList.add("selected");
  if (scroll) list.children[selected]?.scrollIntoView({ block: "nearest" });
}

async function paste(index) {
  const item = items[index];
  if (!item) return;
  try {
    await invoke("paste_clip", { id: item.id });
  } catch (e) {
    showError(e);
  }
}

async function remove(index) {
  const item = items[index];
  if (!item) return;
  try {
    await invoke("delete_clip", { id: item.id });
    images.delete(item.id);
    await refresh();
  } catch (e) {
    showError(e);
  }
}

let debounce;
search.addEventListener("input", () => {
  clearTimeout(debounce);
  debounce = setTimeout(() => {
    selected = 0;
    refresh();
  }, 80);
});

document.addEventListener("keydown", (e) => {
  const mod = isMac ? e.metaKey : e.ctrlKey;
  if (e.key === "ArrowDown") {
    e.preventDefault();
    select(selected + 1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    select(selected - 1);
  } else if (e.key === "Enter") {
    e.preventDefault();
    paste(selected);
  } else if (e.key === "Escape") {
    e.preventDefault();
    invoke("close_panel");
  } else if (mod && /^Digit[1-9]$/.test(e.code)) {
    e.preventDefault();
    paste(Number(e.code.slice(5)) - 1);
  } else if (mod && e.code === "KeyD") {
    e.preventDefault();
    remove(selected);
  }
});

listen("panel-shown", () => {
  search.value = "";
  selected = 0;
  errorBox.hidden = true;
  refresh();
  search.focus();
});
listen("history-changed", refresh);

refresh();
