# Checking a model

Can the model's numbers be trusted? SimuLancer checks a model four ways: against what it should give (**expected results**), against what the real system did (**observed values**), for how much short data widens its intervals (**input uncertainty**), and by fitting unknown inputs to what was observed (**calibration**). The methods are in [Validating your model](../methods/model-validation.md) and [How much the data adds](../methods/input-uncertainty.md).

## Expected results

A model can say what its results should be, so that a change that breaks it shows up, like a failing test in code:

```yaml
expect:
  - { object: shipping, measure: throughput, at_least: 54 }
  - { object: shipping, measure: time in system, at_most: 40 min, check: interval }
```

=== "Web app"

    Every run checks them: the report has an *Expected results* section, each with its verdict.

=== "Command line"

    ```sh
    simulancer test line.yaml line-faster.yaml   # exits with an error if any isn't met, for CI
    ```

    `run` prints each with its verdict too. A scenario keeps its base model's expectations, so `simulancer test` on a scenario checks that the change doesn't break them.

=== "Python"

    ```python
    results = simulancer.Model("line.yaml").run()
    results.expectations  # one row per expected result, with `met`
    ```

=== "HTTP API"

    A run's `summary.json` has `expectations`, each with `met` and its sentence.

See [Expected results](../models.md#expected-results-expect) for the fields.

## Observed values

What the real system did, one value or one per period, compared with the model's results on every run:

```yaml
observed:
  - object: shipping
    measure: throughput
    values: [59.2, 60.8, 61.5, 58.9, 60.3]    # one per week
    source: "Shipping scanner, weekly averages"
```

Each gets a verdict: *consistent*, *close* or *off*. The report shows them, `run` prints them, `summary.json` has them under `observations`, and in Python they're `results.observations`. See [Observed values](../models.md#observed-values-observed).

## How much the data adds

A distribution built from 15 observed times carries that sample's error, and no number of replications removes it. With `experiment.input_uncertainty`, a run resamples the data files and says how much each interval widens because the data is short:

```yaml
experiment:
  replications: 20
  input_uncertainty: { resamples: 20 }
```

On the Modeling page it's the *Input uncertainty* section of *Definitions › Experiment*, offered once the project has data files. The report has a section *How much the observed data adds*; `summary.json` has `input_uncertainty`, and in Python it's `results.input_uncertainty`. The run takes as many times longer as there are resamples, plus one. See [How much the data adds](../methods/input-uncertainty.md).

## Calibrating

When an input wasn't measured, such as a repair time, calibration finds the value, within limits, that brings the results closest to the observed ones.

=== "Command line"

    ```console
    $ simulancer calibrate two-cells.yaml --vary "servers.mill_b.failures.0.downtime=4 min..20 min" --write two-cells-calibrated.yaml
    ```

    It prints the values before and after and each observed result before and after; `--write` saves a scenario with the calibrated values, and `--output-dir` writes `calibration.json`. See [Command line](../cli.md#calibrate).

=== "Python"

    ```python
    calibration = line.calibrate({"servers.mill_b.failures.0.downtime": ("4 min", "20 min")})
    calibration.changes   # the values found
    calibration.observed  # each observed result before and after
    calibration.model     # the model with them, to run or compare
    ```

    From the package's 0.2.0, with SimuLancer 0.7.0.

Calibration is on the command line and in Python only; the web app and HTTP API don't offer it yet. A calibrated model matches the period it was tuned to: check it against a period it wasn't calibrated on before trusting it. See [Calibrating](../methods/model-validation.md#calibrating).
