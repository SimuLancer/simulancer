# Experiments

What the choices of [The concept](the-concept.md) do to the results, run on this template's model. Every number is from this template's runs: 120 replications of a 40-hour week after a 16-hour warm-up, seed 20261213, with the 95% interval as ±. Since the data is synthetic, the real desk's long-run values are known too: they are given as **truth** where it helps.

On the Simulation page, each experiment is a scenario of the two decisions, [the desk's service time](model:decisions.service_time) and [the cashier's time](model:decisions.cashier_time); compare it with the current setup. On the command line, write the same changes as a scenario file next to the model and run it:

```yaml
format: simulancer-scenario/0.1
name: stopwatch-study
base: model.yaml
changes:
  servers.cashier.process_time: "2.55 min"
  servers.desk.process_time: "empirical(file: data/time-study.xlsx#Stopwatch, column: minutes, unit: min)"
```

## First, the cashier

As it ships, the model is *off* on the time from ticket to receipt (20.68 ± 0.98 minutes against 22.85 observed) and on the cashier's busy share (20.0% against 50%). Calibrating finds 2.55 minutes ([In SimuLancer](in-simulancer.md#calibrating) has the output), and with it both are *consistent*: 22.62 minutes and 50.8%. The wait at the desk doesn't move (11.47 minutes either way): the cashier is never busy enough to hold the clerks up, so only the time after the desk changes. The experiments below all use the calibrated 2.55 minutes.

## 30 values against 300

The four options of the desk's service time:

| Desk service time from | Clerks busy | Wait at the desk | Wait, 90th percentile | Ticket to receipt | Against the real weeks |
|---|---|---|---|---|---|
| 300 logged, as they are | 81.3% | 11.47 ± 0.96 min | 31.5 ± 2.7 min | 22.63 ± 0.98 min | consistent, consistent |
| 300 logged, lognormal fit | 80.5% | 9.92 ± 0.89 min | 27.5 ± 2.6 min | 21.00 ± 0.91 min | consistent, consistent |
| 30 stopwatch, as they are | 86.1% | 16.42 ± 1.59 min | 41.3 ± 3.7 min | 27.95 ± 1.60 min | **off, off** |
| 30 stopwatch, lognormal fit | 86.9% | 16.66 ± 1.81 min | 41.5 ± 4.2 min | 28.31 ± 1.83 min | **off, off** |
| *Observed, weeks 1-6* | | *11.68 min* | | *22.85 min* | |

The verdicts are for the wait at the desk and the time from ticket to receipt; the cashier's busy share is *consistent* in all four.

- **The stopwatch study is 8% high, and the wait is 43% high.** The 30 values have a mean of 8.84 minutes against 8.18 for the 300 (truth: 8.2). That's an ordinary error for 30 values with this spread, but at 82% busy it takes the clerks to 86%, and the queue grows much faster than the workload. Close to capacity, the error in the mean service time is the one that matters.
- **The fit looked perfect.** The lognormal fitted to the 30 values has p = 0.72, and nothing about the study warns that it's off. Only the comparison with the real weeks shows it. That's why validation isn't optional, and why it should be against results (waits) rather than against the input itself.
- **Fitting doesn't rescue a small sample.** The fitted and empirical versions of the 30 values give the same wait within their intervals: both inherit the sample's mean.

## Fitted against as they are

With 300 values, the lognormal fit gives waits 1.55 minutes (13%) shorter than the values as they are. Two reasons, both visible in `simulancer fit`'s line: the fitted mean is 8.08 minutes, not 8.18, and the fitted standard deviation is 4.38 minutes, not 5.01. A lognormal fitted by maximum likelihood follows the bulk of the data, and these data have a second hump of long requests that it can't follow. Fewer long services mean shorter queues.

