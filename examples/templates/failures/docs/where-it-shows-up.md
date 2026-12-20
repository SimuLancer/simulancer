# Where it shows up

Every machine in a real model fails somehow, so failures are in most templates. A few where they decide the results:

- **The *Buffers and blocking* concept:** what a failure does to the machines around it. Upstream ones get *blocked* when the buffer between them fills; downstream ones starve when it empties. Here [the buffer](model:queues.buffer) is just big enough for an average tool change; there, its size is the decision.
- **The *Washing machine assembly line* (complete):** six stations linked by short conveyors, where a jam at the drum station (every 4 hours of work, 5 to 30 minutes) spreads along the line within minutes. It's written the same way as [the press's breakdowns](model:servers.press).
- **The *Bottling plant* (complete):** a line of fast machines, where stops are usually short and frequent rather than long and rare. That's the better shape from [Experiments](experiments.md), but at a high rate even a short stop fills the buffer behind it quickly.

Beyond templates:

- **Maintenance decisions** are failure decisions. Preventive maintenance trades planned stops (often `counts: parts` or a schedule) for fewer random ones; a better spare-parts stock or a technician on the line shortens the MTTR. [The concept](the-concept.md) says why shorter stops often pay more than their share of downtime.
- **Calibrating repairs nobody measured:** when the records give how often a machine stopped but not for how long, `simulancer calibrate` can search for the MTTR that brings the model's results closest to what the plant did. See [Checking a model](https://simulancer.github.io/simulancer/docs/run/checking/).
- **Choosing the distributions:** [Choosing distributions](https://simulancer.github.io/simulancer/docs/guides/distributions/), for uptimes and repairs from real data.
