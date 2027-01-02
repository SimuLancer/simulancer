# Architecture

SimuLancer is one Rust workspace with three crates, a web app compiled into the binary, and plain files on disk. This page is the map: what lives where, how a model becomes results, and the rules that keep results reproducible.

```text
model.yaml ──> simulancer-model ──> Spec ──> simulancer-engine ──> results per replication
  (YAML,        (parse, check,      (standard   (events, random        │
   units)        convert units)      units)      streams, stats)       ▼
                                                              simulancer (CLI and server)
                                                              measures, checks, files:
                                                              summary.json, replications.csv,
                                                              report.html, events.jsonl
```

## The crates

### `simulancer-engine` (`crates/engine`)

The simulation core. It knows nothing about files, YAML or units: time is integer microseconds (`SimTime`), lengths are meters, and every input is a `Spec`.

| Module | What it does |
|---|---|
| `spec` | The validated model the engine runs: sources, servers, conveyors (and queues and transports, which are kinds of connection), sinks, resources, schedules, vehicles, lines, the experiment. Objects refer to each other by index. |
| `sim` | One replication. `sim.rs` has the state of every object and the event loop, and its header lists the rules (blocking after service, accumulating conveyors, failures, shifts, resources, routing). What each kind of object does is a file in `sim/`: `sources`, `servers`, `connections`, `resources`, `vehicles`, `failures`, `schedules`..., with the setup in `start` and what's measured in `statistics`. |
| `time` | `SimTime`, the clock's integer microseconds. |
| `events` | The future event list. Events at the same time run in the order they were scheduled. |
| `rng` | Random numbers (xoshiro256++) and every distribution, implemented here so a seed gives the same results whatever the dependency versions. |
| `stats` | Means with Student-t intervals, with the t quantile computed here. |
| `experiment` | Replications in parallel, with results independent of the thread count. |
| `limits` | What stops a replication before its end: parts piling up without limit, a clock that stops moving, or whoever started the run. |
| `results`, `trace` | What a replication measures, and the events an observer (the event log, the animation) can follow. |
| `measuring` | The model's own measures (`measures:`): clocks and counts as parts enter and leave the objects they name. |

### `simulancer-model` (`crates/model`)

Turns text into a `Spec`, or into a list of problems with their line and column.

| Module | What it does |
|---|---|
| `raw` | The YAML as written, one-to-one; unknown keys are errors. |
| `build` | Checks everything (names, connections, units, reachability, part types, stock, carried resources) and builds the `Spec`, collecting every problem instead of stopping at the first. `build.rs` has the order of the steps; each kind of object and shared notion is a file in `build/` (`servers`, `queues`, `sources`, `routing`, `times`...), and `build/checks` has the checks that need the whole model. |
| `units` | Quantities with units, converted once, at load time. The only place that knows about units. |
| `expr`, `formula` | Distribution expressions (`triangular(1 min, 2 min, 4 min)`) and attribute formulas (`rework >= 2 and type == frame`). |
| `data`, `fitting` | The data files a model reads, and fitting distributions to them. |
| `scenario` | Scenario files: a base model plus changes at dotted paths, with errors pointing at the change. |
| `layout` | `*.layout.yaml`: where things are drawn. The engine never reads it. |
| `diagnostic`, `messages` | A problem with its line and column, and mistakes in a model's shape said in the model's terms. |
| `yaml_out` | Writes a model tree back as readable YAML, for the Modeling page's saves. |

### `simulancer` (`crates/cli`)

The binary: the command line, the server and everything around a run.

| Module | What it does |
|---|---|
| `main` | The commands: `validate`, `run`, `compare`, `test`, `fit`, `calibrate`, `serve` and `reset-password`. |
| `runner` | Runs a model's experiment into a results folder; shared by `run` and the server. |
| `files`, `workbook` | Load models, scenarios and layouts from files, and read a sheet of an Excel workbook as a data file. |
| `fit`, `calibrate` | The commands that suggest a distribution for observed durations, and the values of a model's numbers that bring its results closest to the real system's. |

**What a run reports** (`results/`):

