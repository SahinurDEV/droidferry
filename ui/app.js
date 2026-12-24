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

// ---- The open folder ----

const list = $("#files");
let phone = null; // what "connect" answered
let phoneId = null; // null for the demo phone
let storage = "";
let trail = []; // [{ id, name }] below the storage root
let items = [];
let shown = [];
let selected = new Set();
let cursor = -1;
let anchor = 0;
let sort = { key: "name", up: true };
let view = recall("view", "grid");
let loads = 0;

const here = () => trail.at(-1)?.id ?? "0";
const store = () => phone?.storages.find((s) => s.id === storage);
const hereName = () => trail.at(-1)?.name ?? store()?.name ?? "";
const canReceive = () => !!phone?.can_upload && !!store()?.writable;
const chosen = () => shown.filter((i) => selected.has(i.id));

/** Reload the folder. Answers that arrive after a newer request are dropped. */
async function load({ quiet = false, select } = {}) {
  const mine = ++loads;
  drawCrumbs();
  if (!quiet) list.replaceChildren(el("p", { className: "empty", textContent: "Loading…" }));
  let problem;
  try {
    const answer = await invoke("list_phone", { storage, folder: here() });
    if (mine !== loads) return;
    items = answer;
  } catch (e) {
    if (mine !== loads) return;
    if (e.code === "gone") return lost(e);
    items = [];
    problem = messageOf(e);
  }
  if (select) selected = new Set(select);
  draw(problem);
  if (select) list.querySelector(".item.on")?.scrollIntoView({ block: "nearest" });
}

function enter() {
  $("#filter").value = "";
  selected.clear();
  cursor = -1;
  return load();
}
function into(item) { trail.push({ id: item.id, name: item.name }); return enter(); }
function up() { if (trail.pop()) enter(); }

function drawCrumbs() {
  const nav = $("#crumbs");
  const parts = [{ id: "0", name: store().name }, ...trail];
  nav.replaceChildren(...parts.flatMap(({ id, name }, i) => {
    const button = el("button", { textContent: name, onclick: () => { trail.length = i; enter(); } });
    button.dataset.folder = id;
    button.dataset.depth = i;
    return i ? [el("span", { textContent: "›" }), button] : [button];
  }));
  nav.scrollLeft = nav.scrollWidth;
  $("#up").disabled = !trail.length;
}

function draw(problem) {
  const want = $("#filter").value.trim().toLowerCase();
  const { key, up: rising } = sort;
  for (const i of items) i.time ??= i.modified ? Date.parse(i.modified) : 0;
  const order = (a, b) =>
    (key === "size" ? a.size - b.size : key === "date" ? a.time - b.time : 0) || byName.compare(a.name, b.name);
  shown = items
    .filter((i) => !i.hidden && i.name.toLowerCase().includes(want))
    .sort((a, b) => b.folder - a.folder || (rising ? order(a, b) : order(b, a)));
  selected = new Set(chosen().map((i) => i.id));
  cursor = Math.min(cursor, shown.length - 1);

  const head = (label, k) =>
    el("button", {
      className: k,
      tabIndex: -1,
      textContent: label + (key === k ? (rising ? " ↑" : " ↓") : ""),
      onclick: () => { sort = { key: k, up: key === k ? !rising : k === "name" }; draw(); },
    });
  const empty = problem || (want ? "Nothing here matches the filter."
    : canReceive() ? "This folder is empty. Drop files here to copy them to the phone." : "This folder is empty.");
  list.className = view;
  list.replaceChildren(
    el("div", { className: "heads" }, head("Name", "name"), head("Size", "size"), head("Modified", "date")),
    ...(shown.length ? shown.map(drawItem) : [el("p", { className: "empty", textContent: empty })]));
  $("#view").textContent = view === "grid" ? "Show as list" : "Show as icons";
  mark();
}

