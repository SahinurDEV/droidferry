"use strict";
// The window. All file and phone access happens in Rust (src-tauri/src/lib.rs);
// names from the phone are untrusted and only ever shown through textContent.

const { invoke, Channel } = window.__TAURI__.core;
const $ = (q, root = document) => root.querySelector(q);

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

const ICONS = {
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  image: "M4 5h16v14H4zM4 16l4.5-4.5 4 4L16 12l4 4M15.5 9h.01",
  video: "M4 5h16v14H4zM10 9l5 3-5 3z",
  audio: "M9 17.5a2.5 2.5 0 1 1-2.5-2.5H9zM9 15V6l10-2v11M19 15.5a2.5 2.5 0 1 1-2.5-2.5H19z",
  file: "M6 3h8l4 4v14H6zM14 3v4h4",
};
const KINDS = [
  ["image", /\.(jpe?g|png|gif|webp|bmp|avif|heic|heif|dng)$/i],
  ["video", /\.(mp4|mkv|mov|avi|webm|3gp|m4v)$/i],
  ["audio", /\.(mp3|m4a|ogg|opus|flac|wav|aac)$/i],
];
const PREVIEW = /\.(jpe?g|png|gif|webp|bmp|avif)$/i;
const kindOf = (item) =>
  item.folder ? "folder" : (KINDS.find(([, re]) => re.test(item.name)) || ["file"])[0];

function icon(kind) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", ICONS[kind]);
  svg.append(path);
  return svg;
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
function notice(text) {
  const box = $("#notice");
  box.textContent = text;
  box.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => (box.hidden = true), 6000);
}
const messageOf = (e) => (e && e.message) || String(e);

/** Ask for a name (when `value` is given) or a yes. Resolves to null on cancel. */
function ask({ title, text = "", value, yes, danger = false }) {
  const box = $("#ask");
  const input = $("input", box);
  $("h2", box).textContent = title;
  $("p", box).textContent = text;
  $("p", box).hidden = !text;
  input.hidden = value === undefined;
  input.value = value ?? "";
  input.setAttribute("aria-label", title);
  const ok = $("button[value=yes]", box);
  ok.textContent = yes;
  ok.className = danger ? "main danger" : "main";
  box.returnValue = "";
  $("button[value=no]", box).onclick = () => box.close("");
  box.showModal();
  if (value === undefined) {
    // Enter must not delete by accident.
    (danger ? $("button[value=no]", box) : ok).focus();
  } else {
    const dot = value.lastIndexOf(".");
    input.focus();
    input.setSelectionRange(0, dot > 0 ? dot : value.length);
  }
  return new Promise((done) => {
    box.onclose = () => done(box.returnValue === "yes" ? (value === undefined ? true : input.value) : null);
  });
}

class Pane {
  constructor(root) {
    this.root = root;
    this.list = $(".files", root);
    this.items = [];
    this.shown = [];
    this.selected = new Set();
    this.cursor = -1;
    this.anchor = 0;
    this.sort = { key: "name", up: true };
    this.loads = 0;
    this.filter = $("input[type=search]", root);
    this.filter.oninput = () => this.draw();
    this.hidden = $("[data-do=hidden]", root);
    this.hidden.onchange = () => this.draw();
    $("[data-do=refresh]", root).onclick = () => this.load();
    $("[data-do=folder]", root).onclick = () => this.newFolder();
    this.list.onkeydown = (e) => this.key(e);
    this.list.onpointerdown = (e) => this.press(e);
    this.list.ondblclick = (e) => {
      const i = this.rowAt(e);
      if (i >= 0) this.open(this.shown[i]);
    };
  }

  rowAt(e) {
    const row = e.target.closest?.(".row");
    return row && this.list.contains(row) ? Number(row.dataset.i) : -1;
  }

