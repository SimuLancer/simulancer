# How a model works

A model is one YAML file (format `simulancer/0.1`). The Modeling page writes the same files, so everything here can also be done there.

- `simulancer validate model.yaml` checks a model and prints what it understood.
- Errors point to the line and say what's wrong.
- **Format versions:** until SimuLancer 1.0, a release can change the format. A file in an older format is then refused with a message saying which release reads it; it isn't converted. The release notes announce every format change. The same goes for scenario, project and layout files.

```yaml
format: simulancer/0.1
name: packing-line
description: Optional text.
parts: { one: box, many: boxes }   # optional: what flows, in your words

entities:          # part types
  part: {}

sources:   { ... } # where parts come from
servers:   { ... } # machines and stations that work on parts
conveyors: { ... } # how parts move between them
queues:    { ... } # where parts wait in line between them, with no travel time
sinks:     { ... } # where parts leave
resources: { ... } # operators and tools servers share (optional)
schedules: { ... } # weekly working times (optional)

experiment: { ... }
outputs:    { ... }   # optional
```

## Names

- **Allowed characters:** names use letters, digits and `_`, and start with a letter or `_`. Part types, schedules and lines can also have a `-` (a part number like `A-100`); objects can't, since formulas read them by name (`lane_1.parts`) and `-` means minus there.
- **Uniqueness:** sources, servers, conveyors, queues, transports, vehicles, sinks and resources share one namespace. Part types, attributes, schedules and lines each have their own.

## What flows (`parts`)

```yaml
parts: { one: customer, many: customers }
```

The model language calls whatever flows through a model a *part*. `parts` tells the pages, the report and `validate` what to call them instead: "customers" in a bank, "orders" in a warehouse, "patients" in a clinic. Measure names in result files stay the same (`mean parts`, `throughput`), so results and scripts don't change.

## Units

- **Units in values:** times and lengths carry their unit: `"5 min"`, `"12 m"`, `"0.5 m/s"`.
  - Time units: `ms`, `s`, `min`, `h`, `d`.
  - Length units: `mm`, `cm`, `m`, `km`.
  - Speeds are a length unit per time unit.
- **Plain numbers** need default units: `units: { time: min, length: m }`. Without them, a plain number is an error.

## Distributions

Times can be random. Write a distribution with its parameters in time units:

| Distribution | Example | Parameters |
|---|---|---|
| Constant | `"45 s"` | the value |
| Exponential | `"exponential(1 min)"` | mean |
| Uniform | `"uniform(30 s, 50 s)"` | min, max |
| Triangular | `"triangular(1 min, 1.4 min, 2.1 min)"` | min, most likely, max |
| PERT | `"pert(1 min, 1.4 min, 2.1 min)"` | min, most likely, max; the mean is closer to the most likely than a triangular's |
| Beta | `"beta(alpha: 2, beta: 5, min: 1 min, max: 6 min)"` | two shapes (plain numbers), min, max |
| Normal | `"normal(mean: 50 s, sd: 5 s)"` | mean and standard deviation; never below zero (a negative draw is drawn again) |
| Lognormal | `"lognormal(mean: 10 min, sd: 4 min)"` | mean and standard deviation of the times themselves |
| Weibull | `"weibull(shape: 1.5, scale: 1 h)"` | shape (a plain number), scale |
| Gamma | `"gamma(shape: 2, scale: 30 s)"` | shape (a plain number), scale; the mean is shape × scale |
| Empirical | `"empirical(2 min, 3.5 min, 4 min, 7 min)"` | observed values, in any order |
| Discrete | `"discrete(2 min: 30%, 5 min: 70%)"` | values with their probabilities |

A fixed time can be added to a distribution, for times that never go below a minimum: `"5 min + gamma(shape: 2, scale: 1 min)"` is always over 5 minutes, and 7 on average. The time comes first, and the distribution's parameters describe only what's added to it. On the Modeling page it's the **Fixed time** of the distributions that start at zero.

On the Modeling page, a time field's list picks the distribution and asks for its parameters:

![The process time set to a normal of mean 50 s and standard deviation 5 s](images/normal-distribution.webp)

