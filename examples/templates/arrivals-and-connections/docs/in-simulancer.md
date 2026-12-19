# In SimuLancer

How the ideas in [The concept](the-concept.md) are written in the model, property by property. On the Modeling page, click an object or a connection to see the same fields in its panel.

## Sources

A source creates parts. Every source needs `creates` (here one part type per lane: `parcel`, `pallet` or `visitor`) and one way of saying when parts come:

| How parts arrive | Property | In this template |
|---|---|---|
| A time between arrivals | `interarrival: "exponential(1 min)"` | [steady](model:sources.steady) and [trucks](model:sources.trucks) |
| Rates by time of day | `arrivals_per_hour: { "07:00-10:00": 40, ... }` | [by_hour](model:sources.by_hour) |
| Times from a data file | `arrival_times: { file, column, unit }` | [door_log](model:sources.door_log) |

On the Modeling page these are the choices under *How parts arrive*.

### `interarrival`

The time from one arrival to the next, any time or distribution. `"exponential(1 min)"` gives random (Poisson) arrivals at 60 an hour; `"1 min"` gives one exactly every minute; `"uniform(50 s, 70 s)"` something in between. The first part arrives at time 0. The clock for the next arrival starts when a part gets on its connection, so a source that has to wait (see `when_blocked`) also delays the arrivals after it.

### `arrivals_per_hour`

Periods of the day, each with a rate per hour: `"16:00-19:00": 50`. Within a period arrivals are random at that rate; outside every period there are none. The pattern repeats every day, and a period can run past midnight (`"22:00-02:00"`). `validate` prints the daily total: 360 a day for [by_hour](model:sources.by_hour). It replaces `interarrival`.

### `arrival_times`

Replays arrival times from a column of a data file, relative to the model's folder: `{ file: data/arrivals.csv, column: minute, unit: min }` reads the `minute` column of the template's file, in minutes. The times count from the start of the run, which is Monday 00:00, and can be in any order; equal times are parts that arrive together (the coach party on Wednesday at 10:30 is twelve rows of `3510.0`). No parts arrive after the last time, so the run should not be longer than the file. Every replication gets the same arrivals. A source that replays times has no `schedule` or `arrivals_per_hour`. On the Modeling page the file goes under *Definitions › Data files*.

### `group`

Parts per arrival: a number (`12`), a range with each value equally likely (`{ min: 8, max: 16 }`, as on [trucks](model:sources.trucks)), or a discrete distribution (`"discrete(10: 20%, 20: 80%)"`), even from a file (`"discrete(file: data/loads.csv)"`). The whole group arrives at one instant and gets on one part after another. Once one has to wait, the rest wait behind it, and the next arrival's clock starts when the last of the group has got on.

### `when_blocked`

What happens when the connection has no room for a new part:

- **`wait`** (the default): the source holds the part until there is room, and creates nothing else meanwhile. The report's *blocked* is the share of time it spent holding a part. Here, a truck waits at the dock while its pallets get on.
- **`drop`**: the part is thrown away and counted as *lost*. Use it for customers who see a full waiting room and leave.

The two answer different questions: `wait` asks how long arrivals are held back, `drop` how many are turned away. With `wait`, the time held back is lost for good: the arrivals that would have come meanwhile come later, so a source that waits a lot delivers fewer parts than its rate.

### Other source properties

`schedule` limits arrivals to the shifts of a schedule (with `arrivals_per_hour`, both apply). `output` is needed when a source has more than one connection out. `sets` and `signals` set attributes and send signals as each part is created; `cost` puts a price on each part; and a source can keep a queue stocked instead of creating parts on a clock (`restocks`). None of them is used here: each is a template of its own.

## Connections

A connection goes from a source or a server to a server or a sink, and decides how parts get from one to the other. There are three kinds: conveyors, queues and transports. On the Modeling page, drag from the dot on an object's edge to the next one and choose the kind.

### Conveyors

| Property | [infeed](model:conveyors.infeed) | [walkway](model:conveyors.walkway) | [unloading](model:conveyors.unloading) | What it does |
|---|---|---|---|---|
| `from`, `to` | steady → scanner | by_hour → by_hour_out | trucks → trucks_out | Where parts get on and off. |
| `length` | 12 m | 24 m | 6 m | With `speed`, the travel time; with `spacing`, the room. |
| `speed` | 0.2 m/s | 0.2 m/s | 0.1 m/s | Travel time = length / speed: 60 s, 2 min, 60 s. |
| `spacing` | 0.5 m | 0.4 m | 1.2 m | The room each part takes. Holds length / spacing, rounded down: 24, 60, 5. |
| `type` | `accumulating` | `non_accumulating` | `accumulating` (the default) | What the parts behind do when the one at the end can't leave. |

What each property does to the flow:

