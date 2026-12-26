"use strict";
// What the Simulation page offers: decisions and the results shown.

const numberDecisionAt = path => Object.entries(state.draft.decisions).find(([, d]) => d.path === path);

/** "⚑ Make this a decision" under number fields. */
function exposeButton(label, path, value, placeholder) {
  if (path.startsWith("experiment.") || !state.draft) return null;
  const existing = numberDecisionAt(path);
  if (existing) {
    return el("button", { class: "expose on", onclick: () => showDecision(existing[0]),
      title: "This is a decision on the Simulation page: click to set its limits" }, `⚑ Decision: ${existing[1].label}`);
  }
  const parsed = parseNumber(value ?? (placeholder ? parseFloat(placeholder) : undefined));
  if (!parsed || Number.isNaN(parsed.n)) return null;
  return el("button", { class: "expose", "data-expose": path, onclick: () => exposeNumber(label, path, value, parsed) }, "⚑ Make this a decision");
}

function slug(text, taken) {
  const base = (text.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 40)) || "decision";
  let id = base;
  for (let i = 2; taken.includes(id); i++) id = `${base}_${i}`;
  return id;
}

function exposeNumber(label, path, value, { n, unit }) {
  if (value === undefined) {
    // The model must write the value for a decision to set it: the default.
    setChange(path, n);
    state.written.add(path);
  }
  const object = path.split(".")[1];
  const integer = unit === null && Number.isInteger(n);
  const decision = integer
    ? { label: `${object}: ${label}`, path, min: Math.max(1, Math.floor(n / 2)), max: Math.max(n * 2, n + 2) }
    : { label: `${object}: ${label}`, path, min: n / 2, max: n * 2 };
  if (unit) decision.unit = unit;
  const id = slug(`${object} ${label.replace(/\(.*\)/, "")}`, Object.keys(state.draft.decisions));
  state.draft.decisions[id] = decision;
  showDecision(id, false);
  state.message = { kind: "ok", text: `“${decision.label}” is now a decision on the Simulation page. Check its name and limits, then save a version.` };
  scheduleCheck();
  render();
}

function startOffer() {
  const choices = Object.entries(state.draft.decisions).filter(([, d]) => d.choices);
  state.offer = { decision: choices.length ? choices[0][0] : "", newLabel: "", optionLabel: state.saveMessage || "", currentLabel: "As it is now" };
  renderEditor();
}

/** Turn the pending model changes into an option to pick on the Simulation page. */
function offerForm() {
  const o = state.offer;
  const choices = Object.entries(state.draft.decisions).filter(([, d]) => d.choices);
  const isNew = o.decision === "";
  const input = (key, placeholder, id) => el("input", { id, value: o[key], placeholder, oninput: e => { o[key] = e.target.value; } });
  return el("div", { class: "card offer", id: "offer-form" },
    el("div", { class: "group-title" }, "Offer these changes as an option"),
    el("p", { class: "hint", style: "margin: 0 0 10px" },
      "These pending changes won't go into the model. Instead, they become an option to pick in a scenario on the Simulation page; the model stays as it is."),
    el("div", { class: "field" }, el("label", {}, "Decision"),
      el("select", { id: "offer-decision", onchange: e => { o.decision = e.target.value; renderEditor(); } },
        ...choices.map(([id, d]) => el("option", { value: id, selected: o.decision === id ? true : null }, d.label)),
        el("option", { value: "", selected: isNew ? true : null }, "A new decision…"))),
    isNew ? el("div", { class: "field" }, el("label", {}, "The decision (e.g. Repairs on mill B)"), input("newLabel", "Decision", "offer-new-label")) : null,
    isNew ? el("div", { class: "field" }, el("label", {}, "The current setup is called"), input("currentLabel", "As it is now", "offer-current-label")) : null,
    el("div", { class: "field" }, el("label", {}, "This option is called (e.g. Faster crew)"), input("optionLabel", "Option", "offer-option-label")),
    el("div", { class: "actions" },
      el("button", { class: "primary", id: "offer-confirm", onclick: confirmOffer }, "Offer as an option"),
      el("button", { onclick: () => { state.offer = null; renderEditor(); } }, "Cancel")));
}

