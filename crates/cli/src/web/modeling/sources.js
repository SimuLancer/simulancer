"use strict";
// A source's properties: what it creates, when parts arrive, and restocking.

/** What a source creates: one type, a list (equally likely, or the types a
 *  plan file names), or a mix with shares. */
function createsField(tree, p) {
  const types = typesOf(tree);
  const path = `${p}.creates`;
  const value = getAt(tree, path);
  const error = errorFor(path);
  const mixed = value && typeof value === "object";
  let body;
  if (Array.isArray(value)) {
    body = [
      ...types.map(t => el("label", { class: "check" },
        el("input", { type: "checkbox", "data-creates": t, checked: value.includes(t) || null,
          onchange: e => {
            const next = e.target.checked ? types.filter(x => x === t || value.includes(x)) : value.filter(x => x !== t);
            setChange(path, next.length === 1 ? next[0] : next);
          } }), t)),
      el("div", { class: "hint", style: "margin: 0" }, say("Equally likely; when the arrival file has a type column, the types it may name.")),
      el("button", { class: "link", style: "padding: 2px 0", onclick: () => setChange(path, Object.fromEntries(value.map(t => [t, +(1 / value.length).toFixed(4)]))) }, "Shares instead…"),
    ];
  } else if (!mixed) {
    body = [
      el("select", { id: "f-creates", onchange: e => setChange(path, e.target.value) },
        types.map(t => el("option", { value: t, selected: t === value }, t))),
      types.length > 1 ? el("button", { class: "link", id: "mix", style: "padding: 2px 0", onclick: () => setChange(path, Object.fromEntries(types.map(t => [t, +(1 / types.length).toFixed(4)]))) }, say("A mix of part types…")) : null,
    ];
  } else {
    body = [
      ...types.map(t => el("div", { class: "row", style: "margin-bottom: 6px; align-items: center" },
        el("span", {}, t),
        numberInput(path, {
          value: value[t], inputmode: "decimal", placeholder: "0", "aria-label": `share of ${t}`, "data-share": t, at: `${path}.${t}`,
          write: text => {
            const shares = { ...value };
            const n = numberOrFormula(text);
            if (n === 0) delete shares[t]; else shares[t] = n;
            return shares;
          },
        }))),
      el("div", { class: "hint", style: "margin: 0" }, "Shares of the arrivals; they must add up to 1."),
      el("button", { class: "link", style: "padding: 2px 0", onclick: () => setChange(path, Object.keys(value)[0] || types[0]) }, say("Only one part type")),
    ];
  }
  return el("div", { class: `field${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", { for: "f-creates" }, "Creates",
      isChanged(path) ? el("button", { class: "reset", onclick: () => resetChange(path) }, "reset") : null),
    ...body,
    error ? el("div", { class: "message" }, error.message) : null);
}

/** When parts arrive: a steady time between arrivals, or a rate by time of day. */
function arrivalsField(tree, p) {
  const profile = getAt(tree, `${p}.arrivals_per_hour`);
  const restocks = getAt(tree, `${p}.restocks`);
  const replay = getAt(tree, `${p}.arrival_times`);
  const current = restocks ? "restock" : replay ? "replay" : profile?.file ? "rates" : profile ? "profile" : "steady";
  const RESTOCK_FIELDS = ["restocks", "reorder_point", "order_quantity", "order_up_to", "lead_time", "review_every"];
  const mode = el("div", { class: "field" },
    el("label", { for: "f-arrivals-mode" }, say("How parts arrive")),
    el("select", {
      id: "f-arrivals-mode",
      onchange: e => batch(() => {
        for (const f of ["interarrival", "arrivals_per_hour", "day_factor", "arrival_times", "group", ...RESTOCK_FIELDS]) setChange(`${p}.${f}`, null);
        if (e.target.value === "replay") {
          // The file says when parts come, so the source has no shifts of its own.
          const { file, column, unit } = newFileArgs();
          setChange(`${p}.arrival_times`, column ? { file, column, unit } : { file, unit });
          setChange(`${p}.schedule`, null);
        } else if (e.target.value === "profile") {
          setChange(`${p}.arrivals_per_hour`, { "08:00-12:00": 60, "12:00-17:00": 40 });
        } else if (e.target.value === "rates") {
          // Rates from a file (#316): its first column the periods, its last the rates.
          const f = state.data[0];
          const columns = f?.columns || [];
          setChange(`${p}.arrivals_per_hour`, { file: f?.path || "data/arrivals.csv", periods: columns[0] || "hour", column: columns[columns.length - 1] || "rate" });
        } else if (e.target.value === "restock") {
          const queue = Object.keys(tree.queues || {})[0] || "";
          setChange(`${p}.restocks`, queue);
          setChange(`${p}.reorder_point`, 20);
          setChange(`${p}.order_quantity`, 50);
          setChange(`${p}.lead_time`, "4 h");
        } else {
          setChange(`${p}.interarrival`, "exponential(1 min)");
        }
      }),
    },
    el("option", { value: "steady", selected: current === "steady" ? true : null }, "Steadily: a time between arrivals"),
    el("option", { value: "profile", selected: current === "profile" ? true : null }, "By time of day: arrivals per hour"),
    el("option", { value: "rates", selected: current === "rates" ? true : null }, "By time of day and weekday, from a data file"),
    el("option", { value: "restock", selected: current === "restock" ? true : null }, "When ordered: to keep a queue stocked"),
    el("option", { value: "replay", selected: current === "replay" ? true : null }, "At the times in a data file")));
  if (current === "restock") return el("div", {}, mode, restockFields(tree, p));
  if (current === "replay") {
    const path = `${p}.arrival_times`;
    const error = errorFor(path);
    return el("div", {}, mode,
      el("div", { class: `field dist${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
        el("label", {}, "Arrival times"),
        dataFileControls("f-arrival-times", replay, next => setChange(path, Object.fromEntries(Object.entries(next).filter(([, v]) => v != null && v !== "")))),
        el("div", { class: "hint" }, say("Times from the start of the run (00:00 of the first day). Every replication sees the same arrivals, and none come after the last time in the file. A part that can't get on delays the next.")),
        replayColumns(tree, path, replay),
        error ? el("div", { class: "message" }, error.message) : null));
  }
  if (current === "rates") return el("div", {}, mode, rateFileFields(`${p}.arrivals_per_hour`, profile), dayFactorField(tree, p));
  if (!profile) return el("div", {}, mode, distField("Time between arrivals", `${p}.interarrival`));
  const path = `${p}.arrivals_per_hour`;
  const rows = Object.entries(profile);
  const perDay = rows.reduce((sum, [period, rate]) => sum + periodHours(period) * (numberOf(rate, tree) ?? 0), 0);
  return el("div", {}, mode,
    periodsField({
      path, rows, id: "profile", addId: "add-period", error: errorFor(path) || errorFor(p),
      label: "Arrivals per hour, by time of day (every day)", valueLabel: "Arrivals per hour",
      newValue: 30, hint: say(`About ${Math.round(perDay)} parts a day. Outside these periods, none arrive.`),
    }),
    dayFactorField(tree, p));
}

