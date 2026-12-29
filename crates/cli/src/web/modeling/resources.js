"use strict";
// Shared resources: their units, breaks and walks, and the servers that need them.

function resourcesPanel(tree) {
  const resources = Object.keys(tree.resources || {});
  return el("div", { class: "group", id: "resources" },
    el("div", { class: "group-title" }, "Resources"),
    ...resources.map(r => el("div", { class: "resource" },
      el("div", { class: "row", style: "align-items: center" },
        el("input", { value: r, "aria-label": `resource ${r}`, "data-resource": r, onchange: e => renameResource(r, e.target.value.trim()) }),
        el("button", { style: "flex: 0", onclick: () => deleteResource(r), title: `Remove ${r}` }, "Remove")),
      capacityByTimeField({ path: `resources.${r}.capacity`, label: "Units available", placeholder: null,
        hint: say("Outside these periods none are on duty; a unit busy when its period ends finishes its part first.") }),
      scheduleField(tree, `resources.${r}.schedule`, "Available"),
      breaksSection(tree, r),
      resourceOrderField(tree, r),
      walksSection(tree, r),
      crewLookField(tree, r),
      costSection(`resources.${r}`, timeRates(tree, tree.resources[r], "each unit")))),
    el("button", { id: "add-resource", onclick: () => setChange(`resources.${freeName(tree, "operator")}`, { capacity: 1 }) }, "+ Resource"));
}

/** Breaks the units take in turn (#315): a section closed until used. With a
 *  capacity by time of day, the breaks go in its periods instead. For a
 *  fleet (`kind` "vehicles"), each vehicle takes the break. */
function breaksSection(tree, r, kind = "resources") {
  const p = `${kind}.${r}.breaks`;
  const owner = tree[kind][r];
  const breaks = owner.breaks;
  if (!breaks && typeof owner.capacity === "object") return null;
  const fleet = kind === "vehicles";
  const id = fleet ? `f-vehicle-breaks-${r}` : `f-breaks-${r}`;
  const unit = fleet ? "vehicle" : "unit";
  const times = breaks ? [].concat(breaks.at ?? []) : [];
  const error = errorFor(`${p}.at`);
  return section(kind, "breaks", "Breaks", { used: !!breaks, summary: breaks ? `${breaks.duration} at ${times.join(", ")}` : "" },
    el("label", { class: "check" },
      el("input", {
        type: "checkbox", id, checked: breaks ? true : null,
        onchange: e => setChange(p, e.target.checked ? { at: ["12:00"], duration: "30 min" } : null),
      }), say(`The ${unit}s take breaks in turn, one after the other`)),
    breaks ? el("div", { class: `field${isChanged(`${p}.at`) ? " changed" : ""}${error ? " error" : ""}` },
      el("label", { for: `${id}-at` }, "From (times of day, comma-separated)"),
      el("input", { id: `${id}-at`, value: times.join(", "),
        onchange: e => setChange(`${p}.at`, e.target.value.split(",").map(x => x.trim()).filter(Boolean)) }),
      error ? el("div", { class: "message" }, error.message) : null) : null,
    breaks ? field(`Each ${unit}'s break`, `${p}.duration`) : null,
    breaks ? el("p", { class: "hint", style: "margin: 0" }, say(fleet
      ? "From each time, the first vehicle goes, then the next when it's back, so the others keep driving whatever the fleet's size. A vehicle on a trip when its turn comes finishes the trip first."
      : "From each time, the first unit goes, then the next when it's back, so the others stay on duty whatever the headcount. A unit busy when its turn comes finishes its part first.")) : null);
}

