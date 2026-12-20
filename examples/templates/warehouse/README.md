# Distribution warehouse

A distribution warehouse receives trucks of pallets and ships customer orders. Forklifts put the pallets away in the racks; pallets are broken into cartons on the pick shelves; pickers fill each order from the shelves, and it's packed and dispatched. Orders vary from 1 to 6 cartons, like last month's orders in `data/order_sizes.csv`. Receiving works the morning shift, 06:00 to 14:00; picking and packing work two shifts, 06:00 to 22:00, Monday to Friday.

```
trucks → dock → unload ═> putaway → racks → break pallet → shelves ─┐
                       (forklifts)                                  ├─> pick → pack → dispatch
orders ──────────────────────── backlog ────────────────────────────┘
```

## The question

Stock costs money and space; running out costs orders. **How low can the reorder point go before orders wait, and how many pickers, packing stations and forklifts does the warehouse need?** The model answers with the whole chain in one run: when the racks run low, a truck is ordered; it comes a day or so later; what it brings reaches the pick shelves only after unloading, putaway and breaking down.

From the template's runs (20 replications of four weeks each, after a two-week warm-up):

- **Every order is served:** 40.06 ± 0.17 orders dispatched per working hour, the rate they come in.
- **An order takes about 5 minutes** from coming in to dispatch, 12 minutes at the 95th percentile (the biggest orders). The mean, 12.4 ± 0.5 minutes, is lifted by the few orders picked just before 22:00, which wait for packing the next morning.
- **The racks hold 137 pallets on average** and are never empty with a reorder point of 250. At 200 they run out 2% of the time and orders still don't notice; at 150 the racks are empty half the time and the mean lead time quadruples.
- **People, not machines, set the pace:** pickers are busy 49%, packing 50%, and the three forklifts 3.5% of the week.

## The pages

- **[How it's modeled](docs/how-its-modeled.md):** each object, what it does and why it's built that way.
- **[Data and assumptions](docs/data-and-assumptions.md):** every number in the model and the arithmetic of the flows.
- **[Results and how to read them](docs/results.md):** the numbers from the template's runs, and what to watch for.
- **[Try this](docs/try-this.md):** each decision on the Simulation page, what it changes and what it teaches.
- **[Not modeled](docs/not-modeled.md):** what the model leaves out, and what that does to the answers.

The rates, sizes and times are illustrative, not taken from any real warehouse.
