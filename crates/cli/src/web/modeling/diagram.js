"use strict";
// The diagram: drawing it, its labels, its toolbar and its keyboard.

/** Edits of what's on the diagram; adding and connecting are in the Components panel. */
function diagramToolbar() {
  const tool = (label, onclick, attrs = {}) => el("button", { onclick, ...attrs }, label);
  return el("div", { class: "toolbar" },
    tool("Delete", deleteSelected, { id: "delete", disabled: state.selected?.section ? null : true, title: "Delete the selected object or conveyor" }),
    el("span", { style: "flex: 1" }),
    // Zoom (#353): for a mouse without a wheel and for the keyboard; the wheel and a pinch do the same.
    el("button", { class: "icon-btn", id: "zoom-in", onclick: () => zoomDiagram(ZOOM_STEP), title: "Zoom in (+)", "aria-label": "Zoom in" },
      svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M12 5v14M5 12h14" }))),
    el("button", { class: "icon-btn", id: "zoom-out", onclick: () => zoomDiagram(1 / ZOOM_STEP), title: "Zoom out (−)", "aria-label": "Zoom out" },
      svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M5 12h14" }))),
    el("button", { class: "icon-btn", id: "zoom-fit", onclick: fitDiagram, title: "Fit the whole model (0)", "aria-label": "Fit the whole model" },
      svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" }))),
    el("span", { class: "toolbar-gap" }),
    // Arrows alone: the direction says which is which, and the tooltip names it.
    el("button", { class: "icon-btn", id: "undo", onclick: undo, disabled: state.undo.length ? null : true, title: "Undo (Ctrl+Z)", "aria-label": "Undo" },
      svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M9 14 4 9l5-5" }), svg("path", { d: "M4 9h10.5a5.5 5.5 0 0 1 0 11H11" }))),
    el("button", { class: "icon-btn", id: "redo", onclick: redo, disabled: state.redo.length ? null : true, title: "Redo (Ctrl+Shift+Z)", "aria-label": "Redo" },
      svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "m15 14 5-5-5-5" }), svg("path", { d: "M20 9H9.5a5.5 5.5 0 0 0 0 11H13" }))));
}

function diagram(tree) {
  const graph = graphOf(tree);
  fillLayout(graph);
  const layout = state.layout;
  const b = drag?.bounds || boundsOf(layout, graph);
  const select = (section, name) => e => {
    e.stopPropagation();
    if (drag?.moved) return;
    if (state.connect && !isConnection(section)) {
      if (!state.connect.from) { state.connect.from = name; return renderEditor(); }
      const { from, kind } = state.connect;
      state.connect = null;
      return connectObjects(from, name, kind);
    }
    state.selected = { section, name };
    openPanelOnDoubleClick(e);
    renderEditor();
  };
  const isSelected = (section, name) => state.selected?.section === section && state.selected?.name === name;
  const invalid = (section, name) => state.errors.some(e => e.change && e.change.startsWith(`${section}.${name}`));
  const changedObj = (section, name) => Object.keys(state.changes).some(k => k.startsWith(`${section}.${name}.`) || k === `${section}.${name}`);
  const v = state.zoom || fitBox(b);
  const root = svg("svg", {
    viewBox: `${v.x} ${v.y} ${v.w} ${v.h}`,
    role: "group", "aria-label": `Diagram of ${tree.name}. The arrow keys go from object to object, Enter selects, Delete deletes, and Shift with an arrow key moves an object.`,
    class: state.connect ? "connecting" : "",
    onkeydown: diagramKey,
    onfocusin: e => {
      const k = e.target.closest?.("[data-key]");
      if (!k) return;
      state.diagramFocus = k.dataset.key;
      showInView(+k.dataset.cx, +k.dataset.cy);
    },
    onpointerdown: diagramPointerDown,
    onwheel: diagramWheel,
  });
  // What the keyboard reaches (#257): objects and connections, as buttons.
  const keyed = [];
  const reachable = (node, section, name, label, [cx, cy]) => {
    for (const [k, v] of Object.entries({ tabindex: "-1", role: "button", "aria-label": label, "data-key": `${section}.${name}`,
      "data-section": section, "data-name": name, "data-cx": +cx.toFixed(3), "data-cy": +cy.toFixed(3) })) node.setAttribute(k, v);
    if (isSelected(section, name)) node.setAttribute("aria-pressed", "true");
    keyed.push(node);
    return node;
  };
  // The floor first, under everything (#219).
  const floor = artFloorSvg(layout.floor, b);
  if (floor) root.append(floor);
  // The floor plan image over the floor (#221), anchored at its top-left corner.
  const bg = layout.background;
  if (bg) root.append(svg("image", {
    class: "floor-plan", href: `${API}/projects/${encodeURIComponent(state.project)}/images/${encodeURIComponent(bg.image)}`,
    x: bg.at[0], y: bg.at[1], width: bg.width, height: bg.width * 10, preserveAspectRatio: "xMinYMin meet", opacity: bg.opacity,
  }));
  // Connection labels go on top of everything, so a parked vehicle or a
  // nearer object doesn't hide them; each takes the first spot along its line
  // that's clear of the drawings and of the labels placed before it.
  const labels = [];
  const taken = diagramObstacles(tree, graph, layout);
  for (const c of graph.conveyors) {
    const path = drawnPath(graph, layout, c, layout.paths[c.name]);
    // A belt's top is raised; the outline, arrow and click area follow it.
    const lift = c.queue ? 0 : BELT_TOP;
    const points = path.map(([x, z]) => `${+x.toFixed(3)},${+(z - lift).toFixed(3)}`).join(" ");
    const cls = invalid(c.section, c.name) ? "invalid" : isSelected(c.section, c.name) ? "selected" : "";
    // Conveyors are belts, queues lanes painted on the floor, transports a dashed
    // route, unless the layout draws them otherwise (#220).
    const strokes = connectionLook(c.section, layout.lines?.[c.name])[2];
    root.append(strokes
      ? artLineSvg(path, strokes)
      : svg("polyline", { points, fill: "none", stroke: "var(--accent)", "stroke-width": 0.14, "stroke-dasharray": "0.08 0.3", "stroke-linecap": "round" }));
    if (cls) root.append(svg("polyline", { points, fill: "none", class: cls, "vector-effect": "non-scaling-stroke", "stroke-linejoin": "round" }));
    // The way parts go: an arrow a little before the end.
    const last = path.slice(-2);
    const seg = Math.hypot(last[1][0] - last[0][0], last[1][1] - last[0][1]) || 1;
    const back = Math.min(0.6, seg / 2);
    const tip = [last[1][0] - (last[1][0] - last[0][0]) / seg * back, last[1][1] - (last[1][1] - last[0][1]) / seg * back - lift];
    const angle = Math.atan2(last[1][1] - last[0][1], last[1][0] - last[0][0]) * 180 / Math.PI;
    root.append(svg("polygon", { points: "-0.25,-0.28 0.2,0 -0.25,0.28", fill: c.transport ? "var(--accent)" : c.queue ? "#B98A12" : "#FFFFFF", "fill-opacity": c.queue ? 1 : 0.85, transform: `translate(${+tip[0].toFixed(3)},${+tip[1].toFixed(3)}) rotate(${+angle.toFixed(1)})` }));
    const what = `${c.transport ? "transport" : c.queue ? "queue" : "conveyor"} ${c.name}: ${c.from} → ${c.to}`;
    root.append(reachable(svg("polyline", { points, fill: "none", stroke: "transparent", "stroke-width": 1.4, class: "hit", onclick: select(c.section, c.name), "data-connection": c.name },
      svg("title", {}, what)), c.section, c.name, what, halfway(path, lift)));
    const node = tree[c.section][c.name];
    const text = (c.transport ? `${c.name} · ${fleetsOf(node).join(" or ")}, ${node.distance}`
      : c.queue ? `${c.name} · ${node.capacity ?? "∞"}` : c.name) + (changedObj(c.section, c.name) ? " •" : "");
    // Where no spot along it is clear (machines side by side on a short belt),
    // the label shows only while the connection is selected; its name is in
    // the line's tooltip.
    const spot = labelSpot(path, lift, labelSize(text, CONNECTION_LABEL), taken, isSelected(c.section, c.name));
    if (!spot) continue;
    const [x, y] = spot;
    labels.push(svg("text", { x: +x.toFixed(3), y: +y.toFixed(3), "text-anchor": "middle", "dominant-baseline": "middle", "font-size": CONNECTION_LABEL, class: "label", "data-label": c.name }, text));
  }
  // The selected transport's bends, to drag (#323).
  const road = state.selected?.section === "transports" ? state.selected.name : null;
  (layout.vias?.[road] || []).forEach(([x, z], i) => labels.push(svg("circle", {
    cx: x, cy: z, r: 0.35, class: "bend", "data-bend": i,
    onpointerdown: e => startDrag(e, root, road, {
      at: () => state.layout.vias[road][i],
      move: (nx, nz) => { state.layout.vias[road][i] = [nx, nz]; state.layoutChanged = true; },
      select: () => ({ section: "transports", name: road }),
    }),
  }, svg("title", {}, `${road}: a bend in its road (drag it)`))));
  // Objects back to front, so a nearer one's drawing goes over a farther one's.
  const names = [...graph.sources, ...graph.servers, ...graph.sinks].sort((m, n) => layout.positions[m][1] - layout.positions[n][1]);
  // Each fleet's vehicles parked where they start, as the animation shows them
  // before their first trip; clicking them opens the Vehicles definition.
  const parked = [];
  for (const [fleet, v] of Object.entries(tree.vehicles || {})) {
    if (!layout.positions[v?.home]) continue;
    const look = artFor("vehicles", layout.fleets?.[fleet]);
    const [sx, sz] = stopAt(graph, layout, v.home);
    const n = Math.min(Math.max(1, Math.floor(numberOf(v.count, tree)) || 1), 9);
    const g = svg("g", {
      class: "vehicles", "data-vehicles": fleet, "data-model": look.kind,
      onclick: e => {
        e.stopPropagation();
        if (drag?.moved || state.connect) return;
        state.selected = { definition: "vehicles" };
        openPanelOnDoubleClick(e);
        renderEditor();
      },
    }, svg("title", {}, `${fleet}: ${v.count ?? 1} × ${look.art.label.toLowerCase()}, starting at ${v.home}`));
    for (let i = n - 1; i >= 0; i--) {
      const [dx, dz] = parkOffset(look, i, n);
      g.append(artSvg(look, sx + dx, sz + dz, "var(--object)"));
    }
    parked.push([sz, g]);
  }
  parked.sort((m, n) => m[0] - n[0]);
  for (const name of names) {
    while (parked.length && parked[0][0] <= layout.positions[name][1]) root.append(parked.shift()[1]);
    const section = sectionIn(graph, name);
    const [x, z] = layout.positions[name];
    const look = lookOf(graph, layout, name);
    const box = artBox(look, x, z);
    const fill = section === "servers" ? "var(--busy)" : "var(--object)";
    const from = state.connect?.from === name;
    const cls = from ? "selected" : invalid(section, name) ? "invalid" : isSelected(section, name) ? "selected" : "";
    // Selection, errors and drop targets show as a ring around the drawing; a
    // transparent box over it takes the clicks and drags.
    const node = svg("g", { class: ["node", cls, isSelected(section, name) ? "current" : ""].filter(Boolean).join(" ") },
      svg("rect", { x: box.x - 0.25, y: box.y - 0.25, width: box.w + 0.5, height: box.h + 0.5, rx: 0.4, class: "halo", "vector-effect": "non-scaling-stroke" }),
      // Where the resources it needs are drawn as people, they are its crew.
      artSvg(look, x, z, fill, !(section === "servers" && Object.keys(tree.servers[name]?.needs || {}).length
        && Object.keys(tree.servers[name].needs).every(r => layout.crews?.[r]))),
      reachable(svg("rect", {
        x: box.x, y: box.y, width: box.w, height: box.h, rx: 0.2, fill: "transparent",
        class: "hit object", "data-object": name, "data-model": look.kind, "data-at": `${x},${z}`,
        onclick: select(section, name),
        onpointerdown: e => startDrag(e, root, name),
      }, svg("title", {}, `${section.slice(0, -1)} ${name}`)), section, name, `${section.slice(0, -1)} ${name}`, [box.x + box.w / 2, box.y + box.h / 2]));
    // The handle to drag a connection from: parts leave sources and servers, not sinks.
    if (section !== "sinks" && !state.connect) node.append(svg("circle", {
      cx: box.x + box.w, cy: box.y + box.h / 2, r: 0.28, class: "handle", "vector-effect": "non-scaling-stroke", "data-handle": name,
      onpointerdown: e => startConnectDrag(e, name),
    }, svg("title", {}, `Drag to connect ${name} to the next object`)));
    root.append(node);
    // Its name above it, drawn with the labels on top, so a nearer object doesn't cover it.
    labels.unshift(svg("text", { x: box.x + box.w / 2, y: box.y - 0.35, "text-anchor": "middle", "font-size": OBJECT_LABEL, class: "label", "data-label": name },
      objectLabel(tree, graph, layout, name) + (changedObj(section, name) ? " •" : "")));
  }
  for (const [, g] of parked) root.append(g);
  // Resources drawn as people, where they wait while free: drag them to move
  // that spot; clicking them opens the Resources definition.
  for (const [r, crew] of Object.entries(layout.crews || {})) {
    if (!tree.resources?.[r]) continue;
    const look = artFor("resources", crew.model);
    const n = Math.min(Math.max(1, Math.floor(maxCapacity(tree.resources[r].capacity, tree))), MAX_CREW);
    const g = svg("g", {
      class: "crew", "data-crew": r, "data-model": look.kind,
      onclick: e => {
        e.stopPropagation();
        if (drag?.moved || state.connect) return;
        state.selected = { definition: "resources" };
        openPanelOnDoubleClick(e);
        renderEditor();
      },
      onpointerdown: e => startDrag(e, root, r, {
        at: () => state.layout.crews[r].at,
        move: (x, z) => { state.layout.crews[r].at = [x, z]; state.layoutChanged = true; },
        select: () => ({ definition: "resources" }),
      }),
    }, svg("title", {}, `${r}: ${n} × ${look.art.label.toLowerCase()}, where they wait`));
    crewSpots(crew.at, n).reverse().forEach(([x, z]) => g.append(artSvg(look, x, z, "var(--object)")));
    root.append(g, svg("text", { x: crew.at[0], y: crew.at[1] - 1.5, "text-anchor": "middle", "font-size": 0.6 }, r));
  }
  root.append(...labels);
  // One of them is in the Tab order: the one last focused, else the selection, else the
  // first in reading order (top to bottom, left to right). The arrow keys go to the others.
  const first = keyed.find(k => k.dataset.key === state.diagramFocus)
    || keyed.find(k => k.getAttribute("aria-pressed"))
    || [...keyed].sort((p, q) => (+p.dataset.cy - +q.dataset.cy) || (+p.dataset.cx - +q.dataset.cx))[0];
  first?.setAttribute("tabindex", "0");
  return root;
}

/** The point halfway along a path, raised by `lift`: where a connection's focus goes from. */
function halfway(path, lift = 0) {
  let left = pathLength(path) / 2;
  for (let i = 1; i < path.length; i++) {
    const [[x0, z0], [x1, z1]] = [path[i - 1], path[i]];
    const seg = Math.hypot(x1 - x0, z1 - z0);
    if (seg >= left && seg > 0) return [x0 + (x1 - x0) * left / seg, z0 + (z1 - z0) * left / seg - lift];
    left -= seg;
  }
  const [x, z] = path[path.length - 1];
  return [x, z - lift];
}

const ARROWS = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] };

