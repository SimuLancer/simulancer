# Variables (`variables`)

Numbers the whole model shares, like the parts inside an area or whether a line is on. Sources, servers and sinks change them with `sets`; formulas and held queues read them.

```yaml
variables:
  inside: 0          # parts between the gate and shipping
  limit: 5           # a cap, which can be a decision
servers:
  door:
    process_time: "0 s"
    sets: { inside: "inside + 1" }
sinks:
  shipping: { sets: { inside: "inside - 1" } }
```

Variables are numbers the whole model shares, where attributes belong to each part: counters, flags, a limit. Arena calls them variables, Simio state variables.

- **Declared once,** with a starting value (a plain number), which every replication starts from. Its starting value can be a decision on the Simulation page, like any number in the model.
- **Changed by `sets`,** written like an attribute's: on a source (each new part), a server (when a part's processing finishes) or a sink (as each part arrives; sinks set only variables). The formula can read the part's attributes, other variables and `now`.
- **Read by formulas** anywhere attributes are: routing conditions (`by_condition`), other `sets`, a measure's `when`, and a [held queue's](../objects/queues.md#holding-parts-hold) condition.
- **Names** follow the attributes' rules, and a variable can't share its name with an attribute.
- **Results:** each variable's mean over time and its highest value (`variable` rows: *mean*, *maximum*), over the measured period.
