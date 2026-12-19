# Servers

Machines, stations, desks and people that work on parts: a mill, a packing station, a teller. A server takes a part when it's up and has a free slot, holds it for its process time, and lets it go when there's room ahead. It can fail, follow a schedule, need operators, change over between part types and split what it finishes. Servers that work on several parts together, or put parts together, are on [Batches and assembly](batches.md).

## Declaring it

=== "Modeling page"

    1. Drag **Server** from *Components*, in the bar on the left, onto the diagram, and connect it.
    2. Its *Process* section: *Works on* (one part at a time, in batches, or assembling kits), *Capacity*, *Process time* (one, or one per part type), whether it *Adds value*, changeovers and splitting.
    3. The other sections, closed until used: *Resources* (operators and tools it needs), *Availability* (when it *Works*, and its *Failures*), *Flow* (which part it takes, and where parts go), *Attributes*, *Cost* and *Energy*.

    [![The two-cells template's mill B: a triangular process time, and a failure in Availability](../images/objects/servers.webp)](../images/objects/servers.webp)

=== "YAML"

    ```yaml
    servers:
      mill:
        capacity: 1                          # parts processed at the same time (default 1)
        process_time: "triangular(1 min, 1.4 min, 2.1 min)"
        # or per part type: { frame: "2 min", wheel: "30 s" }
        failures:
          - name: breakdown
            uptime: "exponential(1 h)"       # operating time between failures
            downtime: "uniform(5 min, 15 min)"
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/), change a server the model has, or add one (`add`, from the package's 0.2.0):

    ```python
    from simulancer import Model

    line = Model("line.yaml")
    line.set("servers.mill.capacity", 2)
    line.add("servers.deburr", {"process_time": "45 s"})
    ```

    A new server also needs its connections (`queues.<name>` or `conveyors.<name>`).

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `process_time` | a time or a [distribution](../definitions/distributions.md); one per part type; or a [formula](../format.md#formulas) that gives a time | required | How long it works on a part. Every type that can reach it needs a time. A formula reads the part (`"30 s + items * 3 s"`, a table by an attribute: `"cuts.minutes * 1 min"`), the clock, the variables and the objects' state, and may draw (`"items * 3 s + exponential(20 s)"`); below zero counts as zero. |
| `capacity` | a whole number, or [one per period of the day](../definitions/schedules.md#capacity-by-time-of-day) | 1 | Parts it works on at once (its slots). |
| `failures` | a list | none | Breakdowns, stops and tool changes: see [below](#failures). |
| `schedule` | a [schedule](../definitions/schedules.md) | always on | When it works. |
| `needs`, `takes`, `gives_back` | resource units | | [Resources](../definitions/resources.md) it holds while working, or that parts take here and carry on. |
| `changeover` | a time, or one per change (`standard->premium: "8 min"`) | none | A setup when it starts a part of another type than the last. |
| `splits_into` | `{ carton: 10 }`, `{ carton: { min: 8, max: 12 } }` or a discrete count; several types, like `{ passenger: 1, bag: 2 }` | | What each finished part becomes, like a pallet broken into cartons. |
| `value_added` | `true` or `false` | `false` | Its processing adds value to the part (for the value-added results). |
| `batch`, `assembles`, `makes`, `keeps_clock_of` | | | See [Batches and assembly](batches.md). |
| `input`, `output` | [routing rules](routing.md) | | Needed with several ways in or out. |
| `sets`, `signals` | formulas; signal names | | [Attributes or variables](../definitions/attributes.md) set on each part when it's done; [signals](queues.md#holding-parts-hold) sent then. |
| `cost`, `energy` | rates; power per state | | See [Costs](../models.md#costs) and [Energy](../models.md#energy). |

## How it works

- **Processing:** a server takes a part when it's up and has a free slot. Its slots can open and close with the time of day: see [Capacity by time of day](../definitions/schedules.md#capacity-by-time-of-day).
- **Blocking:** a finished part stays in its slot until its way out has room. The server shows as *blocked* meanwhile.
- **Changeovers:** `changeover: "8 min"` adds a setup whenever a slot starts a part of another type than the last it started. `{ standard->premium: "8 min", premium->standard: "5 min" }` gives a time per change, and changes not listed take none. Each slot remembers its own last type. The setup is part of the processing time, and of *busy*.
- **Splitting:** each part the server finishes becomes `splits_into` parts of another type. They leave one by one and keep the time the original part arrived, so time in system counts from then. With several types (`{ passenger: 1, bag: "0-2" }`) they leave in that order, and only the first type needs at least one. The parts of one split are a group, which an assembly with [`assembles: group`](batches.md#how-it-works) can bring back together.
- **Value added:** once a server in the model has `value_added: true`, each sink also reports where its parts' time went: *value-added time* (processing at such servers), *other processing time* (processing elsewhere, setups included), *travel time* and *waiting time*, plus the *value-added share* of the time in system. An assembled part keeps the times of the component whose clock it keeps; split parts inherit the original's.

### Failures

```yaml
failures:
  - name: breakdown
    uptime: "exponential(1 h)"
    downtime: "uniform(5 min, 15 min)"
    counts: busy_time        # busy_time (default), clock_time, or parts
    on_failure: resume       # resume (default), restart or scrap the interrupted part
    needs: { technician: 1 } # optional: what the repair holds
```

- **`counts`:** `busy_time` wears only while working (tool wear, jams); `clock_time` runs always (power cuts, a supplier's shortage).
- **Every N parts** (`counts: parts`): `uptime` is a number of parts, or `discrete(...)` of them, for a tool change every 500 cycles. The count starts again after each repair. The server stops once the part that reaches the count is done, before it takes another, and the finished part leaves if there's room. A batch or a kit counts once. With a capacity above 1, the server counts for all its slots. Unlike a time, the number of stops follows the speed: a faster machine changes tools more often per hour.
- **The interrupted part** pauses and resumes where it was, or starts again with `on_failure: restart`. With `on_failure: scrap` it's thrown away: it leaves the model, counted *lost*, and gives back the units it held or carried. With a capacity above 1, parts in the other slots pause too (or are scrapped).
- **Repairs that need someone** (`needs: { technician: 1 }`): the repair holds those [resource](../definitions/resources.md) units for its downtime. If none is free (or the resource is off shift), the server stays down and the repair waits; the downtime starts when it gets them. A waiting repair goes before parts: no server takes those units while a repair waits for them. The resource's *busy* includes its repairs, so two machines down at once compete for one technician, and the number of technicians can be a decision. Units that walk between servers can't be sent to a repair yet.

See [Breakdowns and repairs](../guides/failures.md) for choosing the distributions and reading the results.

## Results

| Result | |
|---|---|
| *busy*, *idle*, *blocked* | Shares of the time: working (setups included), waiting for a part, holding a finished part with nowhere to go. |
| *failed*, *failures*, *mean stop* | With `failures`: the share of time down, how many stops, and how long a stop lasted on average, from the failure to the end of the repair (waiting for a technician included). |
| *scrapped* | With `on_failure: scrap`: parts thrown away. |
| *off shift*, *overtime per week* | With a schedule or capacity by time of day; overtime with `finish_work`. |
| *waiting for resources* | With `needs`: the share of time a part waited in its slot for a unit. |
| *changeover*, *changeovers* | With `changeover`: the share of time setting up, and how many. |
| *preempted* | When a [queue preempts](queues.md#how-it-works) it: how many parts were taken out. |
| *cost*, *mean power (kW)* | With `cost` or `energy`. |

## Examples

A machine that changes tools every 500 parts and breaks down now and then:

```yaml
servers:
  press:
    process_time: "35 s"
    value_added: true
    failures:
      - { name: tool_change, counts: parts, uptime: 500, downtime: "uniform(8 min, 12 min)" }
      - { name: breakdown, uptime: "exponential(6 h)", downtime: "exponential(20 min)" }
```

A checkout whose time grows with the basket, an attribute the source draws:

```yaml
sources:
  shoppers: { creates: shopper, interarrival: "exponential(1 min)", sets: { items: "floor(uniform(1, 21))" } }
servers:
  till:
    process_time: "30 s + items * 3 s"
```

Two tellers who need a clerk on duty, with a changeover between kinds of customer:

```yaml
servers:
  tellers:
    capacity: 2
    process_time: { quick: "exponential(3 min)", advice: "exponential(12 min)" }
    needs: { clerk: 1 }
    changeover: "1 min"
```

## Notes and limits

- **One process time for a batch or a kit:** batch and assembly servers take a single time, not one per part type. A formula reads the batch's or kit's first part.
- **A formula's time is worked out as the part starts,** with the clock, the variables and the objects' state as they are then. The V-graph and the overload warning need one mean time, so they leave out a server whose time is a formula, as they do one with a time per part type.
- **Standby,** switching a machine off after it's been idle a while, isn't modeled.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Process |
| [Simio](../why/simio.md) | Server |
| [FlexSim](../why/flexsim.md) | Processor |
| [AnyLogic](../why/anylogic.md) | Service, Delay |
| [Plant Simulation](../why/plant-simulation.md) | SingleProc, ParallelProc |
