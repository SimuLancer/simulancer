# In SimuLancer

An object with two or more ways out needs an `output` rule, and a server with two or more ways in needs an `input` rule. There are no hidden defaults: a model without them doesn't validate. On the Modeling page, select the object and open its *Flow* section: *Sends parts to* is the output rule, *Takes parts from* the input rule.

## The model

- **[arrivals](model:sources.arrivals)** creates a part every minute on average (`exponential(1 min)`): 60% brackets, 40% flanges. Each part gets a `due` time, 5 to 25 minutes after it's created. Its two ways out are [c_a](model:conveyors.c_a) and [c_b](model:conveyors.c_b), 9.3 m at 0.5 m/s, each holding 18 parts.
- **[mill_a](model:servers.mill_a)** and **[mill_b](model:servers.mill_b)** take `triangular(1 min, 1.4 min, 2.1 min)`, 1.5 minutes on average, for both types. Mill B breaks down after `exponential(1 h)` of work and is down for `uniform(10 min, 20 min)`; mill A doesn't break down.
- **[inspect](model:servers.inspect)** takes parts from [c_a_out](model:conveyors.c_a_out) and [c_b_out](model:conveyors.c_b_out), `uniform(40 s, 60 s)` each, and sends them on [c_ship](model:conveyors.c_ship) to [shipping](model:sinks.shipping).

Left out on purpose: shifts, rework, scrap, workers, different process times by type. Each would change the results for reasons other than the rules.

## Output rules

The source's rule is a decision, [How new parts are sent to the mills](model:decisions.arrival_routing). The six options are the six output rules:

| Option | Written as | Each part goes to |
|---|---|---|
| Shortest queue (current) | `{ rule: shortest_queue }` | the conveyor holding fewer parts; ties go to the first, `c_a` |
| First available | `{ rule: first_available }` | `c_a`, unless it's full; then `c_b` |
| Round robin | `{ rule: round_robin }` | `c_a`, `c_b`, `c_a`, ... in turn |
| Probability | `{ rule: probability, weights: { c_a: 0.5, c_b: 0.5 } }` | one drawn at random with these weights |
| By type | `{ rule: by_type, routes: { bracket: c_a, flange: c_b } }` | the conveyor given for its type |
| By condition | `{ rule: by_condition, routes: [{ when: "due - now < 15 min", to: c_a }, { to: c_b }] }` | the first route whose condition holds |

**When a part waits.** This is the difference that matters most when a mill breaks down:

- With **shortest queue** and **first available**, a part takes whichever conveyor gets room first. It never waits for one conveyor while the other has room.
- With **round robin**, **probability**, **by type** and **by condition**, the rule picks the conveyor first, and the part waits for that one, even if the other has room. While it waits at the source, no new part arrives behind it (the source's `when_blocked` is `wait`, the default).

**What "shortest" counts.** Shortest queue counts the parts on each conveyor, moving or waiting, not the work in the mill. With few parts about, both conveyors are often empty; ties go to `c_a`, so mill A gets more of the work than B.

**By condition** checks each route in order, when the part is ready to leave (for a source, as it's created, after its `sets`). The last route has no condition and takes every other part, so no part is left without a way out. Conditions can use the part's attributes (`due`), its type (`type == flange`) and the clock (`now`). Here half the parts are due within 15 minutes and go to mill A, which never breaks down.

## Input rules

Inspection's rule is the decision [Which part inspection takes next](model:decisions.inspection_order):

| Option | Written as | Inspection takes |
|---|---|---|
| First come (current) | `{ rule: first_come }` | the part that reached the end of its conveyor first |
| Priority | `{ rule: priority, order: [c_a_out, c_b_out] }` | from `c_a_out` whenever a part waits there; from `c_b_out` otherwise |
| Round robin | `{ rule: round_robin }` | from each conveyor in turn, skipping an empty one |
| Lowest due | `{ rule: lowest, by: due }` | the waiting part with the lowest `due`, the one due first |

`highest` works the same way, taking the highest value of an attribute (a part's value, say). The input rule picks only among parts at the end of their conveyors: a part still travelling isn't waiting yet.

## What to read in the results

Routing has no results of its own, so the model adds [measures](model:measures.cell_a_time) to see each side:

- **`cell_a_time` and `cell_b_time`:** from getting on `c_a` (or `c_b`) until leaving the mill. The wait in front of each mill shows here.
- **`merge_a_time` and `merge_b_time`:** from leaving each mill until leaving inspection. The wait at the merge shows here.
- **`late`:** parts shipped after their `due` time, per hour.

The Simulation page shows the parts shipped per hour, the lead time (from arrival to shipping) and how busy inspection is. The report adds where each mill's time goes (busy, failed, idle), the throughput of each conveyor (the split), and the measures above. [Experiments](experiments.md) puts them side by side.