  /** Reload the folder. Answers that arrive after a newer request are dropped. */
  async load({ quiet = false } = {}) {
    const mine = ++this.loads;
    if (!quiet) this.list.replaceChildren(el("p", { className: "empty", textContent: "Loading…" }));
    try {
      const items = await this.fetch();
      if (mine !== this.loads) return;
      this.items = items;
      this.draw();
    } catch (e) {
      if (mine !== this.loads) return;
      this.items = [];
      this.draw(messageOf(e));
      this.failed?.(e);
    }
  }

  draw(problem) {
    const want = this.filter.value.trim().toLowerCase();
    const { key, up } = this.sort;
    const order = (a, b) => (key === "size" ? a.size - b.size : key === "date" ? a.time - b.time : 0) || byName.compare(a.name, b.name);
    for (const i of this.items) i.time ??= i.modified ? Date.parse(i.modified) : 0;
    this.shown = this.items
      .filter((i) => (this.hidden.checked || !i.hidden) && i.name.toLowerCase().includes(want))
      .sort((a, b) => b.folder - a.folder || (up ? order(a, b) : order(b, a)));
    const ids = new Set(this.shown.map((i) => i.id));
    this.selected = new Set([...this.selected].filter((id) => ids.has(id)));
    this.cursor = Math.min(this.cursor, this.shown.length - 1);

    const head = (label, k) =>
      el("button", {
        className: k,
        tabIndex: -1,
        textContent: label + (key === k ? (up ? " ↑" : " ↓") : ""),
        onclick: () => { this.sort = { key: k, up: key === k ? !up : k === "name" }; this.draw(); },
      });
    const rows = this.shown.map((item, i) => this.row(item, i));
    const empty = problem || (want ? "Nothing here matches the filter." : "This folder is empty.");
    this.list.replaceChildren(
      el("div", { className: "heads" }, head("Name", "name"), head("Size", "size"), head("Modified", "date")),
      ...(rows.length ? rows : [el("p", { className: "empty", textContent: empty })]),
    );
    this.mark();
  }

  row(item, i) {
    const kind = kindOf(item);
    const pic = el("span", { className: "icon" }, icon(kind));
    const row = el("div", { className: `row ${kind}`, title: item.name },
      pic,
      el("span", { className: "name", textContent: item.name }),
      el("span", { className: "size", textContent: item.folder ? "" : bytes(item.size) }),
      el("span", { className: "date", textContent: item.time ? dates.format(item.time) : "" }));
    row.dataset.i = i;
    row.id = `${this.root.id}-${i}`;
    row.setAttribute("role", "option");
    if (kind === "image") this.picture?.(item, pic);
    return row;
  }

  mark() {
    for (const row of this.list.querySelectorAll(".row")) {
      const i = Number(row.dataset.i);
      const on = this.selected.has(this.shown[i].id);
      row.classList.toggle("on", on);
      row.classList.toggle("at", i === this.cursor);
      row.setAttribute("aria-selected", on);
    }
    if (this.cursor >= 0) this.list.setAttribute("aria-activedescendant", `${this.root.id}-${this.cursor}`);
    else this.list.removeAttribute("aria-activedescendant");
    const chosen = this.chosen();
    const size = chosen.reduce((n, i) => n + (i.folder ? 0 : i.size), 0);
    $("footer", this.root).textContent = chosen.length
      ? `${chosen.length} of ${count(this.shown.length)} selected${size ? `, ${bytes(size)}` : ""}`
      : count(this.shown.length);
    updateButtons();
  }

  chosen() { return this.shown.filter((i) => this.selected.has(i.id)); }

  pick(i, { add = false, range = false } = {}) {
    if (!add) this.selected.clear();
    if (range) {
      const [a, b] = [Math.min(this.anchor, i), Math.max(this.anchor, i)];
      for (const item of this.shown.slice(a, b + 1)) this.selected.add(item.id);
    } else {
      const { id } = this.shown[i];
      if (add && this.selected.has(id)) this.selected.delete(id);
      else this.selected.add(id);
      this.anchor = i;
    }
    this.cursor = i;
    this.mark();
  }