/** A source's `day_factor` (#316): a formula of the date that multiplies its rates all day,
 *  such as a payday peak. */
function dayFactorField(tree, p) {
  const dated = Boolean(tree.experiment?.starts_on);
  return el("div", {},
    field("Rates on each day, times", `${p}.day_factor`, "formula", "day", "1"),
    el("div", { class: "hint" }, say(dated
      ? "A formula worked out at each midnight: if(day_of_month <= 5, 1.4, 1) brings 40% more on the 1st to the 5th. It reads day_of_month, month, days_in_month, weekday and the variables."
      : "A formula worked out at each midnight, such as if(weekday == fri, 1.2, 1). Give the run a date (Run: Starts on) to read day_of_month, month and days_in_month.")));
}

/** Arrivals per hour from a data file (#316): `{ file, periods, column }`, the same rates every
 *  day, or `{ file, periods, days: { mon: weekdays, ... } }`, a column for each weekday. */
function rateFileFields(path, rates) {
  const error = errorFor(path);
  const files = state.data;
  const columns = files.find(f => f.path === rates.file)?.columns || [];
  const write = next => setChange(path, Object.fromEntries(Object.entries(next).filter(([, v]) => v != null && v !== "")));
  const options = (value, blank) => [
    ...(blank ? [el("option", { value: "", selected: !value || null }, blank)] : []),
    ...(value && !columns.includes(value) ? [el("option", { value, selected: true }, `${value} (not in the file)`)] : []),
    ...columns.map(c => el("option", { value: c, selected: c === value || null }, c))];
  const pick = (id, label, value, onchange, blank) => el("label", { class: "param" }, label,
    el("select", { id, onchange: e => onchange(e.target.value || null) }, ...options(value, blank)));
  const byDay = Boolean(rates.days);
  const last = columns[columns.length - 1];
  return el("div", { class: `field dist${isChanged(path) ? " changed" : ""}${error ? " error" : ""}` },
    el("label", {}, say("Arrivals per hour, from a data file")),
    el("div", { class: "params" },
      el("label", { class: "param" }, "File",
        el("select", { id: "f-rates-file", onchange: e => write({ ...rates, file: e.target.value }) },
          ...(files.some(f => f.path === rates.file) ? [] : [el("option", { value: rates.file, selected: true }, `${rates.file} (not in the project)`)]),
          ...files.map(f => el("option", { value: f.path, selected: f.path === rates.file || null }, f.name)))),
      pick("f-rates-periods", say("Periods of the day, from"), rates.periods, v => write({ ...rates, periods: v })),
      el("label", { class: "param" }, say("Rates"),
        el("select", { id: "f-rates-by", onchange: e => write(e.target.value === "days"
          ? { ...rates, column: null, days: Object.fromEntries(WEEKDAYS.map(([d]) => [d, rates.column || last])) }
          : { ...rates, days: null, column: Object.values(rates.days || {})[0] || last }) },
          el("option", { value: "column", selected: !byDay || null }, say("The same every day")),
          el("option", { value: "days", selected: byDay || null }, say("A column for each weekday")))),
      byDay ? null : pick("f-rates-column", say("Arrivals per hour, from"), rates.column, v => write({ ...rates, column: v }))),
    byDay ? el("div", { class: "params" }, ...WEEKDAYS.map(([d, name]) => pick(`f-rates-${d}`, name, rates.days[d],
      v => write({ ...rates, days: Object.fromEntries(Object.entries({ ...rates.days, [d]: v }).filter(([, c]) => c)) }), say("closed")))) : null,
    el("div", { class: "hint" }, say("Each row is a period of the day, like 08:00-09:00, with its arrivals per hour. Outside the periods, and on a day without a column, none arrive.")),
    files.length ? null : el("p", { class: "hint" }, "Add the file under Definitions, in Data files, first."),
    error ? el("div", { class: "message" }, error.message) : null);
}

