"use strict";
// Data files: the project's list, the controls that read them, fitting a distribution, and tables.

/** The files a data picker takes: text tables, and Excel workbooks. */
const DATA_FILE_TYPES = ".csv,.tsv,.txt,.xlsx,text/csv,text/plain,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const isWorkbook = file => /\.xlsx$/i.test(file.name);

/** A file's contents for the API: `{ text }`, or `{ base64 }` for a workbook. */
async function fileContents(file) {
  if (!isWorkbook(file)) return { text: await file.text() };
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return { base64: btoa(binary) };
}

/** Opens the system's file dialog; the chosen file goes to fitDialog. */
function pickDataFile(label, path) {
  const input = el("input", { type: "file", accept: DATA_FILE_TYPES, style: "display: none" });
  input.addEventListener("change", async () => {
    const file = input.files[0];
    input.remove();
    if (file) fitDialog(label, path, file.name, await fileContents(file));
  });
  document.body.append(input);
  input.click();
}

/** Uploads a file through the system's file dialog, as `name` if given (to replace one). */
function addDataFile(name = null) {
  const input = el("input", { type: "file", accept: DATA_FILE_TYPES, style: "display: none" });
  input.addEventListener("change", async () => {
    const file = input.files[0];
    input.remove();
    if (!file) return;
    // A workbook is saved as a CSV file per sheet with data.
    const { ok, data } = await api("POST", `projects/${encodeURIComponent(state.project)}/data`, { name: name || file.name, ...await fileContents(file) });
    await dataSaved(ok, data, ok ? `${data.saved.message}: saved as a new version.` : null);
  });
  document.body.append(input);
  input.click();
}

async function removeDataFile(f) {
  if (!confirm(`Remove ${f.name} from the project? Earlier versions and runs keep their copy.`)) return;
  const { ok, data } = await api("DELETE", `projects/${encodeURIComponent(state.project)}/data/${encodeURIComponent(f.name)}`);
  await dataSaved(ok, data, ok ? `${data.saved.message}.` : null);
}

/** After adding or removing a file: the new list, and the history with its version. */
async function dataSaved(ok, data, text) {
  if (ok) {
    state.data = data.files;
    const { data: detail } = await api("GET", `projects/${encodeURIComponent(state.project)}`);
    if (detail?.history) state.detail.history = detail.history;
    state.message = { kind: "ok", text };
    scheduleCheck();
  } else {
    state.message = { kind: "error", text: data?.error || "The file couldn't be saved." };
  }
  render();
}

/** The project's data files, in the properties panel (Definitions › Data files). */
function dataPanel(tree) {
  const users = dataUsers(tree);
  const kb = bytes => bytes < 1024 ? `${bytes} bytes` : `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`;
  const card = f => {
    const used = users[f.path] || [];
    return el("div", { class: "option data-file", id: `data-${f.name}` },
      el("div", { class: "row data-head" },
        el("div", {},
          el("b", {}, f.name),
          el("p", { class: "hint" }, `${f.rows.toLocaleString("en")} rows · ${f.columns.length === 1 ? "one column" : `columns ${f.columns.join(", ")}`} · ${kb(f.bytes)}`)),
        el("div", { class: "row" },
          el("button", { onclick: () => addDataFile(f.name), title: `Upload a new ${f.name} in its place` }, "Replace…"),
          el("button", {
            class: "link danger", disabled: used.length || null, onclick: () => removeDataFile(f),
            title: used.length ? "The model reads it: change what uses it first" : `Remove ${f.name} from the project`,
          }, "Remove"))),
      el("p", {}, used.length
        ? el("span", {}, "Read by ", ...used.flatMap((u, i) => [i ? ", " : "", el("b", {}, u)]), ".")
        : el("span", { class: "hint" }, "Not read by the model yet: pick ", el("b", {}, "From a data file"), " for a time, or ",
          el("b", {}, "At the times in a data file"), say(" for how parts arrive at a source, or use it as a table."))),
      tableControls(tree, f),
      el("pre", { class: "data-preview" }, f.preview.join("\n") + (f.rows > f.preview.length - 1 ? "\n…" : "")));
  };
  // Tables written in the model, with no file (#314).
  const written = Object.entries(tree.tables || {}).filter(([, t]) => !t.file).map(([name, t]) =>
    el("div", { class: "option data-file", "data-table": name },
      el("p", {}, "Table ", el("b", {}, name), ", written in the model. Formulas read ",
        ...tableHeader(t).flatMap((c, i) => [i ? ", " : "", el("code", {}, `${name}.${c}`)]), "."),
      tableCells(tree, name, t, tableHeader(t))));
  return el("div", { class: "data-files" },
    el("button", { class: "primary", id: "data-add", onclick: () => addDataFile() }, "Add a CSV file…"),
    state.data.length
      ? el("div", { class: "stack" }, ...state.data.map(card))
      : el("div", { class: "data-empty", id: "data-empty" },
        el("p", {}, "No data files yet. Add one to use observed values as they are, instead of a fitted distribution, or to replay arrivals as they happened."),
        el("p", { class: "hint" }, "One value per row, in a column with a name in the first row. Separated by commas, semicolons or tabs; a decimal comma is fine with semicolons.")),
    ...written);
}

