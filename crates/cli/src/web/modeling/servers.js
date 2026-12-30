"use strict";
// A server's properties: how it processes, its capacity, changeovers and failures.

/** What a server does with its parts: one at a time, in batches, or assembling kits. */
function kindField(tree, p) {
  const node = getAt(tree, p);
  const types = typesOf(tree);
  const kind = node.assembles ? "assembly" : node.batch ? "batch" : "single";
  const choose = e => {
    const k = e.target.value;
    const time = typeof node.process_time === "object" ? Object.values(node.process_time)[0] : node.process_time;
    batch(() => {
      setChange(`${p}.batch`, k === "batch" ? 4 : null);
      if (k !== "batch" && node.max_wait) setChange(`${p}.max_wait`, null);
      if (k !== "batch" && node.min_batch) setChange(`${p}.min_batch`, null);
      setChange(`${p}.assembles`, k === "assembly" ? Object.fromEntries(types.slice(0, 2).map(t => [t, 1])) : null);
      setChange(`${p}.makes`, k === "assembly" ? (types[types.length - 1] || null) : null);
      if (k !== "single") setChange(`${p}.process_time`, time);
      if (k === "batch" && node.capacity) setChange(`${p}.capacity`, null);
    });
  };
  const select = el("select", { id: "f-kind", onchange: choose },
    [["single", say("One part at a time")], ["batch", "In batches (an oven, a washer)"], ["assembly", say("Assembles kits into a new part")]]
      .map(([v, l]) => el("option", { value: v, selected: v === kind ? true : null }, l)));
  const parts = [el("div", { class: "field" }, el("label", { for: "f-kind" }, "Works on"), select)];
  if (kind === "batch") {
    parts.push(field(say("Batch size (parts processed together)"), `${p}.batch`, "int"));
    parts.push(field(say("Starts anyway after (the first part's longest wait)"), `${p}.max_wait`, "text", [], "waits for a full batch"));
    if (node.max_wait) parts.push(field(say("With at least (parts)"), `${p}.min_batch`, "int", [], "1"));
  }
  if (kind === "assembly") {
    const path = `${p}.assembles`;
    const error = errorFor(path);
    // `assembles: group`: the parts one split made, back together (#321).
    const group = node.assembles === "group";
    const recipe = group || typeof node.assembles !== "object" ? {} : node.assembles;
    parts.push(el("div", { class: `group field${error ? " error" : ""}` },
      el("div", { class: "group-title" }, say("Kit: parts it takes")),
      el("label", { class: "check", style: "margin-bottom: 6px" },
        el("input", {
          type: "checkbox", id: "f-assembles-group", checked: group || null,
          onchange: e => batch(() => {
            setChange(path, e.target.checked ? "group" : Object.fromEntries(types.slice(0, 2).map(t => [t, 1])));
            if (node.keeps_clock_of && !e.target.checked) setChange(`${p}.keeps_clock_of`, null);
          }),
        }),
        say(" The parts one split made, back together")),
      ...(group ? [] : types).map(t => el("div", { class: "row", style: "margin-bottom: 6px; align-items: center" },
        el("span", {}, t),
        formulaInput(path, "part", {
          value: recipe[t], placeholder: "0", "aria-label": `${t} per kit`, "data-kit": t, at: `${path}.${t}`,
          title: say("A number, or a formula over the attributes of the part the kit is timed from, like cartons"),
          write: text => {
            // A number, or a formula read from the kit's timed part (#316): `cartons`.
            const n = Number(text);
            const next = { ...recipe };
            if (!text || n === 0) delete next[t]; else next[t] = Number.isFinite(n) ? n : text;
            return next;
          },
        }))),
      error ? el("div", { class: "message" }, error.message) : null),
      field("Makes", `${p}.makes`, "select", types),
      el("div", { class: "field" },
        el("label", { for: "f-keeps-clock" }, say("Time the new part from")),
        el("select", { id: "f-keeps-clock", onchange: e => setChange(`${p}.keeps_clock_of`, e.target.value || null) },
          el("option", { value: "", selected: node.keeps_clock_of ? null : true }, "Its earliest component"),
          ...(group ? types : Object.keys(recipe)).map(t => el("option", { value: t, selected: node.keeps_clock_of === t ? true : null }, `Its ${t} (e.g. the order)`)))));
  }
  return el("div", {}, ...parts);
}

/** A process time, the same for every part type or one per type. */
function processTime(tree, p) {
  const types = typesOf(tree);
  const path = `${p}.process_time`;
  const value = getAt(tree, path);
  if (value && typeof value === "object") {
    return el("div", { class: "group" },
      el("div", { class: "group-title" }, say("Process time by part type")),
      ...Object.keys(value).map(t => distField(t, `${path}.${t}`)),
      ...types.filter(t => !(t in value)).map(t => el("button", { class: "link", onclick: () => setChange(`${path}.${t}`, Object.values(value)[0]) }, `+ A time for ${t}`)),
      el("button", { class: "link", style: "display: block; padding: 2px 0", onclick: () => setChange(path, Object.values(value)[0]) }, say("The same for every part type")));
  }
  return el("div", {},
    distField("Process time", path),
    types.length > 1 && !getAt(tree, p).batch && !getAt(tree, p).assembles ? el("button", { class: "link", id: "per-type", style: "padding: 0 0 10px", onclick: () => setChange(path, Object.fromEntries(types.map(t => [t, value]))) }, say("Different times per part type…")) : null);
}

