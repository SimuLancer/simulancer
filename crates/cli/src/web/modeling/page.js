"use strict";
// The page around the diagram: the bar on the left, the actions above, the panel on the right.

function render() {
  const main = document.getElementById("main");
  if (!state.detail) return;
  const results = state.tab === "results" && state.run;
  // The model's name is in the top bar, and it's renamed and described on the projects page:
  // the diagram takes the whole body. A run's report keeps a title, to say which run it is.
  main.classList.toggle("canvas", !results);
  main.replaceChildren(...[
    results ? el("div", { class: "head" },
      el("div", { class: "titles" },
        el("h2", {}, state.run.label),
        el("p", {}, `Run of ${runDate(state.run)}`)),
      // A run's report stays open until it's closed (or the model is picked): hiding the side
      // panel doesn't close it, so a report can be read at full width.
      el("button", { id: "close-run", class: "close-run", onclick: closeRun, title: "Close the report and go back to the model (Esc)" },
        svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M6 6l12 12M18 6 6 18" })), "Back to the model"),
    ) : null,
    el("div", { id: "content" }),
  ].filter(Boolean));
  if (results) {
    renderProperties();
    runResults(document.getElementById("content"), state.run, state.view, v => { state.view = v; render(); });
  } else {
    renderEditor();
  }
}

function renderEditor() {
  // Redrawing the side bar keeps the focus on the same button.
  const sideFocus = document.activeElement?.closest?.("#side") && document.activeElement.id;
  renderSide();
  if (sideFocus) document.getElementById(sideFocus)?.focus({ preventScroll: true });
  // Before the diagram: the panel may fall back to the experiment when the selection is gone.
  renderProperties();
  const content = document.getElementById("content");
  if (!content || state.tab !== "model") return;
  if (!state.baseTree) {
    content.replaceChildren(statusBox());
    return;
  }
  const tree = currentTree();
  const general = state.errors.filter(e => !e.change);
  // Redrawing replaces the diagram: the focus stays on the same object or connection.
  const focused = document.activeElement?.closest?.(".diagram [data-key]")?.dataset.key;
  content.replaceChildren(...[
    actionsBar(),
    state.offer ? offerForm() : null,
    statusBox(general),
    // What the model alone says will go wrong when it runs (a server more parts reach than it takes).
    state.warnings?.length && !general.length
      ? el("div", { class: "status warn", role: "note" }, ...state.warnings.map(w => el("div", {}, ...withCode(say(w)))))
      : null,
    // Down to the bottom of the window. While connecting, a line says what to click next.
    el("div", { class: "card diagram" }, diagramToolbar(), diagram(tree),
      state.connect ? el("p", { class: "hint" }, state.connect.from
        ? say(`Now click where parts go from ${state.connect.from} (or press Enter on it).`) : say("Click the object parts come from (or press Enter on it).")) : null),
  ].filter(Boolean));
  if (focused) {
    const again = content.querySelector(`.diagram [data-key="${CSS.escape(focused)}"]`) || content.querySelector(".diagram [data-key][tabindex='0']");
    again?.focus({ preventScroll: true });
  }
}

/** The properties panel, docked on the right like an editor's secondary side bar: shown on the
 *  Model tab unless closed, with its title and a close button on top. */
function renderProperties() {
  const aside = document.getElementById("properties");
  const toggle = document.getElementById("panel-toggle");
  const model = state.tab === "model" && !!state.baseTree;
  toggle.disabled = !model;
  toggle.setAttribute("aria-expanded", String(model && !state.panelClosed));
  aside.hidden = !model || state.panelClosed;
  if (aside.hidden) return aside.replaceChildren();
  const drawn = JSON.stringify(state.selected);
  if (PLACE.typing && PLACE.typing === document.activeElement && PLACE.drawn === drawn) { PLACE.waiting = true; return; }
  Object.assign(PLACE, { typing: null, waiting: false, drawn });
  const back = keepPlace(aside);
  aside.replaceChildren(
    el("div", { class: "pane-head" },
      el("h2", {}, "Properties"),
      el("button", { id: "panel-close", class: "pane-action", onclick: () => setPanel(false), title: "Close the properties panel (double-click an object to bring it back)", "aria-label": "Close the properties panel" },
        svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: "M6 6l12 12M18 6 6 18" })))),
    el("div", { class: "panel" }, panel(currentTree()), documentedIn()));
  unshownProblems(aside);
  back();
}

