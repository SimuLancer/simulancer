"use strict";
// Dragging: new objects from the Components panel, objects on the diagram, and connections between them.

/** What can be added to the model, and the ways to connect objects. */
function componentsPanel() {
  const ready = Boolean(state.baseTree);
  // Adding works from any tab: it switches to the model's diagram. On a phone the
  // panel covers the diagram, so it closes (for now, not remembered).
  const onModel = f => () => {
    if (matchMedia("(max-width: 760px)").matches) state.side = null;
    if (state.tab !== "model") { state.tab = "model"; render(); }
    f();
  };
  const item = (id, name, about, onclick, extra = {}, term = null) => el("button", { id, class: "component", onclick, disabled: ready ? null : true, title: about, ...extra },
    el("b", {}, name), el("span", {}, about), term ? el("span", { class: "term" }, term) : null);
  // An object can be clicked (it goes beyond the others) or dragged onto the diagram.
  const add = (section, id, name, about) => item(id, name, about,
    e => { if (addDrag?.dropped) return; onModel(() => addObject(section))(e); },
    { "data-add": section, onpointerdown: e => startAddDrag(e, section, name) }, otherTerm(section));
  const connect = (kind, id, name, about) => {
    const on = state.connect?.kind === kind;
    return item(id, on ? `${name}: connecting… (Esc)` : name, about,
      e => onModel(() => {
        state.connect = on ? null : { from: null, kind };
        renderEditor();
        // From the keyboard, on to the diagram, where Enter picks the objects.
        if (e.detail === 0 && state.connect) document.querySelector(".diagram [data-key][tabindex='0']")?.focus();
      })(),
      { class: on ? "component on" : "component", "aria-pressed": String(on) }, otherTerm(kind));
  };
  return [
    el("h2", {}, "Components"),
    el("h3", {}, "Add"),
    add("sources", "add-source", "Source", say("Where parts come from")),
    add("servers", "add-server", "Server", say("A machine or station that works on parts")),
    add("sinks", "add-sink", "Sink", say("Where parts leave")),
    el("p", { class: "hint" }, "Drag one onto the diagram, or click to add it next to the others."),
    el("h3", {}, "Connect"),
    connect("conveyors", "connect", "Conveyor", say("Parts travel along it")),
    connect("queues", "connect-queue", "Queue", say("Parts wait in line, no travel time")),
    connect("transports", "connect-transport", "Transport", say("Vehicles carry parts between them")),
    el("p", { class: "hint" }, "To connect, drag from the dot on an object's right edge to the next object. Or click a kind, then an object and the next one."),
  ];
}

/** Dragging a new object from the Components panel onto the diagram. */
let addDrag = null;

