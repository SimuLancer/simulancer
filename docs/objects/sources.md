# Sources

Where parts come into the model: orders, raw material, trucks at a dock, customers at a door. A source creates parts on a clock, at rates that change with the time of day, from the arrival times in a data file, or, when it **restocks** a queue, by ordering when the stock runs low.

## Declaring it

=== "Modeling page"

    1. Drag **Source** from *Components*, in the bar on the left, onto the diagram.
    2. In its *Arrivals* section: what it *Creates* (one part type, or shares of several), *How parts arrive* (a time between arrivals, arrivals per hour by time of day, arrival times from a data file, or restocking a queue), *Parts per arrival*, and a schedule for when *Parts arrive*.
    3. *Flow* says what happens *When the conveyor is full* and, with several ways out, how parts are sent. *Attributes* (or *Sets and signals*) and *Cost* are there when needed.

    [![The bank template's door: customers for five services, arriving by time of day](../images/objects/sources.webp)](../images/objects/sources.webp)

=== "YAML"

    ```yaml
    sources:
      arrivals:
        creates: frame                       # or a mix: { frame: 0.25, wheel: 0.75 }
        interarrival: "exponential(1 min)"   # time between arrivals
        when_blocked: wait                   # wait (default) or drop
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/), change a source the model has, or add one (`add`, from the package's 0.2.0):

    ```python
    from simulancer import Model

    line = Model("line.yaml")
    line.set("sources.arrivals.interarrival", "exponential(50 s)")
    line.add("sources.rush_orders", {"creates": "frame", "interarrival": "exponential(20 min)"})
    ```

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `creates` | a [part type](../definitions/part-types.md), a list (`[frame, wheel]`), or shares of several (`{ frame: 0.25, wheel: 0.75 }`) | required | What it creates. Shares add up to 1, and each arrival's type is drawn with them; a list is equal shares. With a `type` column in `arrival_times`, the types the file may name. |
| `interarrival` | a time or a [distribution](../definitions/distributions.md) | | The time between arrivals. |
| `arrivals_per_hour` | `{ "10:00-12:00": 40, ... }`, or `{ file, periods, column }` or `{ file, periods, days }` | | A rate for each period of the day, instead of `interarrival`; or the rates from a data file, the same every day or by weekday. |
| `day_factor` | a [formula](../format.md#formulas) giving a plain number | 1 | Multiplies `arrivals_per_hour` all day, worked out at each midnight: `"if(day_of_month <= 5, 1.4, 1)"`. Below zero counts as zero; a division by zero is an error. |
| `arrival_times` | `{ file, column, unit }`, and optionally `type`, `quantity`, `attributes` | | The arrival times in a data file, replayed, instead of `interarrival`; each row may also give its part type, number of parts and attributes. |
| `group` | a count: `20`, `{ min: 20, max: 30 }` or `"discrete(10: 20%, 20: 80%)"` | 1 | Parts per arrival, like a truck of pallets. |
| `schedule` | a [schedule](../definitions/schedules.md) | always on | When parts arrive. |
| `when_blocked` | `wait` or `drop` | `wait` | What happens when there's no room for the new part. |
| `output` | a [routing rule](routing.md) | | Needed with several ways out. |
| `sets`, `signals` | formulas; signal names | | [Attributes or variables](../definitions/attributes.md) set on each new part; [signals](queues.md#holding-parts-hold) sent as it's created. |
| `cost` | `per_part`, `per_order` | | See [Costs](../models.md#costs). |
| `restocks`, `reorder_point`, `order_quantity` or `order_up_to`, `lead_time`, `review_every` | | | Restocking a queue instead of arrivals: see [below](#restocking-a-queue). |

## How it works

- **The first part** arrives at time 0, with `interarrival`. The next interarrival time starts when a part gets on.
- **Arrivals by time of day** (`arrivals_per_hour`) are random (a Poisson process) at each period's rate, the same every day, and none outside the periods. A period can run past midnight (`"22:00-02:00"`). With a `schedule` too, parts arrive only while both say so: the rate by time of day, on weekdays only.

    ```yaml
    sources:
      door:
        creates: customer
        arrivals_per_hour: { "10:00-12:00": 40, "12:00-14:00": 70, "14:00-16:00": 45 }
    ```

- **Rates from a data file:** `arrivals_per_hour: { file: data/arrivals_by_hour.csv, periods: hour, column: rate }` reads a row for each period of the day (`08:00-09:00` in the `periods` column) with its arrivals per hour, the same every day. With `days` instead of `column`, each weekday reads its own column, and a day not named has no arrivals; several days can share a column:

    ```csv
    hour,mon_thu,fri,sat,sun
    08:00-09:00,40,45,55,45
    09:00-10:00,55,60,95,85
    ```

    ```yaml
    sources:
      customers:
        creates: shopper
        arrivals_per_hour:
          file: data/arrivals_by_hour.csv
          periods: hour
          days: { mon: mon_thu, tue: mon_thu, wed: mon_thu, thu: mon_thu, fri: fri, sat: sat, sun: sun }
    ```

    By weekday, a period ends by midnight (`22:00-24:00`, then the next day's `00:00-02:00`). The rates are a plan, so [input uncertainty](../methods/input-uncertainty.md) doesn't resample them. On the Modeling page it's *How parts arrive › By time of day and weekday, from a data file*.

- **Busier on some days:** `day_factor` multiplies a source's `arrivals_per_hour` all day. It's a [formula](../format.md#formulas) worked out at each midnight, from the date, `weekday` and the variables' starting values; with a date for the run (`experiment.starts_on`, a Monday), it reads the day of the month, for a payday peak:

    ```yaml
    sources:
      door:
        creates: customer
        arrivals_per_hour: { "10:00-12:00": 40, "12:00-14:00": 70, "14:00-16:00": 45 }
        day_factor: "if(day_of_month <= 5, 1.4, 1)"     # 40% more on the 1st to the 5th
    experiment:
      replications: 20
      run_length: "35 d"
      starts_on: 2027-03-01                             # a Monday
    ```

    It can't read the time of day (the periods already say that), a part, or an object's state, and it never draws. A factor below zero counts as zero. On the Modeling page it's *Rates on each day, times* under the rates, and *Starts on* under *Run*.

- **Arrival times from a data file** replay the arrivals that happened, from a column of times. `file`, `column` and `unit` work as for [a distribution from a data file](../definitions/data-files.md#using-observed-data).

    ```yaml
    sources:
      door:
        creates: customer
        arrival_times: { file: data/arrivals_2026_11_03.csv, column: minute, unit: min }
    ```

    - The times count from the start of the run (00:00 of the first day, warm-up included), in any order. Two equal times are two arrivals at once.
    - Every replication sees the same arrivals, so the confidence intervals cover only the model's other randomness (process times, routing), and the report says so.
    - None arrive after the last time in the file. A part that can't get on delays the next arrival until it does.
    - A source that replays times has no `schedule` or `arrivals_per_hour`: the file already says when parts come.
    - **A production plan, or arrivals with their own data:** the file's other columns can say what each row brings. `type` names the column with each row's part type (one of `creates`), `quantity` the one with its number of parts (instead of `group`; 0 brings none), and `attributes` maps attributes to columns. A time attribute's values are in the file's `unit`. The file needs a header, and `column` names the times. The file's attributes are set first, so the source's `sets` can read them.

        ```yaml
        sources:
          plan:
            creates: [lemon, orange, cola]
            arrival_times:
              file: data/plan.csv            # start,flavor,cases,due
              column: start
              unit: h
              type: flavor
              quantity: cases
              attributes: { due: due }
        ```

        On the Modeling page, the columns are picked under *Arrival times*, once the file has more than one.
- **Arrivals in groups** get on in order. Once one has to wait, the rest wait behind it, and the next arrival time starts when the last has got on. All of a group arrive at the same instant, so a queue with room for one takes one of them before the next object takes anything.
- **When there's no room** for a new part: `wait` stops the source until there is; `drop` discards the part and counts it as lost. With a group and `drop`, each part that finds no room is lost.

### Restocking a queue

A source can keep a queue stocked instead of creating parts on a clock:

```yaml
sources:
  trucks:
    creates: pallet
    restocks: racks              # the queue it keeps stocked
    reorder_point: 250           # order when the stock position falls to this
    order_quantity: 25           # parts per order; or order_up_to: 300
    lead_time: "uniform(18 h, 30 h)"
    review_every: "1 d"          # optional: check periodically instead of all the time
queues:
  racks: { from: putaway, to: break_pallet, capacity: 300, starts_with: 150 }
```

- **The stock position** is what the queue holds, plus what the source has delivered that hasn't got to the queue yet (on the dock, being put away), plus what's on order.
- **Ordering:** when the position is at or below `reorder_point`, the source orders `order_quantity` parts at a time, as many orders as it takes to get above the reorder point. With `order_up_to`, it orders enough to bring the position up to that level.
- **When it checks:** every time a part leaves the queue, or with `review_every`, at that interval from time 0.
- **Deliveries** come after the `lead_time`, all at once, like a group arrival. With a `schedule`, a delivery that comes off shift waits for the next shift.
- **`starts_with`** on the queue puts parts in it at time 0: `150`, or `{ pallet: 150 }` when more than one part type travels on it.

See [Stock and restocking](../guides/restocking.md) for a complete model and how to read it.

## Results

| Result | |
|---|---|
| *blocked* | With `when_blocked: wait`: the share of time the source waited for room. |
| *held back* | With `when_blocked: wait`, for a time between arrivals or `arrivals_per_hour`: the parts that would have arrived while it waited (and was on shift), at its rate (times each day's `day_factor`), over the time measured. An expected number, worked out from the rate rather than drawn, so the model's randomness doesn't change; it says how much demand the full connection turned away without anyone leaving. A source that stands for an endless supply (wheels fed as fast as the line takes them) is blocked by design, so its count is large and means nothing. |
| *lost* | With `when_blocked: drop`: the share of parts dropped. |
| *orders placed*, *on order* | When restocking: how many orders, and the mean parts ordered and not yet delivered. The queue reports *empty*, the share of time it was out of stock. |
| *cost* | With `cost`. |

The time parts spend in the model is reported where they leave, at the [sinks](sinks.md).

## Examples

A clinic's door, busier at midday, on weekdays only:

```yaml
sources:
  door:
    creates: { appointment: 0.6, walk_in: 0.4 }
    arrivals_per_hour: { "08:00-12:00": 12, "12:00-14:00": 20, "14:00-18:00": 10 }
    schedule: weekdays
```

A truck of 20 to 30 pallets every four hours, unloaded as there's room on the dock:

```yaml
sources:
  trucks: { creates: pallet, interarrival: "exponential(4 h)", group: { min: 20, max: 30 } }
```

## Notes and limits

- **A rate that changes within the day** is `arrivals_per_hour`; one that also changes between days of the week reads its rates from a file, a column for each weekday. A rate that changes with the day of the month (a payday peak) or the month multiplies the rates by a `day_factor`.
- **Correlated arrivals** (one order bringing others) aren't modeled; replay real arrival times instead.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Create |
| [Simio](../why/simio.md) | Source |
| [FlexSim](../why/flexsim.md) | Source |
| [AnyLogic](../why/anylogic.md) | Source |
| [Plant Simulation](../why/plant-simulation.md) | Source |
