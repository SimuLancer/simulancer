"use strict";
// The model's own measures.

const measuresOf = tree => Object.keys(tree.measures || {});
/** A measure's kind, from the keys it has. */
const measureKind = m => m?.track !== undefined ? "track" : m?.record !== undefined ? "record" : m?.level !== undefined ? "level" : m?.count !== undefined ? "count" : "time";
const MEASURE_KINDS = [
  ["time", "Time between two points"],
  ["count", "Parts through an object"],
  ["level", "Parts in some objects together"],
  ["record", "A value for each part"],
  ["track", "A formula over time"],
];

/** Results of the model's own, besides the built-in ones (`measures:`). */
function measuresPanel(tree) {
  const names = measuresOf(tree);
  return el("div", { class: "group", id: "measures" },
    el("div", { class: "group-title" }, "Measures"),
    ...names.map(m => measureEditor(tree, m)),
    el("button", { id: "add-measure", onclick: () => addMeasure(tree) }, "+ Measure"));
}

function measureEditor(tree, m) {
  const p = `measures.${m}`;
  const value = tree.measures[m] || {};
  const kind = measureKind(value);
  const graph = graphOf(tree);
  const connections = CONNECTIONS.flatMap(s => Object.keys(tree[s] || {}));
  const objects = [...graph.sources, ...graph.servers, ...connections, ...graph.sinks];
  const kindChoice = el("div", { class: "field" },
    el("label", { for: `f-measure-kind-${m}` }, "What it measures"),
    el("select", { id: `f-measure-kind-${m}`, "data-measure-kind": m, onchange: e => setChange(p, newMeasure(tree, e.target.value, value)) },
      ...MEASURE_KINDS.map(([k, label]) => el("option", { value: k, selected: k === kind || null }, say(label)))));
  const fields = kind === "time"
    ? [objectChoice(`${p}.from`, say("From when a part enters"), objects.filter(o => !graph.sinks.includes(o))),
      placesChoice(`${p}.to`, say("Until it leaves (or reaches a sink) the first of"), objects)]
    : kind === "count"
      ? [placesChoice(`${p}.count`, say("Parts leaving (or reaching a sink) any of"), objects)]
      : kind === "record"
        ? [field("Value", `${p}.record`, "formula", "condition"),
          el("p", { class: "hint", style: "margin: -4px 0 8px" }, say("A formula of the part's attributes, the model's variables and now, like now - due; its mean, lowest and highest are reported.")),
          objectChoice(`${p}.at`, say("For each part leaving (or reaching a sink)"), objects)]
        : kind === "track"
          ? [field("Formula", `${p}.track`, "formula", "track"),
            // The examples stay as code: `.parts` is the formula's word, whatever the model calls them.
            el("p", { class: "hint", style: "margin: -4px 0 8px" }, say("Followed over time: the model's variables and the parts in servers and connections, like "),
              el("code", {}, "line_a.parts + line_b.parts"), ", or a condition like ", el("code", {}, "press_in.parts > 5"),
              " for the share of the time it holds. Its mean over time, lowest and highest are reported.")]
          : [levelChoice(tree, `${p}.level`, [...graph.servers, ...connections])];
  return el("div", { class: "resource", "data-measure": m },
    el("div", { class: "row", style: "align-items: center" },
      el("input", { value: m, "aria-label": `measure ${m}`, onchange: e => renameMeasure(m, e.target.value.trim()) }),
      el("button", { style: "flex: 0", onclick: () => setChange(measuresOf(tree).length > 1 ? p : "measures", null), title: `Remove ${m}` }, "Remove")),
    kindChoice,
    ...fields,
    kind === "level" || kind === "track" ? null : partTypesChoice(tree, `${p}.of`),
    kind === "level" || kind === "track" ? null : field(say("Only parts for which this holds"), `${p}.when`, "formula", "condition", say("every part")));
}

