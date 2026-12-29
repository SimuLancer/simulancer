"use strict";
// Objects and connections: naming, adding, connecting, renaming and deleting them.

/** A message's `names` as code, the rest as text. */
const withCode = text => text.split("`").map((t, i) => (i % 2 ? el("code", {}, t) : t));
/** What flows through the model, in its words (`parts: { one, many }`), with capitals kept. */
function say(text) {
  // From the saved model and pending changes, without rebuilding the whole tree.
  const saved = state.baseTree?.parts || {};
  const changed = state.changes.parts === null ? {} : state.changes.parts || {};
  const words = { ...saved, ...changed,
    ...("parts.one" in state.changes ? { one: state.changes["parts.one"] } : {}),
    ...("parts.many" in state.changes ? { many: state.changes["parts.many"] } : {}) };
  const one = words.one || "part", many = words.many || "parts";
  const up = w => w.charAt(0).toUpperCase() + w.slice(1);
  return text.replace(/\bparts\b/g, many).replace(/\bParts\b/g, up(many))
    .replace(/\bpart\b/g, one).replace(/\bPart\b/g, up(one));
}

const sectionOf = (tree, name) => ["sources", "servers", "sinks"].find(s => tree[s] && name in tree[s]);
const isName = name => /^[A-Za-z][A-Za-z0-9_-]*$/.test(name);
/** An object's or a measure's: formulas read objects by name, and `-` means minus there. */
const isObjectName = name => isName(name) && !name.includes("-");

const allNames = tree => ["sources", "servers", "sinks", "conveyors", "queues", "transports", "vehicles", "resources", "measures"].flatMap(s => Object.keys(tree[s] || {}));

function freeName(tree, base) {
  const taken = allNames(tree);
  if (!taken.includes(base)) return base;
  for (let i = 2; ; i++) if (!taken.includes(`${base}_${i}`)) return `${base}_${i}`;
}

/** Conveyors, queues and transports: the kinds of connection. */
const CONNECTIONS = ["conveyors", "queues", "transports"];
const isConnection = section => CONNECTIONS.includes(section);
const connectionSection = (tree, name) => CONNECTIONS.find(s => tree[s] && name in tree[s]);

/** Adds a source, server or sink: where it was dropped on the diagram (`at`, in meters),
 *  or, from a click, beyond the objects already there. */
function addObject(section, at = null) {
  const tree = currentTree();
  const base = { sources: "arrivals", servers: "machine", sinks: "exit" }[section];
  const name = freeName(tree, base);
  const entities = Object.keys(tree.entities || {});
  const defaults = {
    sources: { creates: entities[0] || "part", interarrival: "exponential(1 min)" },
    servers: { capacity: 1, process_time: "triangular(40 s, 50 s, 70 s)" },
    sinks: {},
  }[section];
  batch(() => {
    if (section === "sources" && !entities.length) setChange("entities.part", {});
    setChange(`${section}.${name}`, defaults);
    const xs = Object.values(state.layout.positions).map(p => p[0]);
    const zs = Object.values(state.layout.positions).map(p => p[1]);
    state.layout.positions[name] = at || [xs.length ? Math.max(...xs) + 6 : 0, zs.length ? Math.max(...zs) + 4 : 0];
    state.layoutChanged = true;
    state.selected = { section, name };
    const connect = section === "sinks" ? "drag to it from the dot on another object's edge" : "drag from the dot on its edge to the next object";
    state.message = { kind: "ok", text: at
      ? `Added ${name}. To connect it, ${connect}.`
      : `Added ${name}. Drag it into place; to connect it, ${connect}.` };
  });
}

function connectObjects(from, to, kind = "conveyors") {
  const tree = currentTree();
  const fromSection = sectionOf(tree, from), toSection = sectionOf(tree, to);
  if (from === to || fromSection === "sinks" || toSection === "sources") {
    state.message = { kind: "error", text: "Conveyors and queues go from a source or server to a server or sink." };
    return renderEditor();
  }
  if (kind === "transports") {
    const fleets = Object.keys(tree.vehicles || {});
    if (!fleets.length) {
      state.message = { kind: "error", text: "Add vehicles first (Definitions → Vehicles, in the bar on the left): they carry parts along transports." };
      return renderEditor();
    }
    const name = freeName(tree, `t_${from}_${to}`.slice(0, 40));
    const [a, b] = [state.layout.positions[from], state.layout.positions[to]];
    const meters = Math.max(1, Math.round(Math.hypot(b[0] - a[0], b[1] - a[1])));
    return batch(() => {
      setChange(`transports.${name}`, { from, to, by: fleets[0], distance: `${meters} m` });
      state.layoutChanged = true;
      state.selected = { section: "transports", name };
      state.message = null;
    });
  }
  if (kind === "queues") {
    const name = freeName(tree, `q_${from}_${to}`.slice(0, 40));
    return batch(() => {
      setChange(`queues.${name}`, { from, to });
      state.layoutChanged = true;
      state.selected = { section: "queues", name };
      state.message = null;
    });
  }
  const name = freeName(tree, `c_${from}_${to}`.slice(0, 40));
  const template = Object.values(tree.conveyors || {})[0] || {};
  batch(() => {
    state.layout.paths[name] = route(from, to);
    setChange(`conveyors.${name}`, {
      from, to,
      length: lengthText(pathLength(state.layout.paths[name])),
      speed: template.speed || "0.5 m/s",
      spacing: template.spacing || "0.5 m",
    });
    state.layoutChanged = true;
    state.selected = { section: "conveyors", name };
    state.message = null;
  });
}

