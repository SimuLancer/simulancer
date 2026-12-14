# The concept

## A transport is a server that moves

A machine takes a part, works on it and lets it go. A vehicle does the same, except that its "work" is a trip: it has to get to the part, load it, drive it somewhere, unload it, and it ends the trip somewhere else. So everything that matters for a server matters for a fleet:

- **How much work comes in:** bins per hour, and how far each has to go.
- **How long each job takes:** a trip, which is more than the loaded drive.
- **How many servers there are:** the fleet size.
- **When they're available:** shifts, breaks, charging and breakdowns.

And what a server's queue tells you, a transport tells you too: parts wait for a vehicle the way they wait for a machine, and the wait grows fast as the fleet gets close to fully busy.

## Where a vehicle's time goes

A trip in this template, for one tugger fetching bins for line A:

```
 empty drive        load           loaded drive      unload
 line → store    20 s a bin       store → line A    20 s a bin
 80 s (road A)   (+ up to 2 min   120 m at 1.5 m/s  
 133 s (road B)  waiting for more)     80 s
```

The loaded drive is the only part of the trip anyone thinks of as "transport". In the template's runs, with two tuggers, their time on shift splits like this (30 replications of three weeks):

| Share of the time on shift | | Where it comes from |
|---|---|---|
| Loaded driving | about 22% | 15.5 trips an hour for the fleet, 152 m each on average (60% go 120 m, 40% go 200 m) |
| Empty driving | 21.8% (reported as *empty travel*) | the same trips back: a tugger waits at the line it delivered to, so the next call starts with the drive back |
| Loading and unloading | about 24% | 40 s a bin, about 43 bins an hour on shift |
| Waiting to fill up | about 15% | up to 2 minutes at the store for more bins |
| *Busy*, all of the above | 82.2% | |
| Charging and breakdowns | 11.7% (reported as *failed*) | 30 minutes of charging every 4 hours of work |
| Idle | about 6% | |

The loaded driving and the loading are fixed by the work: 40 bins an hour have to be loaded, carried and unloaded. The rest depends on how the fleet is run. Empty driving is as large as loaded driving here because every trip goes one way only: nothing comes back from the lines. Waiting to fill up is time spent to make fewer trips.

## Why one more vehicle helps less than expected

With one tugger the fleet can't keep up: a bin waits about an hour, and the store's lanes fill up. Two tuggers bring the wait down to 5.7 minutes, three to 2.9. Then it stops falling:

| Tuggers | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| Wait for a tugger, bins for line A (min) | 56.0 | 5.7 | 2.9 | 2.4 | 2.2 | 2.1 |
| Gained by the last tugger (min) | | 50.3 | 2.8 | 0.6 | 0.2 | 0.1 |

The wait has three parts, and only the first shrinks with more vehicles:

- **Waiting for a free vehicle:** the queueing part. It's large when the fleet is nearly always busy, and it's what the second and third tugger remove.
- **Waiting for a free vehicle to get there:** a tugger that's free is at the line it last delivered to, 80 or 133 seconds away. Adding tuggers doesn't bring them closer. Only a place where idle tuggers wait near the store would, and that is a decision about *where* vehicles wait, not how many there are.
- **Waiting for the whole fleet to come back:** all tuggers stop at the same time for the drivers' break. Bins called during the 30 minutes wait for the break to end however many tuggers there are.

In the template's runs, with five tuggers the wait is 2.2 minutes. With the same five and no breaks it is 1.1 minutes, and that remaining minute is the drive back from the line. So beyond three tuggers, staggered breaks or a parking place near the store would do more than a fourth tugger.

The other half of the story is utilization: the busy share falls slowly as the fleet grows (82% with two, 72% with three, 54% with five), because each extra tugger also makes trips with fewer bins and spends more time waiting for them to fill up. A fleet that looks "busy" is not always a fleet that is short of vehicles: read *busy* together with *empty travel* and *parts per trip*.

## Bigger loads and faster vehicles

- **More bins a trip** means fewer trips, so less empty driving. But a tugger that waits for a fourth bin holds the first three: the bins wait less for a tugger, and longer on it. With two tuggers, going from 2 to 4 bins a trip cuts the wait from 16.8 to 5.7 minutes; from 4 to 8, only to 4.3, because trips are seldom full: 3.1 bins on average.
- **A faster vehicle** shortens both drives, loaded and empty, but not loading, unloading, waiting to fill up or charging. Doubling the speed from 1.5 to 3 m/s takes the wait from 5.7 to 3.3 minutes, not to half the trip time.

[Experiments](experiments.md) has the full tables. [In SimuLancer](in-simulancer.md) shows how each of these is written in the model.