/** Units that walk between the servers that need them (#189): a section closed until used. */
function walksSection(tree, r) {
  const p = `resources.${r}.walks`;
  const walks = tree.resources[r].walks;
  const users = Object.entries(tree.servers || {}).filter(([, s]) => s.needs && r in s.needs).map(([n]) => n);
  const servers = Object.keys(tree.servers || {});
  // Straight lines between the servers on the drawing, in whole meters.
  const fromDrawing = home => {
    const places = [...new Set([...users, home])].filter(n => state.layout.positions?.[n]);
    const out = {};
    places.forEach((a, i) => places.slice(i + 1).forEach(b => {
      const [pa, pb] = [state.layout.positions[a], state.layout.positions[b]];
      (out[a] ||= {})[b] = `${Math.max(1, Math.round(Math.hypot(pb[0] - pa[0], pb[1] - pa[1])))} m`;
    }));
    return out;
  };
  const pairs = walks?.distances ? Object.values(walks.distances).reduce((n, row) => n + Object.keys(row || {}).length, 0) : 0;
  return section("resources", "walks", "Walks", { used: !!walks, summary: walks ? `${walks.speed}${pairs ? `, ${pairs} distance${pairs === 1 ? "" : "s"}` : ""}` : "" },
    el("label", { class: "check" },
      el("input", {
        type: "checkbox", id: `f-walks-${r}`, checked: walks ? true : null,
        onchange: e => {
          const home = users[0] || servers[0];
          setChange(p, e.target.checked ? { speed: "1.2 m/s", home, distances: fromDrawing(home) } : null);
        },
      }), say("Units walk to the servers that need them, and wait there for the next")),
    walks ? [
      field("Walking speed", `${p}.speed`),
      field("Where they start", `${p}.home`, "select", servers),
      field("Between servers not listed", `${p}.distance`, "text", [], "every pair is listed"),
      el("p", { class: "hint" }, pairs
        ? `${pairs} distance${pairs === 1 ? "" : "s"} between ${users.join(", ")}: straight lines on the drawing, kept in the model.`
        : "No distances yet."),
      el("button", { class: "link", id: `walks-from-drawing-${r}`, onclick: () => setChange(`${p}.distances`, fromDrawing(walks.home)) }, "Distances from the drawing"),
    ] : null);
}

/** Whether a resource's units are drawn as people walking to the servers
 *  that take them (a layout change). Drawing them puts them by the first
 *  server that needs them; drag them on the diagram to where they wait. */
function crewLookField(tree, r) {
  const crew = state.layout.crews?.[r];
  const kind = crew ? artFor("resources", crew.model).kind : "";
  return el("div", { class: "field" },
    el("label", { for: `f-crew-${r}` }, "Drawn as"),
    el("select", {
      id: `f-crew-${r}`, "data-crew-look": r,
      onchange: e => batch(() => {
        const crews = (state.layout.crews ||= {});
        if (!e.target.value) delete crews[r];
        else crews[r] = { at: crews[r]?.at || crewHome(tree, r), model: e.target.value };
        state.layoutChanged = true;
      }),
    }, el("option", { value: "", selected: crew ? null : true }, "Not drawn"),
    ...artChoices("resources").map(([k, label]) => el("option", { value: k, selected: k === kind || null }, label))),
    crew ? el("p", { class: "hint", style: "margin: 4px 0 0" }, "In the animation they walk to the servers that take them; drag them on the diagram to where they wait.") : null);
}

/** Where a resource's people wait at first: behind the first server that needs it. */
function crewHome(tree, r) {
  const graph = graphOf(tree);
  const server = Object.entries(tree.servers || {}).find(([, s]) => s.needs && r in s.needs)?.[0] || graph.servers[0];
  const at = state.layout.positions[server];
  if (!at) return [0, -3];
  const box = artBox(lookOf(graph, state.layout, server), at[0], at[1]);
  return [Math.round((box.x + box.w / 2) * 2) / 2, Math.round((box.y - 1.5) * 2) / 2];
}

/** The resources a server holds while processing (`needs`), or that each
 *  part takes here and keeps until a server gives them back (`takes`). */