function confirmOffer() {
  const o = state.offer;
  const optionLabel = o.optionLabel.trim();
  if (!optionLabel || (o.decision === "" && !o.newLabel.trim())) {
    state.message = { kind: "error", text: "Name the option (and the decision, if it's new)." };
    return renderEditor();
  }
  let id = o.decision;
  if (id === "") {
    id = slug(o.newLabel, Object.keys(state.draft.decisions));
    state.draft.decisions[id] = { label: o.newLabel.trim(), choices: { current: { label: o.currentLabel.trim() || "As it is now" } } };
  }
  const decision = state.draft.decisions[id];
  const optionId = slug(optionLabel, Object.keys(decision.choices));
  // Defaults written for number decisions stay in the model.
  const offered = Object.fromEntries(Object.entries(state.changes).filter(([path]) => !state.written.has(path)));
  decision.choices[optionId] = { label: optionLabel, changes: clone(offered) };
  for (const path of Object.keys(offered)) delete state.changes[path];
  state.offer = null;
  showDecision(id, false);
  state.message = { kind: "ok", text: `“${optionLabel}” is now an option of “${decision.label}”. The model is back as it was. Save a version to keep this.` };
  scheduleCheck();
  render();
}

/** Selects a decision: its editor opens in the panel on the right and the Decisions list on the
 *  left (on a wide screen), so a new one is seen where it lives. */
function showDecision(id, draw = true) {
  if (!matchMedia("(max-width: 760px)").matches && state.side !== "decisions") showSide("decisions");
  state.selected = { decision: id };
  state.tab = "model";
  if (state.panelClosed) setPanel(true, false);
  if (draw) render();
}

/** "1 to 3", "0.25 to 1 m/s" or "As it is now · Faster crew". */
function decisionSummary(dec) {
  if (dec.choices) return Object.values(dec.choices).map(c => c.label).join(" · ");
  const n = v => v === undefined || v === null || v === "" ? "?" : String(Math.round(Number(v) * 1e6) / 1e6);
  return `${n(dec.min)} to ${n(dec.max)}${dec.unit ? " " + dec.unit : ""}`;
}

/** The results shown on the Simulation page: the project's, or the defaults. */
function shownResults() {
  return state.draft.results.length ? state.draft.results : state.exposed?.results || [];
}

/** The bar on the left's list of what the Simulation page offers: each decision, then the
 *  results shown. Each opens its editor in the panel on the right. */
function decisionsPanel() {
  const d = state.draft;
  const ready = Boolean(state.baseTree && d);
  const problems = state.exposed?.decision_problems || [];
  const item = (id, selected, current, title, about) => el("button", {
    id, class: current ? "component current" : "component", disabled: ready ? null : true,
    onclick: () => pickInPanel(selected),
  }, el("b", {}, title), el("span", {}, about));
  const decisions = ready ? Object.entries(d.decisions) : [];
  const results = ready ? shownResults() : [];
  return [
    el("h2", {}, "Decisions"),
    problems.length ? el("div", { class: "status", id: "decision-problems" }, "Fix these before publishing:",
      el("ul", {}, problems.map(p => el("li", {}, p)))) : null,
    ...decisions.map(([id, dec]) => item(`decision-${id}`, { decision: id }, state.selected?.decision === id, dec.label, decisionSummary(dec))),
    ready && !decisions.length
      ? el("p", { class: "hint" }, "None yet. Under a number in the properties, click “⚑ Make this a decision”; or change the model and click “Offer as an option…”.")
      : null,
    el("h3", {}, "Shown with them"),
    item("decision-results", { results: true }, Boolean(state.selected?.results), "Results shown",
      results.length ? results.map(r => r.label).join(" · ") : "none"),
    el("p", { class: "hint" }, "What people can change on the Simulation page, once a version is published, and the results they compare."),
  ].filter(Boolean);
}

