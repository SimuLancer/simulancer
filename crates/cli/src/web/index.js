"use strict";
// The landing page (/): the projects, each opened on the Modeling page
// (/modeling, edit the model), the Documentation page (/documentation) or the Simulation page (/simulation, run
// its scenarios); new projects, blank or from a template (searchable by
// name and tags) or a copy; renaming, archiving, restoring and deleting
// them. Shared code: common.js.

const state = {
  projects: [],
  unreadable: [],     // { id, error }: projects this version can't open
  archived: [],
  templates: [],
  creating: null,     // the new-project form: { name, from, query, tags, error }; from is "", "template:<id>" or a project id
  menu: null,         // id of the project whose ⋯ menu is open
  editing: null,      // { id, name, description, error }: renaming a project
  sharing: null,      // { id, name, owner, before, people, error }: who has access to a project
  notice: null,       // { text, undo? }: what just happened
  showArchived: false,
  deleting: null,     // id of the archived project asking "delete for good?"
};

const enc = encodeURIComponent;

async function loadProjects() {
  const [{ data }, { data: archived }, { data: templates }] = await Promise.all([
    api("GET", "projects"), api("GET", "projects?archived=true"), api("GET", "templates")]);
  state.projects = data.projects || [];
  state.unreadable = data.unreadable || [];
  state.archived = archived.projects || [];
  state.templates = templates.templates || [];
  state.me = await ME;
  state.creates = state.me.role !== "decider";
  if (!state.archived.length) state.showArchived = false;
  // Nothing yet: the first thing to do is start a project.
  if (state.creates && !state.projects.length && !state.unreadable.length && !state.archived.length && !state.creating) startCreating();
  render();
}

function render() {
  // Re-rendering replaces the inputs: keep the focus and cursor where they were.
  const focused = document.activeElement?.id;
  const cursor = document.activeElement?.selectionStart;
  document.getElementById("notice").replaceChildren(...(state.notice ? [noticeBar()] : []));
  const creating = Boolean(state.creating);
  document.getElementById("lead").hidden = creating;
  document.getElementById("create").replaceChildren(...(creating ? [newProjectView()] : []));
  document.getElementById("projects").replaceChildren(...(creating ? [] : [
    ...state.projects.map(p => state.editing?.id === p.id ? editForm(p) : state.sharing?.id === p.id ? sharingForm() : projectCard(p)),
    ...state.unreadable.map(unreadableCard), ...(state.creates ? [newProjectCard()] : [])]));
  document.getElementById("archived").replaceChildren(...(creating ? [] : archivedSection()));
  const again = focused && document.getElementById(focused);
  if (again && again !== document.activeElement) {
    again.focus();
    if (cursor !== undefined && cursor !== null && again.setSelectionRange) again.setSelectionRange(cursor, cursor);
  } else if (state.editing && !document.activeElement?.closest?.(".door.editing")) document.getElementById("edit-name").focus();
}

function noticeBar() {
  const n = state.notice;
  announceMessage(n);
  return el("div", { class: "status ok notice" }, n.text,
    n.undo ? el("button", { class: "link", id: "undo", onclick: n.undo }, "Undo") : null,
    el("button", { class: "link close", title: "Dismiss", onclick: () => { state.notice = null; render(); } }, "×"));
}

// --- the projects ------------------------------------------------------------------------