  press(e) {
    if (e.button !== 0 || e.target.closest(".heads")) return;
    const i = this.rowAt(e);
    if (i < 0) { this.selected.clear(); this.mark(); return; }
    const add = e.ctrlKey || e.metaKey;
    const wasOn = this.selected.has(this.shown[i].id);
    if (add || e.shiftKey || !wasOn) this.pick(i, { add, range: e.shiftKey });
    else { this.cursor = i; this.mark(); }
    // Pressing on a selection may start a drag, so narrow it only on release.
    drag(e, this, () => { if (wasOn && !add && !e.shiftKey) this.pick(i); });
  }

  key(e) {
    const last = this.shown.length - 1;
    const go = (i) => {
      if (last < 0) return;
      this.pick(Math.max(0, Math.min(last, i)), { range: e.shiftKey });
      this.list.children[this.cursor + 1]?.scrollIntoView({ block: "nearest" });
    };
    const ctrl = e.ctrlKey || e.metaKey;
    const act = {
      ArrowDown: () => go(this.cursor + 1),
      ArrowUp: () => go(this.cursor - 1),
      Home: () => go(0),
      End: () => go(last),
      Enter: () => this.shown[this.cursor] && this.open(this.shown[this.cursor]),
      Backspace: () => this.up(),
      Escape: () => { this.selected.clear(); this.mark(); },
      F5: () => this.load(),
      F2: () => this.rename?.(),
      Delete: () => this.remove?.(),
      " ": () => this.cursor >= 0 && this.pick(this.cursor, { add: true }),
      a: ctrl && (() => { this.selected = new Set(this.shown.map((i) => i.id)); this.mark(); }),
    }[e.key];
    if (!act || e.target !== this.list) return;
    e.preventDefault();
    act();
  }

  enter() {
    this.filter.value = "";
    this.selected.clear();
    this.cursor = -1;
    return this.load();
  }

  async open(item) {
    if (item.folder) return this.into(item);
    if (!PREVIEW.test(item.name)) return notice("Only pictures can be previewed. Copy the file to open it.");
    try {
      const src = await this.preview(item);
      const box = $("#preview");
      $("img", box).src = src;
      $("img", box).alt = item.name;
      $("figcaption", box).textContent = `${item.name}, ${bytes(item.size)}`;
      if (!box.open) box.showModal();
    } catch (e) { notice(messageOf(e)); }
  }

  async newFolder() {
    const name = await ask({ title: "New folder", value: "New folder", yes: "Create folder" });
    if (name === null) return;
    try { await this.create(name); await this.load({ quiet: true }); } catch (e) { notice(messageOf(e)); }
  }

  crumbs(parts) {
    const nav = $(".crumbs", this.root);
    nav.replaceChildren(...parts.flatMap(([name, go], i) => [
      ...(i ? [el("span", { textContent: "›" })] : []),
      el("button", { textContent: name, onclick: go }),
    ]));
    nav.scrollLeft = nav.scrollWidth;
  }
}

class PhonePane extends Pane {
  constructor(root) {
    super(root);
    this.info = null;
    this.trail = [];
    this.pictures = new Map();
    this.queue = [];
    this.watch = new IntersectionObserver((seen) => {
      for (const s of seen) if (s.isIntersecting) { this.watch.unobserve(s.target); this.queue.unshift(s.target); }
      this.drawPictures();
    }, { root: this.list, rootMargin: "80px" });
    $("[data-do=rename]", root).onclick = () => this.rename();
    $("[data-do=delete]", root).onclick = () => this.remove();
    $("#storage").onchange = (e) => this.useStorage(e.target.value);
  }

  get folder() { return this.trail.at(-1)?.id ?? "0"; }
  get store() { return this.info?.storages.find((s) => s.id === this.storage); }

