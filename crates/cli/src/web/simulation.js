"use strict";
// The Simulation page (/simulation): published versions only. The decisions the
// Modeling page made available, scenarios built from them, and comparisons with
// the current setup in plain language.

const state = {
  project: null,      // id
  detail: null,       // GET /projects/{id}?version=...
  scenarios: [],      // of this version
  selected: new Set(),
  editing: null,      // null, or { id (null for new), name, decisions }
  comparison: null,   // GET /comparisons/{id}
  finding: null,      // the "Find the best values" form: { picked, result, share }
  selection: null,    // its outcome: { result, best, tied, stages, most, difference, unit }
  details: null,      // { run, name }: a run whose report/animation is open
  view: "report",
  message: null,
};

const enc = encodeURIComponent;

async function openProject(id, version = "latest") {
  const { ok, data } = await api("GET", `projects/${enc(id)}?version=${enc(version)}`);
  if (!ok) {
    // Only who builds the model sees that there's one, not published yet.
    const { ok: exists, data: working } = await api("GET", `projects/${enc(id)}`);
    return projectMissing(document.getElementById("main"), exists
      ? `${working.name} isn't published yet. Publish a version from its Modeling page to simulate scenarios here.`
      : data.error || `The project ${id} can't be opened.`);
  }
  showProjectName(data, PAGES.simulation);
  stopAnimation();
  Object.assign(state, { project: id, detail: data, editing: null, details: null, message: null, comparison: null, finding: null, selection: null });
  state.selected = new Set();
  await loadScenarios();
  // Pick up the latest comparison of this version, if there is one.
  const { data: list } = await api("GET", "comparisons");
  state.comparison = (list.comparisons || []).find(c => c.project === id && c.version === data.version) || null;
  render();
  if (state.comparison && ["queued", "running"].includes(state.comparison.status)) followComparison(state.comparison);
}

async function loadScenarios() {
  const { data } = await api("GET", `projects/${enc(state.project)}/scenarios?version=${enc(state.detail.version)}`);
  state.scenarios = data.scenarios || [];
  for (const id of [...state.selected]) if (!state.scenarios.some(s => s.id === id)) state.selected.delete(id);
}

// --- describing decisions --------------------------------------------------------------

const number = n => String(Math.round(n * 1e6) / 1e6);

function valueText(decision, value) {
  if (decision.kind === "choice") {
    const choice = decision.choices.find(c => c.id === value);
    return choice ? choice.label : String(value);
  }
  return decision.unit ? `${number(value)} ${decision.unit}` : number(value);
}

// --- rendering ---------------------------------------------------------------------------

function render() {
  const main = document.getElementById("main");
  const d = state.detail;
  if (!d) return;
  const version = d.versions.find(v => v.name === d.version);
  const versionPicker = el("select", {
    id: "version", style: "width: auto",
    onchange: e => openProject(state.project, e.target.value),
  }, ...d.versions.map((v, i) => el("option", { value: v.name, selected: v.name === d.version ? true : null },
    `${v.name}${i === 0 ? " (latest)" : ""} · ${v.message}`)));
  const head = el("div", { class: "head" },
    el("div", { class: "titles" }, el("h2", {}, d.name), el("p", {}, d.description || "")),
    el("label", { class: "hint", style: "margin: 0" }, "Version ", versionPicker));
  const notLatest = d.versions[0] && d.versions[0].name !== d.version
    ? el("div", { class: "status ok" }, `You're looking at ${d.version}. The latest version is ${d.versions[0].name}.`)
    : null;

  if (!d.decisions.length) {
    const content = el("div");
    main.replaceChildren(head, notLatest || el("div"),
      el("div", { class: "card", style: "margin-bottom: 14px" },
        el("p", { style: "margin: 0 0 4px" }, el("span", { class: "pill" }, d.version), " ",
          version ? `${version.message} · published ${new Date(version.date).toLocaleString()}` : ""),
        el("p", { class: "hint", style: "margin: 0" },
          "This version has no decisions to try yet, so there's nothing to compare. You can still run the model as it is.")),
      el("div", { class: "actions" }, el("button", { class: "primary", id: "run", onclick: runAsPublished }, "▶ Run the published model")),
      statusBox(), content);
    if (state.details) runResults(content, state.details.run, state.view, v => { state.view = v; render(); });
    return;
  }

  const details = el("div", { id: "details" });
  main.replaceChildren(head, notLatest || el("div"),
    el("div", { class: "scenario-grid" },
      currentSetupCard(),
      scenariosCard()),
    ...[state.finding ? findingForm() : null, statusBox(), selectionCard(), comparisonView(), details].filter(Boolean));
  if (state.details) {
    details.prepend(el("h3", { class: "section-title" }, `Details: ${state.details.name}`));
    const box = el("div");
    details.append(box);
    runResults(box, state.details.run, state.view, v => { state.view = v; render(); });
  }
  // A search's answer, said once: its title and what it found.
  if (state.selection && state.selection !== selectionSaid) {
    selectionSaid = state.selection;
    const said = [...document.querySelectorAll("#selection .card-title, #selection > p:not(.hint)")].slice(0, 2);
    announce(said.map(e => e.textContent).join(": "));
  }
}

/** The search answer last announced. */
let selectionSaid = null;

