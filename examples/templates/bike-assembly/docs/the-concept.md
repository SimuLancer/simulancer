# The concept

Most waiting in a line comes from a busy machine: parts queue because the server is working on someone else. This template is about two other kinds of waiting, which happen even when nothing is busy:

- **Waiting for a mate:** a part that has to be joined with others waits until they're all there.
- **Waiting for a batch:** a part that is processed with others waits until there are enough of them.

Both are built into the process, not caused by a lack of capacity, so adding machines doesn't remove them.

## Matching parts for an assembly

A bike is a kit: one frame and two wheels. The kit is complete only when its scarcest part arrives. If frames and wheels come from separate suppliers, each at random, one of them is always a little ahead, and its parts wait for the other's.

**Equal rates on average are not enough.** Suppose wheels came at exactly the rate the frames need them, one every 2 minutes for a frame every 4, with no limit on how many can wait. Over two weeks, the difference between the two counts wanders like a coin-tossing score: sometimes frames are ahead, sometimes wheels, and the gap keeps growing. In this template's runs (40 replications), a frame then took 77 ± 30 minutes on average to be assembled into a bike, against 8.6 minutes in the template, and the longest line of frames in a run was 63 on average. Nothing was ever short on average.

**What real lines do** is let one part lead and keep a capped stock of the other:

- The frames lead: they come when they come.
- The wheels come a little faster than needed (37.5 an hour for the 30 the frames use), onto a rack that holds 12. When the rack is full, the supplier stops until there is room.

The rack is a buffer that decouples the two streams. The bigger it is, the less often a frame finds it empty, and the longer wheels sit on it:

| Wheel rack | Frame in to bike assembled | Wheels on the rack, on average | A wheel waits |
|---|---|---|---|
| 4 wheels | 11.5 min | 1.9 | 3.9 min |
| 8 wheels | 9.6 min | 4.9 | 9.8 min |
| **12 wheels** (the template) | **8.6 min** | **8.3** | **16.7 min** |
| 24 wheels | 7.7 min | 19.8 | 39.7 min |
| No limit | 7.6 min | grows without end | grows without end |

The first column is the assembly's side: the 5.3 minutes of work, the wait for a free station, and the wait for wheels. With no limit on the rack, there's no wait for wheels left, so 7.6 minutes is the floor, and a rack of 24 is already almost there. The last row's price: with no cap and a supplier faster than needed, wheels pile up by 7.5 an hour. The template keeps 12 as a middle ground. The rack's size is a decision on the Simulation page, [Wheels the rack holds](model:decisions.wheel_rack); the row with no limit comes from a run with the rack's capacity taken out of the model, and the matched rates above from a run with the wheels' rate changed.

## Why a batch adds waiting

The oven cures 8 bikes at a time. Bikes come out of assembly one by one, about every 4 minutes. The first bike of a batch waits for 7 more, about 28 minutes; the last waits for none. On average, a bike waits for half of the others:

```
waiting to fill  ≈  (batch − 1) / 2 × time between bikes
                 =  (8 − 1) / 2 × 4 min  =  14 min
```

The template's runs agree: bikes spend 34.0 minutes at the oven, 20 of them curing and 14 waiting for the batch to fill. That's a third of the lead time (42.7 minutes from the frame's arrival), and none of it is because the oven is busy: it's busy only 62% of the time.

This waiting grows with the batch size: every bike added to the batch adds half a time between bikes, 2 minutes, to everyone's wait.

## The batch size that balances both

A smaller batch waits less to fill, but the oven runs more often for the same bikes. Each cycle takes 20 minutes, whatever its size, so the oven's capacity is the batch size times three an hour:

| Batch | Oven capacity | Oven busy | Lead time |
|---|---|---|---|
| 4 | 12 bikes/h | 100% | grows without end: 15 come in, 12 go out |
| 5 | 15 bikes/h | 99% | 172 ± 23 min |
| 6 | 18 bikes/h | 83% | 42.5 min |
| **7** | 21 bikes/h | 71% | **41.1 min** |
| 8 (the template) | 24 bikes/h | 62% | 42.7 min |
| 10 | 30 bikes/h | 50% | 46.7 min |
| 12 | 36 bikes/h | 42% | 50.7 min |
| 16 | 48 bikes/h | 31% | 58.7 min |

Lead times are means over 40 replications of two weeks each, within ± 0.4 minutes unless given.

Two forces meet:

- **Below the balance,** the oven is the bottleneck. With batches of 5 it has to cure 15 bikes an hour with a capacity of 15: it never catches up after a bad stretch, and bikes queue in front of it. With 4, it can't keep up at all.
- **Above the balance,** the oven has room to spare and the only cost is waiting to fill: 2 minutes per extra bike.

The best batch is the smallest one that keeps the oven comfortably below full: here 7, with the oven about 70% busy. It isn't the one that makes the most of the oven's room (16), and it isn't the smallest that the oven can manage (5).

**A rule of thumb:** the smallest batch the oven can manage is the bikes arriving during one cycle (15 an hour × 20 minutes = 5). Add a margin of a couple of bikes, so the oven isn't working flat out, and you're near the best. A longer cycle moves the best batch up: with 30 minutes, it's about 10 (see [Experiments](experiments.md)).

## Waiting for a full batch, or not

An oven that waits for a full batch never cures half-empty, but when bikes come slowly, the first bikes of a batch wait a long time. The other rule is a timetable: the oven starts every so often with whatever is there. A timetable caps the wait (no bike waits more than one interval, as long as they all fit), at the cost of partly empty loads. Which is better depends on how steady the flow is, and [Experiments](experiments.md) compares them on this line. [In SimuLancer](in-simulancer.md) explains how the model does each, and what it can't do: wait for a full batch but give up after a while.
