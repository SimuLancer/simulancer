# Sinks

Where parts leave the model: shipping, the exit door, scrap. Sinks are where the results about the whole journey are: how many parts got out per hour, and how long they spent in the model.

## Declaring it

=== "Modeling page"

    Drag **Sink** from *Components*, in the bar on the left, onto the diagram, and connect what leaves into it. Once the model has [variables](../definitions/variables.md), or queues that wait for a signal, the sink can set them and send signals as each part arrives; otherwise there's nothing to set.

    [![The washing machine template's scrap bin](../images/objects/sinks.webp)](../images/objects/sinks.webp)

=== "YAML"

    ```yaml
    sinks:
      shipping: {}
      scrap: { sets: { scrapped: "scrapped + 1" }, signals: refill }
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/), add one (`add`, from the package's 0.2.0) and read its results:

    ```python
    from simulancer import Model

    line = Model("line.yaml")
    line.add("sinks.scrap", {})
    results = line.run()
    results.mean("shipping", "throughput")
    ```

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `sets` | variable → formula | | [Variables](../definitions/variables.md) set as each part arrives. |
| `signals` | signal names | | [Signals](queues.md#holding-parts-hold) sent as each part arrives. |

## How it works

- **Every part must be able to reach a sink,** and every server must be reachable from a source. `validate` says which isn't.
- **Results count after the warm-up:** throughput and time in system include only parts that arrive at the sink after it.

## Results

| Result | |
|---|---|
| *throughput* | Parts that arrived, per `throughput_per` (an hour by default, or a schedule's working hour). |
| *time in system* | From when the part came in (its earliest component, for an assembly) to here. |
| *throughput of*, *time in system of* each part type | When several types arrive there. |
| *value-added time*, *other processing time*, *travel time*, *waiting time*, *value-added share* | Once a server is marked [`value_added`](servers.md#how-it-works). |
| *value-added cost*, *other processing cost*, *travel cost*, *waiting cost* | Each part's cost, split, with costs and `value_added`: see [Costs](../models.md#costs). |

## Examples

A scrap bin that counts what's thrown away and asks for a refill each time:

```yaml
variables:
  scrapped: 0
sinks:
  scrap: { sets: { scrapped: "scrapped + 1" }, signals: refill }
```

## Notes and limits

- **Parts leave for good:** a part that comes back later is a new part from a source.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Dispose |
| [Simio](../why/simio.md) | Sink |
| [FlexSim](../why/flexsim.md) | Sink |
| [AnyLogic](../why/anylogic.md) | Sink |
| [Plant Simulation](../why/plant-simulation.md) | Drain |
