# The concept

Two ideas sit under every model: how often things arrive, and what happens to them between one place and the next. Both look simple, and both hold most of the surprises.

## Rate and time between arrivals

An arrival process can be described two ways, and they are the same thing seen from two sides:

- **The rate:** how many arrive per unit of time. 60 an hour.
- **The time between arrivals** (the interarrival time): how long from one to the next. 1 minute on average.

One is the inverse of the other: a mean time between arrivals of 1 min is a rate of 1 per minute, 60 an hour. A mean of 55 s is 3,600 / 55 = 65.5 an hour; 30 s is 120 an hour. A source in SimuLancer takes either: a time between arrivals (`interarrival`, for [steady](model:sources.steady)) or rates per hour (`arrivals_per_hour`, for [by_hour](model:sources.by_hour)).

The mean is not the whole story. Parts that come exactly 60 s apart and parts that come 60 s apart *on average* have the same rate, and behave very differently, as the next section shows.

## Random arrivals bunch

When arrivals come from many people or places that don't coordinate (customers, couriers, orders, calls), the time between them is usually close to **exponential**, and the arrivals are called a **Poisson process**. Its properties are worth knowing by heart:

- **Short gaps are the most common.** With a mean of 60 s, half of all gaps are shorter than 42 s (the median is 0.69 times the mean), and 4% are shorter than 2.5 s.
- **Counts vary a lot.** At 60 an hour, the number of arrivals in a given minute is 0 in 37% of minutes, 1 in 37%, 2 in 18% and 3 or more in 8%. Over an hour, the count is 60 give or take 8 (the standard deviation is the square root of the mean).
- **No memory.** However long since the last arrival, the wait for the next is still 1 min on average. Arrivals don't "catch up".

So random arrivals come in clumps, with long gaps between the clumps. Nothing is wrong with the process: that is what random means. A clump can't be served faster than the server works, so it waits, and the gaps that follow are idle time that can't be saved for later.

The template's runs show the size of the effect. The [scanner](model:servers.scanner) takes 50 s a parcel and parcels arrive once a minute, so it is busy 83% of the time either way:

| Arrivals at [steady](model:sources.steady) | Parcels on the infeed | From arrival to scanned |
|---|---|---|
| Exactly every minute (`"1 min"`) | 1.00 | 110 s: 60 s riding, 50 s scanning, no waiting |
| Every minute on average (`"exponential(1 min)"`) | 3.07 ± 0.11 | 3.90 ± 0.10 min: the same 110 s, plus about 2 min of waiting |

(20 replications of 5 days; ± is the 95% interval.) The same rate, the same scanner, and more than twice the time: all of the difference is bunching. Queueing theory predicts it: for random arrivals and a constant service time, the mean line is ρ² / (2(1 − ρ)) with ρ = 50/60, which is 2.08 parcels, waiting 2.08 min on average. Add the 1 parcel riding and the model's 3.07 is what the formula says.

## Rates that change with the time of day

Real arrivals are rarely steady all day. [by_hour](model:sources.by_hour) sends 40 an hour from 07:00 to 10:00, 15 an hour until 16:00, 50 an hour until 19:00, and none at night: 360 a day. Within each period, arrivals are still random (Poisson) at that period's rate.

The daily average is 15 an hour, but no capacity should be planned on it: from 16:00 to 19:00 the rate is more than three times that. Averages over a day hide the peaks that decide how much room and how many people are needed.

## Arrivals in groups

Some things arrive together: pallets on a truck, passengers off a bus, a family at a restaurant. [trucks](model:sources.trucks) has a truck about once an hour (random), each with 8 to 16 pallets (12 on average). The pallet rate is 12 an hour, but they come as a block of a dozen at one instant and then nothing for an hour. A group is the most extreme bunching there is, and whatever takes the parts has to absorb a whole group at once or make it wait.

## Arrivals from data

When records of real arrivals exist, the model can replay them instead of drawing random ones. [door_log](model:sources.door_log) replays a week of an illustrative door counter: 558 visitors, more on Friday, a lunchtime peak every day, and a coach party of 12 who all came through at Wednesday 10:30.

Replayed arrivals are the same in every replication, so they never show what a different week could have looked like: the results vary only through the model's other randomness. Here there is none in that lane, and the report shows the lane's throughput the same in every replication. Replaying is right for checking the model against what happened; random arrivals fitted to the data are right for asking what could happen.

## What a connection holds

A connection is where parts are between two objects. Whatever kind it is, how many it holds on average follows one rule, **Little's law**:

> mean parts in it = rate through it × mean time each part spends in it

It holds for any connection, any arrival pattern and any rule for who goes first, as long as the run is long enough. Two lanes check it:

- **The [walkway](model:conveyors.walkway):** 15 parcels an hour on average, 2 min each: 15 × 2 / 60 = 0.50 parcels. The run says 0.50 ± 0.01.
- **The [infeed](model:conveyors.infeed):** 60 an hour, each spending 1 min riding and 2.08 min waiting at the end: 60 × 3.08 / 60 = 3.08. The run says 3.07 ± 0.11.

So a connection holds more for two reasons only: more parts go through it, or they stay longer. Travel time is the part of "longer" that never changes; waiting is the part that grows with bunching and with a busy next step.

## How full it gets

A mean hides the peaks. The walkway holds 0.5 parcels on average, but the busiest moment of each run had 6 to 9 on it. Room is decided by the peaks, and a connection can limit flow in three ways:

- **Room for so many.** A conveyor holds its length over its spacing: the 12 m infeed, at 0.5 m a parcel, holds 24. A queue holds its `capacity`, or any number without one. When a connection is full, the object feeding it waits (the source is *blocked*) or, if told to, drops the part.
- **Room at the entrance.** A part can get on a conveyor only once the previous one is a spacing away from the entrance, so a conveyor takes at most speed / spacing parts per unit of time. The [unloading](model:conveyors.unloading) conveyor runs at 0.1 m/s with 1.2 m per pallet: one pallet every 12 s, whatever the truck brings. A queue has no such limit.
- **What happens when the end is blocked.** A part at the end of a conveyor stays there until the next object takes it. On an **accumulating** conveyor (zero-pressure rollers, say) the parts behind keep moving and close up behind it, one spacing apart. On a **non-accumulating** one (a belt, a chain, a slat conveyor) the whole conveyor stops, and the gaps between parts stay as they were.

The last point matters only if the end can be blocked. A sink takes every part at once, so the walkway, the unloading conveyor and the lobby never back up from their end, and accumulating or not makes no difference there. The infeed ends at the scanner, which is busy 83% of the time, and that is where the [Experiments](experiments.md) show the difference. How each property is written is in [In SimuLancer](in-simulancer.md).
