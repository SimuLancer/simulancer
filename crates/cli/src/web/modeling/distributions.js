"use strict";
// Times and their distributions, written out or named (#171).

/** Distributions and their parameters, as the model language writes them. */
const DISTRIBUTIONS = {
  constant: { label: "Always the same", params: [["value", "Value", "1 min"]] },
  exponential: { label: "Exponential", params: [["mean", "Mean", "1 min"]] },
  uniform: { label: "Uniform", params: [["min", "Min", "1 min"], ["max", "Max", "2 min"]] },
  triangular: { label: "Triangular", params: [["min", "Min", "1 min"], ["mode", "Most likely", "1.5 min"], ["max", "Max", "2 min"]] },
  pert: { label: "PERT (closer to the most likely)", params: [["min", "Min", "1 min"], ["mode", "Most likely", "1.5 min"], ["max", "Max", "2 min"]] },
  beta: { label: "Beta (any shape between two limits)", params: [["alpha", "Alpha", "2"], ["beta", "Beta", "5"], ["min", "Min", "1 min"], ["max", "Max", "2 min"]], named: true },
  normal: { label: "Normal (never below zero)", params: [["mean", "Mean", "1 min"], ["sd", "Std. deviation", "10 s"]], named: true },
  lognormal: { label: "Lognormal", params: [["mean", "Mean", "1 min"], ["sd", "Std. deviation", "20 s"]], named: true },
  weibull: { label: "Weibull", params: [["shape", "Shape (a number)", "1.5"], ["scale", "Scale", "1 h"]], named: true },
  gamma: { label: "Gamma", params: [["shape", "Shape (a number)", "2"], ["scale", "Scale", "30 s"]], named: true },
  // One field with the whole list.
  empirical: { label: "Empirical (observed values)", params: [["values", "Observed values", "2 min, 3 min, 5 min"]], list: true },
  discrete: { label: "Discrete (values with probabilities)", params: [["values", "Value: probability, ...", "2 min: 30%, 5 min: 70%"]], list: true },
  // A column of one of the project's data files (the Data tab).
  file: { label: "From a data file", params: [], file: true },
};

/** Parameters that are plain numbers, not times. */
const SHAPES = ["shape", "alpha", "beta"];

/** Distributions that start at zero: a fixed time added to them is their minimum. */
const takesFixed = d => !d.list && !d.file && !d.params.some(([name]) => name === "min" || name === "value");

/** What the parameters of a distribution become in another: the ones it also has stay, its
 *  other times take the old ones in order, and what's left gets an example. A shape or a
 *  standard deviation stands for nothing else. */
function carriedValues(params, values, next) {
  const old = Object.fromEntries(params.map(([name], i) => [name, values[i]]).filter(([name]) => !SHAPES.includes(name)));
  const kept = new Set(next.map(([name]) => name).filter(name => old[name]));
  const alone = name => name === "sd" || SHAPES.includes(name);
  const left = Object.keys(old).filter(name => !kept.has(name) && !alone(name)).map(name => old[name]);
  const carried = next.map(([name]) => (kept.has(name) ? old[name] : alone(name) ? null : left.shift()) || null);
  return inOrder(next, carried);
}

const TIME_SECONDS = { ms: 0.001, s: 1, min: 60, h: 3600, d: 86400 };

/** "1.5 min" -> { seconds, unit }; null for anything else, like a variable. A bare number is in
 *  the model's unit, when it has one. */
