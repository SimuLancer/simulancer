# Measures (`measures`)

Results of your own, besides the built-in ones: how long parts take between two points, how many go through an object, how many are in some objects together, or a formula's value for each part.

Results of the model's own, besides the built-in ones. Each has a name and is one of four kinds:

```yaml
measures:
  cut_to_pack: { from: cutting, to: packing }            # the time between two points
  frames_to_pack: { from: cutting, to: packing, of: frame }
  reworked: { count: shipping, when: "rework >= 1" }     # parts through an object
  press_area: { level: [press_in, press, press_out] }    # parts in some objects together
  lateness: { record: "now - due", at: shipping }       # a formula for each part
```

- **The time between two points** (`from`, `to`): from when a part enters `from` (is made, for a source) until it next leaves `to` (reaches it, for a sink). Each part's clock starts the first time it enters `from` and stops when it leaves `to`, so a rework loop inside the stretch counts, and a part that goes around the whole stretch again is measured again. Parts that never reach `to` (scrapped, routed elsewhere, still in the system at the end) aren't measured. Reports *time*, the mean over the parts measured.
- **Parts through an object** (`count`): parts that leave a source, server, conveyor, queue or transport, or reach a sink. Reports *throughput*, per the model's `throughput_per` like every throughput.
- **Parts in some objects together** (`level`): servers, conveyors, queues and transports, one or a list. Reports *mean parts*: the average number in all of them at once, over time. A server holds the parts in its slots (busy or blocked) and those collected for a batch or kit.
- **A formula for each part** (`record`, `at`): the value of a formula, worked out for each part as it leaves `at` (reaches it, for a sink), like a part's lateness at shipping (`now - due`, negative when it's early) or how many times it was reworked (`rework`). The formula uses the part's attributes, the model's variables and `now`, like [`sets`](attributes.md), and can't draw at random. Reports the *mean*, *minimum* and *maximum* of the values, a time with its unit when the formula is a time, and a plain number otherwise. Arena's Record (an expression) and Simio's tally statistics.
- **`of`** (a part type, or a list) and **`when`** (a condition, like routes' `when`) pick which parts count, for every kind but `level`. They're checked when the part is counted: as it leaves `to`, or the object it's counted or recorded at. `when` can't draw at random.

A split part's pieces keep its clocks, and each is measured. An assembled part keeps the clocks of the component whose clock it keeps (see [Batches and assembly](../models.md#batches-and-assembly)), as it does its attributes. After the warm-up, a part is measured when it gets to `to`, even if its clock started before: the same rule as time in system.

A measure's name can't be an object's name, since results name both the same way: `{ object: reworked, measure: throughput }` in [`expect`](../models.md#expected-results-expect), [`observed`](../models.md#observed-values-observed) and a project's key results. Measures are always reported (`outputs.summary` doesn't list them), in the report's *The model's measures* section and in the result files with `object_type` `measure`. Measuring never changes what happens: the other results are the same with or without them. A model can have at most 8 measures of the time between two points. On the Modeling page they're under *Definitions*, *Measures*.