function currentSetupCard() {
  const d = state.detail;
  return el("div", { class: "card" },
    el("div", { class: "card-head" }, el("h3", { class: "card-title" }, "What you can change"),
      // It acts on all the decisions below, so it goes by the card's title.
      sweepable().length >= 1 && !state.finding
        ? el("button", { class: "link", id: "find-best", title: "Find the values of one or more decisions that give the best key result: every combination of up to two, or a search for more", onclick: startFinding }, "Find the best values…")
        : null),
    el("p", { class: "hint", style: "margin: 0 0 10px" }, "Set in ", el("b", {}, d.version), " on the Modeling page. Each scenario changes some of these; everything else stays as it is now."),
    el("dl", { class: "decisions" }, ...d.decisions.flatMap(dec => [
      el("dt", {}, dec.label, dec.description ? el("span", { class: "sub" }, dec.description) : null),
      el("dd", {}, el("span", { class: "now" }, "Now: "), valueText(dec, dec.current),
        dec.kind === "number" ? el("span", { class: "sub" }, `can be ${valueText(dec, dec.min)} to ${valueText(dec, dec.max)}`) : null,
        sweepValues(dec).length >= 2
          ? el("button", { class: "link", "data-sweep": dec.id, title: `Compare every ${dec.kind === "choice" ? "option" : "value"} of ${dec.label} with the current setup`, onclick: () => sweep(dec) },
              dec.kind === "choice" ? "Try every option" : "Try every value")
          : null),
    ])));
}

// --- the best values of several decisions (issues #99 and #159) ---------------------------------

/** Decisions with values to try. */
const sweepable = () => state.detail.decisions.filter(dec => sweepValues(dec).length >= 1);
/** Key results with a direction: the ones a best can be found for. */
const rankable = () => state.detail.results.filter(r => r.better !== "neither");
/** Most combinations, the current one included: the comparisons' limit of 12 scenarios plus now. */
const MOST_COMBINATIONS = 13;
/** Beyond two decisions, every combination is too many: a local search instead. */
const MOST_SEARCHED = 6;
/** Steps of the local search before it stops anyway. */
const MOST_STEPS = 10;

function startFinding() {
  const result = rankable()[0];
  if (!result) {
    state.message = { kind: "error", text: "None of this version's key results says whether higher or lower is better, so there's no best to find." };
    return render();
  }
  state.finding = { picked: sweepable().slice(0, 2).map(d => d.id), result: result.label, share: 2, limit: null, wide: false };
  state.selection = null;
  render();
}

/** One decision's values for the grid: the current one and others, at most `n`, evenly spread. */
function axisValues(dec, n) {
  const others = sweepValues(dec);
  if (others.length + 1 <= n) return [dec.current, ...others];
  const every = others.length / (n - 1);
  return [dec.current, ...Array.from({ length: n - 1 }, (_, i) => others[Math.min(others.length - 1, Math.floor(i * every + every / 2))])];
}

/** A combination's name: "Buffer: 12 · Lathe maintenance: weekly". */
const comboName = (decs, values) => decs.map(d => `${d.label}: ${valueText(d, values[d.id])}`).join(" · ");

/** Every combination of one or two decisions' values (at most 13, the current one included). */
function combinations(decs) {
  const counts = decs.map(d => sweepValues(d).length + 1);
  while (counts.reduce((a, n) => a * n, 1) > MOST_COMBINATIONS) {
    const i = counts.indexOf(Math.max(...counts));
    counts[i]--;
  }
  let grid = [{}];
  decs.forEach((d, i) => { grid = grid.flatMap(g => axisValues(d, counts[i]).map(v => ({ ...g, [d.id]: v }))); });
  return grid
    .filter(g => !decs.every(d => equal(g[d.id], d.current)))
    .map(g => ({ name: comboName(decs, g), decisions: g }));
}

/** A decision's values in order: a number's grid from low to high, or a choice's options. */
function ordered(dec) {
  const values = [dec.current, ...sweepValues(dec)];
  return dec.kind === "choice" ? values : [...new Set(values)].sort((a, b) => a - b);
}

/** One step away from `value`: the next value up and down for a number, every other option for a choice. */
function neighbours(dec, value) {
  const values = ordered(dec);
  if (dec.kind === "choice") return values.filter(v => !equal(v, value));
  const i = values.findIndex(v => equal(v, value));
  return [values[i - 1], values[i + 1]].filter(v => v !== undefined);
}

/** Up to `n` combinations spread over every decision's whole range, for a search to start
 *  from the best of (a Latin hypercube: each decision's values evenly spread, each in its own
 *  order). The order comes from a fixed seed, so the same decisions give the same spread. */
function spread(decs, n) {
  let seed = 1;
  const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
  const columns = decs.map(d => {
    const values = ordered(d);
    const picks = Array.from({ length: n }, (_, j) => values[Math.min(values.length - 1, Math.floor((j + 0.5) * values.length / n))]);
    for (let i = picks.length - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1));
      [picks[i], picks[j]] = [picks[j], picks[i]];
    }
    return picks;
  });
  const out = [];
  for (let j = 0; j < n; j++) {
    const values = Object.fromEntries(decs.map((d, i) => [d.id, columns[i][j]]));
    const name = comboName(decs, values);
    if (!decs.every(d => equal(values[d.id], d.current)) && !out.some(x => x.name === name)) out.push({ name, decisions: values });
  }
  return out;
}

