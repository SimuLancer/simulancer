"use strict";
// The Documentation page (/documentation): the project's pages, for everyone who uses the model.
// The home page is README.md and the others are docs/<page>.md; they link to each other with
// plain relative links, as on GitHub (issue #177). It opens on the published version, the one the
// Simulation page runs, so whoever compares scenarios reads the assumptions behind the numbers.
// Engineers edit the working copy: saving makes a version with only the documentation changed,
// however many pages were edited.

const DOCS_TEMPLATE = `# Purpose
What question the model answers, and for whom.

## Modeling assumptions
- Why an object or rule is modeled the way it is.

## Business rules
- How the real system decides (priorities, routing, schedules).

## Data
Where the numbers come from, and when they were measured.

## Not modeled
- What was left out, and why it doesn't matter for the question.`;

/** The working copy in the version picker: the last saved version, published or not. */
const WORKING = "working";

const state = {
  project: null,
  version: null,      // a published version's name (v3), or WORKING
  detail: null,       // GET /projects/{id}?version=...
  versions: [],       // published versions, newest first
  modeler: true,
  page: "",           // the page shown: "" is the home page (README.md)
  editing: false,     // the editor is open (on the working copy)
  edits: {},          // page -> { text, html, links, before, conflict }: what's changed and not saved, new pages too.
                      // before: the saved text it started from (null: none); conflict: someone saved another since
  message: "",        // the version message, while editing
  query: "",          // the search in the list of pages
  creating: null,     // { title, error }: the new page form
  renaming: null,     // { title, error }: renaming the current page
  status: null,       // { kind, text }
  images: [],         // the working copy's images: { name, size }
  imageLimit: 0,      // the largest image taken, in bytes
};

const enc = encodeURIComponent;

async function openProject(id, version = null) {
  // The working copy is for who builds the model; the others start from what's published.
  let { ok, status, data: working } = await api("GET", `projects/${enc(id)}`);
  if (status === 403) ({ ok, data: working } = await api("GET", `projects/${enc(id)}?version=latest`));
  if (!ok) return projectMissing(document.getElementById("main"), working.error || `The project ${id} can't be opened.`);
  state.modeler = working.access.modeling;
  state.versions = [...(working.versions || [])].sort((a, b) => b.number - a.number);
  // The published version by default; the working copy before anything is published.
  state.version = version || (state.versions.length ? state.versions[0].name : WORKING);
  if (state.version === WORKING) state.detail = working;
  else {
    const { ok: found, data } = await api("GET", `projects/${enc(id)}?version=${enc(state.version)}`);
    if (!found) return projectMissing(document.getElementById("main"), data.error || `Version ${state.version} can't be opened.`);
    state.detail = data;
  }
  state.project = id;
  if (state.modeler && state.version === WORKING) await loadImages();
  showProjectName(working, PAGES.documentation);
  render();
}

/** Reads the working copy again, keeping the edits. */
async function refresh() {
  const { ok, data } = await api("GET", `projects/${enc(state.project)}`);
  if (ok && state.version === WORKING) state.detail = data;
  return ok;
}

/** A page's saved text; null when there's no such page. */
const savedText = page => (state.detail.pages || []).find(p => p.page === page)?.text ?? null;

/** The edit of a page, or a new one from the page as it's saved. */
function editOf(page) {
  const p = pageOf(page);
  return state.edits[page] || { html: p?.html || "", links: p?.links || [], before: savedText(page) };
}

async function loadImages() {
  const { ok, data } = await api("GET", `projects/${enc(state.project)}/images`);
  state.images = ok ? data.images : [];
  state.imageLimit = ok ? data.limit : 0;
}

// --- pages -------------------------------------------------------------------------------------

/** Every page, as saved with the edits on top, new pages included: home first, then by title. */
function pages() {
  const saved = state.detail.pages || [{ page: "", title: "Home", text: "", html: "", links: [] }];
  const list = saved.map(p => {
    const e = state.edits[p.page];
    return e ? { ...p, ...e, title: titleOf(e.text, p.page), changed: e.text !== p.text } : p;
  });
  for (const [page, e] of Object.entries(state.edits)) {
    if (!saved.some(p => p.page === page)) list.push({ page, file: `docs/${page}.md`, ...e, title: titleOf(e.text, page), changed: true, fresh: true });
  }
  const [home, ...others] = list;
  others.sort((a, b) => a.title.toLowerCase().localeCompare(b.title.toLowerCase()));
  return [home, ...others];
}

