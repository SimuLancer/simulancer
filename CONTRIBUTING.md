# Contributing to SimuLancer

Thanks for helping. This file says how to build and test SimuLancer, how a pull request should look, and where to find out why things are the way they are. For how the code fits together, read [Architecture](docs/architecture.md) first.

## Build and test

You need stable Rust ([rustup](https://rustup.rs)) and git. The browser tests also need Firefox and Python 3; the docs need Python and `requirements-docs.txt`.

```sh
cargo build                       # debug build; the engine is optimized even here
cargo test --workspace            # unit, engine validation, CLI, server and pinned-results tests
cargo fmt --all                   # CI fails on unformatted code
cargo clippy --workspace --all-targets
tests/ui/run.sh                   # browser tests: the animation's replay, then the web pages
```

The Python package is in `python/`, and its pages in `docs/python/`. With [uv](https://docs.astral.sh/uv/), test it against the binary you just built:

```sh
cd python
SIMULANCER_BIN=../target/debug/simulancer uv run pytest    # the examples in its pages run too
uv run ruff check . && uv run ruff format --check .
```

CI runs all of these, plus `simulancer validate` on every example. Run fmt and clippy before you push.

### Tests you should know about

- **Engine validation** (`crates/engine/tests/queueing.rs`): models with exact answers from queueing theory. A change to the engine must keep them passing; a new modeling feature should add a case when one exists. See [Validating the engine](docs/methods/validation.md).
- **Pinned results** (`crates/cli/tests/pinned.rs`): every example, run with its seed, must give exactly the `summary.json` in `tests/pinned/`. If your change is *meant* to move results (a bug fix in a distribution, say), regenerate them and say so in the pull request:

  ```sh
  UPDATE_PINNED=1 cargo test -p simulancer --test pinned
  ```

  If it isn't meant to, the failure is a bug.
- **Server** tests live in `crates/cli/src/server/tests/` and drive the HTTP API in-process.
- **Browser** tests (`tests/ui/`) drive a headless Firefox through the Modeling and Simulation pages; screenshots land in `target/ui-test/shots`.

## Pull requests

- **One change per pull request**, with a title that says what it does ("Add empirical distributions"), not how.
- **Say what you checked**: which tests, and screenshots for anything visible in the web pages or the report.
- **Docs in the same pull request.** A new key in the model format goes in [Model files](docs/models.md); a new result in [Results](docs/results.md); a new route in [HTTP API](docs/api.md). If it changes the status of a row in [Why open source](docs/why/index.md), update the row.
- **Say why in the pull request:** for a change in how something works, what was chosen, what was rejected and why.
- **New features in the web pages fit an existing region**, so the pages don't fill up as features are added one by one. Say where it goes in the issue before building it, and show a screenshot in the pull request:
  - **Modeling page:** the bar and panel on the left list what the model has (components, definitions, appearance, decisions, history); the diagram is in the middle; the panel on the right holds the properties of what's selected; actions on the drawing go with the diagram's buttons.
  - **A property** goes in the panel on the right, in a section that starts closed unless the model uses it; **something the model names** (a schedule, a part type, a measure) is a definition; **a result** goes in the report and can be made a key result.
  - **The Simulation page** is for people who decide: a feature shows there only as a decision or a key result.
  - **Explanations** live in the documentation, behind a **?**; the page names things and shows what the model holds.
  - A new icon in the bar on the left, a new tab or a new page needs a reason why no existing region fits.
- **No new dependencies without a reason.** The engine has none on purpose (its random numbers and statistics are its own, so results don't change with a dependency's version). The web pages load nothing from the internet: no npm, no CDN, no web fonts.
- **Commit messages:** a plain subject line in the imperative, then what changed and why.

## The model format

The format is versioned (`simulancer/1`). From 1.0 on, no 1.x release breaks a file an earlier one reads: a change can add optional keys, values, measures and result fields, but not rename, remove or give a new meaning to any. The [compatibility promise](docs/format.md#compatibility) says it in full. The [format specification](docs/format.md) is the reference for anyone writing another implementation.

## Templates

A template is a folder in `examples/templates/<id>/`, built into the program and copied whole into a new project: `project.yaml`, `model.yaml`, `model.layout.yaml`, `README.md` (the documentation's home page), and optionally more pages in `docs/*.md`, pictures in `docs/images/` and files the model reads in `data/` (paths relative to the folder, so `simulancer run examples/templates/<id>/model.yaml` works as is). Its `template.yaml` (not copied into the project) gives its `kind`, `concept` (the smallest model that explains one idea) or `complete` (a system as real as we can make it), and its tags; the gallery shows concepts, then complete projects, each by name. Tests check that its pages link only to pages, model objects and images that exist, and its model is pinned as `tests/pinned/template-<id>.summary.json`. Pages follow the kind's outline. A concept: the home page (the idea, the diagram, what to try first), *The concept*, *In SimuLancer*, *Experiments*, *Where it shows up*. A complete project: the home page (the system and the question), *How it's modeled*, *Data and assumptions*, *Results and how to read them*, *Try this*, *Not modeled*.

## Versions and releases

SimuLancer and its Python package have one version and are released together, by one tag: the binaries, the Docker image, then the package on PyPI. A release changes `version` in `Cargo.toml` and in `python/pyproject.toml` (1.0.0-rc.1 in the first is 1.0.0rc1 in the second), then runs `cargo check` and, in `python/`, `uv lock`. `packaging/check_versions.py` compares them, in CI and before anything is published.

## Issues

- **Bugs:** what you ran (the model file, or the smallest one that shows it), what you expected and what happened. `simulancer --version` helps.
- **Features:** the real system you're trying to model and what's missing, more than the solution you have in mind.
- Issues labeled [good first issue](https://github.com/castle-suite/SimuLancer/labels/good%20first%20issue) are small and self-contained.

## License

SimuLancer is dual-licensed under MIT or Apache 2.0, at your option; the Python package is MIT only. Unless you say otherwise, any contribution you submit is licensed the same way as what it changes, without additional terms or conditions.
