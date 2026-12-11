# Experiment (`experiment`)

How the model runs: how many replications, how long each, the warm-up and the seed.

```yaml
experiment:
  replications: 30
  warmup: "8 h"          # optional: statistics start after it
  run_length: "120 h"    # measured time, after the warm-up
  seed: 20261009         # optional: same seed, same results (1 if left out)
  precision: 5%          # optional: how narrow the key results' intervals should be
  input_uncertainty: { resamples: 20 }   # optional: how much the observed data adds
```

Without a `seed`, the model uses 1, so its results still repeat from run to run; `validate` prints the seed in use. Each replication uses its own random streams, named after the objects that draw from them. Changing one object doesn't change the random numbers of the others, which keeps comparisons between scenarios fair.

`precision` doesn't change the run: it's the half-width of the 95% interval wanted for the key results, as a share of their mean (± 5% if it's left out; shares of time are judged at a fifth of it, in points). When a key result is wider, `run` warns and the report says how many replications would do. See [How many replications](../methods/replications.md#how-many-replications).

`input_uncertainty` resamples the observed data in the model's data files (2 to 200 times) and runs the model again for each, to tell how much the data's sample size adds to the results' uncertainty. The run takes that many times longer. See [How much the data adds](../methods/input-uncertainty.md).
