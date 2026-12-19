# Conveyors

A belt, roller or chain conveyor between two objects: parts travel along it at its speed, and it holds as many as fit at its spacing. Use one when the travel time and the room along the way matter. When only the time matters (a walk, a pipe, a road with room for all), give it a `travel_time` instead. When neither does, a [queue](queues.md) is simpler; when vehicles carry the parts, use a [transport](../definitions/vehicles.md).

## Declaring it

=== "Modeling page"

    1. Drag from the dot on the right edge of an object to the next one, and choose **Conveyor**.
    2. Its *Length* follows the drawing: drag an object and the conveyor stretches with it. Give its *Speed* and the *Spacing between parts*.

    [![The two-cells template's conveyor into mill A: 9.3 m at 0.5 m/s, a part every 0.5 m](../images/objects/conveyors.webp)](../images/objects/conveyors.webp)

=== "YAML"

    ```yaml
    conveyors:
      c1: { from: arrivals, to: mill, length: "12 m", speed: "0.5 m/s", spacing: "0.5 m" }
    ```

    With only a travel time, and what it costs:

    ```yaml
    conveyors:
      walk: { from: reception, to: lab, travel_time: "3 min", cost: { per_part_hour: 12 } }
    ```

    The drawn path is in the [layout file](../models.md#layout-files), apart from the model.

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/):

    ```python
    from simulancer import Model

    line = Model("line.yaml")
    line.set("conveyors.c1.speed", "0.8 m/s")
    line.set("conveyors.c1.type", "non_accumulating")
    ```

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `from` | a source or server | required | Where parts get on. |
| `to` | a server or sink | required | Where they get off. |
| `length` | a length (`"12 m"`) | required, or `travel_time` | How long it is. |
| `speed` | a speed (`"0.5 m/s"`) | required, or `travel_time` | How fast parts travel. |
| `spacing` | a length | required, or `travel_time` | The room each part takes. |
| `travel_time` | a time (`"3 min"`) | none | Instead of the three above: parts take this long, any number at once. On the Modeling page, *Only a travel time instead*. |
| `type` | `accumulating` or `non_accumulating` | `accumulating` | Whether parts close up when the end is blocked, or the whole belt stops. Not with `travel_time`. |
| `cost` | `per_hour`, `per_part_hour` | none | Running it, per hour; and each part on it, per hour. See [Costs](../models.md#costs). |

## How it works

- **Travel:** a part takes `length / speed` to reach the end, if nothing stops it.
- **Capacity:** a conveyor holds `floor(length / spacing)` parts. When it's full, the object feeding it is blocked.
- **Only a travel time** (Arena's Route, Simio's TimePath with no capacity): every part takes `travel_time`, however many are on it, and parts never block the object feeding it. Those that can't get off wait at the end, as on an accumulating belt.
- **Accumulating** (the default): parts queue up at the end when the next object can't take them, closing the gaps between them.
- **Non-accumulating:** the whole belt stops while the part at its end can't leave, and starts again, all parts together, when it does.
    - The gaps between parts stay while it's stopped.
    - Parts can still be put on at its entrance (they wait there), one spacing behind the last.
    - Use it for chain and slat conveyors, and lines where parts must keep their pitch.

## Results

| Result | |
|---|---|
| *mean parts*, *max parts* | Parts on it. |
| *full* | The share of time it held all it can. |
| *throughput* | Parts that got off, per `throughput_per`. |

A conveyor's travel time is part of each sink's *travel time*, once a server is marked [`value_added`](servers.md#how-it-works). With a `cost`, it has a *cost* too; its `per_part_hour` is charged to each part, as travel cost for the trip and waiting cost for the time stopped at the end.

## Examples

A 30 m accumulating belt that holds 60 parts, between a press and packing:

```yaml
conveyors:
  to_pack: { from: press, to: pack, length: "30 m", speed: "0.4 m/s", spacing: "0.5 m" }
```

## Notes and limits

- **No decision points, photo eyes, merges or transfers:** a conveyor goes from one object to one other. Merging happens at the object it feeds, with its [input rule](routing.md).
- **No slugs or zones:** an accumulating conveyor closes every gap; parts can't be released in groups.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Conveyor |
| [Simio](../why/simio.md) | Conveyor, Path |
| [FlexSim](../why/flexsim.md) | Conveyor |
| [AnyLogic](../why/anylogic.md) | Conveyor |
| [Plant Simulation](../why/plant-simulation.md) | Line |