/** Removes a conveyor or queue, and the routing or merging rule its ends no longer need. */
function deleteConveyor(tree, name) {
  const section = connectionSection(tree, name);
  const c = tree[section][name];
  setChange(`${section}.${name}`, null);
  delete state.layout.paths[name];
  const others = CONNECTIONS.flatMap(s => Object.entries(tree[s] || {})).filter(([n]) => n !== name);
  const fromPath = `${sectionOf(tree, c.from)}.${c.from}.output`;
  const output = getAt(tree, fromPath);
  if (output) {
    if (others.filter(([, o]) => o.from === c.from).length < 2) setChange(fromPath, null);
    else if (output.weights && name in output.weights) {
      const weights = { ...output.weights }; delete weights[name];
      setChange(fromPath, { ...output, weights });
    } else if (Array.isArray(output.routes) && (output.rule === "first_available" || output.rule === "shortest_queue")) {
      // Every connection is a route there: drop its own.
      const routes = output.routes.filter(r => r?.to !== name);
      const next = { ...output, routes };
      if (routes.every(r => !r.when)) delete next.routes;
      setChange(fromPath, next);
    }
  }
  for (const [q, queue] of Object.entries(tree.queues || {})) {
    if (q !== name && queue?.on_give_up === name) setChange(`queues.${q}.on_give_up`, null);
  }
  // Servers picking up from it or dropping off on it (#223).
  for (const [sv, server] of Object.entries(tree.servers || {})) {
    if (server?.picks_up?.from === name) setChange(`servers.${sv}.picks_up`, null);
    if (server?.drops_off === name) setChange(`servers.${sv}.drops_off`, null);
  }
  const toPath = `${sectionOf(tree, c.to)}.${c.to}.input`;
  const input = getAt(tree, toPath);
  if (input) {
    if (others.filter(([, o]) => o.to === c.to).length < 2) setChange(toPath, null);
    else if (input.order?.includes(name)) setChange(toPath, { ...input, order: input.order.filter(x => x !== name) });
  }
}

function deleteSelected() {
  const sel = state.selected;
  if (!sel?.section) return;
  batch(() => {
    if (isConnection(sel.section)) {
      deleteConveyor(currentTree(), sel.name);
    } else {
      for (const c of graphOf(currentTree()).conveyors) {
        if (c.from === sel.name || c.to === sel.name) deleteConveyor(currentTree(), c.name);
      }
      setChange(`${sel.section}.${sel.name}`, null);
      // Vehicles stop parking there.
      for (const [f, v] of Object.entries(currentTree().vehicles || {})) {
        if (!v.park_at?.includes(sel.name)) continue;
        const rest = v.park_at.filter(x => x !== sel.name);
        setChange(`vehicles.${f}.park_at`, rest.length ? rest : null);
      }
      delete state.layout.positions[sel.name];
      if (state.layout.drawn) delete state.layout.drawn[sel.name];
    }
    state.layoutChanged = true;
    state.message = { kind: "ok", text: `Deleted ${sel.name}.` };
    state.selected = { ...EXPERIMENT };
  });
}

/** Renames in decisions and results too, so they keep pointing at it. */
function renameInDraft(oldPrefix, newPrefix, oldName, newName) {
  const swap = path => path === oldPrefix || path.startsWith(oldPrefix + ".") ? newPrefix + path.slice(oldPrefix.length) : path;
  for (const d of Object.values(state.draft.decisions)) {
    if (d.path) d.path = swap(d.path);
    for (const c of Object.values(d.choices || {})) {
      if (c.changes) c.changes = Object.fromEntries(Object.entries(c.changes).map(([k, v]) => [swap(k), v]));
    }
  }
  if (oldName) for (const r of state.draft.results) if (r.object === oldName) r.object = newName;
  renameInDocs(oldPrefix, newPrefix);
}

