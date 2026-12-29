# In SimuLancer

Two things make vehicles in a model: a **fleet** (`vehicles`), the vehicles themselves, and **transports** (`transports`), the connections they carry parts along. Here the fleet is [the tuggers](model:vehicles.tuggers) and the transports are [road A](model:transports.road_a) and [road B](model:transports.road_b). On the Modeling page the fleet is under *Definitions › Vehicles*; a road is a connection of kind *Transport*.

## The fleet

```yaml
vehicles:
  tuggers:
    count: 2
    speed: "1.5 m/s"
    load_time: "20 s"
    unload_time: "20 s"
    home: store
    carries: 4
    max_wait: "2 min"
    schedule: drivers
    failures:
      - { name: charging, uptime: "4 h", downtime: "30 min", counts: busy_time }
      - { name: breakdown, uptime: "exponential(40 h)", downtime: "uniform(20 min, 1 h)", counts: clock_time }
```

- **How many (`count`):** two tugger trains. It's the [Tuggers](model:decisions.tuggers) decision.
- **Speed (`speed`):** 1.5 m/s, the same loaded and empty. It's the [Tugger speed](model:decisions.speed) decision. A model has one speed per fleet: a vehicle that drives slower with a load can't be told apart, so use the average of the two, weighted by how far each is driven (here about half and half).
- **Loading and unloading (`load_time`, `unload_time`):** 20 seconds for each bin, at the store and at the line. A time or a distribution. A trip of four bins spends 80 s loading and 80 s unloading.
- **Several parts a trip (`carries`):** up to 4 bins. A tugger sent for the oldest bin waiting at a road also takes the others waiting there, up to 4, and those that come while it drives over. It's the [Bins per trip](model:decisions.bins_per_trip) decision. It starts at 2, because the model refuses `waits` on a vehicle that carries one part: it would never wait for anything.
- **Waiting to fill up (`max_wait`):** a tugger that isn't full after loading what was there waits at most 2 minutes for more, counted from then, and leaves as soon as it's full. The bins on board wait with it.
- **Where they start (`home`):** both tuggers are at [the store](model:sources.store) when the run starts. After that, a tugger stays where it unloaded until it's called again: idle tuggers wait at the lines, and the next trip starts with an empty drive back to the store. There is no parking place to return to between trips.
- **Shifts (`schedule`):** [the drivers' schedule](model:schedules.drivers) runs 06:00 to 22:00 on weekdays with a 30-minute break in each shift (10:00 and 18:00), while [production](model:schedules.production) calls bins straight through. Off shift no tugger is sent for a bin; one on a trip finishes it. With `finish_work: true` on the schedule, the drivers also carry the bins that were already waiting when the shift ended, so no bin is left at the store overnight.
- **Failures (`failures`):** each tugger has its own clocks. *charging* stops it for 30 minutes after every 4 hours of work (`busy_time` counts driving, loading, waiting to fill up and unloading). *breakdown* comes about every 40 hours on shift (`clock_time`) and takes 20 to 60 minutes to fix. A tugger never fails with a load: when its time comes during a trip, it delivers first. Clocks pause off shift.

## The roads

```yaml
transports:
  road_a: { from: store, to: line_a, by: tuggers, distance: "120 m", capacity: 30 }
  road_b: { from: store, to: line_b, by: tuggers, distance: "200 m", capacity: 30 }
```

- **Where from and to (`from`, `to`), and by whom (`by`):** from the store to [line A](model:sinks.line_a) or [line B](model:sinks.line_b), by the tuggers. A transport starts at a source or a server and ends at a server or a sink.
- **How far (`distance`):** 120 m and 200 m. A loaded trip drives the distance. An empty trip between two places takes as long as a transport between them, either way, so a tugger at line B drives 200 m back to the store whichever road it's called for.
- **How many at once (`capacity`):** 30 bins on each road, waiting, on board or being unloaded. When a road is full, the store stops calling bins (it's *blocked*), as if the staging lane at the store had no more room. With two tuggers it never happens; with one it does.

The store sends each bin to its road by type: `output: { rule: by_type, routes: { bin_a: road_a, bin_b: road_b } }`, and the model calls its parts bins (`parts: { one: bin, many: bins }`), so the pages and the report say "bins".

## The drawing

The layout draws the roads as roads (`connections: { road_a: { model: road } }`) and the fleet as tugger trains (`vehicles: { tuggers: { model: tugger } }`). Transports are drawn straight between their objects. The map is at about 1:5 (road A is drawn 24 m long, road B 40 m) so that the labels stay readable; the drawing never changes a result, and the distances in the model are what count.

![The animation: tuggers on the two roads](images/animation.webp)

## What the results report

| Object | Result | Here |
|---|---|---|
| Road | *waiting for pickup* | From when a bin is called to when a tugger gets to it: the cost of too few tuggers, or of tuggers too far away. 5.7 min on road A, 5.5 on road B. |
| Road | *mean parts*, *throughput* | Bins waiting, on board or being unloaded (1.75 on road A), and bins carried per working hour (24.1). |
| Fleet | *busy* | Share of the time on shift driving, loading, waiting to fill up or unloading: 82.2%. |
| Fleet | *empty travel* | Share of the time on shift driving empty, part of *busy*: 21.8%. |
| Fleet | *trips*, *parts per trip* | 3,489 trips in three weeks, 2.77 bins a trip. |
| Fleet | *failed*, *failures* | Share of the time on shift charging or broken down (11.7%), and how many times (103). |
| Fleet | *off shift* | Share of the whole week the drivers aren't working: 54.5%. |
| Line | *time in system* | From the call at the store to delivery at the line: 9.2 min at line A, 10.0 at line B. It adds the wait on board (loading, waiting to fill up, the drive, unloading) to the wait for a tugger. |
| Store | *blocked* | Share of the time the store couldn't call a bin because a road was full: 0% here. |

All of them are the means of 30 replications of 21 days after a one-day warm-up; the ± in the report is the 95% confidence interval. On the Simulation page the same results are listed in `project.yaml`, with the three decisions. [Experiments](experiments.md) changes them one at a time.
