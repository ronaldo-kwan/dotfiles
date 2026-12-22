// The dotfiles installer page: builds the picker from options.json (generated from the repo by
// scripts/build-site.py), and turns the picks into a one-line command. Laid out like the dot
// app's Apps page: categories down the side, cards with switches, the command in a bar at the
// bottom. Runs entirely in the browser. Shared with the docs site: common.js (loaded first).
"use strict";

const STORE = "dotfiles-site-v1";
const LISTS = ["groups", "apps", "ubuntu", "flatpaks"];
const FIELDS = ["gitname", "gitemail"];
let data;
let current = "setup"; // the category on show

// Shell single-quoting: 'it'\''s'
const sq = (s) => "'" + String(s).replace(/'/g, "'\\''") + "'";

// Starting points. Each returns whether an item is on.
const PRESETS = {
  everything: (item) => item.default !== false,
  essentials: (item) =>
    ["terminal", "desktop", "updates", "firewall", "dns", "nvidia", "firmware", "safety", "nosnapfirefox",
     "app:chrome", "app:code", "flatpak:org.mozilla.firefox", "flatpak:com.github.tchx84.Flatseal"].includes(item.token) ||
    item.token.startsWith("pkg:"),
  terminal: (item) => item.token === "terminal",
};

const SOURCES = { groups: "Setup", apps: "From its maker", ubuntu: "Ubuntu", flatpaks: "Flathub" };
// Whether an item starts switched on, from what this browser remembers. Something added to the
// page since then follows how you'd picked: your starting point, or on if you'd kept most things.
function startsOn(item, saved) {
  if (!saved.picked) return PRESETS.everything(item);
  if (saved.picked.includes(item.token)) return true;
  if (!saved.known || saved.known.includes(item.token)) return false;
  return Object.hasOwn(PRESETS, saved.base) && PRESETS[saved.base](item);
}
const allItems = () => LISTS.flatMap((id) => data[id]);
const boxes = () => [...document.querySelectorAll("#content input.sw")];

// The symbols on the cards' tiles: white strokes on a colour, like the dot app's add-on tiles.
const ICONS = {
  terminal: '<path d="M4 7l5 5-5 5M12 18h8"/>',
  palette: '<path d="M12 3a9 9 0 1 0 0 18c1.1 0 1.5-.8 1.5-1.6 0-1.2-1-1.6-1-2.6 0-.9.7-1.3 1.6-1.3H17a4 4 0 0 0 4-4c0-4.7-4-8.5-9-8.5Z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7" r="1"/><circle cx="15" cy="7.5" r="1"/>',
  refresh: '<path d="M20 11a8 8 0 0 0-14.3-4.6L4 8M4 4v4h4M4 13a8 8 0 0 0 14.3 4.6L20 16m0 4v-4h-4"/>',
  shield: '<path d="M12 3l8 3v6c0 4.5-3.4 8.3-8 9-4.6-.7-8-4.5-8-9V6z"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3Z"/>',
  chip: '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>',
  bolt: '<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>',
  lock: '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
  note: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5M9 13h7M9 17h5"/>',
  swap: '<path d="M7 7h12l-3-3M17 17H5l3 3"/>',
  code: '<path d="M9 8l-4 4 4 4M15 8l4 4-4 4"/>',
  sparkle: '<path d="M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z"/>',
  chat: '<path d="M4 5h16v11H9l-5 4z"/>',
  record: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.5"/>',
  doc: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5"/>',
  gamepad: '<path d="M7 8h10a4 4 0 0 1 4 4v1a3 3 0 0 1-5.4 1.8L14.5 13h-5l-1.1 1.8A3 3 0 0 1 3 13v-1a4 4 0 0 1 4-4Z"/><path d="M8 10v3M6.5 11.5h3"/>',
  archive: '<rect x="3" y="4" width="18" height="5" rx="1"/><path d="M5 9v10h14V9M10 13h4"/>',
  cloud: '<path d="M7 18h10a4 4 0 0 0 .5-8A6 6 0 0 0 6 9.5 4.3 4.3 0 0 0 7 18Z"/>',
  puzzle: '<path d="M10 4a2 2 0 0 1 4 0v2h4v4h-2a2 2 0 0 0 0 4h2v4h-4v-2a2 2 0 0 0-4 0v2H6v-4h2a2 2 0 0 0 0-4H6V6h4z"/>',
  bag: '<path d="M5 8h14l-1 12H6z"/><path d="M9 8V6a3 3 0 0 1 6 0v2"/>',
  sliders: '<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>',
  image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="2"/><path d="M21 16l-5-5-9 9"/>',
  sound: '<path d="M4 10v4h4l5 4V6L8 10z"/><path d="M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12"/>',
  download: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
  play: '<path d="M8 5l11 7-11 7z"/>',
  gauge: '<path d="M4 18a8 8 0 1 1 16 0"/><path d="M12 18l4-6"/>',
  font: '<path d="M4 19l5-14 5 14M6 14h6M15 19v-6a3 3 0 0 1 6 0v6M15 16h6"/>',
  film: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 5v14M17 5v14M3 9h4M3 15h4M17 9h4M17 15h4"/>',
  box: '<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M12 12l8-4.5M12 12v9M12 12L4 7.5"/>',
  layers: '<path d="M12 3l9 5-9 5-9-5z"/><path d="M3 13l9 5 9-5"/>',
  book: '<path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2z"/><path d="M4 21V5"/>',
  key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l9-9M16 7l3 3"/>',
  monitor: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
  calendar: '<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M3 10h18M8 3v4M16 3v4"/>',
  wave: '<path d="M3 12h2M7 8v8M11 5v14M15 9v6M19 11v2"/>',
  music: '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>',
};

// Each tile gets one of GNOME's colours, the same one every time for the same name.
const COLOURS = ["#3584e4", "#2190a4", "#3a944a", "#c88800", "#ed5b00", "#e62d42", "#d56199", "#9141ac", "#6f8396", "#865e3c"];
function colour(name) {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.codePointAt(0)) >>> 0;
  return COLOURS[h % COLOURS.length];
}

