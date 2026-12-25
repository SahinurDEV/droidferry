"use strict";
// The window. All file and phone access happens in Rust (src-tauri/src/lib.rs);
// names from the phone are untrusted and only ever shown through textContent.

const { invoke, Channel } = window.__TAURI__.core;
const MAC = /Mac/.test(navigator.userAgent);
const $ = (q, root = document) => root.querySelector(q);

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

// Drawings for a 64 by 64 box. They are fixed text, never anything from the phone.
const PAGE = '<path class="page" d="M17 6h21l11 11v37a4 4 0 0 1-4 4H17a4 4 0 0 1-4-4V10a4 4 0 0 1 4-4z"/><path class="fold" d="M38 6v7a4 4 0 0 0 4 4h7z"/>';
const ICONS = {
  folder: '<path class="back" d="M6 15a4 4 0 0 1 4-4h13l6 6h25a4 4 0 0 1 4 4v6H6z"/><path class="front" d="M6 25a4 4 0 0 1 4-4h44a4 4 0 0 1 4 4v24a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4z"/>',
  image: PAGE + '<path class="mark" d="M19 47l8-11 6 7 4-4 8 8z"/><circle class="mark" cx="25" cy="29" r="3.2"/>',
  video: PAGE + '<path class="mark" d="M25 27v19l16-9.5z"/>',
  audio: PAGE + '<path class="mark" d="M27 28.5l13-3v15.3a4.2 4.2 0 1 1-3-4V29.5l-7 1.6v12.2a4.2 4.2 0 1 1-3-4z"/>',
  file: PAGE + '<path class="rule" d="M21 30h21M21 37h21M21 44h13"/>',
  named: PAGE,
  boat: '<rect x="16" y="2" width="12" height="14" rx="2" fill="currentColor"/><path d="M2 14h40l-6 10H8z" fill="#ffc531"/>',
};
const KINDS = [
  ["image", /\.(jpe?g|png|gif|webp|bmp|avif|heic|heif|dng)$/i],
  ["video", /\.(mp4|mkv|mov|avi|webm|3gp|m4v)$/i],
  ["audio", /\.(mp3|m4a|ogg|opus|flac|wav|aac)$/i],
];
const kindOf = (item) =>
  item.folder ? "folder" : (KINDS.find(([, re]) => re.test(item.name)) || ["file"])[0];
const extOf = (name) => (/\.([a-z0-9]{1,5})$/i.exec(name) || ["", ""])[1].toUpperCase();
function kindName(item) {
  if (item.folder) return "Folder";
  const [kind, ext] = [kindOf(item), extOf(item.name)];
  return kind === "file" ? (ext ? `${ext} file` : "Document") : `${ext} ${kind}`;
}

function svg(drawing, box = "0 0 64 64") {
  const node = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  node.setAttribute("viewBox", box);
  node.setAttribute("aria-hidden", "true");
  node.innerHTML = drawing;
  return node;
}

/** The picture for an item. A file of no known kind shows its ending. */
function icon(item) {
  const kind = kindOf(item);
  const ext = kind === "file" ? extOf(item.name).slice(0, 4) : "";
  const node = svg(ICONS[ext ? "named" : kind]);
  if (ext) {
    const text = document.createElementNS("http://www.w3.org/2000/svg", "text");
    text.setAttribute("x", "31");
    text.setAttribute("y", "45");
    text.textContent = ext;
    node.append(text);
  }
  return node;
}

