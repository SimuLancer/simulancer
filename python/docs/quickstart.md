# Quick start

A model is a SimuLancer YAML file. This one is a two-machine line with a buffer between them (it's the package's test model, [`tests/models/line.yaml`](https://github.com/SimuLancer/simulancer-python/blob/main/tests/models/line.yaml)):

```yaml
format: simulancer/0.1
name: line
entities:
  part: {}
sources:
  arrivals: { creates: part, interarrival: "exponential(1 min)" }
servers:
  cutter:
    process_time: "40 s"
    failures:
      - { name: breakdown, uptime: "exponential(2 h)", downtime: "exponential(10 min)" }
  press: { process_time: "50 s" }
queues:
  to_cutter: { from: arrivals, to: cutter }
  buffer: { from: cutter, to: press, capacity: 5 }
  to_shipping: { from: press, to: shipping }
sinks:
  shipping: {}
experiment: { replications: 5, run_length: "1 d", warmup: "2 h", seed: 42 }
```

## Run it

```python
import simulancer

line = simulancer.Model("line.yaml")
results = line.run(replications=30)

results.measures  # one row per object and measure: mean, half_width, sd, min, max
results.replications  # one row per replication, object and measure
results.mean("shipping", "throughput")  # parts per hour
results.report  # the HTML report, to open in a browser
```

`run` finds the `simulancer` binary on its own (see [Installation](installation.md)), writes SimuLancer's files to a temporary folder (or `output_dir=`) and reads them back. `seed=` and `replications=` override the model's experiment. With `excel=True` it also writes the Excel workbook the app downloads, every measure and every replication: `results.excel` is its path (from SimuLancer 0.8.0). A run with more than 1,000,000 parts in the model at once stops with an `EngineError` that names the queue holding the most: `max_parts=` changes the limit (from SimuLancer 0.11.0).

## Change it

Changes use the same dotted paths as a [scenario file](https://simulancer.github.io/simulancer/docs/scenarios/). The model file isn't touched: the changes are kept apart, and the run reads the data files and the layout next to the model. To add or remove objects, or to build a model from nothing, see [Building models](building.md).

```python
line.get("queues.buffer.capacity")  # 5
bigger = line.with_changes({"queues.buffer.capacity": 20})
bigger.run().mean("cutter", "blocked")  # the cutter waits less for room

line.set("servers.press.capacity", 2)  # changes this model, and returns it
line.save("line-two-presses.yaml")  # the whole model, comments and order kept
```

A wrong path fails at once and says what exists: ``KeyError: `servers` has no `presss` (it has: cutter, press)``.

## Compare

```python
comparison = simulancer.compare(line, {"servers.press.process_time": "30 s"})
comparison.measures  # base, scenario, difference, half_width and verdict per measure
print(comparison.text)
```

Both run the same replications on the same random numbers, so each difference has a narrow confidence interval and a verdict: *higher*, *lower*, *no clear difference* or *identical*. `excel=True` writes the comparison as a workbook too (`comparison.excel`). See [Comparing scenarios](https://simulancer.github.io/simulancer/docs/methods/comparisons/) for how this works.

## A line's V-graph

When the model is a serial line, as this one is, SimuLancer computes its [V-graph](https://simulancer.github.io/simulancer/docs/methods/v-graph/) (from SimuLancer 0.4.0): each machine's rate, the bottleneck, and each buffer in time of the bottleneck's output, with whether it covers an average stop of the machine beside it. `results.line` reads it; for any other model it's `None`.

```python
line_graph = results.line
line_graph.bottleneck  # "press"
line_graph.machines  # rate while working and after failures, availability, measured shares
line_graph.buffers  # capacity, time, the machine whose stops it absorbs, covered, in_time
line_graph.plot()  # with matplotlib: pip install "simulancer[plot]"
```

![line.plot() for SimuLancer's bottling-line example](images/plot-vgraph.webp)

The package computes nothing here: the numbers are SimuLancer's, the same as in its report.

## Over time

A model's [variables](https://simulancer.github.io/simulancer/docs/definitions/variables/) and [measures followed over time](https://simulancer.github.io/simulancer/docs/definitions/measures/) (`track`) have a path over the run, which the report draws in its *Over time* chart (from SimuLancer 0.10.0). `results.over_time` has the same numbers: one row per series and stretch of the run, warm-up included, with the mean in that stretch across replications. Without variables or `track` measures it's `None`.

```python
tracked = line.add("measures.press_idle", {"track": "press.parts == 0"})
over_time = tracked.run(replications=5).over_time
over_time.plot(x="start", y="mean")  # the share of the time the press stood idle
```

## Errors

When SimuLancer refuses a model, `run`, `compare` and `validate` raise `simulancer.ModelError` with SimuLancer's own message, which names the field and the line.

For expected and observed results, the event log and calibration, see [Checking a model](validation.md).
