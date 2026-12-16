# Experiments

The Simulation page offers three decisions. Every number below comes from this template's runs: 20 replications of a 7-day week after a 1-day warm-up. The ± on parts per hour is at most 0.03 parts an hour, so differences of 0.1 or more are real. *Waiting to unload* is machine A's *done and waiting to be unloaded*; *busy* and *walking* are the operators', as shares of their shift.

## One operator for two machines, or one each

[Operators](model:decisions.operators): 1 or 2.

| | Parts per hour | Machine A running | Waiting to unload | Operators busy | Walking |
|---|---|---|---|---|---|
| One operator | 20.1 | 58.7% | 11.5% | 66.9% | 7.3% |
| Two operators | 21.4 | 62.4% | 5.8% | 33.8% each | 2.1% |

**What to expect:** a second operator removes machine interference, but not much more. Output rises 6%, the machines' waiting halves, and each person is idle two thirds of their shift. With two operators, each settles at one machine (the nearest free one goes) and walks only the 4 m between its loading and unloading benches.

**Why the waiting doesn't go to zero:** both operators take their break at the same time, so for 30 minutes a shift the machines finish their parts and stand. That 5.8% is the breaks. Cover the breaks too and the waiting drops to 1%.

**What to look at:** parts per hour per person. One operator makes 20.1 parts an hour; two make 10.7 each. Whether 1.3 more parts an hour pays for a second person is a question of costs, not of the model. See [The concept](the-concept.md#utilization-of-people-against-machines).

## Walking distance

[Distance between the machines](model:decisions.distance): 10 m (as drawn), 25 m or 50 m, walked at 1.2 m/s.

| Distance | Parts per hour | Machine A running | Waiting to unload | Operator busy | Walking |
|---|---|---|---|---|---|
| 0 m (not a choice, for reference) | 21.0 | 61.3% | 8.8% | 62.2% | 0% |
| 10 m | 20.1 | 58.7% | 11.5% | 66.9% | 7.3% |
| 25 m | 19.4 | 56.5% | 14.4% | 71.1% | 13.8% |
| 50 m | 18.1 | 52.9% | 19.4% | 77.8% | 24.1% |

**What to expect:** every walk is time the operator is away from both machines, so interference grows with distance. At 50 m the operator spends a quarter of the shift walking, over 23 km a day, and output is 10% lower than at 10 m. The walk adds to the operator time away, *b*, in [the concept's](the-concept.md#how-many-machines-one-person-can-run) *n'*: (1.67 + 3.5) / (1.67 + 0.7) = 2.2 machines per person at 50 m, close to the two they have.

**Try it with two operators:** distance changes nothing (21.4 parts an hour at 10, 25 or 50 m). Each operator stays at their own machine and never crosses the aisle. Layout matters when people share machines, and only then.

## Breaks

[Breaks](model:decisions.breaks): 30 minutes per 8-hour shift, 1 hour (15 + 30 + 15 minutes), or covered by a relief operator.

| Breaks | One operator | Two operators |
|---|---|---|
| Covered (nobody leaves the machines) | 21.4 | 22.7 |
| 30 minutes a shift | 20.1 | 21.4 |
| 1 hour a shift | 18.9 | 20.2 |

Parts per hour.

**What to expect:** a 30-minute break is 6.25% of the shift, and costs 6% of the output. Not all of it: a machine loaded just before the break keeps running into it. The covered breaks model the relief operator as someone always on duty; their own walk to the machines isn't modeled.

**The comparison to make:** with one operator, covering the breaks gives 21.4 parts an hour, as much as a second full-time operator who takes the breaks with the first. A relief operator who covers the breaks of several cells does the same job for a fraction of the hours.

## What else to try

- **One operator, 50 m, breaks covered** against **two operators, 10 m, 30-minute breaks**: layout and breaks against headcount.
- **Change the running time** on the Modeling page to a fixed `3.5 min` (it's `uniform(2 min, 5 min)`): with one operator, no walking and no breaks, the machines then wait 0.3% of the time instead of 3.9%. Interference comes from variability. See [The concept](the-concept.md).

Where else people are shared like this: [Where it shows up](where-it-shows-up.md).