function bytes(n) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) { n /= 1000; i++; }
  return `${i && n < 10 ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
}
const dates = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
const count = (n, one = "item") => `${n} ${one}${n === 1 ? "" : "s"}`;

let noticeTimer;
/** `action` is an optional [label, function] for a button. */
function notice(text, action) {
  const box = $("#notice");
  $("span", box).textContent = text;
  const button = $("button", box);
  button.hidden = !action;
  if (action) [button.textContent, button.onclick] = action;
  box.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => (box.hidden = true), 7000);
}
const messageOf = (e) => (e && e.message) || String(e);
const complain = (e) => notice(messageOf(e));

function recall(key, otherwise) {
  try { return localStorage.getItem(key) ?? otherwise; } catch { return otherwise; }
}
function remember(key, value) {
  try { localStorage.setItem(key, value); } catch { /* only a convenience */ }
}

/** Ask for a yes. Resolves to "yes", to "other" for a third answer, or to "" on cancel. */
function ask({ title, text = "", yes, no = "Cancel", other = "", danger = false }) {
  const box = $("#ask");
  const third = $("button[value=other]", box);
  third.hidden = !other;
  third.textContent = other;
  third.onclick = () => box.close("other");
  box.classList.toggle("three", !!other);
  $("button[value=no]", box).textContent = no;
  $("h2", box).textContent = title;
  $("p", box).textContent = text;
  $("p", box).hidden = !text;
  const ok = $("button[value=yes]", box);
  ok.textContent = yes;
  ok.className = danger ? "main danger" : "main";
  box.returnValue = "";
  $("button[value=no]", box).onclick = () => box.close("");
  box.showModal();
  // Enter must not delete by accident.
  (danger ? $("button[value=no]", box) : ok).focus();
  return new Promise((done) => { box.onclose = () => done(box.returnValue); });
}

// As in a Mac alert: Command and the first letter of an answer chooses it.
$("#ask").addEventListener("keydown", (e) => {
  if (!(MAC ? e.metaKey : e.altKey) || e.key.length !== 1) return;
  const button = [...$("#ask").querySelectorAll("button:not([hidden])")]
    .find((b) => b.textContent[0]?.toLowerCase() === e.key.toLowerCase());
  if (!button) return;
  e.preventDefault();
  button.click();
});

// ---- The open folder ----

const list = $("#files");
let phone = null; // what "connect" answered
let phoneId = null; // null for the demo phone
let storage = "";
let trail = []; // [{ id, name }] below the storage root; never changed in place
let past = []; // trails to go back to
let future = [];
let items = [];
let shown = [];
let roots = []; // the folders at the top of the storage, for the sidebar
let selected = new Set();
let cursor = -1;
let anchor = 0;
let sort = { key: "name", up: true };
let view = recall("view", "grid");
let loads = 0;
const seen = new Map(); // folders that were read before: shown at once, then read again
let search = null; // a search of the whole phone: { text, hits, done, all, id }
let favourites = []; // [{ storage: its name, names: the folders that lead there }]

const here = () => trail.at(-1)?.id ?? "0";
const store = () => phone?.storages.find((s) => s.id === storage);
const hereName = () => trail.at(-1)?.name ?? store()?.name ?? "";
const canReceive = () => !!phone?.can_upload && !!store()?.writable;
const chosen = () => shown.filter((i) => selected.has(i.id));
const print = (all) => all.map((i) => `${i.id}/${i.name}/${i.size}/${i.modified}`).join("\n");

/** Reload the folder. Answers that arrive after a newer request are dropped. */
async function load({ quiet = false, select } = {}) {
  const mine = ++loads;
  const key = `${storage}:${here()}`;
  const known = seen.get(key);
  drawFrame();
  if (!quiet) {
    if (known) { items = known; draw(); } else drawGhosts();
  }
  let problem;
  try {
    const answer = await invoke("list_phone", { storage, folder: here() });
    if (mine !== loads) return;
    seen.set(key, answer);
    // Nothing changed since the last visit: leave what is on screen alone.
    const same = !quiet && known && !select && print(known) === print(answer);
    items = same ? known : answer;
    if (!trail.length) drawPlaces(items);
    if (same) return;
  } catch (e) {
    if (mine !== loads) return;
    if (e.code === "gone") return lost(e);
    seen.delete(key);
    items = [];
    problem = messageOf(e);
  }
  if (select) selected = new Set(select);
  draw(problem);
  if (select) list.querySelector(".item.on")?.scrollIntoView({ block: "nearest" });
}

function enter(select) {
  $("#filter").value = "";
  stopSearch();
  selected.clear();
  cursor = -1;
  closeMenu();
  return load({ select });
}
function go(next, select) {
  past.push(trail);
  future = [];
  trail = next;
  return enter(select);
}
/** The folders that lead to an item: those of a search hit, or the open ones. */
const trailOf = (item) => (item.ids ? item.ids.map((id, i) => ({ id, name: item.names[i] })) : trail);
const into = (item) => go([...trailOf(item), { id: item.id, name: item.name }]);
function up() { if (trail.length) go(trail.slice(0, -1)); }
function back() {
  if (!past.length) return;
  future.push(trail);
  trail = past.pop();
  enter();
}
function forward() {
  if (!future.length) return;
  past.push(trail);
  trail = future.pop();
  enter();
}

/** A button that stands for a folder: files can be dropped on it. */
function folderButton(id, name, names, onclick, ...inside) {
  const button = el("button", { onclick, title: name }, ...inside);
  button.dataset.folder = id;
  button.dataset.name = name;
  button.names = names;
  return button;
}

/** Everything around the list: title, path, sidebar, buttons. */
function drawFrame() {
  $("#title").textContent = hereName();
  $("#back").disabled = !past.length;
  $("#forward").disabled = !future.length;
  $("#as-grid").classList.toggle("on", view === "grid");
  $("#as-list").classList.toggle("on", view !== "grid");
  $("#new").hidden = !phone.can_create_folder || !canReceive();
  const parts = [{ id: "0", name: store().name }, ...trail];
  $("#crumbs").replaceChildren(...parts.flatMap(({ id, name }, i) => {
    const names = trail.slice(0, i).map((t) => t.name);
    const button = folderButton(id, name, names, () => i < trail.length && go(trail.slice(0, i)),
      i ? svg(ICONS.folder) : "", name);
    return i ? [el("span", { textContent: "›" }), button] : [button];
  }));
  $("#crumbs").scrollLeft = $("#crumbs").scrollWidth;
  $("#storages").replaceChildren(...phone.storages.map((s) => {
    const used = s.total ? Math.min(100, ((s.total - s.free) / s.total) * 100) : 0;
    const bar = el("i");
    bar.style.width = `${used}%`;
    const button = folderButton("0", s.name, [], () => (s.id === storage ? trail.length && go([]) : useStorage(s.id)),
      el("b", { textContent: s.name }),
      el("span", { className: "meter" }, bar),
      el("small", { textContent: s.total ? `${bytes(s.free)} free of ${bytes(s.total)}` : "" }));
    // Only the open storage takes dropped files.
    if (s.id !== storage) delete button.dataset.folder;
    button.classList.toggle("here", s.id === storage && !trail.length);
    return button;
  }));
  for (const b of $("#places").children) b.classList.toggle("here", b.dataset.folder === trail[0]?.id);
  drawScope();
}

function drawPlaces(all) {
  roots = all.filter((i) => i.folder && !i.hidden).sort((a, b) => byName.compare(a.name, b.name));
  $("#places").replaceChildren(...roots.map((f) =>
    folderButton(f.id, f.name, [f.name], () => go([{ id: f.id, name: f.name }]), svg(ICONS.folder), el("span", { textContent: f.name }))));
  for (const b of $("#places").children) b.classList.toggle("here", b.dataset.folder === trail[0]?.id);
  $("#import").hidden = !camera();
}

// ---- Favourites: folders that the user put in the sidebar ----

const favouriteKey = () => `favourites:${phone.name}`;
const sameWay = (a, b) => a.storage === b.storage && a.names.join("\n") === b.names.join("\n");
const wayOf = (item) => ({ storage: store().name, names: [...trailOf(item).map((t) => t.name), item.name] });
const isFavourite = (item) => favourites.some((f) => sameWay(f, wayOf(item)));

function readFavourites() {
  try {
    const all = JSON.parse(recall(favouriteKey(), "[]"));
    favourites = all.filter((f) => typeof f.storage === "string" && Array.isArray(f.names) && f.names.length
      && f.names.every((n) => typeof n === "string"));
  } catch { favourites = []; }
}

function drawFavourites() {
  const box = $("#favourites");
  box.hidden = $("#favourites-title").hidden = !favourites.length;
  box.replaceChildren(...favourites.map((f) => {
    const name = f.names.at(-1);
    const button = el("button", { title: f.names.join(" › "), onclick: () => openWay(f) },
      svg(ICONS.folder), el("span", { textContent: name }));
    button.oncontextmenu = (e) => {
      e.preventDefault();
      e.stopPropagation();
      showMenu(e.clientX, e.clientY, [["Remove from Sidebar", () => setFavourite(f, false)]]);
    };
    return button;
  }));
}

function setFavourite(way, on) {
  favourites = favourites.filter((f) => !sameWay(f, way));
  if (on) favourites.push(way);
  remember(favouriteKey(), JSON.stringify(favourites));
  drawFavourites();
}

/** Go to a folder that is known by its names only. */
async function openWay(way) {
  const found = phone.storages.find((s) => s.name === way.storage);
  if (!found) return notice(`${way.storage} is not on the phone now.`);
  try {
    const next = [];
    for (const name of way.names) {
      const inside = await invoke("list_phone", { storage: found.id, folder: next.at(-1)?.id ?? "0" });
      const folder = inside.find((i) => i.folder && i.name === name);
      if (!folder) throw { message: `The folder ${name} is no longer on the phone.` };
      next.push({ id: folder.id, name });
    }
    if (found.id !== storage) await useStorage(found.id);
    go(next);
  } catch (e) { complain(e); }
}

// ---- Searching the whole phone ----

function drawScope() {
  const text = $("#filter").value.trim();
  $("#scope").hidden = !text;
  $("#scope-here").textContent = `“${hereName()}”`;
  $("#scope-here").classList.toggle("on", !search);
  $("#scope-all").classList.toggle("on", !!search);
}

function stopSearch() {
  if (search && !search.done) invoke("cancel_transfer", { transfer: search.id });
  search = null;
}

let searchTimer;
function searchPhone() {
  clearTimeout(searchTimer);
  stopSearch();
  const text = $("#filter").value.trim();
  if (!text || !phone) return draw();
  const mine = (search = { text, hits: [], done: false, all: true, id: `search-${++copies}` });
  selected.clear();
  cursor = -1;
  const found = new Channel();
  let drawn = 0;
  found.onmessage = (batch) => {
    if (search !== mine) return;
    mine.hits.push(...batch);
    // Not for every folder: a phone has thousands of them.
    if (performance.now() - drawn > 400) { drawn = performance.now(); draw(); }
  };
  const end = (all, e) => {
    if (search !== mine) return;
    Object.assign(mine, { done: true, all, problem: e && e.code !== "cancelled" ? messageOf(e) : "" });
    draw();
  };
  invoke("search_phone", { transfer: mine.id, storage, text, found }).then((all) => end(all), (e) => end(true, e));
  draw();
}

/** Grey shapes while a folder is read for the first time. */
function drawGhosts() {
  list.className = view;
  list.replaceChildren(el("div", { className: "heads" }), ...Array.from({ length: 8 }, () =>
    el("div", { className: "item ghost" }, el("span", { className: "icon" }), el("span", { className: "name" }))));
  $("#status").textContent = "Reading the phone…";
}

function draw(problem) {
  const want = $("#filter").value.trim().toLowerCase();
  const { key, up: rising } = sort;
  for (const i of items) i.time ??= i.modified ? Date.parse(i.modified) : 0;
  const order = (a, b) =>
    (key === "size" ? a.size - b.size : key === "date" ? a.time - b.time : 0) || byName.compare(a.name, b.name);
  shown = (search ? search.hits : items)
    .filter((i) => !i.hidden && (search || i.name.toLowerCase().includes(want)))
    .sort((a, b) => b.folder - a.folder || (rising ? order(a, b) : order(b, a)));
  selected = new Set(chosen().map((i) => i.id));
  cursor = Math.min(cursor, shown.length - 1);

  const head = (label, k, className = k) =>
    el("button", {
      className,
      tabIndex: -1,
      textContent: label + (key === k ? (rising ? " ↑" : " ↓") : ""),
      onclick: () => sortBy(k),
    });
  const empty = problem || (search ? search.problem || (search.done ? "Nothing on the phone matches the search." : "Searching the phone…")
    : want ? "Nothing here matches the search. Press Return to search the whole phone."
    : canReceive() ? "This folder is empty. Drop files here to copy them to the phone." : "This folder is empty.");
  // What a search found is a list, so that there is room to say where it is.
  list.className = search ? "list" : view;
  list.replaceChildren(
    el("div", { className: "heads" }, head("Name", "name"), head("Date Modified", "date"), head("Size", "size"),
      el("button", { className: "kind", tabIndex: -1, textContent: search ? "Where" : "Kind", disabled: true })),
    ...(shown.length ? shown.map(drawItem) : [el("p", { className: "empty" }, svg(ICONS.folder), empty)]));
  drawFrame();
  mark();
}

function sortBy(key) {
  sort = { key, up: sort.key === key ? !sort.up : key === "name" };
  draw();
}

function drawItem(item, i) {
  const kind = kindOf(item);
  const pic = el("span", { className: "icon" }, icon(item));
  const node = el("div", { className: `item ${kind}`, title: item.name },
    pic,
    el("span", { className: "name", textContent: item.name }),
    el("span", { className: "date", textContent: item.time ? dates.format(item.time) : "" }),
    el("span", { className: "size", textContent: item.folder ? "--" : bytes(item.size) }),
    el("span", { className: "kind", textContent: item.names ? item.names.join(" › ") || store().name : kindName(item) }));
  if (item.names) node.title = [store().name, ...item.names, item.name].join(" › ");
  node.dataset.i = i;
  node.id = `item-${i}`;
  node.setAttribute("role", "option");
  if (kind === "image") wantPicture(item, pic);
  return node;
}

function mark() {
  for (const node of list.querySelectorAll(".item")) {
    const i = Number(node.dataset.i);
    if (!shown[i]) continue; // a folder that is being named
    const on = selected.has(shown[i].id);
    node.classList.toggle("on", on);
    node.classList.toggle("at", i === cursor);
    node.setAttribute("aria-selected", on);
  }
  if (cursor >= 0) list.setAttribute("aria-activedescendant", `item-${cursor}`);
  else list.removeAttribute("aria-activedescendant");
  const some = chosen();
  const size = some.reduce((n, i) => n + (i.folder ? 0 : i.size), 0);
  $("#status").textContent = some.length
    ? `${some.length} of ${shown.length} selected${size ? `, ${bytes(size)}` : ""}`
    : !search ? count(shown.length)
    : !search.done ? `${count(shown.length)} found, still searching…`
    : `${count(shown.length)} found${search.all ? "" : " (only the first are shown)"}`;
}

function pick(i, { add = false, range = false } = {}) {
  if (!add) selected.clear();
  if (range) {
    for (const item of shown.slice(Math.min(anchor, i), Math.max(anchor, i) + 1)) selected.add(item.id);
  } else {
    const { id } = shown[i];
    if (add && selected.has(id)) selected.delete(id);
    else selected.add(id);
    anchor = i;
  }
  cursor = i;
  mark();
}

const itemAt = (node) => {
  const found = node?.closest?.("#files .item");
  return found ? shown[Number(found.dataset.i)] : undefined;
};
const typing = (e) => e.target.tagName === "INPUT";

list.onclick = (e) => {
  if (e.target.closest(".heads") || typing(e)) return;
  const item = itemAt(e.target);
  if (item) return pick(shown.indexOf(item), { add: MAC ? e.metaKey : e.ctrlKey, range: e.shiftKey });
  selected.clear();
  mark();
};
list.ondblclick = (e) => { const item = !typing(e) && itemAt(e.target); if (item) open(item); };
list.onkeydown = (e) => {
  if (e.target !== list) return;
  const last = shown.length - 1;
  const move = (i) => {
    if (last < 0) return;
    pick(Math.max(0, Math.min(last, i)), { range: e.shiftKey });
    $(`#item-${cursor}`).scrollIntoView({ block: "nearest" });
  };
  const wide = () => {
    const nodes = [...list.querySelectorAll(".item")];
    const second = nodes.findIndex((n) => n.offsetTop !== nodes[0].offsetTop);
    return second < 0 ? nodes.length : second;
  };
  const grid = view === "grid" && !search;
  const command = MAC ? e.metaKey : e.ctrlKey;
  const one = () => (chosen().length === 1 ? chosen()[0] : shown[cursor]);
  const openOne = () => one() && open(one());
  // Finder's keys. A Mac keyboard has no forward Delete key, and Return renames.
  const finder = command && {
    Backspace: remove, ArrowUp: up, ArrowDown: openOne, o: openOne, r: () => load(), "[": back, "]": forward,
    a: () => { selected = new Set(shown.map((i) => i.id)); mark(); },
  }[e.key];
  const act = finder || (!command && {
    ArrowDown: () => move(cursor < 0 ? 0 : cursor + (grid ? wide() : 1)),
    ArrowUp: () => move(cursor - (grid ? wide() : 1)),
    ArrowRight: grid && (() => move(cursor + 1)),
    ArrowLeft: grid && (() => move(cursor - 1)),
    Home: () => move(0),
    End: () => move(last),
    Enter: MAC ? rename : openOne,
    Escape: () => { selected.clear(); mark(); },
    F5: () => load(),
    F2: rename,
    Delete: remove,
    " ": () => one() && open(one(), true),
  }[e.key]);
  if (!act) return;
  e.preventDefault();
  act();
};