/** A decision in the panel on the right: its name, explanation, and range or options. */
function decisionEditor(id) {
  const d = state.draft;
  const dec = d.decisions[id];
  const edit = f => { f(dec); scheduleCheck(); renderEditor(); };
  const field = (label, forId, control) => el("div", { class: "field" }, el("label", { for: forId }, label), control);
  const num = (key, label, attrs = {}) => field(label, `f-decision-${key}`, el("input", {
    id: `f-decision-${key}`, type: "number", step: "any", value: dec[key] ?? "", ...attrs,
    onchange: e => edit(x => { if (e.target.value === "") delete x[key]; else x[key] = Number(e.target.value); }),
  }));
  const show = v => typeof v === "string" ? v : JSON.stringify(v);
  const remove = () => {
    delete d.decisions[id];
    state.selected = { ...EXPERIMENT };
    scheduleCheck();
    renderEditor();
  };
  let body;
  if (dec.choices) {
    const options = Object.entries(dec.choices);
    body = [
      el("div", { class: "group-title", style: "margin-top: 14px" }, "Options"),
      el("div", { class: "options" }, ...options.map(([cid, c], i) => el("div", { class: "option" },
        el("div", { class: "row" },
          el("input", { value: c.label ?? "", "aria-label": "Option name", onchange: e => edit(x => { x.choices[cid].label = e.target.value; }) }),
          i === 0 ? el("span", { class: "pill" }, "current setup")
            : el("button", { class: "link danger", onclick: () => edit(x => { delete x.choices[cid]; }) }, "Remove")),
        i === 0 ? el("p", { class: "hint", style: "margin: 2px 0 0" }, "The model as it is.")
          : el("ul", { class: "changes" }, ...Object.entries(c.changes || {}).map(([path, v]) => el("li", {}, el("code", {}, path), " → ", el("code", {}, show(v)))))))),
      el("p", { class: "hint" }, "To add an option, change the model, then click “Offer as an option…” above the diagram."),
    ];
  } else {
    body = [
      el("p", { class: "hint", style: "margin: 4px 0 10px" }, "Sets ", el("code", {}, dec.path), dec.unit ? ` (in ${dec.unit})` : ""),
      el("div", { class: "row" },
        num("min", "Lowest", { "data-bound": `${id}.min` }),
        num("max", "Highest", { "data-bound": `${id}.max` })),
      num("step", "In steps of (optional)"),
    ];
  }
  return el("div", { class: "definition decision", "data-decision-id": id },
    el("h3", {}, dec.label),
    el("div", { class: "kind" }, dec.choices ? "Decision · options" : "Decision · a number"),
    el("div", { class: "field" },
      el("label", { for: "f-decision-label" }, "Name"),
      el("div", { class: "row" },
        el("input", { id: "f-decision-label", value: dec.label ?? "", onchange: e => { if (e.target.value.trim()) edit(x => { x.label = e.target.value.trim(); }); } }),
        el("button", { style: "flex: 0", onclick: remove, title: `Delete the decision ${dec.label}; the model stays as it is` }, "Delete"))),
    field("Explanation (optional)", "f-decision-description", el("textarea", {
      id: "f-decision-description", rows: 3,
      onchange: e => edit(x => { if (e.target.value.trim()) x.description = e.target.value; else delete x.description; }),
    }, dec.description ?? "")),
    ...body);
}

/** The results the Simulation page shows for each scenario, in the panel on the right. */
function resultsEditor() {
  const d = state.draft;
  const measures = state.detail.measures || [];
  const changed = () => { scheduleCheck(); renderEditor(); };
  const rows = d.results.length
    ? el("div", { class: "options results-edit" }, ...d.results.map((r, i) => el("div", { class: "option result-row" },
        el("div", { class: "row" },
          el("input", { value: r.label ?? "", "aria-label": "Result name", onchange: e => { r.label = e.target.value; changed(); } }),
          el("button", { class: "link danger", onclick: () => { d.results.splice(i, 1); changed(); } }, "Remove")),
        el("p", { class: "hint", style: "margin: 4px 0 6px" }, `${r.object} · ${r.measure}`),
        el("select", { "aria-label": `Which way is better for ${r.label}`, onchange: e => { if (e.target.value === "neither") delete r.better; else r.better = e.target.value; changed(); } },
          ...[["higher", "higher is better"], ["lower", "lower is better"], ["neither", "neither"]].map(([v, l]) =>
            el("option", { value: v, selected: (r.better || "neither") === v ? true : null }, l))))))
    : el("p", { class: "hint", style: "margin: 0" }, "The defaults: ",
        (state.exposed?.results || []).map(r => r.label).join(" · ") || "nothing", ".");
  const add = el("select", {
    id: "add-result",
    onchange: e => {
      const m = measures[Number(e.target.value)];
      if (!m) return;
      if (!d.results.length) d.results = clone((state.exposed?.results || []).map(r => ({ label: r.label, object: r.object, measure: r.measure, ...(r.better !== "neither" ? { better: r.better } : {}) })));
      const better = m.measure === "throughput" ? "higher" : ["time in system", "blocked", "failed", "full", "lost", "cost", "total cost", "cost per part"].includes(m.measure) ? "lower" : undefined;
      const label = m.object_type === "model" ? say(m.measure.charAt(0).toUpperCase() + m.measure.slice(1)) : `${m.object} ${m.measure}`;
      d.results.push({ label, object: m.object, measure: m.measure, ...(better ? { better } : {}) });
      changed();
    },
  }, el("option", { value: "" }, "+ Add a result…"), ...measures.map((m, i) => el("option", { value: i }, `${m.object} · ${m.measure}`)));
  return el("div", { class: "definition", id: "results-shown" },
    el("h3", {}, "Results shown"),
    el("div", { class: "kind" }, "On the Simulation page, for each scenario"),
    rows,
    el("div", { class: "field", style: "margin-top: 10px" }, add));
}