function startAddDrag(e, section, label) {
  if (e.button !== 0 || e.currentTarget.disabled) return;
  const narrow = matchMedia("(max-width: 760px)").matches;
  const side = document.getElementById("side");
  const start = [e.clientX, e.clientY];
  let ghost = null, target = null;
  addDrag = { section, moved: false, dropped: false };
  const over = ev => document.elementFromPoint(ev.clientX, ev.clientY)?.closest(".diagram > svg") || null;
  const place = ev => { ghost.style.left = `${ev.clientX}px`; ghost.style.top = `${ev.clientY}px`; };
  const mark = svgEl => {
    if (svgEl === target) return;
    target?.parentElement.classList.remove("drop-target");
    svgEl?.parentElement.classList.add("drop-target");
    target = svgEl;
  };
  const begin = () => {
    addDrag.moved = true;
    if (state.tab !== "model") { state.tab = "model"; render(); }
    // On a phone the panel covers the diagram: get it out of the way while dragging.
    if (narrow) side.hidden = true;
    const svgEl = document.querySelector(".diagram > svg");
    const scale = Math.max(12, svgEl?.getScreenCTM()?.a || 25);
    const look = artFor(section);
    const box = artBox(look, 0, 0);
    ghost = el("div", { class: "add-ghost", "aria-hidden": "true", style: `transform: translate(${box.x * scale}px, ${box.y * scale}px)` },
      svg("svg", { width: box.w * scale, height: box.h * scale, viewBox: `${box.x} ${box.y} ${box.w} ${box.h}` },
        artSvg(look, 0, 0, section === "servers" ? "var(--busy)" : "var(--object)")),
      el("span", {}, label));
    document.body.append(ghost);
  };
  const finish = ev => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cancel);
    document.removeEventListener("keydown", esc, true);
    ghost?.remove();
    mark(null);
    const svgEl = ev && addDrag.moved ? over(ev) : null;
    if (addDrag.moved) {
      addDrag.dropped = true; // the click that may follow isn't an "add"
      if (narrow) { if (svgEl) { state.side = null; renderSide(); } else side.hidden = false; }
    }
    if (svgEl) {
      const pt = svgEl.createSVGPoint();
      pt.x = ev.clientX; pt.y = ev.clientY;
      const p = pt.matrixTransform(svgEl.getScreenCTM().inverse());
      const snap = v => Math.round(v * 2) / 2;
      addObject(section, [snap(p.x), snap(p.y)]);
    }
    setTimeout(() => { addDrag = null; }, 0);
  };
  const move = ev => {
    if (!addDrag.moved) {
      if (Math.hypot(ev.clientX - start[0], ev.clientY - start[1]) < 5) return;
      begin();
    }
    place(ev);
    mark(over(ev));
  };
  const up = ev => finish(ev);
  const cancel = () => finish(null);
  const esc = ev => { if (ev.key === "Escape") { ev.stopPropagation(); finish(null); } };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", cancel);
  document.addEventListener("keydown", esc, true);
}

let drag = null;

/** Dragging an object: moves it on a 0.5 m grid; its conveyors follow. */
/** Drags an object (or, with `how`, something else the diagram places:
 *  `at()` is where it is, `move(x, z)` moves it, `select()` what to select
 *  after). */