  show(info) {
    this.info = info;
    const on = !!info;
    for (const q of [".bar", ".tools", ".files"]) $(q, this.root).hidden = !on;
    $("#welcome").hidden = on;
    $("#disconnect").hidden = !on;
    $("#phone-name").textContent = on ? info.name : "Phone";
    $("#storage").hidden = !on || info.storages.length < 2;
    $("#free").textContent = "";
    this.pictures.clear();
    this.queue = [];
    if (!on) {
      this.loads++;
      this.items = this.shown = [];
      this.selected.clear();
      this.cursor = -1;
      $("footer", this.root).textContent = "";
      return updateButtons();
    }
    $("[data-do=folder]", this.root).hidden = !info.can_create_folder;
    $("[data-do=rename]", this.root).hidden = !info.can_rename;
    $("[data-do=delete]", this.root).hidden = !info.can_delete;
    $("#storage").replaceChildren(...info.storages.map((s) => el("option", { value: s.id, textContent: s.name })));
    this.useStorage(info.storages[0].id);
  }

  useStorage(id) {
    this.storage = id;
    this.trail = [];
    this.space();
    this.list.focus();
    return this.enter();
  }

  space() {
    const s = this.store;
    $("#free").textContent = s?.total ? `${bytes(s.free)} free of ${bytes(s.total)}` : "";
  }

  async refreshSpace() {
    try { this.info.storages = (await invoke("phone_info")).storages; this.space(); } catch { /* the next listing reports it */ }
  }

  fetch() {
    const root = [this.store.name, () => { this.trail = []; this.enter(); }];
    this.crumbs([root, ...this.trail.map((f, i) => [f.name, () => { this.trail.length = i + 1; this.enter(); }])]);
    return invoke("list_phone", { storage: this.storage, folder: this.folder });
  }

  failed(e) {
    if (e.code !== "gone") return;
    invoke("disconnect");
    this.show(null);
    connectProblem(e);
  }

  into(item) { this.trail.push({ id: item.id, name: item.name }); return this.enter(); }
  up() { if (this.trail.pop()) this.enter(); }
  preview(item) { return invoke("preview_phone", { storage: this.storage, id: item.id }); }
  create(name) { return invoke("new_phone_folder", { storage: this.storage, folder: this.folder, name }); }

  async rename() {
    const [item, more] = this.chosen();
    if (!item || more || !this.info.can_rename) return;
    const name = await ask({ title: "Rename", value: item.name, yes: "Rename" });
    if (name === null || name === item.name) return;
    try {
      await invoke("rename_on_phone", { storage: this.storage, id: item.id, name });
      await this.load({ quiet: true });
    } catch (e) { notice(messageOf(e)); }
  }

  async remove() {
    const items = this.chosen();
    if (!items.length || !this.info.can_delete) return;
    const what = items.length === 1 ? `"${items[0].name}"` : count(items.length);
    const text = items.some((i) => i.folder)
      ? "Folders are deleted with everything inside them. This cannot be undone."
      : "This cannot be undone.";
    if (!(await ask({ title: `Delete ${what} from the phone?`, text, yes: "Delete", danger: true }))) return;
    try {
      await invoke("delete_on_phone", { storage: this.storage, ids: items.map((i) => i.id) });
      notice(`Deleted ${what}.`);
    } catch (e) { notice(messageOf(e)); }
    await this.load({ quiet: true });
    this.refreshSpace();
  }

  picture(item, box) {
    const known = this.pictures.get(item.id);
    if (known) box.replaceChildren(el("img", { src: known, alt: "" }));
    else if (known === undefined) { box.item = item; this.watch.observe(box); }
  }

  /** One at a time, newest first: the phone answers one question at a time,
      and what is on screen now matters more than what was scrolled past. */
  async drawPictures() {
    if (this.drawing) return;
    this.drawing = true;
    while (this.queue.length && !copying) {
      const box = this.queue.shift();
      if (!box.isConnected) continue;
      const src = await invoke("thumbnail", { storage: this.storage, id: box.item.id }).catch(() => null);
      this.pictures.set(box.item.id, src);
      if (src) box.replaceChildren(el("img", { src, alt: "" }));
    }
    this.drawing = false;
  }
}

