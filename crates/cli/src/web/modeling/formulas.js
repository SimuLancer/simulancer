"use strict";
// The one control for formulas: a text field that suggests what the formula can read as it's
// typed, and says what's wrong with it, and underlines where, before it's entered.

/** What formulas can call, how it's written, and what it does. */
const FORMULA_FUNCTIONS = {
  if: ["if(condition, value, otherwise)", "one value or another"],
  min: ["min(a, b)", "the lowest of two"],
  max: ["max(a, b)", "the highest of two"],
  floor: ["floor(number)", "rounds down"],
  mod: ["mod(value, divisor)", "what's left after dividing"],
};
const FORMULA_CLOCK = { now: "time since the run started", time_of_day: "time since midnight" };
const FORMULA_WEEK = { weekday: "1 for Monday to 7", mon: "1", tue: "2", wed: "3", thu: "4", fri: "5", sat: "6", sun: "7" };
/** These need the run's first date (`experiment.starts_on`). */
const FORMULA_DATE = { day_of_month: "1 to 31", month: "1 to 12", days_in_month: "28 to 31" };
/** In the order they're suggested: `m` is far more often a minute than a millisecond. */
const FORMULA_UNITS = { s: "seconds", min: "minutes", h: "hours", d: "days", ms: "milliseconds" };

/** Words formulas use, which can't name an attribute. The newer ones can: a model's own name
 *  comes before them (`NOT_RESERVED` in crates/model/src/formula.rs). */
const FORMULA_WORDS = ["type", "and", "or", "not", "mm", "cm", "m", "km",
  ...[FORMULA_FUNCTIONS, FORMULA_CLOCK, FORMULA_WEEK, FORMULA_UNITS, DISTRIBUTIONS].flatMap(Object.keys)].filter(w => !["pert", "beta"].includes(w));

/** What formulas read of an object's state, as `name.property`. */
const FORMULA_STATE = {
  servers: { parts: "parts in it", busy: "slots working", free: "slots free now", capacity: "slots on duty now", down: "down for a failure" },
  connections: { parts: "parts on it" },
  resources: { busy: "units in use", free: "units free now", capacity: "units on duty now" },
};

/** What each kind of formula reads, besides numbers, functions and the variables:
 *  - part: the part's attributes, type and table values;
 *  - clock: now and the time of day; date: the weekday and the date;
 *  - state: the objects' state; draws: random numbers;
 *  - fixed: only variables no object changes, since it's worked out when the model loads. */
const FORMULA_READS = {
  // Worked out once for each part: `sets`, times, kits, `by_condition`.
  part: { part: true, clock: true, date: true, state: true, draws: true },
  // Looked at again and again, or only measured: nothing drawn.
  condition: { part: true, clock: true, date: true, state: true },
  // A sink's `sets`, `track`, a queue's order, `day_factor`, a number of the model.
  track: { state: true },
  order: { part: true, clock: true, date: true },
  day: { date: true, fixed: true },
  number: { fixed: true },
};

/** The variables objects change as the model runs. */
const variablesSet = tree => new Set(["sources", "servers", "sinks"]
  .flatMap(section => Object.values(tree[section] || {}).flatMap(o => Object.keys(o?.sets || {}))));

/** What `text` could go on with at `caret`: { from, to, items: [{ text, what, insert, open }] },
 *  where `insert` goes between `from` and `to`, and `open` shows what comes after it. With
 *  `all`, an empty word lists everything that could start there. */