/** Open a folder here, or a file on the computer: in its app, or with `look` in Quick Look. */
function open(item, look = false) {
  if (item.folder) return look ? undefined : into(item);
  if (jobs.some((j) => active(j) && j.opens === item.id)) return;
  copy({ title: item.name, command: "open_from_phone", args: { storage, id: item.id, look }, opens: item.id });
}

/** Put a text box in place of an item's name. `done` gets the new name, or null. */
function edit(node, value, done) {
  const label = $(".name", node);
  const input = el("input", { type: "text", value, spellcheck: false, autocomplete: "off" });
  input.setAttribute("aria-label", "Name");
  label.replaceWith(input);
  node.scrollIntoView({ block: "nearest" });
  input.focus();
  const dot = value.lastIndexOf(".");
  input.setSelectionRange(0, dot > 0 ? dot : value.length);
  let over = false;
  const end = (save) => {
    if (over) return;
    over = true;
    const name = input.value.trim();
    input.replaceWith(label);
    list.focus();
    done(save && name ? name : null);
  };
  input.onkeydown = (e) => {
    e.stopPropagation();
    if (e.key === "Enter") { e.preventDefault(); end(true); }
    if (e.key === "Escape") { e.preventDefault(); end(false); }
  };
  input.onblur = () => end(true);
}

