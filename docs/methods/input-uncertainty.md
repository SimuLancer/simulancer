# How much the data adds

A model's confidence intervals cover the simulation's own randomness: run more replications and they narrow. They don't cover the error in the model's inputs. A distribution built from 15 observed process times carries that sample's error, and no number of replications removes it.

With `input_uncertainty`, a run also says how much of the uncertainty comes from the observed data:

```yaml
experiment:
  replications: 20
  run_length: "40 h"
  seed: 3
  input_uncertainty: { resamples: 20 }
```

## The method

1. **Resample the data.** Each data file the model reads observed values from (`empirical(file: ...)`, `discrete(file: ...)`) is resampled with replacement: as many rows as it has, each drawn from its own rows. That's a sample the real system could just as well have given. Tables and arrival-time files aren't resampled: they're lookups and traces, not samples of a distribution. Nor are distributions written in the model, fitted ones included, since their data isn't kept; a distribution fitted when the model loads (`lognormal(fit: data/service.csv, ...)`, see [Using observed data](../definitions/data-files.md#using-observed-data)) is refitted to each resample, so the uncertainty of its parameters counts.
2. **Run each resample** the experiment's replications, on random numbers of its own.
3. **Split the variance.** The mean of resample *b* varies for two reasons: the data it got, and the simulation's noise. With *B* resamples of *R* replications,

    Var(mean of a resample) = σ²<sub>input</sub> + σ²<sub>simulation</sub> / R,

    so σ²<sub>input</sub> is the variance of the resamples' means minus the average variance within them over *R*, or zero if that's negative. This is the bootstrap of Barton and Schruben with the decomposition of Song and Nelson.
4. **Widen the interval.** The run's own 95% interval is combined with the input's: half-width² = (the run's half-width)² + (t · σ<sub>input</sub>)², with *t* at *B* − 1 degrees of freedom. *From the data* is σ²<sub>input</sub>'s share of the variance of the run's mean.

The report's *How much the observed data adds* shows the sinks' results and the six the data moves most. `summary.json` has every result under `input_uncertainty`. The command line prints the sinks'.

## Reading it

- **Most of it from the data:** more replications won't help, more data will. Collect more observations of the inputs that matter before deciding on a narrow difference.
- **A little:** the run's own intervals tell most of the story.
- **A huge widening** often means some resamples push the system past its capacity: with so few observations, the model can't tell whether the real line keeps up. That's worth knowing before trusting any number from it.

## Cost and limits

The run takes *B* + 1 times as long. Twenty resamples is a reasonable start; with a handful, *t* is large and the intervals with the data are wide, honestly so. Comparisons of scenarios on the Simulation page don't resample: it's for a model's own run.

It doesn't say which data file contributes most. Resampling one file at a time would, at *B* runs per file.

## References

Barton, R. R. and Schruben, L. W. (2001), *Resampling methods for input modeling*, Proceedings of the Winter Simulation Conference, 372–378.

Song, E. and Nelson, B. L. (2015), *Quickly assessing contributions to input uncertainty*, IIE Transactions 47(9), 893–909.
