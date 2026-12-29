"use strict";
// Vehicles, and the transports they carry.

function vehiclesPanel(tree) {
  const fleets = Object.keys(tree.vehicles || {});
  const homes = ["sources", "servers", "sinks"].flatMap(x => Object.keys(tree[x] || {}));
  return el("div", { class: "group", id: "vehicles" },
    el("div", { class: "group-title" }, "Vehicles"),
    ...fleets.map(f => el("div", { class: "resource" },
      el("div", { class: "row", style: "align-items: center" },
        el("input", { value: f, "aria-label": `vehicles ${f}`, "data-fleet": f, onchange: e => renameFleet(f, e.target.value.trim()) }),
        el("button", { style: "flex: 0", onclick: () => deleteFleet(f), title: `Remove ${f}` }, "Remove")),
      fleetLookField(f),
      field("How many", `vehicles.${f}.count`, "int"),
      el("div", { class: "row" },
        field(say("Speed, loaded"), `vehicles.${f}.speed`),
        field(say("Speed, empty"), `vehicles.${f}.empty_speed`, "text", [], "the same")),
      el("div", { class: "row" },
        field("Load time", `vehicles.${f}.load_time`, "text", [], "0 s"),
        field("Unload time", `vehicles.${f}.unload_time`, "text", [], "0 s")),
      field("Start at", `vehicles.${f}.home`, "select", homes),
      parkField(tree, f, homes),
      fleetSections(tree, f),
      costSection(`vehicles.${f}`, [["per_hour", tree.vehicles[f].schedule ? "Per hour on shift, each vehicle" : "Per hour, each vehicle"], ["busy_per_hour", "Extra per hour busy, each vehicle"]]))),
    el("button", { id: "add-vehicles", onclick: () => setChange(`vehicles.${freeName(tree, "forklifts")}`, { count: 1, speed: "1.5 m/s", home: homes[0] || "" }) }, "+ Vehicles"));
}