function pageOf(name) {
  return pages().find(p => p.page === name) || null;
}

/** A page's title: its first top-level heading (as the server reads it, for the usual cases). */
function titleOf(text, page) {
  const m = /^#[ \t]+(.+?)[ \t#]*$/m.exec(text || "");
  return m ? m[1].replace(/[*_`]/g, "").trim() : page === "" ? "Home" : page;
}

/** What a page in the list is called: the home page is always Home. */
function listName(p) {
  return p.page === "" ? "Home" : p.title;
}

/** A page name for a title: "Regras de negócio" -> "regras-de-negocio", not taken by another page. */
function nameFor(title, except = null) {
  const base = title.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase()
    .replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 60) || "page";
  const taken = new Set(pages().map(p => p.page).filter(p => p !== except));
  let name = base;
  for (let i = 2; taken.has(name); i++) name = `${base}-${i}`;
  return name;
}

function changedPages() {
  return pages().filter(p => p.changed);
}

/** Shows `page` (and the section `hash`), keeping the address in step. */
function go(page, hash = "", push = true, keepStatus = false) {
  state.page = page;
  state.creating = null;
  state.renaming = null;
  if (!keepStatus) state.status = null;
  if (push) history.pushState({ page }, "", address(page) + hash);
  render();
  const target = hash && document.getElementById(decodeURIComponent(hash.slice(1)));
  if (target) target.scrollIntoView();
  else document.getElementById("main").scrollTop = 0;
}

function address(page) {
  const q = new URLSearchParams({ project: state.project });
  if (state.version && state.version !== (state.versions[0]?.name || WORKING)) q.set("version", state.version);
  if (page) q.set("page", page);
  return `documentation?${q}`;
}

window.addEventListener("popstate", () => {
  const page = new URLSearchParams(location.search).get("page") || "";
  go(page, location.hash, false);
});

// --- rendering ---------------------------------------------------------------------------------

function render() {
  renderPages();
  const main = document.getElementById("main");
  const p = pageOf(state.page);
  announceMessage(state.status);
  main.replaceChildren(...[
    toolbar(p),
    state.renaming ? renameForm(p) : null,
    state.status ? el("div", { class: `status ${state.status.kind === "ok" ? "ok" : ""}` }, state.status.text) : null,
    !p ? missing() : state.editing ? editor(p) : view(p),
  ].filter(Boolean));
  if (state.editing && p) {
    const box = document.getElementById("doc-text");
    if (box && state.focus) { box.focus(); state.focus = false; }
  }
}

/** The list of pages on the left, with a search and, for engineers, New page. */
function renderPages() {
  const aside = document.getElementById("pages");
  const q = state.query.trim().toLowerCase();
  const all = pages();
  const shown = q ? all.filter(p => listName(p).toLowerCase().includes(q) || (p.text || "").toLowerCase().includes(q)) : all;
  const editable = state.modeler && state.version === WORKING;
  aside.replaceChildren(...[
    el("h2", {}, "Pages"),
    el("input", { id: "doc-search", type: "search", placeholder: "Search the pages", "aria-label": "Search the pages", value: state.query,
      oninput: ev => { state.query = ev.target.value; renderPages(); const s = document.getElementById("doc-search"); s.focus(); s.setSelectionRange(s.value.length, s.value.length); } }),
    el("div", { class: "list doc-pages" },
      shown.map(p => el("button", {
        class: p.page === state.page ? "current" : null, "data-page": p.page,
        title: p.page === "" ? "README.md" : `docs/${p.page}.md`,
        onclick: () => go(p.page),
      }, listName(p), p.changed ? el("span", { class: "unsaved-dot", title: "Not saved yet" }, " •") : null,
        q ? el("span", { class: "sub" }, snippet(p, q)) : null)),
      q && !shown.length ? el("p", { class: "hint" }, "No page has it.") : null),
    editable && !state.creating ? el("button", { id: "doc-new", class: "link doc-new", onclick: () => { state.creating = { title: "", error: null }; renderPages(); document.getElementById("doc-new-title").focus(); } }, "+ New page") : null,
    editable && state.creating ? newPageForm() : null,
    editable ? unusedImages() : null,
  ].filter(Boolean));
}

/** The images no page shows (#179), to remove them; the pages being edited count. */
function unusedImages() {
  const used = new Set(pages().flatMap(p => p.images || []));
  const unused = state.images.filter(i => !used.has(i.name));
  if (!unused.length) return null;
  return el("div", { class: "doc-images", id: "unused-images" },
    el("h3", {}, "Images no page shows"),
    el("div", { class: "list" }, unused.map(i => el("div", { class: "run-item" },
      el("a", { href: `${API}/projects/${enc(state.project)}/images/${enc(i.name)}`, target: "_blank", rel: "noopener", title: `${i.name}, ${size(i.size)}` }, i.name),
      el("button", { class: "trash", "data-image": i.name, title: `Remove ${i.name}`, "aria-label": `Remove ${i.name}`, onclick: () => removeImage(i.name) },
        svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12" })))))));
}

async function removeImage(name) {
  if (!confirm(`Remove ${name} from the project? Earlier versions keep it.`)) return;
  const { ok, data } = await api("DELETE", `projects/${enc(state.project)}/images/${enc(name)}`);
  state.status = ok ? { kind: "ok", text: `Saved: ${data.saved.message}.` } : { kind: "error", text: data.error || `Couldn't remove ${name}.` };
  await loadImages();
  render();
}

const size = bytes => bytes >= 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;

// --- images (#179) -------------------------------------------------------------------------------

const IMAGE_TYPES = { "image/png": "png", "image/jpeg": "jpg", "image/gif": "gif", "image/webp": "webp" };

/** A free name for an image: from its file's name, or the page's for a pasted one. */
function imageName(file) {
  const ext = IMAGE_TYPES[file.type];
  const given = (file.name || "").replace(/\.[^.]*$/, "");
  const base = (given && given !== "image" ? given : state.page || "home").normalize("NFD").replace(/[\u0300-\u036f]/g, "")
    .toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 50) || "image";
  const taken = new Set(state.images.map(i => i.name));
  let name = `${base}.${ext}`;
  for (let i = 2; taken.has(name); i++) name = `${base}-${i}.${ext}`;
  return name;
}

/** Adds images to the project (each a version of its own) and writes them in the page at the
 *  cursor, like `![Front door](images/front-door.jpg)`. */
async function addImages(page, files) {
  const box = document.getElementById("doc-text");
  for (const file of files) {
    if (!IMAGE_TYPES[file.type]) {
      state.status = { kind: "error", text: `${file.name || "That file"} isn't a PNG, JPEG, GIF or WebP image${file.type === "image/svg+xml" ? " (SVG isn't taken: it can carry scripts)" : ""}.` };
      render();
      continue;
    }
    if (state.imageLimit && file.size > state.imageLimit) {
      state.status = { kind: "error", text: `${file.name} is ${size(file.size)}: an image can be at most ${size(state.imageLimit)}. Make it smaller (1600 px wide is plenty) and add it again.` };
      render();
      continue;
    }
    // Named after the images there are now, not to replace one just added elsewhere.
    await loadImages();
    const name = imageName(file);
    const response = await fetch(`${API}/projects/${enc(state.project)}/images/${enc(name)}`, { method: "PUT", body: file });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) {
      state.status = { kind: "error", text: data.error || `${file.name} couldn't be added.` };
      render();
      continue;
    }
    await loadImages();
    const alt = name.replace(/\.[a-z]+$/, "").replace(/-\d+$/, "").replace(/[-_]+/g, " ").replace(/^./, c => c.toUpperCase());
    const link = `![${alt}](${page === "" ? "docs/" : ""}images/${name})`;
    const text = box?.value ?? pageOf(page)?.text ?? "";
    const [from, to] = box ? [box.selectionStart, box.selectionEnd] : [text.length, text.length];
    const before = text.slice(0, from);
    // A paragraph of its own.
    const gap = !before || before.endsWith("\n\n") ? "" : before.endsWith("\n") ? "\n" : "\n\n";
    const written = `${gap}${link}\n`;
    const next = before + written + text.slice(to);
    state.status = { kind: "ok", text: `Saved: ${data.saved.message}. Its place in the page is saved with the page.` };
    state.edits[page] = { ...editOf(page), text: next };
    render();
    const fresh = document.getElementById("doc-text");
    if (fresh) { fresh.focus(); fresh.setSelectionRange(from + written.length, from + written.length); }
    edit(page, next);
  }
}

