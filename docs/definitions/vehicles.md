# Vehicles and transports (`vehicles`, `transports`)

Forklifts, carts, AGVs or trucks that carry parts along transports.

```yaml
vehicles:
  forklifts: { count: 3, speed: "2 m/s", load_time: "20 s", unload_time: "20 s", home: unload }
transports:
  to_racks: { from: unload, to: putaway, by: forklifts, distance: "60 m" }
```

- **A transport** connects two objects like a conveyor or queue, but a vehicle carries each part. A part ready to leave on it waits where it is; the nearest idle vehicle drives there (empty), loads it, drives the `distance`, unloads it, and stays there until it's needed again. Parts waiting longest are fetched first.
- **Empty trips** are as long as a transport between the two places (either way); without one, as long as the transport the vehicle is fetching for.
- **Capacity** (optional) counts parts waiting, carried and delivered; when it's full, the object feeding the transport is blocked.
- **Several parts a trip:** `carries: 6` (1 by default) lets a vehicle take up to that many parts waiting at the transport's start. It claims them when it's sent, takes any that came while it drove there, and loads them one by one (`load_time` each); at the other end it unloads them one by one. Then it leaves, unless it isn't full and `waits` allows waiting for more: `waits: "10 min"` is the longest, counted from when it has loaded what was there. Parts that come meanwhile get on as they come; it leaves as soon as it's full. A trip loads at one transport and unloads at its end.
- **Shifts:** `schedule` stops the fleet off shift: no vehicle is sent for a part. A vehicle on a trip finishes it; one waiting to fill up leaves with what it has. Vehicles wait off shift where they are. With `finish_work` on the schedule, the fleet also carries the parts that were already waiting when the shift ended, then stops.
- **Failures:** `failures`, as on [servers](../models.md#servers), with `counts: busy_time` (the default: driving, loading, waiting or unloading) or `clock_time`, never `parts`. Each vehicle has its own clocks. When one's time comes during a trip, it finishes the trip (delivers what it carries) and then goes down; off shift, its clocks pause. `on_failure` doesn't apply.
- **Results:** the transport reports *waiting for pickup* (from ready to the vehicle's arrival), mean parts and throughput; the vehicles report *busy* (travelling, loading, waiting to fill up or unloading), *empty travel* and *trips*, with *parts per trip* when they carry several, *failed* and *failures* when they fail, and *off shift* with a schedule. Busy, empty travel and failed are shares of the time on shift.
- Transports aren't in layout files: they're drawn straight between where vehicles stop at their objects, and the animation shows the vehicles moving. What the vehicles look like (a forklift, an AGV, a pallet jack, a tugger train or a truck) is in the layout file, under `vehicles`.
