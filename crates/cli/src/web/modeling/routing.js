"use strict";
// Which way parts go out of an object, and which they come in from.

/** "in: priority", "out: by type": a routing rule for a section's summary. */
const ruleName = (side, rule) => rule?.rule ? `${side}: ${rule.rule.replaceAll("_", " ")}` : "";

function outputRule(tree, p, outputs) {
  if (outputs.length < 2) return null;
  const path = `${p}.output`;
  const value = getAt(tree, path) || {};
  const error = errorFor(path);
  const rule = el("select", {
    id: `f-${path}-rule`,
    onchange: e => {
      const r = e.target.value;
      setChange(path, r === "probability"
        ? { rule: r, weights: Object.fromEntries(outputs.map(o => [o, +(1 / outputs.length).toFixed(4)])) }
        : r === "by_type"
          ? { rule: r, routes: Object.fromEntries(typesOf(tree).map(t => [t, outputs[0]])) }
          : r === "by_condition"
            ? { rule: r, routes: [{ when: "uniform(0, 1) < 0.5", to: outputs[0] }, { to: outputs[1] }] }
            : { rule: r });
    },
  }, el("option", { value: "", selected: !value.rule, disabled: true }, "choose a rule"),
  OUTPUT_RULES.map(r => el("option", { value: r, selected: value.rule === r }, r.replaceAll("_", " "))));
  const routes = value.rule === "by_condition" && Array.isArray(value.routes) ? conditionRoutes(path, value, outputs)
    : value.rule === "first_available" || value.rule === "shortest_queue" ? openRoutes(path, value, outputs)
    : value.rule === "by_type" ? typesOf(tree).map(t => el("div", { class: "row field", style: "margin-bottom: 6px; align-items: center" },
    el("span", {}, t),
    el("select", {
      "aria-label": `conveyor for ${t}`, "data-route": t,
      onchange: e => setChange(path, { ...value, routes: { ...value.routes, [t]: e.target.value } }),
    }, outputs.map(o => el("option", { value: o, selected: value.routes?.[t] === o }, o))))) : [];
  const weights = value.rule === "probability" ? outputs.map(o => el("div", { class: "row field", style: "margin-bottom: 6px; align-items: center" },
    el("span", {}, o),
    el("input", {
      value: value.weights?.[o] ?? "", inputmode: "decimal", "aria-label": `weight of ${o}`,
      onchange: e => {
        const updated = clone(value);
        updated.weights = { ...updated.weights, [o]: numberOrFormula(e.target.value) };
        setChange(path, updated);
      },
    }))) : [];
  return el("div", { class: `group field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: `f-${path}-rule` }, say("Sends parts to ") + outputs.join(", "),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    rule, ...routes, ...weights,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** `first_available` and `shortest_queue` (#311): each output can be open only
 *  to the parts a condition picks; `shortest_queue` can count the server too. */
function openRoutes(path, value, outputs) {
  const listed = Array.isArray(value.routes) ? value.routes : [];
  const whenOf = o => listed.find(r => r.to === o)?.when ?? "";
  const update = (o, when) => {
    const routes = outputs.map(x => {
      const w = x === o ? when : whenOf(x);
      return w ? { to: x, when: w } : { to: x };
    });
    const next = { ...value, routes };
    if (routes.every(r => !r.when)) delete next.routes;
    setChange(path, next);
  };
  const rows = outputs.map((o, i) => {
    const error = errorFor(`${path}.routes.${listed.findIndex(r => r.to === o)}`);
    return el("div", { class: `row field${error ? " error" : ""}`, style: "margin-bottom: 6px; align-items: center" },
      el("span", { style: "flex: 0 0 auto" }, o, " when"),
      el("input", {
        value: whenOf(o), "data-open-when": o, "aria-label": `${o} is open to the parts where`, spellcheck: "false", placeholder: "every part",
        onchange: e => update(o, e.target.value.trim()),
      }),
      error && i >= 0 ? el("div", { class: "message" }, error.message) : null);
  });
  const count = value.rule === "shortest_queue" ? el("label", { class: "row", style: "align-items: center; margin: 2px 0 6px" },
    el("span", { style: "flex: 0 0 auto" }, say("Counts")),
    el("select", {
      id: `f-${path}-count`,
      onchange: e => {
        const next = { ...value };
        if (e.target.value === "line") next.count = "line"; else delete next.count;
        setChange(path, next);
      },
    }, el("option", { value: "connection", selected: value.count !== "line" || null }, say("the parts on each connection")),
    el("option", { value: "line", selected: value.count === "line" || null }, say("those too at the server it leads to")))) : null;
  return [count, ...rows,
    el("p", { class: "hint", style: "margin: 6px 0 0" }, "A part takes only the outputs whose condition holds (items <= 10, till_2.capacity > 0, type == rush); leave it empty for every part. At least one has none.")];
}

/** `by_condition`: the first route whose condition holds; the last takes the rest. */
function conditionRoutes(path, value, outputs) {
  const routes = value.routes;
  const update = next => setChange(path, { ...value, routes: next });
  const to = (route, i) => el("select", {
    "aria-label": i === routes.length - 1 ? "otherwise to" : `route ${i + 1} to`, "data-route-to": i,
    onchange: e => update(routes.map((r, k) => k === i ? { ...r, to: e.target.value } : r)),
  }, outputs.map(o => el("option", { value: o, selected: route.to === o ? true : null }, o)));
  return [
    ...routes.slice(0, -1).map((route, i) => {
      const error = errorFor(`${path}.routes.${i}`);
      return el("div", { class: `route${error ? " error" : ""}` },
        el("div", { class: "row", style: "align-items: center; margin-bottom: 4px" },
          el("span", { style: "flex: 0 0 auto" }, i === 0 ? "When" : "Else when"),
          el("input", {
            value: route.when ?? "", "data-when": i, "aria-label": `condition ${i + 1}`, spellcheck: "false",
            onchange: e => update(routes.map((r, k) => k === i ? { ...r, when: e.target.value.trim() } : r)),
          })),
        el("div", { class: "row", style: "align-items: center; margin-bottom: 8px" },
          el("span", { style: "flex: 0 0 auto" }, "go to"), to(route, i),
          routes.length > 2 ? el("button", { style: "flex: 0", title: "Remove this route", onclick: () => update(routes.filter((_, k) => k !== i)) }, "Remove") : null),
        error ? el("div", { class: "message" }, error.message) : null);
    }),
    el("div", { class: "row", style: "align-items: center; margin-bottom: 6px" },
      el("span", { style: "flex: 0 0 auto" }, "Otherwise go to"), to(routes[routes.length - 1], routes.length - 1)),
    el("button", { "data-action": "add-route", onclick: () => update([...routes.slice(0, -1), { when: "uniform(0, 1) < 0.5", to: outputs[0] }, routes[routes.length - 1]]) }, "+ Condition"),
    el("p", { class: "hint", style: "margin: 6px 0 0" }, "Conditions compare attributes, now and draws (rework >= 2, due < now, uniform(0, 1) < 0.1), and can use and, or, not, and type == <part type>."),
  ];
}

function inputRule(tree, p, inputs) {
  if (inputs.length < 2) return null;
  const path = `${p}.input`;
  const value = getAt(tree, path) || {};
  const error = errorFor(path);
  const attributes = attributesOf(tree);
  const byAttribute = ["lowest", "highest"].includes(value.rule);
  const rules = [...INPUT_RULES, ...(attributes.length || byAttribute ? ["lowest", "highest"] : [])];
  const rule = el("select", {
    id: `f-${path}-rule`,
    onchange: e => {
      const r = e.target.value;
      setChange(path, r === "priority" ? { rule: r, order: inputs } : ["lowest", "highest"].includes(r) ? { rule: r, by: value.by || attributes[0] } : { rule: r });
    },
  }, el("option", { value: "", selected: !value.rule, disabled: true }, "choose a rule"),
  rules.map(r => el("option", { value: r, selected: value.rule === r },
    r === "lowest" ? "lowest attribute first" : r === "highest" ? "highest attribute first" : r.replaceAll("_", " "))));
  const by = byAttribute ? el("select", { id: `f-${path}-by`, "aria-label": "attribute", style: "margin-top: 6px", onchange: e => setChange(path, { rule: value.rule, by: e.target.value }) },
    attributes.map(a => el("option", { value: a, selected: a === value.by ? true : null }, a))) : null;
  const order = value.rule === "priority" ? (value.order || inputs).map((c, i, list) => el("div", { class: "order-item" },
    el("span", {}, `${i + 1}. ${c}`),
    el("button", {
      disabled: i === 0, "aria-label": `raise ${c}`,
      onclick: () => {
        const o = [...list]; [o[i - 1], o[i]] = [o[i], o[i - 1]];
        setChange(path, { rule: "priority", order: o });
      },
    }, "↑"))) : [];
  return el("div", { class: `group field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: `f-${path}-rule` }, say("Takes parts from ") + inputs.join(", "),
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    rule, by, ...order,
    error ? el("div", { class: "message" }, error.message) : null);
}
