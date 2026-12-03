<p align="center">
  <img src="assets/readme-banner.webp" alt="SimuLancer" width="100%">
</p>

**SimuLancer from Python.**

Run and compare [SimuLancer](https://simulancer.github.io/simulancer/) models from a notebook or a script, with results as pandas DataFrames, and design production lines by the V-graph: the line's machines in order, their rates rising away from the bottleneck, and buffers sized to cover each stop. SimuLancer is the engine and draws the line; this package prepares the models, runs them and reads the results.

[![Test](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml/badge.svg)](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml)
[![License](https://img.shields.io/badge/license-MIT-blue)](about.md#license)

!!! warning "Early development"
    The package is being rebuilt from `siamese-optimizer`, one phase at a time. Running and comparing models works; the V-graph and the optimizer come next.

```python
import simulancer

line = simulancer.Model("line.yaml")
line.run(replications=30).mean("shipping", "throughput")  # parts per hour

comparison = simulancer.compare(line, {"queues.buffer.capacity": 20})
comparison.measures  # each result's difference, its confidence interval and a verdict
```

## What it does

- **Run SimuLancer models from Python.** Open a model, change it by the same paths a scenario uses, run it, and get the results as DataFrames: the mean of each measure with its confidence interval, or one row per replication. Compare two models on common random numbers. The binary is found on its own, or downloaded and checked by `simulancer.install()`.

## What comes next

- **See a line's V-graph.** Rates per machine (nominal, after failures, measured), the bottleneck, and each buffer in minutes of the bottleneck's output, with the checks the V-graph's rules call for ([phase 2](https://github.com/SimuLancer/simulancer-python/issues/3)).
- **Optimize speeds and buffers.** Start from the V-graph's rules and search by simulation for the cheapest line that meets a target ([phase 3](https://github.com/SimuLancer/simulancer-python/issues/4)).

## Where to go next

- [Installation](installation.md): the package and the SimuLancer binary it runs.
- [Quick start](quickstart.md): run, change and compare a model.
- [Reference](reference.md): every class and function.
- [SimuLancer's documentation](https://simulancer.github.io/simulancer/): the model format, the methods and the web app.
- [About](about.md): license, history and how to contribute.
