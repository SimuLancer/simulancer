"use strict";
// Opening the page: the last file, once every other is there.

state.project = pageProject();
renderSide();
if (state.project) {
  // From a link in the documentation (#178): `?select=servers.mill_a` opens with it selected.
  const select = new URLSearchParams(location.search).get("select");
  openProject(state.project).then(() => { if (select) selectFromLink(select); });
  loadRuns();
}

/** Selects what a documentation link points at, and opens the panel to show it. */
function selectFromLink(target) {
  history.replaceState(null, "", `modeling?project=${encodeURIComponent(state.project)}`);
  if (!state.baseTree) return;
  const at = target.indexOf(".");
  const [section, name] = [target.slice(0, at), target.slice(at + 1)];
  if (at < 0 || !modelLinkExists(state.baseTree, state.draft.decisions, section, name)) {
    state.message = { kind: "error", text: `The documentation links to ${target}, which isn't in the model (anymore).` };
    return renderEditor();
  }
  state.selected = modelLinkSelection(section, name);
  setPanel(true, false);
  renderEditor();
}
setInterval(() => { if (state.runs.some(r => r.status === "queued" || r.status === "running")) loadRuns(); }, 2000);
// Another tool's terms picked in the theme picker: show them now.
document.addEventListener("termschange", () => { if (state.detail) { renderSide(); renderEditor(); } });
