# In SimuLancer

Everything in this model's logic is written in the model file, `model.yaml`, with no scripts. On the Modeling page, attributes, variables, tables and measures are under *Definitions*; `sets` and routing are in each object's *Attributes* (or *Sets and signals*) and *Flow* sections.

## Attributes: what each board carries

- **[`length`](model:attributes.length)** is a plain number (metres), drawn as each board arrives: `uniform(0.5, 4)`. A distribution in a formula draws a new value each time, so every board gets its own.
- **[`arrived`](model:attributes.arrived)** is a time, set to `now` on arrival. SimuLancer measures time in system on its own; this attribute is here so a formula can use it ([`flow_factor`](model:measures.flow_factor)).
- **The wood** is the board's part type, `oak` (40%) or `pine` (60%), chosen by [the source](model:sources.boards)'s mix. A part type is fixed for the part's life; formulas test it with `type == oak`, and tables can be found by it.

They're set by the source's `sets`, applied in the order written:

```yaml
sets: { length: "uniform(0.5, 4)", arrived: "now", open: "open + 1" }
```

## A variable counted at the sink: `open`

[`open`](model:variables.open) is the number of boards in the shop. The source adds one as each board arrives (the `sets` above), and [the stack](model:sinks.stack) takes one off as each board reaches it: `sets: { open: "open - 1" }`. A sink can set only variables, since the part ends there.

[`limit`](model:variables.limit) is a variable no object changes: a number formulas read, which is the [first decision](model:decisions.limit) on the Simulation page. A variable's starting value can be a decision like any number in the model.

Each variable is a result too: its mean over time and its highest value, in the report's measures.

## A table: cutting times by wood

[`woods`](model:tables.woods) reads `data/woods.csv`:

```text
wood,saw [min],bench [min]
oak,6,9
pine,4,6
```

`key: wood` names the column with the part types, and the units in brackets make both columns times. The table is used two ways:

- **As a process time:** `process_time: woods.saw` on [the main saw](model:servers.saw) and `woods.bench` on [the bench saw](model:servers.bench) mean a time per part type, read from the file.
- **In a formula:** `woods.saw` is the board's own row's value, a time, so `(now - arrived) / woods.saw` is a plain number.

A table is read once, when the model loads, and a run keeps a copy of the file. The [second decision](model:decisions.oak_blade) swaps the file for `data/woods-new-blade.csv`, where oak takes 5 minutes on the main saw: that's how a value in a table becomes a decision.

## Routing by condition

[The source](model:sources.boards) sends each board out by the first route whose condition holds:

```yaml
output:
  rule: by_condition
  routes:
    - { when: "open > limit and length <= 2", to: to_bench }
    - { to: to_saw }
```

The condition reads a variable (`open`), a variable that is a decision (`limit`) and an attribute (`length`). It's checked as the board is ready to leave, after the source's `sets`, so `open` already counts the new board. The last route has no condition: it takes every other board, so no board is left without a way out.

## Two measures of formulas

- **[`flow_factor`](model:measures.flow_factor)**, `record: "(now - arrived) / woods.saw"` at the stack: a value per board, worked out as it arrives at the stack. 1 means the board never waited and was cut on the main saw. Reports the mean, minimum and maximum over boards.
- **[`over_limit`](model:measures.over_limit)**, `track: "open > limit"`: a condition followed over time, 1 while it holds and 0 otherwise, so its mean is the share of the time short boards are sent to the bench.
- **[`long_boards`](model:measures.long_boards)**, `count: stack, when: "length > 2"`: a count of the boards that reach the stack, picked by a condition on an attribute. Its throughput is the long boards cut per hour.

## Formulas: where they go

One formula language is used everywhere: numbers, times with units (`4 h`), attributes, variables, `now`, a table's column, `+ - * /`, comparisons (`<`, `<=`, `>`, `>=`, `==`, `!=`), `and`, `or`, `not`, `type == oak`, and distributions. Units are checked: a time plus a plain number is an error at its line, and a time divided by a time is a plain number.

| Where | Reads | Can draw at random |
|---|---|---|
| `sets` on a source or server | attributes, variables, tables, `now` | yes |
| `sets` on a sink | the same, but sets only variables | yes |
| a routing condition (`by_condition`) | attributes, variables, tables, `type`, `now` | yes, a new draw each time |
| a queue's `order` (`lowest`, `highest`) | attributes, variables, tables, `type`, `now` | no |
| a measure's `record` and `when` | attributes, variables, tables, `now` | no |
| a measure's `track` | variables, `name.parts` | no |
| a held queue's `until` | variables | no |

## What's refused, and why

The model is checked before it runs, and a formula in the wrong place is an error at its line, not a silent surprise. The refusals all come from when the formula is worked out:

- **No random draws in measures** (`record`, `when`, `track`). Measuring never changes what happens: the other results are the same with or without a measure, so a measure can be added to a study without moving its numbers. A draw in a measure would either use the model's random numbers, and change what happens after it, or report a value that is not about the run at all. The message says so: "`record` can't draw at random, since measuring never changes what happens".
- **No random draws in a queue's `order`.** A part's place in line is worked out once, as it joins. A draw there would be an order picked at random, made once, which is better written as an attribute set before the queue: `sets: { luck: "uniform(0, 1)" }`, then `order: { lowest: luck }`. Then the draw is in the model's logic, where it belongs, and it's in the event log.
- **`track` can't read a part's attributes, its type or table values,** and can't read `now`. It's followed over time, between events, when what it reads changes: at those moments there is no "the part" to read, and `now` would change between them without any event.
- **A held queue's `until` reads only variables,** for the same reason: it's checked when a variable changes, so `now` or a draw would never be looked at again.
- **A process time is a time or a distribution, or one per part type** (from a table by part type, as here). It isn't a formula, so it can't read an attribute such as `length`, and a table found by an attribute can't be a process time. That's why the cutting times here depend on the wood, not on the length.

A draw can still be used in several places: set it into an attribute first, then read the attribute. The *Assembly line* template does this for its test outcome.

Next: [experiments with the threshold and the table](experiments.md).