/** Where the model reads each data file: path -> ["desk: process time", ...]. */
function dataUsers(tree) {
  const users = {};
  const add = (file, where) => (users[file] ||= []).push(where.split(".").slice(1).join(": ").replaceAll("_", " "));
  (function walk(value, path) {
    if (typeof value === "string") {
      const f = parseFileDistribution(splitFixed(value)?.drawn ?? value);
      if (f) add(f.file, path);
      const group = value.match(/^discrete\(\s*file:\s*([^,)]+)/);
      if (group && !f) add(group[1].trim(), path);
    } else if (value && typeof value === "object") {
      for (const [k, v] of Object.entries(value)) {
        if (k === "arrival_times" && v?.file) add(v.file, `${path}.arrival times`);
        else if (k === "arrivals_per_hour" && v?.file) add(v.file, `${path}.arrivals per hour`);
        else if (path === "tables" && v?.file) add(v.file, `tables.table ${k}`);
        else walk(v, path ? `${path}.${k}` : k);
      }
    }
  })(tree, "");
  return users;
}

const FIT_UNITS = [["s", "seconds"], ["min", "minutes"], ["h", "hours"], ["d", "days"]];

/** The ranked distributions for a column of a file (`{ text }` or a workbook's
 *  `{ base64 }`); one click puts one in the model. */