/** What a target on a key result looks like, for its field. */
const targetExample = r => r?.unit === "s" ? "30 min" : r?.unit === "fraction" ? "85%" : "60";

/** The most scenarios one step of the search can need, besides where it is. */
const mostNeighbours = decs => decs.reduce((n, d) => n + (d.kind === "choice" ? ordered(d).length - 1 : Math.min(2, ordered(d).length - 1)), 0);

function findingForm() {
  const f = state.finding;
  const decs = sweepable();
  const picked = decs.filter(d => f.picked.includes(d.id));
  const toggle = (id, on) => { f.picked = on ? [...f.picked, id] : f.picked.filter(x => x !== id); render(); };
  let hint, ready = picked.length > 0 && f.share > 0 && !(f.limit && !f.limit.value);
  if (!picked.length) hint = "Pick one or more decisions.";
  else if (picked.length <= 2) {
    hint = `Tries ${combinations(picked).length + 1} combinations, the current one included, on the same random numbers. ` +
      "Those clearly worse are dropped after the first runs; the rest get more replications, in stages, until one is the best " +
      "with 95% confidence, or what's left is within the smallest difference that matters of each other.";
  } else if (picked.length > MOST_SEARCHED) {
    hint = `At most ${MOST_SEARCHED} decisions at once.`;
    ready = false;
  } else if (mostNeighbours(picked) > MOST_COMBINATIONS - 2) {
    hint = "Too many values one step away to try at once (at most 11): pick fewer decisions, or fewer with many options.";
    ready = false;
  } else {
    hint = `Every combination of ${picked.length} decisions is too many to try, so this searches: from the current values, it tries one step up and one step down ` +
      "of each decision (every other option of a choice), on the same random numbers, and the best, picked as above with 95% confidence, " +
      `is where the next step starts. It stops when none of the values one step away is better (at most ${MOST_STEPS} steps). ` +
      "That's the best nearby: a combination farther away could still be better." +
      (f.wide ? ` Looking wider first, it starts from the best of ${MOST_COMBINATIONS - 1} combinations spread over the whole ranges.` : "");
  }
  if (f.limit) {
    hint += ` Combinations that don't keep ${targetText(f.limit) || "the target"}, with 95% confidence, are left out; one not known yet stays, but can't push the others out.`;
  }
  return el("div", { class: "card", id: "finding", style: "margin-top: 14px" },
    el("h3", { class: "card-title" }, "Find the best values"),
    el("div", { class: "finding-decisions" },
      ...decs.map(d => el("label", { class: "check" },
        el("input", { type: "checkbox", id: `find-dec-${d.id}`, checked: f.picked.includes(d.id) || null, onchange: e => toggle(d.id, e.target.checked) }),
        d.label))),
    el("div", { class: "row finding-fields" },
      el("label", {}, "Best for",
        el("select", { id: "find-result", onchange: e => { f.result = e.target.value; render(); } },
          ...rankable().map(r => el("option", { value: r.label, selected: r.label === f.result || null }, `${r.label} (${r.better} is better)`)))),
      el("label", {}, "Differences under (%) don't matter",
        el("input", { id: "find-share", type: "number", min: "0.1", step: "0.5", value: f.share, onchange: e => { f.share = Number(e.target.value); render(); } }))),
    limitFields(f),
    picked.length > 2 && picked.length <= MOST_SEARCHED
      ? el("label", { class: "check" },
          el("input", { type: "checkbox", id: "find-wide", checked: f.wide || null, onchange: e => { f.wide = e.target.checked; render(); } }),
          "Look wider first: try combinations spread over the whole ranges, and search from the best of them")
      : null,
    el("p", { class: "hint", id: "finding-hint" }, hint),
    el("div", { class: "actions" },
      el("button", { onclick: () => { state.finding = null; render(); } }, "Cancel"),
      el("span", { style: "flex: 1" }),
      el("button", { class: "primary", id: "find-start", disabled: !ready || null, onclick: () => findBest(picked) }, "Find the best")));
}

/** An optional target on another key result: only combinations that keep it count. */
function limitFields(f) {
  const others = state.detail.results.filter(r => r.label !== f.result);
  if (!others.length) return null;
  const l = f.limit;
  const result = others.find(r => r.label === l?.result);
  return el("div", { class: "row finding-fields", id: "find-limit" },
    el("label", {}, "Only where",
      el("select", { id: "find-limit-result", onchange: e => { f.limit = e.target.value ? { result: e.target.value, op: l?.op || "at_most", value: "" } : null; render(); } },
        el("option", { value: "", selected: !l || null }, "no other result matters"),
        ...others.map(r => el("option", { value: r.label, selected: r.label === l?.result || null }, r.label)))),
    l ? el("label", {}, "is",
      el("select", { id: "find-limit-op", onchange: e => { l.op = e.target.value; render(); } },
        el("option", { value: "at_least", selected: l.op === "at_least" || null }, "at least"),
        el("option", { value: "at_most", selected: l.op === "at_most" || null }, "at most"))) : null,
    l ? el("label", {}, "Target",
      el("input", { id: "find-limit-value", value: l.value, placeholder: targetExample(result), onchange: e => { l.value = e.target.value.trim(); render(); } })) : null);
}

/** Picks the best of `scenarios` (and of the current setup, with `withCurrent`) on one key result: stages
 *  of an ordinary comparison, then a step of KN selection, until one is left. Null when something failed
 *  (the message is set). */
