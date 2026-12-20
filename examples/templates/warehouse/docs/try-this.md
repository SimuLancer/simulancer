# Try this

Each decision on the Simulation page changes one thing in the model. The numbers below come from the template's runs of each change on its own (20 replications, four weeks each), against the current warehouse: 40.06 orders dispatched per working hour, an order lead time of 12.4 minutes, 137 pallets in the racks.

## Reorder point

[Reorder point](model:decisions.reorder_point) goes from 100 to 300 pallets. It is the trade-off the template is built around: stock held against the risk of running out.

| Reorder point | Pallets in the racks | Racks empty | Racks full | Cartons on the shelves | Dispatched | Lead time |
|---|---|---|---|---|---|---|
| 100 | 6 | 80% | 0% | 1 | 32.5 | days |
| 150 | 28 | 47% | 0% | 258 | 39.96 | 52 ± 23 min |
| 175 | 61 | 13% | 0% | 378 | 40.06 | 13.2 min |
| 200 | 87 | 1.7% | 0.3% | 396 | 40.06 | 12.4 min |
| 250 (current) | 137 | 0% | 3.3% | 398 | 40.06 | 12.4 min |
| 300 | 183 | 0% | 7.7% | 398 | 40.06 | 12.4 min |

**What it teaches:**

- **Below the lead-time demand, nothing works.** At 100 the reorder point is less than half of what's used while a truck is on its way (see [Data and assumptions](data-and-assumptions.md)). The racks and shelves are empty most of the time, the warehouse dispatches 32 orders an hour of the 40 that come in, and the backlog grows all run long: 2,400 orders waiting on average.
- **The shelves are a second buffer.** At 150 the racks are empty half the time, but 400 cartons on the shelves are 5 hours of picking, enough to cover most gaps: every order is still served, though the mean lead time quadruples and its interval is wide (some weeks the shelves run dry, some they don't).
- **Between 200 and 250 is the choice.** Both serve every order as fast. 200 holds 50 fewer pallets (a third less stock) and runs out of pallets 1.7% of the time without any order noticing. 250 never runs out. Which is right depends on what a pallet in stock costs against how sure you need to be; the model gives both sides.
- **Above 250, stock only costs.** At 300 the racks hold 45 more pallets and are full 8% of the time, so putaway is blocked 7.3% of the time waiting for a position, with no gain for orders.

## Forklifts

[Forklifts](model:decisions.forklifts) goes from 1 to 4.

| Forklifts | Busy | Wait for a forklift | Dispatched |
|---|---|---|---|
| 1 | 10.6% | 73 min | 40.06 |
| 2 | 5.3% | 7.1 min | 40.06 |
| 3 (current) | 3.5% | 31 s | 40.06 |
| 4 | 2.7% | 30 s | 40.06 |

**What it teaches:** busy share and waiting tell different stories. One forklift is busy 10.6% of the week, which looks fine, but a truck's pallets come off one every 45 seconds and one forklift takes one every 100 seconds, so pallets queue at unloading for over an hour per truck. Three forklifts bring the wait down to the 30-second drive back from the racks; a fourth only saves the last second. Orders don't notice any of it, because the racks hold a day's stock: here a slow receiving dock costs floor space and people's time at the dock, not service. A model without the racks' buffer would answer differently.

## Pickers per shift

[Pickers per shift](model:decisions.pickers) goes from 2 to 8.

| Pickers | Busy | Picking waits for a picker | Dispatched | Lead time |
|---|---|---|---|---|
| 2 | 100% | 100% | 32.8 | days |
| 3 | 81% | 55% | 40.05 | 19.3 min |
| 4 | 61% | 18% | 40.06 | 13.2 min |
| 5 (current) | 49% | 4.9% | 40.06 | 12.4 min |
| 6 | 41% | 1.7% | 40.06 | 12.2 min |
| 8 | 31% | 0% | 40.06 | 12.2 min |

**What it teaches:** two pickers can do 33 picks an hour and 40 come in: the backlog grows without end and the warehouse falls days behind. From three on, every order is served, and each extra picker buys less: 3 to 4 saves 6.1 minutes an order, 5 to 6 about 10 seconds. This is the queueing curve: waiting grows slowly while utilisation is low and explodes as it nears 100%. With pickers at 81%, an order takes 7 minutes longer than at 49%. Orders of different sizes make it steeper: a 6-carton order holds a picker for 11 minutes, and the orders behind it wait.

## Packing stations

[Packing stations](model:decisions.pack_stations) goes from 1 to 4.

| Stations | Packing busy | Dispatched | Lead time |
|---|---|---|---|
| 1 | 99.8% | 39.9 | 4.9 h |
| 2 (current) | 50% | 40.06 | 12.4 min |
| 3 | 33% | 40.06 | 11.9 min |

**What it teaches:** one station has exactly the capacity the orders need (40 × 1.5 minutes = 60 minutes an hour), and a resource at 100% can't absorb any variation. The conveyor to packing is full 98% of the time, picks can't put their shipments down, and orders back up into the backlog: 82 waiting on average, a lead time of nearly 5 hours. Exactly enough capacity is not enough. A second station halves the load and fixes it; a third saves 28 seconds.

## Combine them

Some combinations worth running as scenarios, with what the template's runs gave:

- **Reorder point 200 with 3 pickers:** a third less stock and two fewer pickers, and every order is still served, in 19.3 minutes instead of 12.4. Whether that's acceptable is a business question; the model puts a number on it.
- **Reorder point 150 with 1 forklift:** pallets now wait 55 minutes for a forklift, yet the order lead time doesn't move (52 minutes, as with three forklifts). The racks run dry because trucks take a day, not because the dock takes an hour; a delay much shorter than the lead time hardly matters to the stock.
- **8 pickers with 1 packing station:** the same 39.9 orders an hour and 4.9-hour lead time as with 5 pickers. More pickers can't help when packing is the limit; they're busy 30% and only fill the conveyor to packing.

Next: [Not modeled](not-modeled.md).
