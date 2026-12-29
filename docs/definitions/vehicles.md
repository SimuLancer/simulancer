# Vehicles and transports

Forklifts, carts, AGVs, tugger trains or trucks that carry parts from one object to another. **Vehicles** are the fleet; a **transport** is the connection they carry parts along.

Use them when parts are carried, not conveyed, and the carriers can be the bottleneck: a forklift fleet that spends half its time driving empty, or AGVs queuing at a busy station. When the move takes a fixed time and nothing carries the parts, a [conveyor](../objects/conveyors.md) is simpler. When the move takes no time, use a [queue](../objects/queues.md).

## Declaring them

=== "Modeling page"

    1. **The fleet:** in the bar on the left, open *Definitions › Vehicles* and click **+ Vehicles**. Give it *How many*, *Speed*, *Load time* and *Unload time*, and where the vehicles *Start at*.
    2. **The transport:** drag from the handle of the object parts leave to the object they go to, and choose **Transport** in the menu. In its properties, choose the fleet that carries them (*Carried by*; with several fleets in the model, tick those that share the work), and give the *Distance* and, if there's a limit, the *Capacity*.
    3. **The rest is in sections** of the fleet, closed until used: *Load* (parts per trip, and how long to wait for more), *Availability* (a schedule and failures) and *Cost*. *Drawn as* picks the animation's vehicle.

    [![The Vehicles definition of the warehouse template: three forklifts at 2 m/s, 20 s to load and unload, starting at unload](../images/definitions/vehicles.webp)](../images/definitions/vehicles.webp)

    A transport can't be added before the model has vehicles: the menu says so.

=== "YAML"

    ```yaml
    vehicles:
      forklifts: { count: 3, speed: "2 m/s", load_time: "20 s", unload_time: "20 s", home: unload }
    transports:
      to_racks: { from: unload, to: putaway, by: forklifts, distance: "60 m" }
    ```

    `vehicles` and `transports` are maps of name to fleet and name to transport, at the top of the model file, beside `servers` and `queues`.