function drawItem(item, i) {
  const kind = kindOf(item);
  const pic = el("span", { className: "icon" }, icon(kind));
  const node = el("div", { className: `item ${kind}`, title: item.name },
    pic,
    el("span", { className: "name", textContent: item.name }),
    el("span", { className: "size", textContent: item.folder ? "" : bytes(item.size) }),
    el("span", { className: "date", textContent: item.time ? dates.format(item.time) : "" }));
  node.dataset.i = i;
  node.id = `item-${i}`;
  node.setAttribute("role", "option");
  if (kind === "image") wantPicture(item, pic);
  return node;
}

function mark() {
  for (const node of list.querySelectorAll(".item")) {
    const i = Number(node.dataset.i);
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
    ? `${some.length} of ${count(shown.length)} selected${size ? `, ${bytes(size)}` : ""}`
    : count(shown.length);
  $("#rename").hidden = some.length !== 1 || !phone.can_rename;
  $("#delete").hidden = !some.length || !phone.can_delete;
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

list.onclick = (e) => {
  if (e.target.closest(".heads")) return;
  const item = itemAt(e.target);
  if (item) return pick(shown.indexOf(item), { add: e.ctrlKey || e.metaKey, range: e.shiftKey });
  selected.clear();
  mark();
};
list.ondblclick = (e) => { const item = itemAt(e.target); if (item) open(item); };
list.onkeydown = (e) => {
  if (e.target !== list) return;
  const last = shown.length - 1;
  const go = (i) => {
    if (last < 0) return;
    pick(Math.max(0, Math.min(last, i)), { range: e.shiftKey });
    $(`#item-${cursor}`).scrollIntoView({ block: "nearest" });
  };
  const wide = () => {
    const nodes = [...list.querySelectorAll(".item")];
    const second = nodes.findIndex((n) => n.offsetTop !== nodes[0].offsetTop);
    return second < 0 ? nodes.length : second;
  };
  const grid = view === "grid";
  const ctrl = e.ctrlKey || e.metaKey;
  // Finder's shortcuts: a Mac keyboard has no forward Delete key.
  const finder = MAC && e.metaKey && { Backspace: remove, ArrowUp: up, ArrowDown: () => shown[cursor] && open(shown[cursor]) }[e.key];
  const act = finder || {
    ArrowDown: () => go(cursor < 0 ? 0 : cursor + (grid ? wide() : 1)),
    ArrowUp: () => go(cursor - (grid ? wide() : 1)),
    ArrowRight: grid && (() => go(cursor + 1)),
    ArrowLeft: grid && (() => go(cursor - 1)),
    Home: () => go(0),
    End: () => go(last),
    Enter: () => shown[cursor] && open(shown[cursor]),
    Backspace: up,
    Escape: () => { selected.clear(); mark(); },
    F5: () => load(),
    F2: rename,
    Delete: remove,
    " ": () => cursor >= 0 && pick(cursor, { add: true }),
    r: ctrl && (() => load()),
    a: ctrl && (() => { selected = new Set(shown.map((i) => i.id)); mark(); }),
  }[e.key];
  if (!act) return;
  e.preventDefault();
  act();
};

async function open(item) {
  if (item.folder) return into(item);
  if (!PREVIEW.test(item.name)) return notice("Only pictures can be previewed. Drag the file to your Mac to open it.");
  try {
    const src = await invoke("preview_phone", { storage, id: item.id });
    const box = $("#preview");
    $("img", box).src = src;
    $("img", box).alt = item.name;
    $("figcaption", box).textContent = `${item.name}, ${bytes(item.size)}`;
    if (!box.open) box.showModal();
  } catch (e) { complain(e); }
}

async function newFolder() {
  const name = await ask({ title: "New folder", value: "New folder", yes: "Create folder" });
  if (name === null) return;
  try { await load({ quiet: true, select: [await invoke("new_phone_folder", { storage, folder: here(), name })] }); } catch (e) { complain(e); }
}

async function rename() {
  const [item, more] = chosen();
  if (!item || more || !phone.can_rename) return;
  const name = await ask({ title: "Rename", value: item.name, yes: "Rename" });
  if (name === null || name === item.name) return;
  try {
    await invoke("rename_on_phone", { storage, id: item.id, name });
    await load({ quiet: true });
  } catch (e) { complain(e); }
}

async function remove() {
  const some = chosen();
  if (!some.length || !phone.can_delete) return;
  const what = some.length === 1 ? `"${some[0].name}"` : count(some.length);
  const text = some.some((i) => i.folder)
    ? "Folders are deleted with everything inside them. This cannot be undone."
    : "This cannot be undone.";
  if (!(await ask({ title: `Delete ${what} from the phone?`, text, yes: "Delete", danger: true }))) return;
  try {
    await invoke("delete_on_phone", { storage, ids: some.map((i) => i.id) });
    notice(`Deleted ${what}.`);
  } catch (e) { complain(e); }
  await load({ quiet: true });
  refreshSpace();
}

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
// is "waiting", "running", "done" or "failed".
const jobs = [];
let copying = null; // the job that runs now
let copies = 0;
let tidy;
const active = (job) => job.state === "waiting" || job.state === "running";

function copyToPhone(paths, folder = { id: here(), name: hereName(), names: trail.map((t) => t.name) }) {
  if (!paths.length) return notice("That app does not hand over a file. Drag it to the desktop first, then drop it here.");
  if (!phone) return notice("Connect a phone first, then drop the files again.");
  if (!canReceive()) return notice("This phone storage is read-only.");
  copy({
    title: `${count(paths.length)} to ${folder.name}`,
    command: "copy_to_phone",
    args: { storage, folder: folder.id, paths },
    folder,
    where: { storage: store().name, names: folder.names },
  });
}

function copy(job) {
  jobs.push(Object.assign(job, { id: String(++copies), state: "waiting", phone: phone.name }));
  runCopies();
}

async function runCopies() {
  drawJobs();
  if (copying) return;
  clearTimeout(tidy);
  let job;
  while (phone && (job = jobs.find((j) => j.state === "waiting" && j.phone === phone.name))) {
    copying = job;
    Object.assign(job, { state: "running", file: "Preparing…", done: 0, total: 0, marks: [] });
    drawJobs();
    await run(job);
    copying = null;
    drawJobs();
  }
  drawPictures();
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
    drawProgress(job);
  };
  try {
    if (job.stale) await locate(job);
    if (job.cancelled) throw { code: "cancelled" };
    job.result = await invoke(job.command, { transfer: job.id, progress, ...job.args });
    job.state = job.result.failed.length ? "failed" : "done";
  } catch (e) {
    if (job.cancelled) drop(job);
    else if (e.code === "cancelled" || !(await invoke("phone_info").then(() => true, () => false))) {
      // The phone went away. The copy goes on when it is back.
      Object.assign(job, { state: "waiting", stale: true });
      if (phone) lost({ message: "The phone was disconnected. Plug it in again, and the copies go on." });
    } else Object.assign(job, { state: "failed", result: null, problem: messageOf(e) });
  }
  if (job.folder && phone) {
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
  } else args.folder = job.folder.id = folder;
  job.stale = false;
}

/** Tell the Mac that files it waits for are not coming now. */
function forget(job) {
  if (job.args.files) invoke("forget_promises", { promises: job.args.files.map((f) => f.promise) });
}

function drop(...gone) {
  for (const job of gone) jobs.splice(jobs.indexOf(job), 1);
  drawJobs();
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
  if (job.state === "waiting") return phone?.name === job.phone ? "Waiting" : `Waits for ${job.phone}`;
  if (job.state === "running") {
    if (job.cancelled) return "Stopping…";
    if (!job.total) return job.file;
    const [from, at] = [job.marks[0], job.marks.at(-1)];
    const speed = at[0] - from[0] > 1000 ? ((at[1] - from[1]) / (at[0] - from[0])) * 1000 : 0;
    return [job.file, `${bytes(job.done)} of ${bytes(job.total)}`, speed && `${bytes(speed)}/s`, speed && left((job.total - job.done) / speed)]
      .filter(Boolean).join(" · ");
  }
  const result = job.result;
  if (!result) return job.problem;
  const [bad] = result.failed;
  if (bad) return `${count(result.failed.length, "file")} did not go. ${bad.name}: ${bad.message}`;
  if (!result.copied) return result.skipped ? "Already there, nothing to copy" : "Done";
  return `Copied ${count(result.copied, "file")}${result.skipped ? `, ${result.skipped} already there` : ""}`;
}

const percentOf = (job) => (job.total ? (job.done / job.total) * 100 : 0);

function drawJobs() {
  const busy = jobs.filter(active).length;
  $("#copies").hidden = !jobs.length;
  $("#copies-title").textContent = busy
    ? copying ? `Copying${busy > 1 ? `, ${busy - 1} more waiting` : ""}` : "Copies wait for the phone"
    : jobs.some((j) => j.state === "failed") ? "Some files did not go" : "Copies finished";
  $("#copies-button").textContent = busy ? "Cancel all" : "Clear";
  const rank = ["running", "waiting", "failed", "done"];
  $("#jobs").replaceChildren(...[...jobs].sort((a, b) => rank.indexOf(a.state) - rank.indexOf(b.state)).map(drawJob));
}

function drawJob(job) {
  const note = noteOf(job);
  const x = el("button", { className: "x", textContent: "×", onclick: () => cancel(job) });
  x.setAttribute("aria-label", active(job) ? `Cancel ${job.title}` : `Remove ${job.title} from the list`);
  x.title = active(job) ? "Cancel this copy" : "Remove from the list";
  x.disabled = !!job.cancelled;
  const row = el("li", { className: job.state },
    el("div", { className: "line" },
      el("strong", { textContent: job.title }),
      el("span", { className: "note", textContent: note, title: note }),
      ...(job.state === "failed" ? [el("button", { textContent: "Retry", onclick: () => retry(job) })] : []),
      x));
  if (job.state === "running") {
    row.append($("#water").content.cloneNode(true));
    $(".water", row).style.setProperty("--done", `${percentOf(job)}%`);
  }
  job.row = row;
  return row;
}

function drawProgress(job) {
  if (!job.row.isConnected) return;
  const note = noteOf(job);
  Object.assign($(".note", job.row), { textContent: note, title: note });
  const water = $(".water", job.row);
  water.style.setProperty("--done", `${percentOf(job)}%`);
  water.setAttribute("aria-valuenow", Math.round(percentOf(job)));
}

// ---- Dragging files out to the computer ----

let grab = null; // where the button went down on an item
let draggingOut = false;
let outgoing; // where on the phone the dragged files are

list.addEventListener("mousedown", (e) => {
  const item = e.button === 0 && !e.shiftKey && !e.ctrlKey && !e.metaKey && itemAt(e.target);
  grab = item ? { item, x: e.clientX, y: e.clientY } : null;
});
window.addEventListener("mouseup", () => (grab = null));
window.addEventListener("mousemove", async (e) => {
  if (!grab || Math.hypot(e.clientX - grab.x, e.clientY - grab.y) < 5) return;
  const { item } = grab;
  grab = null;
  if (!shown.includes(item)) return;
  if (!selected.has(item.id)) pick(shown.indexOf(item));
  const items = chosen().map(({ id, name, folder }) => ({ storage, id, name, folder }));
  outgoing = { storage: store().name, names: trail.map((t) => t.name) };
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
    job.title = `${count(files.length)} to ${files[0].path.split("/").at(-2) || "your Mac"}`;
    copy(job);
  }, 120);
});

