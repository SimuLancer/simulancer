"use strict";
// The project's runs: starting, following, opening and deleting them.

async function loadRuns() {
  const { data } = await api("GET", "runs");
  state.runs = (data.runs || []).filter(r => r.project === state.project);
  const list = document.getElementById("runs");
  if (!state.runs.length) {
    list.replaceChildren(el("p", { class: "hint", style: "margin: 0 8px" }, "No runs of this project yet."));
    return;
  }
  list.replaceChildren(...state.runs.slice(0, 15).map(r => el("div", { class: "run-item" },
    el("button", {
      class: state.tab === "results" && state.run && state.run.id === r.id ? "current" : null,
      onclick: () => showRun(r),
    },
    r.label, " ",
    r.status === "done" ? null : el("span", { class: r.status === "failed" ? "badge bad" : "badge" }, r.status),
    el("span", { class: "sub" }, runDate(r))),
    r.status === "done" || r.status === "failed"
      ? el("button", { class: "trash", title: "Delete this run", "aria-label": `Delete the run ${r.label} of ${runDate(r)}`, onclick: () => deleteRun(r) }, trash())
      : el("button", { class: "trash", title: "Cancel this run", "aria-label": `Cancel the run ${r.label} of ${runDate(r)}`, onclick: () => cancelRun(r) }, cross()))));
}

/** When a run was asked for, in the browser's local time. */
const runDate = r => new Date(r.queued_at * 1000).toLocaleString();

async function startRun() {
  const body = { project: state.project, changes: state.changes };
  if (state.layoutChanged) body.layout = layoutTree();
  const { ok, data } = await api("POST", "runs", body);
  if (!ok) {
    state.errors = data.errors || state.errors;
    state.message = { kind: "error", text: data.error || "The run couldn't start." };
    return renderEditor();
  }
  loadRuns();
  const run = await waitForRun(data, r => {
    state.message = { kind: "ok", text: progressText(r), progress: r.progress.done / Math.max(1, r.progress.total), cancel: r };
    renderEditor();
  });
  state.message = run.status === "failed" ? { kind: "error", text: "The run failed.", list: [run.error] }
    : run.status === "done" ? null
    : { kind: "ok", text: "The run was cancelled." };
  loadRuns();
  if (run.status === "done") {
    announce(`Run done: its report is open.`);
    state.view = "report";   // a new run opens on its report, selected in History
    if (!matchMedia("(max-width: 760px)").matches && state.side !== "runs") showSide("runs");
    showRun(run);
  } else renderEditor();
}

/** Opens a run's report in the middle, where the diagram is. */
function showRun(run) {
  stopAnimation();
  state.run = run;
  state.tab = "results";
  render();
  loadRuns();
}

/** Back to the model from a run's report. */
function closeRun() {
  stopAnimation();
  state.tab = "model";
  render();
  loadRuns();
}

/** Stops a queued or running run; nothing of it is kept. */
async function cancelRun(r) {
  if (!confirm(`Cancel the run “${r.label}”? Nothing of it is kept.`)) return;
  const { ok, data } = await api("DELETE", `runs/${encodeURIComponent(r.id)}`);
  if (!ok) state.message = { kind: "error", text: data.error || "The run couldn't be cancelled." };
  render();
  loadRuns();
}

/** Deletes a finished run's results, animation included; it can be run again from the model. */
async function deleteRun(r) {
  if (!confirm(`Delete the run “${r.label}” of ${runDate(r)}? Its results and animation go with it.`)) return;
  const { ok, data } = await api("DELETE", `runs/${encodeURIComponent(r.id)}`);
  if (!ok) {
    state.message = { kind: "error", text: data.error || `The run of ${runDate(r)} couldn't be deleted.` };
  } else if (state.run && state.run.id === r.id) {
    stopAnimation();
    state.run = null;
    if (state.tab === "results") state.tab = "model";
  }
  render();
  loadRuns();
}
