# The templates

New projects can start from a template: a model with its documentation, decisions and results already set up. There are two kinds:

- **Concepts:** the smallest model that explains one idea. Their documentation pages explain the idea, how SimuLancer models it, and what to try on the Simulation page.
- **Complete projects:** a system modeled in detail, as a real study would be, so you can see what a finished project looks like: data, assumptions, decisions, results and how to read them.

Each template is a folder in [`examples/templates/`](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/), and its pages open on the project's Documentation page.

## Concepts

| Template | What it explains | Patterns |
|---|---|---|
| **[Conveyor line](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/conveyor-line)** | A serial line where failures spread as blocking and starving | [Breakdowns](failures.md), accumulating conveyors |
| **[Two cells and inspection](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/two-cells)** | Parallel cells, merging and a rework loop | Routing and merging rules, [rework](rework.md) with priority |
| **[Kanban line](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/kanban-line)** | Two products made to stock, each started only when a kanban card is free | Kanban cards as [resources parts carry](shared-resources.md), one set per product; orders filled from the shelf by assembly |
| **[Bike assembly](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/bike-assembly)** | Kits of a frame and two wheels, an oven that cures in batches | Assembly, batches, curing carts as [resources parts carry](shared-resources.md) |

## Complete projects

| Template | The system | Patterns |
|---|---|---|
| **[Bank branch](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/bank-branch)** | Customers by time of day, lines with priority, giving up | [Priorities and impatience](priorities.md), [shifts](shifts.md) with overtime, service levels |
| **[Washing machine assembly line](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/assembly-line)** | A line of six stations linked by short conveyors, with two models of washing machine | [Shifts](shifts.md), changeovers, a [rework and scrap](rework.md) decision with attributes, a technician as a [resource](shared-resources.md) |
| **[Distribution warehouse](https://github.com/SimuLancer/simulancer/tree/main/examples/templates/warehouse)** | Restocked racks, forklifts, pallets broken into cartons, picking | [Restocking](restocking.md), [vehicles](../definitions/vehicles.md), splitting, assembly of orders |

To start from one, click **New project** on the projects page and pick it. To see one without the web app:

```sh
simulancer validate examples/templates/warehouse/model.yaml
simulancer run examples/templates/warehouse/model.yaml
```
