"use strict";
// Part attributes, variables, and the formulas that read them.

const attributesOf = tree => Object.keys(tree.attributes || {});

function attributesPanel(tree) {
  const names = attributesOf(tree);
  return el("div", { class: "group", id: "attributes" },
    el("div", { class: "group-title" }, say("Part attributes")),
    ...names.map(a => el("div", { class: "resource" },
      el("div", { class: "row", style: "align-items: center" },
        el("input", { value: a, "aria-label": `attribute ${a}`, "data-attribute": a, onchange: e => renameAttribute(a, e.target.value.trim()) }),
        el("button", { style: "flex: 0", onclick: () => deleteAttribute(a), title: `Remove ${a}` }, "Remove")),
      field("Starts at (a number, or a time like 0 s)", `attributes.${a}.default`))),
    names.length < 8 ? el("button", { id: "add-attribute", onclick: () => setChange(`attributes.${freeAttributeName(names)}`, { default: 0 }) }, "+ Attribute") : null);
}

function freeAttributeName(names) {
  for (let i = names.length + 1; ; i++) if (!names.includes(`attribute_${i}`)) return `attribute_${i}`;
}

/** Renames an attribute everywhere: its `sets` and the formulas that read it. */
function renameAttribute(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(newName) || FORMULA_WORDS.includes(newName) || attributesOf(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: attribute names use letters, digits and _, must be unique, and can't be a word formulas use (like now, min or uniform).` };
    return renderEditor();
  }
  const word = new RegExp(`\\b${oldName}\\b`, "g");
  batch(() => {
    setChange("attributes", Object.fromEntries(Object.entries(tree.attributes).map(([k, v]) => [k === oldName ? newName : k, v])));
    rewriteFormulas(tree, text => text.replace(word, newName), k => k === oldName ? newName : k);
    // Queue orders and input rules that compare it.
    for (const [q, queue] of Object.entries(tree.queues || {})) {
      for (const kind of ["lowest", "highest"]) {
        if (queue.order?.[kind] === oldName) setChange(`queues.${q}.order`, { [kind]: newName });
      }
    }
    for (const [s, server] of Object.entries(tree.servers || {})) {
      if (server.input?.by === oldName) setChange(`servers.${s}.input`, { ...server.input, by: newName });
    }
    // Replayed arrival files that set it from a column.
    for (const [s, source] of Object.entries(tree.sources || {})) {
      const columns = source.arrival_times?.attributes;
      if (columns && oldName in columns) {
        setChange(`sources.${s}.arrival_times.attributes`, Object.fromEntries(Object.entries(columns).map(([k, v]) => [k === oldName ? newName : k, v])));
      }
    }
    renameInDraft(`attributes.${oldName}`, `attributes.${newName}`, oldName, newName);
  });
}

/** Removes an attribute and stops setting it; formulas still reading it show an error. */
function deleteAttribute(name) {
  const tree = currentTree();
  batch(() => {
    for (const section of ["sources", "servers"]) {
      for (const [node, value] of Object.entries(tree[section] || {})) {
        if (!value.sets || !(name in value.sets)) continue;
        const sets = { ...value.sets }; delete sets[name];
        setChange(`${section}.${node}.sets`, Object.keys(sets).length ? sets : null);
      }
    }
    setChange(attributesOf(tree).length > 1 ? `attributes.${name}` : "attributes", null);
  });
}

/** The attributes an object sets, as a section of its own. */
function attributesSection(kind, node, sets, signals = null) {
  const names = Object.keys(node.sets || {});
  const sent = namesList(node.signals);
  const tree = currentTree();
  const title = variablesOf(tree).length || signalsAwaited(tree).length || sent.length ? "Sets and signals" : "Attributes";
  return section(kind, "attributes", title, { used: names.length > 0 || sent.length > 0, summary: joined(names.join(", "), sent.length && `signals ${sent.join(", ")}`) }, sets, signals);
}