/** Like Finder: a new folder appears with its name ready to be typed over. */
function newFolder() {
  if (search || !phone?.can_create_folder || !canReceive() || list.querySelector("input")) return;
  const taken = new Set(items.map((i) => i.name.toLowerCase()));
  let name = "untitled folder";
  for (let n = 2; taken.has(name); n++) name = `untitled folder ${n}`;
  list.querySelector(".empty")?.remove();
  const node = drawItem({ id: "", name, folder: true, size: 0 }, -1);
  node.removeAttribute("id");
  $(".heads", list).after(node);
  const [folder, where] = [here(), storage];
  edit(node, name, async (typed) => {
    node.remove();
    if (typed === null) return shown.length || draw();
    try {
      const made = await invoke("new_phone_folder", { storage: where, folder, name: typed });
      if (folder === here() && where === storage) await load({ quiet: true, select: [made] });
    } catch (e) { complain(e); shown.length || draw(); }
  });
}

function rename() {
  const [item, more] = chosen();
  if (search || !item || more || !phone.can_rename) return;
  const node = $(`#item-${shown.indexOf(item)}`);
  if (!node || $("input", node)) return;
  edit(node, item.name, async (name) => {
    if (name === null || name === item.name) return;
    try {
      await invoke("rename_on_phone", { storage, id: item.id, name });
      await load({ quiet: true, select: [item.id] });
    } catch (e) { complain(e); }
  });
}

async function remove() {
  const some = chosen();
  if (search || !some.length || !phone.can_delete) return;
  const what = some.length === 1 ? `"${some[0].name}"` : count(some.length);
  const text = some.some((i) => i.folder)
    ? "Folders are deleted with everything inside them. The phone has no Trash: this cannot be undone."
    : "The phone has no Trash: this cannot be undone.";
  if (!(await ask({ title: `Delete ${what} from the phone?`, text, yes: "Delete", danger: true }))) return;
  try {
    await invoke("delete_on_phone", { storage, ids: some.map((i) => i.id) });
    notice(`Deleted ${what}.`);
  } catch (e) { complain(e); }
  await load({ quiet: true });
  refreshSpace();
}

function setView(next) {
  view = next;
  remember("view", view);
  draw();
}

// ---- The menu under the pointer ----

const menuBox = $("#menu");
const key = (mac, other = "") => (MAC ? mac : other);

/** What can be done with the selection, as [label, action, { keys, off }] or null for a line. */
function actions() {
  const some = chosen();
  const [one] = some;
  const single = some.length === 1;
  const out = [];
  if (some.length) {
    out.push(["Open", () => open(one), { off: !single, keys: key("⌘O") }]);
    if (single && !one.folder) out.push(["Quick Look", () => open(one, true), { keys: "Space" }]);
    if (single && one.ids) out.push(["Show in Its Folder", () => go(trailOf(one), [one.id])]);
    if (single && one.folder) {
      const on = isFavourite(one);
      out.push([on ? "Remove from Sidebar" : "Add to Sidebar", () => setFavourite(wayOf(one), !on)]);
    }
    if (search) return out;
    out.push(null);
    if (phone.can_rename) out.push(["Rename", rename, { off: !single, keys: key("↩", "F2") }]);
    if (phone.can_delete) out.push([single ? "Delete" : `Delete ${some.length} Items`, remove, { keys: key("⌘⌫", "Del") }]);
    out.push(null);
  }
  if (!search && phone.can_create_folder && canReceive()) out.push(["New Folder", newFolder, { keys: key("⇧⌘N") }]);
  out.push(["Refresh", () => load(), { keys: key("⌘R", "F5") }], null,
    [view === "grid" ? "Show as List" : "Show as Icons", () => setView(view === "grid" ? "list" : "grid")],
    ...[["Name", "name"], ["Date Modified", "date"], ["Size", "size"]].map(([label, k]) =>
      [`Sort by ${label}`, () => sortBy(k), { keys: sort.key === k ? "✓" : "" }]));
  return out;
}

function showMenu(x, y, entries) {
  menuBox.replaceChildren(...entries.map((entry) => {
    if (!entry) return el("hr");
    const [label, action, { keys = "", off = false } = {}] = entry;
    const button = el("button", { disabled: off, onclick: () => { closeMenu(); action(); } },
      el("span", { textContent: label }), el("kbd", { textContent: keys }));
    button.setAttribute("role", "menuitem");
    return button;
  }));
  menuBox.hidden = false;
  menuBox.style.left = `${Math.max(4, Math.min(x, innerWidth - menuBox.offsetWidth - 4))}px`;
  menuBox.style.top = `${Math.max(4, Math.min(y, innerHeight - menuBox.offsetHeight - 4))}px`;
  menuBox.focus();
}

function closeMenu() {
  if (menuBox.hidden) return;
  menuBox.hidden = true;
  list.focus();
}

menuBox.onkeydown = (e) => {
  const all = [...menuBox.querySelectorAll("button:not(:disabled)")];
  const at = all.indexOf($(".at", menuBox));
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape") return closeMenu();
  if (e.key === "Enter") return all[at]?.click();
  if (!step) return;
  all[at]?.classList.remove("at");
  all[(at + step + all.length) % all.length]?.classList.add("at");
};
window.addEventListener("mousedown", (e) => { if (!e.target.closest("#menu, #more")) closeMenu(); }, true);
window.addEventListener("blur", closeMenu);
window.addEventListener("resize", closeMenu);
list.addEventListener("scroll", closeMenu);

window.addEventListener("contextmenu", (e) => {
  if (typing(e)) return;
  e.preventDefault();
  if (!phone || !e.target.closest("#files") || $("dialog[open]")) return;
  const item = itemAt(e.target);
  if (!item) selected.clear();
  else if (!selected.has(item.id)) pick(shown.indexOf(item));
  mark();
  showMenu(e.clientX, e.clientY, actions());
});

// ---- Thumbnails ----

const pictures = new Map();
let pictureQueue = [];
let drawing = false;
const watch = new IntersectionObserver((seen) => {
  for (const s of seen) if (s.isIntersecting) { watch.unobserve(s.target); pictureQueue.unshift(s.target); }
  drawPictures();
}, { root: list, rootMargin: "80px" });

function wantPicture(item, box) {
  const known = pictures.get(item.id);
  if (known) box.replaceChildren(el("img", { src: known, alt: "", draggable: false }));
  else if (known === undefined) { box.item = item; watch.observe(box); }
}

/** One at a time, newest first: the phone answers one question at a time, and
    what is on screen now matters more than what was scrolled past. */
async function drawPictures() {
  if (drawing) return;
  drawing = true;
  while (pictureQueue.length && !copying) {
    const box = pictureQueue.shift();
    if (!box.isConnected) continue;
    const src = await invoke("thumbnail", { storage, id: box.item.id }).catch(() => null);
    pictures.set(box.item.id, src);
    if (src) box.replaceChildren(el("img", { src, alt: "", draggable: false }));
  }
  drawing = false;
}

// ---- Copying ----

