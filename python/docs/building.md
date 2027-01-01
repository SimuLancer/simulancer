# Building models

A model can come from a file, from a dict, or from nothing, and gain or lose objects from Python: a line of twenty stations written in a loop, a fleet added to try it, a queue replaced by a transport. The paths are the model file's, as a [scenario](https://simulancer.github.io/simulancer/docs/scenarios/) writes them.

!!! note "SimuLancer 0.7.0 or later"
    Running a model built or reduced from Python needs the binary's `--data-dir`, from SimuLancer 0.7.0. With an older binary, a model from a file can still change its values (`set`, `with_changes`), which run as a scenario of the file.

## From nothing

```python
import simulancer

line = simulancer.Model.new("generated")
line.add("entities.part", {})
line.add("sources.arrivals", {"creates": "part", "interarrival": "exponential(2 min)"})

previous = "arrivals"
for i in range(1, 7):
    line.add(f"servers.s{i}", {"process_time": "exponential(90 s)"})
    line.add(f"queues.q{i}", {"from": previous, "to": f"s{i}", "capacity": 5})
    previous = f"s{i}"

line.add("sinks.done", {})
line.add("queues.out", {"from": previous, "to": "done"})
line.set("experiment", {"replications": 10, "warmup": "2 h", "run_length": "1 d", "seed": 1})

line.run().mean("done", "throughput")  # parts per hour
line.save("generated.yaml")  # to open on SimuLancer's Modeling page, or keep in git
```

- **`add`** sets a value and creates the maps on its way that the model doesn't have yet: `servers.s1` on a model without `servers`.
- **`set`** changes a value whose parent exists, so a misspelled path fails at once and says what exists.
- **`Model.from_dict(tree)`** starts from a dict shaped like the file, such as one a program builds.

## Adding to a model, and removing

```python
line = simulancer.Model("line.yaml")

# The buffer between the cutter and the press becomes a forklift's trip.
line.remove("queues.buffer")
line.add("vehicles.forklifts", {"count": 1, "speed": "2 m/s", "home": "cutter"})
line.add(
    "transports.to_press",
    {"from": "cutter", "to": "press", "by": "forklifts", "distance": "30 m"},
)
line.run(replications=5).mean("to_press", "waiting for pickup")  # seconds
```

`remove` takes out an object, a property or a list item (`servers.cutter.failures.0`). `line.changes` lists what was set and added, and `line.removed` what was removed.

## One change, several numbers

A capacity, a count or another plain number can be a formula over the model's [variables](https://simulancer.github.io/simulancer/docs/definitions/variables/#numbers-that-follow-a-variable) (from SimuLancer 0.11.0). A scenario then changes the variable, and every number that reads it follows:

```python
line = simulancer.Model("line.yaml")
line.add("variables", {"lanes": 2, "people_per_lane": 1})
line.set("servers.press.capacity", "lanes")
line.add("resources.operators", {"capacity": "lanes * people_per_lane"})
line.set("servers.press.needs", {"operators": 1})

comparison = line.compare({"variables.lanes": 3}, replications=5)
```

## Distributions from data

`simulancer.fit` suggests a distribution for observed durations, as SimuLancer's `fit` command and the Modeling page's *Fit from data* do, ready to put in the model. It takes a CSV file, an Excel workbook (`"times.xlsx#Sheet"`) or the values themselves:

```python
minutes = [3.1, 4.8, 2.2, 5.9, 3.7, 4.1, 6.3, 2.9, 3.4, 5.2] * 5  # a stopwatch's minutes
fitted = simulancer.fit(minutes, unit="min")
fitted.candidates  # expression, ks, p, mean and sd per distribution, best first
fitted.warnings  # a best fit far from the data, or too few values

line = simulancer.Model("line.yaml")
line.set("servers.press.process_time", fitted.best)
```

`fitted.empirical` is the values as they are, as `empirical(...)`, to use instead of a fitted distribution. A file's column is `column=`, by header name or position. This needs SimuLancer 0.10.0 or later, whose `fit` prints JSON. From 0.11.0 it also tries a PERT, a beta and a fixed time plus a distribution, like `5 min + gamma(2, 1 min)`.

## How it runs

The model file is never touched. To run, the whole model with its changes is written to a temporary file, and SimuLancer reads its data files (`file:`) from the model's folder: the file's own folder, or the `folder` given to `Model.new` or `Model.from_dict`. A layout file next to the model is used for the animation.

When SimuLancer refuses the model, the error names the path in the model rather than a line of the temporary file:

```text
error: `fast` isn't a distribution: write one such as "exponential(4 min)", or define `fast` under `distributions:`
  --> the model, at servers.press.process_time (line 18 of the whole model)
```
