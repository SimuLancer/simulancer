# Batches and assembly

Two kinds of [server](servers.md) that don't take parts one by one. A **batch** server works on several parts together, like an oven, a washer or a curing rack. An **assembly** server collects a kit of parts and turns it into one new part, like a frame and two wheels into a bike, or an order and its cartons into a shipment.

## Declaring them

=== "Modeling page"

    1. Add a server (drag **Server** from *Components*).
    2. In its *Process* section, *Works on* is **In batches** or **Assembles kits into a new part**.
    3. A batch asks for its *Batch size*. An assembly asks for its *Kit* (how many of each part type), what it *Makes*, and which component's clock the new part keeps (*Time the new part from*).

    [![The bike template's assembly: a frame and two wheels make a bike](../images/objects/batches.webp)](../images/objects/batches.webp)

=== "YAML"

    ```yaml
    servers:
      oven:
        batch: 8                            # processes 8 parts together
        max_wait: "30 min"                  # or starts with what it has after 30 min
        process_time: "20 min"
      assembly:
        assembles: { frame: 1, wheel: 2 }   # a kit
        makes: bike                         # the part type a kit becomes
        process_time: "5 min"
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/):

    ```python
    from simulancer import Model

    line = Model("bike-assembly.yaml")
    line.set("servers.oven.batch", 12)
    line.set("servers.assembly.capacity", 6)
    ```

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `batch` | a whole number | | Parts processed together. |
| `max_wait` | a time | | A batch that isn't full starts anyway once its first part has waited this long. Without it, a batch waits until it's full. |
| `min_batch` | a whole number, 1 to `batch` | 1 | With `max_wait`, the fewest parts a batch starts with: after the longest wait it starts as soon as it has these many. |
| `assembles` | part type → count, or `group` | | The kit an assembly collects. A count is a whole number, or a formula over the attributes of the part in `keeps_clock_of` (`carton: cartons`). `group`: the parts one split made, back together. |
| `makes` | a [part type](../definitions/part-types.md) | required with `assembles` | What a complete kit becomes. |
| `keeps_clock_of` | a part type in the kit (any type with `group`) | the earliest component | Whose arrival the new part's time in system counts from. |
| `capacity` | a whole number | one batch, or one kit | Parts in process at once: 16 with `batch: 8` processes two batches. |
| `process_time` | one time or distribution | required | One time for the whole batch or kit, not one per part type. |

Everything else a server takes (failures, schedules, resources, costs) works the same.

## How it works

- **Batches:**
    - A batch server collects parts from its inputs until the batch is full, then processes them all at once, with one process time and one set of resource units.
    - The parts then leave one by one.
    - A partial batch waits until it's full, or, with `max_wait`, until its first part has waited that long (and it has `min_batch` parts), whichever comes first: an oven that leaves every 30 minutes with what it has, or sooner when it's full. If the server is still busy with the last batch then, the new one starts as soon as there's room, with whatever has come in meanwhile, up to a full batch.
    - A batch that starts with fewer parts takes the same process time, and the `takes` units of only the parts it has.
- **Kits:**
    - An assembly server collects one kit at a time. It takes a waiting part only if the kit still needs its type; other parts wait on their way in.
    - A complete kit becomes one new part of the `makes` type and is processed like any part.
    - Its time in system counts from its earliest component, or with `keeps_clock_of: order`, from its earliest component of that type: an order picked from stock is timed from when the order came in, not from when the stock arrived.
    - **A count from the order:** `assembles: { order: 1, carton: cartons }` takes as many cartons as the order's `cartons` attribute says. A count can be any [formula](../definitions/attributes.md) that gives a plain number (`"cartons * 2"`, a [table](../definitions/data-files.md#tables-tables) looked up by the order's attribute), and reads the part named in `keeps_clock_of`, which the kit takes exactly one of. The kit takes that part first, works its counts out then (rounded, none when below zero), and then takes the rest. An order that asks for none is a kit on its own.
- **Groups back together (`assembles: group`):**
    - A server that [splits](servers.md#how-it-works) a part into several types (`splits_into: { passenger: 1, bag: "discrete(0: 30%, 1: 50%, 2: 20%)" }`) makes one group of them: a passenger and their bags. They can take different ways (by type, say), and an assembly with `assembles: group` brings them back together.
    - It waits until every part of one group is waiting in its inputs, then takes them all, past the parts ahead of them: the group that came in first goes first, so a passenger without bags doesn't wait behind one whose bags are still in the X-ray. The kit is however many parts the split made, of any type.
    - Its inputs are queues without a `hold`, and it needs no `input` rule. A part that wasn't split is a group of its own and goes through alone. A group never complete (a part of it lost or sent elsewhere) waits for good.
- **Collecting** happens while the server is up, even if all its slots are busy. A batch or kit starts when there are enough free slots and resource units.
- **Checks for assemblies:** every part type that can reach the server must be in the kit (any type, for a group), and every type in the kit must be able to reach it. Routing after the server sees only the `makes` type.
- **Costs:** a batch's slot and units are shared by its parts; an assembled part costs what its components did.

## Results

The same as any [server](servers.md#results). A batch server's *busy* is the share of time its batches are in process, and a failure counting parts counts a batch or a kit once.

## Examples

A washer that takes up to 6 baskets at once, one batch at a time:

```yaml
servers:
  washer: { batch: 6, process_time: "uniform(25 min, 35 min)" }
```

An order picked from stock: the order and two cartons become a shipment, timed from when the order came in:

```yaml
servers:
  pick:
    assembles: { order: 1, carton: 2 }
    makes: shipment
    keeps_clock_of: order
    capacity: 5
    process_time: "exponential(4 min)"
    input: { rule: first_come }        # orders and cartons come in on two ways
```

Orders of different sizes: each order says how many cartons it takes, from 1 to 5:

```yaml
attributes:
  cartons: { default: 1 }
sources:
  orders: { creates: order, interarrival: "exponential(10 min)", sets: { cartons: "floor(uniform(1, 6))" } }
servers:
  pick:
    assembles: { order: 1, carton: cartons }
    makes: shipment
    keeps_clock_of: order
    process_time: "1 min + cartons * 30 s"
    input: { rule: first_come }
```

A passenger and their bags go separate ways at security and meet again at reclaim:

```yaml
servers:
  checkpoint:
    process_time: "20 s"
    splits_into: { passenger: 1, bag: "discrete(0: 30%, 1: 50%, 2: 20%)" }
    output: { rule: by_type, routes: { passenger: to_scanner, bag: to_xray } }
  reclaim:
    assembles: group
    makes: traveler
    keeps_clock_of: passenger
    process_time: "30 s"
```

## Notes and limits

- **The longest wait counts from the first part collected,** not from a clock: "every hour on the hour" is still a [held queue](queues.md) released by a timer, as the bike template's timetable does.
- **A group is one split's parts:** an assembly can't wait for the parts of two splits in a row (split a pallet into boxes, each box into items, and bring back the pallet), only those of the last.
- **One kit per assembly:** a server makes one part type. Different products need a server each, or [routing by type](routing.md) to them.

**In other tools:**

| Tool | Batches | Kits |
|---|---|---|
| [Arena](../why/arena.md) | Batch (temporary) and Separate | Batch (permanent) |
| [Simio](../why/simio.md) | Combiner and Separator | Combiner |
| [FlexSim](../why/flexsim.md) | Combiner (batch) | Combiner (join, pack) |
| [AnyLogic](../why/anylogic.md) | Batch, Unbatch | Combine, Assembler |
| [Plant Simulation](../why/plant-simulation.md) | A station taking several MUs | AssemblyStation |