function imageFiles(list) {
  return [...(list || [])].filter(f => f.kind === undefined ? true : f.kind === "file").map(f => f.getAsFile ? f.getAsFile() : f).filter(Boolean);
}

/** The words around the first match of `q` in a page, for the search. */
function snippet(p, q) {
  const text = (p.text || "").replace(/\s+/g, " ");
  const at = text.toLowerCase().indexOf(q);
  if (at < 0) return "";
  const start = Math.max(0, at - 24);
  return `${start ? "…" : ""}${text.slice(start, at + q.length + 40).trim()}…`;
}

function newPageForm() {
  const c = state.creating;
  const create = () => {
    const title = c.title.trim();
    if (!title) { c.error = "Give the page a title."; return renderPages(); }
    const page = nameFor(title);
    state.edits[page] = { text: `# ${title}\n\n`, html: "", links: [], before: null };
    state.editing = true;
    state.focus = true;
    go(page);
    preview();
  };
  return el("form", { class: "doc-new-form", onsubmit: ev => { ev.preventDefault(); create(); } },
    el("input", { id: "doc-new-title", placeholder: "Title, e.g. Shift rules", value: c.title, "aria-label": "New page's title",
      oninput: ev => { c.title = ev.target.value; }, onkeydown: ev => { if (ev.key === "Escape") { state.creating = null; renderPages(); } } }),
    c.error ? el("div", { class: "status", role: "alert" }, c.error) : null,
    el("div", { class: "actions" },
      el("button", { class: "primary", id: "doc-create", type: "submit" }, "Create"),
      el("button", { type: "button", onclick: () => { state.creating = null; renderPages(); } }, "Cancel")),
    el("p", { class: "hint" }, "It's saved with the next version, like an edit."));
}

