"use strict";
// Part types, and the words for what flows through the model.

const typesOf = tree => Object.keys(tree.entities || {});

function partTypesPanel(tree) {
  const types = typesOf(tree);
  return el("div", { class: "group", id: "part-types" },
    el("div", { class: "group-title" }, say("Part types")),
    wordsField(tree),
    ...types.map(t => el("div", { class: "row", style: "margin-bottom: 6px; align-items: center" },
      el("input", { value: t, "aria-label": `part type ${t}`, "data-type": t, onchange: e => renamePartType(t, e.target.value.trim()) }),
      typeLookSelect(t),
      unitsInput(tree, t),
      el("button", { style: "flex: 0", disabled: types.length < 2 ? true : null, onclick: () => deletePartType(t),
        title: types.length < 2 ? say("A model needs at least one part type") : `Remove ${t}` }, "Remove"))),
    el("button", { id: "add-part-type", onclick: () => setChange(`entities.${freeTypeName(types)}`, {}) }, say("+ Part type")));
}

/** Units in one part of a type (#318): 12 bottles in a case, for results per unit. */
function unitsInput(tree, t) {
  const path = `entities.${t}.units`;
  const value = tree.entities?.[t]?.units;
  return el("input", {
    id: `f-units-${t}`, inputmode: "numeric", value: value ?? "", placeholder: "1", style: "flex: 0 0 5em",
    class: errorFor(path) ? "error" : null,
    "aria-label": `Units in one ${t}`, title: errorFor(path)?.message || say("Units in one part, for results per unit (12 bottles in a case). Blank is 1."),
    onchange: e => {
      const raw = e.target.value.trim();
      setChange(path, raw === "" || raw === "1" ? null : /^\d+$/.test(raw) ? Number(raw) : raw);
    },
  });
}

/** What flows through the model, in people's words: customers, orders, boxes. */
function wordsField(tree) {
  const words = tree.parts || {};
  const set = (key, value) => {
    const next = { one: words.one || "part", many: words.many || "parts", [key]: value.trim() };
    setChange("parts", next.one === "part" && next.many === "parts" ? null : next);
  };
  return el("div", { class: `field${isChanged("parts") ? " changed" : ""}${errorFor("parts") ? " error" : ""}` },
    el("label", {}, "What flows through the model (one, many)"),
    el("div", { class: "row" },
      el("input", { id: "f-words-one", value: words.one || "", placeholder: "part", "aria-label": "One", onchange: e => set("one", e.target.value || "part") }),
      el("input", { id: "f-words-many", value: words.many || "", placeholder: "parts", "aria-label": "Many", onchange: e => set("many", e.target.value || "parts") })),
    errorFor("parts") ? el("div", { class: "message" }, errorFor("parts").message) : null);
}

/** What a part type's parts are drawn as (a layout change, like an object's). */
function typeLookSelect(t) {
  const look = artFor("entities", state.layout.types?.[t]);
  return el("select", {
    "aria-label": `${t} drawn as`, title: "Drawn as", "data-type-look": t, style: "flex: 0 0 auto; width: auto",
    onchange: e => batch(() => { (state.layout.types ||= {})[t] = e.target.value; state.layoutChanged = true; }),
  }, ...artChoices("entities").map(([k, label]) => el("option", { value: k, selected: k === look.kind || null }, label)));
}

function freeTypeName(types) {
  for (let i = types.length + 1; ; i++) if (!types.includes(`type_${i}`)) return `type_${i}`;
}

/** Renames a part type everywhere the model names it. */
function renamePartType(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isName(newName) || typesOf(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: names start with a letter, use letters, digits, _ and -, and must be unique.` };
    return renderEditor();
  }
  const renameKey = obj => Object.fromEntries(Object.entries(obj).map(([k, v]) => [k === oldName ? newName : k, v]));
  batch(() => {
    setChange("entities", renameKey(tree.entities));
    renameInDocs(`entities.${oldName}`, `entities.${newName}`);
    if (state.layout.types?.[oldName]) {
      state.layout.types[newName] = state.layout.types[oldName];
      delete state.layout.types[oldName];
      state.layoutChanged = true;
    }
    for (const [name, src] of Object.entries(tree.sources || {})) {
      if (src.creates === oldName) setChange(`sources.${name}.creates`, newName);
      else if (Array.isArray(src.creates) && src.creates.includes(oldName)) setChange(`sources.${name}.creates`, src.creates.map(t => t === oldName ? newName : t));
      else if (src.creates && typeof src.creates === "object" && oldName in src.creates) setChange(`sources.${name}.creates`, renameKey(src.creates));
      if (src.output?.routes && oldName in src.output.routes) setChange(`sources.${name}.output`, { ...src.output, routes: renameKey(src.output.routes) });
    }
    for (const [name, srv] of Object.entries(tree.servers || {})) {
      if (srv.process_time && typeof srv.process_time === "object" && oldName in srv.process_time) setChange(`servers.${name}.process_time`, renameKey(srv.process_time));
      if (srv.output?.routes && oldName in srv.output.routes) setChange(`servers.${name}.output`, { ...srv.output, routes: renameKey(srv.output.routes) });
      // Splits and kits (`assembles: group` names no type).
      if (srv.splits_into && typeof srv.splits_into === "object" && oldName in srv.splits_into) setChange(`servers.${name}.splits_into`, renameKey(srv.splits_into));
      if (srv.assembles && typeof srv.assembles === "object" && oldName in srv.assembles) setChange(`servers.${name}.assembles`, renameKey(srv.assembles));
      if (srv.makes === oldName) setChange(`servers.${name}.makes`, newName);
      if (srv.keeps_clock_of === oldName) setChange(`servers.${name}.keeps_clock_of`, newName);
    }
    for (const [q, queue] of Object.entries(tree.queues || {})) {
      if (queue.order?.by_type?.includes(oldName)) setChange(`queues.${q}.order`, { by_type: queue.order.by_type.map(t => t === oldName ? newName : t) });
    }
    for (const [m, measure] of Object.entries(tree.measures || {})) {
      if (measure.of !== undefined && [].concat(measure.of).includes(oldName)) setChange(`measures.${m}.of`, [].concat(measure.of).map(t => t === oldName ? newName : t));
    }
    for (const [t, table] of Object.entries(tree.tables || {})) {
      if (!table.by && table.rows && oldName in table.rows) setChange(`tables.${t}.rows`, renameKey(table.rows));
    }
    // Formulas name types in `type == <type>`.
    const escaped = oldName.replace(/[-]/g, "\\-");
    rewriteFormulas(tree, text => text.replace(new RegExp(`(type\\s*[!=]=\\s*)${escaped}(?![\\w-])`, "g"), `$1${newName}`));
  });
}

function deletePartType(t) {
  batch(() => {
    setChange(`entities.${t}`, null);
    if (state.layout.types?.[t]) { delete state.layout.types[t]; state.layoutChanged = true; }
  });
}