function startDrag(e, root, name, how = {
  at: () => state.layout.positions[name],
  move: (x, z) => moveObject(name, x, z),
  select: () => ({ section: sectionOf(currentTree(), name), name }),
}) {
  if (state.connect || e.button !== 0) return;
  const toModel = ev => {
    const pt = root.createSVGPoint();
    pt.x = ev.clientX; pt.y = ev.clientY;
    return pt.matrixTransform(root.getScreenCTM().inverse());
  };
  const start = toModel(e);
  const [x0, z0] = how.at();
  drag = { name, moved: false, before: snapshot(), bounds: boundsOf(state.layout, graphOf(currentTree())) };
  const move = ev => {
    // A second finger zooms (#353): the object stays where it got to.
    if (ev.pointerId !== e.pointerId || drag.pinched) return;
    const p = toModel(ev);
    const snap = v => Math.round(v * 2) / 2;
    const [x, z] = [snap(x0 + p.x - start.x), snap(z0 + p.y - start.y)];
    const [cx, cz] = how.at();
    if (x === cx && z === cz) return;
    if (!drag.moved) { drag.moved = true; state.batching = true; }
    how.move(x, z);
    const old = document.querySelector(".diagram > svg");
    if (old) {
      const fresh = diagram(currentTree());
      old.replaceWith(fresh);
      root = fresh;
    }
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    const moved = drag.moved;
    if (moved) {
      state.batching = false;
      state.undo.push(drag.before);
      state.redo = [];
      state.selected = how.select();
      scheduleCheck();
    }
    // Let the click that follows a drag see `moved`, then forget the drag.
    setTimeout(() => { drag = null; if (moved) renderEditor(); }, 0);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

/** The ways to connect two objects: [section, name, what it is]. */
const CONNECT_KINDS = [
  ["conveyors", "Conveyor", () => say("Parts travel along it")],
  ["queues", "Queue", () => say("Parts wait in line, no travel time")],
  ["transports", "Transport", () => say("Vehicles carry parts between them")],
];

/** Dragging from an object's handle to the next object, then choosing how they connect. */
function startConnectDrag(e, from) {
  if (e.button !== 0) return;
  e.stopPropagation();
  e.preventDefault();
  closeConnectMenu();
  const [x0, z0] = state.layout.positions[from];
  const start = [e.clientX, e.clientY];
  let line = null, moved = false;
  const current = () => document.querySelector(".diagram > svg");
  const toModel = (s, ev) => {
    const pt = s.createSVGPoint();
    pt.x = ev.clientX; pt.y = ev.clientY;
    return pt.matrixTransform(s.getScreenCTM().inverse());
  };
  // Parts go from a source or server to a server or sink.
  const targetAt = ev => {
    const name = document.elementFromPoint(ev.clientX, ev.clientY)?.closest("[data-object]")?.dataset.object;
    return name && name !== from && sectionOf(currentTree(), name) !== "sources" ? name : null;
  };
  const mark = name => {
    for (const r of document.querySelectorAll(".diagram .target")) r.classList.remove("target");
    if (name) document.querySelector(`.diagram [data-object="${CSS.escape(name)}"]`)?.parentElement.classList.add("target");
  };
  const finish = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", finish);
    document.removeEventListener("keydown", esc, true);
    line?.remove();
    mark(null);
  };
  const move = ev => {
    if (!moved && Math.hypot(ev.clientX - start[0], ev.clientY - start[1]) < 4) return;
    moved = true;
    const s = current();
    if (!s) return;
    // A check may redraw the diagram while dragging: the preview goes on the current one.
    if (!line?.isConnected) {
      const box = artBox(lookOf(graphOf(currentTree()), state.layout, from), x0, z0);
      line = svg("line", { x1: box.x + box.w, y1: box.y + box.h / 2, class: "connect-preview", "vector-effect": "non-scaling-stroke" });
      s.append(line);
    }
    const target = targetAt(ev);
    const [x, z] = target ? state.layout.positions[target] : (p => [p.x, p.y])(toModel(s, ev));
    line.setAttribute("x2", x);
    line.setAttribute("y2", z);
    mark(target);
  };
  const up = ev => {
    const target = moved ? targetAt(ev) : null;
    finish();
    if (target) openConnectMenu(from, target, ev.clientX, ev.clientY);
  };
  const esc = ev => { if (ev.key === "Escape") { ev.stopPropagation(); finish(); } };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", finish);
  document.addEventListener("keydown", esc, true);
}

/** The menu where a dragged connection was dropped: conveyor, queue or transport. */
let connectMenu = null;

function closeConnectMenu() {
  if (!connectMenu) return;
  connectMenu.cleanup();
  connectMenu.node.remove();
  connectMenu = null;
}

function openConnectMenu(from, to, x, y) {
  const fleets = Object.keys(currentTree().vehicles || {}).length;
  const choose = kind => () => {
    closeConnectMenu();
    const tree = currentTree();
    if (sectionOf(tree, from) && sectionOf(tree, to)) connectObjects(from, to, kind);
  };
  const node = el("div", { class: "connect-menu", role: "menu", "aria-label": `Connect ${from} to ${to}` },
    el("div", { class: "title" }, `${from} → ${to}`),
    CONNECT_KINDS.map(([kind, name, about]) => {
      const off = kind === "transports" && !fleets;
      return el("button", { role: "menuitem", class: "component", "data-kind": kind, onclick: choose(kind), disabled: off || null },
        el("b", {}, name), el("span", {}, off ? "Add vehicles first (Definitions → Vehicles)" : about()));
    }));
  node.style.left = `${x}px`;
  node.style.top = `${y}px`;
  document.body.append(node);
  // Keep it on the screen.
  const r = node.getBoundingClientRect();
  if (r.right > innerWidth - 8) node.style.left = `${Math.max(8, innerWidth - 8 - r.width)}px`;
  if (r.bottom > innerHeight - 8) node.style.top = `${Math.max(8, innerHeight - 8 - r.height)}px`;
  const outside = ev => { if (!node.contains(ev.target)) closeConnectMenu(); };
  const esc = ev => { if (ev.key === "Escape") { ev.stopPropagation(); closeConnectMenu(); } };
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("keydown", esc, true);
  connectMenu = { node, cleanup: () => {
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("keydown", esc, true);
  } };
  node.querySelector("button").focus();
}
