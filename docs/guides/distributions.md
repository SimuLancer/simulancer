# Choosing distributions

Every random time in a model needs a distribution. The choice matters most where variation drives queues: arrivals, process times at the bottleneck, failures and repairs.

| Situation | A good start | Why |
|---|---|---|
| Arrivals of many independent customers or orders | `exponential(mean)` | Independent arrivals form a Poisson process; busier hours change the rate, not the shape (`arrivals_per_hour`) |
| A machine cycle with little variation | `"45 s"` (constant), or `uniform`/`triangular` around it | Automated cycles barely vary |
| A time that varies a little, evenly both ways | `normal(mean, sd)`, with the sd well under a third of the mean | Symmetric: as often a bit shorter as a bit longer. It never goes below zero: a negative draw is drawn again |
| A manual task | `triangular(min, most likely, max)` from people who do it, or `lognormal(mean, sd)` from data | Manual times are skewed: rarely much shorter, sometimes much longer |
| A time that can't be shorter than a fixed part (a machine's program, a form, a walk) | `5 min + gamma(shape, scale)`, or `lognormal` or `exponential` in its place | The fixed part is always there; only the rest varies |
| Repairs | `lognormal` or `gamma` | Most repairs are quick, a few take hours |
| Time between failures | `exponential` (random failures) or `weibull` with shape > 1 (wear-out) | Age matters for wear |
| No data at all | `triangular` or `pert` from three questions: fastest, usual, slowest | Easy to ask, and honest about the range |
| A share, or a time between two hard limits | `beta(alpha, beta, min, max)` | Any shape between the limits: one peak, flat, or most of it at the ends |

## From data

Plot the data before fitting anything: a histogram shows whether it's skewed, has two humps (two kinds of work mixed together) or has outliers that are really errors. Then:

- **Fit the distribution's parameters to the data:** `simulancer fit times.csv --column cycle` (or *Fit from data…* next to a time field on the Modeling page) tries the usual distributions and ranks them by how close each is to the data. See [Distributions](../models.md#distributions). By hand: for a lognormal, its mean and standard deviation; for a gamma, shape × scale is the mean and shape × scale² the variance; for an exponential, the mean.
- **No distribution fits?** `empirical(...)` uses the observed values as they are (`simulancer fit --empirical` writes it), and `discrete(...)` takes values with their shares, for counts and batch sizes. With many values, keep them in a data file next to the model and read a column of it: `empirical(file: data/cycle.csv, column: cycle, unit: s)` (on the Modeling page, the **Data** tab and **From a data file**). See [Using observed data](../definitions/data-files.md#using-observed-data).
- **Replaying a real day:** a source's `arrival_times` reads the arrivals as they happened, for checking the model against a day you know (see [Validating your model](../methods/model-validation.md)) or for a demand that no rate describes. Every replication then sees the same arrivals, so the results vary less than they would in reality.
- **Check the tail:** a fitted distribution can draw values longer than anything observed. For process times that's usually realistic; for physical limits (a conveyor can't be faster than its speed), cut the range with `uniform`, `triangular`, `pert` or `beta` instead.
- **Check the minimum:** a gamma or a lognormal starts at zero, so when no time in the data is under 5 minutes, it either draws times that never happen or gets the shape wrong. `simulancer fit` then suggests a fixed time plus a distribution. With few values the minimum is a guess: ask what makes up the shortest time.
- **Record times as precisely as you can:** rounded to whole minutes, times that vary by only a few minutes pile up on a handful of values. No smooth distribution gets close to those steps: with many values every fit looks bad (p < 0.05), and `simulancer fit` can miss a minimum that's there. Time a new sample in seconds, or use the values as they are with `empirical(...)`.
- **Mixed causes, separate distributions.** Two products with different times are two part types with a time each (`process_time: { frame: ..., wheel: ... }`), not one wide distribution.

## Without data

Ask the people who do the work for the shortest, the usual and the longest time, and use a triangular or a PERT:

- **They take the same three numbers, but not the same mean.** A triangular's is their plain average; in a PERT the usual time weighs four times as much. With 5, 6 and 20 minutes, the triangular's mean is 10.3 minutes and the PERT's is 8.2.
- **Pick by the longest time.** When it's a rare extreme (*it took 20 minutes once*), use the PERT: a triangular would give long times far too often. When it's an ordinary bad day, use the triangular. In doubt, run both: if the results differ, that time is worth measuring.

Then find which inputs matter: run the model with each one pushed up and down (a [scenario](../scenarios.md) each). Inputs that barely move the results don't need better data; the ones that do are where to measure.

## What not to do

- **Averages instead of distributions.** A constant 1 minute where the real time varies from 30 s to 3 min hides the queues the model is for.
- **Normal for skewed times.** It's symmetric, and most times are skewed: rarely much shorter, sometimes much longer. Keep `normal` for times that vary a little both ways; SimuLancer draws again when it gives a negative value, so a wide normal no longer has the mean you gave it.
- **Exponential for everything.** It has as much variation as its mean; manual tasks and machine cycles have much less, and models with it predict queues that are too long.
