# Data files and tables (`tables`)

CSV files (or Excel workbooks) the model reads: observed times, group sizes, arrival times, and tables of values by part type or by an attribute. A file is saved with the project as soon as it's added, and every run keeps a copy of the files it read.

## Using observed data

- **`empirical(...)`** takes observed times and draws between them: sorted, the values split the range into gaps that are equally likely, and a draw falls uniformly inside its gap (Law's continuous empirical distribution). It never goes below the smallest value or above the largest. It needs at least two different values, and takes up to 10,000.
- **`discrete(...)`** draws only the values it lists. Give each a percentage (they must add up to 100%) or a plain weight (`2 min: 3, 5 min: 7`); values without probabilities are equally likely, so `discrete(...)` of observed values replays them as they are, repeats included.
- **`simulancer fit data.csv --column minutes`** suggests a distribution for a column of observed durations, in a CSV file or a workbook's sheet (`data.xlsx#Times`): it fits exponential, uniform, triangular, PERT, normal, lognormal, gamma and Weibull (and a beta, when none of them is close, or one of them with a [fixed time added](../models.md#distributions), when it's clearly closer), ranks them by how far each is from the data (the Kolmogorov-Smirnov distance), and prints each as the expression to paste. `--empirical` prints the values as `empirical(...)` instead. See [Command line](../cli.md#fit).
- **On the Modeling page**, every time distribution has **Fit from data…**: pick a CSV file, choose the column and the unit its values are in, and the same ranking appears; **Use** puts a distribution (or the values as they are, up to 1,000 of them) in the model. The file isn't kept: only the expression goes into the model.
- **A column of a data file:** `empirical` and `discrete` can read their values from a CSV file instead of listing them, so long series stay out of the model:

  ```yaml
  process_time: "empirical(file: data/service.csv, column: minutes, unit: min)"
  ```

  - `file` is a path relative to the model file (in a project, to the project folder), inside it: `data/service.csv`, not `../service.csv`. CSV, TSV or plain text, separated by commas, semicolons or tabs, with a decimal comma when the separator isn't a comma. A first row that isn't numbers is the header.
  - **An Excel workbook** (`.xlsx`) works too, without exporting it: `data/plant.xlsx` reads its first sheet, and `data/plant.xlsx#Times` the sheet named Times, with the same rules for the header and columns. Formulas are read as the values Excel saved with them; a cell formatted as a date or a time is read as Excel stores it, a number of days (`unit: d`), so format durations as plain numbers. A cell holding an error (`#DIV/0!`) stops the model with the cell's address. On the Modeling page, adding a workbook in the **Data** tab saves each sheet with data as a CSV file of its own (`plant-times.csv`, `plant-loads.csv`), so the project's history shows what changed in it. **Fit from data…** takes a workbook too, and asks for its sheet when it has several. A workbook may have up to 50 sheets and unpack to up to 128 MB, and a sheet up to 2 million filled cells and 32 MB as CSV; a bigger one is refused with the limit it passed, and works as CSV files instead.

    ![Fit from data with a workbook: its sheet, its column and the ranked distributions](../images/fit-workbook.webp)
  - `column` is a header name or a position (`2`); a file with one column doesn't need it. Blank cells are skipped. Up to a million values.
  - `unit` is the unit of the file's numbers (`s`, `min`, `h`, `d`); without it, the model's `units.time`.
  - **A distribution fitted when the model loads:** `fit:` in place of `file:`, with any of the distributions `simulancer fit` tries: `lognormal(fit: data/service.csv, column: minutes, unit: min)` is the lognormal that fits the column, worked out each time the model loads, the same as the one `simulancer fit` would print. Change the file and the model follows; [input uncertainty](../methods/input-uncertainty.md) refits it on each resample, so a distribution fitted to 30 values carries their uncertainty. A distribution that can't fit the data (a lognormal with a zero in the column, a normal too close to zero) is an error naming why. It's always fitted without a fixed time added: when `simulancer fit` suggests one, paste its expression. On the Modeling page it's a **Draw** choice of **From a data file**: *From a lognormal fitted to them*.
  - `discrete(file: ...)` draws only the values in the file, each as often as it appears there. For a count (`group`), the values must be whole numbers: `group: "discrete(file: data/truck_loads.csv)"`.
  - On the Modeling page, data files are under **Definitions › Data files**, and every time distribution offers **From a data file**. A project keeps its data files in its `data/` folder; each is saved as a version as soon as it's added, and every run keeps a copy of the files it read, so its results can always be traced to the data.

Which to use: a fitted distribution smooths the data and can draw values a little outside what was observed, which suits most process times. `empirical` keeps the shape of the data when no distribution fits. `discrete` suits values that only come in steps, like a fixed set of recipes.

## Tables (`tables`)

Product data often lives in a spreadsheet: a process time per product, a due-date allowance per customer class. A **table** reads it from a CSV file kept with the model, so it isn't copied into the model by hand:

```yaml
tables:
  products: { file: data/products.csv, key: product }               # rows by part type
  allowance: { file: data/allowance.csv, key: class, by: priority }  # rows by an attribute
servers:
  cut: { process_time: products.cut_time }                          # a time per part type
sources:
  orders: { creates: { frame: 0.6, fork: 0.4 }, interarrival: "5 min", sets: { due: "now + allowance.hours * 1 h" } }
```

```text
product;cut_time [min];batch        class,hours
frame;2,5;10                        1,4
fork;1,5;20                         3,8
                                    5,24
```

- **The file** has a header. `key` names the column that finds a part's row; the other columns are values: plain numbers, or times when their header has a unit in brackets (`cut_time [min]`) or the table says so (`units: { cut_time: min }`, in `s`, `min`, `h` or `d`). Separators and decimal commas as for [data files](#using-observed-data).
- **By part type** (the default): the key column names part types. Rows for types the model doesn't have are skipped. **By an attribute** (`by: priority`, a plain-number attribute): the key column holds numbers, and a part's row is the last one whose key is at or below its value, or the first row when it's below them all, like a step: classes 1 and 2 get 4 h, 3 and 4 get 8 h, 5 and up 24 h.
- **In formulas,** `table.column` is the column's value for the part, anywhere a formula goes: `sets`, routing conditions, a measure's `record` or `when`. A table by part type needs a row for every part type for that. Its columns' names are its header's, without the unit, so they follow the rule for names.
- **As a time per part type,** a time column of a table by part type stands in for a process time: `process_time: products.cut_time` is the same as `{ frame: "2.5 min", fork: "1.5 min" }`. Types without a row have no time, which is an error if they get to the server.
- **Read once,** when the model loads, and copied into each run as data files are, so results can be traced to the data. Nothing writes to a table during a run: the event log and the result files carry what a run produces.
- **On the Modeling page:** under **Definitions › Data files**, **Use as a table…** turns a file into a table, with its key column and how rows are found. A server's process time offers **A table's column, per part type**.

### Values written in the model

`rows` writes a table's values in the model: a row's key, then its columns. With a file, they replace the file's, one value at a time; without one, they're the whole table:

```yaml
tables:
  products:
    file: data/products.csv
    key: product
    rows: { frame: { cut_time: 2.5 } }      # the file's value, written here to be a decision
  allowance:
    by: priority
    rows: { 1: { hours: 4 }, 3: { hours: 8 }, 5: { hours: 24 } }
  setups:
    units: { time: min }
    rows: { frame: { time: 5 }, fork: { time: 3 } }
```

- **A value written here has a path,** `tables.products.rows.frame.cut_time`, so it can be a decision, a scenario's change or a value to calibrate.
- **Plain numbers, in the column's unit:** 2.5 above is 2.5 minutes, because the file's column is `cut_time [min]`. Without a file, `units` says so. A value can also be a [formula over the variables](variables.md#numbers-that-follow-a-variable).
- **Rows** are named by part type, or by number with `by`. One the file lacks is added, and then needs every column.
- **On the Modeling page:** in the file's card under **Definitions › Data files**, pick a row and a column, then **Change this value**. **⚑ Make this a decision** is under each value changed.
