# Measures (`measures`)

Results of your own, besides the built-in ones: how long parts take between two points, how many go through an object, how many are in some objects together, or a formula's value for each part.

Results of the model's own, besides the built-in ones. Each has a name and is one of five kinds:

```yaml
measures:
  cut_to_pack: { from: cutting, to: packing }            # the time between two points
  to_a_lane: { from: entrance, to: [lane_1, lane_2] }    # ...until the first of several
  frames_to_pack: { from: cutting, to: packing, of: frame }
  reworked: { count: shipping, when: "rework >= 1" }     # parts through an object
  seen: { count: [discharged, admitted] }                # ...or through any of several
  press_area: { level: [press_in, press, press_out] }    # parts in some objects together
  lateness: { record: "now - due", at: shipping }       # a formula for each part
  backlog: { track: "line_a.parts + line_b.parts" }      # a formula over time
  starved: { track: "press_in.parts == 0" }              # the share of the time it holds
```

- **The time between two points** (`from`, `to`): from when a part enters `from` (is made, for a source) until it next leaves `to` (reaches it, for a sink). Each part's clock starts the first time it enters `from` and stops when it leaves `to`, so a rework loop inside the stretch counts, and a part that goes around the whole stretch again is measured again. Parts that never reach `to` (scrapped, routed elsewhere, still in the system at the end) aren't measured. `to` may be a list: the clock stops at the first of them the part leaves, like a wait that ends at whichever lane takes the passenger. Reports *time*, the mean over the parts measured.
- **Parts through an object** (`count`): parts that leave a source, server, conveyor, queue or transport, or reach a sink. A list counts parts through any of them, added up: patients seen over two sinks, `count: [discharged, admitted]`. A part that goes through two of them counts twice. Reports *throughput*, per the model's `throughput_per` like every throughput.
- **Parts in some objects together** (`level`): servers, conveyors, queues and transports, one or a list. Reports *mean parts*: the average number in all of them at once, over time. A server holds the parts in its slots (busy or blocked) and those collected for a batch or kit.
- **A formula for each part** (`record`, `at`): the value of a formula, worked out for each part as it leaves `at` (reaches it, for a sink), like a part's lateness at shipping (`now - due`, negative when it's early) or how many times it was reworked (`rework`). The formula uses the part's attributes, the model's variables and `now`, like [`sets`](attributes.md), and can't draw at random. Reports the *mean*, *minimum* and *maximum* of the values, a time with its unit when the formula is a time, and a plain number otherwise. Arena's Record (an expression) and Simio's tally statistics.
- **A formula over time** (`track`): the value of a formula followed over the run, as what it reads changes. It reads the model's [variables](variables.md) and the objects' state: the parts in servers and connections, as `name.parts` (the parts in a server's slots, busy or blocked, and those collected for a batch or kit, as for `level`), and a server's or resource's `busy`, `free` and `capacity` and a server's `down` (see [formulas](../format.md#formulas)). Reports its *mean* over time, its *minimum* and its *maximum*, and the report's *Over time* chart draws its path over the whole run. A condition (`press_in.parts == 0`, `wip > 20`) is 1 while it holds and 0 otherwise, so its mean is the share of the time it holds. It can't read a part's attributes or `now`, and can't draw at random. Where it's undefined after the warm-up, like a division by zero (`q.parts / mill.parts` while the mill is empty), the replication's mean is left out, and the run ends with a warning saying when it first happened. Arena's time-persistent Statistic and Simio's state statistics.

  ![A formula over time on the Modeling page: the share of the time anyone waits for a teller](../images/track-measure.webp)
- **`of`** (a part type, or a list) and **`when`** (a condition, like routes' `when`) pick which parts count, for every kind but `level` and `track`. They're checked when the part is counted: as it leaves `to`, or the object it's counted or recorded at. `when` can't draw at random.

A split part's pieces keep its clocks, and each is measured. An assembled part keeps the clocks of the component whose clock it keeps (see [Batches and assembly](../objects/batches.md)), as it does its attributes. After the warm-up, a part is measured when it gets to `to`, even if its clock started before: the same rule as time in system.

A measure's name can't be an object's name, since results name both the same way: `{ object: reworked, measure: throughput }` in [`expect`](../models.md#expected-results-expect), [`observed`](../models.md#observed-values-observed) and a project's key results. Measures are always reported (`outputs.summary` doesn't list them), in the report's *The model's measures* section and in the result files with `object_type` `measure`. Measuring never changes what happens: the other results are the same with or without them. A model can have at most 8 measures of the time between two points. On the Modeling page they're under *Definitions*, *Measures*.