// Every copy, as { id, title, command, args, where, phone, state, ... }. They
// run one at a time, because a phone answers one question at a time. The state
// is "waiting", "running", "done" or "failed". A file that is opened from the
// phone is fetched first, so it is a job too; it has `opens`.
const jobs = [];
let copying = null; // the job that runs now
let copies = 0;
let finished = 0; // since the list was last idle: gives each job its number
let tidy;
const active = (job) => job.state === "waiting" || job.state === "running";
const held = (job) => active(job) || job.state === "paused"; // not given up, not finished
const baseName = (path) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** The dropped files whose names the phone folder has for other files. */
async function inTheWay(paths, folder) {
  // While a copy runs the phone is not asked: the answer would come too late.
  const there = copying ? seen.get(`${storage}:${folder.id}`) : await invoke("list_phone", { storage, folder: folder.id });
  if (!there) return [];
  const files = new Map(there.filter((i) => !i.folder).map((i) => [i.name.toLowerCase(), i.size]));
  const FOUR_GB = 0xffffffff; // a phone that cannot say more says this
  return (await invoke("local_items", { paths })).filter((mine) => {
    const size = files.get(mine.name.toLowerCase());
    return !mine.folder && size !== undefined && size !== mine.size && !(size === FOUR_GB && mine.size > FOUR_GB);
  });
}

async function copyToPhone(paths, folder = { id: here(), name: hereName(), names: trail.map((t) => t.name) }) {
  if (!paths.length) return notice("That app does not hand over a file. Drag it to the desktop first, then drop it here.");
  if (!phone) return notice("Connect a phone first, then drop the files again.");
  if (!canReceive()) return notice("This phone storage is read-only.");
  const [to, place] = [phone, store()];
  let sameName = "both";
  const clash = await inTheWay(paths, folder).catch(() => []);
  if (clash.length) {
    const answer = await ask({
      title: clash.length === 1 ? `“${clash[0].name}” is already in ${folder.name}` : `${clash.length} of these files are already in ${folder.name}`,
      text: `The ${clash.length === 1 ? "file" : "files"} on the phone ${clash.length === 1 ? "is" : "are"} not the same. Replacing cannot be undone.`,
      yes: "Keep Both", other: "Replace", no: paths.length === clash.length ? "Cancel" : "Skip",
    });
    if (!answer && paths.length === clash.length) return;
    sameName = { yes: "both", other: "replace" }[answer] ?? "skip";
  }
  if (phone !== to) return notice("The phone went away. Drop the files again when it is back.");
  copy({
    title: `${paths.length === 1 ? baseName(paths[0]) : count(paths.length)} to ${folder.name}`,
    command: "copy_to_phone",
    args: { storage: place.id, folder: folder.id, paths, sameName },
    folder,
    where: { storage: place.name, names: folder.names },
  });
}

const camera = () => roots.find((f) => f.name.toUpperCase() === "DCIM");

/** Copy what the camera folder has and this computer does not. */
function importPhotos() {
  const folder = camera();
  if (!folder) return;
  if (jobs.some((j) => held(j) && j.importing)) return notice("The photos are being imported already.");
  copy({
    title: "New photos to Pictures",
    command: "import_photos",
    args: { storage, folder: folder.id },
    importing: folder.name,
    where: { storage: store().name, names: [] },
  });
}

function copy(job) {
  if (!jobs.some(active)) finished = 0;
  Object.assign(job, { id: String(++copies), state: "waiting", phone: phone.name });
  // What the user wants to look at now does not wait behind the copies.
  const first = job.opens ? jobs.findIndex((j) => j.state === "waiting") : -1;
  jobs.splice(first < 0 ? jobs.length : first, 0, job);
  runCopies();
}

const appWindow = window.__TAURI__.window.getCurrentWindow();
let ended = []; // copies that finished since the last word about them
let docked = 0;

/** The progress of the running copy on the Dock icon. */
function dock(now = false) {
  const time = performance.now();
  if (!now && time - docked < 500) return;
  docked = time;
  const status = !copying ? "none" : copying.total ? "normal" : "indeterminate";
  appWindow.setProgressBar({ status, progress: Math.floor(percentOf(copying ?? {})) }).catch(() => {});
}

/** Say that the copies are finished, if the user is looking at something else. */
async function announce() {
  const all = ended;
  ended = [];
  if (!all.length || jobs.some(active) || document.hasFocus()) return;
  const bad = all.filter((j) => j.state === "failed").length;
  const title = bad ? "Some files did not go" : all.length === 1 ? "Copy finished" : `${all.length} copies finished`;
  const body = all.length === 1 ? `${all[0].title}: ${noteOf(all[0])}` : all.map((j) => j.title).join(", ");
  appWindow.requestUserAttention(2).catch(() => {}); // the Dock icon jumps once
  try {
    const { isPermissionGranted, requestPermission, sendNotification } = window.__TAURI__.notification;
    if ((await isPermissionGranted()) || (await requestPermission()) === "granted") sendNotification({ title, body });
  } catch { /* the list in the window says it too */ }
}

async function runCopies() {
  drawJobs();
  if (copying) return;
  clearTimeout(tidy);
  let job;
  while (phone && (job = jobs.find((j) => j.state === "waiting" && j.phone === phone.name))) {
    copying = job;
    Object.assign(job, { state: "running", file: "Preparing…", done: 0, total: 0, number: 0, count: 0, marks: [] });
    drawJobs();
    await run(job);
    copying = null;
    if (job.state !== "waiting") finished++;
    if (!job.opens && (job.state === "done" || job.state === "failed")) ended.push(job);
    drawJobs();
  }
  drawPictures();
  announce();
  // Finished copies leave by themselves. Those that need a look stay.
  tidy = setTimeout(() => !copying && drop(...jobs.filter((j) => j.state === "done")), 8000);
}

async function run(job) {
  const progress = new Channel();
  progress.onmessage = (now) => {
    if (job.state !== "running") return;
    Object.assign(job, now);
    // The speed is that of the last few seconds.
    const time = performance.now();
    job.marks.push([time, now.done]);
    while (job.marks.length > 2 && job.marks[1][0] < time - 5000) job.marks.shift();
    paint(job);
  };
  try {
    if (job.stale) await locate(job);
    if (job.cancelled) throw { code: "cancelled" };
    job.result = await invoke(job.command, { transfer: job.id, progress, ...job.args });
    job.state = job.result.failed.length ? "failed" : "done";
    job.pausing = false;
  } catch (e) {
    if (job.cancelled) drop(job);
    else if (job.pausing) Object.assign(job, { state: "paused", pausing: false });
    else if (e.code === "cancelled" || !(await invoke("phone_info").then(() => true, () => false))) {
      // The phone went away. The copy goes on when it is back.
      Object.assign(job, { state: "waiting", stale: true });
      if (phone) lost({ message: "The phone was disconnected. Plug it in again, and the copies go on." });
    } else Object.assign(job, { state: "failed", result: null, problem: messageOf(e) });
  }
  if (job.folder && phone) {
    seen.delete(`${job.args.storage}:${job.folder.id}`);
    if (job.folder.id === here() && job.args.storage === storage) load({ quiet: true, select: job.result?.made });
    refreshSpace();
  }
}