/** Which version is shown, and what engineers can do on the working copy. */
function toolbar(p) {
  const options = [
    ...state.versions.map((v, i) => [v.name, `${v.name}${i === 0 ? " (published)" : ""} · ${v.message}`]),
    ...(state.modeler ? [[WORKING, "Working copy (the last saved version)"]] : []),
  ];
  const editable = state.modeler && state.version === WORKING;
  const pending = changedPages().length > 0;
  const busy = pending ? "Save or discard the edits first" : null;
  return el("div", { class: "doc-bar" },
    el("label", { class: "doc-version" }, "Version",
      el("select", { id: "doc-version", disabled: pending || null, title: busy, onchange: ev => { state.status = null; state.editing = false; openProject(state.project, ev.target.value).then(() => history.replaceState({}, "", address(state.page))); } },
        ...options.map(([value, text]) => el("option", { value, selected: value === state.version || null }, text)))),
    editable && p && !state.editing ? el("button", { id: "doc-edit", onclick: startEditing }, pencil(), p.text ? "Edit" : p.page === "" ? "Write the documentation" : "Write this page") : null,
    editable && p && p.page !== "" && !p.fresh && !state.renaming
      ? el("button", { id: "doc-rename", disabled: pending || null, title: busy || "Rename the page: its title, its address, and the links to it", onclick: () => { state.renaming = { title: p.title, error: null }; render(); document.getElementById("doc-rename-title").select(); } }, "Rename")
      : null,
    editable && p && p.page !== "" && !p.fresh
      ? el("button", { id: "doc-delete", disabled: pending || null, title: busy || "Delete the page", onclick: () => deletePage(p) }, "Delete")
      : null,
    state.modeler && state.version !== WORKING
      ? el("button", { class: "link", id: "doc-to-working", onclick: () => { state.status = null; openProject(state.project, WORKING).then(() => history.replaceState({}, "", address(state.page))); } }, "Edit the working copy…")
      : null,
    el("span", { class: "hint" }, p ? `${p.page === "" ? "README.md" : `docs/${p.page}.md`}, ${state.version === WORKING ? "as last saved. Publish it from the Modeling page for everyone." : "as published: what the Simulation page runs."}` : ""));
}