/** How far Shift and an arrow key move an object: the grid a drag snaps to. */
const GRID_STEP = 0.5;

/** The diagram from the keyboard (#257), on an object or connection with the focus: the
 *  arrow keys go to the nearest one that way, Enter or Space does what a click does,
 *  Delete deletes it, and Shift with an arrow key moves an object a grid step. */
function diagramKey(e) {
  const zoom = !e.ctrlKey && !e.metaKey && !e.altKey && ZOOM_KEYS[e.key];
  if (zoom) { e.preventDefault(); return zoom(); }
  const at = e.target.closest?.("[data-key]");
  if (!at || e.ctrlKey || e.metaKey || e.altKey) return;
  const { section, name } = at.dataset;
  const arrow = ARROWS[e.key];
  if (arrow && e.shiftKey) {
    if (isConnection(section) || state.connect) return;
    e.preventDefault();
    const [x, z] = state.layout.positions[name];
    batch(() => {
      moveObject(name, x + arrow[0] * GRID_STEP, z + arrow[1] * GRID_STEP);
      state.selected = { section, name };
    });
  } else if (arrow) {
    e.preventDefault();
    const [cx, cy] = [+at.dataset.cx, +at.dataset.cy];
    let best = null, score = Infinity;
    for (const k of at.ownerSVGElement.querySelectorAll("[data-key]")) {
      if (k === at) continue;
      const dx = +k.dataset.cx - cx, dy = +k.dataset.cy - cy;
      const ahead = dx * arrow[0] + dy * arrow[1], aside = Math.abs(dx * arrow[1] - dy * arrow[0]);
      if (ahead <= 0.01) continue;
      // Nearer ahead counts, straying sideways counts more.
      const s = ahead + 2 * aside;
      if (s < score) { best = k; score = s; }
    }
    best?.focus({ preventScroll: false });
  } else if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    at.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    if (!state.connect && state.panelClosed) setPanel(true);
  } else if (e.key === "Delete" || e.key === "Backspace") {
    if (state.connect) return;
    e.preventDefault();
    state.selected = { section, name };
    deleteSelected();
  }
}