/** After the phone was away, its files have new ids: find them again by name. */
async function locate(job) {
  const { where, args } = job;
  const found = phone.storages.find((s) => s.name === where.storage);
  if (!found) throw { message: `${where.storage} is not on the phone now.` };
  const inside = (folder) => invoke("list_phone", { storage: found.id, folder });
  let folder = "0";
  for (const name of where.names) {
    const next = (await inside(folder)).find((i) => i.folder && i.name === name);
    if (!next) throw { message: `The folder ${name} is no longer on the phone.` };
    folder = next.id;
  }
  args.storage = found.id;
  if (args.files) {
    const now = await inside(folder);
    for (const file of args.files) {
      const same = now.find((i) => i.name === file.name);
      if (!same) throw { message: `${file.name} is no longer on the phone.` };
      file.id = same.id;
    }
  } else if (job.importing) {
    const camera = (await inside(folder)).find((i) => i.folder && i.name === job.importing);
    if (!camera) throw { message: `The folder ${job.importing} is no longer on the phone.` };
    args.folder = camera.id;
  } else args.folder = job.folder.id = folder;
  job.stale = false;
}

/** Tell the Mac that files it waits for are not coming now. */
function forget(job) {
  if (job.args.files) invoke("forget_promises", { promises: job.args.files.map((f) => f.promise) });
}

function drop(...gone) {
  for (const job of gone) {
    if (!jobs.includes(job)) continue;
    jobs.splice(jobs.indexOf(job), 1);
    // A file that was half here to be gone on with is of no use now.
    if (job.state !== "done") invoke("forget_transfer", { transfer: job.id });
  }
  drawJobs();
}

/** Stop a copy for now. What has arrived stays, and "resume" goes on from there. */
function pause(job) {
  if (job.state === "running") {
    job.pausing = true;
    invoke("cancel_transfer", { transfer: job.id, pause: true });
    return drawJobs();
  }
  if (job.state !== "waiting") return;
  forget(job);
  job.state = "paused";
  drawJobs();
}

function resume(job) {
  if (job.state !== "paused") return;
  if (!jobs.some(active)) finished = 0;
  job.state = "waiting";
  runCopies();
}

/** Stop a copy that runs or waits; take any other off the list. */
function cancel(job) {
  if (job.state === "running") {
    job.cancelled = true;
    invoke("cancel_transfer", { transfer: job.id });
    return drawJobs();
  }
  if (job.state === "waiting") forget(job);
  drop(job);
}

function retry(job) {
  if (!jobs.some(active)) finished = 0;
  job.state = "waiting";
  runCopies();
}

function left(seconds) {
  if (seconds < 10) return "a few seconds left";
  if (seconds < 55) return `about ${Math.ceil(seconds / 10) * 10} seconds left`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `about ${count(minutes, "minute")} left`;
  return `about ${count(Math.floor(minutes / 60), "hour")}${minutes % 60 ? ` ${minutes % 60} min` : ""} left`;
}

function noteOf(job) {
  if (job.state === "waiting") {
    if (phone?.name !== job.phone) return `Waits for ${job.phone}`;
    return jobs.find((j) => j.state === "waiting" && j.phone === job.phone) === job && copying ? "Next" : "Waiting";
  }
  if (job.state === "running") {
    if (job.cancelled) return "Stopping…";
    if (job.pausing) return "Pausing…";
    if (!job.total) return job.opens ? "Getting it from the phone…" : job.file;
    const [from, at] = [job.marks[0], job.marks.at(-1)];
    const speed = at[0] - from[0] > 1000 ? ((at[1] - from[1]) / (at[0] - from[0])) * 1000 : 0;
    return [
      job.opens ? "Getting it from the phone" : job.count > 1 && `File ${job.number} of ${job.count}`,
      !job.opens && job.file,
      `${bytes(job.done)} of ${bytes(job.total)}`,
      speed && `${bytes(speed)}/s`,
      speed && left((job.total - job.done) / speed),
    ].filter(Boolean).join(" · ");
  }
  if (job.state === "paused") {
    const way = job.total ? ` at ${Math.floor(percentOf(job))}%` : "";
    return phone?.name === job.phone ? `Paused${way}` : `Paused${way}. Waits for ${job.phone}`;
  }
  const result = job.result;
  if (!result) return job.problem;
  const [bad] = result.failed;
  if (bad) return `${count(result.failed.length, "file")} did not go. ${bad.name}: ${bad.message}`;
  if (job.opens) return job.args.look ? "Shown in Quick Look" : `Opened on your ${MAC ? "Mac" : "computer"}`;
  if (job.importing) return result.copied
    ? `${count(result.copied, "new file")} in Pictures › DroidFerry`
    : "Nothing new: everything is on this Mac already";
  if (!result.copied) return result.skipped ? "Already there, nothing to copy" : "Done";
  return `Copied ${count(result.copied, "file")}${result.skipped ? `, ${result.skipped} already there` : ""}`;
}

const percentOf = (job) => (job.total ? (job.done / job.total) * 100 : 0);

function drawJobs() {
  const busy = jobs.filter(active).length;
  const all = finished + busy;
  $("#copies").hidden = !jobs.length;
  dock(true);
  const waits = jobs.filter((j) => j.state === "paused").length;
  $("#copies-title").textContent = busy
    ? copying ? `${copying.opens ? "Opening" : "Copying"}${all > 1 ? ` ${finished + 1} of ${all}` : ""}` : "Copies wait for the phone"
    : waits ? "Paused"
    : jobs.some((j) => j.state === "failed") ? "Some files did not go" : "All done";
  $("#copies-count").textContent = [busy > 1 && copying && `${busy - 1} waiting`, busy && waits && `${waits} paused`].filter(Boolean).join(", ");
  $("#copies-button").textContent = busy || waits ? "Cancel all" : "Clear";
  const rank = ["running", "waiting", "paused", "failed", "done"];
  const order = [...jobs].sort((a, b) => rank.indexOf(a.state) - rank.indexOf(b.state));
  // Rows stay what they are, so that what moves on them is not started again.
  const box = $("#jobs");
  let waiting = finished + (copying ? 1 : 0);
  order.forEach((job, i) => {
    job.badge = { running: finished + 1, done: "✓", failed: "!", paused: "II" }[job.state] ?? (phone?.name === job.phone ? ++waiting : "…");
    const row = rowOf(job);
    if (box.children[i] !== row) box.insertBefore(row, box.children[i] ?? null);
    paint(job);
  });
  while (box.children.length > order.length) box.lastChild.remove();
}

function rowOf(job) {
  if (job.row) return job.row;
  const track = el("div", { className: "track" }, el("div", { className: "fill" }), svg(ICONS.boat, "0 0 44 26"));
  track.lastChild.setAttribute("class", "boat");
  track.setAttribute("role", "progressbar");
  track.setAttribute("aria-label", "Progress");
  job.row = el("li", {},
    el("span", { className: "badge" }),
    el("div", { className: "job-line" },
      el("strong", { textContent: job.opens ? `Open ${job.title}` : job.title }),
      el("span", { className: "percent" }),
      el("button", { className: "retry", textContent: "Retry", onclick: () => retry(job) }),
      el("button", { className: "show", textContent: "Show", onclick: () => invoke("show_folder", { path: job.result.place }).catch(complain) }),
      el("button", { className: "pause", onclick: () => (job.state === "paused" ? resume(job) : pause(job)) }),
      el("button", { className: "x", textContent: "×", onclick: () => cancel(job) })),
    track,
    el("div", { className: "note" }));
  return job.row;
}