async function selectBest(scenarios, f, label, withCurrent = true) {
  const k0 = scenarios.length + (withCurrent ? 1 : 0);
  let alive = scenarios, currentAlive = withCurrent, first = null, difference = null, replications = null, stage = 1;
  // Those that don't meet the target (with one), in the order they were found out.
  const dropped = [];
  // Every candidate's mean at the first stage: the same replications, on the same random numbers.
  const means = {};
  for (;;) {
    const request = { project: state.project, version: state.detail.version, scenarios: alive.map(c => ({ name: c.name, decisions: c.decisions })) };
    if (replications) request.replications = replications;
    const { ok, data } = await api("POST", "comparisons", request);
    if (!ok) {
      state.message = { kind: "error", text: data.error || (data.errors || []).map(e => e.message).join("; ") || "The comparison couldn't start." };
      render();
      return null;
    }
    const left = alive.length + (currentAlive ? 1 : 0);
    const c = await followComparison(data, `${label}, stage ${stage}: ${left} of ${k0} in the running`);
    if (!c || c.status !== "done") return null;
    first ??= c.replications;
    if (stage === 1) {
      for (const sc of c.scenarios || []) {
        const r = (sc.results || []).find(x => x.label === f.result);
        if (r) { means[sc.name] = r.scenario.mean; means["Current setup"] = r.current.mean; }
      }
    }
    const step = await api("POST", "select", {
      comparison: c.id, result: f.result, first, alternatives: k0,
      candidates: [...(currentAlive ? ["Current setup"] : []), ...alive.map(x => x.name)],
      ...(difference === null ? { share: f.share / 100 } : { difference }),
      ...(f.limit ? { constraint: { result: f.limit.result, [f.limit.op]: f.limit.value } } : {}),
    });
    if (!step.ok) {
      state.message = { kind: "error", text: step.data.error || "The selection couldn't go on." };
      render();
      return null;
    }
    const s = step.data;
    dropped.push(...(s.dropped || []));
    difference = s.difference;
    const names = s.survivors.map(x => x.name);
    currentAlive = names.includes("Current setup");
    alive = alive.filter(x => names.includes(x.name));
    if (s.next === null) return { survivors: s.survivors, limited: s.limited, stages: stage, replications: s.replications, first, total: k0, difference, unit: s.unit, means, dropped, limit: f.limit };
    replications = s.next;
    stage++;
  }
}

async function findBest(decs) {
  const f = state.finding;
  state.finding = null;
  state.selection = null;
  if (decs.length <= 2) {
    const s = await selectBest(combinations(decs), f, `Finding the best for ${f.result}`);
    if (s) { state.selection = { ...s, result: f.result }; render(); }
    return;
  }
  // A local search: each step picks the best of where it is and the values one step away.
  let at = Object.fromEntries(decs.map(d => [d.id, d.current]));
  const path = [];
  // Looking wider first: the best of combinations spread over the ranges is where it starts.
  if (f.wide) {
    const spots = spread(decs, MOST_COMBINATIONS - 1);
    const s = await selectBest(spots, f, `Finding the best values for ${f.result}, looking wider first`);
    if (!s) return;
    const best = s.survivors[0]?.name;
    const from = at;
    if (best && best !== "Current setup") at = spots.find(x => x.name === best).decisions;
    path.push({ from, to: at, wide: true, tried: s.total, replications: s.replications });
  }
  for (let step = 1; ; step++) {
    const isCurrent = decs.every(d => equal(at[d.id], d.current));
    const here = isCurrent ? "Current setup" : comboName(decs, at);
    // One step away from here. The current setup runs in every comparison, so a step back to it
    // isn't a scenario of its own.
    const near = [];
    let backHome = false;
    for (const d of decs) {
      for (const v of neighbours(d, at[d.id])) {
        const x = { ...at, [d.id]: v };
        if (decs.every(e => equal(x[e.id], e.current))) backHome = true;
        else near.push({ name: comboName(decs, x), decisions: x });
      }
    }
    const scenarios = isCurrent ? near : [{ name: here, decisions: at }, ...near];
    const s = await selectBest(scenarios, f, `Finding the best values for ${f.result}, step ${step}`, isCurrent || backHome);
    if (!s) return;
    if (!s.survivors.length) {
      // With a target, nothing here or one step away keeps it.
      state.selection = { ...s, result: f.result, search: { decs: decs.map(d => d.id), at, path, stopped: false, none: true } };
      return render();
    }
    // It moves only for a gain that matters: KN can tell apart differences smaller than the one that
    // matters, and walking on those would only spend replications. Where it is doesn't count when it
    // misses the target: it moves to the best that keeps it, whatever the gain.
    const best = s.survivors[0].name;
    const hereMeets = !s.dropped.includes(here);
    const sign = state.detail.results.find(r => r.label === f.result)?.better === "lower" ? -1 : 1;
    const gain = (s.means[best] - s.means[here]) * sign;
    const tiny = hereMeets && best !== here && !s.survivors.some(x => x.name === here) && !(gain >= s.difference);
    const stays = hereMeets && (best === here || s.survivors.some(x => x.name === here) || tiny);
    const from = at;
    if (!stays) at = best === "Current setup" ? Object.fromEntries(decs.map(d => [d.id, d.current])) : scenarios.find(x => x.name === best).decisions;
    path.push({ from, to: at, tiny, tried: s.total, replications: s.replications });
    const done = stays || step >= MOST_STEPS;
    if (done) {
      state.selection = { ...s, result: f.result, search: { decs: decs.map(d => d.id), at, path, stopped: !stays } };
      return render();
    }
  }
}

