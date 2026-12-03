<p align="center">
  <img src="assets/readme-banner.webp" alt="SimuLancer" width="100%">
</p>

**SimuLancer from Python.**

Run and compare [SimuLancer](https://simulancer.github.io/simulancer/) models from a notebook or a script, with results as pandas DataFrames, and design production lines by the V-graph: the line's machines in order, their rates rising away from the bottleneck, and buffers sized to cover each stop. SimuLancer is the engine and draws the line; this package prepares the models, runs them and reads the results.

[![Test](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml/badge.svg)](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml)
[![License](https://img.shields.io/badge/license-MIT-blue)](about.md#license)

!!! warning "Early development"
    Nothing is released yet. The package is being rebuilt from `siamese-optimizer`, one phase at a time.

## What it will do

- **Run SimuLancer models from Python.** Open a model, change it by the same paths a scenario uses, run it, and get one row per replication, object and measure as a DataFrame ([phase 1](https://github.com/SimuLancer/simulancer-python/issues/2)).
- **See a line's V-graph.** Rates per machine (nominal, after failures, measured), the bottleneck, and each buffer in minutes of the bottleneck's output, with the checks the V-graph's rules call for ([phase 2](https://github.com/SimuLancer/simulancer-python/issues/3)).
- **Optimize speeds and buffers.** Start from the V-graph's rules and search by simulation for the cheapest line that meets a target ([phase 3](https://github.com/SimuLancer/simulancer-python/issues/4)).

## Where to go next

- [Installation](installation.md): the package and the SimuLancer binary it runs.
- [SimuLancer's documentation](https://simulancer.github.io/simulancer/): the model format, the methods and the web app.
- [About](about.md): license, history and how to contribute.