Parameters can be named (`mean: 10 min`) or given in order. A `normal` whose mean is less than three standard deviations from zero is cut there often enough to raise its mean: `validate` then says `cut at 0` and prints the actual mean, and a `lognormal` with the same mean and sd is usually the better choice. Names from other tools, such as Arena's `EXPO` or `NORM`, get a message with the name and the form used here. A time can also be drawn from observed values in a [data file](definitions/data-files.md#using-observed-data), or be a [distribution with a name](definitions/distributions.md) the model defines once.

## Definitions

What the model defines once and its objects use. On the Modeling page they're under **Definitions**, in the bar on the left, and the ? beside each one's title opens its page:

- [Part types](definitions/part-types.md) (`entities`): the kinds of parts sources create.
- [Part attributes](definitions/attributes.md) (`attributes`): values each part carries.
- [Variables](definitions/variables.md) (`variables`): numbers the whole model shares.
- [Resources](definitions/resources.md) (`resources`): operators, tools or fixtures servers share.
- [Vehicles and transports](definitions/vehicles.md) (`vehicles`, `transports`): what carries parts between objects.
- [Paced lines](definitions/paced-lines.md) (`lines`): stations that move on together every takt.
- [Schedules](definitions/schedules.md) (`schedules`): weekly working times, and capacity by time of day.
- [Measures](definitions/measures.md) (`measures`): results of your own.
- [Distributions](definitions/distributions.md) (`distributions`): time distributions with a name.
- [Data files and tables](definitions/data-files.md) (`tables`): observed values and tables read from CSV files.
- [Experiment](definitions/experiment.md) (`experiment`): replications, run length, warm-up and seed.

## Objects

What parts flow through, each with a page of its own. On the Modeling page they're under **Components**, in the bar on the left, and the connections are made by dragging from one object to the next.

### Sources

Where parts come in: on a clock, at rates by time of day, from the arrival times in a data file, or in groups. See [Sources](objects/sources.md).

### Restocking

