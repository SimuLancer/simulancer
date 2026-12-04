<p align="center">
  <img src="assets/readme-banner.webp" alt="SimuLancer" width="100%">
</p>

**SimuLancer from Python.**

Run and compare [SimuLancer](https://simulancer.github.io/simulancer/) models from a notebook or a script, with results as pandas DataFrames. The package is an interface: SimuLancer's binary simulates, and every number comes from it, the same as in its reports and its web app. The package prepares the models, runs them and reads the results.

[![Test](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml/badge.svg)](https://github.com/SimuLancer/simulancer-python/actions/workflows/test.yml)
[![License](https://img.shields.io/badge/license-MIT-blue)](about.md#license)

!!! warning "Early development"
    The package was rebuilt from `siamese-optimizer`, a line simulator on SimPy. Running and comparing models works; more of SimuLancer comes as SimuLancer grows.

```python
import simulancer

line = simulancer.Model("line.yaml")
line.run(replications=30).mean("shipping", "throughput")  # parts per hour

comparison = simulancer.compare(line, {"queues.buffer.capacity": 20})
comparison.measures  # each result's difference, its confidence interval and a verdict
```

## What it does

- **Run SimuLancer models from Python.** Open a model, change it by the same paths a scenario uses, run it, and get the results as DataFrames: the mean of each measure with its confidence interval, or one row per replication. Compare two models on common random numbers. The binary is found on its own, or downloaded and checked by `simulancer.install()`.
- **A line's V-graph.** For a production line, SimuLancer computes its [V-graph](https://simulancer.github.io/simulancer/methods/v-graph/): rates per machine, the bottleneck, and each buffer in minutes of the bottleneck's output. `results.line` reads it as DataFrames and `results.line.plot()` draws it in a notebook.

## What comes next

- **Optimizing decisions.** SimuLancer will search for the best values of several decisions, such as machine speeds and buffer sizes ([SimuLancer#159](https://github.com/SimuLancer/simulancer/issues/159)), and the package will call it.

## Where to go next

- [Installation](installation.md): the package and the SimuLancer binary it runs.
- [Quick start](quickstart.md): run, change and compare a model.
- [Reference](reference.md): every class and function.
- [SimuLancer's documentation](https://simulancer.github.io/simulancer/): the model format, the methods and the web app.
- [About](about.md): license, history and how to contribute.