function projectCard(p) {
  return el("div", { class: "door project", "data-project": p.id },
    el("span", { class: "who" }, p.published ? `Published ${p.published.name} · ${new Date(p.published.date).toLocaleDateString()}` : "Not published yet"),
    p.access.modeling || p.access.manage ? el("button", { class: "more", title: "More", "aria-label": `More for ${p.name}`, onclick: e => { e.stopPropagation(); state.menu = state.menu === p.id ? null : p.id; render(); } }, "⋯") : null,
    state.menu === p.id ? el("div", { class: "menu" },
      p.access.modeling ? el("button", { "data-action": "rename", onclick: () => startEditing(p) }, "Rename and describe…") : null,
      p.access.manage && state.me.login ? el("button", { "data-action": "share", onclick: () => startSharing(p) }, "Who has access…") : null,
      p.access.manage ? el("button", { "data-action": "archive", onclick: () => archive(p) }, "Archive") : null) : null,
    el("h2", {}, p.name),
    el("p", {}, p.description || ""),
    el("div", { class: "actions" },
      p.access.modeling ? el("a", { class: "button", href: `modeling?project=${enc(p.id)}` }, icon("modeling"), PAGES.modeling) : null,
      !p.access.simulation ? null : p.published
        ? el("a", { class: "button primary", href: `simulation?project=${enc(p.id)}` }, icon("simulation"), PAGES.simulation)
        : el("span", { class: "hint", style: "margin: 0" }, "Publish a version to simulate scenarios.")),
    // The model's assumptions, for whoever builds it and whoever decides with it (#169).
    el("a", { class: "doc-link", href: `documentation?project=${enc(p.id)}` }, icon("documentation"), "Read the documentation"));
}

// A project whose files this version can't read: it's still there, and this says why.
function unreadableCard(p) {
  return el("div", { class: "door project", "data-unreadable": p.id },
    el("span", { class: "who" }, "Can't be opened"),
    el("h2", {}, p.id),
    el("p", {}, p.error),
    el("p", { class: "hint", style: "margin: 0" }, "Its files are still in the server's data folder."));
}

// A click anywhere else closes the ⋯ menu.
document.addEventListener("click", e => {
  if (state.menu && !e.target.closest(".menu")) { state.menu = null; render(); }
});

function startEditing(p) {
  Object.assign(state, { menu: null, creating: null, sharing: null, editing: { id: p.id, name: p.name, description: p.description || "", error: null } });
  render();
}

function editForm(p) {
  const e = state.editing;
  const cancel = () => { state.editing = null; render(); };
  return el("div", { class: "door editing", "data-project": p.id },
    el("div", { class: "field" }, el("label", { for: "edit-name" }, "Name"),
      el("input", { id: "edit-name", value: e.name, oninput: ev => { e.name = ev.target.value; },
        onkeydown: ev => { if (ev.key === "Enter") saveDetails(); else if (ev.key === "Escape") cancel(); } })),
    el("div", { class: "field" }, el("label", { for: "edit-description" }, "Description"),
      el("textarea", { id: "edit-description", rows: 3, placeholder: "What this model is about, in a sentence or two",
        oninput: ev => { e.description = ev.target.value; }, onkeydown: ev => { if (ev.key === "Escape") cancel(); } }, e.description)),
    e.error ? el("div", { class: "status", role: "alert" }, e.error) : null,
    el("p", { class: "hint", style: "margin: 0 0 12px" }, "Saved as a new version of the model. Its address stays the same."),
    el("div", { class: "actions" },
      el("button", { class: "primary", id: "save-details", onclick: saveDetails }, "Save"),
      el("button", { onclick: cancel }, "Cancel")));
}

async function saveDetails() {
  const e = state.editing;
  if (!e.name.trim()) { e.error = "Give the project a name."; return render(); }
  const { ok, data } = await api("PATCH", `projects/${enc(e.id)}`, { name: e.name, description: e.description });
  if (!ok) { e.error = data.error || "The changes couldn't be saved."; return render(); }
  state.editing = null;
  state.notice = data.saved ? { text: `Saved ${data.name}.` } : null;
  loadProjects();
}

// --- who has access (with accounts on) ---------------------------------------------------

async function startSharing(p) {
  const { ok, data } = await api("GET", `projects/${enc(p.id)}/access`);
  Object.assign(state, { menu: null, creating: null, editing: null });
  if (ok) state.sharing = { id: p.id, name: p.name, before: data.owner, ...data, error: null };
  else state.notice = { text: data.error };
  render();
  document.querySelector(".sharing input, .sharing select, .sharing button")?.focus();
}

