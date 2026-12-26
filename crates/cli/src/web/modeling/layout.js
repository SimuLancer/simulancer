"use strict";
// The drawing the project keeps: positions, paths and roads, the floor and the floor plan.

/** The layout being edited, as a layout file (in meters, Y up). */
function layoutTree() {
  const tree = currentTree();
  const graph = graphOf(tree);
  fillLayout(graph);
  const r = v => Math.round(v * 100) / 100;
  const objects = {};
  for (const name of [...graph.sources, ...graph.servers, ...graph.sinks]) {
    const [x, z] = state.layout.positions[name];
    const model = state.layout.drawn?.[name];
    objects[name] = model ? { position: [r(x), 0, r(z)], model } : { position: [r(x), 0, r(z)] };
  }
  const conveyors = {};
  // Queues aren't in the layout file: they're drawn between their objects.
  for (const c of graph.conveyors.filter(c => !c.queue)) conveyors[c.name] = { path: state.layout.paths[c.name].map(([x, z]) => [r(x), 0, r(z)]) };
  const vehicles = {}, entities = {}, connections = {};
  // Connections drawn other than their default (#220), and roads that bend (#323).
  for (const c of graph.conveyors) {
    const model = state.layout.lines?.[c.name];
    const via = c.transport ? state.layout.vias?.[c.name] : null;
    const entry = {
      ...(model && model !== connectionLook(c.section, null)[0] ? { model } : {}),
      ...(via?.length ? { via: via.map(([x, z]) => [r(x), 0, r(z)]) } : {}),
    };
    if (Object.keys(entry).length) connections[c.name] = entry;
  }
  for (const f of Object.keys(tree.vehicles || {})) if (state.layout.fleets?.[f]) vehicles[f] = { model: state.layout.fleets[f] };
  for (const t of typesOf(tree)) if (state.layout.types?.[t]) entities[t] = { model: state.layout.types[t] };
  const resources = {};
  for (const name of Object.keys(tree.resources || {})) {
    const c = state.layout.crews?.[name];
    if (c) resources[name] = { position: [r(c.at[0]), 0, r(c.at[1])], ...(c.model ? { model: c.model } : {}) };
  }
  return {
    units: "m",
    ...(state.layout.floor && state.layout.floor !== "plain" ? { floor: { model: state.layout.floor } } : {}),
    ...(state.layout.background ? { background: {
      image: state.layout.background.image, position: state.layout.background.at.map(r), width: r(state.layout.background.width),
      ...(state.layout.background.opacity !== 0.5 ? { opacity: r(state.layout.background.opacity) } : {}),
    } } : {}),
    objects, conveyors,
    ...(Object.keys(vehicles).length ? { vehicles } : {}),
    ...(Object.keys(entities).length ? { entities } : {}),
    ...(Object.keys(connections).length ? { connections } : {}),
    ...(Object.keys(resources).length ? { resources } : {}),
  };
}

/** A transport's road (#323): a bend to add, dragged in the diagram, or
 *  straight again. Only the drawing changes: vehicles take the model's distance. */
function roadBends(graph, name) {
  const c = graph.conveyors.find(o => o.name === name);
  const via = state.layout.vias?.[name] || [];
  const bend = () => batch(() => {
    const path = transportPath(graph, state.layout, c);
    // Halfway along its last stretch, 2 m to the side: a point to drag.
    const [p, q] = path.slice(-2);
    const len = Math.hypot(q[0] - p[0], q[1] - p[1]) || 1;
    const snap = v => Math.round(v * 2) / 2;
    const point = [snap((p[0] + q[0]) / 2 - (q[1] - p[1]) / len * 2), snap((p[1] + q[1]) / 2 + (q[0] - p[0]) / len * 2)];
    state.layout.vias = { ...state.layout.vias, [name]: [...via, point] };
    state.layoutChanged = true;
  });
  const straight = () => batch(() => {
    const { [name]: _, ...rest } = state.layout.vias || {};
    state.layout.vias = rest;
    state.layoutChanged = true;
  });
  return el("div", { class: "field" },
    el("div", { class: "row" },
      el("button", { id: "f-road-bend", onclick: bend, title: "Adds a point the road goes through: drag it in the diagram" }, via.length ? "Bend it again" : "Bend the road"),
      via.length ? el("button", { id: "f-road-straight", onclick: straight }, "Straight road") : null),
    el("div", { class: "hint" }, via.length
      ? `${via.length} ${via.length === 1 ? "bend" : "bends"}: drag ${via.length === 1 ? "it" : "them"} in the diagram. Only the drawing: vehicles take the model's distance.`
      : "Drawn straight. Only the drawing: vehicles take the model's distance."));
}

