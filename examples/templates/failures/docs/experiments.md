# Experiments

Each decision on the Simulation page, what to expect and why. Every number here comes from this template's runs: 40 replications of 28 days after a 1-day warm-up, with a 95% confidence interval (±) where it matters. A scenario and the current setup run on the same random numbers, so a difference between them comes from the decision, not from luck.

## The same availability in two shapes

Set [the MTBF](model:decisions.mtbf) and [the MTTR](model:decisions.mttr) together, one row at a time. Every row keeps the press's availability at 90.9%:

| MTBF | MTTR | Breakdowns in 28 days | Press down | Lead time | Wait for the press, 90th percentile | Longest wait |
|---|---|---|---|---|---|---|
| no breakdowns | | 0 | 0% | 4.7 min | 5.1 min | 19 min |
| 20 min | 2 min | 1,605 | 8.0% | 7.6 ± 0.1 min | 12.2 ± 0.3 min | 37 ± 2 min |
| **2 h** (as it is) | **12 min** | 268 | 8.0% | 12.1 ± 0.5 min | 26.3 ± 1.4 min | 83 ± 5 min |
| 6 h | 36 min | 89 | 8.0% | 22.4 ± 1.8 min | 60.7 ± 5.4 min | 174 ± 14 min |
| 12 h | 72 min | 44 | 8.0% | 38.0 ± 4.5 min | 115 ± 13 min | 288 ± 26 min |

(The first row is the model with the press's failures removed, to show what the failures cost. It isn't an option on the Simulation page.)

What to read in it:

- **Throughput doesn't move:** 48.0 parts an hour in every row. The press can make 54.5 an hour in all of them, more than arrives, so everything that arrives gets shipped. Availability decides that, and it's the same.
- **The press is down 8.0% of the time in every row,** with 36 times fewer breakdowns at the bottom than at the top.
- **Waiting grows with the length of the stops.** Short, frequent stops add 2.9 minutes to the lead time; long, rare ones add 33. A 12-hour MTBF sounds better than a 20-minute one, and for the parts it's five times worse. The [figure in The concept](the-concept.md#the-same-availability-two-shapes) shows why: each long stop piles up a queue that takes hours to clear.
- **The rare shapes need more replications.** With 44 breakdowns per run, the lead time at 12 h / 72 min varies a lot from run to run (± 4.5 minutes on 38), and the report's replications check asks for more to reach ± 5%. The difference with the other rows is far larger than that, so the conclusion holds.

## Off the diagonal: changing one, not both

- **A better MTBF:** 6 hours with the 12-minute MTTR gives 96.8%. The press is down 2.7% of the time, and the lead time falls to 6.4 ± 0.1 minutes.
- **A worse MTTR:** 2 hours with 36 minutes gives 120 / 156 = 76.9%, so 46.2 parts an hour, fewer than the 48 that arrive. The line ships 46.0 an hour, and the queue in front of the press grows for the whole run: the lead time reads about 16 hours, and it would read more in a longer run, since it never settles. 20 minutes with 72 minutes is worse still. When availability × rate is below the arrivals, no buffer or priority helps: the press itself has to stop less, or for less.

## The part in hand

[The part in the press when it breaks down](model:decisions.part_in_hand) carries on (as it is) or starts again from the beginning:

| MTBF / MTTR | Carries on | Starts again | Press busy, carries on → starts again |
|---|---|---|---|
| 20 min / 2 min | 7.6 ± 0.1 min | 9.6 ± 0.2 min | 80.1% → 82.1% |
| 2 h / 12 min | 12.1 ± 0.5 min | 13.0 ± 0.5 min | 80.1% → 80.4% |
| 12 h / 72 min | 38.0 ± 4.5 min | 38.6 ± 4.6 min | 80.1% → 80.2% |

Starting again repeats, on each breakdown, the work already done on the part: about half a minute here. With 1,605 breakdowns that's 2 points more busy time and 2 minutes more lead time; with 44, it's lost in the noise. It matters when breakdowns are frequent compared with the process time: a 2-hour oven cycle and breakdowns every few hours would be another story.

## Trimmer tool changes

[Tool changes](model:decisions.tool_changes) every 250 parts (as it is), every 100, or none:

| Tool changes | Changes in 28 days | Trimmer down | Trimmer idle | Lead time |
|---|---|---|---|---|
| None | 0 | 0% | 27.9% | 11.1 ± 0.4 min |
| **Every 250 parts** | 129 | 3.2% | 24.7% | 12.1 ± 0.5 min |
| Every 100 parts | 323 | 8.0% | 19.9% | 13.6 ± 0.5 min |

- **The count follows the parts:** about 32,300 parts in 28 days make 129 changes of 250, or 323 of 100. If more orders arrived, there would be more changes per day, at the same changes per part.
- **The buffer absorbs them.** A 10-minute change lets the press fill the buffer: 10 minutes × 54.5 parts an hour = 9.1 parts, and it holds 10. So the press is blocked only 0.1% to 0.2% of the time, and the lead time grows by about the change itself: parts that reach the trimmer during a change wait for it. Make [the buffer](model:queues.buffer) smaller on the Modeling page to see the changes reach the press.

Back to [the home page](../README.md), or see [Where it shows up](where-it-shows-up.md).