/** Who opens each page: a row for each person, a box for each page. */
function sharingForm() {
  const s = state.sharing;
  const cancel = () => { state.sharing = null; render(); };
  const people = s.people.filter(p => p.name !== s.owner);
  const box = (p, page) => el("td", {}, el("input", { type: "checkbox", id: `share-${page}-${p.name}`, checked: p[page], "aria-label": `${PAGES[page]} for ${p.name}`,
    onchange: e => { p[page] = e.target.checked; } }));
  return el("div", { class: "door sharing", "data-project": s.id, onkeydown: e => { if (e.key === "Escape") cancel(); } },
    el("h2", {}, `Who has access to ${s.name}`),
    state.me.role === "admin"
      ? el("div", { class: "field" }, el("label", { for: "share-owner" }, "Owner"),
          el("select", { id: "share-owner", onchange: e => { s.owner = e.target.value || null; render(); } },
            el("option", { value: "", selected: !s.owner }, "Nobody"),
            ...[...new Set([s.before, ...s.people.map(p => p.name)])].filter(Boolean).map(name => el("option", { value: name, selected: name === s.owner }, name))))
      : null,
    people.length
      ? el("table", {}, el("thead", {}, el("tr", {}, el("th", {}, "Account"), el("th", {}, PAGES.modeling), el("th", {}, PAGES.simulation))),
          el("tbody", {}, ...people.map(p => el("tr", { "data-person": p.name }, el("th", { scope: "row" }, p.name), box(p, "modeling"), box(p, "simulation")))))
      : el("p", {}, "There's nobody else to give access to yet: administrators add accounts."),
    el("p", { class: "hint" }, "Modeling is for building and publishing the model, Simulation for comparing scenarios of what's published. Either opens the documentation. The owner and administrators open everything."),
    s.error ? el("div", { class: "status", role: "alert" }, s.error) : null,
    el("div", { class: "actions" },
      el("button", { class: "primary", id: "save-sharing", onclick: saveSharing }, "Save"),
      el("button", { onclick: cancel }, "Cancel")));
}

async function saveSharing() {
  const s = state.sharing;
  const { ok, data } = await api("PUT", `projects/${enc(s.id)}/access`, { owner: s.owner, people: s.people.filter(p => p.name !== s.owner) });
  if (!ok) { s.error = data.error || "The access couldn't be saved."; return render(); }
  state.sharing = null;
  state.notice = { text: `Saved who has access to ${s.name}.` };
  loadProjects();
}

async function archive(p) {
  state.menu = null;
  const { ok, data } = await api("POST", `projects/${enc(p.id)}/archive`);
  state.notice = ok
    ? { text: `${p.name} was archived.`, undo: () => restore({ id: p.id, name: p.name }) }
    : { text: data.error || `${p.name} couldn't be archived.` };
  loadProjects();
}

// --- the archive -------------------------------------------------------------------------

function archivedSection() {
  if (!state.archived.length) return [];
  const toggle = el("button", {
    class: "link", id: "show-archived", "aria-expanded": String(state.showArchived),
    onclick: () => { state.showArchived = !state.showArchived; render(); },
  }, svg("svg", { class: "caret", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M9 5l7 7-7 7" })),
    `${state.showArchived ? "Hide" : "Show"} archived projects (${state.archived.length})`);
  if (!state.showArchived) return [toggle];
  return [toggle, el("div", { class: "archived-list" }, ...state.archived.map(p => el("div", { class: "archived", "data-archived": p.id },
    el("span", { class: "name" }, el("b", {}, p.name), p.description ? el("span", { class: "sub" }, p.description) : null),
    state.deleting === p.id
      ? el("span", { class: "confirm" }, `Delete ${p.name}, its versions, scenarios and runs for good?`,
          el("button", { class: "danger", "data-action": "confirm-delete", onclick: () => remove(p) }, "Delete"),
          el("button", { onclick: () => { state.deleting = null; render(); } }, "Cancel"))
      : el("span", { class: "row-actions" },
          el("button", { "data-action": "restore", onclick: () => restore(p) }, "Restore"),
          el("button", { class: "link danger", "data-action": "delete", onclick: () => { state.deleting = p.id; render(); } }, "Delete…")))))];
}

async function restore(p) {
  const { ok, data } = await api("POST", `projects/${enc(p.id)}/restore`);
  state.notice = { text: ok ? `${p.name} is back.` : data.error || `${p.name} couldn't be restored.` };
  loadProjects();
}

async function remove(p) {
  const { ok, data } = await api("DELETE", `projects/${enc(p.id)}`);
  state.deleting = null;
  state.notice = { text: ok ? `${p.name} was deleted.` : data.error || `${p.name} couldn't be deleted.` };
  loadProjects();
}

// --- new projects ------------------------------------------------------------------------

function startCreating() {
  Object.assign(state, { creating: { name: "", from: "", query: "", tags: new Set(), error: null }, editing: null, menu: null });
}

function newProjectCard() {
  return el("button", { class: "door new", id: "new-project", onclick: () => { startCreating(); render(); document.getElementById("new-name").focus(); } },
    el("h2", {}, "+ New project"),
    el("p", {}, "Start blank or from a template, or copy one of your projects."));
}

const idFor = name => name.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64);

/** Lowercase, without accents, for searching. */
const plain = text => text.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "");