function needsField(tree, p, key = "needs") {
  const resources = Object.keys(tree.resources || {});
  if (!resources.length) return null;
  const path = `${p}.${key}`;
  const needs = getAt(tree, path) || {};
  const error = errorFor(path);
  return el("div", { class: `group field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("div", { class: "group-title" }, key === "needs" ? "Needs while processing" : say("Each part takes and keeps (until given back)"),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    ...resources.map(r => el("div", { class: "row", style: "margin-bottom: 6px; align-items: center" },
      el("span", {}, r),
      el("input", {
        value: needs[r] ?? "", inputmode: "numeric", placeholder: "0", "aria-label": `units of ${r}${key === "needs" ? "" : " taken"}`, [key === "needs" ? "data-need" : "data-take"]: r,
        onchange: e => {
          const n = Number(e.target.value);
          const next = { ...needs };
          if (!e.target.value.trim() || !n) delete next[r]; else next[r] = n;
          setChange(path, Object.keys(next).length ? next : null);
        },
      }))),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Resources parts carry that they give back when done at this server. */
function givesBackField(tree, p) {
  const carried = Object.keys(tree.resources || {}).filter(r => Object.values(tree.servers || {}).some(s => s.takes && r in s.takes));
  const path = `${p}.gives_back`;
  const value = getAt(tree, path) || [];
  if (!carried.length && !value.length) return null;
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", {}, say("Parts give back, when done here"),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    ...[...new Set([...carried, ...value])].map(r => el("label", { class: "check" },
      el("input", {
        type: "checkbox", "data-give-back": r, checked: value.includes(r) ? true : null,
        onchange: e => {
          const next = e.target.checked ? [...value, r] : value.filter(x => x !== r);
          setChange(path, next.length ? next : null);
        },
      }), r)),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Which waiting servers get a resource's units first. */
function resourceOrderField(tree, r) {
  const users = Object.entries(tree.servers || {}).filter(([, s]) => s.needs && r in s.needs).map(([n]) => n);
  if (users.length < 2) return null;
  const path = `resources.${r}.order`;
  const order = getAt(tree, path);
  const error = errorFor(path);
  const listed = order ? [...order.filter(s => users.includes(s)), ...users.filter(s => !order.includes(s))] : [];
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: `f-order-${r}` }, "When several servers wait for it",
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    el("select", { id: `f-order-${r}`, "data-resource-order": r, onchange: e => setChange(path, e.target.value === "order" ? users : null) },
      el("option", { value: "", selected: order ? null : true }, "First come, first served"),
      el("option", { value: "order", selected: order ? true : null }, "Serve in this order")),
    ...orderList(listed, o => setChange(path, o)),
    error ? el("div", { class: "message" }, error.message) : null);
}

function renameResource(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isObjectName(newName) || allNames(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: names start with a letter, use letters, digits and _, and must be unique.` };
    return renderEditor();
  }
  batch(() => {
    setChange("resources", Object.fromEntries(Object.entries(tree.resources).map(([k, v]) => [k === oldName ? newName : k, v])));
    for (const [server, srv] of Object.entries(tree.servers || {})) {
      for (const key of ["needs", "takes"]) {
        if (srv[key] && oldName in srv[key]) {
          setChange(`servers.${server}.${key}`, Object.fromEntries(Object.entries(srv[key]).map(([k, v]) => [k === oldName ? newName : k, v])));
        }
      }
      if (srv.gives_back?.includes(oldName)) setChange(`servers.${server}.gives_back`, srv.gives_back.map(r => r === oldName ? newName : r));
      if ((srv.failures || []).some(f => f?.needs && oldName in f.needs)) {
        setChange(`servers.${server}.failures`, srv.failures.map(f => f?.needs && oldName in f.needs
          ? { ...f, needs: Object.fromEntries(Object.entries(f.needs).map(([k, v]) => [k === oldName ? newName : k, v])) } : f));
      }
    }
    renameInMeasures(tree, oldName, newName);
    renameInDraft(`resources.${oldName}`, `resources.${newName}`, oldName, newName);
    if (state.layout.crews?.[oldName]) {
      state.layout.crews[newName] = state.layout.crews[oldName];
      delete state.layout.crews[oldName];
      state.layoutChanged = true;
    }
  });
}

/** Removes a resource and every server's need for it. */
function deleteResource(name) {
  const tree = currentTree();
  batch(() => {
    for (const [server, srv] of Object.entries(tree.servers || {})) {
      for (const key of ["needs", "takes"]) {
        if (srv[key] && name in srv[key]) {
          const units = { ...srv[key] }; delete units[name];
          setChange(`servers.${server}.${key}`, Object.keys(units).length ? units : null);
        }
      }
      if (srv.gives_back?.includes(name)) {
        const rest = srv.gives_back.filter(r => r !== name);
        setChange(`servers.${server}.gives_back`, rest.length ? rest : null);
      }
      // Repairs that held it go back to their downtime alone.
      if ((srv.failures || []).some(f => f?.needs && name in f.needs)) {
        setChange(`servers.${server}.failures`, srv.failures.map(f => {
          if (!f?.needs || !(name in f.needs)) return f;
          const { needs, ...rest } = f;
          const left = { ...needs }; delete left[name];
          return Object.keys(left).length ? { ...rest, needs: left } : rest;
        }));
      }
    }
    if (state.layout.crews?.[name]) { delete state.layout.crews[name]; state.layoutChanged = true; }
    setChange(`resources.${name}`, null);
  });
}
