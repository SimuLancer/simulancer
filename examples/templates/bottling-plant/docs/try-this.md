# Try this

On the Simulation page, **+ New scenario** offers the four decisions: [the production plan](model:decisions.sequence), [the filler's speed](model:decisions.filler_speed), [the conveyor between filler and capper](model:decisions.buffer_after_filler) and [the accumulation after the capper](model:decisions.buffers_downstream). Numbers below are from the template's runs; see [Results and how to read them](results.md) for how to read them.

## On the Simulation page

1. **Find the shortest conveyor that's enough.** *Find the best values…* on the conveyor between filler and capper, from 3 to 20 m, with *Cases made per week* as the key result. Each metre adds less than the one before: 10 m adds 1,250 cases a week, 20 m 2,335. Where the gain stops being worth 2,000 a metre is the length to build.
2. **The faster filler, with and without the conveyors.** Make three scenarios: the faster filler alone, the conveyors alone (20 m and doubled), and both. Compare them: the filler alone adds 3,030 cases, the conveyors 4,505, both 7,435. Then look at the capper's *blocked* and *idle* in each: with the faster filler, the capper becomes the slowest machine after failures.
3. **Weigh the plans.** Compare *every day*, *twice a week* and *once a week*, and look at *Filler changing over* and *Cases made per week*. Then work out the stock for each with the table on [Data and assumptions](data-and-assumptions.md#for-the-trade-offs), with your own warehouse cost. At what holding cost per case does the daily plan win?
4. **Find the best combination.** *Find the best values…* with all four decisions, key result *Cost per case*. With more than two decisions it searches from the current values one step at a time, and stops when no step is better by the difference that matters.

## In the model

On the Modeling page, or in `model.yaml`:

- **Put cola first.** Swap the `lemon` and `cola` columns' headers in `data/plan-twice-weekly.csv`, so each round goes cola, orange, lemon. The filler's changeovers go from 160 to 200 minutes a week, since each round now goes from dark to light. A small change with three flavors; the more flavors a round has, the more its order matters.
- **Clean by flavor instead of by the clock.** Take the cleaning in place off the filler and give the cola to lemon changeover 2 h instead of 1 h: the full clean then happens once per round, when the darkest flavor leaves. Compare the filler's *failed* and *changeover* shares.
- **Upstream stops.** The depalletizer's 8-minute jams empty both conveyors before the filler; the V-graph says they hold 70 cases where 74 are needed. Make `c_dep` 40 m and see how much of the filler's 4.1% starved time goes away (little: in the template's runs, 455 cases a week, ± 94, and starved drops from 4.1% to 3.5%).
- **A second forklift.** Set `vehicles.forklifts.count` to 2. Nothing changes: the palletizer is never blocked with one. Make the warehouse 600 m away (`transports.to_warehouse.distance`) and try again.
- **Watch it.** The model doesn't record an animation: one week is about 190 MB of events. To see the line move, set the run length to `"1 d"` and turn on **Record an animation** in the model's settings, then set them back.
- **Your own line.** Replace the machines' times and stops with your downtime log (**Fit from data…** under each time), and the plan files with your own, keeping one column per flavor.
