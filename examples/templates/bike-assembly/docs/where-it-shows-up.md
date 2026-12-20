# Where it shows up

Kits and batches are everywhere that parts are joined or processed together. The examples below are general patterns, not studies of any particular company.

## Kits: parts that must meet

- **Assembly lines** fed by several suppliers: a car body waits for its doors, a machine for its motor. The usual answer is the one in this template: one part leads, and the others are kept in a small, capped stock beside the line, or delivered in the leader's sequence.
- **Order picking:** an order ships only when all its lines are picked. One missing item holds the whole order. The warehouse template assembles orders with their cartons this way.
- **Hospitals:** a surgery starts when the patient, the surgeon, the room and the kit of instruments are all ready. Any one of them late delays the others.
- **Paperwork:** a claim or a loan is decided only when every document is in. The documents are the kit's parts, and the missing one sets the pace.

In SimuLancer, each of these is an assembly server (`assembles`, `makes`), with `keeps_clock_of` set to the part whose wait matters: the order, the patient, the claim. When the parts must belong together (this order's items, not any items), a held queue matched by an attribute pairs them: see [Queues](https://simulancer.github.io/simulancer/docs/objects/queues/#holding-parts-hold), *Until matched*.

## Batches: parts processed together

- **Heat treatment, curing, drying and painting ovens,** like this template's: the cycle is the same for one part or a full load.
- **Washers and sterilizers:** hospital instruments sterilized by the load, laundry washed by the drum.
- **Transport:** a truck, a shuttle bus or an elevator that leaves when full, or on a timetable. A bus leaving every 15 minutes is the timetable rule; a shared taxi that waits for its last seat is the full-batch rule.
- **Ordering and setups:** a factory that orders parts in lots, or runs a product only once it has enough orders to pay for the changeover, is batching too: the waiting to fill is the time an early order waits for the lot.

The same balance applies in each: small batches wait less to fill but need the resource more often; large ones use it well but make the first parts wait. The best size depends on the cycle and on how fast parts come, and moves when either changes ([Experiments](experiments.md)).

## How other tools call these

| Tool | Kits | Batches |
|---|---|---|
| Arena | Batch (permanent), Match | Batch (temporary) and Separate |
| Simio | Combiner | Combiner and Separator |
| FlexSim | Combiner (join, pack) | Combiner (batch) |
| AnyLogic | Combine, Assembler | Batch, Unbatch |
| Plant Simulation | AssemblyStation | a station taking several parts |

The rule SimuLancer can't say yet, a full batch or a time limit, whichever comes first, is explained in [In SimuLancer](in-simulancer.md).