function formulaSuggestions(text, caret, reads, tree, all = false) {
  const before = text.slice(0, caret);
  const word = before.match(/[A-Za-z_]\w*$/)?.[0] ?? "";
  const rest = text.slice(caret).match(/^\w*/)[0].length;
  const matching = (typed, items, to = caret + rest) => {
    const t = typed.toLowerCase();
    const starts = items.filter(i => i.text.toLowerCase().startsWith(t));
    const found = [...starts, ...items.filter(i => t.length > 1 && !starts.includes(i) && i.text.toLowerCase().includes(t))];
    // What's already there in full has nothing to add.
    const done = found.length === 1 && found[0].insert === text.slice(caret - typed.length, to);
    return { from: caret - typed.length, to, items: done ? [] : found };
  };
  const none = { from: caret, to: caret, items: [] };
  const words = (map, extra = {}) => Object.entries(map).map(([k, what]) => ({ text: k, insert: k, what, ...extra }));

  // A distribution's arguments are numbers and times.
  const inDraw = Boolean(DISTRIBUTIONS[formulaCall(before)]);
  const connectors = inDraw ? [] : words({ and: "both hold", or: "either holds" });
  // After a number: its unit.
  const unit = before.match(/(?:^|[^\w.:])(?:\d+\.?\d*|\.\d+)(\s*)([a-z]*)$/);
  if (unit) {
    if (!unit[2] && !all) return none;
    const units = reads.fixed ? [] : words(FORMULA_UNITS).map(u => ({ ...u, insert: unit[1] || unit[2] ? u.insert : ` ${u.insert}` }));
    return matching(unit[2], [...units, ...(unit[1] ? connectors : [])]);
  }
  if (inDraw) return none;
  // After `type ==`: a part type.
  const type = reads.part && before.match(/\btype\s*[!=]=\s*([\w-]*)$/);
  if (type) return matching(type[1], typesOf(tree).map(t => ({ text: t, insert: t, what: say("part type") })), caret + text.slice(caret).match(/^[\w-]*/)[0].length);
  // After `name.`: what's read of it.
  const dotted = before.match(/(?:^|[^\w.])([A-Za-z_]\w*)\.(\w*)$/);
  if (dotted) return matching(dotted[2], formulaProperties(dotted[1], reads, tree));
  if (/[\w.]$/.test(before.slice(0, before.length - word.length)) || (!word && !all)) return none;
  // After a whole value: something that joins conditions. Otherwise, a value.
  const last = before.slice(0, before.length - word.length).trimEnd();
  if (last && !/[-+*/(,<>=]$/.test(last) && !/(^|\W)(and|or|not)$/.test(last)) return matching(word, connectors);

  const changed = reads.fixed ? variablesSet(tree) : new Set();
  const readable = name => /^[A-Za-z_]\w*$/.test(name);
  const objects = (section, what) => Object.keys(tree[section] || {}).filter(readable).map(n => ({ text: n, insert: `${n}.`, what, open: true }));
  // A model's attribute or variable called `month` is what `month` means there.
  const own = [...attributesOf(tree), ...variablesOf(tree)];
  return matching(word, [
    ...(reads.part ? attributesOf(tree).map(a => ({ text: a, insert: a, what: "attribute" })) : []),
    ...variablesOf(tree).filter(v => !changed.has(v)).map(v => ({ text: v, insert: v, what: "variable" })),
    ...(reads.part ? Object.keys(tree.tables || {}).filter(readable).map(t => ({ text: t, insert: `${t}.`, what: "table", open: true })) : []),
    ...(reads.state ? [...objects("servers", "server"), ...CONNECTIONS.flatMap(s => objects(s, s.slice(0, -1))), ...objects("resources", "resource")] : []),
    ...(reads.part ? [{ text: "type", insert: "type == ", what: say("the part's type"), open: true }] : []),
    ...(reads.clock ? words(FORMULA_CLOCK) : []),
    ...(reads.date ? words(FORMULA_WEEK) : []),
    ...(reads.date && tree.experiment?.starts_on ? words(FORMULA_DATE).filter(w => !own.includes(w.text)) : []),
    ...Object.entries(FORMULA_FUNCTIONS).map(([f, [, what]]) => ({ text: f, insert: `${f}(`, what })),
    ...(reads.draws ? Object.entries(DISTRIBUTIONS).filter(([, d]) => !d.file).map(([k]) => ({ text: k, insert: `${k}(`, what: "random draw" })) : []),
    { text: "not", insert: "not ", what: "a condition that doesn't hold" },
  ]);
}

/** What a formula reads of `name`: an object's state, or a table's columns. */
function formulaProperties(name, reads, tree) {
  const kind = tree.servers?.[name] ? "servers" : tree.resources?.[name] ? "resources" : CONNECTIONS.some(s => tree[s]?.[name]) ? "connections" : null;
  if (kind) return reads.state ? Object.entries(FORMULA_STATE[kind]).map(([p, what]) => ({ text: p, insert: p, what: say(what) })) : [];
  if (!reads.part || !tree.tables?.[name]) return [];
  return tableColumns({ tables: { [name]: tree.tables[name] } }, tree.tables[name].by || "type")
    .map(c => c.slice(name.length + 1)).map(c => ({ text: c, insert: c, what: "column" }));
}

/** The function or distribution whose parentheses the end of `before` is in, if any. */
function formulaCall(before) {
  let depth = 0;
  for (let i = before.length - 1; i >= 0; i--) {
    if (before[i] === ")") depth++;
    else if (before[i] === "(" && depth-- === 0) {
      const name = before.slice(0, i).match(/([A-Za-z_]\w*)\s*$/)?.[1];
      if (name) return name;
      depth = 0;
    }
  }
  return null;
}

/** Whether a formula stops halfway (`now +`, `max(a,`): too soon to say it's wrong. */
const formulaUnfinished = text => /([-+*/(,<>=!.]|\b(and|or|not|type))$/.test(text) || text.split("(").length > text.split(")").length;

/** How what the caret is inside of is written: `if(condition, value, otherwise)`, or an
 *  example of a distribution. */
function formulaUsage(before) {
  const name = formulaCall(before);
  if (FORMULA_FUNCTIONS[name]) return FORMULA_FUNCTIONS[name][0];
  const d = name && DISTRIBUTIONS[name];
  return d && !d.file ? (name === "constant" ? "constant(1 min)" : formatDistribution(name, d.params.map(p => p[2]))) : null;
}

/** A field for the formula at `path`, which reads what FORMULA_READS[reads] says. `value` is its
 *  text. When the formula is part of a bigger value, `write(text)` is the value to put at `path`
 *  and `at` is where the formula is in it. Everything else goes to the <input>. */
function formulaInput(path, reads, { value, write = text => text, at = path, style, ...attrs }) {
  const message = el("div", { class: "message", id: `formula-message-${++formulaInput.count}` });
  const input = el("input", { autocomplete: "off", autocapitalize: "off", spellcheck: "false", role: "combobox", "aria-autocomplete": "list", "aria-expanded": "false",
    ...attrs, value: value ?? "" });
  // An <input> can't underline part of its text: the same text over it, unseen, does.
  const mark = el("div", { class: "formula-mark", "aria-hidden": "true" });
  const underline = span => {
    if (!span) return mark.remove();
    const text = input.value, characters = [...text.trimStart()];
    const piece = (from, to) => characters.slice(from, to).join("");
    const end = span.start + span.length;
    mark.replaceChildren(el("span", {}, text.slice(0, text.length - text.trimStart().length) + piece(0, span.start), el("u", {}, piece(span.start, end)), piece(end)));
    input.after(mark);
    follow();
  };
  const follow = () => { if (mark.firstChild) mark.firstChild.style.transform = `translateX(${-input.scrollLeft}px)`; };
  const box = el("div", { class: "formula" }, el("div", { class: "formula-line", style }, input));
  const suggest = all => openSuggestions(input, FORMULA_READS[reads], all);

  // What was wrong with the formula before it was touched no longer says how it is now. It
  // comes back if the field is left as it was.
  const settle = () => {
    const outer = input.closest(".error:not(.formula)");
    if (!outer) return;
    PLACE.waiting = true;
    outer.classList.remove("error");
    for (const m of outer.querySelectorAll(".message")) if (m !== message) m.remove();
  };
  const show = problem => {
    const text = problem?.message;
    underline(problem?.span);
    if (text && text !== message.textContent) announce(text);
    message.textContent = text || "";
    if (text) box.append(message); else message.remove();
    box.classList.toggle("error", Boolean(text));
    if (text) { input.setAttribute("aria-invalid", "true"); input.setAttribute("aria-describedby", message.id); }
    else { input.removeAttribute("aria-invalid"); input.removeAttribute("aria-describedby"); }
  };
  // The server reads the model as it would be with this formula; nothing is recorded.
  const check = debounce(async () => {
    const text = input.value.trim();
    if (!input.isConnected || SUGGESTIONS.open?.rows.length) return;
    if (!text || formulaUnfinished(text)) return show(null);
    const body = { changes: changesWith(path, write(text)) };
    const { ok, data } = await api("POST", `projects/${encodeURIComponent(state.project)}/check`, body);
    if (!ok || !input.isConnected || input.value.trim() !== text || SUGGESTIONS.open?.rows.length) return;
    show(data.errors?.find(e => isAt(e, at)));
  }, 400);

  input.addEventListener("input", () => {
    settle();
    show(null);
    suggest(false);
    check();
  });
  input.addEventListener("keydown", e => {
    const open = SUGGESTIONS.open;
    const moves = { ArrowDown: 1, ArrowUp: -1 };
    if ((e.key === "ArrowDown" || (e.key === " " && e.ctrlKey)) && !open?.rows.length) suggest(true);
    else if (!open) return;
    else if (e.key in moves && open.rows.length) open.activate((open.active() + moves[e.key] + open.rows.length) % open.rows.length, true);
    // Enter enters the formula, unless the arrows picked something.
    else if (open.active() >= 0 && (e.key === "Tab" && !e.shiftKey || e.key === "Enter" && open.moved())) open.pick();
    else if (e.key === "Escape") closeSuggestions();
    else {
      if (e.key === "Enter") closeSuggestions();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  });
  input.addEventListener("scroll", follow);
  input.addEventListener("suggestionsclosed", check);
  input.addEventListener("blur", () => closeSuggestions());
  input.addEventListener("change", () => setChange(path, write(input.value.trim())));
  // What was wrong when it was entered: the message is the whole field's.
  if (state.checked) underline(state.errors.find(e => e.span && isAt(e, at))?.span);
  return box;
}
formulaInput.count = 0;

// --- the list of suggestions -----------------------------------------------------------------

const SUGGESTIONS = { open: null };

function closeSuggestions() {
  const open = SUGGESTIONS.open;
  if (!open) return;
  SUGGESTIONS.open = null;
  open.list.remove();
  open.input.setAttribute("aria-expanded", "false");
  open.input.removeAttribute("aria-controls");
  open.input.removeAttribute("aria-activedescendant");
  open.input.dispatchEvent(new Event("suggestionsclosed"));
}

/** Shows what the formula in `input` could go on with, or closes the list when there's nothing. */
function openSuggestions(input, reads, all) {
  const caret = input.selectionStart;
  const { from, to, items } = formulaSuggestions(input.value, caret, reads, currentTree(), all);
  const usage = formulaUsage(input.value.slice(0, caret));
  if (!items.length && !usage) return closeSuggestions();
  if (SUGGESTIONS.open) SUGGESTIONS.open.list.remove();
  const pick = ({ insert, open }) => {
    input.focus();
    input.setRangeText(insert, from, to, "end");
    closeSuggestions();
    // Typed by hand or picked, it's the same: the panel knows it's being edited.
    input.dispatchEvent(new Event("input", { bubbles: true }));
    if (open) openSuggestions(input, reads, true);
    else if (!insert.endsWith("(")) closeSuggestions();
  };
  const rows = items.map((item, i) => {
    const row = el("div", { class: "select-option", role: "option", id: `suggestion-${i}`, "aria-selected": "false" },
      el("span", { class: "suggest-name" }, item.text), el("span", { class: "suggest-what" }, item.what));
    row.addEventListener("click", () => pick(item));
    row.addEventListener("mousemove", () => activate(i));
    return row;
  });
  const list = el("div", { class: "select-list suggest-list" },
    rows.length ? el("div", { role: "listbox", id: "suggestions", "aria-label": "Suggestions" }, ...rows) : null,
    usage ? el("div", { class: "suggest-usage" }, "Like ", el("code", {}, usage)) : null);
  // Picking with the mouse or a finger keeps the focus in the field.
  list.addEventListener("mousedown", e => e.preventDefault());
  document.body.append(list);
  placeList(list, input);
  let active = -1, moved = false;
  const activate = (i, byKey = false) => {
    rows[active]?.classList.remove("active");
    rows[active]?.setAttribute("aria-selected", "false");
    active = i;
    moved ||= byKey;
    rows[i].classList.add("active");
    rows[i].setAttribute("aria-selected", "true");
    input.setAttribute("aria-activedescendant", rows[i].id);
    if (byKey) rows[i].scrollIntoView({ block: "nearest" });
  };
  SUGGESTIONS.open = { input, list, rows, activate, active: () => active, moved: () => moved, pick: () => pick(items[active]) };
  input.removeAttribute("aria-activedescendant");
  if (!rows.length) {
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-controls");
    return;
  }
  input.setAttribute("aria-expanded", "true");
  input.setAttribute("aria-controls", "suggestions");
  // Tab takes the first one, unless the word is already whole.
  const word = input.value.slice(from, to);
  if (word && !items.some(i => i.text === word) && items[0]?.text.startsWith(word)) activate(0);
}

// The list follows its field as the panel scrolls, until the field is out of sight.
function followField() {
  const { open } = SUGGESTIONS;
  if (!open) return;
  const field = open.input.getBoundingClientRect(), panel = document.getElementById("properties").getBoundingClientRect();
  if (field.bottom < panel.top || field.top > panel.bottom) closeSuggestions();
  else placeList(open.list, open.input);
}
document.addEventListener("scroll", e => { if (!SUGGESTIONS.open?.list.contains(e.target)) followField(); }, true);
window.addEventListener("resize", followField);