- **Travel time** is the same for every part when nothing stops it. It adds to the time in system, and by Little's law it fills the conveyor: at 60 an hour, a 60 s ride keeps 1 parcel on the infeed on average.
- **Room** is how many parts fit at once. When the conveyor is full, the object feeding it is blocked.
- **Room at the entrance:** a part can get on only when the last one is at least a spacing from the entrance. That caps the conveyor at speed / spacing parts per unit of time: 0.4 parcels a second for the infeed (one every 2.5 s), one pallet every 12 s for the unloading conveyor. This is what makes a truck wait: 12 pallets take 11 × 12 = 132 s to get on. It even holds back the steady source now and then (0.1% of the time), when two parcels come less than 2.5 s apart.
- **Accumulating:** the part at the end waits for the next object; those behind keep moving until they are a spacing behind it. When it leaves, they all move on together. A blocked accumulating conveyor packs its parts tight, so it can hold its full 24.
- **Non-accumulating:** while the part at the end waits, the whole conveyor stands still with every gap as it was. Parts can still get on at the entrance if the last one is a spacing away from it. When the end part leaves, everything moves again, gaps included. A stopped non-accumulating conveyor holds only what was on it, spread out, and its entrance is blocked as soon as a part sits near it.

The walkway is non-accumulating, but its end is a sink, which never makes a part wait. Set it to accumulating and every result stays exactly the same.

**Results:** *mean parts* and *max parts* (time-weighted mean and the most at once), *full* (the share of time it held all it can) and *throughput*.

### Queues

A queue has no length and no travel time: a part is at its end as soon as it gets on, and leaves as soon as the next object takes it.

| Property | Here | What it does |
|---|---|---|
| `from`, `to` | [to_exit](model:queues.to_exit): scanner → steady_out; [lobby](model:queues.lobby): door_log → door_log_out | Where parts come from and go. |
| `capacity` | none: no limit | How many can wait. When it's full, the object feeding it is blocked (or a source drops the part). |
| `order`, `patience`, `target_wait`, `starts_with`, `hold`, `preempts`, `cost` | not used | Who goes next, giving up, a service level, parts at the start, holding parts until a signal, taking a server from a part in service, the cost of waiting. The queues template covers them. |

Both queues here end at a sink, so a part never waits in them: they are instant connections, with waiting times of 0 s and never more than one part at a time. A queue's `capacity` would change nothing either: even when the coach party of 12 comes in at once, the sink takes each one as it gets on. Capacity limits a queue only when what comes after it can make parts wait, like a waiting room in front of a counter.

**Results:** *mean parts*, *max parts*, *waiting time* (mean, 90th percentile, longest) and *throughput*, plus *full* with a capacity.

### Transports

The third kind: vehicles (forklifts, tuggers, trucks) carry parts along it, a load at a time. It needs a fleet of vehicles, and is the subject of the vehicles template, so this template leaves it out.

### Choosing

- **No travel time, and the time between objects doesn't matter:** a queue. It is also the natural way to model people waiting in line, and stock.
- **The travel time matters, and so does the room along the way:** a conveyor, with its real length, speed and spacing.
- **A travel time with no limit on room** (people walking, a long pipe): a conveyor with only a `travel_time` (`walkway: { from: by_hour, to: by_hour_out, travel_time: "2 min" }`), *Only a travel time instead* on the Modeling page. The walkway is a belt instead, so it can show the two kinds of belt: with 60 places and never more than 9 parcels on it, it gives the same results.

## How each connection is drawn

The look of a connection is only a picture: it doesn't change the model or its results. It is set in the layout file, under `connections`, and on the Modeling page in the connection's *Drawn as*:

| Connection | Drawn as | |
|---|---|---|
| [infeed](model:conveyors.infeed) | `roller` | A roller conveyor, the usual accumulating kind. |
| [walkway](model:conveyors.walkway) | `belt` (the default) | A belt: in real life, belts carry everything together, so they don't accumulate. |
| [unloading](model:conveyors.unloading) | `roller` | Pallet rollers. |
| [to_exit](model:queues.to_exit) | `lane` (the default) | A lane painted on the floor. |
| [lobby](model:queues.lobby) | `floor_area` | An area marked on the floor, for people or pallets waiting. |

A queue can also be a `roller` table, and a transport a `route`, an `aisle` or a `road`. The part types have looks too, in the layout's `entities`: parcels are `box`es, pallets `pallet`s and visitors `person`s.

## The scanner

[scanner](model:servers.scanner) is a server with `process_time: "50 s"` and the default capacity of 1. It is the only object here that works on parts, and it is here for one reason: to give the infeed an end that is sometimes busy. Its *busy* share is the rate times the process time, 60 an hour × 50 s = 83%.

## The experiment

20 replications of 5 days each (`run_length: "5 d"`, Monday 00:00 to Saturday 00:00, the days the door log covers), with no warm-up: every lane starts empty, and the infeed, the only one that queues, settles within minutes. `outputs: { event_log: jsonl }` records the first replication for the animation. Try the changes in [Experiments](experiments.md).