class ComputerPane extends Pane {
  async start() {
    const places = await invoke("places");
    const menu = $("#places");
    menu.replaceChildren(
      el("option", { value: "", textContent: "Go to…" }),
      ...places.map((p) => el("option", { value: p.path, textContent: p.name })));
    menu.onchange = () => { if (menu.value) this.goto(menu.value); menu.value = ""; };
    this.goto(places[0].path);
  }

  goto(path) { this.path = path; return this.enter(); }

  async fetch() {
    const asked = this.path;
    const { path, parent, items } = await invoke("list_local", { path: asked });
    if (asked !== this.path) return items;
    this.parent = parent;
    const sep = path.includes("\\") ? "\\" : "/";
    const parts = [];
    let whole = "";
    for (const piece of path.split(sep)) {
      if (!piece && parts.length) continue;
      whole = whole && !whole.endsWith(sep) ? whole + sep + piece : whole + piece;
      if (!parts.length) whole = piece + sep;
      const target = whole;
      parts.push([piece || sep, () => this.goto(target)]);
    }
    this.crumbs(parts);
    return items;
  }

  into(item) { return this.goto(item.id); }
  up() { if (this.parent) this.goto(this.parent); }
  preview(item) { return invoke("preview_local", { path: item.id }); }
  create(name) { return invoke("new_local_folder", { folder: this.path, name }); }
}

// ---- Copying ----

let copying = null;
const waiting = [];

function updateButtons() {
  if (!phone || !computer) return;
  const chosen = phone.chosen().length;
  $("#to-computer").disabled = !chosen;
  $("#to-phone").disabled = !computer.chosen().length || !canReceive();
  $("[data-do=rename]", phone.root).disabled = chosen !== 1;
  $("[data-do=delete]", phone.root).disabled = !chosen;
}
const canReceive = () => !!phone.info?.can_upload && !!phone.store?.writable;

function copyToComputer() {
  const ids = phone.chosen().map((i) => i.id);
  if (ids.length) copy(`Copying ${count(ids.length)} to the computer`, "copy_to_computer", { storage: phone.storage, ids, dest: computer.path });
}

function copyToPhone(paths = computer.chosen().map((i) => i.id)) {
  if (!paths.length) return;
  if (!canReceive()) return notice(phone.info ? "This phone storage is read-only." : "Connect a phone first.");
  copy(`Copying ${count(paths.length)} to the phone`, "copy_to_phone", { storage: phone.storage, folder: phone.folder, paths });
}

function copy(title, command, args) {
  waiting.push({ id: crypto.randomUUID(), title, command, args });
  if (copying) dockTitle();
  else runCopies();
}

function dockTitle() {
  $("#dock-title").textContent = copying.title + (waiting.length ? ` (${waiting.length} more waiting)` : "");
}

async function runCopies() {
  while ((copying = waiting.shift())) {
    const job = copying;
    const began = performance.now();
    const water = $(".water");
    $("#dock").hidden = false;
    $("#dock-button").disabled = false;
    $("#dock-file").textContent = "Preparing…";
    $("#dock-numbers").textContent = "";
    water.style.setProperty("--done", "0%");
    dockTitle();
    const progress = new Channel();
    progress.onmessage = ({ file, done, total }) => {
      if (copying !== job) return;
      const percent = total ? (done / total) * 100 : 100;
      const speed = done / ((performance.now() - began) / 1000);
      $("#dock-file").textContent = file;
      $("#dock-numbers").textContent = `${bytes(done)} of ${bytes(total)}, ${bytes(speed)}/s`;
      water.style.setProperty("--done", `${percent}%`);
      water.setAttribute("aria-valuenow", Math.round(percent));
    };
    try {
      const n = await invoke(job.command, { transfer: job.id, progress, ...job.args });
      notice(`Copied ${count(n)}.`);
    } catch (e) {
      if (e.code === "cancelled") {
        waiting.length = 0;
        notice("Copy cancelled. Files that were already finished were kept.");
      } else notice(`Copy stopped. ${messageOf(e)}`);
    }
    if (job.command === "copy_to_computer") computer.load({ quiet: true });
    else if (phone.info) { phone.load({ quiet: true }); phone.refreshSpace(); }
  }
  $("#dock").hidden = true;
  phone.drawPictures();
}