/** What's wrong with what's selected and no field of the panel says goes on top. */
function unshownProblems(aside) {
  const sections = { "part-types": "entities", data: "tables" };
  const { section, name, definition } = state.selected || {};
  const at = definition ? sections[definition] || definition : `${section}.${name}`;
  const shown = new Set([...aside.querySelectorAll(".message")].map(m => m.textContent));
  const left = state.errors.filter(e => isAt(e, at) && !shown.has(e.message));
  if (left.length) aside.querySelector(".panel").prepend(el("div", { class: "status" }, ...left.map(e => el("div", {}, ...withCode(e.message)))));
}

/** The panel is drawn again after each edit and each check. The field being typed in is left
 *  alone until it's entered (`typing`, with a redraw `waiting`), and the focus stays on the same
 *  control, or on the one it was going to (`next`). `drawn` is the selection the panel shows. */
const PLACE = { typing: null, waiting: false, next: null, drawn: null };
const CONTROLS = "input, select, textarea, button, summary, a[href]";

/** A control of the page (`all`: which kind), told apart in a way that survives a redraw: the
 *  function it gives finds it again. `sure` is false when it can't be told from others that
 *  came or went. */
function placeOf(node, all = CONTROLS) {
  // A section's title also says what's in it, which the edit may have changed.
  const text = n => n.matches("summary") ? n.firstChild?.textContent : n.matches("button, a") ? n.textContent : "";
  const key = n => n.id || n.dataset.key || [n.tagName, n.type, n.getAttribute("aria-label"), JSON.stringify(n.dataset), text(n)].join("|");
  const part = document.getElementById(node.closest("#properties, #side, #main")?.id);
  const wanted = key(node);
  const same = () => [...part.querySelectorAll(all)].filter(n => key(n) === wanted);
  const before = same(), nth = before.indexOf(node);
  const find = () => same()[nth];
  find.sure = () => same().length === before.length;
  return find;
}

/** Remembers which control has the focus, or is getting it; the function it gives puts it back. */
function keepPlace(aside) {
  const active = document.activeElement;
  const next = PLACE.next;
  if (next) return () => setTimeout(() => {
    const node = next.find();
    node?.focus({ preventScroll: next.click });
    if (!next.click) node?.select?.();
  });
  if (!aside.contains(active)) return () => {};
  const find = placeOf(active);
  const [start, end] = active.matches("input, textarea") ? [active.selectionStart, active.selectionEnd] : [null, null];
  return () => {
    const node = find();
    node?.focus({ preventScroll: true });
    if (start !== null) node?.setSelectionRange?.(start, end);
  };
}

{
  const aside = document.getElementById("properties");
  const going = (find, click) => {
    PLACE.next = { find, click };
    setTimeout(() => { PLACE.next = null; });
  };
  const beside = (node, step) => {
    const all = [...aside.querySelectorAll(CONTROLS)].filter(n => !n.disabled && n.tabIndex >= 0 && n.getClientRects().length);
    return node && all[all.indexOf(node) + step];
  };
  aside.addEventListener("input", e => { if (e.target.matches("input:not([type=checkbox], [type=radio], [type=file]), textarea")) PLACE.typing = e.target; });
  aside.addEventListener("change", () => { PLACE.typing = null; }, true);
  aside.addEventListener("focusout", () => {
    PLACE.typing = null;
    if (PLACE.waiting) setTimeout(renderProperties);
  });
  aside.addEventListener("keydown", e => {
    if (e.key !== "Tab" || e.defaultPrevented) return;
    const step = e.shiftKey ? -1 : 1;
    const next = beside(e.target, step);
    if (!next) return;
    // The control that was next may be gone with the edit: then whatever is next now.
    const findNext = placeOf(next), findThis = placeOf(e.target);
    going(() => findNext() ?? beside(findThis(), step), false);
  });
  aside.addEventListener("mousedown", e => {
    const node = e.target.closest(CONTROLS) || e.target.closest("label")?.control;
    if (node?.isConnected && node !== document.activeElement) going(placeOf(node), true);
  }, true);
}

