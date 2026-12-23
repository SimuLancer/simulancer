# Checking a model

What a run says beyond its measures, and fitting a model's numbers to what the real system did. Every check is SimuLancer's: the package reads its results.

## Expected and observed results

A model can state what it should give (`expect:`) and record what the real system did (`observed:`). A run checks both:

```python
import simulancer

line = simulancer.Model("line.yaml")
line.set("expect", [{"object": "shipping", "measure": "throughput", "at_least": 40}])
line.set("observed", [{"object": "shipping", "measure": "throughput", "value": 55}])
results = line.run(replications=10)

results.expectations  # one row per expected result, with `met`
results.observations  # observed against the model: the difference and a verdict
results.warmup_check  # Welch's method and the MSER rule, as in the report
results.warnings  # what only the results show: a match that never ran, a division by zero
```

`results.warnings` is a list of sentences, empty when all is well (SimuLancer 0.9.0 or later writes them). The verdicts are *consistent*, *close* or *off*; see [Validating your model](https://simulancer.github.io/simulancer/docs/methods/model-validation/).

## How much the data adds

With `experiment.input_uncertainty`, SimuLancer resamples the observed data files and says how much each interval widens because the data is short. `results.input_uncertainty` is that table, or `None` when the experiment doesn't ask for it. See [How much the data adds](https://simulancer.github.io/simulancer/docs/methods/input-uncertainty/).

## The event log

With `outputs: { event_log: parquet }` (or `jsonl`), `results.events` has one row per event of one replication: arrivals, starts, finishes, failures, trips.

## Calibrating

`calibrate` finds the values of some numbers, within limits, that bring the results closest to the observed ones. It needs SimuLancer 0.7.0 or later.

```python
line = simulancer.Model("line.yaml")
line.set("observed", [{"object": "press", "measure": "busy", "value": "95%"}])

calibration = line.calibrate({"servers.press.process_time": ("40 s", "70 s")}, replications=5)
calibration.changes  # {"servers.press.process_time": "58.4375 s"}, as the model writes it
calibration.observed  # each observed result: the model's mean before and after, and the verdicts
calibration.model.run()  # the model with the calibrated values
```

A calibrated model matches the period it was tuned to: check it against a period it wasn't calibrated on before trusting it. See [Calibrating](https://simulancer.github.io/simulancer/docs/methods/model-validation/#calibrating).
