"use strict";
// The controls the panels share: fields, numbers, periods of the day, lists and sections.

/** A labeled input bound to a change path. `placeholder` shows the default
 *  when the model doesn't set the value. */
/** A labelled input or select for the value at `path`. A select's `also(value)` makes
 *  more changes that go with the choice, undone together with it. */
function field(label, path, kind = "text", options = [], placeholder = null, also = null) {
  const value = getAt(currentTree(), path);
  const error = errorFor(path);
  const id = `f-${path.replace(/\W/g, "-")}`;
  const read = raw => {
    // An optional field (one with a placeholder) left empty goes back to its default.
    if (raw === "" && placeholder !== null) return null;
    return kind === "int" && /^\d+$/.test(raw) ? Number(raw) : kind === "number" ? numberOrFormula(raw) : raw;
  };
  let input;
  if (kind === "formula") {
    // `options` is what the formula reads (FORMULA_READS).
    input = formulaInput(path, options, { id, value, placeholder, write: read });
  } else if (kind === "select") {
    const choose = v => also ? batch(() => { setChange(path, v); also(v); }) : setChange(path, v);
    input = el("select", { id, onchange: e => choose(e.target.value) },
      options.map(o => el("option", { value: o, selected: o === value }, o.replaceAll("_", " "))));
  } else {
    // The model's plain numbers can be formulas over its variables (#314); a variable's own
    // start and the experiment's can't.
    const plain = kind === "text" || /^(variables|experiment)\./.test(path);
    input = plain
      ? el("input", { id, value: value ?? "", placeholder, inputmode: kind === "int" ? "numeric" : null, onchange: e => setChange(path, read(e.target.value.trim())) })
      : numberInput(path, { id, value, placeholder, inputmode: kind === "int" ? "numeric" : null, write: read });
  }
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: id }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    input,
    exposeButton(label, path, value, placeholder),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** A number as the model writes it: `2`, or `8 m`. */
function parseNumber(value) {
  if (typeof value === "number") return { n: value, unit: null };
  const m = typeof value === "string" && value.trim().match(/^(-?\d+(?:\.\d+)?)\s+(\S+)$/);
  return m ? { n: Number(m[1]), unit: m[2] } : null;
}

/** What was typed where a plain number goes: a number, or the text of a
 *  formula over the model's variables (#314). Nothing is zero. */
function numberOrFormula(text) {
  const t = text.trim(), n = Number(t.replace(",", "."));
  return Number.isFinite(n) ? n : t;
}

/** A field for a number of the model, which can be a formula over the variables: like
 *  formulaInput, which it is when there are any. */
function numberInput(path, { value, write = numberOrFormula, at, ...attrs }) {
  if (variablesOf(currentTree()).length) return formulaInput(path, "number", { value, write, at, ...attrs, inputmode: null });
  return el("input", { ...attrs, value: value ?? "", onchange: e => setChange(path, write(e.target.value.trim())) });
}

/** A whole number of parts: `20`, or a range written `20-30` (each value
 *  equally likely); empty is the default. */
function countField(label, path, placeholder, id) {
  const value = getAt(currentTree(), path);
  const text = value && typeof value === "object"
    ? ("min" in value ? `${value.min}-${value.max}` : Object.values(value)[0] ?? "")
    : value ?? "";
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: id }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    el("input", {
      id, value: text, placeholder, inputmode: "numeric",
      onchange: e => setChange(path, parseCount(e.target.value)),
    }),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** `20` -> 20, `20-30` -> { min: 20, max: 30 }, empty -> null (the default). */
function parseCount(text) {
  const t = text.trim();
  if (t === "") return null;
  const range = t.match(/^(\d+)\s*(?:-|to)\s*(\d+)$/);
  if (range) return { min: Number(range[1]), max: Number(range[2]) };
  return /^\d+$/.test(t) ? Number(t) : t;
}

const WEEKDAYS = [["mon", "Monday"], ["tue", "Tuesday"], ["wed", "Wednesday"], ["thu", "Thursday"], ["fri", "Friday"], ["sat", "Saturday"], ["sun", "Sunday"]];

/** How long a period of the day (`08:00-12:00`) lasts, in hours; one that
 *  ends at or before its start runs past midnight. 0 if it isn't one. */
function periodHours(period) {
  const m = period.match(/^(\d\d):(\d\d)-(\d\d):(\d\d)$/);
  if (!m) return 0;
  let hours = (Number(m[3]) * 60 + Number(m[4]) - Number(m[1]) * 60 - Number(m[2])) / 60;
  if (hours <= 0) hours += 24;
  return hours;
}

/** Periods of the day with a number each, `{ "08:00-12:00": 60 }`: the one
 *  control for anything that changes with the time of day (arrivals per
 *  hour, capacities). `expose` labels each period's number so it can be
 *  made a decision. */