Both still come out *consistent* against six noisy weeks: the real weekly waits range from 9.6 to 13.4 minutes, so six of them can't separate 9.9 from 11.5. The fit's p of 0.007 said it first. The closest fit, `1.962 min + lognormal(mean: 6.261 min, sd: 5.325 min)`, gives a wait of 12.09 ± 1.25 minutes, the same as the data's within the intervals. The empirical distribution is still the simpler choice here: 300 values, a shape no plain family follows, and nothing to explain about a fixed time that isn't there.

## How much the sample size adds

The *How much the observed data adds* section of the report, for the two empirical options:

| Desk service time from | Wait at the desk | Ticket to receipt | Customers served per hour |
|---|---|---|---|
| 300 logged | ± 0.96 min without the data, ± 8.03 min with it (98%) | ± 0.98 → ± 8.63 min (99%) | ± 0.09 → ± 0.09 /h (0%) |
| 30 stopwatch | ± 1.59 → ± 152 min (100%) | ± 1.60 → ± 154 min (100%) | ± 0.09 → ± 0.78 /h (99%) |

- **With 300 values,** the mean wait is somewhere around 11.5 ± 8 minutes, as far as the data can tell. 120 replications pinned the simulation's part down to ± 1 minute; more replications would change nothing that matters. Halving the ± 8 would take roughly four times the data, about 1,200 logged times.
- **With 30 values,** the interval is meaningless, and that's the honest answer. About one resample of 30 values in ten has a mean above 10 minutes, which is more work than two clerks can do (12 customers an hour × 10 minutes = 2 clerks' hours): the queue grows all week, and even the number of customers served per hour becomes uncertain. The model can't tell whether this desk keeps up.
- **The fitted options report almost nothing from the data** (between 0% and 11%, which is the method's own noise), because there is no data file to resample. Their uncertainty is just as real; the run can't see it. Keep the data in a file, read by `empirical(file: ...)`, while deciding how much data is enough.

## Checking the calibration on weeks left out

Weeks 7 and 8 weren't in the model when the cashier was calibrated. Their values: waits of 8.4 and 10.0 minutes, ticket to receipt 19.3 and 21.3 minutes. Put them in `observed:` in place of weeks 1-6 and run with the cashier at 2.55 minutes:

| | Observed | Model | Verdict |
|---|---|---|---|
| Wait at the desk, weeks 7-8 | 9.20 min | 11.47 ± 0.96 min | consistent |
| Ticket to receipt, weeks 7-8 | 20.30 min | 22.63 ± 0.98 min | consistent |
| Both, all eight weeks | 11.06 and 22.21 min | the same | consistent, consistent |

Two weeks is a weak check: they were quieter than average, and two values leave a wide interval. It's still the right habit: the calibrated model agrees with weeks it never saw, so the 2.55 minutes are not just an echo of weeks 1-6.

## A constant service time

Set the desk's time to `"8.18 min"`, the mean of the 300 values, with a scenario file. The clerks are as busy (81%), but the mean wait drops to 8.45 ± 0.59 minutes and its 90th percentile to 22.9 minutes, against 11.47 and 31.5 with the real spread. Against the real weeks the wait is *off*. The average alone hides a quarter of the queue.

## Try next

- **Calibrate on fewer weeks:** remove weeks 4-6 from `observed:` and calibrate again. With less to fit, how far does the cashier's value move?
- **Calibrate with the wrong data:** with the 30 stopwatch times, calibrate the cashier again. In this template's run it settles on 2.41 minutes, the cashier's busy share becomes *consistent*, and the wait at the desk stays *off* (16.42 against 11.68 minutes), as it must: the cashier doesn't move it. A verdict calibration can't fix points at an input that was measured badly, here the desk's. Pushing a measured input until it agrees would hide that, the trap [The concept](the-concept.md#calibrating-what-nobody-measured) warns about.
- **More resamples:** `input_uncertainty: { resamples: 50 }` makes the split steadier, at 51 times the run.

Where the same steps matter in practice: [Where it shows up](where-it-shows-up.md).
