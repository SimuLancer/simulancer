# The concept

Two machines that can do the same work are better than one, but only if the work gets to the one that is free. The rule that sends parts to them decides that. The same holds the other way around: when one station takes parts from two places, its rule decides who waits.

## Splitting the work

Picture the two mills of this template. About 60 parts arrive an hour, and each mill makes about 40 an hour. Split evenly, each mill is busy 75% of the time, and on average there is spare capacity for everyone. But parts don't arrive evenly: some minutes bring three, some none. A part waits whenever its mill is busy, even if the other mill is idle at that moment. How often that happens depends on the rule:

- **A rule that doesn't look** (at random, or by what the part is) sends a part to a busy mill while the other one is idle about as often as not. Each mill then behaves like a machine of its own with its own line, and waits are long.
- **A rule that takes turns** (round robin) spreads the parts more evenly in time: each mill gets every other part, so its arrivals are more regular than random ones. Waits are shorter, but it still doesn't look.
- **A rule that looks** (the shortest queue) sends each part where fewer parts are waiting. It is the closest the line gets to one shared line for both mills, which is the best two machines can do: no part waits while a machine it could use is idle.

The average split can be the same and the waits very different. In this template, *by type* and *shortest queue* both send about 60% of the parts to mill A, but parts take about 11 minutes with the first and 8 with the second.

## When a machine stops

A breakdown is where it shows most. Mill B stops for 10 to 20 minutes about once an hour. A rule that doesn't look keeps sending parts to it: they pile up on B's conveyor and wait for the repair, while mill A has room. Once B's conveyor is full, even the source has to wait, and fewer parts get in. A rule that looks sees B's conveyor filling up and sends new parts to A. Only the parts already on their way to B wait for the repair.

```
                       mill B breaks down
                       │<──── 15 min ────>│
round robin:   A  ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■     every other part
               B  ■ ■ ■ · · · · · · · · · · ■ ■   waits for B
shortest       A  ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■ ■   new parts go to A,
queue:         B  ■ ■ ■ · · · · · · · · · · ■ ■   only those on c_b wait
```

## "First available" means first with room

A rule that sends parts to the first machine with room sounds like a rule that looks, but room is not the same as idle. Mill A's conveyor holds 18 parts; the rule sends every part to A until those 18 are there, so each part waits behind up to 18 others while mill B is mostly idle. Use it when the first machine is much faster or cheaper, and the conveyor in front of it is short.

## Merging: who waits, not how long

At a station that takes from two places, the rule decides the order. As long as the station works whenever someone is waiting, and every part takes the same time there, the total waiting stays the same whatever the order: serving one part earlier makes another one later. So the order doesn't change the average lead time. It changes who waits: giving mill A's parts priority shortens their wait and lengthens mill B's, and taking the part due first means fewer parts are late. And the order only matters when there is a line: with a second inspector, nobody waits and every rule gives the same result.

[In SimuLancer](in-simulancer.md) shows how each of these rules is written, and [Experiments](experiments.md) measures them.
