# Data and assumptions

All numbers here are **illustrative**: plausible for a small distribution warehouse, not taken from any real one. The template has no data files; every number is written in [the model](how-its-modeled.md).

## The numbers

| What | Value |
|---|---|
| Receiving | 06:00 to 14:00, Monday to Friday: 40 h a week |
| Operations | 06:00 to 22:00, Monday to Friday: 80 h a week |
| Reorder point | 250 pallets (stock position) |
| Truck | 25 pallets |
| Lead time of a truck | uniform(18, 30) h, then waits for the receiving shift |
| [Dock](model:conveyors.dock) | 6.6 m at 0.5 m/s, 6 pallets |
| [Unloading](model:servers.unload) | 2 doors, uniform(1, 2) min a pallet |
| [Forklifts](model:vehicles.forklifts) | 3, at 2 m/s, 20 s to load and 20 s to unload |
| Dock to racks | 60 m |
| [Putaway](model:servers.putaway) | uniform(20, 40) s a pallet |
| [Racks](model:queues.racks) | 300 pallets, 150 at the start |
| [Break pallet](model:servers.break_pallet) | 4 min a pallet, 10 cartons |
| [Shelves](model:queues.shelves) | 400 cartons, 200 at the start |
| [Orders](model:sources.orders) | exponential(90 s) apart, during operations |
| [Cartons an order](model:tables.order_sizes) | 1 to 6, 2 on average: like a random one of last month's 200 orders, `data/order_sizes.csv` (1 carton 45%, 2 30%, 3 15%, 4 5%, 6 5%) |
| [Pick](model:servers.pick) | triangular(1, 1.5, 3) min a carton, one picker |
| [Pickers](model:resources.picker) | 5 a shift |
| [Pack](model:servers.pack) | 2 stations, uniform(1, 2) min |

## The arithmetic of the flows

Everything else follows from the orders: 40 an hour, during the 80 hours of operations.

| Flow | Per working hour | Per week |
|---|---|---|
| Orders | 40 | 3,200 |
| Cartons picked (2 an order on average) | 80 | 6,400 |
| Pallets broken (10 cartons each) | 8 | 640 |
| Trucks (25 pallets each) | 0.32 | 25.6 |

And the work each flow brings, against what's there:

| Work | Load | Capacity | Share |
|---|---|---|---|
| Picking | 40 × 3.67 min = 147 min an hour | 5 pickers, 300 min | 49% |
| Packing | 40 × 1.5 min = 60 min an hour | 2 stations, 120 min | 50% |
| Breaking pallets | 8 × 4 min = 32 min an hour | 60 min | 53% |
| Unloading | 640 × 1.5 min = 16 h a week | 2 doors × 40 h | 20% of receiving |
| Forklifts | 640 × 100 s = 17.8 h a week | 3 × 168 h | 3.5% of the week |

A forklift's 100 seconds a pallet: 20 s loading, 30 s driving 60 m, 20 s unloading, and 30 s driving back empty for the next one.

From this table: the warehouse is about half loaded everywhere that people work. The fewest pickers that can keep up is 3 (147 / 60 = 2.4), and packing needs 2 stations, since one would be busy exactly 100% of the time. Forklifts are nearly idle over the week, but their work all comes in bursts: a truck brings 25 pallets at once, unloaded one every 45 seconds by the two doors, faster than one forklift can take them (one every 100 seconds).

## Why the reorder point is near 250

The reorder point must cover the pallets used between ordering a truck and having its pallets in the racks. Pallets are used only during operations, 8 an hour, so what counts is the hours of operations a truck takes:

- **The worst case:** a truck ordered at 08:00 takes the full 30 hours, comes just after 14:00 the next day, and waits for 06:00 the day after. That's 30 hours of operations: 240 pallets. A truck ordered on Thursday morning and due on Friday afternoon waits for Monday, but no pallets are used over the weekend, so it's no worse.
- **A typical truck** (24 hours, and a wait for the shift when it comes in the afternoon) spans 16 to 24 hours of operations: 130 to 190 pallets.

So a reorder point of 250 almost never runs dry, 200 runs dry when a truck is slow, and 150 runs dry often. The runs show exactly this; see [Try this](try-this.md).

The pick shelves soften running dry: 400 cartons are 5 hours of picking, so the racks can be empty for a while before any order waits.

## Assumptions

- **One product.** Every pallet and carton is the same, so stock is one number. Real warehouses hold thousands of products, each with its own reorder point.
- **Order sizes are like last month's.** Each order is drawn from the 200 in `data/order_sizes.csv`, independently of the one before; a day of big orders only comes by chance.
- **Trucks always come,** complete, with 25 pallets. The supplier is never short.
- **The order rate is steady** during operations, with no peaks by hour or by day of the week.
- **Pick time grows with the cartons,** one by one, but doesn't depend on where they are or on how full the shelves are.
- **People work their shift and stop.** Pickers and packers stop at 22:00; a pick under way finishes, and the packers pick up in the morning.

## Order sizes from a file

The order sizes are a list of past orders, not a distribution: `data/order_sizes.csv` has one row per order of last month, with its number of cartons. Each new order takes a random row of it. A table of observed values used this way draws each size as often as it was seen, including the rare 6-carton orders, with no distribution fitted to them. Two things make it work: an assembly's kit can count from an attribute of the part it keeps the clock of (`carton: cartons`), and a process time can be a formula of the part's attributes (`... * cartons`).

Next: [Results and how to read them](results.md).