/** Positions for objects and paths for conveyors that the layout doesn't
 *  have yet (new ones), and none for ones that are gone. */
function fillLayout(graph) {
  const L = state.layout;
  const names = [...graph.sources, ...graph.servers, ...graph.sinks];
  for (const name of names) {
    if (L.positions[name]) continue;
    const xs = Object.values(L.positions).map(p => p[0]);
    L.positions[name] = [xs.length ? Math.max(...xs) + 6 : 0, 0];
  }
  for (const c of graph.conveyors) if (!c.queue && !L.paths[c.name]) L.paths[c.name] = route(c.from, c.to);
  for (const name of Object.keys(L.positions)) if (!names.includes(name)) delete L.positions[name];
  L.drawn ||= {};
  for (const name of Object.keys(L.drawn)) if (!names.includes(name)) delete L.drawn[name];
  for (const name of Object.keys(L.paths)) if (!graph.conveyors.some(c => c.name === name)) delete L.paths[name];
  L.vias ||= {};
  for (const name of Object.keys(L.vias)) if (!graph.conveyors.some(c => c.transport && c.name === name)) delete L.vias[name];
  placeQueues(graph, L.positions, L.paths);
}

/** A conveyor's path between two objects: straight, a Z-bend, or around the
 *  top when it goes backwards. */
function route(from, to) {
  const [a, b] = [state.layout.positions[from], state.layout.positions[to]];
  const gap = OBJECT_SIZE / 2 + 0.1;
  if (Math.abs(a[1] - b[1]) < 0.01 && b[0] > a[0]) return [[a[0] + gap, a[1]], [b[0] - gap, b[1]]];
  if (b[0] - a[0] > 2 * gap + 1) {
    const mid = Math.round((a[0] + b[0]) / 2 * 2) / 2;
    return [[a[0] + gap, a[1]], [mid, a[1]], [mid, b[1]], [b[0] - gap, b[1]]];
  }
  const lane = Math.min(a[1], b[1]) - 2.5;
  return [[a[0], a[1] - gap], [a[0], lane], [b[0], lane], [b[0], b[1] - gap]];
}

const pathLength = path => path.slice(1).reduce((sum, p, i) => sum + Math.hypot(p[0] - path[i][0], p[1] - path[i][1]), 0);
const meters = text => { const m = typeof text === "string" && text.trim().match(/^(\d+(?:\.\d+)?)\s*m$/); return m ? Number(m[1]) : null; };
const lengthText = len => `${Math.max(0.5, Math.round(len * 10) / 10)} m`;

/** Moves an object and redraws its conveyors. A conveyor whose length
 *  matched its drawing keeps matching it ("the length follows the drawing");
 *  one with a typed length keeps it. */
function moveObject(name, x, z) {
  const tree = currentTree();
  const graph = graphOf(tree);
  // Queues have no length: they're just redrawn.
  const attached = graph.conveyors.filter(c => !c.queue && (c.from === name || c.to === name));
  const follows = Object.fromEntries(attached.map(c => {
    const length = meters(tree.conveyors[c.name].length);
    return [c.name, length !== null && Math.abs(length - pathLength(state.layout.paths[c.name])) < 0.06];
  }));
  state.layout.positions[name] = [x, z];
  for (const c of attached) {
    state.layout.paths[c.name] = route(c.from, c.to);
    if (follows[c.name]) setChange(`conveyors.${c.name}.length`, lengthText(pathLength(state.layout.paths[c.name])));
  }
  placeQueues(graph, state.layout.positions, state.layout.paths);
  state.layoutChanged = true;
}

/** How the drawing looks (#219): what the layout keeps besides where things are, saved with
 *  the model for everyone who opens it. Each opens its editor in the panel on the right, like a
 *  definition. How each object, connection, fleet or part type is drawn stays in its own panel. */
const APPEARANCE = [
  ["floor", "Floor", () => FLOOR_CHOICES.find(([v]) => v === (state.layout?.floor || "plain"))[1], floorPanel],
  ["plan", "Floor plan", () => state.layout?.background?.image || "None", floorPlanPanel],
];

function appearancePanel() {
  const ready = Boolean(state.baseTree);
  return [
    el("h2", {}, "Appearance"),
    ...APPEARANCE.map(([id, title, now]) => el("button", {
      id: `look-${id}`, class: state.selected?.look === id ? "component current" : "component",
      disabled: ready ? null : true,
      onclick: () => pickInPanel({ look: id }),
    }, el("b", {}, title), el("span", {}, ready ? now() : ""))),
  ];
}

