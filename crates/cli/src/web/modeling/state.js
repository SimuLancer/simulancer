"use strict";
// The Modeling page (/modeling): edit a project's model, choose the decisions and
// results the Simulation page offers, save versions, publish them, run and
// inspect results. Its scripts share one scope and load in the order of
// modeling.html: this one, with what the page holds, first. Shared code: common.js.

const state = {
  projects: [],
  runs: [],
  project: null,     // id of the open project
  detail: null,      // GET /projects/{id} (working copy)
  baseTree: null,    // the saved working model, as a tree
  baseLayout: null,
  changes: {},       // unsaved changes: path -> value
  errors: [],        // from POST /check
  checked: true,     // whether `errors` is about the model as it is now
  selected: null,    // { section, name } of an object or connection, or { definition }
  tab: "model",      // "model", or "results": a run's report, opened from History
  draft: null,       // project.yaml's { decisions, results } with unsaved edits
  exposed: null,     // the draft as checked: { decisions, results, decision_problems }
  offer: null,       // the "offer as an option" form: { decision, newLabel, optionLabel, currentLabel }
  written: new Set(), // paths whose defaults were written into the model for a decision
  layout: null,      // { positions: name -> [x, z], paths: conveyor -> [[x, z], ...] } being edited
  layoutChanged: false,
  connect: null,     // null, or { from: null | name } while connecting objects
  undo: [], redo: [],
  batching: false,
  run: null,
  view: "report",
  message: null,     // { kind: "ok" | "error", text, list?, progress? }
  saveMessage: "",
  data: [],          // the project's data files (GET /projects/{id}/data): saved as soon as added
};

/** The model with the current changes applied. */
function currentTree() {
  const tree = clone(state.baseTree);
  for (const [path, value] of Object.entries(state.changes)) {
    if (value === null) deleteAt(tree, path);
    else setAt(tree, path, clone(value));
  }
  return tree;
}

function deleteAt(tree, path) {
  const segments = path.split(".");
  const parent = getAt(tree, segments.slice(0, -1).join(".")) ?? (segments.length === 1 ? tree : undefined);
  if (parent && typeof parent === "object") delete parent[segments[segments.length - 1]];
}

/** The unsaved changes with one more, or without it when the value is back to the base's. */
function changesWith(path, value) {
  const changes = { ...state.changes };
  // A change to a parent path (e.g. a whole failures list) already covers this one.
  const parent = Object.keys(changes).find(k => path.startsWith(k + ".") && changes[k] !== null);
  if (parent) {
    const holder = { root: clone(changes[parent]) };
    if (value === null) deleteAt(holder, "root" + path.slice(parent.length));
    else setAt(holder, "root" + path.slice(parent.length), value);
    changes[parent] = holder.root;
    if (equal(holder.root, getAt(state.baseTree, parent))) delete changes[parent];
  } else {
    for (const k of Object.keys(changes)) if (k.startsWith(path + ".")) delete changes[k];
    const base = getAt(state.baseTree, path);
    if (equal(value, base) || (value === null && base === undefined)) delete changes[path];
    else changes[path] = clone(value);
  }
  return changes;
}

/** Records a change. */
function setChange(path, value) {
  remember();
  state.changes = changesWith(path, value);
  if (state.batching) return;
  scheduleCheck();
  renderEditor();
}

function snapshot() {
  return clone({ changes: state.changes, layout: state.layout, layoutChanged: state.layoutChanged, draft: state.draft, docRenames: state.docRenames, written: [...state.written], selected: state.selected });
}

function restore(snap) {
  Object.assign(state, clone(snap));
  state.written = new Set(snap.written);
  scheduleCheck();
  renderEditor();
}

/** Keeps the state before an edit, for undo. One entry per user action. */
function remember() {
  if (state.batching) return;
  state.undo.push(snapshot());
  if (state.undo.length > 200) state.undo.shift();
  state.redo = [];
}

/** Runs several edits as one undo step, then checks and redraws once. */
function batch(f) {
  remember();
  state.batching = true;
  try { f(); } finally { state.batching = false; }
  scheduleCheck();
  renderEditor();
}

function undo() {
  if (!state.undo.length) return;
  state.redo.push(snapshot());
  restore(state.undo.pop());
}

function redo() {
  if (!state.redo.length) return;
  state.undo.push(snapshot());
  restore(state.redo.pop());
}

document.addEventListener("keydown", e => {
  if (!(e.ctrlKey || e.metaKey) || !state.project || state.tab === "results") return;
  if (["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement?.tagName)) return;
  const key = e.key.toLowerCase();
  if (key === "z" && !e.shiftKey) { e.preventDefault(); undo(); }
  else if (key === "y" || (key === "z" && e.shiftKey)) { e.preventDefault(); redo(); }
});
document.addEventListener("keydown", e => {
  // From the properties panel, Escape goes back to what's selected in the diagram (#257).
  const sel = state.selected;
  if (e.key === "Escape" && !state.connect && sel?.name && document.activeElement?.closest?.("#properties")
      && !document.querySelector(".select-list, .theme-pop")) {
    const back = document.querySelector(`.diagram [data-key="${CSS.escape(`${sel.section}.${sel.name}`)}"]`);
    if (back) { e.preventDefault(); back.focus(); return; }
  }
  if (e.key === "Escape" && state.connect) { state.connect = null; renderEditor(); }
  else if (e.key === "Escape" && state.tab === "results" && !document.querySelector(".theme-pop")) closeRun();
});

function resetChange(path) {
  remember();
  for (const k of Object.keys(state.changes)) if (related(k, path)) delete state.changes[k];
  scheduleCheck();
  renderEditor();
}

const isChanged = path => Object.keys(state.changes).some(k => related(k, path));
/** Whether a problem from the check is about the value at `path`: a change can hold many
 *  values (a server just added), and the problem says which one it's about. */
const isAt = (e, path) => Boolean(e.change) && related(e.path ?? e.change, path);
const errorFor = path => state.errors.find(e => isAt(e, path));
