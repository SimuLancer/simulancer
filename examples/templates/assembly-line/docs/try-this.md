# Try this

Each decision on the Simulation page changes one thing in the model. The numbers below come from the template's runs of each change on its own (20 replications, four weeks each), against the current line: 23.67 machines shipped per working hour and a lead time of 45.9 minutes.

## Release one machine every 2.25 minutes

[Release rate](model:decisions.release) asks the question the template is about: can the line make 11% more, 26.7 an hour instead of 24?

| | Every 2.5 min | Every 2.25 min |
|---|---|---|
| Shipped per working hour | 23.67 ± 0.03 | 25.80 ± 0.07 |
| Lead time | 45.9 min | 65.8 min |
| Drum: busy, failed, idle | 85.9%, 5.4%, 8.7% | 93.6%, 5.4%, 0.7% |
| Conveyor before the drum full | 17% | 55% |
| Frame blocked | 3.3% | 7.1% |
| Release blocked | 0.6% | 2.9% |

**What it teaches:** the line gains 2.1 machines an hour, not 3. The drum has no idle time left: busy or jammed 99% of the shift. Its arithmetic limit, 26.1 an hour with jams (see [Data and assumptions](data-and-assumptions.md)), is just what the line now ships. Machines pile up before it, frame and release wait, and lead time grows by 20 minutes. A plan of 26.7 an hour needs a faster drum or fewer jams, not more wiring.

## Wiring stations

[Wiring stations](model:decisions.wiring) goes from 1 to 3. Wiring is the longest step, the first place most people would add capacity.

- **One station** can't keep up: 4.3 minutes a machine is 14 an hour. The line ships 13.83 an hour, wiring is busy 99.8%, the conveyor before it is full 95% of the time, and release waits 42% of the shift. Lead time is 2.5 hours.
- **Three stations** at the current rate: 23.68 shipped (no change), wiring busy drops from 85% to 57%, lead time 45.5 min.
- **Three stations at 2.25 minutes:** 25.79 shipped, the same as with two.

**What it teaches:** the longest step isn't the bottleneck when it has two stations. What matters is work per machine divided by the stations doing it, and the drum's 2.16 minutes plus its jams beat wiring's 4.3 / 2 = 2.15. A busy figure of 85% at both says nothing about which is the limit; speeding up release and seeing which station runs out of idle time does.

## Rework technicians per shift

[Rework technicians](model:decisions.technicians) goes from 1 to 3. Rework has three benches, so each technician reworks one machine at a time.

| Technicians | Shipped | Lead time | Rework waiting for a technician | Failed machines waiting on the conveyor |
|---|---|---|---|---|
| 1 | 23.67 | 45.9 min | 28.6% | 0.19 |
| 2 | 23.67 | 45.7 min | 1.1% | 0.01 |
| 3 | 23.68 | 45.6 min | 0% | 0.01 |

**What it teaches:** a second technician almost empties the rework queue, and the line doesn't notice. Only 8% of machines go to rework, and they come back to test ahead of new ones, so a few minutes' wait there barely moves the mean lead time. One technician at 45% is enough for this failure rate. The decision becomes interesting when tests fail more often: try it after raising the failure share in the test's routes.

## How frame and drum move machines on

[How frame and drum move machines on](model:decisions.front_of_line) changes the front of the line from buffered to **paced**: frame and drum become a paced line that moves both machines on together every 2.5 minutes, with room for one machine between them instead of four.

| | Buffered (current) | Paced every 2.5 min |
|---|---|---|
| Shipped per working hour | 23.67 | 22.48 ± 0.07 |
| Lead time | 45.9 min | 62.4 min |
| Frame blocked | 3.3% | 22.0% |
| Drum blocked | 0.01% | 11.4% |
| Release blocked | 0.6% | 5.2% |

The paced line stopped for 5.8% of its working time, about 1,180 times in four weeks, and nearly every stop was caused by the drum. Two reasons: a jam at the drum now stops frame too, since there's no buffer to fill; and a premium machine's drum time runs from 2.2 to 2.8 minutes, over the 2.5-minute takt on 37.5% of premiums, so the line waits for it about one move in nine.

**What it teaches:** a buffer between two stations is what lets one keep working while the other is slow or stopped. A paced line makes the work easy to see and to balance, but every variation at one station becomes lost time at the other. Pacing works when the stations' times are well under the takt and the failures are rare; here neither is true.

## Packing changeover

[Packing changeover](model:decisions.pack_changeover) cuts the changeover from 1.5 minutes to 30 seconds, as if packing had both models' material at hand.

- Time on changeovers: 24.8% of packing's shift down to 8.3%. Packing busy: 84.0% down to 67.5%.
- Shipped: 23.67, no change. Lead time: 45.9 down to 41.8 min.

**What it teaches:** a quarter of packing's time was changeovers, but packing wasn't the limit, so cutting them shortens the wait at packing and nothing else. It would matter at a faster release, where packing at 2.13 minutes a machine would be next after the drum. The other way to cut changeovers, releasing the models in blocks instead of at random, can't be tried here; see [Not modeled](not-modeled.md).

## Room before the test station

[Room before the test station](model:decisions.test_buffer) sets the length of [the conveyor before test](model:conveyors.c_to_test), 2 to 12 m: room for 2 to 12 machines.

| Length | Machines | Shipped | Lead time |
|---|---|---|---|
| 2 m | 2 | 23.67 | 45.5 min |
| 4.6 m (current) | 4 | 23.67 | 45.9 min |
| 12 m | 12 | 23.67 | 47.2 min |

**What it teaches:** a buffer helps only where the station before it gets blocked. Wiring is blocked 0.02% of the time, so more room before test buys nothing, and a longer belt at 0.2 m/s takes 60 seconds to cross instead of 23, which shows up in lead time. Buffers belong where a station stops often: before and after the drum.

## Combine them

Some combinations worth running as scenarios:

- **Faster release with three wiring stations:** 25.79 shipped, as with two. It confirms the drum is the limit.
- **Faster release, paced front:** 22.49 shipped, the same as the paced front at the current rate. The takt of 2.5 minutes caps the front at 24 an hour, and the drum's overruns take it lower, whatever release plans.
- **Faster release, quicker changeover:** 25.80 shipped, no more than without it, but lead time drops from 65.8 to 57.4 minutes. Packing isn't the limit, but at 92% busy it was where machines waited longest after the drum.

Next: [Not modeled](not-modeled.md).