// ---- Dragging between the panes ----
// Done with pointer events, because the window takes real file drops from
// Finder or Explorer, and that switches HTML drag and drop off.

function drag(start, from, click) {
  const to = from === phone ? computer : phone;
  const ghost = $("#ghost");
  let moving = false;
  const over = (e) => {
    const r = to.root.getBoundingClientRect();
    return e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
  };
  const move = (e) => {
    if (!moving && Math.hypot(e.clientX - start.clientX, e.clientY - start.clientY) < 6) return;
    if (!moving) {
      moving = true;
      ghost.textContent = `Copy ${count(from.chosen().length)}`;
      ghost.hidden = false;
    }
    ghost.style.left = `${e.clientX + 14}px`;
    ghost.style.top = `${e.clientY + 10}px`;
    to.root.classList.toggle("target", over(e));
  };
  const end = (e) => {
    stop.abort();
    ghost.hidden = true;
    to.root.classList.remove("target");
    if (e.type === "pointerup") {
      if (!moving) click();
      else if (over(e)) from === phone ? copyToComputer() : copyToPhone();
    }
  };
  const stop = new AbortController();
  for (const [type, fn] of [["pointermove", move], ["pointerup", end], ["pointercancel", end], ["blur", end]])
    window.addEventListener(type, fn, { signal: stop.signal });
}

window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  phone.root.classList.toggle("target", (payload.type === "enter" || payload.type === "over") && canReceive());
  if (payload.type === "drop") copyToPhone(payload.paths);
});

// ---- Connecting ----

function connectProblem(e, id) {
  const box = $("#connect-problem");
  box.hidden = !e;
  if (!e) return;
  box.replaceChildren(messageOf(e));
  if (e.code !== "busy") return;
  if (/Mac/.test(navigator.userAgent)) {
    box.append(
      " macOS often takes phones for Photos. Quit Photos, Image Capture and Android File Transfer, or let DroidFerry stop the macOS camera service (ptpcamerad). macOS starts it again by itself.",
      el("br"),
      el("button", {
        textContent: "Stop it and connect",
        onclick: async () => { await invoke("take_over_phone"); connect(id); },
      }));
  } else box.append(" Close other programs that show the phone's files, then try again.");
}

let connecting = false;
async function connect(id) {
  if (connecting) return;
  connecting = true;
  connectProblem(null);
  for (const b of $("#welcome").querySelectorAll("button")) b.disabled = true;
  try { phone.show(await invoke("connect", { id })); } catch (e) { connectProblem(e, id); }
  for (const b of $("#welcome").querySelectorAll("button")) b.disabled = false;
  connecting = false;
}

let foundBefore = "";
async function lookForPhones() {
  if (!phone.info && !connecting) {
    const found = await invoke("find_phones").catch(() => []);
    const now = JSON.stringify(found);
    if (now !== foundBefore) {
      foundBefore = now;
      connectProblem(null);
      $("#found").replaceChildren(...found.map((p) =>
        el("button", { className: "main", textContent: `Connect to ${p.name}`, onclick: () => connect(p.id) })));
    }
  }
  setTimeout(lookForPhones, 2000);
}

$("#demo").onclick = () => connect(null);
$("#disconnect").onclick = () => { invoke("disconnect"); phone.show(null); };
$("#to-computer").onclick = copyToComputer;
$("#to-phone").onclick = () => copyToPhone();
$("#dock-button").onclick = (e) => {
  e.target.disabled = true;
  if (copying) invoke("cancel_transfer", { transfer: copying.id });
};
$("#preview button").onclick = () => $("#preview").close();
$("#preview").onclose = () => $("#preview img").removeAttribute("src");
window.addEventListener("contextmenu", (e) => { if (!e.target.closest("input")) e.preventDefault(); });

let phone, computer;
phone = new PhonePane($("#phone"));
computer = new ComputerPane($("#computer"));
computer.start();
lookForPhones();
