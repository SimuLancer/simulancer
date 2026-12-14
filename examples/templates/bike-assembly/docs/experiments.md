# Experiments

All the numbers here come from this template's runs: 40 replications of two weeks each, after a one-day warm-up, the template's default experiment. Each is a mean over the replications. The half-widths of the 95% confidence intervals are about ± 0.2 minutes for lead times and ± 0.1 bikes an hour for throughput, unless given; they're small because every run uses the same random numbers, so differences between rows are the decisions', not luck's.

The model as written, for reference: 15 bikes shipped an hour, a lead time of **42.7 minutes** (2.0 waiting in the frames' line, 6.6 at the assembly, 34.0 at the oven), and the oven busy 62% of the time.

## Batch size against lead time and oven use

Pick the batch sizes in [Oven loads, and how long the oven waits for them](model:decisions.oven_batch), with the cycle at 20 minutes:

| Batch | Bikes shipped / h | Time at the oven | Lead time | Oven busy |
|---|---|---|---|---|
| 4 | 12.0 | grows without end | grows without end | 100% |
| 5 | 14.9 | 164 ± 23 min | 172 ± 23 min | 99% |
| 6 | 15.0 | 33.9 min | 42.5 min | 83% |
| **7** | 15.0 | **32.5 min** | **41.1 min** | 71% |
| 8 | 15.0 | 34.0 min | 42.7 min | 62% |
| 9 | 15.0 | 36.0 min | 44.7 min | 55% |
| 10 | 15.0 | 38.0 min | 46.7 min | 50% |
| 12 | 15.0 | 42.0 min | 50.7 min | 42% |
| 16 | 15.0 | 50.0 min | 58.7 min | 31% |

**What to read in it:**

- **From 8 up,** the oven has room to spare and every extra bike in the batch adds 2 minutes to the lead time: half the 4 minutes between bikes, as [The concept](the-concept.md) works out.
- **At 6,** the oven is busy 83% of the time. A batch fills 4 minutes sooner than with 8, but now it often fills while the previous one is still curing, and waits for it: in the oven (which collects the next batch while it cures) and, about a minute, on [the line before the oven](model:queues.oven_line). That takes back almost all of the 4 minutes.
- **At 5 and below,** the oven can't keep up. At 5, its capacity equals the 15 bikes an hour that come in: the queue never settles, the lead time is four times longer and varies a lot from run to run (± 23 minutes). At 4, 3 bikes an hour more come in than leave, and the line in front of the oven grows all run long.
- **The best batch is 7,** but only 1.6 minutes better than 8. Near the balance, the curve is flat; far from it, on either side, it isn't.

Throughput doesn't tell the batch sizes apart, as long as the oven keeps up: the line ships what comes in. Lead time and *busy* do.

## The oven cycle moves the balance

Change [Oven cycle](model:decisions.oven_cycle). A longer cycle lowers the oven's capacity, so the batch has to grow to keep up:

| Cycle | Smallest batch that keeps up | Best batch | Lead time at the best | Lead time with 8 |
|---|---|---|---|---|
| 10 min | 3 | 4 | 24.7 min (oven 62% busy) | 32.6 min |
| 20 min | 6 | 7 | 41.1 min (71%) | 42.7 min |
| 30 min | 8 | 10 | 57.5 min (75%) | 74.5 ± 3.1 min |

"Keeps up" means the oven ships the 15 bikes an hour with its queue settled. With a 30-minute cycle, a batch of 8 still keeps up, but only just (94% busy, and the lead time varies ± 3 minutes between runs); 7 doesn't. With 10 minutes, the best batch is 4, half the template's 8.

**The pattern:** the best batch sits a couple of bikes above the bikes that arrive during one cycle (2.5, 5 and 7.5 here), with the oven 60% to 75% busy. A batch size is only right for one cycle and one flow of parts: when either changes, the batch should change with it.

## Waiting for a full batch, or a timetable

Pick *every 30 min* or *every 60 min* in [Oven loads, and how long the oven waits for them](model:decisions.oven_batch). On a timetable the oven starts every 30 or 60 minutes with whatever is waiting, up to 16 bikes, and the batch size doesn't apply ([In SimuLancer](in-simulancer.md) explains how):

| Rule | Bikes per load | Time at the oven | Lead time |
|---|---|---|---|
| Full batch of 8 (the template) | 8 | 34.0 min | 42.7 min |
| Full batch of 7 | 7 | 32.5 min | 41.1 min |
| Every 30 min | 7.5 on average | 35.0 min | 43.6 min |
| Every 60 min | 15 on average | 70.2 ± 3.0 min | 78.8 ± 3.1 min |

- **Every 30 minutes,** a bike waits 15 minutes on average, half the interval, wherever it falls. Here that's about what a full batch of 8 costs (14 minutes), so the two rules come out within a minute of each other.
- **Every 60 minutes,** the wait doubles to 30 minutes, and the loads come close to the oven's 16 places: in a busy hour more than 16 bikes come, and the extra ones wait another hour. That's where the 70 minutes come from.

**When each rule wins.** The two rules react differently to the flow. A full batch fills faster when bikes come faster; a timetable makes everyone wait half an interval, however fast they come. To see it, change the frames' arrivals in the model (the wheels with them, to keep the rack's margin):

| Frames arrive every | Bikes / h | Full batch of 8: time at the oven | Every 30 min: time at the oven |
|---|---|---|---|
| 6 min | 10 | 41.0 min | **35.0 min** |
| 4 min (the template) | 15 | **34.0 min** | 35.0 min |
| 3 min | 20 | **30.6 min** | 35.0 min |

With a slow flow, a full batch takes long to fill and the timetable wins: it never lets a bike wait more than one interval. With a fast flow, the full batch fills sooner than the next start. With 20 bikes an hour, a timetable every 60 minutes can't keep up at all: 16 places an hour for 20 bikes.

The rule many ovens really use, a full batch or a time limit, whichever comes first, would take the better of the two columns. SimuLancer can't say it yet ([In SimuLancer](in-simulancer.md), *What the format can't say*).

## Things to try

- **A longer cure on a timetable:** every 60 minutes, make the cycle 30 minutes. The time at the oven goes up by the 10 extra minutes of curing (80 minutes instead of 70); the wait stays the same, since the starts don't move.
- **The kit's side:** the batch decisions don't change *Frames waiting to be assembled* (2.0 minutes) at all: the oven never blocks the assembly here, since its line has no limit. Give [the line before the oven](model:queues.oven_line) a `capacity` in the model to see the oven's waiting spread back to the assembly.
- **The wheel rack:** change [Wheels the rack holds](model:decisions.wheel_rack) from 4 to 24 and watch *Frames waiting to be assembled* and the lead time. [The concept](the-concept.md) has the numbers: a frame takes 11.5 minutes from arrival to assembled bike with 4 wheels on the rack, 7.7 with 24. The oven doesn't care: its 34 minutes stay the same.
- **Where it shows up** in other systems: [Where it shows up](where-it-shows-up.md).
