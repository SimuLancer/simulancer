"use strict";
// The documentation's links to the model (#178), and the pages that explain each part of it.

/** A documentation page's text, with the renames not saved yet. */
const docText = p => state.docRenames.reduce((text, [from, to]) => {
  const escaped = from.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text.replace(new RegExp(`model:${escaped}(?![A-Za-z0-9_-])`, "g"), `model:${to}`);
}, p.text ?? "");

/** The pages those renames change: { page: text }. */
const changedDocs = () => Object.fromEntries((state.detail.pages || []).map(p => [p.page, docText(p), p.text ?? ""])
  .filter(([, text, saved]) => text !== saved));

/** Renaming `servers.mill_a` changes the documentation's links to it, saved with the model. */
function renameInDocs(oldPrefix, newPrefix) {
  state.docRenames.push([oldPrefix, newPrefix]);
}

/** Where the documentation links to the model: [{ target, page, title, heading }], in page order. */
function docLinks() {
  const found = [];
  for (const p of state.detail.pages || []) {
    let heading = null;
    let fenced = false;
    for (const line of docText(p).split("\n")) {
      if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;
      if (fenced) continue;
      const h = /^#{1,6}\s+(.+?)\s*#*\s*$/.exec(line);
      if (h) heading = h[1].replace(/[*_`]/g, "");
      for (const m of line.matchAll(MODEL_LINK)) {
        found.push({ target: `${m[1]}.${m[2]}`, page: p.page, title: p.page === "" ? "Home" : p.title, heading });
      }
    }
  }
  return found;
}

/** "Documented in", under what's selected: the pages (and their sections) that link to it. A
 *  definition's list gathers the links to each of its items. Nothing when no page does. */
function documentedIn() {
  const sel = state.selected || {};
  const sections = sel.definition
    ? Object.entries(MODEL_LINK_SECTIONS).filter(([, [, how]]) => how.definition === sel.definition).map(([section]) => section)
    : [];
  const wanted = sel.decision !== undefined ? t => t === `decisions.${sel.decision}`
    : sel.section ? t => t === `${sel.section}.${sel.name}`
    : sections.length ? t => sections.includes(t.split(".")[0])
    : () => false;
  const links = docLinks().filter(l => wanted(l.target));
  const seen = new Set();
  const unique = links.filter(l => {
    const key = `${l.target}|${l.page}|${l.heading}`;
    return !seen.has(key) && seen.add(key);
  });
  if (!unique.length) return null;
  const q = page => new URLSearchParams({ project: state.project, version: "working", ...(page ? { page } : {}) });
  return el("div", { class: "group documented-in", id: "documented-in" },
    el("div", { class: "group-title" }, "Documented in"),
    el("ul", {}, unique.map(l => el("li", {},
      sections.length ? el("span", { class: "doc-target" }, `${l.target.split(".")[1]}: `) : null,
      el("a", { href: `documentation?${q(l.page)}${l.heading ? `#${headingId(l.heading)}` : ""}`, "data-doc-page": l.page },
        l.heading && l.heading !== l.title ? `${l.title} › ${l.heading}` : l.title)))));
}

/** Each definition's page in the documentation (docs/definitions/). */
const DEFINITION_HELP = {
  "part-types": "definitions/part-types/", attributes: "definitions/attributes/", variables: "definitions/variables/",
  resources: "definitions/resources/", vehicles: "definitions/vehicles/", lines: "definitions/paced-lines/",
  schedules: "definitions/schedules/", measures: "definitions/measures/", distributions: "definitions/distributions/",
  data: "definitions/data-files/", experiment: "definitions/experiment/",
};

/** Each kind of object's and connection's page in the documentation (docs/objects/). */
const OBJECT_HELP = {
  sources: "objects/sources/", servers: "objects/servers/", sinks: "objects/sinks/",
  conveyors: "objects/conveyors/", queues: "objects/queues/", transports: "definitions/vehicles/#transports",
};
