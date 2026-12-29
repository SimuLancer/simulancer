# Routing and merging

How parts choose a way out of an object with several, and how a server chooses among the parts waiting on its ways in. Objects connect with [conveyors](conveyors.md), [queues](queues.md) and [transports](../definitions/vehicles.md) (together, *connections*). Several outgoing connections need an `output` rule, and several incoming ones need an `input` rule: there are no hidden defaults.

## Declaring it

=== "Modeling page"

    Select the object and open its *Flow* section:
    - *Sends parts to* (the `output` rule) appears with two or more ways out, with the weights, routes or conditions the rule needs;
    - *Takes parts from* (the `input` rule) appears on a server with two or more ways in.

    [![The two-cells template's inspection: takes parts from both mills first come, first served](../images/objects/routing.webp)](../images/objects/routing.webp)

=== "YAML"

    ```yaml
    servers:
      inspect:
        process_time: "uniform(30 s, 50 s)"
        input: { rule: first_come }
        output: { rule: probability, weights: { c_ship: 0.9, c_rework: 0.1 } }
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/):

    ```python
    from simulancer import Model

    cells = Model("two-cells.yaml")
    cells.set("servers.inspect.output.weights", {"c_ship": 0.95, "c_rework": 0.05})
    cells.set("sources.arrivals.output", {"rule": "shortest_queue"})
    ```

## Output rules

| `output` rule | Parts go to |
|---|---|
| `probability` | a connection drawn at random, with `weights` adding up to 1 |
| `round_robin` | each connection in turn |
| `first_available` | the first connection, in order, with room; a server that's closed or down is skipped |
| `shortest_queue` | the connection holding the fewest parts, among those with room; a server that's closed or down is skipped |
| `by_type` | the connection given for the part's type: `routes: { frame: c_paint, wheel: c_ship }` |
| `by_condition` | the first route whose condition holds |

- **Waiting:** with `probability`, `round_robin`, `by_type` and `by_condition`, a part waits for its connection. With `first_available` and `shortest_queue`, it takes whichever gets room first.
- **Closed or down:** `first_available` and `shortest_queue` skip a connection to a server that's off shift, has no capacity at this time of day, or has failed, while another leads to one that works. If none does, any will do, and the part waits there for the server.
- **Only some ways for some parts:** `first_available` and `shortest_queue` take `routes`, every outgoing connection once, in order, each with an optional `when`. A part chooses among the routes whose condition holds; at least one has none, so every part has a way out. The conditions are checked each time the part tries, so they can't draw at random.

    ```yaml
    output:
      rule: shortest_queue
      routes:
        - { to: express, when: "items <= 10" }   # 10 items or fewer
        - { to: lane_1 }
        - { to: lane_2 }
    ```

- **What `shortest_queue` counts:** the parts on each connection. With `count: with_server`, also those at the server it leads to, waiting there or in service, so a lane with a customer at the till counts one more than an empty one. `count: with_server` works with or without `routes`.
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

    Conditions are [formulas](../definitions/attributes.md) that compare (`<`, `<=`, `>`, `>=`, `==`, `!=`) and combine (`and`, `or`, `not`, parentheses), and can test the part's type: `type == frame`. They read the clock (`time_of_day >= 08:00`) and the objects' state now: `lane_1.parts < 6` (parts waiting in a queue), `till_2.capacity > 0` (a lane that's open), `atm.down` (a machine that's failed). They're checked when the part is ready to leave, after the server's `sets`. A draw in a condition (`uniform(0, 1) < 0.1`) is new for each part; to use one draw in several routes, set it into an attribute first, as the assembly-line template does.

    A condition that tests only the type (`type == loan`, `type != cash`, or such tests joined by `and`/`or`) also tells the model which types go where: with `- { when: "type == loan", to: c_advisor }` and then `- { to: c_teller }`, the teller never sees a loan, so it needs a process time only for the other types. A condition that tests anything else might send any type either way.

## Input rules

| `input` rule | The server takes |
|---|---|
| `first_come` | the part that reached the end of its connection first |
| `priority` | from the first connection in `order: [c_rework, c_new]` that has a part waiting |
| `round_robin` | from each connection in turn, skipping empty ones |
| `lowest` | the waiting part with the lowest value of an attribute: `{ rule: lowest, by: due }` (ties: the one that got there first) |
| `highest` | the waiting part with the highest value: `{ rule: highest, by: value }` |

Rules name connections, whether conveyors, queues or transports.

## Results

Routing has no results of its own: each connection reports its *throughput*, so the split shows there.

## Examples

Rework that goes back to the start, scrapped after two tries:

```yaml
servers:
  test:
    process_time: "2 min"
    sets: { rework: "rework + 1" }
    output:
      rule: by_condition
      routes:
        - { when: "rework > 2", to: q_scrap }
        - { when: "uniform(0, 1) < 0.1", to: c_rework }
        - { to: c_pack }
```

See [Rework and scrap](../guides/rework.md) for the complete model.

Checkouts: an express lane for small baskets, the shortest line counting the shopper at the till:

```yaml
sources:
  shoppers:
    creates: shopper
    interarrival: "exponential(40 s)"
    sets: { items: "floor(uniform(1, 21))" }
    output:
      rule: shortest_queue
      count: with_server
      routes:
        - { to: express, when: "items <= 10" }
        - { to: lane_1 }
        - { to: lane_2 }
```

## Notes and limits

- **No custom dispatching rules** beyond these: a rule that needs more than the part's attributes, the clock and the objects' state isn't possible yet.
- **A part doesn't change lines** once it has joined one (no jockeying), and a queue feeds one server: a server can't call the next part from another server's line.
- **Merging** two ways into one connection happens at the object, not on the connection: a conveyor goes from one object to one other.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Decide |
| [Simio](../why/simio.md) | Selection weights, a destination from a node list |
| [FlexSim](../why/flexsim.md) | Send To Port; pulling from input ports |
| [AnyLogic](../why/anylogic.md) | SelectOutput, SelectOutput5 |
| [Plant Simulation](../why/plant-simulation.md) | FlowControl, exit strategy |
