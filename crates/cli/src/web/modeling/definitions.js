"use strict";
// The list of definitions, and the editors too small for a file: paced lines and the experiment.

/** What the model defines once and objects use: [id, title, names in the model, editor].
 *  Paced lines are made from servers, so they're listed only once there are some. */
const DEFINITIONS = [
  ["part-types", () => say("Part types"), tree => typesOf(tree), partTypesPanel],
  ["attributes", () => say("Part attributes"), tree => attributesOf(tree), attributesPanel],
  ["variables", () => "Variables", tree => variablesOf(tree), variablesPanel],
  ["resources", () => "Resources", tree => Object.keys(tree.resources || {}), resourcesPanel],
  ["vehicles", () => "Vehicles", tree => Object.keys(tree.vehicles || {}), vehiclesPanel],
  ["lines", () => "Paced lines", tree => Object.keys(tree.lines || {}), linesPanel],
  ["schedules", () => "Schedules", tree => Object.keys(tree.schedules || {}), schedulesPanel],
  ["measures", () => "Measures", tree => measuresOf(tree), measuresPanel],
  ["distributions", () => "Distributions", tree => distributionsOf(tree), distributionsPanel],
  ["data", () => "Data files", () => state.data.map(f => f.name), dataPanel],
  ["experiment", () => "Experiment", tree => [experimentSummary(tree)], experimentPanel],
];

/** The list of definitions; each opens its editor in the panel on the right. */
function definitionsPanel() {
  const tree = state.baseTree ? currentTree() : null;
  const items = DEFINITIONS.filter(([id, , names]) => id !== "lines" || (tree && names(tree).length));
  return [
    el("h2", {}, "Definitions"),
    ...items.map(([id, title, names]) => {
      const list = tree ? names(tree) : [];
      return el("button", {
        id: `define-${id}`, class: state.selected?.definition === id ? "component current" : "component",
        disabled: tree ? null : true,
        onclick: () => pickInPanel({ definition: id }),
      }, el("b", {}, title()), el("span", {}, list.length ? list.join(", ") : "none yet"),
        otherTerm(id) ? el("span", { class: "term" }, otherTerm(id)) : null);
    }),
  ];
}

/** Paced lines: stations that move on together every takt. The stations
 *  are listed in the model file; the takt is edited here. */
function linesPanel(tree) {
  const lines = Object.entries(tree.lines || {});
  if (!lines.length) return null;
  return el("div", { class: "group", id: "lines" },
    el("div", { class: "group-title" }, "Paced lines"),
    ...lines.map(([name, l]) => el("div", { class: "resource" },
      el("b", {}, name), el("span", { class: "sub" }, (l.stations || []).join(" → ")),
      field("Takt", `lines.${name}.takt`),
      el("button", { class: "link danger", onclick: () => setChange(`lines.${name}`, null) }, "Remove the line"))));
}

/** What the panel on the right shows when the page opens or the selection is deleted. */
const EXPERIMENT = { definition: "experiment" };

/** "20 replications · 28 d" */
function experimentSummary(tree) {
  const e = tree.experiment || {};
  const n = e.replications ?? 1;
  return [`${n} replication${n === 1 ? "" : "s"}`, e.run_length].filter(Boolean).join(" · ");
}

function experimentPanel(tree) {
  return el("div", { class: "group", id: "experiment" },
    field("Replications", "experiment.replications", "int"),
    field("Warm-up", "experiment.warmup", "text", [], "none"),
    field("Run length (after warm-up)", "experiment.run_length"),
    field("Starts on (a Monday, like 2027-03-01)", "experiment.starts_on", "text", [], "no date"),
    field("Seed", "experiment.seed", "int"),
    field("Precision of key results (±)", "experiment.precision", "text", [], "5%"),
    inputUncertaintySection(tree),
    eventLogFields(tree),
    throughputPerField(tree));
}

/** What throughput is counted per: hour, day, week, or a schedule's working hour. */
function throughputPerField(tree) {
  const path = "outputs.throughput_per";
  const value = getAt(tree, path) ?? "hour";
  const options = [["hour", "Hour"], ["day", "Day"], ["week", "Week"],
    ...Object.keys(tree.schedules || {}).map(name => [name, `Working hour of ${name}`])];
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-throughput-per" }, "Count throughput per",
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    el("select", { id: "f-throughput-per", onchange: e => setChange(path, e.target.value === "hour" ? null : e.target.value) },
      options.map(([v, label]) => el("option", { value: v, selected: v === value ? true : null }, label))),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** outputs.event_log: none, jsonl (the animation), parquet (for analysis) or both. */
function eventLogFields(tree) {
  const value = getAt(tree, "outputs.event_log");
  const has = format => value === format || (Array.isArray(value) && value.includes(format));
  const set = (format, on) => {
    const formats = ["jsonl", "parquet"].filter(f => f === format ? on : has(f));
    setChange("outputs.event_log", formats.length === 0 ? null : formats.length === 1 ? formats[0] : formats);
  };
  return el("div", {},
    el("label", { class: "check" },
      el("input", { type: "checkbox", id: "f-event-log", checked: has("jsonl") || null, onchange: e => set("jsonl", e.target.checked) }),
      "Record an animation (replication 1)"),
    el("label", { class: "check", title: "events.parquet: every event of replication 1, one row each, for pandas, R, DuckDB or Power BI" },
      el("input", { type: "checkbox", id: "f-event-log-parquet", checked: has("parquet") || null, onchange: e => set("parquet", e.target.checked) }),
      "Save the events for analysis (Parquet)"));
}

/** Resampling the observed data (#192): a section closed until used, offered once the
 *  model reads a data file. */
function inputUncertaintySection(tree) {
  const value = tree.experiment?.input_uncertainty;
  if (!value && !state.data.length) return null;
  const path = "experiment.input_uncertainty";
  const resamples = value?.resamples;
  const reps = Number(tree.experiment?.replications) || 0;
  return section("experiment", "input-uncertainty", "Input uncertainty", { used: !!value, summary: value ? `${resamples} resamples` : "" },
    el("label", { class: "check" },
      el("input", {
        type: "checkbox", id: "f-input-uncertainty", checked: value ? true : null,
        onchange: e => setChange(path, e.target.checked ? { resamples: 20 } : null),
      }), "Tell how much the observed data adds to the results' uncertainty"),
    value ? [
      field("Resamples of the data", `${path}.resamples`, "int"),
      el("p", { class: "hint" }, `The data files are resampled with replacement and the model run again for each: ${resamples} × ${reps} replications more than the run alone. ` +
        "The report says how much wider the intervals are once the data's own uncertainty counts. Tables, arrival times and distributions written in the model aren't resampled."),
    ] : null);
}