function readTime(text) {
  const m = String(text).trim().match(/^((?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)\s*(ms|s|min|h|d)?$/i);
  const each = m && TIME_SECONDS[m[2] || currentTree().units?.time];
  return each ? { seconds: Number(m[1]) * each, unit: m[2] || "" } : null;
}

/** Seconds as text, in the unit of `like`. */
const writeTime = (seconds, like) =>
  `${Number((seconds / TIME_SECONDS[like.unit || currentTree().units?.time]).toPrecision(6))} ${like.unit}`.trim();

/** `time` with `fixed` added, in the unit of `time`; as it was when either can't be read. */
function plusFixed(fixed, time) {
  const a = readTime(fixed), b = readTime(time);
  return a && b ? writeTime(a.seconds + b.seconds, b) : time;
}

/** The values carried over, and an example for each one missing (null). A min, most likely and
 *  max that don't go up aren't a distribution: a missing most likely goes halfway between the
 *  other two, and any other time below the one before it becomes as many times that one as in
 *  the examples. */
function inOrder(params, carried) {
  const values = params.map(([, , example], i) => carried[i] ?? example);
  const [least, mode, most] = ["min", "mode", "max"].map(bound => params.findIndex(([name]) => name === bound));
  if (mode >= 0 && carried[least] && carried[most] && !carried[mode]) {
    const [a, m, b] = [least, mode, most].map(i => readTime(values[i]));
    if (a && b && a.seconds < b.seconds && !(m.seconds >= a.seconds && m.seconds <= b.seconds)) values[mode] = writeTime((a.seconds + b.seconds) / 2, a);
  }
  let last = null;
  return params.map(([name, , example], i) => {
    if (!["min", "mode", "max"].includes(name)) return values[i];
    let text = values[i], time = readTime(text);
    if (last && time && (time.seconds < last.time.seconds || (name === "max" && time.seconds <= last.min))) {
      text = writeTime(last.time.seconds * readTime(example).seconds / readTime(last.example).seconds, last.time);
      time = readTime(text);
    }
    last = time && { time, example, min: last ? last.min : time.seconds };
    return text;
  });
}

/** "5 min + gamma(2, 1 min)" -> { fixed: "5 min", drawn: "gamma(2, 1 min)" }: a fixed time and
 *  the distribution added to it. Null for anything else, a formula included. */
function splitFixed(text) {
  const m = String(text).trim().match(/^([^(]*)\+\s*([a-z]+\s*\(.*\))$/);
  // A number, or a variable with a unit after it.
  if (!m || !/^([0-9.]+(e[+-]?[0-9]+)?(\s*(ms|s|min|h|d))?|[a-z_]\w*\s+(ms|s|min|h|d))$/i.test(m[1].trim())) return null;
  return { fixed: m[1].trim(), drawn: m[2] };
}

/** "triangular(1 min, 1.5 min, 2 min)" -> { kind, values }, or null; `fixed` too when a time
 *  is added to it. */
function parseDistribution(text) {
  if (typeof text !== "string") return null;
  const sum = splitFixed(text);
  if (sum) {
    const drawn = parseDistribution(sum.drawn);
    return drawn && { ...drawn, fixed: sum.fixed };
  }
  const file = parseFileDistribution(text);
  if (file) return { kind: "file", values: [], file };
  const m = text.trim().match(/^([a-z]+)\((.*)\)$/);
  if (!m) return text.trim() ? { kind: "constant", values: [text.trim()] } : null;
  const d = DISTRIBUTIONS[m[1]];
  if (!d) return null;
  if (d.list) return { kind: m[1], values: [m[2].trim()] };
  const args = m[2].split(",").map(a => a.trim());
  const values = d.params.map(([name], i) => {
    const named = args.find(a => a.startsWith(name + ":"));
    if (named) return named.slice(name.length + 1).trim();
    return args.some(a => a.includes(":")) ? "" : (args[i] ?? "");
  });
  return { kind: m[1], values };
}

function formatDistribution(kind, values) {
  const d = DISTRIBUTIONS[kind];
  if (kind === "constant") return values[0];
  if (d.list) return `${kind}(${values[0]})`;
  const args = d.params.map(([name], i) => d.named ? `${name}: ${values[i]}` : values[i]);
  return `${kind}(${args.join(", ")})`;
}

const withFixed = (fixed, text) => fixed ? `${fixed} + ${text}` : text;

/** Fields whose time can be a formula over the part (#308). */
const takesFormula = path => /\.(process_time|patience)(\.|$)/.test(path);

/** A time worked out for each part (#308): text that's neither a time like
 *  "2 min", a distribution written out (with a fixed time added or not), nor
 *  a column of a data file. */
function isTimeFormula(text) {
  if (typeof text !== "string" || !text.trim() || parseFileDistribution(text)) return false;
  const t = text.trim();
  const sum = splitFixed(t);
  if (sum) return isTimeFormula(sum.drawn);
  if (/^[0-9.]+(e[+-]?[0-9]+)?(\s*(ms|s|min|h|d))?$/i.test(t)) return false;
  // One distribution written out: its parentheses close at the end.
  const open = t.indexOf("(");
  if (open > 0 && DISTRIBUTIONS[t.slice(0, open).trim()]) {
    let depth = 0;
    for (let i = open; i < t.length; i++) {
      if (t[i] === "(") depth++;
      else if (t[i] === ")" && --depth === 0) return i !== t.length - 1;
    }
  }
  return true;
}

/** A time distribution: pick the kind, fill in its parameters. Anything the
 *  picker can't show stays a plain text field. */
function distField(label, path) {
  const tree = currentTree();
  const value = getAt(tree, path);
  const formulaOk = takesFormula(path);
  // The model's named distributions (#171), offered everywhere but in their own definitions.
  const names = path.startsWith("distributions.") ? [] : distributionsOf(tree);
  // A process time can be a column of a table by part type (#190).
  const columns = path.endsWith(".process_time") ? tableColumns(tree, "type") : [];
  const fromTable = columns.includes(typeof value === "string" ? value.trim() : null);
  const parsed = fromTable ? { kind: "table", values: [value.trim()] }
    : names.length && isDistributionName(value) && names.includes(value.trim()) ? { kind: "named", values: [value.trim()] }
    : formulaOk && isTimeFormula(value) ? { kind: "formula", values: [value.trim()] }
    : names.length && isDistributionName(value) ? { kind: "named", values: [value.trim()] } : parseDistribution(value);
  if (!parsed) return field(label, path);
  const error = errorFor(path);
  const id = `f-${path.replace(/\W/g, "-")}`;
  const d = parsed.kind === "named" || parsed.kind === "table" ? { params: [], byName: true }
    : parsed.kind === "formula" ? { params: [], byName: true } : DISTRIBUTIONS[parsed.kind];
  const options = [...Object.entries(DISTRIBUTIONS).map(([k, x]) => [k, x.label]), ...(names.length ? [["named", "One of the model's distributions"]] : []),
    ...(columns.length ? [["table", say("A table's column, per part type")]] : []),
    ...(formulaOk ? [["formula", say("A formula over the part")]] : [])];
  const kind = el("select", {
    id: `${id}-kind`, "aria-label": `${label}: distribution`,
    onchange: e => {
      if (e.target.value === "named") return setChange(path, names[0]);
      if (e.target.value === "table") return setChange(path, columns[0]);
      if (e.target.value === "formula") {
        const attribute = attributesOf(tree)[0];
        return setChange(path, attribute ? `30 s + ${attribute} * 10 s` : "30 s + 10 s");
      }
      if (parsed.kind === "named") {
        // Start from the named distribution's own definition when it has this kind.
        const own = parseDistribution(tree.distributions?.[parsed.values[0]]);
        if (own && own.kind === e.target.value) return setChange(path, tree.distributions[parsed.values[0]]);
      }
      if (e.target.value === "file") return setChange(path, formatFileDistribution(newFileArgs("empirical")));
      const next = DISTRIBUTIONS[e.target.value];
      const carry = !next.list && !d.list && parsed.kind !== "named";
      let [params, values] = carry ? [d.params, parsed.values] : [[], []];
      if (parsed.fixed && !takesFixed(next)) {
        // The fixed time becomes part of the times that were added to it, and the min of a
        // distribution that has one.
        values = params.map(([name], i) => name === "sd" || SHAPES.includes(name) ? values[i] : plusFixed(parsed.fixed, values[i]));
        const isMin = next.params.some(([name]) => name === "min") && !params.some(([name]) => name === "min");
        if (isMin || !params.length) [params, values] = [[["min"], ...params], [parsed.fixed, ...values]];
      }
      setChange(path, withFixed(takesFixed(next) ? parsed.fixed : null, formatDistribution(e.target.value, carriedValues(params, values, next.params))));
    },
  }, options.map(([k, text]) => el("option", { value: k, selected: k === parsed.kind }, text)));
  const namedPicker = () => el("label", { class: "param" }, "Distribution",
    el("select", { id: `${id}-name`, onchange: e => setChange(path, e.target.value) },
      ...(names.includes(parsed.values[0]) ? [] : [el("option", { value: parsed.values[0], selected: true }, `${parsed.values[0]} (not defined)`)]),
      ...names.map(n => el("option", { value: n, selected: n === parsed.values[0] || null }, `${n}: ${tree.distributions[n]}`))));
  const columnPicker = () => el("label", { class: "param" }, "Column",
    el("select", { id: `${id}-column`, onchange: e => setChange(path, e.target.value) },
      ...columns.map(c => el("option", { value: c, selected: c === parsed.values[0] || null }, c))));
  const formulaPicker = () => el("label", { class: "param" }, say("A time, worked out for each part"),
    formulaInput(path, "part", { id: `${id}-formula`, value: parsed.values[0], placeholder: "30 s + items * 3 s" }));
  const inputs = parsed.kind === "formula" ? [formulaPicker()] : parsed.kind === "table" ? [columnPicker()] : parsed.kind === "named" ? [namedPicker()] : d.file ? [dataFileControls(id, parsed.file, args => setChange(path, withFixed(parsed.fixed, formatFileDistribution(args))), true)] : d.params.map(([name, text], i) => el("label", { class: "param" }, text,
    el("input", {
      id: `${id}-${name}`, value: parsed.values[i],
      onchange: e => {
        const values = [...parsed.values];
        values[i] = e.target.value.trim();
        setChange(path, withFixed(parsed.fixed, formatDistribution(parsed.kind, values)));
      },
    })));
  if (parsed.fixed || (!d.byName && takesFixed(d))) {
    const drawn = parsed.fixed ? splitFixed(value).drawn : value;
    inputs.push(el("label", { class: "param", title: "The shortest it can take: what's drawn is added to it" }, "Fixed time",
      el("input", { id: `${id}-fixed`, value: parsed.fixed || "", placeholder: "none", onchange: e => setChange(path, withFixed(e.target.value.trim(), drawn)) })));
  }
  return el("div", { class: `field dist${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: `${id}-kind` }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the saved value" }, "reset") : null),
    kind,
    el("div", { class: "params" }, ...inputs),
    el("div", { class: "hint", style: "margin: 2px 0 0" }, el("code", { id }, value)),
    d.file || d.byName ? null : el("button", { class: "expose", id: `${id}-fit`, onclick: () => pickDataFile(label, path), title: "Pick a CSV file with observed durations: SimuLancer suggests the distributions that fit them" }, "Fit from data…"),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Fields whose value is a time distribution: a named one can stand in for it. */
const DISTRIBUTION_KEYS = ["process_time", "interarrival", "uptime", "downtime", "changeover", "lead_time", "load_time", "unload_time", "patience"];
const distributionsOf = tree => Object.keys(tree.distributions || {});
/** A name as the model writes names; a distribution written out has parentheses or a number. */
const isDistributionName = text => typeof text === "string" && /^[A-Za-z_][A-Za-z0-9_-]*$/.test(text.trim());

/** Where each named distribution is used: name -> paths ("servers.lathe.process_time"). */
function distributionUsers(tree) {
  const names = new Set(distributionsOf(tree));
  const users = {};
  (function walk(value, path, under) {
    if (typeof value === "string") {
      if (under && names.has(value.trim())) (users[value.trim()] ||= []).push(path);
    } else if (value && typeof value === "object") {
      for (const [k, v] of Object.entries(value)) {
        if (!path && k === "distributions") continue;
        walk(v, path ? `${path}.${k}` : k, under || DISTRIBUTION_KEYS.includes(k));
      }
    }
  })(tree, "", false);
  return users;
}

/** "servers.lathe.failures.0.uptime" -> "lathe: failures: uptime". */
const whereUsed = path => path.split(".").slice(1).filter(s => !/^\d+$/.test(s)).join(": ").replaceAll("_", " ");

function distributionsPanel(tree) {
  const users = distributionUsers(tree);
  return el("div", { class: "group", id: "distributions" },
    el("div", { class: "group-title" }, "Distributions"),
    ...distributionsOf(tree).map(name => {
      const used = users[name] || [];
      return el("div", { class: "resource", "data-distribution": name },
        el("div", { class: "row", style: "align-items: center" },
          el("input", { value: name, "aria-label": `distribution ${name}`, "data-distribution-name": name, onchange: e => renameDistribution(name, e.target.value.trim()) }),
          el("button", { style: "flex: 0", disabled: used.length ? true : null, onclick: () => deleteDistribution(name),
            title: used.length ? "Objects use it: change them first" : `Remove ${name}` }, "Remove")),
        distField("Distribution", `distributions.${name}`),
        el("p", { class: "hint", style: "margin: 2px 0 0" }, used.length ? `Used by ${used.map(whereUsed).join(", ")}.` : "Not used yet."));
    }),
    el("button", { id: "add-distribution", onclick: () => setChange(`distributions.${freeDistributionName(tree)}`, "exponential(1 min)") }, "+ Distribution"));
}

function freeDistributionName(tree) {
  for (let i = 1; ; i++) if (!distributionsOf(tree).includes(`distribution_${i}`)) return `distribution_${i}`;
}

/** Renames a named distribution, and every field that uses it. */
function renameDistribution(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isDistributionName(newName) || distributionsOf(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: a distribution's name uses letters, digits, _ and -, starts with a letter or _, and must be unique.` };
    return renderEditor();
  }
  const used = distributionUsers(tree)[oldName] || [];
  batch(() => {
    setChange("distributions", Object.fromEntries(Object.entries(tree.distributions).map(([k, v]) => [k === oldName ? newName : k, v])));
    for (const path of used) setChange(path, newName);
    renameInDraft(`distributions.${oldName}`, `distributions.${newName}`);
  });
}

function deleteDistribution(name) {
  setChange(distributionsOf(currentTree()).length > 1 ? `distributions.${name}` : "distributions", null);
}