/** What each finished part becomes: part types and how many of each (or
 *  nothing). Several types make one group, which `assembles: group` brings
 *  back together (#321); only the first can't be none. */
function splitField(tree, p) {
  const path = `${p}.splits_into`;
  const split = getAt(tree, path);
  const entries = split && typeof split === "object" ? Object.entries(split) : [];
  const types = typesOf(tree);
  const error = errorFor(path);
  const countText = count => count && typeof count === "object" ? `${count.min}-${count.max}` : count ?? "";
  // The entries with one changed (or removed, with `type` null), in order.
  const replace = (i, type, count) => {
    const next = entries.map((entry, k) => k === i ? [type, count] : entry).filter(([t]) => t);
    setChange(path, next.length ? Object.fromEntries(next) : null);
  };
  const row = ([type, count], i) => {
    const suffix = i === 0 ? "" : `-${i}`;
    const others = entries.filter((_, k) => k !== i).map(([t]) => t);
    return el("div", { class: "row", style: i ? "margin-top: 6px" : null },
      el("select", {
        id: `f-split-type${suffix}`, "aria-label": i ? "and into" : null,
        onchange: e => i === 0 && !e.target.value ? setChange(path, null) : replace(i, e.target.value, count),
      },
        i === 0 ? el("option", { value: "", selected: split ? null : true }, "— (no split)") : null,
        ...types.filter(t => t === type || !others.includes(t)).map(t => el("option", { value: t, selected: t === type ? true : null }, t))),
      el("input", {
        id: `f-split-count${suffix}`, style: "max-width: 110px", inputmode: "numeric",
        value: countText(count), "aria-label": `How many ${type}`,
        onchange: e => replace(i, type, parseCount(e.target.value) ?? (i === 0 ? 1 : 0)),
      }),
      i > 0 ? el("button", { style: "flex: 0", title: `Not into ${type}`, "aria-label": `Not into ${type}`, onclick: () => replace(i, null) }, "×") : null);
  };
  const free = types.filter(t => !entries.some(([u]) => u === t));
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-split-type" }, say("Splits each finished part into"),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    ...(entries.length ? entries.map(row) : [el("div", { class: "row" },
      el("select", { id: "f-split-type", onchange: e => e.target.value && setChange(path, { [e.target.value]: 2 }) },
        el("option", { value: "", selected: true }, "— (no split)"),
        ...types.map(t => el("option", { value: t }, t))))]),
    entries.length && free.length ? el("button", {
      class: "link", id: "f-split-add", style: "padding: 4px 0 0",
      onclick: () => setChange(path, { ...split, [free[0]]: 1 }),
    }, say("+ and into another type (one group)")) : null,
    entries.length > 1 ? el("div", { class: "hint" }, say("The parts of one split are a group: an assembly can bring them back together.")) : null,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Whether a server's processing adds value: the report then splits each part's
 *  time into value-added, other processing, travel and waiting (Arena's VA/NVA). */
function valueAddedField(p, node) {
  const path = `${p}.value_added`;
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}` },
    el("label", { class: "check", title: say("The report shows, for each sink, how much of a part's time is spent at servers that add value, at other servers, traveling and waiting") },
      el("input", { type: "checkbox", id: "f-value-added", checked: node.value_added ? true : null,
        onchange: e => setChange(path, e.target.checked ? true : null) }),
      say("Adds value (for the value-added time in the report)")));
}

/** The most a capacity ever is: the number, or the largest of its periods.
 *  `tree` is the model it's in, for formulas over its variables. The caller
 *  gives the one it has: the diagram asks once per object, and each
 *  `currentTree()` copies the whole model. */
function maxCapacity(value, tree, fallback = 1) {
  if (value && typeof value === "object") {
    const values = Object.values(eachNumber(value, tree)).filter(n => Number.isFinite(n));
    return values.length ? Math.max(...values) : fallback;
  }
  return numberOf(value, tree) || fallback;
}

/** A server's or resource's capacity: one number, or one per period of the
 *  day (none outside them) with the periods control the sources use. A
 *  link under the number offers the periods, so a simple model looks the
 *  same. `fixedOnly` keeps it a number (batch servers). */
function capacityByTimeField({ path, label, placeholder, hint, fixedOnly }) {
  const value = getAt(currentTree(), path);
  const byTime = value !== null && typeof value === "object";
  const key = path.replace(/\W/g, "-");
  if (!byTime) {
    const number = field(label, path, "int", [], placeholder);
    if (fixedOnly) return number;
    return el("div", {}, number,
      el("button", { class: "link", id: `f-${key}-by-time`, style: "padding: 0 0 8px",
        onclick: () => {
          const n = maxCapacity(value, currentTree());
          setChange(path, { "08:00-12:00": n, "12:00-17:00": n });
        } }, "Varies by time of day…"));
  }
  return el("div", {},
    periodsField({
      path, rows: Object.entries(value), id: `f-${key}-periods`, addId: `f-${key}-add-period`, error: errorFor(path),
      label: `${label}, by time of day (every day)`, valueLabel: label, newValue: 1, hint, expose: label,
    }),
    el("button", { class: "link", id: `f-${key}-all-day`, style: "padding: 0 0 8px",
      onclick: () => setChange(path, maxCapacity(value, currentTree())) }, "The same all day"));
}

/** Setup time when the part type changes: one time for any change here;
 *  times per pair of types are kept, and edited in the model file. */
function changeoverField(tree, p) {
  if (typesOf(tree).length < 2) return null;
  const path = `${p}.changeover`;
  const value = getAt(tree, path);
  if (value && typeof value === "object") {
    return el("div", { class: "field" }, el("label", {}, "Changeover (setup when the part type changes)"),
      el("p", { class: "hint", style: "margin: 0" }, Object.entries(value).map(([k, v]) => `${k.replace("->", " → ")}: ${v}`).join(" · ")));
  }
  return field("Changeover (setup when the part type changes)", path, "text", [], "none, e.g. 8 min");
}

/** A server's or a fleet's failures; only servers count parts. */
function failures(tree, p, parts = true) {
  const path = `${p}.failures`;
  const list = getAt(tree, path) || [];
  const add = () => setChange(path, [...clone(list), {
    name: `failure_${list.length + 1}`, uptime: "exponential(1 h)", downtime: "uniform(5 min, 15 min)",
  }]);
  const remove = i => setChange(path, list.filter((_, j) => j !== i));
  return el("div", { class: "group" },
    el("div", { class: "group-title" }, "Failures"),
    list.length ? null : el("p", { class: "hint", style: "margin: 0 0 8px" }, parts ? "This server never fails." : "These vehicles never fail."),
    list.map((f, i) => el("div", { style: "margin-bottom: 10px" },
      el("div", { class: "row", style: "align-items: center; margin-bottom: 6px" },
        el("strong", {}, f.name), el("button", { onclick: () => remove(i), style: "flex: 0" }, "Remove")),
      // Counted in parts, the uptime is a number of parts (or `discrete(...)` of them).
      f.counts === "parts"
        ? field("Parts between failures", `${path}.${i}.uptime`, "int")
        : distField("Uptime between failures", `${path}.${i}.uptime`),
      distField("Downtime (repair)", `${path}.${i}.downtime`),
      el("div", { class: "row" },
        field("Uptime counts", `${path}.${i}.counts`, "select", ["busy_time", "clock_time", ...(parts ? ["parts"] : [])], null,
          v => { if ((v === "parts") !== (f.counts === "parts")) setChange(`${path}.${i}.uptime`, v === "parts" ? 500 : "exponential(1 h)"); }),
        // A vehicle finishes its trip before it fails: nothing is interrupted.
        parts ? field(say("Interrupted part"), `${path}.${i}.on_failure`, "select", ["resume", "restart", "scrap"]) : null),
      parts ? repairNeeds(tree, `${path}.${i}`) : null)),
    el("button", { onclick: add }, "Add a failure"));
}

/** What a repair holds while it lasts (#312): one resource that doesn't walk, and how many. */
function repairNeeds(tree, path) {
  const needs = getAt(tree, `${path}.needs`) || {};
  const [resource, units] = Object.entries(needs)[0] || ["", 1];
  const choices = Object.entries(tree.resources || {}).filter(([, r]) => !r?.walks).map(([n]) => n);
  if (!choices.length && !resource) return null;
  const error = errorFor(`${path}.needs`);
  const id = `f-${path.replace(/\W/g, "-")}-needs`;
  return el("div", { class: `field${isChanged(`${path}.needs`) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: id }, say("The repair needs")),
    el("div", { class: "row" },
      el("select", { id, onchange: e => setChange(`${path}.needs`, e.target.value ? { [e.target.value]: units } : null) },
        el("option", { value: "", selected: !resource || null }, say("nobody (just the downtime)")),
        ...choices.map(n => el("option", { value: n, selected: n === resource || null }, n))),
      resource ? el("input", {
        id: `${id}-units`, value: units, inputmode: "numeric", "aria-label": say("units the repair holds"), style: "flex: 0 0 4em",
        onchange: e => { const n = Number(e.target.value); if (n >= 1) setChange(`${path}.needs`, { [resource]: n }); },
      }) : null),
    el("div", { class: "hint", style: "margin: 2px 0 0" }, say("The server stays down while it waits for one; a waiting repair goes before parts.")),
    error ? el("div", { class: "message" }, error.message) : null);
}