const OBJECT_LABEL = 0.7, CONNECTION_LABEL = 0.6;

/** An object's name as the diagram shows it, with ×N for several units drawn as one. */
function objectLabel(tree, graph, layout, name) {
  const section = sectionIn(graph, name);
  const capacity = section === "servers" ? maxCapacity(tree.servers[name]?.capacity, tree) : 1;
  return name + (capacity > 1 && !lookOf(graph, layout, name).units ? ` ×${capacity}` : "");
}

/** A label's width and height, in diagram units, estimated from its length. */
const labelSize = (text, size) => [text.length * size * 0.56 + 0.2, size * 1.2];

/** Boxes [x0, y0, x1, y1] a connection's label should stay clear of: the
 *  objects with their names above them, parked vehicles and people. */
function diagramObstacles(tree, graph, layout) {
  const boxes = [];
  const add = b => boxes.push([b.x, b.y, b.x + b.w, b.y + b.h]);
  for (const name of [...graph.sources, ...graph.servers, ...graph.sinks]) {
    const [x, z] = layout.positions[name];
    const box = artBox(lookOf(graph, layout, name), x, z);
    add(box);
    const [w, h] = labelSize(objectLabel(tree, graph, layout, name) + " •", OBJECT_LABEL);
    boxes.push([box.x + box.w / 2 - w / 2, box.y - 0.35 - h, box.x + box.w / 2 + w / 2, box.y - 0.1]);
  }
  for (const [fleet, v] of Object.entries(tree.vehicles || {})) {
    if (!layout.positions[v?.home]) continue;
    const look = artFor("vehicles", layout.fleets?.[fleet]);
    const [sx, sz] = stopAt(graph, layout, v.home);
    const n = Math.min(Math.max(1, Math.floor(numberOf(v.count, tree)) || 1), 9);
    for (let i = 0; i < n; i++) {
      const [dx, dz] = parkOffset(look, i, n);
      add(artBox(look, sx + dx, sz + dz));
    }
  }
  for (const [r, crew] of Object.entries(layout.crews || {})) {
    if (!tree.resources?.[r]) continue;
    const look = artFor("resources", crew.model);
    const n = Math.min(Math.max(1, Math.floor(maxCapacity(tree.resources[r].capacity, tree))), MAX_CREW);
    for (const [x, z] of crewSpots(crew.at, n)) add(artBox(look, x, z));
    const [w, h] = labelSize(r, 0.6);
    boxes.push([crew.at[0] - w / 2, crew.at[1] - 1.5 - h, crew.at[0] + w / 2, crew.at[1] - 1.3]);
  }
  return boxes;
}