function svg(paths, cls) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  el.setAttribute("viewBox", "0 0 24 24");
  el.setAttribute("aria-hidden", "true");
  if (cls) el.setAttribute("class", cls);
  el.innerHTML = paths; // our own constants above, never page data
  return el;
}

// One card: the tile, the name, what it does, where it comes from, and its switch.
function card(item, source, checked) {
  const label = document.createElement("label");
  label.className = "card";
  const tile = document.createElement("span");
  tile.className = "tile";
  tile.style.background = colour(item.name);
  tile.append(svg(ICONS[item.icon] || ICONS.box));
  const text = document.createElement("span");
  text.className = "t";
  const b = document.createElement("b");
  b.textContent = item.name;
  text.append(b);
  if (item.desc) {
    const small = document.createElement("span");
    small.className = "s";
    small.textContent = item.desc;
    text.append(small);
  }
  const src = document.createElement("span");
  src.className = "src";
  src.textContent = item.id ? `${SOURCES[source]} · ${item.id}` : SOURCES[source];
  text.append(src);
  const box = document.createElement("input");
  box.type = "checkbox";
  box.className = "sw";
  box.value = item.token;
  box.checked = checked;
  box.setAttribute("aria-label", item.name);
  box.addEventListener("change", update);
  label.append(tile, text, box);
  return label;
}

function load() {
  try { return JSON.parse(localStorage.getItem(STORE)) || {}; } catch { return {}; }
}
function save(state) {
  try { localStorage.setItem(STORE, JSON.stringify(state)); } catch { /* private mode: fine */ }
}

