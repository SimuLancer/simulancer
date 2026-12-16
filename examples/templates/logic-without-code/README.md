# Logic without code

A model's logic is state and formulas: values each part carries (**attributes**), values the whole model shares (**variables**), data it looks up (**tables**), and conditions that decide with them. This is what Arena users do with Assign, Decide and Variables, written here in the model file with no scripting.

The example is a joinery shop. Boards arrive at random, 12 an hour, each of oak or pine and with its own length. A main saw cuts them. A variable counts the boards in the shop, and when there are more than a set number, short boards (2 m or less) go to a slower bench saw instead of queueing for the main saw. Cutting times come from a table in `data/woods.csv`.

```
                 open <= limit, or a long board
  boards ──┬────────────────────────────────────> saw ────┐
   sets:   │                                              ├──> stack
   length, │                                              │    sets:
   arrived,└────────────────────────────────────> bench ──┘    open - 1
   open + 1      open > limit and length <= 2
```

| Piece | Here | Kind |
|---|---|---|
| [`length`](model:attributes.length), [`arrived`](model:attributes.arrived) | drawn and set as each board arrives | attributes |
| the wood | oak or pine, from [the source](model:sources.boards)'s mix | part type |
| [`open`](model:variables.open) | +1 at the source, -1 at [the stack](model:sinks.stack) | variable |
| [`limit`](model:variables.limit) | the threshold, a decision | variable |
| [`woods`](model:tables.woods) | cutting times by wood, for both saws | table |
| the routing | `open > limit and length <= 2` | condition |
| [`flow_factor`](model:measures.flow_factor) | time in the shop over cutting time, per board | formula per part |
| [`over_limit`](model:measures.over_limit) | `open > limit`, followed over time | formula over time |

## What it shows

In this template's runs (40 replications of 14 days, illustrative times), the limit as built, 4 boards, gives 12.2 minutes in the shop per board. A limit of 1 or 2 gives 9.6: the bench takes short boards once one or two others are in the shop, and never while the shop is empty. A limit of 0, every short board to the bench, is worse again (10.1 minutes), and a high limit loads the main saw: 93% busy and 23 minutes in the shop at a limit of 10. The details are in [Experiments](docs/experiments.md).

## What to try first

On the Simulation page, set the **limit** to 1 and then to 10, and compare the boards in the shop, the time in the shop and the share of the time over the limit. Then try the new blade for oak: a value in the table.

## The pages

- [The concept](docs/the-concept.md): state a part carries against state the system carries, tables, conditions, and two ways to measure a formula.
- [In SimuLancer](docs/in-simulancer.md): each piece of this model, where formulas can be used, and what is refused and why.
- [Experiments](docs/experiments.md): the threshold and the table on the Simulation page, with numbers from this template's runs.
- [Where it shows up](docs/where-it-shows-up.md): the same logic in other models.

## Left out on purpose

No shifts, failures, operators or travel: the model is as small as the idea allows. All times and rates are illustrative.
