# Experiments

The Simulation page has two decisions: the threshold in the routing condition, and a value in the cutting-times table. The numbers below come from this template's runs: 40 replications of 14 days each after a 1-day warm-up, with 95% confidence intervals (±). Boards arrive 12 an hour in every run, and 12 an hour are cut: neither decision changes how much the shop cuts, only how long boards wait.

## Where the numbers start

With the limit at 4 and the current blade:

- **The main saw is 85% busy** and the bench 16%. Alone, the main saw would be 96% busy: oak takes 6 minutes, pine 4, so a board takes 4.8 minutes on average, and one arrives every 5.
- **A board spends 12.2 minutes in the shop** (± 0.1), 2.6 times its cutting time on the main saw ([`flow_factor`](model:measures.flow_factor)).
- **The shop holds 2.4 boards on average** ([`open`](model:variables.open)), and more than 4 for 13.5% of the time ([`over_limit`](model:measures.over_limit)).
- **1.3 boards an hour go to the bench,** out of the 5.1 an hour that are 2 m or shorter.

A check that the variable counts what it should: boards in the shop are the parts in the system, so Little's law gives 12 an hour × 12.2 minutes = 2.4 boards, the mean of `open`. The report's warm-up chart, *parts in the system over time*, is this variable followed over the run.

## The threshold: [Boards in the shop before short ones go to the bench](model:decisions.limit)

| Limit | Time in the shop | Boards in the shop (mean / highest) | Over the limit | To the bench | Main saw busy | Bench busy |
|---|---|---|---|---|---|---|
| 0 (every short board) | 10.1 min | 2.0 / 11.4 | 82.6% of the time | 5.2 /h | 55% | 62% |
| 1 | 9.6 min | 1.9 / 11.2 | 53.1% | 4.2 /h | 63% | 50% |
| 2 | 9.6 min | 1.9 / 10.9 | 30.0% | 2.7 /h | 74% | 33% |
| 4 (as built) | 12.2 min | 2.4 / 11.9 | 13.5% | 1.3 /h | 85% | 16% |
| 6 | 15.8 min | 3.2 / 13.4 | 8.3% | 0.8 /h | 89% | 10% |
| 10 | 23.2 min | 4.6 / 16.9 | 4.2% | 0.4 /h | 93% | 5% |
| 30 (bench nearly never) | 48.6 min | 9.7 / 33.4 | 0.6% | 0.06 /h | 95% | 1% |

Intervals are within ± 0.1 minutes up to a limit of 4, and widen as the main saw fills: ± 0.4 minutes at 10 and ± 3.5 at 30. "Highest" is each replication's highest count, averaged.

- **The best limit is 1 or 2,** about 9.6 minutes: the two are within each other's intervals. Short boards go to the bench only when the main saw already has work, so the bench takes the overflow, and never a board that finds the shop empty and could start on the faster main saw at once.
- **Lower is worse again:** with a limit of 0, every short board goes to the bench, even when the main saw is free, and the bench takes 1.5 times as long. The bench becomes the busier saw (62%).
- **Higher, the main saw carries almost everything** and runs near 96% busy, where waiting grows fast: at 30, boards spend four times as long in the shop as at 4.

This is the shape of most overflow rules: sending work elsewhere too early wastes the fast resource, too late lets the queue grow. The threshold is a number in one condition, so the Simulation page can sweep it.

## Following the variable over time

`open` is followed over the whole run, so it has a mean over time and a highest value. [`over_limit`](model:measures.over_limit) follows a condition on it, `open > limit`, which is 1 while it holds: its mean is the share of the time the shop is over the limit.

That share is not the share of short boards sent to the bench. At the limit of 4, the shop is over the limit 13.5% of the time, yet 25% of short boards go to the bench (1.3 of 5.1 an hour). The reason is in the condition: the source's `sets` adds the new board to `open` before routing, so a board goes to the bench when it finds 4 or more already there, not more than 4. A version of the measure with `open >= limit` gives 25.3% of the time (± 0.5), the same as the share of boards: arrivals at random see the shop as it is on average over time. Small details of when a formula is worked out change what it means, which is why the pages say for each formula when it's checked.

## A value in the table: [Oak on the main saw](model:decisions.oak_blade)

The new blade's table, `data/woods-new-blade.csv`, cuts oak in 5 minutes instead of 6. Nothing else changes: the decision swaps the table's file, and the saws, the condition and the measures read the new value.

| Limit | Blade | Time in the shop | Main saw busy | To the bench |
|---|---|---|---|---|
| 4 | current | 12.2 min | 85% | 1.3 /h |
| 4 | new | 10.2 min | 81% | 0.9 /h |
| 2 | current | 9.6 min | 74% | 2.7 /h |
| 2 | new | 8.4 min | 70% | 2.4 /h |

At the limit as built, the new blade saves 2 minutes a board. Moving the limit from 4 to 2 saves 2.6 minutes with no new blade: a change in a rule can be worth as much as a change in a machine. Both together give 8.4 minutes.

The flow factor divides by the main saw's time from the table, so with the new blade it divides oak by 5 minutes, not 6: compare flow factors only within one blade.

## Try next

- **Make the condition about wood, not length:** `open > limit and type == pine` sends only pine, the quicker wood on the bench.
- **Read a draw in the condition:** `uniform(0, 1) < 0.3` sends 30% of boards at random, whatever the shop's state; compare with a threshold that sends as many.

Next: [where the same logic shows up](where-it-shows-up.md).
