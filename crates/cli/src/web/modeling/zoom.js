"use strict";
// The diagram's zoom and pan (#353).

/** The diagram's zoom: the part of the plan in view, in meters ({ x, y, w, h }), or null to fit the whole model.
 *  The viewer's, not the model's: never saved in the layout. */
state.zoom = null;

const ZOOM_STEP = 1.25;
/** The narrowest view, in meters, and the widest, in widths of the whole model. */
const ZOOM_IN_MOST = 3, ZOOM_OUT_MOST = 4;
const ZOOM_KEYS = { "+": () => zoomDiagram(ZOOM_STEP), "=": () => zoomDiagram(ZOOM_STEP), "-": () => zoomDiagram(1 / ZOOM_STEP), "0": () => fitDiagram() };

/** The view that shows the whole model, with a margin. */
const fitBox = b => ({ x: b.minX - 2, y: b.minZ - 1, w: b.maxX - b.minX + 4, h: b.maxZ - b.minZ + 2 });
const diagramSvg = () => document.querySelector(".diagram > svg");

function setView(v) {
  const whole = fitBox(boundsOf(state.layout, graphOf(currentTree())));
  // The middle of the view stays over the model, so the floor (#219) is always under it.
  if (v) {
    const clamp = (c, lo, size) => Math.min(lo + size, Math.max(lo, c));
    v = { ...v, x: clamp(v.x + v.w / 2, whole.x, whole.w) - v.w / 2, y: clamp(v.y + v.h / 2, whole.y, whole.h) - v.h / 2 };
  }
  state.zoom = v;
  const s = diagramSvg();
  const box = v || whole;
  // Straight on the drawing, without drawing it again: a pinch moves it many times a second.
  s?.setAttribute("viewBox", `${box.x} ${box.y} ${box.w} ${box.h}`);
}

function fitDiagram() { setView(null); }

/** Zooms by `factor` (above 1 nearer), keeping the plan under the point (clientX, clientY)
 *  where it is on the screen; the middle of the diagram by default. */
function zoomDiagram(factor, clientX, clientY) {
  const s = diagramSvg();
  if (!s) return;
  const vb = s.viewBox.baseVal;
  const whole = fitBox(boundsOf(state.layout, graphOf(currentTree()))).w;
  const w = Math.min(whole * ZOOM_OUT_MOST, Math.max(ZOOM_IN_MOST, vb.width / factor));
  const f = vb.width / w;
  if (clientX === undefined) {
    const r = s.getBoundingClientRect();
    [clientX, clientY] = [r.left + r.width / 2, r.top + r.height / 2];
  }
  const pt = s.createSVGPoint();
  pt.x = clientX; pt.y = clientY;
  const p = pt.matrixTransform(s.getScreenCTM().inverse());
  setView({ x: p.x - (p.x - vb.x) / f, y: p.y - (p.y - vb.y) / f, w, h: vb.height / f });
}

/** Moves the plan by (dx, dy) screen pixels. */
function panDiagram(dx, dy) {
  const s = diagramSvg();
  const k = s?.getScreenCTM()?.a;
  if (!k) return;
  const vb = s.viewBox.baseVal;
  setView({ x: vb.x - dx / k, y: vb.y - dy / k, w: vb.width, h: vb.height });
}

/** Brings a point of the plan into view, when zoomed in and the keyboard goes there. */
function showInView(x, y) {
  const v = state.zoom;
  if (!v || (x > v.x + 1 && x < v.x + v.w - 1 && y > v.y + 1 && y < v.y + v.h - 1)) return;
  setView({ ...v, x: x - v.w / 2, y: y - v.h / 2 });
}

function diagramWheel(e) {
  e.preventDefault();
  const px = e.deltaY * (e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1);
  // A trackpad's pinch comes as the wheel with Ctrl, in small steps.
  zoomDiagram(Math.exp(-Math.max(-300, Math.min(300, px)) * (e.ctrlKey ? 0.01 : 0.0015)), e.clientX, e.clientY);
}

/** The fingers or the mouse button down on the diagram: [x, y] by pointer. One on an empty
 *  spot pans; two pinch. One on an object or a connection's end is that object's drag. */
const touching = new Map();
let panning = null;

function diagramPointerDown(e) {
  if (e.pointerType === "mouse" && e.button !== 0) return;
  // A first finger or a mouse press starts afresh, in case a lift was never seen.
  if (e.isPrimary) touching.clear();
  touching.set(e.pointerId, [e.clientX, e.clientY]);
  if (touching.size === 1) {
    // An object's own handler ran first and started its drag; a connection's end stops here.
    panning = drag ? null : { moved: false };
    window.addEventListener("pointermove", diagramPointerMove);
    window.addEventListener("pointerup", diagramPointerUp);
    window.addEventListener("pointercancel", diagramPointerUp);
  } else {
    panning = { moved: true };
    if (drag) drag.pinched = true;
  }
}

function diagramPointerMove(e) {
  const before = touching.get(e.pointerId);
  if (!before) return;
  if (touching.size >= 2) {
    const other = [...touching].find(([id]) => id !== e.pointerId)[1];
    const d0 = Math.hypot(before[0] - other[0], before[1] - other[1]);
    const d1 = Math.hypot(e.clientX - other[0], e.clientY - other[1]);
    const [mx, my] = [(e.clientX + other[0]) / 2, (e.clientY + other[1]) / 2];
    // The middle between the fingers moves too: pan by half this finger's move, then zoom there.
    panDiagram((e.clientX - before[0]) / 2, (e.clientY - before[1]) / 2);
    if (d0 > 0 && d1 > 0) zoomDiagram(d1 / d0, mx, my);
  } else if (panning) {
    if (!panning.moved && Math.hypot(e.clientX - before[0], e.clientY - before[1]) < 4) return;
    panning.moved = true;
    panDiagram(e.clientX - before[0], e.clientY - before[1]);
  } else return;
  touching.set(e.pointerId, [e.clientX, e.clientY]);
}

function diagramPointerUp(e) {
  touching.delete(e.pointerId);
  if (touching.size) return;
  window.removeEventListener("pointermove", diagramPointerMove);
  window.removeEventListener("pointerup", diagramPointerUp);
  window.removeEventListener("pointercancel", diagramPointerUp);
  panning = null;
}