function view(p) {
  if (p.html) return fillMarkdown(el("div", { class: "card markdown", id: "doc-view" }), p.html);
  if (p.page !== "") return el("div", { class: "card doc-empty", id: "doc-view" }, el("p", {}, "This page is empty."));
  return el("div", { class: "card doc-empty", id: "doc-view" },
    el("p", {}, state.modeler
      ? "No documentation yet. Write down what the model can't say for itself, for whoever works on it next and whoever decides with it:"
      : "This version has no documentation yet."),
    state.modeler ? el("ul", {},
      el("li", {}, "the question it answers;"),
      el("li", {}, "modeling assumptions: why something is modeled the way it is;"),
      el("li", {}, "business rules: priorities, routing, schedules;"),
      el("li", {}, "where the data comes from, and what's left out.")) : null,
    state.modeler ? el("p", { class: "hint" }, "Split it into pages when it grows: + New page, on the left, and link them like ", el("code", {}, "[Shift rules](docs/shift-rules.md)"), ".") : null);
}

/** A link to a page that doesn't exist (yet). */
function missing() {
  const editable = state.modeler && state.version === WORKING;
  return el("div", { class: "card doc-empty", id: "doc-view" },
    el("p", {}, `There's no page “${state.page}” in this version.`),
    el("p", {}, el("a", { href: address(""), onclick: ev => { ev.preventDefault(); go(""); } }, "Go to the home page"),
      editable ? " or " : null,
      editable ? el("button", { class: "link", id: "doc-create-missing", onclick: () => {
        const title = state.page.replace(/[-_]+/g, " ").replace(/^./, c => c.toUpperCase());
        state.edits[state.page] = { text: `# ${title}\n\n`, html: "", links: [], before: null };
        state.editing = true;
        state.focus = true;
        render();
        preview();
      } }, "create it") : null,
      editable ? "." : null));
}

function editor(p) {
  const changed = changedPages();
  return el("div", {},
    state.edits[p.page]?.conflict ? conflict(p) : null,
    el("div", { class: "doc-edit" },
      el("div", { class: "doc-source" },
        el("textarea", {
          id: "doc-text", "aria-label": `${listName(p)}, in Markdown`, spellcheck: "true", placeholder: p.page === "" ? DOCS_TEMPLATE : "",
          oninput: ev => edit(p.page, ev.target.value),
          onpaste: ev => {
            const files = imageFiles(ev.clipboardData?.files);
            if (files.length) { ev.preventDefault(); addImages(p.page, files); }
          },
          ondragover: ev => { if ([...(ev.dataTransfer?.types || [])].includes("Files")) ev.preventDefault(); },
          ondrop: ev => {
            const files = imageFiles(ev.dataTransfer?.files);
            if (files.length) { ev.preventDefault(); addImages(p.page, files); }
          },
        }, p.text || ""),
        el("p", { class: "hint" }, "Markdown: ", el("code", {}, "# Heading"), " ", el("code", {}, "**bold**"), " ",
          el("code", {}, "- list"), " ", el("code", {}, "[link](https://…)"), " ", el("code", {}, p.page === "" ? "[page](docs/page.md)" : "[page](page.md)"), " ", el("code", {}, "| table |"),
          el("label", { class: "button doc-add-image", title: "Add a PNG, JPEG, GIF or WebP image (or paste or drop one in the text)" }, "Add image",
            el("input", { type: "file", id: "doc-image", accept: Object.keys(IMAGE_TYPES).join(","), multiple: true, hidden: true,
              onchange: ev => { const files = [...ev.target.files]; ev.target.value = ""; addImages(p.page, files); } })),
          modelPicker(p))),
      fillMarkdown(el("div", { class: "card markdown", id: "doc-preview", "aria-label": "Preview" }), p.html)),
    el("div", { class: "actions doc-save" },
      el("input", { id: "doc-message", placeholder: "What changed? (e.g. Explained the night shift)", value: state.message, "aria-label": "Version message",
        oninput: ev => { state.message = ev.target.value; } }),
      el("button", { class: "primary", id: "doc-save", disabled: changed.length ? null : true, onclick: save }, "Save version"),
      el("button", { id: "doc-cancel", onclick: discard }, changed.length ? "Discard changes" : "Done"),
      el("span", { class: "hint", id: "doc-changed", style: "margin: 0" }, changed.length
        ? `${changed.length === 1 ? "1 page" : `${changed.length} pages`} changed: ${changed.map(listName).join(", ")}. Saving makes one version with them.`
        : "Saving makes a version with only the documentation changed.")));
}