// Every category is a section of cards, and only the picked one shows, but all of them hold their
// switches, so the command always sees every pick.
function build(saved) {
  const sections = data.categories.map((cat) => {
    const sec = document.createElement("section");
    sec.className = "cat";
    sec.id = `cat-${cat.id}`;
    sec.setAttribute("role", "tabpanel");
    sec.setAttribute("aria-labelledby", `tab-${cat.id}`);
    const head = document.createElement("div");
    head.className = "ch";
    const words = document.createElement("div");
    words.append(Object.assign(document.createElement("h2"), { textContent: cat.name }));
    if (cat.note) words.append(Object.assign(document.createElement("p"), { textContent: cat.note }));
    head.append(words);
    for (const [word, value] of [["All on", true], ["All off", false]]) {
      const btn = Object.assign(document.createElement("button"), { type: "button", className: "pill", textContent: word });
      btn.setAttribute("aria-label", `${word}: ${cat.name}`);
      btn.addEventListener("click", () => {
        sec.querySelectorAll("input.sw").forEach((i) => { i.checked = value; });
        update();
      });
      head.append(btn);
    }
    const cards = document.createElement("div");
    cards.className = "cards";
    for (const id of LISTS) {
      for (const item of data[id]) if (item.cat === cat.id) cards.append(card(item, id, startsOn(item, saved)));
    }
    sec.append(head, cards);
    return sec;
  });
  $("content").replaceChildren(...sections);

  $("cats").replaceChildren(...data.categories.map((cat) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "side";
    btn.id = `tab-${cat.id}`;
    btn.dataset.cat = cat.id;
    btn.setAttribute("role", "tab");
    btn.setAttribute("aria-controls", `cat-${cat.id}`);
    btn.append(cat.name, Object.assign(document.createElement("small"), { className: "n" }));
    btn.addEventListener("click", () => show(cat.id, true));
    return btn;
  }));

  for (const [name, rule] of Object.entries(PRESETS)) {
    document.querySelector(`[data-preset-count="${name}"]`).textContent = allItems().filter(rule).length;
  }
  document.querySelectorAll('input[name="preset"]').forEach((radio) => {
    radio.addEventListener("change", () => {
      const on = new Set(allItems().filter(PRESETS[radio.value]).map((i) => i.token));
      boxes().forEach((b) => { b.checked = on.has(b.value); });
      update();
    });
  });

  for (const id of FIELDS) {
    if (saved[id] !== undefined) $(id).value = saved[id];
    $(id).addEventListener("input", update);
  }
  if (saved.gitname || saved.gitemail) $("sec-you").open = true;

  // "The latest release" switch, only when there is one (off unless you ticked it before).
  if (data.release) {
    $("release-name").textContent = `Set up from the latest release (${data.release})`;
    $("release").checked = saved.release === true;
    $("release-row").hidden = false;
    $("release").addEventListener("change", update);
  }
}

// Show one category. On a phone, bring its cards into view.
function show(id, scroll) {
  current = id;
  document.querySelectorAll("#content .cat").forEach((sec) => { sec.hidden = sec.id !== `cat-${id}`; });
  document.querySelectorAll("#cats .side").forEach((btn) => {
    const on = btn.dataset.cat === id;
    btn.classList.toggle("sel", on);
    btn.setAttribute("aria-selected", String(on));
    btn.tabIndex = on ? 0 : -1;
  });
  if (scroll && matchMedia("(max-width: 760px)").matches) $("content").scrollIntoView({ block: "start", behavior: CALM ? "auto" : "smooth" });
}