/** The floor under the drawing, here and in the animation. */
function floorPanel() {
  return [el("div", { class: "field" },
    el("label", { for: "f-floor" }, "Looks like"),
    el("select", { id: "f-floor", onchange: e => { state.layout.floor = e.target.value === "plain" ? null : e.target.value; state.layoutChanged = true; renderEditor(); } },
      FLOOR_CHOICES.map(([v, text]) => el("option", { value: v, selected: (state.layout.floor || "plain") === v || null }, text)))),
    el("p", { class: "hint" }, "It covers the whole view, under the model. Plain is the page's own background.")];
}

/** The floor plan image behind the drawing (#221): one of the project's images, placed by
 *  its top-left corner and its width in meters, faded so the model reads. */
function floorPlanPanel() {
  const project = encodeURIComponent(state.project);
  // The project's images, fetched once; adding one fetches them again.
  if (state.images === undefined) {
    state.images = null;
    api("GET", `projects/${project}/images`).then(({ data }) => { state.images = data?.images || []; renderEditor(); });
  }
  const bg = state.layout.background;
  const b = boundsOf(state.layout, graphOf(currentTree()));
  const update = next => {
    state.layout.background = next;
    state.layoutChanged = true;
    renderEditor();
  };
  const placed = image => ({ image, at: bg?.at || [b.minX, b.minZ], width: bg?.width || Math.max(1, Math.round(b.maxX - b.minX)), opacity: bg?.opacity ?? 0.5 });
  const number = (label, id, value, set) => el("div", { class: "field" }, el("label", { for: id }, label),
    el("input", { id, type: "number", step: "any", value, onchange: e => { const v = Number(e.target.value); if (Number.isFinite(v)) set(v); } }));
  const upload = el("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp", style: "display: none", onchange: async e => {
    const file = e.target.files[0];
    if (!file) return;
    const name = file.name.toLowerCase().replace(/[^a-z0-9._-]+/g, "-");
    const response = await fetch(`${API}/projects/${project}/images/${encodeURIComponent(name)}`, { method: "PUT", body: file });
    const answer = await response.json().catch(() => ({}));
    state.planError = response.ok ? null : answer.error || `${file.name} couldn't be added.`;
    state.images = undefined;
    if (response.ok) update(placed(answer.name || name)); else renderEditor();
  } });
  return [
    state.planError ? el("p", { class: "message" }, state.planError) : null,
    el("div", { class: "field" }, el("label", { for: "floor-plan-image" }, "Image"),
      el("div", { class: "row" },
        el("select", { id: "floor-plan-image", disabled: state.images ? null : true, onchange: e => update(e.target.value ? placed(e.target.value) : null) },
          el("option", { value: "", selected: !bg || null }, "None"),
          ...(state.images || []).map(i => el("option", { value: i.name, selected: bg?.image === i.name || null }, i.name))),
        el("button", { style: "flex: 0; white-space: nowrap", onclick: () => upload.click() }, "Add an image…"), upload)),
    bg ? number("Width (m)", "floor-plan-width", bg.width, v => v > 0 && update({ ...bg, width: v })) : null,
    bg ? el("div", { class: "row" },
      number("Left (x, m)", "floor-plan-x", bg.at[0], v => update({ ...bg, at: [v, bg.at[1]] })),
      number("Top (z, m)", "floor-plan-z", bg.at[1], v => update({ ...bg, at: [bg.at[0], v] }))) : null,
    bg ? el("div", { class: "field" }, el("label", { for: "floor-plan-opacity" }, "How much it shows"),
      // While dragging, only the image changes; letting go redraws the rest.
      el("input", { id: "floor-plan-opacity", type: "range", min: 0.1, max: 1, step: 0.05, value: bg.opacity,
        oninput: e => { document.querySelector(".diagram image.floor-plan")?.setAttribute("opacity", e.target.value); },
        onchange: e => update({ ...bg, opacity: Number(e.target.value) }) })) : null,
    el("p", { class: "hint" }, bg
      ? "To scale it: set the width to the plant's real width, then move its corner until a machine sits on its drawing."
      : "An image of the plant (a PNG or JPEG export of its drawing) behind the model, here and in the animation. It's kept with the project's images; the model's positions stay in meters, so changing it changes nothing else."),
  ];
}