/** Where idle vehicles wait (#319): where they unloaded, or the nearest of some places. */
function parkField(tree, f, places) {
  const path = `vehicles.${f}.park_at`;
  const chosen = getAt(tree, path) || [];
  const error = errorFor(path);
  const toggle = (place, on) => {
    const next = on ? [...chosen, place] : chosen.filter(x => x !== place);
    setChange(path, next.length ? places.filter(x => next.includes(x)) : null);
  };
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", {}, say("When idle, waits at")),
    el("p", { class: "hint", style: "margin: 0 0 4px" }, chosen.length ? say("the nearest of the places ticked") : say("where it unloaded (tick places to send it back)")),
    el("div", { class: "checks" }, ...places.map(place => el("label", { class: "check" },
      el("input", { type: "checkbox", "data-park": place, checked: chosen.includes(place) || null, onchange: e => toggle(place, e.target.checked) }),
      place))),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** How much a vehicle carries a trip, and when the fleet works: sections closed until used. */
function fleetSections(tree, f) {
  const fleet = tree.vehicles[f];
  const carries = numberOf(fleet.carries, tree) || 1;
  const failureCount = (fleet.failures || []).length;
  const joined = (...parts) => parts.filter(Boolean).join(" · ");
  return [
    section("vehicles", "load", "Load", { used: carries > 1, summary: carries > 1 ? `${carries} ${say("parts")} a trip` : say("one part a trip") },
      field(say("Parts per trip"), `vehicles.${f}.carries`, "int", [], "1"),
      // Waiting for more only means something when it can carry more than one
      // (kept with one, so a decision on the parts per trip can go down to 1).
      carries > 1 || fleet.max_wait ? field("Waits for more, at most", `vehicles.${f}.max_wait`, "text", [], "0 s: leaves with what's ready") : null),
    section("vehicles", "availability", "Availability", { used: !!fleet.schedule || failureCount > 0,
      summary: joined(fleet.schedule, failureCount && `${failureCount} failure${failureCount === 1 ? "" : "s"}`) },
      scheduleField(tree, `vehicles.${f}.schedule`, "Works"),
      failures(tree, `vehicles.${f}`, false)),
    breaksSection(tree, f, "vehicles"),
  ];
}

/** What a fleet's vehicles are drawn as (a layout change, like an object's). */
function fleetLookField(f) {
  const look = artFor("vehicles", state.layout.fleets?.[f]);
  return el("div", { class: "field" },
    el("label", { for: `f-drawn-${f}` }, "Drawn as"),
    el("select", {
      id: `f-drawn-${f}`, "data-fleet-look": f,
      onchange: e => batch(() => { (state.layout.fleets ||= {})[f] = e.target.value; state.layoutChanged = true; }),
    }, ...artChoices("vehicles").map(([k, label]) => el("option", { value: k, selected: k === look.kind || null }, label))));
}

/** The fleets that carry a transport's parts: `by` is a name or a list (#315). */
const fleetsOf = transport => [transport.by ?? []].flat();
const asBy = fleets => fleets.length === 1 ? fleets[0] : fleets;

/** Which fleet carries a transport's parts; several share it, ticked. */
function carriedByField(tree, p) {
  const path = `${p}.by`;
  const fleets = Object.keys(tree.vehicles || {});
  const chosen = fleetsOf(getAt(tree, p));
  if (fleets.length < 2 && chosen.length < 2) return field("Carried by", path, "select", fleets);
  const error = errorFor(path);
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", {}, "Carried by"),
    el("div", { class: "checks" }, ...fleets.map(f => el("label", { class: "check" },
      el("input", {
        type: "checkbox", "data-carried-by": f, checked: chosen.includes(f) || null,
        // Some fleet has to carry them.
        disabled: chosen.length === 1 && chosen[0] === f || null,
        onchange: e => setChange(path, asBy(fleets.filter(x => x === f ? e.target.checked : chosen.includes(x)))),
      }), f))),
    el("p", { class: "hint", style: "margin: 4px 0 0" }, chosen.length > 1
      ? say("Each part goes with the vehicle that gets to it first.")
      : "Tick another fleet to share the work; tick it first to change fleets."),
    error ? el("div", { class: "message" }, error.message) : null);
}

function renameFleet(oldName, newName) {
  const tree = currentTree();
  if (newName === oldName) return;
  if (!isObjectName(newName) || allNames(tree).includes(newName)) {
    state.message = { kind: "error", text: `“${newName}” can't be used: names start with a letter, use letters, digits and _, and must be unique.` };
    return renderEditor();
  }
  batch(() => {
    setChange(`vehicles.${oldName}`, null);
    setChange(`vehicles.${newName}`, clone(tree.vehicles[oldName]));
    renameInDocs(`vehicles.${oldName}`, `vehicles.${newName}`);
    for (const [t, tr] of Object.entries(tree.transports || {})) {
      const by = fleetsOf(tr);
      if (by.includes(oldName)) setChange(`transports.${t}.by`, asBy(by.map(f => f === oldName ? newName : f)));
    }
    if (state.layout.fleets?.[oldName]) {
      state.layout.fleets[newName] = state.layout.fleets[oldName];
      delete state.layout.fleets[oldName];
      state.layoutChanged = true;
    }
  });
}

/** Removes vehicles and the transports only they carry. */
function deleteFleet(name) {
  const tree = currentTree();
  batch(() => {
    for (const [t, tr] of Object.entries(tree.transports || {})) {
      const by = fleetsOf(tr), rest = by.filter(f => f !== name);
      if (!rest.length) deleteConveyor(currentTree(), t);
      else if (rest.length < by.length) setChange(`transports.${t}.by`, asBy(rest));
    }
    setChange(`vehicles.${name}`, null);
    if (state.layout.fleets?.[name]) { delete state.layout.fleets[name]; state.layoutChanged = true; }
  });
}