/** Entering a field redraws the page, and pressing the mouse elsewhere is what enters it: what
 *  was pressed is gone before the button is released, and the browser makes no click of it. The
 *  one drawn in its place gets the click. */
{
  const CLICKED = "button, summary, a[href], input[type=checkbox], input[type=radio], .diagram [data-key], .diagram [data-crew]";
  let pressed = null;
  document.addEventListener("mousedown", e => {
    const node = e.button === 0 ? e.target.closest?.(CLICKED) || e.target.closest?.("label")?.control : null;
    pressed = node?.matches(CLICKED) && node.closest("#properties, #side, #main") && !node.disabled
      ? { node, find: placeOf(node, CLICKED), at: [e.clientX, e.clientY] } : null;
  }, true);
  document.addEventListener("mouseup", e => {
    const was = pressed;
    pressed = null;
    // Moved away before releasing: a drag, or a change of mind.
    if (!was || was.node.isConnected || Math.hypot(e.clientX - was.at[0], e.clientY - was.at[1]) >= 5) return;
    const node = was.find();
    if (!node || node.disabled || !was.find.sure()) return;
    node.focus({ preventScroll: true });
    node.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, view: window, detail: e.detail || 1, clientX: e.clientX, clientY: e.clientY }));
  });
}

/** Save, publish, run, above the diagram. */
function actionsBar() {
  const modelChanges = Object.keys(state.changes).length;
  const changed = unsaved();
  const history = state.detail.history || [];
  const lastSaved = history[0];
  const problems = state.exposed?.decision_problems || [];
  const canPublish = changed === 0 && lastSaved && !lastSaved.published && state.detail.valid && !problems.length;
  const describe = () => {
    if (!changed) return "all changes saved";
    const parts = [];
    if (modelChanges) parts.push(`${modelChanges} unsaved change${modelChanges === 1 ? "" : "s"}`);
    if (draftChanged()) parts.push("unsaved decision edits");
    if (state.layoutChanged && !modelChanges) parts.push("unsaved layout");
    return parts.join(", ");
  };
  return el("div", { class: "actions" },
    el("input", {
      id: "save-message", placeholder: "What changed?", title: "What changed, for the version's history (e.g. Faster mill B)", value: state.saveMessage,
      oninput: e => { state.saveMessage = e.target.value; }, "aria-label": "Version message",
    }),
    el("button", { id: "save", class: changed ? "unsaved" : null, onclick: saveVersion, disabled: changed === 0 }, "Save version"),
    el("button", { id: "publish", onclick: publishVersion, disabled: !canPublish,
      title: canPublish ? "Make the last saved version available on the Simulation page"
        : problems.length ? "Fix the problems listed under Decisions, in the bar on the left, first"
        : "Save your changes first; already-published versions can't be published again" }, "Publish"),
    el("button", { class: "primary", id: "run", onclick: startRun }, "▶ Run"),
    state.tab === "model" && Object.keys(state.changes).some(p => !state.written.has(p)) && !state.offer
      ? el("button", { id: "offer", onclick: startOffer, title: "Instead of saving these changes into the model, offer them as an option on the Simulation page" }, "Offer as an option…")
      : null,
    el("span", { class: "hint", id: "pending", style: "margin: 0" }, describe()));
}

/** The saved versions, in History (the bar on the left), newest first. */
function versionsList() {
  const history = state.detail?.history || [];
  return [
    ...history.slice(0, 12).map(c => el("div", { class: "item" },
      c.message, " ", c.published ? el("span", { class: "pill" }, `published ${c.published}`) : null,
      el("span", { class: "sub" }, `${new Date(c.date).toLocaleString()} · ${c.short}`))),
    el("p", { class: "hint" }, "Saving keeps a version of the model; publishing makes the last saved version available on the Simulation page."),
  ];
}

function statusBox(general = []) {
  const m = state.message;
  announceMessage(m);
  const lines = [...(m?.list || []), ...general.map(e => e.message)];
  if (!m && !lines.length) return el("div");
  return el("div", { class: m?.kind === "ok" ? "status ok" : "status" },
    m?.text || "Problems with these changes:",
    m?.progress !== undefined ? el("div", { class: "progress" }, el("div", { style: `width: ${m.progress * 100}%` })) : null,
    m?.cancel ? el("button", { class: "cancel-run", onclick: () => cancelRun(m.cancel) }, "Cancel") : null,
    lines.length ? el("ul", {}, lines.map(l => el("li", {}, l))) : null);
}

