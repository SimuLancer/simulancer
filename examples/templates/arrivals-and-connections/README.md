# Arrivals and connections

Every model starts with two questions: **when do parts come in**, and **how do they get from one object to the next**. This template answers both with almost nothing else in the way: four sources, four sinks, the connections between them, and one scanner so that one conveyor has an end that can make parts wait.

```
 steady    ──── infeed (accumulating conveyor, 12 m) ────> scanner ── to_exit (queue) ──> steady_out
 by_hour   ──── walkway (non-accumulating conveyor, 24 m) ──────────────────────────────> by_hour_out
 trucks    ──── unloading (roller conveyor, room for 5) ────────────────────────────────> trucks_out
 door_log  ──── lobby (queue) ──────────────────────────────────────────────────────────> door_log_out
```

Each lane is one way to arrive, carried by one kind of connection:

- **A steady rate:** [steady](model:sources.steady) sends a parcel about once a minute, at random. Its [infeed](model:conveyors.infeed) is an accumulating conveyor into a [scanner](model:servers.scanner) that takes 50 s a parcel, so it is the lane where parcels wait.
- **A rate by the hour:** [by_hour](model:sources.by_hour) is busy in the morning and late afternoon and quiet at night. Its [walkway](model:conveyors.walkway) is pure travel: 2 minutes, with room to spare.
- **Arrivals in groups:** a truck of 8 to 16 pallets comes about once an hour at [trucks](model:sources.trucks). The short [unloading](model:conveyors.unloading) conveyor takes one pallet every 12 s, so the truck waits while it unloads.
- **Arrival times from a file:** [door_log](model:sources.door_log) replays a week of a door counter, `data/arrivals.csv`. The [lobby](model:queues.lobby) is a queue with no travel time.

Each connection is drawn with its own look (the Modeling page's *Drawn as*): rollers, a belt, a lane painted on the floor and an area marked for people.

## What to try first

1. **Run it as it is** and play the animation from Monday 07:00. Watch the infeed: most of the time a parcel or two rides along it, then a few arrive close together and a short line forms in front of the scanner. In the report, the infeed holds 3.07 parcels on average (± 0.11, 20 replications) and a parcel takes 3.90 min from arrival to scanned, though it rides for 1 min and is scanned in 50 s.
2. **Double the steady arrivals** ([Steady arrivals](model:decisions.arrival_rate): 120 an hour). The scanner can't keep up, the infeed is full 80% of the time and the entrance holds parcels back 40% of the time.
3. **Switch the infeed to non-accumulating** ([Kind of infeed conveyor](model:decisions.infeed_kind)) and watch the gaps between parcels stay put while the conveyor stops.

[Experiments](docs/experiments.md) walks through these and more, with the numbers.

## The pages

- [The concept](docs/the-concept.md): rate and time between arrivals, why random arrivals bunch, and what a connection holds.
- [In SimuLancer](docs/in-simulancer.md): every property of a source and of each kind of connection, and what it does here.
- [Experiments](docs/experiments.md): what to change on the Simulation page, and what happens.
- [Where it shows up](docs/where-it-shows-up.md): the same ideas in real systems.

## Left out on purpose

No part types beyond one per lane, no routing, no failures, no shifts, no costs. The scanner is the only object that works on parts, and only because a sink takes every part the moment it arrives: without something at the end that can say "not yet", no connection would ever fill. The numbers are illustrative, and so is the door log.
