# Routing and merging: two cells

When an object has more than one way out, something has to decide where each part goes. When a server has more than one way in, something has to decide which part it takes next. These are routing and merging rules, and this template is the smallest model where they decide the result: one source, two identical mills, one inspection station, one sink. Only the rules change; the work is the same.

```
                 c_a                c_a_out
            ┌──────────> mill A ──────────┐
arrivals ───┤  output rule                ├──> inspect ──c_ship──> shipping
            └──────────> mill B ──────────┘   input rule
                 c_b    (breaks down) c_b_out
```

- **The routing rule** is on [the source](model:sources.arrivals): about 60 parts an hour, sent to [mill A](model:servers.mill_a) or [mill B](model:servers.mill_b). Each mill takes 1.5 minutes a part on average, so either one alone can't keep up, and together they are 75% loaded.
- **The merging rule** is on [inspection](model:servers.inspect), which takes parts from both mills, about 50 seconds each.
- **Mill B breaks down** about once an hour, for 10 to 20 minutes. That is the moment the rules differ most: one mill stops while the other could take its work.

## What to try first

On the Simulation page, make a scenario for each option of [How new parts are sent to the mills](model:decisions.arrival_routing) and compare them. The current rule, shortest queue, ships parts in about 8 minutes. *First available* takes about 23, because it fills mill A's conveyor before it sends anything to B. *Round robin* splits the work evenly and still does worse than shortest queue, because it keeps sending every other part to mill B while B is broken.

Then try [Which part inspection takes next](model:decisions.inspection_order): the lead time doesn't move at all, but who waits does. [Experiments](docs/experiments.md) has the numbers and why.

## The pages

- [The concept](docs/the-concept.md): why the rule matters, in plain words.
- [In SimuLancer](docs/in-simulancer.md): each rule, and when a part waits for its way out.
- [Experiments](docs/experiments.md): the same load under each rule, side by side.
- [Where it shows up](docs/where-it-shows-up.md): the complete templates that use these rules.

The numbers are illustrative: no real plant is behind them.