function fitDialog(label, path, name, contents) {
  const tree = currentTree();
  const fit = { sheet: null, column: null, unit: FIT_UNITS.some(([u]) => u === tree.units?.time) ? tree.units.time : "min" };
  const body = el("div", { class: "fit-body" }, el("p", { class: "hint" }, "Fitting…"));
  const dialog = el("dialog", { class: "fit-dialog", "aria-label": `Fit ${label} from ${name}` },
    el("h3", {}, `${label}: fit from ${name}`),
    body,
    el("div", { class: "row fit-actions" }, el("button", { onclick: () => dialog.close() }, "Cancel")));
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();

  const use = expression => { dialog.close(); setChange(path, expression); };
  async function refresh() {
    const { ok, data } = await api("POST", "fit", { name, ...contents, sheet: fit.sheet, column: fit.column, unit: fit.unit });
    body.replaceChildren();
    if (!ok) {
      body.append(el("p", { class: "message" }, data?.error || "Couldn't read the file."));
      return;
    }
    const controls = el("div", { class: "row fit-controls" });
    if (data.sheets?.length > 1) {
      controls.append(el("label", {}, "Sheet",
        el("select", { id: "fit-sheet", onchange: e => { fit.sheet = e.target.value || null; fit.column = null; refresh(); } },
          el("option", { value: "", selected: !data.sheet || null, disabled: true }, "Pick a sheet"),
          ...data.sheets.map(s => el("option", { value: s, selected: s === data.sheet || null }, s)))));
    }
    if (!data.sheet && data.sheets?.length > 1) {
      body.append(controls, el("p", { class: "hint" }, `${name} has ${data.sheets.length} sheets with data: pick the one with the durations.`));
      return;
    }
    if (data.columns.length > 1) {
      controls.append(el("label", {}, "Column",
        el("select", { id: "fit-column", onchange: e => { fit.column = e.target.value || null; refresh(); } },
          el("option", { value: "", selected: !data.column || null, disabled: true }, "Pick a column"),
          ...data.columns.map(c => el("option", { value: c, selected: c === data.column || null }, c)))));
    }
    controls.append(el("label", {}, "The values are in",
      el("select", { id: "fit-unit", onchange: e => { fit.unit = e.target.value; refresh(); } },
        ...FIT_UNITS.map(([u, words]) => el("option", { value: u, selected: u === fit.unit || null }, words)))));
    body.append(controls);
    if (!data.column) {
      body.append(el("p", { class: "hint" }, `${name} has ${data.columns.length} columns: pick the one with the durations.`));
      return;
    }
    body.append(el("p", {}, `${data.count} values: mean ${data.mean}, std. deviation ${data.sd}, from ${data.min} to ${data.max}.`));
    const best = data.candidates[0];
    if (best && best.p < 0.05) {
      body.append(el("p", { class: "message" }, "Even the best fit is far from the data: consider using the values as they are."));
    }
    const round = v => v.toFixed(3);
    body.append(el("div", { class: "table-wrap" }, el("table", { class: "compare-table fit-table" },
      el("thead", {}, el("tr", {}, ...["Distribution", "KS distance", "p", "Mean", "Std. deviation", ""].map(h => el("th", {}, h)))),
      el("tbody", {}, ...data.candidates.map((c, i) => el("tr", {},
        el("td", {}, el("code", {}, c.expression), i === 0 ? el("div", { class: "best-tag" }, "best fit") : null),
        el("td", {}, round(c.ks)), el("td", {}, round(c.p)), el("td", {}, c.mean), el("td", {}, c.sd),
        el("td", {}, el("button", { class: i === 0 ? "primary" : null, onclick: () => use(c.expression) }, "Use")))),
        el("tr", {},
          el("td", { colspan: 5 }, el("b", {}, "The values as they are"),
            el("div", { class: "hint" }, data.empirical
              ? `empirical(...) with all ${data.count} values: no distribution assumed, but nothing outside ${data.min} to ${data.max}.`
              : `Over ${data.empirical_max} values would make the model too long to read: use a fitted distribution, or a sample of the values.`)),
          el("td", {}, el("button", { disabled: !data.empirical || null, onclick: () => use(data.empirical) }, "Use")))))));
    body.append(el("p", { class: "hint" },
      "The KS distance is the largest gap between the fitted and the observed distribution: smaller is better. ",
      "The p-values are optimistic, since each distribution's parameters come from the same data: read them as a ranking, not a test.",
      data.count < 30 ? ` With only ${data.count} values, several distributions may fit equally well.` : ""));
  }
  refresh();
}

/** `empirical(file: data/x.csv, column: minutes, unit: min)` -> { draw, file, column, unit }, or null. */
/** Distributions the model can fit to a data file when it loads (#324). */
const FITTABLE = ["exponential", "uniform", "triangular", "pert", "beta", "normal", "lognormal", "gamma", "weibull"];

function parseFileDistribution(text) {
  const m = String(text).trim().match(/^([a-z]+)\(\s*((?:file|fit):.*)\)$/);
  if (!m) return null;
  const fitted = m[2].startsWith("fit:");
  if (fitted ? !FITTABLE.includes(m[1]) : !["empirical", "discrete"].includes(m[1])) return null;
  const args = { draw: m[1], file: "", column: null, unit: null };
  for (const part of m[2].split(",")) {
    const [key, ...rest] = part.split(":");
    const value = rest.join(":").trim();
    const name = key.trim() === "fit" ? "file" : key.trim();
    if (!["file", "column", "unit"].includes(name)) return null;
    args[name] = value;
  }
  return args;
}

/** `empirical(file: ...)`, `discrete(file: ...)`, or a distribution fitted
 *  to the file when the model loads: `lognormal(fit: ...)`. */
function formatFileDistribution({ draw = "empirical", file, column, unit }) {
  const key = FITTABLE.includes(draw) ? "fit" : "file";
  return `${draw}(${key}: ${file}${column ? `, column: ${column}` : ""}${unit ? `, unit: ${unit}` : ""})`;
}