function periodsField({ path, rows, id, addId, error, label, valueLabel, newValue, hint, expose }) {
  const write = entries => setChange(path, Object.fromEntries(entries));
  const withValue = (i, value) => Object.fromEntries(rows.map(([k, v], j) => j === i ? [k, value] : [k, v]));
  return el("div", { class: `field profile${isChanged(path) ? " changed" : ""}${error ? " error" : ""}`, id },
    el("label", {}, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    ...rows.map(([period, value], i) => el("div", {},
      el("div", { class: "row", style: "margin-bottom: 4px; align-items: center" },
        el("input", { value: period, "aria-label": "Period", "data-period": i,
          onchange: e => write(rows.map(([k, v], j) => j === i ? [e.target.value.trim(), v] : [k, v])) }),
        numberInput(path, { value, inputmode: "decimal", "aria-label": valueLabel, "data-value": i, style: "max-width: 90px",
          at: `${path}.${period}`, write: text => withValue(i, numberOrFormula(text)) }),
        el("button", { style: "flex: 0", disabled: rows.length < 2 ? true : null, onclick: () => write(rows.filter((_, j) => j !== i)) }, "Remove")),
      expose && !period.includes(".") ? exposeButton(`${expose} ${period}`, `${path}.${period}`, value, null) : null)),
    el("button", { class: "link", id: addId, style: "padding: 2px 0",
      onclick: () => {
        const last = rows.length ? rows[rows.length - 1][0].split("-")[1] : "08:00";
        const [h, m] = (last || "08:00").split(":").map(Number);
        const end = `${String(Math.min(24, (h || 0) + 2)).padStart(2, "0")}:${String(m || 0).padStart(2, "0")}`;
        write([...rows, [`${last}-${end}`, rows.length ? rows[rows.length - 1][1] : newValue]]);
      } }, "+ Period"),
    el("div", { class: "hint", style: "margin-top: 4px" }, hint),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Ticked names, written as a list. */
function checkList(path, label, names, ticked, hint, write) {
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", {}, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    ...names.map(n => el("label", { class: "check" },
      el("input", {
        type: "checkbox", "data-check": n, checked: ticked.includes(n) ? true : null,
        onchange: e => write(e.target.checked ? names.filter(x => x === n || ticked.includes(x)) : ticked.filter(x => x !== n)),
      }), n)),
    hint ? el("p", { class: "hint", style: "margin: 4px 0 0" }, hint) : null,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** A list to put in order, highest priority first, with a ↑ on each item. */
function orderList(items, onOrder, label = x => x) {
  return items.map((x, i) => el("div", { class: "order-item" },
    el("span", {}, `${i + 1}. ${label(x)}`),
    el("button", {
      disabled: i === 0 ? true : null, "aria-label": `raise ${x}`,
      onclick: () => { const o = [...items]; [o[i - 1], o[i]] = [o[i], o[i - 1]]; onOrder(o); },
    }, "↑")));
}

/** One object, by name. */
function objectChoice(path, label, objects) {
  const value = getAt(currentTree(), path);
  const error = errorFor(path);
  const id = `f-${path.replace(/\W/g, "-")}`;
  const options = value && !objects.includes(value) ? [value, ...objects] : objects;
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: id }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    el("select", { id, onchange: e => setChange(path, e.target.value) },
      ...options.map(o => el("option", { value: o, selected: o === value || null }, o))),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** One object or several, a select each: one is written as a name, more as a list. */
function placesChoice(path, label, objects) {
  const value = getAt(currentTree(), path);
  const chosen = value === undefined ? [] : [].concat(value);
  const error = errorFor(path);
  const base = `f-${path.replace(/\W/g, "-")}`;
  const write = next => setChange(path, next.length === 1 ? next[0] : next);
  const spare = objects.find(o => !chosen.includes(o));
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: base }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    ...chosen.map((v, k) => {
      const options = objects.includes(v) ? objects : [v, ...objects];
      return el("div", { class: "row", style: "align-items: center" },
        el("select", { id: k ? `${base}-${k}` : base, "aria-label": k ? `${label} (${k + 1})` : null,
          onchange: e => write(chosen.map((x, j) => j === k ? e.target.value : x)) },
          ...options.map(o => el("option", { value: o, selected: o === v || null }, o))),
        chosen.length > 1 ? el("button", { style: "flex: 0", "data-remove-place": v, title: `Remove ${v}`, onclick: () => write(chosen.filter((_, j) => j !== k)) }, "×") : null);
    }),
    spare ? el("button", { class: "link", id: `${base}-add`, style: "padding: 0", onclick: () => write([...chosen, spare]) }, "+ or another") : null,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** `ready` or `[ready, go]` as a list. */
const namesList = v => v === undefined || v === null ? [] : Array.isArray(v) ? v : [v];

/** Sections opened or closed by hand, by kind of object and section ("servers.resources"): the
 *  choice holds for every object of that kind until the page is reloaded. */
const handSections = new Map();

/** A part of the properties under a title that opens and closes. It starts open when the object
 *  uses it or a field in it has an error, unless opened or closed by hand. The summary after the
 *  title says what's inside, so a closed section still reads at a glance. No fields, no section. */
function section(kind, id, title, { used = false, summary = "" } = {}, ...children) {
  const fields = children.flat().filter(Boolean);
  if (!fields.length) return null;
  const key = `${kind}.${id}`;
  const error = fields.some(f => f.matches?.(".error") || f.querySelector?.(".error"));
  const open = error || (handSections.has(key) ? handSections.get(key) : used);
  const details = el("details", { class: "group section", "data-section": id, ...(open ? { open: "" } : {}) },
    el("summary", { class: "group-title" }, title, summary ? el("span", { class: "section-summary" }, ` · ${summary}`) : null),
    ...fields);
  // Creating it open fires a toggle too; only a change from what's shown is a choice.
  let shown = open;
  details.addEventListener("toggle", () => {
    if (details.open === shown) return;
    shown = details.open;
    handSections.set(key, shown);
  });
  return details;
}

/** The parts of a section's summary that are there, joined. */
const joined = (...parts) => parts.filter(x => x !== null && x !== undefined && x !== false && x !== "" && x !== 0).join(" · ");
