<p align="center">
  <img src="assets/readme-banner.webp" alt="SimuLancer" width="100%">
</p>

**Open-source discrete event simulation.**

Models are plain YAML files: you can diff them, review them, test them and run them headless.
A web app draws, runs and animates them, and lets managers compare scenarios in plain
language. Every result comes with a confidence interval, and the engine is checked against
queueing theory on every build.

It is one static binary or one small Docker image, with no database and no license server, so
it runs on a laptop, a CI job or a shared server for the whole team.

[![Release](https://img.shields.io/github/v/release/SimuLancer/simulancer)](https://github.com/SimuLancer/simulancer/releases)
[![CI](https://github.com/SimuLancer/simulancer/actions/workflows/ci.yml/badge.svg)](https://github.com/SimuLancer/simulancer/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](about.md#license)

!!! warning "Early development"
    The model format is versioned (`simulancer/1`) and can still change.

## Features

- **Models as text.** One YAML file per model, with errors that point at the line. Scenarios list only what changes. Diff and review them like code.
- **Manufacturing, logistics and services.** Sources, servers with failures, accumulating conveyors, queues, paced lines, vehicles, shared resources and workers who walk between machines, shifts and breaks, arrival rates by the hour, weekday or day of the month, part types and attributes, units inside a part, priorities and preemption, patience, batches, assembly and splitting, parts that carry other parts, queues matched with each other or searched by a formula, restocking, lookup tables, costs and energy. Process times, routing and holds can follow formulas that read the clock and the state of the model, with no code: the *Modeling* page suggests what they can read as you type.
- **Statistics done right.** Every result is a mean with a 95% confidence interval over replications. Scenarios are compared on common random numbers, and every run checks its warm-up. The best values of up to six decisions are chosen with selection procedures that account for the noise.
- **Validated.** The engine is tested against exact results from queueing theory on every build. A model is compared with what the real system did, can be calibrated to it, and tells how much short data widens its intervals.
- **A web app for two audiences.** Engineers start from a [template](guides/templates.md) (concepts to learn one idea, complete projects to adapt) and draw and version models on the *Modeling* page, by mouse or keyboard. Managers build scenarios from the decisions the model offers on the *Simulation* page and read the answer in words: *"Lead time: 9.10 min → 7.24 min, down 20% (between 18% and 23%) · better"*. Every run animates in 2D, on the plant's floor or its floor plan, and records as a video. On a shared server people sign in, and each project's owner picks who opens which page.
- **Works with your spreadsheets.** Data files can be CSV or Excel workbooks, a column of observed times suggests its distribution, arrival files can carry types, quantities and attributes, and results and comparisons download as Excel workbooks, CSV or Parquet.
- **Easy to run anywhere.** One static Linux binary (plus git) or a small Docker image. The reports are single HTML files that work offline, and the documentation ships with the app, matching its version.

<div class="shots">
  <a class="wide" href="images/tutorial/animation.webp"><img src="images/tutorial/animation.webp" alt="The animation of a packing line: parts on a conveyor between a machine and a packer"></a>
  <a href="images/tutorial/report.webp"><img src="images/tutorial/report.webp" alt="The report: throughput and time in system with confidence intervals, and where each server's time goes"></a>
  <a href="images/tutorial/comparison.webp"><img src="images/tutorial/comparison.webp" alt="A scenario compared with the current setup, in a table and in words"></a>
</div>

## Where to go next

The tabs at the top follow what you're doing:

- **Start:** [Getting started](getting-started.md) to install it (or the Python package) and run an example, the [Tutorial](tutorial.md) to build a model from scratch, and [Deploying](deploy.md) to run it for a team.
- **Build models:** [How a model works](models.md), then a page for each object and each definition, with the Modeling page, YAML and Python side by side.
- **Recipes:** [modeling guides](guides/index.md) that start from what a real system does (failures, shifts, shared operators, rework, restocking, priorities, costs), each with a complete model.
- **Run and decide:** [running a model](run/running.md), [scenarios](scenarios.md), [comparing them](run/comparing.md), [finding the best values](run/best-values.md), [checking a model](run/checking.md) against what the real system did, and [the results](results.md), from the web app, the command line, Python or the HTTP API.
- **Methods:** [the statistics](methods/replications.md) behind replications, warm-up and comparisons, and how the engine is validated.
- **Reference:** the [command line](cli.md), the [HTTP API](api.md), the [Python package](https://simulancer.github.io/simulancer-python/) and the [format specification](format.md).
- **Why SimuLancer:** [what's wrong with commercial simulation tools](why/index.md) and how SimuLancer answers each problem; and, tool by tool, what [Arena](why/arena.md), [Simio](why/simio.md), [FlexSim](why/flexsim.md), [Plant Simulation](why/plant-simulation.md) and [AnyLogic](why/anylogic.md) cost and what changes when you switch, and [what changes for SimPy users](why/simpy.md).
- **About:** [license, credits and contributing](about.md).

## Crates

| Crate | Description |
|---|---|
| `simulancer-engine` | The simulation core: standard units only, no file formats, no I/O |
| `simulancer-model` | Loads and validates the YAML model files and converts units for the engine |
| `simulancer` | The command line (`validate`, `run`, `compare`, `serve`), with the web app compiled in |