function cross() {
  return svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" },
    svg("path", { d: "M6 6l12 12M18 6L6 18" }));
}

function trash() {
  return svg("svg", { class: "icon", viewBox: "0 0 24 24", "aria-hidden": "true" },
    svg("path", { d: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6" }));
}

/** Whether the properties panel on the right is closed, remembered in this browser. At first,
 *  open on a wide screen and closed on a phone, where it covers the diagram. While closed, a
 *  click in the diagram only selects; a double click opens the panel. */
state.panelClosed = (() => {
  const first = matchMedia("(max-width: 760px)").matches;
  try { const saved = localStorage.getItem("modeling.panel"); return saved === null ? first : saved === "closed"; } catch { return first; }
})();

document.getElementById("panel-toggle").addEventListener("click", () => setPanel(state.panelClosed));

function setPanel(open, render = true) {
  state.panelClosed = !open;
  try { localStorage.setItem("modeling.panel", open ? "open" : "closed"); } catch { /* not remembered */ }
  if (render) renderEditor();
}

/** The second click of a double click on something in the diagram opens a closed panel. */
function openPanelOnDoubleClick(e) {
  if (e.detail >= 2 && state.panelClosed) setPanel(true, false);
}

/** The open panel ("components", "definitions", "appearance", "decisions", "runs" or null), remembered in this browser. At first,
 *  Components on a wide screen; none on a phone, where the panel covers the diagram. */
state.side = (() => {
  const first = matchMedia("(max-width: 760px)").matches ? null : "components";
  try { const saved = localStorage.getItem("modeling.side"); return saved === null ? first : saved || null; } catch { return first; }
})();

function toggleSide(name) {
  showSide(state.side === name ? null : name);
}

function showSide(name) {
  state.side = name;
  try { localStorage.setItem("modeling.side", state.side || ""); } catch { /* not remembered */ }
  renderSide();
}

/** Picking a definition or a decision in the bar on the left: its editor opens in the panel on
 *  the right, which shows only with the diagram. On a phone the bar covers the diagram, so it closes. */
function pickInPanel(selected) {
  if (matchMedia("(max-width: 760px)").matches) state.side = null;
  state.selected = selected;
  state.connect = null;
  // Its editor has nowhere else to show.
  if (state.panelClosed) setPanel(true, false);
  if (state.tab !== "model") { state.tab = "model"; render(); } else renderEditor();
}

for (const b of document.querySelectorAll(".activity button")) b.addEventListener("click", () => toggleSide(b.dataset.side));

function renderSide() {
  document.getElementById("side").hidden = !state.side;
  for (const b of document.querySelectorAll(".activity button")) {
    b.classList.toggle("current", b.dataset.side === state.side);
    b.setAttribute("aria-expanded", String(b.dataset.side === state.side));
  }
  document.getElementById("side-runs").hidden = state.side !== "runs";
  document.getElementById("versions").replaceChildren(...versionsList());
  const panel = document.getElementById("side-components");
  panel.hidden = state.side !== "components";
  panel.replaceChildren(...componentsPanel());
  const definitions = document.getElementById("side-definitions");
  definitions.hidden = state.side !== "definitions";
  definitions.replaceChildren(...definitionsPanel());
  const appearance = document.getElementById("side-appearance");
  appearance.hidden = state.side !== "appearance";
  appearance.replaceChildren(...appearancePanel());
  const decisions = document.getElementById("side-decisions");
  decisions.hidden = state.side !== "decisions";
  decisions.replaceChildren(...decisionsPanel());
  // Problems that stop publishing show on the icon too, whichever panel is open.
  const problems = (state.exposed?.decision_problems || []).length;
  const icon = document.getElementById("show-decisions");
  icon.classList.toggle("alert", problems > 0);
  icon.title = problems ? "Decisions: fix the problems listed here before publishing" : "Decisions: what the Simulation page lets people change";
}