/** The attributes a source or server sets, each with a formula. */
function setsField(tree, p, when, variablesOnly = false) {
  const names = [...(variablesOnly ? [] : attributesOf(tree)), ...variablesOf(tree)];
  if (!names.length) return null;
  const path = `${p}.sets`;
  const sets = getAt(tree, path) || {};
  const update = next => setChange(path, Object.keys(next).length ? next : null);
  const unset = names.filter(a => !(a in sets));
  return el("div", { class: `group field${isChanged(path) ? " changed" : ""}`, id: "sets" },
    el("div", { class: "group-title" }, `Sets ${when}`,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    ...Object.entries(sets).map(([a, formula]) => {
      const error = errorFor(`${path}.${a}`);
      return el("div", { class: error ? "error" : null, style: "margin-bottom: 10px" },
        el("div", { class: "row", style: "align-items: center; margin-bottom: 4px" },
          el("select", {
            "aria-label": "attribute", "data-set-attribute": a,
            onchange: e => update(Object.fromEntries(Object.entries(sets).map(([k, v]) => [k === a ? e.target.value : k, v]))),
          }, [a, ...unset].map(n => el("option", { value: n, selected: n === a ? true : null }, n))),
          el("button", { style: "flex: 0", onclick: () => { const next = { ...sets }; delete next[a]; update(next); }, title: `Stop setting ${a}` }, "Remove")),
        formulaInput(path, "part", { value: formula, "data-set": a, "aria-label": `formula for ${a}`, at: `${path}.${a}`, write: text => ({ ...sets, [a]: text || a }) }),
        error ? el("div", { class: "message" }, error.message) : null);
    }),
    unset.length ? el("button", { id: "add-set", onclick: () => update({ ...sets, [unset[0]]: unset[0] }) },
      variablesOnly ? "+ Set a variable" : variablesOf(tree).length ? "+ Set an attribute or variable" : "+ Set an attribute") : null,
    el("p", { class: "hint", style: "margin: 6px 0 0" }, variablesOf(tree).length
      ? "Formulas use attributes, variables, now, times like 4 h, + - * / and draws like uniform(1, 10). Examples: now + 4 h, inside + 1."
      : "Formulas use attributes, now, times like 4 h, + - * / and draws like uniform(1, 10). Examples: now + 4 h, rework + 1."));
}

const variablesOf = tree => Object.keys(tree.variables || {});

/** Numbers the whole model shares (`variables:`): counters and flags. */

function variablesPanel(tree) {
  const names = variablesOf(tree);
  return el("div", { class: "group", id: "variables" },
    el("div", { class: "group-title" }, "Variables"),
    ...names.map(v => el("div", { class: "resource" },
      el("div", { class: "row", style: "align-items: center" },
        el("input", { value: v, "aria-label": `variable ${v}`, "data-variable": v, onchange: e => renameVariable(v, e.target.value.trim()) }),
        el("button", { style: "flex: 0", onclick: () => deleteVariable(v), title: `Remove ${v}` }, "Remove")),
      field("Starts at", `variables.${v}`, "number"))),
    el("button", { id: "add-variable", onclick: () => setChange(`variables.${freeVariableName(tree)}`, 0) }, "+ Variable"));
}

function freeVariableName(tree) {
  const taken = [...variablesOf(tree), ...attributesOf(tree)];
  for (let i = 1; ; i++) if (!taken.includes(`counter_${i}`)) return `counter_${i}`;
}

/** Renames a variable everywhere: the `sets` that change it and the formulas that read it. */
function renameVariable(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(newName) || FORMULA_WORDS.includes(newName) || variablesOf(tree).includes(newName) || attributesOf(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: variable names use letters, digits and _, must be unique among variables and attributes, and can't be a word formulas use (like now, min or uniform).` };
    return renderEditor();
  }
  const word = new RegExp(`\\b${oldName}\\b`, "g");
  batch(() => {
    setChange("variables", Object.fromEntries(Object.entries(tree.variables).map(([k, v]) => [k === oldName ? newName : k, v])));
    rewriteFormulas(tree, text => text.replace(word, newName), k => k === oldName ? newName : k);
    renameInDistributions(tree, oldName, newName);
    renameInNumbers(tree, word, newName);
    renameInDraft(`variables.${oldName}`, `variables.${newName}`, oldName, newName);
  });
}

/** Removes a variable and stops setting it; formulas still reading it show an error. */
function deleteVariable(name) {
  const tree = currentTree();
  batch(() => {
    for (const section of ["sources", "servers", "sinks"]) {
      for (const [node, value] of Object.entries(tree[section] || {})) {
        if (!value?.sets || !(name in value.sets)) continue;
        const sets = { ...value.sets }; delete sets[name];
        setChange(`${section}.${node}.sets`, Object.keys(sets).length ? sets : null);
      }
    }
    setChange(variablesOf(tree).length > 1 ? `variables.${name}` : "variables", null);
  });
}

/** A variable read where a number goes in a distribution (#314), like
 *  `exponential(gap min)`, follows its rename: at the start of the text or
 *  of an argument, never a distribution's or a parameter's name. */
function renameInDistributions(tree, oldName, newName) {
  const at = new RegExp(`(^\\s*|[(,:]\\s*)${oldName}\\b(?!\\s*[(:])`, "g");
  const sections = ["distributions", "sources", "servers", "conveyors", "queues", "transports", "resources", "vehicles"];
  const TIME_KEYS = ["interarrival", "process_time", "patience", "setup", "uptime", "downtime", "load_time", "unload_time", "lead_time", "travel_time", "max_wait", "waits", "target_wait", "review_every"];
  const walk = (value, path) => {
    if (typeof value === "string") {
      // Lists and distributions fitted to a file name files and columns: only
      // a fixed time before one reads variables.
      const list = value.match(/^([^(]*)\+\s*((empirical|discrete)\s*\(|\w+\s*\(\s*fit:)/);
      if (list) {
        const next = value.slice(0, list[1].length).replace(at, `$1${newName}`) + value.slice(list[1].length);
        if (next !== value) setChange(path, next);
        return;
      }
      if (/^\s*((empirical|discrete)\s*\(|\w+\s*\(\s*fit:)/.test(value)) return;
      // Only times: a distribution call, or a value under a time's key.
      const key = path.split(".").pop();
      if (!value.includes("(") && !path.startsWith("distributions.") && !TIME_KEYS.includes(key) && !path.split(".").some(k => TIME_KEYS.includes(k))) return;
      const next = value.replace(at, `$1${newName}`);
      if (next !== value) setChange(path, next);
    } else if (value && typeof value === "object" && !Array.isArray(value)) {
      // Formulas are renamed by rewriteFormulas.
      for (const [k, v] of Object.entries(value)) if (!["sets", "hold", "output", "when"].includes(k)) walk(v, `${path}.${k}`);
    }
  };
  for (const section of sections) {
    for (const [name, node] of Object.entries(tree[section] || {})) walk(node, `${section}.${name}`);
  }
}

/** A variable read by a number of the model (#314), like a capacity of
 *  `lanes * 2`, follows its rename. */
function renameInNumbers(tree, word, newName) {
  // Numbers by their key, wherever it is, and the maps whose values are numbers.
  const KEYS = ["capacity", "batch", "min_batch", "group", "reorder_point", "order_up_to", "up_to", "count", "carries", "units", "energy_price",
    "per_hour", "busy_per_hour", "overtime_per_hour", "per_part", "per_order", "per_part_hour"];
  const MAPS = ["capacity", "needs", "takes", "creates", "weights", "arrivals_per_hour", "splits_into"];
  const walk = (value, path) => {
    const keys = path.split(".");
    const key = keys.at(-1);
    if (typeof value === "string") {
      const number = KEYS.includes(key) || MAPS.includes(keys.at(-2)) || (keys[0] === "sources" && key === "order")
        || (keys[0] === "tables" && keys[2] === "rows");
      if (!number || /^\s*discrete\b/.test(value)) return;
      const next = value.replace(word, newName);
      if (next !== value) setChange(path, next);
    } else if (value && typeof value === "object") {
      if (key === "arrivals_per_hour" && value.file) return;
      for (const [k, v] of Object.entries(value)) if (!["sets", "hold", "routes", "attributes"].includes(k)) walk(v, path ? `${path}.${k}` : k);
    }
  };
  for (const section of ["entities", "tables", "sources", "servers", "conveyors", "queues", "transports", "vehicles", "resources", "energy_price"]) {
    if (tree[section] !== undefined) walk(tree[section], section);
  }
}

/** Applies `rewrite` to every formula in sources' and servers' `sets`, and in measures' `when` and `record`. */
function rewriteFormulas(tree, rewrite, renameKey = k => k) {
  for (const [m, measure] of Object.entries(tree.measures || {})) {
    for (const key of ["when", "record", "track"]) {
      if (typeof measure[key] !== "string") continue;
      const next = rewrite(measure[key]);
      if (next !== measure[key]) setChange(`measures.${m}.${key}`, next);
    }
  }
  for (const [q, queue] of Object.entries(tree.queues || {})) {
    if (typeof queue.hold?.until !== "string") continue;
    const next = rewrite(queue.hold.until);
    if (next !== queue.hold.until) setChange(`queues.${q}.hold`, { ...queue.hold, until: next });
  }
  for (const section of ["sources", "servers", "sinks"]) {
    for (const [name, node] of Object.entries(tree[section] || {})) {
      if (!node?.sets) continue;
      const next = Object.fromEntries(Object.entries(node.sets).map(([k, v]) => [renameKey(k), typeof v === "string" ? rewrite(v) : v]));
      if (!equal(next, node.sets)) setChange(`${section}.${name}.sets`, next);
    }
  }
  // Routes' conditions.
  for (const section of ["sources", "servers"]) {
    for (const [name, node] of Object.entries(tree[section] || {})) {
      const routes = node?.output?.routes;
      if (!Array.isArray(routes)) continue;
      const next = routes.map(r => typeof r?.when === "string" ? { ...r, when: rewrite(r.when) } : r);
      if (!equal(next, routes)) setChange(`${section}.${name}.output`, { ...node.output, routes: next });
    }
  }
}