function selectionCard() {
  const s = state.selection;
  if (!s) return null;
  const spec = state.detail.results.find(r => r.label === s.result);
  const amount = formatDifference(s.difference, s.unit);
  const name = n => n === "Current setup" ? "the current setup" : n;
  if (s.search) {
    const decs = s.search.decs.map(id => state.detail.decisions.find(d => d.id === id));
    const moved = decs.filter(d => !equal(s.search.at[d.id], d.current));
    const steps = s.search.path.length;
    return el("div", { class: "card selection", id: "selection", style: "margin-top: 14px" },
      el("h3", { class: "card-title" }, `Best values for ${s.result}`),
      s.search.none
        ? el("p", {}, `Nothing ${moved.length ? "here" : "from the current values"} or one step away keeps ${targetText(s.limit)}, with 95% confidence.`)
        : null,
      s.search.none ? null : moved.length
        ? el("p", {}, "Change ", ...moved.flatMap((d, i) => [i ? (i === moved.length - 1 ? " and " : ", ") : "", el("b", {}, `${d.label} to ${valueText(d, s.search.at[d.id])}`)]),
            decs.length > moved.length ? `, and keep ${decs.filter(d => !moved.includes(d)).map(d => d.label).join(", ")} as now` : "", ` (${spec?.better || "best"} is better).`)
        : el("p", {}, "The current values are already the best nearby: no value one step away is better."),
      s.search.none ? null : el("p", {}, s.search.stopped
        ? `The search stopped after ${steps} steps without settling: a better combination may lie farther on.`
        : `None of the values one step away from it is better by ${amount} or more, with 95% confidence. It's the best nearby, which a combination farther away could still beat.`),
      s.search.none ? null : meetsText(s),
      el("ol", { class: "search-path" }, ...s.search.path.map(p => {
        const changed = decs.filter(d => !equal(p.from[d.id], p.to[d.id]));
        return el("li", {}, p.wide ? (changed.length ? `Looked wider: starts from ${changed.map(d => `${d.label} ${valueText(d, p.to[d.id])}`).join(", ")}` : "Looked wider: the current values are the best start")
          : changed.length
          ? changed.map(d => `${d.label}: ${valueText(d, p.from[d.id])} → ${valueText(d, p.to[d.id])}`).join("; ")
          : p.tiny ? `Stays: the best one step away gains less than ${amount}` : "Stays: none one step away is better",
          el("span", { class: "hint" }, ` · ${p.tried} tried, ${p.replications} replications at the end`));
      })),
      el("p", { class: "hint" }, "The comparison below is the last step's last stage."));
  }
  const [best] = s.survivors;
  if (!best) {
    return el("div", { class: "card selection", id: "selection", style: "margin-top: 14px" },
      el("h3", { class: "card-title" }, `Best for ${s.result}`),
      el("p", {}, `None of the ${s.total} combinations keeps ${targetText(s.limit)}, with 95% confidence.`),
      el("p", { class: "hint" }, "Try a target that's easier to keep, or decisions that move it."));
  }
  return el("div", { class: "card selection", id: "selection", style: "margin-top: 14px" },
    el("h3", { class: "card-title" }, `Best for ${s.result}`),
    s.limited
      ? el("p", {}, `After ${s.replications} replications, ${s.survivors.length} combinations are still within ${amount} of each other: `,
          ...s.survivors.flatMap((x, i) => [i ? ", " : "", el("b", {}, name(x.name))]), ". Any of them will do, as far as the model can tell.")
      : el("p", {}, el("b", {}, name(best.name)), ` is the best (${spec?.better || "best"} is better), with 95% confidence: if another were better by ${amount} or more, this would have found it.`),
    meetsText(s),
    el("p", { class: "hint" }, `${s.total} combinations, in ${s.stages} stage${s.stages === 1 ? "" : "s"}: each started with ${s.first} replications, and those still in the running at the end had ${s.replications}. ` +
      "The comparison below is the last stage."));
}

/** "Lead time at most 30 min". */
const targetText = l => l ? `${l.result} ${l.op === "at_least" ? "at least" : "at most"} ${l.value}` : "";

/** Whether the best keeps the target, when there is one, and how many didn't. */
function meetsText(s) {
  if (!s.limit) return null;
  const best = s.survivors[0];
  const missed = s.dropped.length;
  return el("p", { id: "selection-limit" },
    best.meets === true
      ? `It keeps ${targetText(s.limit)}, with 95% confidence for every combination checked.`
      : `It may not keep ${targetText(s.limit)}: after ${s.replications} replications its interval still reaches past the target.`,
    missed ? ` ${missed} ${missed === 1 ? "combination doesn't" : "combinations don't"} keep it, and ${missed === 1 ? "was" : "were"} left out.` : "");
}

/** A difference in a result's unit, for people. */
function formatDifference(v, unit) {
  if (unit === "fraction") return `${(v * 100).toFixed(2).replace(/\.?0+$/, "")} points`;
  if (unit === "s") return v >= 60 ? `${(v / 60).toPrecision(3)} min` : `${v.toPrecision(3)} s`;
  return `${v.toPrecision(3)} ${unit}`;
}