/** A new measure of `kind`, keeping the part types and condition of the one it replaces. */
function newMeasure(tree, kind, old = {}) {
  const graph = graphOf(tree);
  const keep = kind === "level" ? {} : Object.fromEntries(["of", "when"].filter(k => old[k] !== undefined).map(k => [k, old[k]]));
  if (kind === "count") return { count: old.to || old.count || old.at || graph.sinks[0] || graph.servers[0], ...keep };
  // A record is at one object: the first of a list.
  if (kind === "level") return { level: graph.servers.slice(0, 1) };
  if (kind === "track") {
    const first = CONNECTIONS.flatMap(s => Object.keys(tree[s] || {}))[0] || graph.servers[0];
    return { track: first ? `${first}.parts` : "0" };
  }
  if (kind === "record") return { record: attributesOf(tree)[0] || "now", at: [].concat(old.to || old.count || old.at || graph.sinks[0])[0], ...keep };
  return { from: old.from || graph.sources[0], to: old.to || old.count || old.at || graph.sinks[0], ...keep };
}

function addMeasure(tree) {
  const taken = allNames(tree);
  let name = "lead_time";
  for (let i = 2; taken.includes(name); i++) name = `lead_time_${i}`;
  setChange(`measures.${name}`, newMeasure(tree, "time"));
}

/** The servers and connections a level counts parts in. */
function levelChoice(tree, path, objects) {
  const value = getAt(tree, path);
  const ticked = value === undefined ? [] : [].concat(value);
  return checkList(path, say("Parts in"), objects, ticked, null, next => setChange(path, next));
}

/** Which part types a measure counts; none ticked means all. */
function partTypesChoice(tree, path) {
  const types = typesOf(tree);
  const value = getAt(tree, path);
  const ticked = value === undefined ? [] : [].concat(value);
  if (types.length < 2 && !ticked.length) return null;
  return checkList(path, say("Only these part types"), types, ticked, "None ticked: every type.",
    next => setChange(path, next.length ? next : null));
}

function renameMeasure(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isObjectName(newName) || allNames(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: names start with a letter, use letters, digits and _, and must differ from the objects' and other measures' names.` };
    return renderEditor();
  }
  batch(() => {
    setChange("measures", Object.fromEntries(Object.entries(tree.measures).map(([k, v]) => [k === oldName ? newName : k, v])));
    renameInDraft(`measures.${oldName}`, `measures.${newName}`, oldName, newName);
  });
}

/** Measures that name an object follow it when it's renamed. */
function renameInMeasures(tree, oldName, newName) {
  for (const [m, value] of Object.entries(tree.measures || {})) {
    const next = { ...value };
    for (const key of ["from", "at"]) if (next[key] === oldName) next[key] = newName;
    for (const key of ["to", "count"]) {
      if (next[key] === oldName) next[key] = newName;
      else if (Array.isArray(next[key]) && next[key].includes(oldName)) next[key] = next[key].map(x => x === oldName ? newName : x);
    }
    if ([].concat(next.level ?? []).includes(oldName)) next.level = [].concat(next.level).map(x => x === oldName ? newName : x);
    // Formulas read objects' state as `name.parts`, `name.busy`...
    for (const key of ["track", "when", "record"]) {
      if (typeof next[key] === "string") next[key] = renameObjectIn(next[key], oldName, newName);
    }
    if (!equal(next, value)) setChange(`measures.${m}`, next);
  }
  // And so do held queues' conditions, `sets` and routes' conditions.
  rewriteFormulas({ ...tree, measures: {} }, text => renameObjectIn(text, oldName, newName));
}

/** A formula with an object's state (`old.parts`, `old.busy`...) read under its new name. */
function renameObjectIn(text, oldName, newName) {
  const escaped = oldName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text.replace(new RegExp(`(?<![\\w-])${escaped}\\.(parts|busy|free|capacity|down)\\b`, "g"), `${newName}.$1`);
}