function rename(section, oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isObjectName(newName) || allNames(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: names start with a letter, use letters, digits and _, and must be unique.` };
    return renderEditor();
  }
  batch(() => {
    setChange(`${section}.${oldName}`, null);
    setChange(`${section}.${newName}`, clone(tree[section][oldName]));
    if (isConnection(section)) {
      const c = tree[section][oldName];
      const output = getAt(tree, `${sectionOf(tree, c.from)}.${c.from}.output`);
      if (output?.weights && oldName in output.weights) {
        const weights = Object.fromEntries(Object.entries(output.weights).map(([k, v]) => [k === oldName ? newName : k, v]));
        setChange(`${sectionOf(tree, c.from)}.${c.from}.output`, { ...output, weights });
      }
      // Queues send parts that give up to it.
      for (const [q, queue] of Object.entries(tree.queues || {})) {
        if (queue?.on_give_up === oldName) setChange(`queues.${q === oldName ? newName : q}.on_give_up`, newName);
      }
      // Servers pick up from it or drop off on it (#223).
      for (const [sv, server] of Object.entries(tree.servers || {})) {
        if (server?.picks_up?.from === oldName) setChange(`servers.${sv}.picks_up`, { ...server.picks_up, from: newName });
        if (server?.drops_off === oldName) setChange(`servers.${sv}.drops_off`, newName);
      }
      // Routes name it as where they go: a list of `{ to }`, or part type -> connection.
      const routes = output?.routes;
      const renamed = Array.isArray(routes) ? routes.map(r => r?.to === oldName ? { ...r, to: newName } : r)
        : routes && typeof routes === "object" ? Object.fromEntries(Object.entries(routes).map(([k, v]) => [k, v === oldName ? newName : v])) : routes;
      if (routes && !equal(renamed, routes)) setChange(`${sectionOf(tree, c.from)}.${c.from}.output`, { ...output, routes: renamed });
      const input = getAt(tree, `${sectionOf(tree, c.to)}.${c.to}.input`);
      if (input?.order?.includes(oldName)) {
        setChange(`${sectionOf(tree, c.to)}.${c.to}.input`, { ...input, order: input.order.map(x => x === oldName ? newName : x) });
      }
      state.layout.paths[newName] = state.layout.paths[oldName];
      delete state.layout.paths[oldName];
      // Queues matched with it name it in their `hold: { match }`.
      for (const [q, queue] of Object.entries(tree.queues || {})) {
        const listed = [].concat(queue?.hold?.match ?? []);
        if (listed.includes(oldName)) setChange(`queues.${q}.hold`, { ...queue.hold, match: listed.map(x => x === oldName ? newName : x) });
      }
      renameInMeasures(tree, oldName, newName);
      renameInDraft(`${section}.${oldName}`, `${section}.${newName}`, oldName, newName);
      // Its look and its road's bends go with it (#220, #323).
      for (const key of ["lines", "vias"]) {
        if (state.layout[key]?.[oldName]) {
          state.layout[key][newName] = state.layout[key][oldName];
          delete state.layout[key][oldName];
        }
      }
    } else {
      for (const s of CONNECTIONS) {
        for (const [name, c] of Object.entries(tree[s] || {})) {
          if (c.from === oldName) setChange(`${s}.${name}.from`, newName);
          if (c.to === oldName) setChange(`${s}.${name}.to`, newName);
        }
      }
      for (const [f, v] of Object.entries(tree.vehicles || {})) {
        if (v.home === oldName) setChange(`vehicles.${f}.home`, newName);
        if (v.park_at?.includes(oldName)) setChange(`vehicles.${f}.park_at`, v.park_at.map(x => x === oldName ? newName : x));
      }
      for (const [r, res] of Object.entries(tree.resources || {})) {
        if (res.order?.includes(oldName)) setChange(`resources.${r}.order`, res.order.map(x => x === oldName ? newName : x));
        // Walking units: their home and the distances name servers.
        const w = res.walks;
        if (w && (w.home === oldName || JSON.stringify(w.distances || {}).includes(`"${oldName}"`))) {
          const rename = x => x === oldName ? newName : x;
          const distances = Object.fromEntries(Object.entries(w.distances || {}).map(([a, row]) =>
            [rename(a), Object.fromEntries(Object.entries(row || {}).map(([b, d]) => [rename(b), d]))]));
          setChange(`resources.${r}.walks`, { ...w, home: rename(w.home), ...(w.distances ? { distances } : {}) });
        }
      }
      state.layout.positions[newName] = state.layout.positions[oldName];
      delete state.layout.positions[oldName];
      if (state.layout.drawn?.[oldName]) {
        state.layout.drawn[newName] = state.layout.drawn[oldName];
        delete state.layout.drawn[oldName];
      }
      renameInMeasures(tree, oldName, newName);
      renameInDraft(`${section}.${oldName}`, `${section}.${newName}`, oldName, newName);
    }
    state.layoutChanged = true;
    state.selected = { section, name: newName };
  });
}
