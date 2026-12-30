# Performance

How long a run takes, and how much memory it needs, as models grow. The numbers come from `bench/bench.py`, which anyone can rerun:

```sh
cargo build --release
python3 bench/bench.py            # the full table, a few minutes
python3 bench/bench.py --quick    # the two smallest cases
```

## The models

Each benchmark model is *K* parallel lines of *L* stations. One source feeds the lines in turn, every station fails now and then (a jam every 2 hours of work, 2 to 8 minutes to clear), and queues of 10 parts link the stations. Each station is busy about 85% of the time before failures, so parts wait, block and starve as in a real line. Every run is **one replication on one thread**, after a one-day warm-up, so the times are per replication: a 20-replication experiment on 8 cores takes about 20 / 8 times as long.

## Results

Measured on one core of a 6-core desktop processor from 2020, on Linux, on 2026-12-30.

| case | objects | load (s) | one replication (s) | parts/h | events/s | peak memory (MB) | event log (MB) |
|---|---|---|---|---|---|---|---|
| objects-100 | 103 | 0.01 | 0.50 | 593 |  | 17 |  |
| objects-1000 | 1,003 | 0.04 | 8.45 | 1,466 | 2,797,488 | 61 |  |
| objects-10000 | 10,003 | 0.93 | 194.36 | 5,656 |  | 485 |  |
| wip-high | 1,003 | 0.04 | 8.94 | 1,444 |  | 70 |  |
| length-1d | 1,003 | 0.04 | 2.16 | 1,457 |  | 61 |  |
| length-28d | 1,003 | 0.04 | 30.78 | 1,463 |  | 61 |  |
| event-log | 1,003 | 0.04 | 16.84 | 1,466 | 1,403,937 (with the log) | 62 | 1849 |

- **Objects:** stations, queues, the source and the sink.
- **Load:** reading and checking the model (`simulancer validate`).
- **Events per second:** trace events (a part arriving, starting, leaving...) in the model of 1,000 objects, counted from its event log, over the time of the same run without the log.

## What it says

- **Loading is never the problem:** 0.9 s for 10,000 objects.
- **Time grows with the work:** parts moved through stations. A model of 1,000 objects runs 8 simulated days in 8.5 s per replication, about 2.8 million events per second. Run length is linear: 2.2 s for 2 simulated days, 8.5 s for 8, 31 s for 29.
- **Very large models cost more per event.** 10,000 objects do about 10 times the work of 1,000 in 23 times the time, and need 485 MB. Their state no longer fits in the processor's caches, and the event list is ten times longer. A replication takes a little over three minutes on one core, and replications run in parallel.
- **More parts in the system cost little:** with unlimited queues at 97% load, 8.9 s instead of 8.5 s, and 70 MB instead of 61.
- **The event log is the expensive option:** it makes the run twice as slow and wrote 1.8 GB for 8 days of 1,000 objects. It's only written for the replication the animation replays, and only when the model asks for it (`outputs.event_log: jsonl`); leave it off for large experiments.

## Fixed along the way

The first run of this benchmark found that a replication's time grew with the *square* of the model's size: 1,000 objects took 149 s where 100 took 2. After every event, the engine brought every server's and conveyor's time averages up to date, which made each event cost as much as the model was big. Now an event updates only the objects it changed. In debug builds, every test checks that no other object changed, and results are bit-identical to before. The same 1,000 objects then took 5.6 s.

Statistics added later (what each server waits for, what a full source holds back) looked at every server and source after every event again, and by version 0.11 the 1,000 objects took 16 s. Sources, waits for resources, resources and vehicles now follow the same rule, checked the same way in every test: 8.5 s. It isn't back at 5.6 s: the engine also does more per event and keeps more per object than it did then. Models with many resources or vehicles gain the most: 500 cells with two resources each went from 18.7 s to 1.2 s, and 200 cells with their own vehicles from 4.7 s to 0.5 s.

A long queue used to slow a run down too: the engine walked the whole line on every event, so a queue that kept growing made a run take time proportional to the square of its length (issue #307). One server at 15 parts an hour fed 20 an hour through an unlimited queue took 0.37 s for 1,000 simulated hours and 1.46 s for 2,000. Queues and transports have no length, so their parts never need placing: now 2,000 hours take 0.03 s and 8,000 take 0.10 s, and an overloaded M/M/1 (50 replications of 1,000 hours, the line reaching tens of thousands) takes 1.6 s on one thread instead of several minutes. Results are bit-identical. A queue ordered by something other than arrival (`order:`) still looks along the line for each part's place.

A server's slots used to exist from the start of a run, and the engine looked through all of them, so a capacity meant as "no limit" was slow: about 600 parts through a server with `capacity: 100000` took 2.6 s, and with 1,000,000 more than 20 s (issue #374). Now a slot exists once a part needs it, and both take under 0.01 s. Results are bit-identical.
