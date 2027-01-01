# The templates

New projects can start from a template: a model with its documentation, decisions and results already set up. There are two kinds:

- **Concepts:** the smallest model that explains one idea. Their documentation pages explain the idea, how SimuLancer models it, and what to try on the Simulation page.
- **Complete projects:** a system modeled in detail, as a real study would be, so you can see what a finished project looks like: data, assumptions, decisions, results and how to read them.

Each template is a folder in [`examples/templates/`](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/), and its pages open on the project's Documentation page.

## Concepts

Each concept's pages: *The concept* (the idea, with no software), *In SimuLancer* (how the model builds it), *Experiments* (what to try on the Simulation page, with the results) and *Where it shows up* (real systems, and the complete projects that use it).

| Template | What it explains | Patterns |
|---|---|---|
| **[Arrivals and connections](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/arrivals-and-connections)** | Four ways parts arrive (at random, by time of day, in groups, from a file) and the conveyors and queues that carry them | Arrivals, accumulating conveyors, queues, Little's law |
| **[One line, N servers](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/one-line-n-servers)** | The textbook M/M/1 and M/M/c queue, checked against its formulas | [Distributions](distributions.md), utilization, replications, warm-up |
| **[Buffers and blocking](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/conveyor-line)** | Two machines that fail at random and the buffer between them that absorbs their stops | [Breakdowns](failures.md), blocking and starving, the V-graph |
| **[Failures](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/failures)** | A press that breaks down at random and a trimmer that changes its tool every few hundred parts | [Breakdowns](failures.md) by time and by count, availability, MTBF and MTTR |
| **[Two cells](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/two-cells)** | Two mills and one inspection, to compare the rules that route and merge parts | Routing by type, by condition and by shortest queue; merging rules |
| **[Queues that behave like people](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/queue-behavior)** | A walk-in clinic where patients turn away, give up, go first when urgent, and wait for a taxi | [Priorities and impatience](priorities.md), balking, preemption, holding, Match |
| **[Workers](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/workers)** | Two machines and one operator who loads them, walks between them and takes breaks | [Shared operators](shared-resources.md), walking, [shifts](shifts.md) |
| **[Logic without code](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/logic-without-code)** | A joinery shop that sends short boards to a slower saw when the shop holds too many | Attributes, variables, tables, routing by condition, measures |
| **[From data to a model](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/data-to-model)** | A service desk whose times come from measured data, checked against what the real desk did | [Choosing distributions](distributions.md), fitting, validation, calibration, input uncertainty |
| **[Kanban line](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/kanban-line)** | Two products made to stock, each started only when a kanban card is free | Kanban cards as [resources parts carry](shared-resources.md), pull, CONWIP |
| **[Bike assembly](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/bike-assembly)** | Frames and wheels joined into kits, then cured in an oven that takes them in batches | Assembly of kits, batches, batch size against waiting |
| **[Vehicles on roads](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/vehicles-on-roads)** | Tugger trains that carry bins from a store to two lines over roads | [Vehicles](../definitions/vehicles.md), fleet size, shifts and failures of vehicles |

## Complete projects

Each project's pages: *How it's modeled*, *Data and assumptions*, *Results and how to read them*, *Try this* and *Not modeled* (what the model leaves out, and why). Their numbers are illustrative, not from a real company.

| Template | The system | Patterns |
|---|---|---|
| **[Supermarket](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/supermarket)** | Checkouts with express, regular and self-checkout lanes, customers by basket size, lanes opened by period and an extra lane when lines grow | Shortest line among the allowed ones, staffing plans, walk-outs, staff cost |
| **[Bank branch](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/bank-branch)** | Five services, a preferential counter, advisors with appointments, ATMs that run out of cash and lunch breaks | [Priorities and impatience](priorities.md), appointments from a file, service levels, payday |
| **[Emergency department](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/emergency-department)** | Walk-in and ambulance patients triaged by priority, seen by doctors, tested, then sent home, admitted or transferred | Priorities with preemption, staffing by time of day, beds as [resources](shared-resources.md), leaving unseen |
| **[Airport security checkpoint](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/airport-security)** | A morning of passengers by flight schedule through regular, fast-track and extra lanes, with bags pulled for search | Arrivals from a file, lanes by period, a search loop, passengers at risk of missing their flight |
| **[Bottling plant](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/bottling-plant)** | Three flavors from a production plan on a seven-machine line, with changeovers, cleaning in place, failures, energy and costs | Buffers sized by the V-graph, changeovers, production plans, [costs](costs.md) |
| **[Washing machine assembly line](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/assembly-line)** | Six stations linked by short conveyors, two models of washing machine, a final test, rework and scrap | [Shifts](shifts.md), changeovers, [rework and scrap](rework.md), a technician as a [resource](shared-resources.md) |
| **[Distribution warehouse](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/warehouse)** | Trucks of pallets put away by forklifts, broken into cartons on the pick shelves; orders picked, packed and dispatched | [Restocking](restocking.md), [vehicles](../definitions/vehicles.md), splitting, assembly of orders |

To start from one, click **New project** on the projects page and pick it. To see one without the web app:

```sh
simulancer validate examples/templates/warehouse/model.yaml
simulancer run examples/templates/warehouse/model.yaml
```