/** A first choice of file, column and unit: the first data file, its last column. */
function newFileArgs(draw) {
  const f = state.data[0];
  const units = currentTree().units?.time;
  return {
    draw,
    file: f ? f.path : "data/times.csv",
    column: f && f.columns.length > 1 ? f.columns[f.columns.length - 1] : null,
    unit: FIT_UNITS.some(([u]) => u === units) ? units : "min",
  };
}

/** Which data file, which of its columns, and their unit (and, for a distribution,
 *  how to draw from the values). `args` is { file, column, unit, draw? }. */
function dataFileControls(id, args, onchange, withDraw = false) {
  const files = state.data;
  const set = (key, value) => {
    const next = { ...args, [key]: value };
    // Another file: its last column, if it has several (the first is often a name or a date).
    if (key === "file") {
      const columns = files.find(f => f.path === value)?.columns || [];
      next.column = columns.length > 1 ? columns[columns.length - 1] : null;
    }
    onchange(next);
  };
  const chosen = files.find(f => f.path === args.file);
  const columns = chosen ? chosen.columns : [];
  const select = (key, label, options, value) => el("label", { class: "param" }, label,
    el("select", { id: `${id}-${key}`, onchange: e => set(key, e.target.value || null) },
      ...options.map(([v, text]) => el("option", { value: v, selected: v === (value ?? "") || null }, text))));
  const fileOptions = files.map(f => [f.path, f.name]);
  if (!chosen) fileOptions.unshift([args.file, `${args.file} (not in the project)`]);
  const columnOptions = columns.length > 1 || args.column
    ? [...(args.column && !columns.includes(args.column) ? [[args.column, `${args.column} (not in the file)`]] : []), ...columns.map(c => [c, c])]
    : [["", "the only column"]];
  return el("div", { class: "params" },
    select("file", "File", fileOptions, args.file),
    select("column", "Column", columnOptions, args.column),
    select("unit", "The values are in", FIT_UNITS.map(([u, words]) => [u, words]), args.unit),
    withDraw ? select("draw", "Draw", [["empirical", "Between values"], ["discrete", "Only these values"],
      ...FITTABLE.map(n => [n, `From a ${n} fitted to them`])], args.draw) : null,
    files.length ? null : el("p", { class: "hint" }, "Add the file under Definitions, in Data files, first."));
}

/** A data file used as a table (`tables:`): its key column and how rows are found, or a
 *  button to use it as one. Formulas read its columns as `table.column` (#190). */
function tableControls(tree, f) {
  const entry = Object.entries(tree.tables || {}).find(([, t]) => t.file === f.path);
  const header = f.columns.map(c => c.replace(/\s*\[.*\]\s*$/, ""));
  if (!entry) {
    if (f.columns.length < 2 || /^\d+$/.test(f.columns[0])) return null;
    const base = f.name.replace(/\.[^.]*$/, "").toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^[^a-z_]+/, "") || "table";
    let name = base;
    for (let i = 2; allNames(tree).includes(name) || name in (tree.tables || {}) || attributesOf(tree).includes(name); i++) name = `${base}_${i}`;
    // A change can't add a key under a map that isn't there: the first table adds `tables`.
    const table = { file: f.path, key: header[0] };
    return el("button", { class: "link", "data-use-table": f.name,
      onclick: () => tree.tables ? setChange(`tables.${name}`, table) : setChange("tables", { [name]: table }) }, "Use as a table…");
  }
  const [name, t] = entry;
  const p = `tables.${name}`;
  const numbers = attributesOf(tree).filter(a => typeof tree.attributes[a]?.default === "number" || /^-?\d+(\.\d+)?$/.test(String(tree.attributes[a]?.default ?? "")));
  const values = header.filter(c => c !== t.key);
  return el("div", { class: "table-use", "data-table": name },
    el("p", {}, "Table ", el("b", {}, name), ". Formulas read ", ...values.flatMap((c, i) => [i ? ", " : "", el("code", {}, `${name}.${c}`)]), "."),
    el("div", { class: "row" },
      field("Key column", `${p}.key`, "select", header),
      field("Rows found by", `${p}.by`, "select", ["part type", ...numbers], null,
        v => { if (v === "part type") setChange(`${p}.by`, null); })),
    el("p", { class: "hint" }, t.by
      ? say(`The last row whose key is at or below the part's ${t.by}.`)
      : say("The row whose key column names the part's type. A time column (a unit in its header, like cut_time [min]) can be a process time per part type.")),
    tableCells(tree, name, t, values, f),
    el("button", { class: "link danger", onclick: () => setChange(Object.keys(tree.tables).length > 1 ? p : "tables", null) }, "Stop using it as a table"));
}

