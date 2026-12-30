"use strict";
// Opening a project, checking it as it's edited, saving and publishing it.

async function openProject(id, keepMessage = false) {
  const [{ ok, data }, files] = await Promise.all([
    api("GET", `projects/${encodeURIComponent(id)}`),
    api("GET", `projects/${encodeURIComponent(id)}/data`),
  ]);
  if (!ok) return projectMissing(document.getElementById("main"), data.error || `The project ${id} can't be opened.`);
  showProjectName(data, PAGES.modeling);
  Object.assign(state, {
    project: id,
    detail: data,
    baseTree: data.tree,
    baseLayout: data.layout,
    changes: {},
    errors: (data.errors || []).map(e => ({ change: null, message: `${e.file}${e.line ? ":" + e.line : ""}: ${e.message}` })),
    // Opening the page shows the experiment; saving or publishing keeps what was open.
    selected: keepMessage ? state.selected : { ...EXPERIMENT },
    tab: "model",
    message: keepMessage ? state.message : null,
    saveMessage: "",
    draft: savedDraft(data),
    written: new Set(),
    layout: data.tree ? layoutOf(graphOf(data.tree), data.layout) : null,
    layoutChanged: false,
    docRenames: [],
    connect: null,
    undo: [], redo: [],
    exposed: { decisions: data.decisions, results: data.results, decision_problems: data.decision_problems },
    offer: null,
    data: files.ok ? files.data.files : [],
  });
  if (!data.tree) {
    state.message = { kind: "error", text: "This model can't be read.", list: state.errors.map(e => e.message) };
  }
  state.warnings = [];
  render();
  // Warnings about the model as it is (a server more parts reach than it takes) come from a check.
  if (data.tree && !state.errors.length) scheduleCheck();
}

/** project.yaml's decisions and results as saved. */
function savedDraft(detail) {
  const file = detail.project_file || {};
  return { decisions: clone(file.decisions || {}), results: clone(file.results || []) };
}

const draftChanged = () => state.draft && !equal(state.draft, savedDraft(state.detail));
/** How many unsaved edits: model changes, plus decisions and layout as one each. */
const unsaved = () => Object.keys(state.changes).length + (draftChanged() ? 1 : 0) + (state.layoutChanged ? 1 : 0)
  + (state.docRenames?.length && Object.keys(changedDocs()).length ? 1 : 0);

// Leaving with unsaved edits (closing, reloading, ← Projects, Simulation) asks first.
// Browsers show their own question; pages can't change its words.
window.addEventListener("beforeunload", e => {
  if (!state.detail || !unsaved()) return;
  e.preventDefault();
  e.returnValue = "";  // older Safari and Chrome
});

/** What to send to check and save: model changes, plus the draft if edited. */
function pending() {
  const body = { changes: state.changes };
  if (draftChanged()) Object.assign(body, state.draft);
  if (state.layoutChanged) body.layout = layoutTree();
  const docs = changedDocs();
  if (Object.keys(docs).length) body.pages = docs;
  return body;
}

/** How many problems the last check found, to say when an edit changes it. */
let problemsSaid = 0;

function scheduleCheck() {
  state.checked = false;
  scheduleCheck.edits++;
  checkSoon();
}
scheduleCheck.edits = 0;

const checkSoon = debounce(async () => {
  if (!state.project) return;
  const { edits } = scheduleCheck;
  const { data } = await api("POST", `projects/${encodeURIComponent(state.project)}/check`, pending());
  state.errors = data.errors || [];
  state.checked = edits === scheduleCheck.edits;
  state.warnings = data.warnings || [];
  state.exposed = { decisions: data.decisions || [], results: data.results || [], decision_problems: data.decision_problems || [] };
  const problems = state.errors.length + state.exposed.decision_problems.length;
  if (problems !== problemsSaid) {
    announce(problems ? `${problems} problem${problems === 1 ? "" : "s"} in the model` : "No problems in the model");
    problemsSaid = problems;
  }
  renderEditor();
}, 250);

async function saveVersion() {
  const id = encodeURIComponent(state.project);
  const send = () => {
    const body = pending();
    const saved = (state.detail.pages || []).filter(p => p.page in (body.pages || {})).map(p => [p.page, p.text]);
    return api("POST", `projects/${id}/save`, { ...body, pages_before: Object.fromEntries(saved), message: state.saveMessage });
  };
  let { ok, data } = await send();
  // Someone wrote a page this changes a link in: the link is changed in what they wrote.
  for (let tries = 0; !ok && data.pages_changed && tries < 3; tries++) {
    const fresh = await api("GET", `projects/${id}`);
    if (!fresh.ok) break;
    state.detail.pages = fresh.data.pages;
    ({ ok, data } = await send());
  }
  if (!ok) {
    state.errors = data.errors || state.errors;
    state.message = { kind: "error", text: data.error || "Couldn't save." };
    return renderEditor();
  }
  state.message = { kind: "ok", text: `Saved: ${data.saved.message}. Publish it to make it available on the Simulation page.` };
  await openProject(state.project, true);
}

async function publishVersion() {
  const id = encodeURIComponent(state.project);
  const { ok, data } = await api("POST", `projects/${id}/publish`, { message: state.saveMessage });
  state.message = ok
    ? { kind: "ok", text: `Published ${data.published.name}: it's now on the Simulation page.` }
    : { kind: "error", text: data.error || "Couldn't publish.", list: (data.errors || []).map(e => e.message) };
  await openProject(state.project, true);
}