/** Where a connection's label goes: the first spot along its line, longest
 *  stretch first and from its middle out, that's clear of `taken`. None is
 *  clear: null, or with `anyway` the one that overlaps it least. The spot is
 *  the label's center; its box joins `taken`. */
function labelSpot(path, lift, [w, h], taken, anyway = false) {
  const segments = path.slice(1).map((p, i) => [path[i], p]).sort((a, b) =>
    Math.hypot(b[1][0] - b[0][0], b[1][1] - b[0][1]) - Math.hypot(a[1][0] - a[0][0], a[1][1] - a[0][1]));
  const rings = [[], [], []];
  for (const [a, z] of segments) {
    const [dx, dz] = [z[0] - a[0], z[1] - a[1]];
    const len = Math.hypot(dx, dz) || 1;
    // The normal on the upper side (on the left of an upright stretch going
    // down, the right going up, so two lines running opposite ways, as in a
    // loop, keep their labels apart), and how far the label's center must be
    // from the line for its box to clear it.
    let [nx, nz] = [dz / len, -dx / len];
    if (nz > 0 || (nz === 0 && nx * dz > 0)) [nx, nz] = [-nx, -nz];
    const away = 0.35 + Math.abs(nx) * w / 2 + Math.abs(nz) * h / 2;
    // Right beside the line, all along it, before a line's height farther out, then two.
    for (const [ring, list] of rings.entries()) {
      const d = away + ring * h;
      for (const t of [0.5, 0.35, 0.65, 0.2, 0.8, 0.1, 0.9]) {
        const [px, pz] = [a[0] + dx * t, a[1] + dz * t - lift];
        list.push([px + nx * d, pz + nz * d], [px - nx * d, pz - nz * d]);
      }
    }
  }
  const spots = rings.flat();
  const boxOf = ([x, y]) => [x - w / 2, y - h / 2, x + w / 2, y + h / 2];
  const overlap = b => taken.reduce((sum, o) =>
    sum + Math.max(0, Math.min(b[2], o[2]) - Math.max(b[0], o[0])) * Math.max(0, Math.min(b[3], o[3]) - Math.max(b[1], o[1])), 0);
  let spot = spots[0], least = Infinity;
  for (const s of spots) {
    const o = overlap(boxOf(s));
    if (o < least) [spot, least] = [s, o];
    if (o === 0) break;
  }
  if (least > 0 && !anyway) return null;
  taken.push(boxOf(spot));
  return spot;
}
