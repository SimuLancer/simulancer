# How it's modeled

The model follows a machine down the line, object by object. Every name below opens that object in the model.

```
release → frame → drum → wiring → test → pack → shipping
                                   ↑  ↓ 8%  ↘
                                  rework     scrap (failed again)
```

## Two models, one line

The two models are two part types, [standard](model:entities.standard) and [premium](model:entities.premium). They share every station; what differs is how long some stations take (the drum and wiring) and the packing material (a changeover at packing). Making them part types, rather than an attribute, lets each station give a time per type and lets the results split lead time and throughput by model.

## When the line works

Every station, the release and the technician follow one schedule, [two shifts](model:schedules.two_shifts): 06:00 to 14:00 and 14:00 to 22:00, Monday to Friday, 80 working hours a week. At 22:00 everything stops where it is: a machine half wired stays on the wiring station until 06:00. That is how a real line stops, and it's why lead time has a long tail (see [Results](results.md)).

Throughput is counted **per working hour** of this schedule (`throughput_per: two_shifts`), so 24 an hour means 24 in each hour the line runs, not averaged over nights and weekends.

## Release

[The release](model:sources.release) starts one machine every 2.5 minutes, exactly: it's the plan, not a random arrival. Each machine is standard or premium at random, 70/30. A real line would follow a sequence (all standard in the morning, or alternating); random is the hardest case for packing, since the model changes on 42% of machines.

When the first conveyor is full, release waits. Machines aren't lost; the plan just slips. The result *blocked* on the release is the share of working time it waited.

## Stations

- **[Frame](model:servers.frame):** about 2 minutes for either model (triangular from 1.8 to 2.4 min).
- **[Drum](model:servers.drum):** 2 minutes for a standard machine, 2.4 for a premium one, and it **jams**. Its jam failure runs on busy time: after a random 4 hours of work on average (exponential), it stops for 5 to 30 minutes, 15 on average. Counting busy time, not clock time, means a drum that waits for machines doesn't wear. A jam in progress at 22:00 is finished in the morning.
- **[Wiring](model:servers.wiring):** two stations side by side (`capacity: 2`), 4 minutes for a standard machine and 5 for a premium one. It's the longest step, but two stations at about 4.3 minutes each handle a machine every 2.15 minutes.
- **[Test](model:servers.test):** under 2 minutes. It takes machines back from rework before new ones (`input: priority`, [the retest conveyor](model:conveyors.c_retest) first), so a reworked machine doesn't wait behind a queue of new ones.
- **[Pack](model:servers.pack):** 1.5 minutes, plus a **changeover** of 1.5 minutes whenever the model is different from the last one packed: other cartons and foam. The changeover counts as busy time, and the results show it on its own.

## Test, rework and scrap

The test decides with two [attributes](model:attributes.tests) each machine carries:

- [`tests`](model:attributes.tests) counts the times the machine has been tested. The test adds 1 each time.
- [`outcome`](model:attributes.outcome) is drawn at each test, uniform from 0 to 1. Below 0.08 is a failure: 8% of tests.

The test's routes read them in order:

1. `outcome < 0.08 and tests >= 2`: failed after a rework, to [scrap](model:sinks.scrap).
2. `outcome < 0.08`: a first failure, to [rework](model:servers.rework).
3. Otherwise, to packing.

Drawing the outcome into an attribute, rather than splitting by percentages, is what lets the second rule see both the draw and the count. With a plain 8% split the model couldn't tell a first failure from a second.

[Rework](model:servers.rework) takes 8 to 20 minutes and needs one [technician](model:resources.technician) while it works. It has three benches (`capacity: 3`), so the number of technicians on shift decides how many machines are reworked at once; with one technician, a second failed machine waits on [its conveyor](model:conveyors.c_to_rework) even though a bench is free. The technician follows the same two shifts.

## Conveyors between stations

Every pair of stations is linked by an accumulating conveyor of 4.6 m at 0.2 m/s, with 1 m between machines: room for 4 machines, 23 seconds from end to end. These are the line's **buffers**. When the drum jams, frame goes on filling [the conveyor before the drum](model:conveyors.c_to_drum) until it holds 4 machines; then frame is **blocked**, and then release. When the drum restarts, wiring has had the machines on [its own conveyor](model:conveyors.c_to_wiring) to work on, for a few minutes.

[The conveyor before test](model:conveyors.c_to_test) is a decision: its length sets how many machines can wait for the test. A longer belt also takes longer to cross at 0.2 m/s.

Scrapped machines go through a queue, [q_scrap](model:queues.q_scrap), with no travel time, because nothing about moving them matters here.

## Ends

[Shipping](model:sinks.shipping) counts the machines that leave and their time in the system, from release, by model. [Scrap](model:sinks.scrap) counts the scrapped ones.

## The experiment

20 replications, each of 28 days after a warm-up of one day, from seed 20261021. The warm-up fills the line, which starts empty; a day is enough, since nothing builds up from week to week, and the warm-up check in the report finds no trend. Four weeks give each replication 20 working days, about 70 drum jams and 50 scrapped machines.

Next: [Data and assumptions](data-and-assumptions.md).