/** Bring a job's row up to date. */
function paint(job) {
  const row = job.row;
  if (!row) return;
  if (row.className !== job.state) row.className = job.state;
  const note = noteOf(job);
  Object.assign($(".note", row), { textContent: note, title: note });
  $(".badge", row).textContent = job.badge;
  const running = job.state === "running";
  $(".percent", row).textContent = running && job.total ? `${Math.floor(percentOf(job))}%` : "";
  $(".retry", row).hidden = job.state !== "failed";
  $(".show", row).hidden = !(job.result?.place && job.state !== "running" && job.state !== "waiting");
  const stop = $(".pause", row);
  const rests = job.state === "paused";
  stop.hidden = !!job.opens || !held(job);
  stop.disabled = !!job.cancelled || !!job.pausing;
  if (stop.dataset.rests !== String(rests)) {
    stop.dataset.rests = rests;
    stop.replaceChildren(svg(rests ? '<path d="M7 4.5l13 7.5-13 7.5z"/>' : '<path d="M6 4.5h4.2v15H6zM13.8 4.5H18v15h-4.200z"/>', "0 0 24 24"));
    stop.title = rests ? "Go on with this copy" : "Pause this copy";
    stop.setAttribute("aria-label", `${rests ? "Go on with" : "Pause"} ${job.title}`);
  }
  if (job === copying) dock();
  const x = $(".x", row);
  x.title = held(job) ? "Cancel this copy" : "Remove from the list";
  x.setAttribute("aria-label", held(job) ? `Cancel ${job.title}` : `Remove ${job.title} from the list`);
  x.disabled = !!job.cancelled;
  const track = $(".track", row);
  track.classList.toggle("unknown", !job.total);
  track.style.setProperty("--done", `${percentOf(job)}%`);
  track.setAttribute("aria-valuenow", Math.round(percentOf(job)));
}

// ---- Dragging files out to the computer ----

let grab = null; // where the button went down on an item
let draggingOut = false;
let outgoing; // where on the phone the dragged files are

list.addEventListener("mousedown", (e) => {
  const item = e.button === 0 && !e.shiftKey && !e.ctrlKey && !e.metaKey && !typing(e) && itemAt(e.target);
  grab = item ? { item, x: e.clientX, y: e.clientY } : null;
});
window.addEventListener("mouseup", () => (grab = null));
window.addEventListener("mousemove", async (e) => {
  if (!grab || Math.hypot(e.clientX - grab.x, e.clientY - grab.y) < 5) return;
  const { item } = grab;
  grab = null;
  if (!shown.includes(item)) return;
  if (!selected.has(item.id)) pick(shown.indexOf(item));
  // What a search found can lie in many folders: only what lies with the
  // grabbed one goes along, so that it can be found again by its place.
  const side = (i) => (i.ids ?? []).join("/");
  const items = chosen().filter((i) => side(i) === side(item)).map(({ id, name, folder }) => ({ storage, id, name, folder }));
  outgoing = { storage: store().name, names: trailOf(item).map((t) => t.name) };
  draggingOut = true;
  const began = await invoke("drag_files_out", { items }).catch(complain);
  if (!began) draggingOut = false; // otherwise "drag-ended" says when
});

const { listen } = window.__TAURI__.event;
listen("drag-ended", () => { draggingOut = false; letGo(); });

// The Mac asks for each dropped file by itself; copy those that come together
// as one job.
let promised = [];
let promisedTimer;
listen("file-promised", ({ payload }) => {
  promised.push(payload);
  clearTimeout(promisedTimer);
  promisedTimer = setTimeout(() => {
    const files = promised;
    promised = [];
    const job = { command: "copy_to_computer", args: { storage: files[0].storage, files }, where: outgoing };
    if (!phone) return forget(job);
    job.title = `${files.length === 1 ? files[0].name : count(files.length)} to ${files[0].path.split("/").at(-2) || "your Mac"}`;
    copy(job);
  }, 120);
});

// ---- Dropping files from anywhere on the computer ----

// Tauri reports physical pixels on Windows, but on macOS the position is
// already in the units that the page uses.
const scaleOf = () => (MAC ? 1 : window.devicePixelRatio);
const SPRING = 900; // hold files over a folder this long to open it

let over = null; // the folder under the held files: { id, name, node, opens }
let spring;

/** Where files would go at this point: a folder under it, or the open one. */
function targetAt({ x, y }) {
  const scale = scaleOf();
  const node = document.elementFromPoint(x / scale, y / scale);
  const item = itemAt(node);
  const names = (item ?? {}).names ?? trail.map((t) => t.name);
  if (item?.folder)
    return { id: item.id, name: item.name, names: [...names, item.name], node: node.closest(".item"), opens: () => into(item) };
  // The path at the bottom and the folders in the sidebar take files too.
  const spot = node?.closest?.("[data-folder]");
  if (spot && spot.dataset.folder !== here())
    return { id: spot.dataset.folder, name: spot.dataset.name, names: spot.names, node: spot, opens: () => spot.click() };
  return { id: here(), name: hereName(), names, node: list };
}

function letGo() {
  clearTimeout(spring);
  over?.node.classList.remove("over");
  over = null;
  $("#dropping").hidden = true;
}

function holdOver(position) {
  if (!canReceive() || $("dialog[open]")) return letGo();
  const target = targetAt(position);
  if (over?.node !== target.node || over.id !== target.id) {
    letGo();
    over = target;
    target.node.classList.add("over");
    $("#dropping").textContent = `Drop to copy to ${target.name}`;
    $("#dropping").hidden = false;
    $("#notice").hidden = true;
    if (target.opens) spring = setTimeout(() => { letGo(); target.opens(); }, SPRING);
  }
  const scale = scaleOf();
  const { top, bottom } = list.getBoundingClientRect();
  const y = position.y / scale;
  if (y > top && y < top + 40) list.scrollTop -= 14;
  else if (y < bottom && y > bottom - 40) list.scrollTop += 14;
}

window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  if (draggingOut) return; // the phone's own files
  if (payload.type === "leave") return letGo();
  if (payload.type !== "drop") return holdOver(payload.position);
  letGo();
  if ($("dialog[open]")) return;
  if (!phone) return copyToPhone(payload.paths);
  const { id, name, names } = targetAt(payload.position);
  copyToPhone(payload.paths, { id, name, names });
});

// ---- Connecting ----

function show(info, id) {
  phone = info;
  phoneId = id;
  $("main").hidden = !info;
  $("#welcome").hidden = !!info;
  loads++;
  letGo();
  closeMenu();
  pictures.clear();
  pictureQueue = [];
  seen.clear();
  stopSearch();
  $("#filter").value = "";
  if (!info) {
    // What still has to be copied waits for the phone to come back. A file
    // that was only to be looked at does not.
    for (const job of jobs.filter(held)) {
      job.stale = true;
      if (job.state === "waiting") forget(job);
      if (job.opens) jobs.splice(jobs.indexOf(job), 1);
    }
    return drawJobs();
  }
  $("#phone-name").textContent = info.name;
  $("#phone-name").title = info.name;
  readFavourites();
  drawFavourites();
  useStorage(info.storages[0].id);
  runCopies();
}

function useStorage(id) {
  storage = id;
  trail = [];
  past = [];
  future = [];
  $("#places").replaceChildren();
  list.focus();
  return enter();
}

async function refreshSpace() {
  try {
    const { storages } = await invoke("phone_info");
    if (phone) { phone.storages = storages; drawFrame(); }
  } catch { /* the next listing reports it */ }
}

function lost(e) {
  // Connect again by itself when copies wait for this phone.
  if (jobs.some(active)) tried.delete(phoneId);
  invoke("disconnect");
  show(null);
  problem(e);
}