// Check the typed fields. Returns whether the command can be made (the name and email are fine).
function validate() {
  const rules = {
    gitname: [(v) => !/[\n\r]/.test(v), "One line, please."],
    gitemail: [(v) => v === "" || /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(v), "That doesn't look like an email address."],
  };
  const good = {};
  for (const [id, [test, msg]] of Object.entries(rules)) {
    good[id] = test($(id).value.trim());
    $(id).setAttribute("aria-invalid", String(!good[id]));
    $(id + "-err").textContent = good[id] ? "" : msg;
  }
  const name = $("gitname").value.trim(), email = $("gitemail").value.trim();
  if ((name === "") !== (email === "")) {
    const missing = name ? "gitemail" : "gitname";
    good[missing] = false;
    $(missing + "-err").textContent = "Fill in both, or leave both empty.";
  }
  return { cmd: good.gitname && good.gitemail };
}

// In the lists' own order (Setup, makers, Ubuntu, Flathub), not the page's, so the same picks
// always make the same command.
function picks() {
  const order = new Map(allItems().map((item, n) => [item.token, n]));
  const all = boxes().sort((a, b) => order.get(a.value) - order.get(b.value));
  return { all, on: all.filter((i) => i.checked).map((i) => i.value),
           off: all.filter((i) => !i.checked).map((i) => i.value) };
}

// The variables bootstrap.sh and the dot app read.
function settings(on, total, off) {
  const vars = [];
  // Everything picked: nothing to say. Otherwise whichever list is shorter.
  if (off.length && off.join(" ").length <= on.join(" ").length) vars.push(["DOTFILES_SKIP", off.join(" ")]);
  else if (off.length) vars.push(["DOTFILES_CHOICES", on.join(" ")]);
  const name = $("gitname").value.trim(), email = $("gitemail").value.trim();
  if (name && email) vars.push(["DOTFILES_GIT_NAME", name], ["DOTFILES_GIT_EMAIL", email]);
  // Set up from the latest release instead of main (bootstrap.sh switches to it).
  if (data.release && $("release").checked) vars.push(["DOTFILES_REF", data.release]);
  return vars;
}

// --yes: the picks on this page are the answers, so setup doesn't ask how to answer.
// Returned as [text, colour class] pieces. Joined, they are the command exactly.
function command(vars) {
  const parts = [];
  for (const [k, v] of vars) parts.push([k, "t-var"], ["=", ""], [sq(v), "t-val"], [" ", ""]);
  parts.push(["bash", "t-cmd"], [" <(", ""], ["wget", "t-cmd"], [" -qO- ", ""], [`${data.raw}/bootstrap.sh`, "t-url"], [") ", ""], ["--yes", "t-flag"]);
  return parts;
}

function paint(pre, parts) {
  pre.replaceChildren(...parts.map(([text, cls]) => {
    if (!cls) return document.createTextNode(text);
    const span = document.createElement("span");
    span.className = cls;
    span.textContent = text;
    return span;
  }));
}

// Which preset the current picks match, if any.
function matchingPreset(on) {
  const set = new Set(on);
  for (const [name, rule] of Object.entries(PRESETS)) {
    if (allItems().every((i) => rule(i) === set.has(i.token))) return name;
  }
  return "custom";
}

// The picks in words: what's left out, or what's in when that's shorter.
function inWords(on, off) {
  const names = (tokens) => {
    const byToken = new Map(allItems().map((i) => [i.token, i.name]));
    const list = tokens.map((t) => byToken.get(t));
    if (list.length <= 3) return list.join(", ").replace(/, ([^,]*)$/, " and $1");
    return `${list.slice(0, 2).join(", ")} and ${list.length - 2} more`;
  };
  if (!off.length) return `All ${on.length} things.`;
  if (!on.length) return "Nothing yet: switch something on.";
  return off.length <= on.length ? `Everything except ${names(off)}.` : `Only ${names(on)}.`;
}

