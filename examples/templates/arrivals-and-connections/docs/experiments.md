# Experiments

Things to change, what to look for, and what the template's runs gave. All numbers are means over 20 replications of 5 days, with the 95% interval as ± where it matters. The first four are decisions on the Simulation page; the rest are edits on the Modeling page.

## 1. Double the rate and watch the infeed fill

Set [Steady arrivals](model:decisions.arrival_rate) to *120 an hour*. The scanner can do at most 72 an hour (one every 50 s), so this is more than it can take.

| | 60 an hour (current) | 65 an hour | 120 an hour |
|---|---|---|---|
| Scanner busy | 83.4% | 90.8% | 100% |
| Parcels on the infeed (of 24) | 3.07 ± 0.11 | 5.30 ± 0.23 | 23.66 |
| Infeed full | 0.0% | 0.3% | 80.2% ± 0.4% |
| Parcels held back at the entrance | 0.1% | 0.2% | 39.8% ± 0.3% |
| Parcels scanned per hour | 60.0 | 65.4 | 72.0 |
| From arrival to scanned | 3.90 ± 0.10 min | 5.70 ± 0.20 min | 20.86 min |

What to see:

- **Between 60 and 65 an hour** the rate goes up 9%, and the time from arrival to scanned goes up 46%. Near full use, each extra parcel waits behind more of the others: the line grows with ρ / (1 − ρ), and 1 − ρ shrinks from 0.17 to 0.09.
- **At 120 an hour** the infeed is packed: 24 parcels, each 50 s from the scanner's next free moment, so the last one waits about 20 min. It is full 80% of the time; the rest is the moment after each scan, when one parcel has gone and the next hasn't yet got on. The entrance holds parcels back 40% of the time, and the scanner turns out its 72 an hour. In the animation, the rollers are full end to end and the parcels move up one place every 50 s.
- **A longer conveyor doesn't help an overloaded line.** With 120 an hour and [Infeed conveyor length](model:decisions.infeed_length) at 24 m, the infeed holds 47.5 parcels instead of 23.7, the time from arrival to scanned doubles to 40.7 min, and the scanner still does 72 an hour. Room absorbs bunching; it can't absorb a rate above capacity.

## 2. Switch to non-accumulating and see the gaps travel

Set [Kind of infeed conveyor](model:decisions.infeed_kind) to *Non-accumulating* and play the animation. While a parcel waits at the scanner, the whole conveyor stands still with its parcels spread out as they arrived. When the scanner takes it, they all move together, and the gaps between them travel down to the scanner, which then waits for the next parcel even though the conveyor is full of parcels further back.

| | Accumulating | Non-accumulating |
|---|---|---|
| Parcels held back at the entrance | 0.1% | 3.3% ± 0.1% |
| Parcels scanned per hour | 60.0 ± 0.3 | 58.1 ± 0.2 |
| Scanner busy | 83.4% | 80.7% |
| Parcels on the infeed: mean / most at once | 3.07 / 19.3 | 2.33 / 11.3 |
| From arrival to scanned | 3.90 min | 3.27 min |

What to see:

- **The same conveyor holds less.** Stopped with its gaps, it fits only what was on it, about 11 parcels at the worst moment instead of 19. The entrance is blocked as soon as a parcel sits within 0.5 m of it.
- **The source pays.** The entrance holds parcels back 3.3% of the time, and while it does the source creates nothing, so 1.9 fewer parcels an hour come in. In a real system they wouldn't vanish: they would pile up before the entrance, where this model doesn't count them.
- **The time from arrival to scanned is shorter, and that's not good news.** It counts only parcels that got in. Fewer got in, so the line in front of the scanner was shorter. Read it with the parcels held back, never alone.
- **At 120 an hour** the difference shows in *full*: the accumulating infeed is full 80% of the time, the non-accumulating one 8% ± 1.2%, though it holds 20.4 parcels on average. The gaps keep it from ever packing all 24.

## 3. Change the speed

Set [Infeed conveyor speed](model:decisions.infeed_speed) to 0.5 m/s (the walkway's speed doesn't change). The ride drops from 60 s to 24 s:

- **The time from arrival to scanned** falls by the 36 s saved, from 3.90 to 3.32 min (± 0.10).
- **Parcels on the infeed** fall from 3.07 to 2.49: Little's law, 60 an hour × 36 s = 0.6 parcels fewer riding.
- **The waiting doesn't change:** about 2.1 min in front of the scanner either way. Speed moves parcels; it doesn't make the scanner faster or the arrivals more even.
- **The entrance** now takes a parcel every 1 s instead of every 2.5 s, so it never holds one back (0.0%).

With the non-accumulating kind as well, 0.5 m/s doesn't help the entrance: it still holds parcels back 3.3% of the time, because a stopped belt blocks its entrance at any speed.

## 4. Change the length

[Infeed conveyor length](model:decisions.infeed_length) changes two things at once: the room (every 0.5 m is one more parcel) and the ride (every metre is 5 s more at 0.2 m/s). Try 4 m at 60 an hour: room for 8 parcels and a 20 s ride. The infeed is full 2.5% ± 0.3% of the time, when a clump comes, and the entrance holds parcels back 0.8% of the time instead of 0.1%, so 59.6 an hour get scanned instead of 60.0. The time from arrival to scanned falls to 2.91 min, mostly from the shorter ride. At 120 an hour, see experiment 1.

## 5. Make arrivals even

On the Modeling page, set [steady](model:sources.steady)'s time between arrivals to the constant `1 min`. The rate is the same, and the infeed now holds exactly 1 parcel, the time from arrival to scanned is exactly 110 s (60 s riding, 50 s scanning), and every replication gives the same numbers. With `exponential(1 min)` the same rate costs 3.90 min: the difference is the bunching of random arrivals, explained in [The concept](the-concept.md).

## 6. Unload the trucks faster, or turn pallets away

- **Faster rollers:** set [unloading](model:conveyors.unloading)'s speed to 0.2 m/s. A pallet gets on every 6 s instead of 12 s, so trucks wait half as long: blocked 2.0% of the time instead of 3.8% ± 0.2%, and a pallet takes 65 s from the truck to the end instead of 2.16 min. In both, the ride is the smaller part: the rest is the wait to get on.
- **`when_blocked: drop` on [trucks](model:sources.trucks):** each pallet that finds no room is lost. All the pallets of a truck arrive at one instant and the conveyor takes one, so 91.8% of pallets are lost. Dropping fits people who leave when a place is full; it doesn't fit a group that waits its turn.

## 7. Check that the walkway's kind doesn't matter

Set [walkway](model:conveyors.walkway)'s type to accumulating and run again: every result is the same, to the last digit. Its end is a sink, which never makes a parcel wait, so the conveyor never stops. Accumulating or not is a question about what happens when the end is blocked; without a blocked end, there is no question.

While there, read the walkway's results: 0.50 parcels on it on average (15 an hour × 2 min), and 6 to 9 at the busiest moment of each run, during a peak. The room a connection needs comes from its peaks, not its mean.

## 8. Read the door log's results

[door_log](model:sources.door_log)'s throughput at [door_log_out](model:sinks.door_log_out) is 4.7 visitors an hour (558 over 5 days) with an interval of ± 0.0: replayed arrivals are the same in every replication. Edit `data/arrivals.csv` (on the Modeling page, under *Definitions › Data files*) to add or move rows, and the lane follows the file exactly. More on where these ideas apply: [Where it shows up](where-it-shows-up.md).