=== "Python"

    The [Python package](https://simulancer.github.io/simulancer-python/) changes a fleet the model has, with the paths a [scenario](../scenarios.md) uses, and runs it:

    ```python
    from simulancer import Model

    warehouse = Model("warehouse.yaml")
    for n in (1, 2, 3):
        results = warehouse.with_changes({"vehicles.forklifts.count": n}).run()
        wait = results.mean("to_racks", "waiting for pickup") / 60
        print(n, round(wait, 1), "min")
    ```

    ```text
    1 68.7 min
    2 6.6 min
    3 0.5 min
    ```

    Several parts a trip, as a tugger train:

    ```python
    tugger = warehouse.with_changes({
        "vehicles.forklifts.carries": 4,
        "vehicles.forklifts.waits": "5 min",
    })
    ```

    Adding a fleet, from the package's 0.2.0: here the buffer between two machines becomes a forklift's trip.

    ```python
    line = Model("line.yaml")
    line.remove("queues.buffer")
    line.add("vehicles.forklifts", {"count": 1, "speed": "2 m/s", "home": "cutter"})
    line.add("transports.to_press", {
        "from": "cutter", "to": "press",
        "by": "forklifts", "distance": "30 m",
    })
    ```

## Properties

### Vehicles

| Property | Value | Default | |
|---|---|---|---|
| `count` | a whole number ≥ 1 | required | How many vehicles the fleet has. A model has at most 10,000 vehicles and [units that walk](resources.md) in all. |
| `speed` | a speed (`"2 m/s"`) | required | Driving speed with parts on board, and empty too unless `empty_speed` says otherwise. |
| `empty_speed` | a speed | `speed` | Driving speed empty: to a pickup, or to park. |
| `home` | a source, server or sink | required | Where the vehicles are when the run starts. |
| `park_at` | a list of sources, servers or sinks | none | Where an idle vehicle goes to wait: the nearest of these. Without it, a vehicle waits where it unloaded. |
| `load_time`, `unload_time` | a time or a [distribution](distributions.md) | `0 s` | Each part's loading at the start and unloading at the end. |
| `carries` | 1 to 1000 | 1 | Parts one vehicle takes a trip. |
| `max_wait` | a time ≥ 0 | `0 s` | The longest a vehicle that isn't full waits for more parts. With `carries: 1` a vehicle is full at once, so it doesn't apply (allowed, for a decision on `carries` that goes down to 1). |
| `schedule` | a [schedule](schedules.md) | always on | When the fleet works. |
| `breaks` | `at` (times of day) and `duration` | none | Breaks the vehicles take in turn: `breaks: { at: ["12:00"], duration: "30 min" }`. See below. |
| `failures` | a list | none | Breakdowns and charging, as on [servers](../objects/servers.md#failures): `name`, `uptime`, `downtime`, and `counts: busy_time` (the default) or `clock_time`. Never `parts`. |
| `cost` | `per_hour`, `busy_per_hour` | none | Each vehicle's rate per hour on shift, and on top per hour busy. See [Costs](../models.md#costs). |
| `energy` | `working`, `idle`, `failed`, `off` | none | Each vehicle's power in each state, in kW. See [Energy](../models.md#energy). |

### Transports

| Property | Value | Default | |
|---|---|---|---|
| `from` | a source or server | required | Where parts leave from. |
| `to` | a server or sink | required | Where they're taken. |
| `by` | a fleet, or a list of fleets | required | The vehicles that carry them: `by: forklifts`, or `by: [day_crew, night_crew]` for fleets that share the work. See below. |
| `distance` | a length (`"60 m"`) | required | How far a loaded trip drives. |
| `capacity` | a whole number | unlimited | Parts waiting, carried and delivered at once. When it's full, the object feeding the transport is blocked. |
| `target_wait` | a time, zero or more | none | The wait for pickup that counts as on time, for a service level; `"0 s"` counts parts a vehicle was already there for. |

A transport's name shares one namespace with sources, servers, conveyors, queues, vehicles and sinks. In the layout file, a fleet's look goes under `vehicles` (`forklifts: { model: tugger }`); see [Layout files](../models.md#layout-files).

## How they work

- **A trip:** a part ready to leave on a transport waits where it is. The nearest idle vehicle drives there empty, loads it, drives the `distance`, unloads it, and stays there until it's needed again, or goes to park. Parts waiting longest are fetched first.
- **Empty trips** take as long as a transport between the two places, either way, at `empty_speed`. Without one, they count the distance of the transport the vehicle is fetching for.
- **Parking** (`park_at: [dock]`): a vehicle with nothing to fetch after unloading (or after a repair) drives empty to the nearest of its places, unless it's at one, and waits there. The distance is a transport's between the two places, or else the trip it just made. It finishes the drive before it takes a job, so parking far away makes the next pickup later: parking is for vehicles that have to be back at a base (charging, a dock), and its drive counts as *empty travel*.
- **Several parts a trip** (`carries: 6`): a vehicle sent for the oldest waiting part also claims the others waiting at that transport, up to `carries`, and takes any that came while it drove there. It loads them one by one (`load_time` each) and unloads them one by one at the other end.
- **Waiting to fill up** (`max_wait: "10 min"`): a vehicle that isn't full after loading what was there waits at most that long, counted from then. Parts that come meanwhile get on as they come, and it leaves as soon as it's full.
- **Shifts:** off shift, no vehicle is sent for a part.
    - A vehicle on a trip finishes it, then waits where it is for the next shift.
    - One waiting to fill up leaves with what it has.
    - With `finish_work` on the schedule, the fleet also carries the parts that were already waiting when the shift ended, then stops.
- **Breaks taken in turn** (`breaks: { at: ["10:00", "15:00"], duration: "15 min" }`): from each time, the first vehicle goes on break, then the next when it's back, until every vehicle has had one, as a [resource's breaks](resources.md) do. With 3 forklifts, one is away from 10:00 to 10:45 and two keep driving, whatever the fleet's size, so `count` can still be a [decision](../scenarios.md). No more vehicles than those on duty are sent out; a vehicle on a trip when its turn comes finishes the trip first. A break counts in *off shift*, and isn't charged at `per_hour`. On the Modeling page, the fleet's *Breaks* section.
- **Several fleets on one transport** (`by: [forklifts, reach_trucks]`): each part goes with the vehicle that gets to it first, whichever fleet it's from; on a tie, the fleet listed first. A vehicle already waiting there to fill up takes it before any other is sent. Each fleet keeps its own speed, load, schedule, breaks and costs, so one can drive days and the other nights, or two can take lunch at different times on the same road. A fleet may also carry other transports of its own.
- **Failures:** each vehicle has its own clocks. `busy_time` counts driving, loading, waiting to fill up and unloading. A vehicle never fails with a load: when its time comes during a trip, it delivers first, then goes down. Off shift, its clocks pause. `on_failure` doesn't apply.

## Results

| Object | Result | |
|---|---|---|
| Transport | *waiting for pickup*, its *90th percentile*, *longest wait for pickup* | From when a part is ready to when a vehicle loads it: the cost of too few vehicles. |
| Transport | *picked up within target wait* | With `target_wait`: the share of parts loaded within it. |
| Transport | *mean parts*, *throughput* | Parts waiting, carried or being delivered; parts carried per hour. |
| Fleet | *busy* | Share of the time on shift driving, loading, waiting to fill up or unloading. |
| Fleet | *empty travel* | Share of the time on shift driving empty (to a pickup or to park), part of *busy*. |
| Fleet | *trips* | Trips made. |
| Fleet | *parts per trip* | With `carries` above 1. |
| Fleet | *failed*, *failures* | With `failures`: share of the time on shift down, and how many. |
| Fleet | *off shift* | With a `schedule` or `breaks`: the share of the vehicles' time off duty. |
| Fleet | *cost*, *mean power (kW)* | With `cost` or `energy`. |

The event log has `vehicle_trip`, `loaded`, `vehicle_failed` and `vehicle_repaired`; see [Results](../results.md).

**Reading them:**

- A fleet busy 85%, a third of it empty travel, is a candidate for better dispatching or a closer home, not only more vehicles.
- A train that leaves half full is waiting too little; parts that spend long on board are waiting for it to fill. Try `max_wait` and `carries` as decisions.
- Try the fleet size as a [decision](../scenarios.md), as the warehouse template does.

## Examples

### A forklift shuttle

Pallets come off a dock, are unloaded at two doors, and two forklifts take them 80 m to storage:

```yaml
format: simulancer/1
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

### A tugger train

A tugger that takes up to six parts to the line, waits at most ten minutes to fill up, works the day shift and charges its battery every six hours of work:

```yaml
vehicles:
  tugger:
    count: 1
    speed: "1.5 m/s"
    load_time: "15 s"
    unload_time: "15 s"
    home: supermarket
    carries: 6                 # up to six parts a trip
    max_wait: "10 min"         # waits at most 10 min to fill up
    schedule: day_shift
    failures:
      - { name: battery, uptime: "6 h", downtime: "45 min" }
```

A tugger that runs a fixed loop every 20 minutes is close to `carries` with a long `max_wait`.

### The warehouse template

*Distribution warehouse* has three forklifts putting pallets away from the dock, with the fleet size as a decision. Create a project from it to see them on the diagram and in the animation.

## Notes and limits

- **Distance, not a map.** Each transport has its distance. That's enough for a fleet's utilization and waiting times, not for traffic between vehicles, paths around obstacles or charging stations.
- **One stop each way:** a trip loads at one transport and unloads at its end. Routes with several stops, and vehicles that pick up at one transport and drop off along another, are left out.
- **Drawing:** transports aren't in layout files. They're drawn straight between where vehicles stop at their objects, and the animation shows the vehicles moving.
- **People who walk** between machines are [resources that walk](resources.md#units-that-walk), not vehicles: they work at the server rather than carry the part.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Transporter, with the Request and Transport modules |
| [Simio](../why/simio.md) | Vehicle; parts ride on a transporter |
| [FlexSim](../why/flexsim.md) | Transporter, AGV, sent by a Dispatcher |
| [AnyLogic](../why/anylogic.md) | Transporter fleet |
| [Plant Simulation](../why/plant-simulation.md) | Transporter on a Track, AGV |