/** What else each row of a replayed arrivals file says (#316): its part
 *  type, its number of parts, and attributes, each from a column. */
function replayColumns(tree, path, replay) {
  const columns = state.data.find(f => f.path === replay.file)?.columns || [];
  if (columns.length < 2) return null;
  const others = columns.filter(c => c !== replay.column);
  const write = (key, value) => setChange(path, Object.fromEntries(Object.entries({ ...replay, [key]: value }).filter(([, v]) => v != null && v !== "" && !(typeof v === "object" && !Object.keys(v).length))));
  const pick = (id, label, value, onchange) => el("label", { class: "param" }, label,
    el("select", { id, onchange: e => onchange(e.target.value || null) },
      el("option", { value: "", selected: !value || null }, "—"),
      ...others.map(c => el("option", { value: c, selected: c === value || null }, c))));
  const attributes = attributesOf(tree);
  return el("div", { class: "params", style: "margin-top: 6px" },
    pick("f-arrival-times-type", say("Part type, from"), replay.type, v => write("type", v)),
    pick("f-arrival-times-quantity", say("Parts in the row, from"), replay.quantity, v => write("quantity", v)),
    ...attributes.map(a => pick(`f-arrival-times-attr-${a}`, `${a}, from`, replay.attributes?.[a],
      v => write("attributes", Object.fromEntries(Object.entries({ ...(replay.attributes || {}), [a]: v }).filter(([, c]) => c))))));
}

/** A restocking source: which queue it keeps stocked, when and how much it
 *  orders, and how long orders take. */
function restockFields(tree, p) {
  const queues = Object.keys(tree.queues || {});
  const upTo = getAt(tree, `${p}.order_up_to`) !== undefined;
  return el("div", { class: "group", id: "restock" },
    field("Keeps this queue stocked", `${p}.restocks`, "select", queues.length ? queues : [""]),
    field(say("Reorder point (parts in the queue and on the way)"), `${p}.reorder_point`, "int"),
    el("div", { class: "field" },
      el("label", { for: "f-order-kind" }, "Orders"),
      el("select", {
        id: "f-order-kind",
        onchange: e => batch(() => {
          const n = getAt(currentTree(), `${p}.order_quantity`) ?? getAt(currentTree(), `${p}.order_up_to`) ?? 50;
          setChange(`${p}.order_quantity`, e.target.value === "fixed" ? n : null);
          setChange(`${p}.order_up_to`, e.target.value === "up_to" ? Math.max(n, (getAt(currentTree(), `${p}.reorder_point`) ?? 0) + 1) : null);
        }),
      },
      el("option", { value: "fixed", selected: upTo ? null : true }, say("A fixed number of parts")),
      el("option", { value: "up_to", selected: upTo ? true : null }, "Enough to bring the stock up to a level"))),
    upTo ? field("Order up to", `${p}.order_up_to`, "int") : field(say("Parts per order"), `${p}.order_quantity`, "int"),
    distField("Lead time (from order to delivery)", `${p}.lead_time`),
    field("Check the stock every (empty: after every part taken)", `${p}.review_every`, "text", [], "after every part"));
}