/** Someone saved the page while it was being edited: theirs, to bring over what's wanted. */
function conflict(p) {
  const theirs = savedText(p.page);
  const drop = () => {
    delete state.edits[p.page];
    state.status = null;
    if (theirs === null) go("");
    else render();
  };
  return el("div", { class: "status warn doc-conflict", id: "doc-conflict", role: "alert" },
    el("p", {}, el("b", {}, theirs === null ? "This page was deleted while you were writing." : "This page was saved with other changes while you were writing."),
      theirs === null ? " Your text is still here, not saved. Saving again brings the page back with it."
        : " Your text is still here, not saved. Copy what you want to keep from the saved page into yours: saving again replaces it."),
    theirs === null ? null : el("textarea", { id: "doc-theirs", readonly: true, rows: "10", "aria-label": `${listName(p)} as saved now, in Markdown` }, theirs),
    el("button", { id: "doc-use-saved", onclick: drop }, theirs === null ? "Leave it deleted" : "Use the saved page, dropping mine"));
}

function renameForm(p) {
  const r = state.renaming;
  const rename = async () => {
    const title = r.title.trim();
    if (!title) { r.error = "Give the page a title."; return render(); }
    const to = nameFor(title, p.page);
    const { ok, data } = await api("POST", `projects/${enc(state.project)}/pages/rename`, { from: p.page, to, title });
    if (!ok) { r.error = data.error || "Couldn't rename it."; return render(); }
    state.renaming = null;
    state.status = { kind: "ok", text: `Saved: ${data.saved.message}. The links to it were changed too.` };
    await openProject(state.project, WORKING);
    go(data.page, "", false, true);
    history.replaceState({ page: data.page }, "", address(data.page));
  };
  return el("form", { class: "doc-rename", onsubmit: ev => { ev.preventDefault(); rename(); } },
    el("label", { for: "doc-rename-title" }, "New title"),
    el("input", { id: "doc-rename-title", value: r.title, oninput: ev => { r.title = ev.target.value; },
      onkeydown: ev => { if (ev.key === "Escape") { state.renaming = null; render(); } } }),
    el("button", { class: "primary", id: "doc-rename-save", type: "submit" }, "Rename"),
    el("button", { type: "button", onclick: () => { state.renaming = null; render(); } }, "Cancel"),
    r.error ? el("div", { class: "status", role: "alert" }, r.error) : el("p", { class: "hint" }, "Its address follows the title, and the links to it in other pages are changed. Saved as a version."));
}

// --- editing -----------------------------------------------------------------------------------

async function startEditing() {
  // From the page as it's saved now: this tab may have been open for days.
  await refresh();
  state.editing = true;
  state.focus = true;
  state.status = null;
  render();
}