// ---- Dropping files from anywhere on the computer ----

// Tauri reports physical pixels on Windows, but on macOS the position is
// already in the units that the page uses.
const scaleOf = () => (MAC ? 1 : window.devicePixelRatio);
const SPRING = 900; // hold files over a folder this long to open it

let held = null; // the folder under the held files: { id, name, node, opens }
let spring;

/** Where files would go at this point: a folder under it, or the open one. */
function targetAt({ x, y }) {
  const scale = scaleOf();
  const node = document.elementFromPoint(x / scale, y / scale);
  const item = itemAt(node);
  const names = trail.map((t) => t.name);
  if (item?.folder)
    return { id: item.id, name: item.name, names: [...names, item.name], node: node.closest(".item"), opens: () => into(item) };
  const crumb = node?.closest?.("#crumbs button");
  if (crumb && crumb.dataset.folder !== here()) {
    names.length = Number(crumb.dataset.depth);
    return { id: crumb.dataset.folder, name: crumb.textContent, names, node: crumb, opens: () => crumb.click() };
  }
  return { id: here(), name: hereName(), names, node: list };
}

function letGo() {
  clearTimeout(spring);
  held?.node.classList.remove("over");
  held = null;
  $("#dropping").hidden = true;
}

function holdOver(position) {
  if (!canReceive() || $("dialog[open]")) return letGo();
  const target = targetAt(position);
  if (held?.node !== target.node || held.id !== target.id) {
    letGo();
    held = target;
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
  pictures.clear();
  pictureQueue = [];
  if (!info) {
    // What still has to be copied waits for the phone to come back.
    for (const job of jobs.filter(active)) {
      job.stale = true;
      if (job.state === "waiting") forget(job);
    }
    return drawJobs();
  }
  $("#phone-name").textContent = info.name;
  $("#storage").hidden = info.storages.length < 2;
  $("#storage").replaceChildren(...info.storages.map((s) => el("option", { value: s.id, textContent: s.name })));
  useStorage(info.storages[0].id);
  runCopies();
}

function useStorage(id) {
  storage = id;
  trail = [];
  drawSpace();
  $("#new").hidden = !phone.can_create_folder;
  list.focus();
  return enter();
}

function drawSpace() {
  const s = store();
  $("#free").textContent = s?.total ? `${bytes(s.free)} free of ${bytes(s.total)}` : "";
}
async function refreshSpace() {
  try {
    const { storages } = await invoke("phone_info");
    if (phone) { phone.storages = storages; drawSpace(); }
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
        textContent: "Stop it and connect",
        onclick: () => connect(id, true),
      }));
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
  $("#looking").textContent = phones.length ? ""
    : charging.length
      ? `${charging[0]} is plugged in, but it is only charging. On the phone, swipe down, tap the USB notification and choose File transfer. DroidFerry then opens it by itself.`
      : iphone ? "An iPhone or iPad is plugged in. DroidFerry is for Android phones; use Finder for an iPhone."
      : "Looking for your phone… No phone on USB yet.";
  $("#looking").classList.toggle("found", !phones.length && !!charging.length);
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
        if (fresh) { tried.add(fresh.id); await connect(fresh.id); }
      } else if (phoneId !== null) {
        misses = ids.has(phoneId) ? 0 : misses + 1;
        if (misses > 1) { misses = 0; lost({ message: "The phone was unplugged." }); }
      }
    }
  }
  setTimeout(lookForPhones, 2000);
}