/** The values a sweep tries, besides the current one: every option of a
 *  choice; for a number, every step from min to max (whole numbers when the
 *  limits are), or five evenly spaced values. At most 12. */
function sweepValues(dec) {
  let values;
  if (dec.kind === "choice") values = dec.choices.map(c => c.id);
  else {
    const step = dec.step || (Number.isInteger(dec.min) && Number.isInteger(dec.max) ? 1 : (dec.max - dec.min) / 4);
    values = [];
    for (let v = dec.min; v <= dec.max + step / 1e6; v += step) values.push(+v.toPrecision(12));
  }
  values = values.filter(v => !equal(v, dec.current));
  if (values.length > 12) {
    const every = (values.length - 1) / 11;
    values = Array.from({ length: 12 }, (_, i) => values[Math.round(i * every)]);
  }
  return values;
}

/** Compares every value of one decision with the current setup, on the same random numbers. */
async function sweep(dec) {
  const scenarios = sweepValues(dec).map(v => ({ name: `${dec.label}: ${valueText(dec, v)}`, decisions: { [dec.id]: v } }));
  const { ok, data } = await api("POST", "comparisons", { project: state.project, version: state.detail.version, scenarios });
  if (!ok) {
    state.message = { kind: "error", text: data.error || (data.errors || []).map(e => e.message).join("; ") || "The comparison couldn't start." };
    return render();
  }
  state.details = null;
  followComparison(data);
}

function scenariosCard() {
  const rows = state.scenarios.map(s => el("div", { class: "scenario" + (state.selected.has(s.id) ? " selected" : "") },
    el("label", {},
      el("input", {
        type: "checkbox", checked: state.selected.has(s.id) ? true : null, "data-scenario": s.id,
        onchange: e => { e.target.checked ? state.selected.add(s.id) : state.selected.delete(s.id); render(); },
      }),
      el("span", {}, el("b", {}, s.name), s.summary === s.name ? null : el("span", { class: "sub" }, s.summary || "Same as now"))),
    el("button", { class: "link", title: "Change this scenario", onclick: () => startEditing(s) }, "Edit"),
    el("button", { class: "link danger", title: "Delete this scenario", onclick: () => deleteScenario(s) }, "Delete")));
  const compare = el("button", {
    class: "primary", id: "compare", disabled: state.selected.size ? null : true,
    onclick: startComparison,
  }, state.selected.size ? `Compare ${state.selected.size} with the current setup` : "Compare with the current setup");
  return el("div", { class: "card" },
    el("h3", { class: "card-title" }, "Scenarios"),
    rows.length ? el("div", { class: "scenarios" }, ...rows)
      : el("p", { class: "hint", style: "margin: 0 0 10px" }, "No scenarios yet. Create one to see what a change would do."),
    state.editing ? scenarioForm() : null,
    el("div", { class: "actions", style: "margin-top: 12px" },
      state.editing ? null : el("button", { id: "new-scenario", onclick: () => startEditing(null) }, "+ New scenario"),
      el("span", { style: "flex: 1" }),
      compare));
}

function startEditing(scenario) {
  const d = state.detail;
  const decisions = {};
  for (const dec of d.decisions) decisions[dec.id] = scenario && dec.id in scenario.decisions ? scenario.decisions[dec.id] : dec.current;
  state.editing = { id: scenario ? scenario.id : null, name: scenario ? scenario.name : "", decisions, error: null };
  render();
  const first = document.querySelector("#scenario-form [data-decision]");
  if (first) first.focus();
}

/** "Inspectors: 2 · Mill: A 10% faster mill": what the picks change. */
function suggestedName(decisions) {
  return state.detail.decisions
    .filter(dec => !equal(decisions[dec.id], dec.current))
    .map(dec => `${dec.label}: ${valueText(dec, decisions[dec.id])}`)
    .join(" · ");
}

function scenarioForm() {
  const e = state.editing;
  const controls = state.detail.decisions.map(dec => {
    let control;
    const changed = !equal(e.decisions[dec.id], dec.current);
    if (dec.kind === "choice") {
      control = el("select", {
        "data-decision": dec.id,
        onchange: ev => { e.decisions[dec.id] = ev.target.value; render(); },
      }, ...dec.choices.map(c => el("option", { value: c.id, selected: c.id === e.decisions[dec.id] ? true : null },
        c.id === dec.current ? `${c.label} (now)` : c.label)));
    } else {
      control = el("div", { class: "number" },
        el("input", {
          type: "number", "data-decision": dec.id, min: dec.min, max: dec.max, step: dec.step || "any",
          value: e.decisions[dec.id],
          onchange: ev => { e.decisions[dec.id] = Number(ev.target.value); render(); },
        }),
        dec.unit ? el("span", {}, dec.unit) : null,
        el("span", { class: "sub" }, `now ${valueText(dec, dec.current)} · ${number(dec.min)} to ${number(dec.max)}`));
    }
    return el("div", { class: "field" + (changed ? " changed" : "") }, el("label", {}, dec.label), control);
  });
  const suggestion = suggestedName(e.decisions);
  return el("div", { class: "scenario-form", id: "scenario-form" },
    el("div", { class: "group-title" }, e.id ? "Change scenario" : "New scenario"),
    ...controls,
    el("div", { class: "field" },
      el("label", {}, "Name"),
      el("input", {
        id: "scenario-name", value: e.name, placeholder: suggestion || "Same as now",
        oninput: ev => { e.name = ev.target.value; },
      })),
    e.error ? el("div", { class: "status" }, e.error) : null,
    el("div", { class: "actions" },
      el("button", { class: "primary", id: "save-scenario", onclick: saveScenario }, e.id ? "Save changes" : "Create scenario"),
      el("button", { onclick: () => { state.editing = null; render(); } }, "Cancel")));
}