function edit(page, text) {
  state.edits[page] = { ...editOf(page), text };
  preview();
  // The list and the buttons follow without redrawing the editor.
  renderPages();
  const changed = changedPages();
  const save = document.getElementById("doc-save");
  if (save) save.disabled = !changed.length;
  const cancel = document.getElementById("doc-cancel");
  if (cancel) cancel.textContent = changed.length ? "Discard changes" : "Done";
  const note = document.getElementById("doc-changed");
  if (note) note.textContent = changed.length
    ? `${changed.length === 1 ? "1 page" : `${changed.length} pages`} changed: ${changed.map(listName).join(", ")}. Saving makes one version with them.`
    : "Saving makes a version with only the documentation changed.";
}

/** The preview, rendered by the server (so it's the same Markdown everywhere), while typing. */
const preview = debounce(async () => {
  const page = state.page;
  const e = state.edits[page];
  if (!e) return;
  const text = e.text;
  const { ok, data } = await api("POST", `projects/${enc(state.project)}/check`, { pages: { [page]: text } });
  if (!ok || state.edits[page]?.text !== text) return;
  Object.assign(state.edits[page], data.pages?.[page] || { html: "", links: [], images: [] });
  if (state.page === page) fillMarkdown(document.getElementById("doc-preview"), state.edits[page].html);
  // Which images the page shows now, for the list of those no page shows.
  renderPages();
}, 200);

async function save() {
  const changed = changedPages();
  const message = state.message.trim()
    || (changed.length === 1 ? `Updated ${changed[0].fresh ? "a new page, " : "the page "}${listName(changed[0])}` : "Updated the documentation");
  const body = {
    pages: Object.fromEntries(changed.map(p => [p.page, p.text])),
    pages_before: Object.fromEntries(changed.map(p => [p.page, state.edits[p.page].before])),
    message,
  };
  const { ok, data } = await api("POST", `projects/${enc(state.project)}/save`, body);
  if (!ok && data.pages_changed && await refresh()) {
    // The next save starts from what's shown now.
    for (const page of data.pages_changed) Object.assign(state.edits[page], { before: savedText(page), conflict: true });
    state.status = null;
    return go(data.pages_changed.includes(state.page) ? state.page : data.pages_changed[0]);
  }
  if (!ok) {
    state.status = { kind: "error", text: data.error || "Couldn't save." };
    return render();
  }
  state.edits = {};
  state.editing = false;
  state.message = "";
  state.status = { kind: "ok", text: `Saved: ${data.saved.message}. Publish it from the Modeling page to show it to everyone.` };
  await openProject(state.project, WORKING);
}

function discard() {
  const changed = changedPages();
  if (changed.length > 1 && !confirm(`Discard the edits to ${changed.length} pages (${changed.map(listName).join(", ")})?`)) return;
  const wasNew = pageOf(state.page)?.fresh;
  state.edits = {};
  state.editing = false;
  state.message = "";
  if (wasNew) go("");
  else render();
}

async function deletePage(p) {
  const from = pages().filter(o => o.page !== p.page && (o.links || []).includes(p.page)).map(listName);
  const linked = from.length ? ` ${from.join(", ")} link${from.length === 1 ? "s" : ""} to it: ${from.length === 1 ? "that link" : "those links"} will show as broken.` : "";
  if (!confirm(`Delete the page “${p.title}”?${linked} Earlier versions keep it.`)) return;
  const { ok, data } = await api("POST", `projects/${enc(state.project)}/save`, { pages: { [p.page]: null }, pages_before: { [p.page]: savedText(p.page) }, message: `Deleted the page “${p.title}”` });
  if (!ok && data.pages_changed) {
    state.status = { kind: "error", text: `“${p.title}” was changed since you opened it, so it wasn't deleted. This is how it's saved now.` };
    return openProject(state.project, WORKING);
  }
  if (!ok) {
    state.status = { kind: "error", text: data.error || "Couldn't delete it." };
    return render();
  }
  state.status = { kind: "ok", text: `Saved: ${data.saved.message}.` };
  await openProject(state.project, WORKING);
  go("", "", true, true);
}

// --- helpers -----------------------------------------------------------------------------------

/** Puts the server-rendered Markdown (already made safe) in `node`. Links to other pages stay
 *  on this page (and show when the page doesn't exist); links elsewhere open in a new tab;
 *  headings get ids, as on GitHub, for `#section` links. */
