# Vehicles

When parts are carried, not conveyed, the carriers can be the bottleneck: a forklift fleet that's busy driving empty, or AGVs queuing at a busy station. **Vehicles** carry parts along **transports**.

```yaml
format: simulancer/0.1
name: forklift-shuttle
entities:
  pallet: {}
sources:
  dock: { creates: pallet, interarrival: "exponential(3 min)" }
servers:
  unload: { capacity: 2, process_time: "uniform(1 min, 2 min)" }
  store: { process_time: "30 s" }
vehicles:
  forklifts: { count: 2, speed: "2 m/s", load_time: "20 s", unload_time: "20 s", home: unload }
queues:
  arriving: { from: dock, to: unload }
  stored: { from: store, to: racks }
transports:
  to_store: { from: unload, to: store, by: forklifts, distance: "80 m" }
sinks:
  racks: {}
experiment:
  replications: 20
  warmup: "1 d"
  run_length: "14 d"
  seed: 1
```

## Choices

- **A transport is a connection**, like a conveyor or a queue, but a vehicle carries each part. A part ready to leave waits where it is; the nearest idle vehicle drives there empty, loads it, drives the `distance`, unloads it, and stays until it's needed again.
- **Distance, not a map.** Each transport has its distance. Empty trips take as long as a transport between the two places; without one, as long as the transport being fetched for. That's enough for a fleet's utilization and waiting times, not for traffic between vehicles.
- **Parts per trip.** A forklift carries one part a trip. A tugger train, a cart with several slots or a truck carries several: `carries: 6`. It loads what's waiting at the transport's start (one by one, `load_time` each), then leaves, or waits for more if it may: `waits: "10 min"` is the longest it waits for the train to fill. A tugger that runs a fixed loop every 20 minutes is close to `carries` with a long `waits`.
- **`home`** is where vehicles start. They don't go back to it between trips.
- **Shifts:** `schedule: day_shift` stops the fleet off shift. A vehicle on a trip when the shift ends finishes it, then waits where it is for the next shift; one waiting to fill up leaves with what it has. With `finish_work` on the schedule, it also carries the parts that were already waiting when the shift ended.
- **Failures:** `failures`, as on servers, counted in `busy_time` (on a trip: driving, loading, waiting to fill up or unloading) or `clock_time`: a breakdown, a battery to charge. A vehicle never fails with a load: when its time comes during a trip, it delivers first, then goes down.

```yaml
vehicles:
  tugger: { count: 1, speed: "1.5 m/s", load_time: "15 s", unload_time: "15 s", home: supermarket,
            carries: 6, waits: "10 min", schedule: day_shift,
            failures: [{ name: battery, uptime: "6 h", downtime: "45 min" }] }
```

## In the results

- The transport reports *waiting for pickup*: from the moment a part is ready to the moment a vehicle gets there. It's the cost of too few vehicles.
- The fleet reports *busy* (driving, loading, waiting to fill up or unloading), *empty travel* (the part of it spent driving empty) and *trips*, plus *parts per trip* when it carries several, *failed* and *failures* when it fails, and *off shift* when it has a schedule. Busy and failed are shares of the time on shift. A fleet busy 85% with a third of it empty travel is a candidate for better dispatching or a closer home, not only more vehicles.
- A train that leaves half full is waiting too little; parts that spend long on board are waiting for it to fill. Try `waits` and `carries` as decisions.
- Try the fleet size as a [decision](../scenarios.md).