async function saveScenario() {
  const e = state.editing;
  // Send only what differs from now: the scenario then reads as its changes.
  const decisions = {};
  for (const dec of state.detail.decisions) if (!equal(e.decisions[dec.id], dec.current)) decisions[dec.id] = e.decisions[dec.id];
  const body = { name: e.name.trim() || suggestedName(e.decisions) || undefined, decisions };
  const url = `projects/${enc(state.project)}/scenarios`;
  const { ok, data } = e.id
    ? await api("PUT", `${url}/${enc(e.id)}`, body)
    : await api("POST", url, { ...body, version: state.detail.version });
  if (!ok) {
    e.error = (data.errors && data.errors.length) ? data.errors.map(x => x.message).join("; ") : data.error;
    return render();
  }
  state.editing = null;
  state.selected.add(data.id);
  await loadScenarios();
  render();
}

async function deleteScenario(s) {
  if (!confirm(`Delete the scenario “${s.name}”?`)) return;
  await api("DELETE", `projects/${enc(state.project)}/scenarios/${enc(s.id)}`);
  state.selected.delete(s.id);
  await loadScenarios();
  render();
}

function statusBox() {
  const m = state.message;
  announceMessage(m);
  if (!m) return el("div");
  return el("div", { class: m.kind === "ok" ? "status ok" : "status" }, m.text,
    m.progress !== undefined ? el("div", { class: "progress" }, el("div", { style: `width: ${m.progress * 100}%` })) : null);
}

// --- comparing ----------------------------------------------------------------------------

async function startComparison() {
  const scenarios = state.scenarios.filter(s => state.selected.has(s.id)).map(s => s.id);
  const { ok, data } = await api("POST", "comparisons", { project: state.project, version: state.detail.version, scenarios });
  if (!ok) {
    state.message = { kind: "error", text: data.error || (data.errors || []).map(e => e.message).join("; ") || "The comparison couldn't start." };
    return render();
  }
  state.details = null;
  followComparison(data);
}

async function followComparison(comparison, what = null) {
  let c = comparison;
  while (c.status === "queued" || c.status === "running") {
    state.comparison = null;
    state.message = {
      kind: "ok",
      text: c.status === "queued" ? "Waiting for other runs to finish…" : `${what ? `${what}. ` : ""}Simulating the current setup and ${c.scenarios.length} scenario${c.scenarios.length > 1 ? "s" : ""}: ${c.progress.done} of ${c.progress.total} replications`,
      progress: c.progress.done / Math.max(1, c.progress.total),
    };
    render();
    await new Promise(r => setTimeout(r, 500));
    const { ok, data } = await api("GET", `comparisons/${c.id}`);
    if (!ok) break;
    c = data;
    if (state.project !== c.project) return null;   // they moved on
  }
  state.message = c.status === "failed" ? { kind: "error", text: `The comparison failed: ${c.error}` } : null;
  state.comparison = c.status === "done" ? c : null;
  render();
  // A comparison of its own (not a search's stage) says what it found.
  if (c.status === "done" && !what) {
    const found = [...document.querySelectorAll("#comparison .headline li, #comparison .rank-sentence")].slice(0, 3);
    announce(["Comparison done.", ...found.map(e => e.textContent)].join(" "));
  }
  const view = document.getElementById("selection") || document.getElementById("comparison");
  if (view) view.scrollIntoView({ behavior: "smooth", block: "start" });
  return c;
}

function verdictBadge(r) {
  if (r.small) return el("span", { class: "verdict same" }, "≈ too small to matter");
  if (r.judgment) return el("span", { class: `verdict ${r.judgment}` }, r.verdict === "higher" ? "▲ " : "▼ ", r.judgment);
  if (r.verdict === "no_clear_change" || r.verdict === "identical") return el("span", { class: "verdict same" }, "= no clear change");
  if (r.verdict === "higher" || r.verdict === "lower") return el("span", { class: "verdict neutral" }, r.verdict === "higher" ? "▲ higher" : "▼ lower");
  return el("span", { class: "verdict same" }, "can't tell");
}

/** For each result with a "better" direction, the scenario that does best
 *  (only if it's clearly better than now). */
function bestByResult(c) {
  // With a ranking (two scenarios or more), the best is the one it found
  // clearly better than every other alternative, if any.
  if ((c.ranking || []).length) {
    return c.results.map(spec => {
      const r = c.ranking.find(x => x.object === spec.object && x.measure === spec.measure);
      if (!r || !r.clear) return null;
      const k = c.scenarios.findIndex(s => s.name === r.best);
      return k >= 0 ? k : null;
    });
  }
  return c.results.map((spec, i) => {
    if (spec.better === "neither") return null;
    let best = null;
    c.scenarios.forEach((s, k) => {
      const r = s.results[i];
      if (!r || r.judgment !== "better") return;
      const score = spec.better === "higher" ? r.scenario.mean : -r.scenario.mean;
      if (!best || score > best.score) best = { k, score };
    });
    return best ? best.k : null;
  });
}