function problem(e, id) {
  const box = $("#problem");
  box.hidden = !e;
  if (!e) return;
  box.replaceChildren(messageOf(e));
  if (e.code !== "busy") return;
  if (MAC) {
    box.append(
      " macOS often takes phones for Photos. Quit Photos, Image Capture and Android File Transfer, or let DroidFerry stop the macOS camera service (ptpcamerad). macOS starts it again by itself. After this, DroidFerry does it for you.",
      el("br"),
      el("button", {
        className: "main",
        textContent: "Stop it and connect",
        onclick: () => connect(id, true),
      }));
    $("button", box).focus();
  } else box.append(" Close other programs that show the phone's files, then try again.");
}

let connecting = false;
async function connect(id, takeOver = false) {
  if (connecting) return;
  let again = false;
  connecting = true;
  for (const b of $("#welcome").querySelectorAll("button")) b.disabled = true;
  try {
    const info = await invoke("connect", { id, takeOver });
    problem(null);
    if (takeOver) remember("takeOver", "yes");
    show(info, id);
  } catch (e) {
    problem(e, id);
    // Unlocking the phone does not announce itself, so keep asking.
    if (e.code === "locked" || e.code === "slow") tried.delete(id);
    // The user already allowed this once, so do not ask for every phone.
    if (e.code === "busy" && !takeOver && recall("takeOver", "")) again = true;
  }
  for (const b of $("#welcome").querySelectorAll("button")) b.disabled = false;
  connecting = false;
  if (again) await connect(id, true);
}

function drawLooking({ phones, charging, iphone }) {
  const only = !phones.length && charging.length > 0;
  $("#welcome").classList.toggle("charging", only);
  $("#welcome-title").textContent = only ? `${charging[0]} is only charging` : "Plug in your Android phone";
  $("#looking").textContent = phones.length ? ""
    : only ? "Choose File transfer on the phone, as shown here. Some phones call it Transfer files or MTP. DroidFerry then opens the phone by itself."
      : iphone ? "An iPhone or iPad is plugged in. DroidFerry is for Android phones; use Finder for an iPhone."
        : "Looking for your phone…";
  $("#looking").classList.toggle("searching", !phones.length && !only && !iphone);
}

const tried = new Set(); // phones that were already connected to by themselves
let misses = 0;
async function lookForPhones() {
  if (!connecting && !copying) {
    const answer = await invoke("find_phones").catch((e) => {
      if (!phone) problem(e);
      return null;
    });
    if (answer) {
      const found = answer.phones;
      if (!phone) drawLooking(answer);
      const ids = new Set(found.map((p) => p.id));
      for (const id of tried) if (!ids.has(id)) tried.delete(id);
      if (!phone) {
        if (!found.length) { $("#found").replaceChildren(); problem(null); }
        else $("#found").replaceChildren(...found.map((p) =>
          el("button", { className: "main", textContent: `Connect to ${p.name}`, onclick: () => connect(p.id) })));
        const fresh = found.find((p) => !tried.has(p.id));
        // Once the user let DroidFerry stop the camera service, do it at the
        // first try: without it the first try on a Mac is lost time.
        if (fresh) { tried.add(fresh.id); await connect(fresh.id, MAC && !!recall("takeOver", "")); }
      } else if (phoneId !== null) {
        misses = ids.has(phoneId) ? 0 : misses + 1;
        if (misses > 1) { misses = 0; lost({ message: "The phone was unplugged." }); }
      }
    }
  }
  // Look often while waiting for a phone, so that it opens soon after the
  // cable goes in; with a phone open this only notices that it left.
  setTimeout(lookForPhones, phone ? 2000 : 700);
}

// ---- Buttons ----

$("#help").onclick = async () => {
  const text = $("#trouble textarea");
  text.value = "Reading USB…";
  $("#copy-report").textContent = "Copy";
  $("#trouble").showModal();
  $("#copy-report").focus();
  text.value = await invoke("usb_report").catch(messageOf);
};
$("#copy-report").onclick = () => {
  $("#trouble textarea").select();
  // A notice would be hidden behind this dialog.
  $("#copy-report").textContent = document.execCommand("copy") ? "Copied" : "Press ⌘C to copy";
  $("#copy-report").focus();
};
$("#close-trouble").onclick = () => $("#trouble").close();
$("#disconnect").onclick = () => { invoke("disconnect"); show(null); };
$("#back").onclick = back;
$("#forward").onclick = forward;
$("#filter").oninput = () => {
  if (!search) return draw();
  // Not for every letter: each search asks the phone about all its folders.
  clearTimeout(searchTimer);
  if (!$("#filter").value.trim()) { stopSearch(); return draw(); }
  searchTimer = setTimeout(searchPhone, 400);
};
$("#filter").onkeydown = (e) => {
  if (e.key === "Enter" && $("#filter").value.trim()) { e.preventDefault(); searchPhone(); }
  if (e.key === "Escape" && search) { e.preventDefault(); stopSearch(); draw(); }
};
$("#scope-here").onclick = () => { clearTimeout(searchTimer); stopSearch(); draw(); };
$("#scope-all").onclick = searchPhone;
$("#import").onclick = importPhotos;
$("#as-grid").onclick = () => setView("grid");
$("#as-list").onclick = () => setView("list");
$("#new").onclick = newFolder;
$("#more").onclick = () => {
  if (!menuBox.hidden) return closeMenu();
  const { left, bottom } = $("#more").getBoundingClientRect();
  showMenu(left, bottom + 4, actions());
};
$("#copies-button").onclick = () => {
  const busy = jobs.some(held);
  for (const job of [...jobs]) if (!busy || held(job)) cancel(job);
};

/** Ask GitHub once for the number of the newest DroidFerry. Nothing else is sent. */
async function lookForUpdate() {
  try {
    const mine = await window.__TAURI__.app.getVersion();
    const answer = await fetch("https://api.github.com/repos/SahinurDEV/droidferry/releases/latest",
      { headers: { Accept: "application/vnd.github+json" } });
    if (!answer.ok) return;
    const newest = String((await answer.json()).tag_name ?? "").replace(/^v/, "");
    if (!/^\d+(\.\d+){1,3}$/.test(newest)) return;
    const [a, b] = [newest, mine].map((v) => v.split(".").map(Number));
    const at = a.findIndex((n, i) => n !== (b[i] ?? 0));
    if (at < 0 || a[at] < (b[at] ?? 0)) return;
    for (const button of document.querySelectorAll(".update")) {
      button.textContent = `Get DroidFerry ${newest}`;
      button.title = `You have ${mine}. This downloads the new one with your browser.`;
      button.hidden = false;
      button.onclick = () => invoke("get_update").then(
        () => notice("Your browser downloads the new DroidFerry. Open it and drag it to Applications."), complain);
    }
  } catch { /* no network: ask again the next time */ }
}
// Keys that work wherever the pointer is, as in Finder.
window.addEventListener("keydown", (e) => {
  if (!phone || !(MAC ? e.metaKey : e.ctrlKey) || $("dialog[open]") || !menuBox.hidden) return;
  const act = {
    N: e.shiftKey && newFolder, n: e.shiftKey && newFolder,
    f: () => $("#filter").focus(),
    1: () => setView("grid"), 2: () => setView("list"),
  }[e.key];
  if (!act) return;
  e.preventDefault();
  act();
});

(async () => {
  if (await invoke("wants_demo")) await connect(null);
  lookForPhones();
  lookForUpdate();
})();