| Module | What it does |
|---|---|
| `measures` | Turns replication results into named measures with units (throughput, busy, waiting time...). |
| `output`, `report.html` | The result files, and the self-contained HTML report (a template with the results embedded as JSON). |
| `report` | The tables `run` and `compare` print. |
| `columnar`, `excel` | Results and the event log as Parquet files, and results as Excel workbooks. |
| `line`, `over_time` | The V-graph of a serial line, and variables and `track` measures over the run. |

**What a run says about itself** (`checks/`):

| Module | What it does |
|---|---|
| `warmup`, `precision` | The warm-up check (Welch, MSER) and the replications check. |
| `expect`, `observed` | A model's expected results (checked on every run, and by `test`), and the comparison with what the real system did. |
| `overload`, `after_run` | Servers that more parts reach than they can take, and mistakes only the results show. |
| `uncertainty` | How much the size of the observed data's sample adds to the results' uncertainty. |

**Comparing** (`compare.rs` and `compare/`): paired comparisons on common random numbers. `plain` puts them in plain language for the Simulation page, `rank` says which of several alternatives does best, and `kn` selects the best in stages (Kim and Nelson).

**Projects** (`projects.rs` and `projects/`): projects as git repositories (save = commit, publish = tag). `decisions` is what a project exposes to managers, `scenarios` what they saved, and `markdown` renders its documentation.

**The server** (`server.rs` and `server/`): `server.rs` has the options of `serve`, the routes, what the server keeps in memory and who gets an answer. The rest is a file per subject:

| Module | What it does |
|---|---|
| `projects`, `saving`, `documentation`, `data_files` | A project's routes: listing and creating, the Modeling page's changes, its pages and images, its data files. |
| `load` | Loads a project's model at a version, with changes applied. |
| `queue`, `runs`, `workbooks` | The queue of runs and what each keeps on disk, their routes, and their results as Excel workbooks. |
| `scenarios`, `comparisons`, `select` | Managers' scenarios, comparing them, and finding the best in stages. |
| `fit` | The Modeling page's *Fit from data*. |
| `accounts`, `login` | The accounts people sign in with, who has access to each project, and their HTTP side. |
| `access` | What each request takes: a project's Modeling page, its Simulation page, or managing it. |
| `roles` | Modelers and deciders, from a header the reverse proxy sets. |
| `guard` | Keeps other websites from using the server through someone's browser. |
| `pages`, `docs_site` | The web pages, and this documentation at `/docs/`. |
| `errors` | Answers that say what's wrong. |
| `tests/` | Tests that drive the HTTP API in-process, by the same subjects. |

**The pages** (`web/`) are plain HTML, CSS and JavaScript, compiled into the binary. No build step, no npm, nothing loaded from the internet. The Modeling page's scripts are in `web/modeling/`, one file per subject (the diagram, servers, data files...); they share one scope, and `modeling.html` loads them in order: `state.js` first, `start.js` last.

## On disk

```text
<data>/
  projects/<id>/        one git repository per project
    project.yaml          name, which file is the model, decisions and results
    model.yaml            the model
    model.layout.yaml     its drawing (optional)
    README.md             its documentation's home page (optional)
    docs/*.md             its other pages (optional)
    docs/images/          images the pages show (optional)
  projects/.archive/    archived projects
  scenarios/<id>.json   managers' scenarios for each project
  runs/<run>/           each run's result files and run.json
  runs/comparisons/     each comparison
```

There's no database. Runs come back after a restart from their `run.json`; projects are read from git, at a tag for published versions, so later edits never change what managers see.

## Reproducibility

- **Integer time.** Simultaneous events are exactly simultaneous, and the tie rule is fixed.
- **Named random streams.** Each stream comes from the seed, the replication number and the name of the object that draws from it. Changing one object doesn't change another's random numbers, which is what makes comparisons fair.
- **No hidden state.** The same model, seed and version give byte-identical result files, on any number of threads. Every example's results are pinned in `tests/pinned/` and checked on every build.

## Where to start

- A new **modeling feature** usually touches `raw` (the key), `build` (checks and conversion), `spec` and `sim` (the behavior), `measures` (what it reports), a case in `crates/engine/tests/`, and its page in the docs ([objects](objects/servers.md) or [definitions](definitions/resources.md)).
- A new **result** touches `results/measures.rs`, maybe the report template, and [Results](results.md).
- A new **page feature** touches `server.rs` (the route), the subject's file in `server/` and `web/`, with a browser test in `tests/ui/test_ui.py`.
