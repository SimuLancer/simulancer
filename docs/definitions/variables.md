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
- **Read by distributions,** where a number goes: `interarrival: "exponential(gap min)"` with `gap: 4` is `exponential(4 min)`, `process_time: "gap min"` is 4 minutes, and `"gap min + exponential(1 min)"` adds them to each draw. Without a unit, the number is in the model's default time unit. The distribution takes the variable's starting value when the model loads, so a number decision on the variable reaches every distribution that reads it (the mean time between arrivals, a process time shared by several machines). A variable some `sets` changes can't be read this way, since the distribution wouldn't follow it: that's an error naming the object. Not inside `empirical` and `discrete`.
- **Read by the model's plain numbers:** a capacity, a count, a batch, a share. See [below](#numbers-that-follow-a-variable).
- **Names** follow the attributes' rules, and a variable can't share its name with an attribute.
- **Results:** each variable's mean over time and its highest value (`variable` rows: *mean*, *maximum*), over the measured period. The report's *Over time* chart draws its path over the whole run, warm-up included.

## Numbers that follow a variable

A plain number of the model can be a formula over the variables. Here an inspection area has some lanes open in the morning and at the peak, and each open lane needs its people:

```yaml
variables:
  peak_lanes: 4
  people_per_lane: 2
servers:
  inspect:
    capacity: { "06:00-09:00": 2, "09:00-14:00": peak_lanes }
resources:
  inspectors:
    capacity: { "06:00-09:00": "2 * people_per_lane", "09:00-14:00": "peak_lanes * people_per_lane" }
```

**This is how decisions combine.** Two decisions can't change the same number, but each can change its own variable, and the numbers that read both follow: with a decision on `variables.peak_lanes` and another on `variables.people_per_lane`, the inspectors on duty are right for every combination, without listing them.

- **Where:** capacities (each period's too), `count` and `carries` of vehicles, `needs` and `takes`, `batch` and `min_batch`, a queue's or a transport's `capacity`, `group`, `splits_into`, reorder points and order quantities, `up_to`, `units` of a part type, shares in `creates`, `weights`, `arrivals_per_hour`, `cost` rates, `energy_price`, and the values of a [table written in the model](data-files.md#values-written-in-the-model).
- **What:** numbers, variables, `+ - * /`, `if`, `min`, `max`, `floor` and `mod`, as in any [formula](../format.md#formulas): `"if(night_shift == 1, 2, 4)"`.
- **When the model loads,** from the variables' starting values, once. A variable that some `sets` changes can't be read this way, as in distributions. A number that has to be whole, like a capacity, is an error when it isn't (`lanes * 1.5` with 3 lanes): use `floor(...)` to round.
- **Not in `experiment`:** every scenario runs the same one.
- Lengths, speeds and other values with a unit are written out; times read a variable as [distributions](distributions.md) do (`"gap min"`).
- **On the Modeling page,** type the formula where the number goes; the field suggests the variables it can read.
