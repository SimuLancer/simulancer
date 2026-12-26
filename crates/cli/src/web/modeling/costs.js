"use strict";
// What objects cost, and the energy they use.

/** The hourly rates of a server or resource; overtime only when its schedule
 *  finishes the work in hand. */
function timeRates(tree, node, each) {
  const overtime = node?.schedule && tree.schedules?.[node.schedule]?.finish_work;
  return [["per_hour", `Per hour on shift, ${each} (busy or not)`], ["busy_per_hour", `Extra per hour busy, ${each}`],
    ...(overtime ? [["overtime_per_hour", `Per hour of overtime, ${each}`, "same as per hour"]] : [])];
}

/** What an object costs: a closed section until it has a rate. Rates are
 *  plain numbers in one currency for the whole model. */
function costSection(p, rates) {
  const path = `${p}.cost`;
  const cost = getAt(currentTree(), path);
  const used = cost && Object.keys(cost).length > 0;
  const count = used ? Object.keys(cost).length : 0;
  const details = section(p.split(".")[0], "cost", "Cost", { used, summary: used ? `${count} rate${count === 1 ? "" : "s"}` : "" },
    el("p", { class: "hint", style: "margin: 0 0 8px" }, "Plain numbers, in the same currency for the whole model. Empty is no cost."),
    ...rates.map(([key, label, placeholder]) => costRate(path, key, label, placeholder ?? "none")));
  details.classList.add("cost");
  return details;
}

/** One rate: a number of zero or more, or empty for none. Clearing the last
 *  rate removes the `cost` map. */
function costRate(costPath, key, label, placeholder) {
  const path = `${costPath}.${key}`;
  const value = getAt(currentTree(), path);
  const error = errorFor(path);
  const id = `f-${path.replace(/\W/g, "-")}`;
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: id }, label,
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path), title: "Back to the base model's value" }, "reset") : null),
    el("input", {
      id, value: value ?? "", placeholder, inputmode: "decimal", "data-cost": key,
      onchange: e => {
        const raw = e.target.value.trim().replace(",", ".");
        const v = raw === "" ? null : /^-?\d+(\.\d+)?$/.test(raw) ? Number(raw) : raw;
        batch(() => {
          // A change can't add a key under a map that isn't there: the first rate adds the map.
          if (getAt(currentTree(), costPath) === undefined) { if (v !== null) setChange(costPath, { [key]: v }); }
          else setChange(path, v);
          const left = getAt(currentTree(), costPath);
          if (left && !Object.keys(left).length) setChange(costPath, null);
        });
      },
    }),
    exposeButton(label, path, value, null),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** Power drawn in each state (#194), and what a kWh costs (one price for the model). */
function energySection(tree, p, node, each) {
  const e = node.energy || {};
  const states = [["working", "Working"], ["idle", "Idle (or blocked, or waiting)"], ["failed", "Failed"], ["off", "Off shift"]];
  const set = Object.keys(e).length;
  const kw = (key, label) => {
    const path = `${p}.energy.${key}`;
    // A change can't add a key under a map that isn't there: the first power adds `energy`.
    const id = `f-${path.replace(/\W/g, "-")}`;
    return el("div", { class: `field${isChanged(path) ? " changed" : ""}` },
      el("label", { for: id }, `${label}, ${each}`),
      el("input", {
        id, value: e[key] ?? "", placeholder: "0 kW", "data-energy": key,
        onchange: ev => {
          const raw = ev.target.value.trim().replace(",", ".");
          const v = raw === "" ? null : /^\d+(\.\d+)?$/.test(raw) ? Number(raw) : raw;
          batch(() => {
            if (!node.energy) { if (v !== null) setChange(`${p}.energy`, { [key]: v }); }
            else setChange(path, v);
            const left = getAt(currentTree(), `${p}.energy`);
            if (left && !Object.keys(left).length) setChange(`${p}.energy`, null);
          });
        },
      }));
  };
  return section(p.split(".")[0], "energy", "Energy", { used: set > 0, summary: set ? `${e.working ?? 0} working` : "" },
    el("p", { class: "hint", style: "margin: 0 0 8px" }, "Power in each state, in kW (or W). The report gives each object's mean power and the energy per part."),
    ...states.map(([k, l]) => kw(k, l)),
    set ? el("div", { class: `field${isChanged("energy_price") ? " changed" : ""}${errorFor("energy_price") ? " error" : ""}` },
      el("label", { for: "f-energy-price" }, "Price of a kWh (the whole model)"),
      el("input", {
        id: "f-energy-price", value: tree.energy_price ?? "", placeholder: "none: no energy cost", inputmode: "decimal",
        onchange: ev => {
          const raw = ev.target.value.trim().replace(",", ".");
          setChange("energy_price", raw === "" ? null : Number.isFinite(Number(raw)) ? Number(raw) : raw);
        },
      }),
      errorFor("energy_price") ? el("div", { class: "message" }, errorFor("energy_price").message) : null) : null);
}