function fillMarkdown(node, html) {
  if (!node) return node;
  node.innerHTML = html || '<p class="hint">Nothing to show yet.</p>';
  const known = new Set(pages().map(p => p.page));
  for (const a of node.querySelectorAll("a[href]")) {
    const href = a.getAttribute("href");
    if (href.startsWith("?page=")) {
      const [page, hash = ""] = href.slice(6).split(/(?=#)/);
      a.href = address(page) + hash;
      if (!known.has(page)) { a.classList.add("broken"); a.title = `There's no page “${page}” yet`; }
      a.addEventListener("click", ev => {
        if (ev.ctrlKey || ev.metaKey || ev.shiftKey || ev.button !== 0) return;
        ev.preventDefault();
        go(page, hash);
      });
      continue;
    }
    if (href.startsWith("?model=")) {
      modelLink(a, href.slice(7));
      continue;
    }
    if (href.startsWith("#")) continue;
    a.target = "_blank";
    a.rel = "noopener noreferrer";
  }
  const used = new Set();
  for (const h of node.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    const base = headingId(h.textContent);
    let id = base;
    for (let i = 1; used.has(id); i++) id = `${base}-${i}`;
    used.add(id);
    h.id = id;
  }
  return node;
}

/** A link to something in the model (#178): to the Modeling page with it selected, for engineers;
 *  its name alone for people without access to the Modeling page. A link to what this
 *  version's model doesn't have shows as broken. */
function modelLink(a, target) {
  const at = target.indexOf(".");
  const [section, name] = [target.slice(0, at), target.slice(at + 1)];
  if (!state.modeler) {
    a.replaceWith(el("span", { class: "model-ref", title: target }, a.textContent));
    return;
  }
  a.href = `modeling?project=${enc(state.project)}&select=${enc(target)}`;
  a.classList.add("model-ref");
  if (!modelLinkExists(state.detail.tree, state.detail.project_file?.decisions, section, name)) {
    a.classList.add("broken");
    a.title = `There's no ${target} in this version's model`;
  } else {
    a.title = `${MODEL_LINK_SECTIONS[section][0]}: ${name}, on the Modeling page`;
  }
}

/** Puts `[name](model:section.name)` at the cursor, from the model's objects, definitions and
 *  decisions. */
function modelPicker(p) {
  const targets = modelLinkTargets(state.detail.tree, state.detail.project_file?.decisions);
  if (!targets.length) return null;
  return el("select", {
    id: "doc-link-model", "aria-label": "Link to the model", title: "Link to an object, a definition or a decision: engineers go to it on the Modeling page",
    onchange: ev => {
      const target = ev.target.value;
      ev.target.value = "";
      if (!target) return;
      const box = document.getElementById("doc-text");
      const name = target.slice(target.indexOf(".") + 1);
      const link = `[${name}](model:${target})`;
      const [from, to] = [box.selectionStart ?? box.value.length, box.selectionEnd ?? box.value.length];
      box.value = box.value.slice(0, from) + link + box.value.slice(to);
      box.focus();
      box.setSelectionRange(from + 1, from + 1 + name.length);
      edit(p.page, box.value);
    },
  }, el("option", { value: "" }, "Link to the model…"),
    targets.map(([section, label, names]) => el("optgroup", { label },
      names.map(n => el("option", { value: `${section}.${n}` }, n)))));
}

function pencil() {
  return svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" },
    svg("path", { d: "M4 20h4L19 9l-4-4L4 16v4z" }), svg("path", { d: "M13.5 6.5l4 4" }));
}

// Leaving with unsaved pages asks first, as the Modeling page does.
window.addEventListener("beforeunload", e => {
  if (state.detail && changedPages().length) {
    e.preventDefault();
    e.returnValue = "";
  }
});

// --- start -------------------------------------------------------------------------------------

state.project = pageProject();
if (state.project) {
  const q = new URLSearchParams(location.search);
  state.page = q.get("page") || "";
  openProject(state.project, q.get("version")).then(() => {
    if (location.hash) document.getElementById(decodeURIComponent(location.hash.slice(1)))?.scrollIntoView();
  });
}
