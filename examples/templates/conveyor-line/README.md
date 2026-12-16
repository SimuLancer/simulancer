# Buffers and blocking

Two machines in a line, with a buffer between them, and both fail at random. When the second machine stops, the buffer fills up and then the first one is **blocked**: it has a finished part and nowhere to put it. When the first machine stops, the buffer empties and then the second one is **starved**: it's ready to work and has nothing to work on. A buffer lets each machine keep going through the other's stops, so the line makes more. This template shows how much more, how big a buffer is enough, and why the slower machine, the **bottleneck**, decides it all.

```
                      the buffer: 8 parts
arrivals ──c1──> lathe ════════c2═══════> mill ──c3──> shipping
(always a part)  45 s a part              54 s a part
                 fails every 45 min       fails every 60 min
                 of work, 4 to 12 min     of work, about 10 min
```

- **[The lathe](model:servers.lathe)** is faster than **[the mill](model:servers.mill)**, so the mill is the bottleneck: after its failures it can make about 57 parts an hour, the lathe about 68.
- **[Conveyor c2](model:conveyors.c2)** is the buffer. It holds one part per metre: 8 m, 8 parts.
- **Raw parts are always there,** so the line makes all it can and the throughput shows what the buffer is worth.

With an 8-part buffer, the line ships 55.0 parts an hour (± 0.3, 30 replications). The lathe is blocked 18.6% of the time and the mill starved 4.2%.

## What to try first

1. **Run it,** and open the report: its *V-graph* section draws the two machines' rates and the buffer between them in minutes of the mill's output. See [In SimuLancer](docs/in-simulancer.md).
2. **Grow the [buffer](model:decisions.buffer)** on the Simulation page, from 8 m to 16, 32 and 48, and watch the parts shipped per hour climb and then stop, while the lead time keeps growing. See [Experiments](docs/experiments.md).
3. **Halve the failures of one machine, then the other** ([Breakdowns](model:decisions.lathe_maintenance)): fewer stops on the mill are worth more than twice as much as fewer stops on the lathe.

## The pages

- **[The concept](docs/the-concept.md):** blocking and starving, why a buffer absorbs failures, how much is enough, and the bottleneck.
- **[In SimuLancer](docs/in-simulancer.md):** how the model is built, the blocked and starved shares in the results, and the V-graph.
- **[Experiments](docs/experiments.md):** each decision on the Simulation page, with the numbers from this template's runs.
- **[Where it shows up](docs/where-it-shows-up.md):** the bottling plant and the assembly line.

## Data

Illustrative. The times and failures are made up to show the idea, not measured on a real line.