function comparisonView() {
  const c = state.comparison;
  if (!c) return el("div");
  const best = bestByResult(c);
  // The headline: for each result with a direction, the best scenario.
  // With a ranking, "Which does best" replaces the per-result headline.
  const headline = (c.ranking || []).length ? null : el("ul", { class: "headline" }, ...c.results.flatMap((spec, i) => {
    if (spec.better === "neither") return [];
    const k = best[i];
    if (k === null) return [el("li", {}, el("b", {}, spec.label), ": none of these scenarios clearly improves it.")];
    const r = c.scenarios[k].results[i];
    return [el("li", {}, el("b", {}, spec.label), ": ", el("b", {}, c.scenarios[k].name), ` does best, ${r.text.change} (${r.text.range}).`)];
  }));
  const header = el("tr", {}, el("th", {}, "Result"), el("th", {}, "Now"),
    ...c.scenarios.map(s => el("th", {}, s.name, s.summary === s.name ? null : el("span", { class: "sub" }, s.summary || "Same as now"))));
  const rows = c.results.map((spec, i) => el("tr", {},
    el("th", { scope: "row" }, spec.label,
      el("span", { class: "sub" }, spec.better === "higher" ? "higher is better" : spec.better === "lower" ? "lower is better" : "")),
    el("td", { class: "now" }, c.scenarios[0] && c.scenarios[0].results[i] ? c.scenarios[0].results[i].text.current : ""),
    ...c.scenarios.map((s, k) => {
      const r = s.results[i];
      if (!r) return el("td", {}, "–");
      return el("td", { class: best[i] === k ? "best" : null, title: r.sentence },
        el("span", { class: "value" }, r.text.scenario),
        el("span", { class: "change" }, r.text.change),
        r.text.range ? el("span", { class: "range" }, r.text.range) : null,
        verdictBadge(r),
        r.text.more ? el("span", { class: "range" }, r.text.more) : null,
        best[i] === k ? el("span", { class: "best-tag" }, "best") : null);
    })));
  const words = c.scenarios.map(s => el("div", { class: "words" },
    el("h4", {}, s.name),
    el("ul", {}, ...s.results.map(r => el("li", { class: "sentence" }, r.sentence)))));
  const detailButtons = [
    el("button", { onclick: () => openDetails(c.current.run, "Current setup") }, "Current setup"),
    ...c.scenarios.map(s => el("button", { onclick: () => openDetails(s.run, s.name) }, s.name)),
  ];
  // With two scenarios or more, the server ranks them all, the current setup included.
  const ranking = (c.ranking || []).length
    ? el("div", { class: "ranking" },
        el("h4", {}, "Which does best"),
        el("ul", {}, ...c.ranking.map(r => el("li", { class: "rank-sentence" }, r.sentence))),
        el("p", { class: "hint" }, "Each result's best is compared with every other alternative at once, with intervals wide enough to be 95% sure of all those comparisons together."))
    : null;
  return el("section", { class: "comparison", id: "comparison" },
    el("div", { class: "section-head" },
      el("h3", { class: "section-title" }, "Compared with the current setup"),
      el("a", { class: "button", id: "comparison-excel", href: `${API}/comparisons/${encodeURIComponent(c.id)}/results.xlsx`, download: "",
        title: "Each scenario's key results against the current setup, and every measure of each, as an Excel workbook" }, "Download as Excel")),
    headline,
    ranking,
    el("div", { class: "table-wrap" }, el("table", { class: "compare-table" }, el("thead", {}, header), el("tbody", {}, ...rows))),
    el("h3", { class: "section-title" }, "In words"),
    el("div", { class: "words-grid" }, ...words),
    el("p", { class: "hint" },
      `Each scenario was simulated ${c.replications} times with the same random events as the current setup (the same arrivals, breakdowns and process times), so the differences come from the decisions, not from luck. `,
      "Ranges show where the true change lies, with 95% confidence. When you compare many scenarios, now and then a very small change may look clear by chance."),
    el("div", { class: "actions" }, el("span", { class: "hint", style: "margin: 0" }, "Reports and animations:"), ...detailButtons));
}

async function openDetails(runId, name) {
  const { ok, data } = await api("GET", `runs/${runId}`);
  if (!ok) return;
  stopAnimation();
  state.details = { run: data, name };
  state.view = "report";
  render();
  document.getElementById("details").scrollIntoView({ behavior: "smooth", block: "start" });
}

async function runAsPublished() {
  const { ok, data } = await api("POST", "runs", { project: state.project, version: state.detail.version, label: `${state.detail.name} ${state.detail.version}` });
  if (!ok) {
    state.message = { kind: "error", text: data.error || "The run couldn't start." };
    return render();
  }
  const run = await waitForRun(data, r => {
    state.message = { kind: "ok", text: progressText(r), progress: r.progress.done / Math.max(1, r.progress.total) };
    render();
  });
  state.message = run.status === "failed" ? { kind: "error", text: `The run failed: ${run.error}` } : null;
  if (run.status === "done") announce("Run done: its report is below.");
  state.details = { run, name: "As published" };
  state.view = "report";
  render();
}

const opened = pageProject();
if (opened) openProject(opened);