/** Templates matching the search words (in name, description or tags) and every chosen tag. */
function matchingTemplates() {
  const c = state.creating;
  const words = plain(c.query).split(/\s+/).filter(Boolean);
  return state.templates.filter(t => {
    const text = plain([t.name, t.description || "", ...t.tags].join(" "));
    return words.every(w => text.includes(w)) && [...c.tags].every(tag => t.tags.includes(tag));
  });
}

/** Tags worth offering: those of the templates still matching (the most used
 *  first), plus the ones already chosen. */
function offeredTags(found) {
  const count = new Map();
  for (const t of found) for (const tag of t.tags) count.set(tag, (count.get(tag) || 0) + 1);
  const chosen = state.creating.tags;
  const others = [...count.keys()].filter(tag => !chosen.has(tag) && count.get(tag) < found.length)
    .sort((a, b) => count.get(b) - count.get(a) || a.localeCompare(b));
  return [...chosen, ...others];
}

const FEW_TAGS = 10;

/** The gallery's two sections (#267): templates that explain one idea, and complete projects. */
const KINDS = [
  ["concept", "Learn a concept", "The smallest model that explains one idea, with pages on how it works."],
  ["complete", "Complete projects", "A system modeled in detail, as a real study would: data, assumptions, decisions and results."],
];

const templateNamed = from => from.startsWith("template:") ? state.templates.find(t => `template:${t.id}` === from) : null;