/** The columns a table's `rows` name. */
const tableHeader = t => [...new Set(Object.values(t.rows || {}).flatMap(row => Object.keys(row || {})))];

/** A table's values written in the model (#314), each of which can be a
 *  decision, and a row of controls to write another. Over a file (`f`), they
 *  replace the file's. */
function tableCells(tree, name, t, columns, f = null) {
  const p = `tables.${name}.rows`;
  const cells = Object.entries(t.rows || {}).flatMap(([row, values]) => Object.keys(values || {}).map(c => [row, c]));
  const write = (row, column, value) => setChange(p, { ...t.rows, [row]: { ...t.rows?.[row], [column]: value } });
  const drop = (row, column) => {
    const rows = clone(t.rows);
    delete rows[row][column];
    if (!Object.keys(rows[row]).length) delete rows[row];
    setChange(p, Object.keys(rows).length ? rows : null);
  };
  // What the file has there, if its first lines show it.
  const inFile = (row, column) => {
    // The separator the header uses most, as when the file is read: `0,8;0,9` has decimal commas.
    const first = f?.preview?.[0] ?? "";
    const separator = [",", ";", "\t"].reduce((a, b) => first.split(b).length > first.split(a).length ? b : a);
    const lines = (f?.preview || []).map(l => l.split(separator).map(x => x.trim().replace(/^"(.*)"$/, "$1")));
    const header = (lines[0] || []).map(h => h.replace(/\s*\[.*\]\s*$/, ""));
    const line = lines.slice(1).find(l => l[header.indexOf(t.key)] === row);
    return line?.[header.indexOf(column)] ?? "";
  };
  const rowInput = t.by
    ? el("input", { "data-cell-row": name, "aria-label": `Row (${t.by})`, placeholder: t.by, inputmode: "decimal", style: "max-width: 90px" })
    : el("select", { "data-cell-row": name, "aria-label": "Row" }, typesOf(tree).map(x => el("option", { value: x }, x)));
  const columnInput = el("select", { "data-cell-column": name, "aria-label": "Column" }, columns.map(c => el("option", { value: c }, c)));
  const add = () => {
    const row = rowInput.value.trim(), column = columnInput.value;
    if (row && column) write(row, column, numberOrFormula(String(t.rows?.[row]?.[column] ?? inFile(row, column))));
  };
  const error = errorFor(p);
  return el("div", { class: "table-cells" },
    // A key with a dot in it (a row at 2.5) can't be a path of its own.
    ...cells.map(([row, c]) => el("div", { class: "row", style: "align-items: end" },
      row.includes(".") ? el("p", {}, `${row}, ${c}: ${t.rows[row][c]}`) : field(`${row}, ${c}`, `${p}.${row}.${c}`, "number"),
      f ? el("button", { style: "flex: 0", title: `Use the file's ${c} for ${row}`, "data-cell-drop": `${row}.${c}`, onclick: () => drop(row, c) }, "Use the file's") : null)),
    f && columns.length ? el("div", { class: "row", style: "align-items: center" }, rowInput, columnInput,
      el("button", { class: "link", "data-cell-add": name, onclick: add }, "Change this value")) : null,
    f ? el("p", { class: "hint" }, "A value changed here replaces the file's, and can be a decision.") : null,
    error && !cells.some(([row, c]) => errorFor(`${p}.${row}.${c}`)) ? el("div", { class: "message" }, error.message) : null);
}

/** `table.column` for the columns of the model's tables found by `by` ("type" or an
 *  attribute), from the project's data files (the key column left out). */
function tableColumns(tree, by) {
  return Object.entries(tree.tables || {}).filter(([, t]) => by === "type" ? !t.by : t.by === by).flatMap(([name, t]) => {
    const f = t.file ? state.data.find(d => d.path === t.file) : { columns: tableHeader(t) };
    return (f?.columns || []).map(c => c.replace(/\s*\[.*\]\s*$/, "")).filter(c => c !== t.key).map(c => `${name}.${c}`);
  });
}