A source can keep a queue stocked instead, ordering when the stock runs low. See [Restocking a queue](objects/sources.md#restocking-a-queue).

### Servers

Machines, stations and people that work on parts, with failures, schedules, resources, changeovers and splitting. See [Servers](objects/servers.md).

### Batches and assembly

Servers that work on several parts together, or turn a kit of parts into one new part. See [Batches and assembly](objects/batches.md).

### Routing and merging

How parts choose a way out of an object with several, and how a server chooses among the parts waiting. See [Routing and merging](objects/routing.md).

### Conveyors

Connections parts travel along, at a speed, with room for so many. See [Conveyors](objects/conveyors.md).

### Queues

Connections where parts wait in line, with no travel time, in an order; they can be limited, let parts give up, hold them until a signal, or preempt a server. See [Queues](objects/queues.md).

### Transports

Connections that [vehicles](definitions/vehicles.md) carry parts along.

### Sinks

Where parts leave, and where throughput and time in system are reported. See [Sinks](objects/sinks.md).

## Costs

```yaml
resources:
  clerk: { capacity: 3, schedule: open, cost: { per_hour: 25, overtime_per_hour: 37.5 } }
servers:
  oven: { capacity: 2, process_time: "40 min", cost: { per_hour: 6, busy_per_hour: 14 } }
sources:
  orders: { creates: order, interarrival: "exponential(5 min)", cost: { per_part: 12 } }
queues:
  line: { from: door, to: desk, cost: { per_part_hour: 40 } }
```

`cost` on an object gives its rates, as plain numbers in one currency for the whole model. Every rate is optional; an object without `cost` costs nothing.

| Object | Rates |
|---|---|
| Servers, resources | `per_hour`: each unit of capacity, per hour on shift, busy or not. `busy_per_hour`: on top, per hour a unit is busy. `overtime_per_hour`: each unit, per hour of overtime (`finish_work`); `per_hour` if left out. |
| Vehicles | `per_hour`: each vehicle, per hour on shift (all the time without a schedule). `busy_per_hour`: on top, per hour a vehicle is busy. |
| Sources | `per_part`: each part that comes in (arrivals lost at a full queue don't count; when restocking, each part delivered). `per_order`: each order placed, when restocking. |
| Queues | `per_part_hour`: each part waiting, per hour: holding stock, or what a customer's wait costs. |
| Conveyors | `per_hour`: running it, per hour. `per_part_hour`: each part on it, per hour, like a queue's. |

- **A unit** is a slot of a server (one batch, for a batch server), a unit of a resource or a vehicle. A server with `capacity: 2` and `per_hour: 6` costs 12 an hour on shift.
- **Off shift** costs nothing. While a server is failed, `per_hour` still counts.
- **Results:** each object with a rate reports its *cost*, and the model reports *total cost*, both per `throughput_per` (an hour by default), and *cost per part*: the total over the parts that reached a sink (and *cost per unit* when a part type holds [several units](definitions/part-types.md#units-inside-a-part)). They're in the report's *What it costs* section and in the result files, with object `model` for the two totals, whatever `outputs.summary` lists, and can be [expected results](#expected-results-expect) (`{ object: model, measure: total cost, at_most: 6500 }`) or key results.
- **Each part's cost, split:** once a server is marked [`value_added`](objects/servers.md#how-it-works), each part is charged as it goes, and each sink reports what its parts cost (a mean per part, after the warm-up) in four: *value-added cost* and *other processing cost* (its setup and processing time at a server, at the slot's `per_hour` plus `busy_per_hour`, and at the same rates for the resource units the server holds), *travel cost* (a vehicle's rates from being sent for the parts to unloading them, shared by the parts of the trip; unloading a part is that part's; and a conveyor's `per_part_hour` while the part moves) and *waiting cost* (a queue's `per_part_hour`, and a conveyor's while the part is stopped at its end). A batch's slot and units are shared by its parts; a split part's cost is shared by its pieces, and an assembled part costs what its components did. The model also reports *cost not on parts*: the total cost minus what parts were charged. That's capacity idle, blocked or failed, overtime above the regular rate, what sources' parts cost, and resources parts carry. Arena splits each entity's cost this way (VA, NVA, wait, transfer and other).
- **Rates are numbers in the model**, so a rate can be a [decision](scenarios.md) like any other number. Costs are worked out from the results after each run: they never change the random numbers, so comparing two scenarios' costs is as precise as comparing their other results.

### Energy

```yaml
energy_price: 0.18                     # what a kWh costs, in the model's currency
servers:
  oven: { capacity: 2, process_time: "40 min", energy: { working: 12, idle: "3 kW", failed: "500 W", off: 0 } }
```

- **Power in each state,** in kW (a plain number, or `"12 kW"`, `"500 W"`), per unit of capacity on servers (a batch, for a batch server) and per vehicle under `vehicles:`. Idle includes blocked and waiting for resources. A state left out draws nothing.
- **Worked out after the run,** from the share of time in each state, like costs: it never changes the random numbers.
- **Results:** each object's *mean power (kW)*, and the model's, with the *energy per part (kWh)* shipped (and *energy per unit (kWh)* when a part type holds [several units](definitions/part-types.md#units-inside-a-part)). With `energy_price`, the energy's *cost* (object `energy`) is part of the *total cost*.
- **On the Modeling page:** a server's **Energy** section, closed until used, with the price of a kWh. Vehicles' power is set in the model file.
- **Not covered:** standby (switching off after being idle a while), which would change what happens.

## Outputs

```yaml
outputs:
  event_log: jsonl       # events.jsonl (replication 1) for the animation; parquet for analysis; or [jsonl, parquet]
  summary: [throughput, time_in_system, server_states, conveyor_occupancy, source_blocked_time]
  throughput_per: two_shifts   # hour (default), day, week, or a schedule's name
```

- `event_log` writes every event of one replication (the first, or `simulancer run --log-replication`): `jsonl` is what the animation replays, `parquet` is the same events in a file about a tenth of the size, for pandas, R or DuckDB, and `[jsonl, parquet]` writes both. None by default. See [The event log](results.md#the-event-log).
- `summary` lists which measures to report; all of them by default.
- `throughput_per` sets what every throughput (and every [cost](#costs)) is counted per. `hour`, `day` and `week` are calendar time: a line that works 80 hours a week and ships 1,900 machines a week reports 11.3 /h. A schedule's name counts per hour of that schedule's working time instead: the same line reports 23.8 /working h with `throughput_per: two_shifts`.

## Expected results (`expect`)

A model can say what its results should be, so that a change that breaks it shows up, like a failing test in code:

```yaml
expect:
  - { object: shipping, measure: throughput, at_least: 54 }
  - { object: shipping, measure: time in system, at_most: 40 min, check: interval }
  - { label: Lathe busy, object: lathe, measure: busy, at_least: 70%, at_most: 85% }
```

- **`object` and `measure`** name a result as the report's full table does (`throughput`, `time in system`, `busy`, `waiting time`...). An unknown one is an error that lists what the object has.
- **`at_least`, `at_most`** or both, in the measure's own terms: a time with its unit for durations (`40 min`), a percentage for shares of time (`85%`), and a plain number for everything else (parts, counts, and throughput per the model's `throughput_per`).
- **`check`:** `mean` (the default) checks the mean; `interval` checks that the whole 95% confidence interval is in range, which is stricter and needs enough replications.
- **`label`** is optional, for the report.

Every run checks them: `run` prints each with its verdict, the report has an *Expected results* section, and `summary.json` has `expectations`. [`simulancer test`](cli.md#test) runs one or more models and exits with an error if any expectation isn't met, for CI. A [scenario](scenarios.md) keeps its base model's expectations, so `simulancer test` on a scenario checks that the change doesn't break them.

Pick limits from what the real system must do, or from a validated run with some room: a limit right at the current mean fails half the time a harmless change moves it by noise. With `check: interval`, too few replications can fail a test the model actually meets.

## Observed values (`observed`)

What the real system did, to validate the model against: one value (`value`) or one per period (`values`), in the measure's terms, with an optional `source`, `close_within` (`10%` by default) and `holdout: true` (kept out of calibration).

```yaml
observed:
  - object: shipping
    measure: throughput
    values: [59.2, 60.8, 61.5, 58.9, 60.3]    # one per week
    source: "Shipping scanner, weekly averages"
```

Every run compares them with the model's results and says *consistent*, *close* or *off*. See [Validating your model](methods/model-validation.md) for the method and how to pick the periods.

## Layout files

A model's drawing lives next to it in `<model>.layout.yaml`. The engine never reads it, so moving things around never changes a result. The Modeling page writes it as you draw.

```yaml
format: simulancer-layout/0.1
model: conveyor-line.yaml
units: m
objects:
  arrivals: { position: [0, 0, 0], model: dock }
  lathe:    { position: [13.5, 0, 0], model: lathe }
conveyors:
  c1: { path: [[0.5, 0, 0], [12.5, 0, 0]] }   # 12 m
vehicles:
  forklifts: { model: forklift }
entities:
  part: { model: box }
resources:
  operator: { position: [6, 0, 3], model: worker }
```

- `position` is `[x, y, z]` with Y up: the floor is the X-Z plane.
- Every source, server and sink needs a position, and every belt a `path`. An object or conveyor the model doesn't have is left out with a warning, so a [scenario](scenarios.md) that removes one (a change to `null`) still draws with the base model's layout.
- `floor` (optional) says what the floor under the drawing looks like, on the Modeling page and in the animation: `floor: { model: concrete }`. It can be `plain` (the default: the page's background), `concrete` (with a faint 1 m grid), `tiles` (60 cm) or `epoxy` (a painted floor, with a line every 5 m). Each has a light and a dark version that follow the theme, and stays quiet enough for the servers' state colors to stand out. It covers the whole view, however far it's panned or zoomed; the grid fades out when zoomed far out. On the Modeling page it's **Appearance › Floor**, in the bar on the left. Another look is a warning, and draws plain.

  ![The animation on a concrete floor](images/floor-concrete.webp)
- `background` (optional) puts a floor plan image behind the drawing, on the Modeling page and in the animation: `background: { image: plan.png, position: [-3, -5], width: 30 }`. The image is one of the project's images (`docs/images/`, PNG, JPEG, GIF or WebP); `position` is its top-left corner `[x, z]` and `width` how wide it is, both in the layout's units, and its height follows. `opacity` (0 to 1, 0.5 by default) fades it so the model stays readable. On the Modeling page it's **Appearance › Floor plan**, in the bar on the left: pick or add the image, then set its width to the plant's real width and move its corner until a machine sits on its drawing. The model's positions stay in meters, so changing the image changes nothing else.

  ![The animation over a floor plan](images/floor-plan.webp)
- `model` is what the object is drawn as. Leave it out for the default.

  | Object | Can be drawn as |
  |---|---|
  | Source | `dock` (a truck at a dock, the default), `door`, `generic` |
  | Server | `machine` (the default), `lathe`, `mill`, `oven`, `workstation` (a bench with an operator), `counter` (a service desk), `kiosk` |
  | Sink | `dock` (the default), `door`, `bin`, `generic` |

  Anything else is a warning, not an error: the object is drawn as the default. `machine_small`, from older layouts, means `machine`.

  A server that works on several parts at once is drawn as that many units, side by side (up to four abreast, more rows behind) and centered on its position, each with its own state; a batch server is one unit per batch. An `oven`, or a server with more than 12 units, stays one drawing with `×N` in its name. Where the server `needs` a resource, its operators are drawn only on the units working.
- Every conveyor has a `path`. Queues and transports aren't listed: they're drawn straight between their objects. Several between the same two objects are drawn side by side, half a meter apart (0.6 m for transports), each way keeping to its right.
- `connections` (optional) says how a conveyor, queue or transport is drawn: `to_racks: { model: road }`. A conveyor is a `belt` (the default) or a `roller` conveyor; a queue a `lane` painted on the floor (the default), a `roller` table or a `floor_area` (an area marked on the floor, for pallets or people waiting); a transport a `route` (the default, a dashed line), an `aisle` (with painted edges) or a `road` (with a dashed center line). It's only a picture: the model doesn't change. On the Modeling page it's the connection's **Drawn as**. A look that doesn't fit the connection's kind is a warning, and draws the default. A transport's road can bend: `via` lists the points it goes through, between where vehicles stop at its two objects (`to_racks: { model: road, via: [[12, 0, 4], [12, 0, 9]] }`), and vehicles drive along it both ways. Its drawn length is only a picture: vehicles take the model's `distance`, and a road drawn much longer or shorter than that is a warning. On the Modeling page, select the transport: **Bend the road** adds a point, which you drag; **Straight road** takes them away.

  ![Every look a conveyor, a queue and a transport can have](images/connection-looks.webp) A path can start and end under an object's drawing (its position is a fine end point): the drawing stops it at the object's edge.
- `vehicles` (optional) says what each fleet is drawn as: `forklifts: { model: forklift }`. A fleet can be a `forklift` (the default), an `agv`, a `pallet_jack` (walked behind by its operator), a `tugger` (a tow tractor with two carts), a `truck` (a flatbed) or a `car`. Vehicles stop on the floor in front of an object, drive between those stops facing the way they go (along a transport's road and its bends, else straight), and carry their load on the forks, the deck, the first cart or the bed. The Modeling diagram shows each fleet parked where it starts (`home`). A fleet the model doesn't have, or a look that isn't one of these, is a warning.
- `entities` (optional) says what each part type is drawn as: `customer: { model: person }`. A part type can be a `box` (the default), a `pallet`, a `person` or a `car` (its body in the type's color). Where a model has several part types, a box or pallet gets a sticker in the type's color and a person a shirt in it. People wait in front of a server rather than on it. A part type the model doesn't have, or a look that isn't one of these, is a warning.
- `resources` (optional) draws a resource's units as people: `operator: { position: [6, 0, 3], model: worker }`. `position` is where they wait while free (in rows of up to six), and the look is a `worker` (the default, with a vest and helmet) or a `clerk`. In the animation the nearest free one walks to the server that takes it and stands at the unit working (behind a counter, at a bench, else at the front right corner); when it's free it stays there for two minutes, in case more work comes, then walks back. This is only a picture: in the model, resources don't move and walking takes no time, unless they [walk](definitions/resources.md#units-that-walk), and then they walk at its speed and stay where they worked. A server whose `needs` are all drawn this way doesn't draw its own operators. A resource the model doesn't have, or a look that isn't one of these, is a warning. Resources the layout doesn't list aren't drawn.