function newProjectView() {
  const c = state.creating;
  const first = !state.projects.length && !state.unreadable.length && !state.archived.length;
  const cancel = () => { state.creating = null; render(); };
  const choice = (from, ...children) => el("button", {
    class: "choice" + (c.from === from ? " selected" : ""), "data-from": from, "aria-pressed": c.from === from ? "true" : "false",
    onclick: () => { c.from = from; c.error = null; render(); },
  }, ...children);
  const found = matchingTemplates();
  return el("div", { class: "creating" },
    el("h2", {}, first ? "Start your first project" : "New project"),
    el("div", { class: "field name" }, el("label", { for: "new-name" }, "Name"),
      el("input", {
        id: "new-name", value: c.name, placeholder: templateNamed(c.from)?.name || "e.g. Packing line 2",
        oninput: e => { c.name = e.target.value; },
        onkeydown: e => { if (e.key === "Enter") createProject(); else if (e.key === "Escape" && !first) cancel(); },
      })),
    el("h3", { class: "start-from" }, "Start from"),
    el("div", { class: "finder" },
      el("div", { class: "search" },
        svg("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("circle", { cx: 10.5, cy: 10.5, r: 6.5 }), svg("path", { d: "M15.5 15.5 21 21" })),
        el("input", { id: "template-search", type: "search", value: c.query, placeholder: "Search templates: bank, warehouse, shifts, rework…",
          "aria-label": "Search templates", oninput: e => { c.query = e.target.value; render(); } })),
      tagButtons(found)),
    el("div", { class: "choices" },
      choice("", el("b", {}, "Blank"), el("span", {}, "One source, one machine and an exit, to build on.")),
      ...KINDS.flatMap(([kind, title, about]) => {
        const these = found.filter(t => t.kind === kind);
        return these.length ? [
          el("div", { class: "kind", "data-kind": kind }, el("h4", {}, title), el("span", {}, about)),
          ...these.map(t => choice(`template:${t.id}`, el("b", {}, t.name), el("span", {}, t.description || ""),
            el("span", { class: "chips" }, ...t.tags.map(tag => el("i", {}, tag))))),
        ] : [];
      }),
      found.length ? null : el("p", { class: "hint none" }, "No template matches. Try fewer words or tags.")),
    state.projects.length ? el("div", { class: "field copy" }, el("label", { for: "copy-from" }, "Or copy one of your projects"),
      el("select", { id: "copy-from", onchange: e => { c.from = e.target.value; render(); } },
        el("option", { value: "", selected: state.projects.some(p => p.id === c.from) ? null : true }, "—"),
        ...state.projects.map(p => el("option", { value: p.id, selected: c.from === p.id ? true : null }, p.name)))) : null,
    // The gallery grows with every template: the buttons stay at the bottom of the window
    // while the form is open (#352), and say what will be created.
    el("div", { class: "actions create-bar" },
      c.error ? el("div", { class: "status", role: "alert" }, c.error) : null,
      el("button", { class: "primary", id: "create-project", onclick: createProject }, createLabel()),
      first ? null : el("button", { onclick: cancel }, "Cancel")));
}

/** What the Create button makes: from the template or project chosen, or blank. */
function createLabel() {
  const from = state.creating.from;
  const template = templateNamed(from);
  if (template) return `Create from ${template.name}`;
  const project = from && state.projects.find(p => p.id === from);
  return project ? `Create a copy of ${project.name}` : "Create a blank project";
}

function tagButtons(found) {
  const c = state.creating;
  const tags = offeredTags(found);
  const shown = c.allTags ? tags : tags.slice(0, Math.max(FEW_TAGS, c.tags.size));
  return el("div", { class: "tags" }, ...shown.map(tag => el("button", {
    class: "tag" + (c.tags.has(tag) ? " on" : ""), "data-tag": tag, "aria-pressed": c.tags.has(tag) ? "true" : "false",
    onclick: () => { c.tags.has(tag) ? c.tags.delete(tag) : c.tags.add(tag); render(); },
  }, tag)),
  tags.length > shown.length || c.allTags && tags.length > FEW_TAGS
    ? el("button", { class: "link", id: "more-tags", onclick: () => { c.allTags = !c.allTags; render(); } },
        c.allTags ? "fewer tags" : `${tags.length - shown.length} more tags`)
    : null);
}

async function createProject() {
  const c = state.creating;
  const template = templateNamed(c.from);
  const name = c.name.trim() || template?.name || "";
  const base = idFor(name);
  if (!base) { c.error = "Give the project a name."; return render(); }
  // Two projects may share a name, not an id (its address): "bank-branch-2".
  const taken = new Set([...state.projects, ...state.archived].map(p => p.id));
  let id = base;
  for (let n = 2; taken.has(id); n++) id = `${base.slice(0, 60)}-${n}`;
  const body = { id, name };
  if (template) body.template = template.id;
  else if (c.from) body.from = c.from;
  let { ok, status, data } = await api("POST", "projects", body);
  // Taken by a project they have no access to, so it isn't in the list.
  for (let n = 2; status === 409 && n < 50; n++) {
    id = body.id = `${base.slice(0, 60)}-${n}`;
    if (!taken.has(id)) ({ ok, status, data } = await api("POST", "projects", body));
  }
  if (!ok) { c.error = data.error || "The project couldn't be created."; return render(); }
  location.href = `modeling?project=${enc(id)}`;
}

loadProjects();