// ---- Buttons ----

$("#help").onclick = async () => {
  const text = $("#trouble textarea");
  text.value = "Reading USB…";
  $("#copy-report").textContent = "Copy";
  $("#trouble").showModal();
  text.value = await invoke("usb_report").catch(messageOf);
};
$("#copy-report").onclick = () => {
  $("#trouble textarea").select();
  // A notice would be hidden behind this dialog.
  $("#copy-report").textContent = document.execCommand("copy") ? "Copied" : "Press ⌘C to copy";
};
$("#close-trouble").onclick = () => $("#trouble").close();
$("#disconnect").onclick = () => { invoke("disconnect"); show(null); };
$("#storage").onchange = (e) => useStorage(e.target.value);
$("#up").onclick = up;
$("#filter").oninput = () => draw();
$("#view").onclick = () => { view = view === "grid" ? "list" : "grid"; remember("view", view); draw(); };
$("#new").onclick = newFolder;
$("#rename").onclick = rename;
$("#delete").onclick = remove;
$("#copies-button").onclick = () => {
  const busy = jobs.some(active);
  for (const job of [...jobs]) if (!busy || active(job)) cancel(job);
};
$("#preview button").onclick = () => $("#preview").close();
$("#preview").onclose = () => $("#preview img").removeAttribute("src");
window.addEventListener("contextmenu", (e) => { if (!e.target.closest("input")) e.preventDefault(); });

(async () => {
  if (await invoke("wants_demo")) await connect(null);
  lookForPhones();
})();