function update() {
  const { all, on, off } = picks();
  const ok = validate();
  const vars = settings(on, all.length, off);

  // Nothing picked has no command: to bootstrap.sh, no choices means everything.
  const ready = ok.cmd && on.length > 0;
  if (ready) paint($("cmd"), command(vars));
  else if (ok.cmd) paint($("cmd"), [["Switch something on first.", "t-err"]]);
  else paint($("cmd"), [["Fix your name and email for git first (below).", "t-err"]]);
  $("copy-cmd").disabled = !ready;
  if (!ok.cmd) { $("sec-you").open = true; openSheet(true); }
  $("cmd-status").textContent = "";
  $("cmd-status").classList.remove("bad");

  // The bar, its ring, and each category's count in the sidebar.
  $("count").textContent = `${on.length} of ${all.length} picked`;
  $("summary").textContent = inWords(on, off);
  $("ring").style.setProperty("--p", String(all.length ? on.length / all.length : 0));
  for (const btn of document.querySelectorAll("#cats .side")) {
    const list = [...$(`cat-${btn.dataset.cat}`).querySelectorAll("input.sw")];
    btn.querySelector(".n").textContent = `${list.filter((i) => i.checked).length} of ${list.length}`;
  }
  const name = $("gitname").value.trim();
  $("you-badge").textContent = name && ok.cmd ? name : "optional: otherwise setup asks once";

  const preset = matchingPreset(on);
  document.querySelectorAll('input[name="preset"]').forEach((r) => { r.checked = r.value === preset; });
  $("own").hidden = preset !== "custom";

  const base = preset !== "custom" ? preset : off.length <= on.length ? "everything" : "";
  const state = { picked: on, known: all.map((i) => i.value), base, release: $("release").checked };
  for (const id of FIELDS) state[id] = $(id).value;
  save(state);
}

function openSheet(open) {
  $("sheet").hidden = !open;
  $("show-verb").textContent = open ? "Hide" : "Show";
  $("show-cmd").setAttribute("aria-expanded", String(open));
}

let copiedTimer;
async function copy() {
  const btn = $("copy-cmd");
  try {
    await navigator.clipboard.writeText($("cmd").textContent);
    $("cmd-status").textContent = "";
    btn.classList.add("copied");
    clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => btn.classList.remove("copied"), 2000);
    toast("Copied. Paste it into the new computer's terminal.");
  } catch {
    openSheet(true);
    const range = document.createRange();
    range.selectNodeContents($("cmd"));
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    $("cmd-status").textContent = "Selected: press Ctrl+C to copy.";
  }
}

// The sidebar's categories: arrow keys move between them, like tabs.
function setupKeys() {
  $("cats").addEventListener("keydown", (e) => {
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const ids = data.categories.map((c) => c.id);
    const next = ids[(ids.indexOf(current) + step + ids.length) % ids.length];
    show(next, false);
    $(`tab-${next}`).focus();
  });
  addEventListener("keydown", (e) => { if (e.key === "Escape" && !$("sheet").hidden) openSheet(false); });
}

// The docs used to be on this page: send their old addresses (#doc-…) to the docs site.
if (/^#docs?(-|$)/.test(location.hash)) location.replace("docs/" + location.hash.replace(/^#docs?-?/, "#").replace(/^#$/, ""));

setupTheme();

fetch("options.json")
  .then((r) => r.json())
  .then((json) => {
    data = json;
    build(load());
    // An old link to a section (#sec-apps, #installer): the closest category, or the command.
    const old = { "#sec-apps": "internet", "#sec-ubuntu": "system", "#sec-flatpaks": "media" }[location.hash];
    show(old || "setup", false);
    $("copy-cmd").addEventListener("click", copy);
    $("show-cmd").addEventListener("click", () => openSheet($("sheet").hidden));
    $("reset").addEventListener("click", () => { save({}); location.reload(); });
    setupKeys();
    update();
    if (location.hash === "#installer") openSheet(true);
  })
  .catch(() => {
    openSheet(true);
    paint($("cmd"), [["Couldn't load the options. Reload the page.", "t-err"]]);
    $("cmd-status").textContent = "Couldn't load the options.";
    $("cmd-status").classList.add("bad");
  });
