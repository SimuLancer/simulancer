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
- **Read by distributions,** where a number goes: `interarrival: "exponential(gap min)"` with `gap: 4` is `exponential(4 min)`, and `process_time: "gap min"` is 4 minutes. Without a unit, the number is in the model's default time unit. The distribution takes the variable's starting value when the model loads, so a number decision on the variable reaches every distribution that reads it (the mean time between arrivals, a process time shared by several machines). A variable some `sets` changes can't be read this way, since the distribution wouldn't follow it: that's an error naming the object. Not inside `empirical` and `discrete`.
- **Names** follow the attributes' rules, and a variable can't share its name with an attribute.
- **Results:** each variable's mean over time and its highest value (`variable` rows: *mean*, *maximum*), over the measured period. The report's *Over time* chart draws its path over the whole run, warm-up included.
