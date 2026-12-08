# Model files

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

- **Allowed characters:** names use letters, digits, `_` and `-`, and start with a letter or `_`.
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
| Lognormal | `"lognormal(mean: 10 min, sd: 4 min)"` | mean and standard deviation of the times themselves |
| Weibull | `"weibull(shape: 1.5, scale: 1 h)"` | shape (a plain number), scale |
| Gamma | `"gamma(shape: 2, scale: 30 s)"` | shape (a plain number), scale; the mean is shape × scale |
| Empirical | `"empirical(2 min, 3.5 min, 4 min, 7 min)"` | observed values, in any order |
| Discrete | `"discrete(2 min: 30%, 5 min: 70%)"` | values with their probabilities |

Parameters can be named (`mean: 10 min`) or given in order. A time can also be drawn from observed values in a [data file](definitions/data-files.md#using-observed-data), or be a [distribution with a name](definitions/distributions.md) the model defines once.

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

## Sources

```yaml
sources:
  arrivals:
    creates: frame                       # or a mix: { frame: 0.25, wheel: 0.75 }
    interarrival: "exponential(1 min)"   # time between arrivals
    when_blocked: wait                   # wait (default) or drop
    output: { rule: round_robin }        # needed with several outgoing conveyors
```

- **The first part** arrives at time 0 (with `interarrival`).
- **Arrivals by time of day:** instead of `interarrival`, give `arrivals_per_hour`, a rate for each period of the day:

  ```yaml
  sources:
    door:
      creates: customer
      arrivals_per_hour: { "10:00-12:00": 40, "12:00-14:00": 70, "14:00-16:00": 45 }
  ```

  Arrivals are random (a Poisson process) at each period's rate, the same every day, and none outside the periods. A period can run past midnight (`"22:00-02:00"`). With a `schedule` too, the source only creates parts while both say so (e.g. the rate by time of day, on weekdays only).
- **Arrival times from a data file:** instead of `interarrival`, `arrival_times` replays the arrivals that happened, from a column of times:

  ```yaml
  sources:
    door:
      creates: customer
      arrival_times: { file: data/arrivals_2026_11_03.csv, column: minute, unit: min }
  ```

  The times count from the start of the run (00:00 of the first day, warm-up included), in any order; two equal times are two arrivals at once. Every replication sees the same arrivals, so the confidence intervals cover only the model's other randomness (process times, routing...), and the report says so. None arrive after the last time in the file. A part that can't get on (`when_blocked: wait`) delays the next arrival until it does, as with `interarrival`. A source that replays times has no `schedule` or `arrivals_per_hour`: the file already says when parts come. `file`, `column` and `unit` work as for [a distribution from a data file](definitions/data-files.md#using-observed-data).
- **A mix of types:** each arrival's type is drawn with the given shares, which must add up to 1.
- **Arrivals in groups:** `group: 20` (or `group: { min: 20, max: 30 }`, each size equally likely, or `group: "discrete(10: 20%, 20: 80%)"`) makes each arrival bring that many parts at once, like a truck of pallets. They get on in order; once one has to wait, the rest wait behind it, and the next arrival time starts when the last has got on. With `when_blocked: drop`, each part that finds no room is lost. All of a group arrive at the same instant, so a queue with room for one takes one of them before the next object takes anything.
- **`when_blocked`:** what happens when the outgoing conveyor is full.
  - `wait` stops the source until there's room. The next interarrival time starts when the part gets on.
  - `drop` discards the part and counts it as lost.

## Restocking

A source can keep a queue stocked instead of creating parts on a clock:

```yaml
sources:
  trucks:
    creates: pallet
    restocks: racks              # the queue it keeps stocked
    reorder_point: 250           # order when the stock position falls to this
    order: 25                    # parts per order; or order_up_to: 300
    lead_time: "uniform(18 h, 30 h)"
    review_every: "1 d"          # optional: check periodically instead of all the time
queues:
  racks: { from: putaway, to: break_pallet, capacity: 300, starts_with: 150 }
```

- **The stock position** is what the queue holds, plus what the source has delivered that hasn't got to the queue yet (on the dock, being put away), plus what's on order. When it's at or below `reorder_point`, the source orders: `order` parts at a time, as many orders as it takes to get above the reorder point, or with `order_up_to`, enough to bring the position up to that level.
- **When it checks:** every time a part leaves the queue, or with `review_every`, at that interval from time 0.
- **Deliveries** come after the `lead_time`, all at once, like a group arrival. With a `schedule`, a delivery that comes off shift waits for the next shift.
- **`starts_with`** puts parts in a queue at time 0: `150`, or `{ pallet: 150 }` when more than one part type travels on it.
- **Results:** the source reports *orders placed* and *on order* (mean parts ordered and not yet delivered); a stocked queue reports *empty*, the share of time it was out of stock.

## Servers

```yaml
servers:
  mill:
    capacity: 1                          # parts processed at the same time (default 1); or by time of day
    process_time: "triangular(1 min, 1.4 min, 2.1 min)"
    # or per part type: { frame: "2 min", wheel: "30 s" }
    failures:
      - name: breakdown
        uptime: "exponential(1 h)"       # operating time between failures
        downtime: "uniform(5 min, 15 min)"
        counts: busy_time                # busy_time (default): wears only while processing; clock_time: always; parts: see below
        on_failure: resume               # resume (default) or restart the interrupted part
    input: { rule: first_come }          # needed with several incoming conveyors
    output: { rule: probability, weights: { c_ship: 0.9, c_rework: 0.1 } }
```

- **Processing:** a server takes a part when it's up and has a free slot. Its slots can open and close with the time of day: see [Capacity by time of day](definitions/schedules.md#capacity-by-time-of-day).
- **Failures every N parts:** `counts: parts` counts parts processed instead of time, for a tool change every 500 cycles or a cleaning every 200 batches: `{ name: tool_change, counts: parts, uptime: 500, downtime: "10 min" }`. `uptime` is then a number of parts, or `discrete(...)` of them (`"discrete(480: 50%, 520: 50%)"`), and the count starts again after each repair. The server stops once the part that reaches the count is done, before it takes another, and the finished part leaves if there's room. A batch or a kit counts once. With a capacity above 1 the server counts for all its slots, and parts still in the others pause (or restart, with `on_failure: restart`) as with any failure. Unlike a time, the number of stops follows the speed: a faster machine changes tools more often per hour.
- **Blocking:** a finished part stays in its slot until its outgoing conveyor has room. The server shows as *blocked* during that time.
- **Process time per part type:** every type that can reach the server must have a time.
- **`needs`:** resource units the server holds while it processes a part (see below).
- **Changeovers:** `changeover: "8 min"` adds a setup whenever a station starts a part of another type than the last it started; `changeover: { standard->premium: "8 min", premium->standard: "5 min" }` gives a time per change (changes not listed take none). With a capacity above 1, each slot remembers its own last type. The setup is part of the processing time (and of *busy*); servers report *changeovers* (how many) and *changeover* (the share of working time spent setting up).
- **Splitting:** `splits_into: { carton: 10 }` (or `{ carton: { min: 8, max: 12 } }`, or `{ carton: "discrete(6: 50%, 12: 50%)" }`) turns each part the server finishes into that many parts of another type, like a pallet broken into cartons. They leave one by one, and keep the time the original part arrived, so time in system counts from then.
- **Batches and kits:** see [Batches and assembly](#batches-and-assembly).
- **`value_added: true`** marks a server whose processing adds value to the part (machining, assembly), as opposed to inspecting, counting or moving it around. Once a server in the model has it, each sink also reports where its parts' time went: *value-added time* (processing at such servers), *other processing time* (processing elsewhere, setups included), *travel time* (a conveyor's length at its speed, a transport's trip) and *waiting time* (the rest: in queues, blocked, waiting for resources or repairs), plus the *value-added share* of the time in system. Arena reports these as VA, NVA, transfer and wait times. An assembled part keeps the times of the component whose clock it keeps; split parts inherit the original's.

## Batches and assembly

```yaml
servers:
  oven:
    batch: 8                          # processes 8 parts together
    process_time: "20 min"
  assembly:
    assembles: { frame: 1, wheel: 2 }   # a kit
    makes: bike                         # the part type a kit becomes
    process_time: "5 min"
```

- **Batches:**
  - A batch server collects parts from its inputs until the batch is full, then processes them all at once, with one process time and one set of resource units.
  - The parts then leave one by one.
  - Capacity defaults to one batch. A capacity of 16 with `batch: 8` processes two batches at once.
  - A partial batch waits until it's full.
- **Kits:**
  - An assembly server collects one kit at a time.
  - It takes a waiting part only if the kit still needs its type. Other parts wait on their conveyor.
  - A complete kit becomes one new part of the `makes` type and is processed like any part. Its time in system counts from its earliest component, or, with `keeps_clock_of: order`, from its earliest component of that type: an order picked from stock is timed from when the order came in, not from when the stock arrived.
- **Collecting** happens while the server is up, even if all its slots are busy. A batch or kit starts when there are enough free slots and resource units.
- **One process time:** batch and assembly servers take a single time, not one per part type.
- **Checks for assemblies:**
  - Every part type that can reach the server must be in the kit.
  - Every type in the kit must be able to reach it.
  - Routing after the server sees only the `makes` type.

## Routing and merging

Objects connect with conveyors and queues (together, *connections*). Several outgoing connections need an `output` rule; several incoming ones need an `input` rule. There are no hidden defaults. Rules name connections, whether conveyors or queues.

| `output` rule | Parts go to |
|---|---|
| `probability` | a conveyor drawn at random, with `weights` (adding up to 1) |
| `round_robin` | each conveyor in turn |
| `first_available` | the first conveyor, in order, with room |
| `shortest_queue` | the conveyor holding the fewest parts, among those with room |
| `by_type` | the conveyor given for the part's type: `routes: { frame: c_paint, wheel: c_ship }` |
| `by_condition` | the first route whose condition holds (see below) |

- **Waiting:** with `probability`, `round_robin`, `by_type` and `by_condition`, a part waits for its conveyor. With the other two, it takes whichever gets room first.
- **`by_type`:** every type that can reach the object must have a route.
- **`by_condition`:** a list of routes, each with a condition, ending with one without: it takes every other part, so no part is left without a way out.

  ```yaml
  output:
    rule: by_condition
    routes:
      - { when: "rework >= 2", to: c_scrap }
      - { when: "due < now", to: c_express }
      - { to: c_ok }
  ```

  Conditions are [formulas](definitions/attributes.md) that compare (`<`, `<=`, `>`, `>=`, `==`, `!=`) and combine (`and`, `or`, `not`, parentheses), and can test the part's type: `type == frame`. They're checked when the part is ready to leave, after the server's `sets`. A draw in a condition (`uniform(0, 1) < 0.1`) is new for each part; to use one draw in several routes, set it into an attribute first (see the assembly-line template).

| `input` rule | The server takes |
|---|---|
| `first_come` | the part that reached the end of its conveyor first |
| `priority` | from the first conveyor in `order: [c_rework, c_new]` that has a part waiting |
| `round_robin` | from each conveyor in turn, skipping empty ones |
| `lowest` | the waiting part with the lowest value of an attribute: `{ rule: lowest, by: due }` (ties: the one that got there first) |
| `highest` | the waiting part with the highest value: `{ rule: highest, by: value }` |

## Conveyors

```yaml
conveyors:
  c1: { from: arrivals, to: mill, length: "12 m", speed: "0.5 m/s", spacing: "0.5 m" }
```

- **Accumulating** (the default): parts queue up at the end when the next object can't take them, closing the gaps between them.
- **Non-accumulating:** with `type: non_accumulating`, the whole belt stops while the part at its end can't leave, and starts again, all parts together, when it does. The gaps between parts stay while it's stopped; parts can still be put on at its entrance (they wait there), one spacing behind the last. Use it for chain and slat conveyors, and lines where parts must keep their pitch.
- **Capacity:** a conveyor holds `floor(length / spacing)` parts.

## Queues

```yaml
queues:
  teller_line: { from: kiosk, to: tellers, capacity: 15, target_wait: "5 min", patience: "exponential(20 min)" }
  backlog:     { from: orders, to: pick }        # no capacity: no limit
```

- **Waiting in line:** a queue connects two objects like a conveyor, but parts don't travel: they're at its end as soon as they get on, and leave in the queue's `order`.
- **Order:** which part goes next. `first_in` (the default), `last_in`, `{ lowest: <attribute> }` (e.g. the earliest due date), `{ highest: <attribute> }`, or `{ by_type: [appointment, walk_in] }` (types not listed come after those listed). Ties go first in, first out. A part in service stays there, unless the queue preempts (below).
- **Preemption:** with `preempts: true`, a part that gets to the front of the queue ahead of a part the server is working on (by the queue's `order`, which has to rank parts: by an attribute or by type), when the server has no slot free, takes that part's slot: an emergency patient takes the doctor from a routine one. The part taken out (the furthest back by the order, the latest started of equals) goes back in this queue, behind the one that took its place, and when it starts again it does what it had left (`on_preempt: resume`, the default) or all of it again (`restart`). Resources it held go back meanwhile. The server reports *preempted* (how many). The queue's `capacity` doesn't keep a part taken out from coming back, and a preempting queue can't have `patience`. The server takes one part at a time per slot: not a batch, a kit or a paced line's station.
- **Capacity:** how many parts can wait. Without it, there's no limit. When it's full, the object feeding it is blocked (or a source drops the part, with `when_blocked: drop`), as with a full conveyor.
- **Drawing:** queues aren't in the layout file; they're drawn straight between their objects, as a lane painted on the floor where parts wait, so moving an object never changes a queue.
- **Giving up:** with `patience`, each part draws how long it will wait as it gets on (one time or distribution, or one per part type: `{ appointment: "30 min", walk_in: "exponential(10 min)" }`). If it's still waiting when that time is up, it leaves and is counted as lost, which makes room in a full queue. The queue reports *gave up*: the share of those that left the line without being served. Parts a queue starts with (`starts_with`) don't give up.
- **Service level:** with `target_wait`, the queue also reports *within target wait*, the share of parts that waited at most that long ("95% served within 5 minutes").
- **Results:** mean and most parts waiting; *gave up* (with `patience`); *waiting time* (the mean), *waiting time (90th percentile)* and *longest wait*; *waiting time of* each part type when several wait there; the share of time full (for a limited queue); and throughput. The percentile comes from a histogram with bins 1% apart, so it's within about half a percent of the exact value.

Use a queue when the time to get from one object to the next doesn't matter, or for any line of people or store of goods. Use a conveyor when travel time and room along the way matter.

### Holding parts (`hold`)

A queue can keep its parts until something else lets them go, like Arena's Hold and Signal or Simio's Wait and Fire:

```yaml
queues:
  staging:  { from: cutting, to: kitting, hold: { signal: truck_in } }              # until a signal
  dock:     { from: kitting, to: loading, hold: { signal: truck_in, releases: 20 } }  # 20 at most per signal
  gate:     { from: orders, to: door, hold: { until: "inside < limit" } }           # until a condition holds
sinks:
  trucks: { signals: truck_in }
```

- **Until a signal:** `signals:` on a source, server or sink sends one each time a part is created there, finishes there or arrives there (after its `sets`). Each signal lets go the parts waiting in the queue at that moment, `releases` of them at most (all by default), front first; parts that get on later wait for the next signal. A signal must be awaited by some queue, and a queue's signal must be sent by some object.
- **Until a condition:** the front part waits while `until` is false. It reads only the model's variables, not `now` or random draws, since it's checked when a variable changes: `inside < limit` caps the parts in an area (CONWIP with a counter), `line_on == 1` follows a switch another object sets.
- **Meanwhile** a held part counts as waiting in the queue: its waiting time and the queue's results include the hold, and it can give up (`patience`).

## Sinks

```yaml
sinks:
  shipping: {}
  scrap: { sets: { scrapped: "scrapped + 1" }, signals: refill }
```

A sink can set [variables](definitions/variables.md) and send [signals](#holding-parts-hold) as each part arrives.

Every part must be able to reach a sink, and every server must be reachable from a source.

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

- **A unit** is a slot of a server (one batch, for a batch server), a unit of a resource or a vehicle. A server with `capacity: 2` and `per_hour: 6` costs 12 an hour on shift.
- **Off shift** costs nothing. While a server is failed, `per_hour` still counts.
- **Results:** each object with a rate reports its *cost*, and the model reports *total cost*, both per `throughput_per` (an hour by default), and *cost per part*: the total over the parts that reached a sink. They're in the report's *What it costs* section and in the result files, with object `model` for the two totals, whatever `outputs.summary` lists, and can be [expected results](#expected-results-expect) (`{ object: model, measure: total cost, at_most: 6500 }`) or key results.
- **Each part's cost, split:** once a server is marked [`value_added`](#servers), each part is charged as it goes, and each sink reports what its parts cost (a mean per part, after the warm-up) in four: *value-added cost* and *other processing cost* (its setup and processing time at a server, at the slot's `per_hour` plus `busy_per_hour`, and at the same rates for the resource units the server holds), *travel cost* (a vehicle's rates from being sent for the parts to unloading them, shared by the parts of the trip; unloading a part is that part's) and *waiting cost* (a queue's `per_part_hour`). A batch's slot and units are shared by its parts; a split part's cost is shared by its pieces, and an assembled part costs what its components did. The model also reports *cost not on parts*: the total cost minus what parts were charged. That's capacity idle, blocked or failed, overtime above the regular rate, what sources' parts cost, and resources parts carry. Arena splits each entity's cost this way (VA, NVA, wait, transfer and other).
- **Rates are numbers in the model**, so a rate can be a [decision](scenarios.md) like any other number. Costs are worked out from the results after each run: they never change the random numbers, so comparing two scenarios' costs is as precise as comparing their other results.

### Energy

```yaml
energy_price: 0.18                     # what a kWh costs, in the model's currency
servers:
  oven: { capacity: 2, process_time: "40 min", energy: { working: 12, idle: "3 kW", failed: "500 W", off: 0 } }
```

- **Power in each state,** in kW (a plain number, or `"12 kW"`, `"500 W"`), per unit of capacity on servers (a batch, for a batch server) and per vehicle under `vehicles:`. Idle includes blocked and waiting for resources. A state left out draws nothing.
- **Worked out after the run,** from the share of time in each state, like costs: it never changes the random numbers.
- **Results:** each object's *mean power (kW)*, and the model's, with the *energy per part (kWh)* shipped. With `energy_price`, the energy's *cost* (object `energy`) is part of the *total cost*.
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

What the real system did, to validate the model against: one value (`value`) or one per period (`values`), in the measure's terms, with an optional `source` and `close_within` (`10%` by default).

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
- `model` is what the object is drawn as. Leave it out for the default.

  | Object | Can be drawn as |
  |---|---|
  | Source | `dock` (a truck at a dock, the default), `door`, `generic` |
  | Server | `machine` (the default), `lathe`, `mill`, `oven`, `workstation` (a bench with an operator), `counter` (a service desk), `kiosk` |
  | Sink | `dock` (the default), `door`, `bin`, `generic` |

  Anything else is a warning, not an error: the object is drawn as the default. `machine_small`, from older layouts, means `machine`.

  A server that works on several parts at once is drawn as that many units, side by side (up to four abreast, more rows behind) and centered on its position, each with its own state; a batch server is one unit per batch. An `oven`, or a server with more than 12 units, stays one drawing with `×N` in its name. Where the server `needs` a resource, its operators are drawn only on the units working.
- Every conveyor has a `path`. Queues and transports aren't listed: they're drawn straight between their objects. A path can start and end under an object's drawing (its position is a fine end point): the drawing stops it at the object's edge.
- `vehicles` (optional) says what each fleet is drawn as: `forklifts: { model: forklift }`. A fleet can be a `forklift` (the default), an `agv`, a `pallet_jack` (walked behind by its operator), a `tugger` (a tow tractor with two carts) or a `truck` (a flatbed). Vehicles stop on the floor in front of an object, drive straight between those stops facing the way they go, and carry their load on the forks, the deck, the first cart or the bed. The Modeling diagram shows each fleet parked where it starts (`home`). A fleet the model doesn't have, or a look that isn't one of these, is a warning.
- `entities` (optional) says what each part type is drawn as: `customer: { model: person }`. A part type can be a `box` (the default), a `pallet` or a `person`. Where a model has several part types, a box or pallet gets a sticker in the type's color and a person a shirt in it. People wait in front of a server rather than on it. A part type the model doesn't have, or a look that isn't one of these, is a warning.
- `resources` (optional) draws a resource's units as people: `operator: { position: [6, 0, 3], model: worker }`. `position` is where they wait while free (in rows of up to six), and the look is a `worker` (the default, with a vest and helmet) or a `clerk`. In the animation the nearest free one walks to the server that takes it and stands at the unit working (behind a counter, at a bench, else at the front right corner); when it's free it stays there for two minutes, in case more work comes, then walks back. This is only a picture: in the model, resources don't move and walking takes no time, unless they [walk](definitions/resources.md#units-that-walk), and then they walk at its speed and stay where they worked. A server whose `needs` are all drawn this way doesn't draw its own operators. A resource the model doesn't have, or a look that isn't one of these, is a warning. Resources the layout doesn't list aren't drawn.
