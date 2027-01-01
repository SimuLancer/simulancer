# Python package

Build, run, compare and calibrate SimuLancer models from a notebook or a script, with results as pandas DataFrames. The package is an interface: SimuLancer's binary simulates, and every number comes from it, the same as in its reports and its web app. The package prepares the models, runs them and reads the results.

```sh
pip install simulancer
```

```python
import simulancer

line = simulancer.Model("line.yaml")
line.run(replications=30).mean("shipping", "throughput")  # parts per hour

comparison = simulancer.compare(line, {"queues.buffer.capacity": 20})
comparison.measures  # each result's difference, its confidence interval and a verdict
```

## What it does

- **Run SimuLancer models from Python.** Open a model, change it by the same paths a scenario uses, run it, and get the results as DataFrames: the mean of each measure with its confidence interval, or one row per replication. Compare two models on common random numbers. The binary is found on its own, or downloaded and checked by `simulancer.install()`.
- **Build models in code.** Start from a file, a dict or nothing, add and remove objects by their paths: a line of twenty stations in a loop, a fleet added to try it. See [Building models](building.md).
- **Check a model against the real system.** Expected and observed results, how much short data widens the intervals, the event log, and calibration of a model's numbers to what was observed. See [Checking a model](validation.md).
- **A line's V-graph.** For a production line, SimuLancer computes its [V-graph](../methods/v-graph.md): rates per machine, the bottleneck, and each buffer in minutes of the bottleneck's output. `results.line` reads it as DataFrames and `results.line.plot()` draws it in a notebook.

## What comes next

- **Finding the best values.** SimuLancer searches the best values of up to six decisions on its Simulation page, through its HTTP API. The package will call it once it talks to SimuLancer's server.

## Where to go next

- [Installation](installation.md): the package and the SimuLancer binary it runs.
- [Quick start](quickstart.md): run, change and compare a model.
- [Building models](building.md): models from code, objects added and removed.
- [Checking a model](validation.md): expected and observed results, the event log, calibration.
- [Reference](reference.md): every class and function.

The package has the [MIT license](https://github.com/castle-suite/SimuLancer/blob/main/python/LICENSE).
