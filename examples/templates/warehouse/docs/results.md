# Results and how to read them

The numbers below come from the template's own runs: 20 replications of four weeks after a one-week warm-up. A value written as 40.03 ± 0.18 is the mean of the replications and the half-width of its 95% confidence interval.

## The results on the Simulation page

| Result | Value | How to read it |
|---|---|---|
| Orders dispatched per working hour | 40.03 ± 0.18 | All the orders that come in. Per hour of operations. |
| Order lead time | 12.3 ± 0.5 min | From the order coming in to dispatch, mean. Skewed by nights: see below. |
| Pallets in the racks | 136.8 ± 3.1 | Mean over all the time, of 300 positions. |
| Time the racks are empty | 0% | Never out of stock. |
| Trucks kept waiting at the dock | 4.2% | Share of the whole week a truck had pallets waiting for room on the dock. |
| Pickers busy | 49.0% | Of their shift. |
| Forklifts busy | 3.5% | Of the whole week: the forklifts have no shift. |
| Wait for a forklift | 31 s | From a pallet being unloaded to a forklift reaching it. |

## Is the warehouse keeping up?

Yes, with room to spare. It dispatches what comes in, 40 orders an hour. The backlog holds 0.02 orders on average, and an order waits 3.6 seconds for a picker and two cartons. Every resource that people work is about half busy, as the arithmetic in [Data and assumptions](data-and-assumptions.md) predicted: pickers 49%, packing 50%, breaking pallets 53%.

Picking reports *waiting for resources* 4.8% ± 2.1%: the share of the time an order and its cartons were at a free pick station but all five pickers were busy. Random arrivals bunch, so even at 49% there are moments when six orders are in at once.

## Order lead time: the median and the tail

The mean of 12.3 minutes isn't what most customers see. In the event log of replication 1:

- **Half the orders** are dispatched within 5.8 minutes, and 95% within 7.9 minutes: a 3.7-minute pick, two conveyor trips of 13 seconds, a short wait for a packing station, and 1.5 minutes of packing.
- **0.5% of orders,** the ones that come in during the last few minutes before 22:00, are picked, then wait on [the conveyor to packing](model:conveyors.to_pack) until the packers start at 06:00, or until Monday. They take 8 to 56 hours, and they're most of the mean.

The tail is a policy, not a capacity problem: picking stops when the pickers' shift ends, but packing stops on the dot. Comparing scenarios on the mean lead time mixes the two; look at whether a change moves the typical order or only the tail.

## Stock: racks, shelves and trucks

- **[The racks](model:queues.racks)** hold 137 pallets on average, between 50 and 300 in replication 1. A pallet spends 37 hours in the racks on average. The racks are full 2.6% of the time, right after deliveries; meanwhile [putaway](model:servers.putaway) can't place its pallet and is blocked (2.4%).
- **[The shelves](model:queues.shelves)** hold 398 of their 400 cartons on average and are full 62% of the time. That's the design working: [break pallet](model:servers.break_pallet) breaks a pallet whenever there's room, so the shelves stay topped up and break pallet is blocked 47% of its shift, waiting for room. A carton waits about 10 hours on the shelf.
- **[The trucks](model:sources.trucks)** place 103.7 ± 1.2 orders in four weeks, about 26 trucks a week, five a day. 92.5 pallets are on order on average, almost four trucks on their way.

**Trucks kept waiting** (4.2% of the week, about 16 minutes a truck) is the time from a truck's arrival to its last pallet getting on the dock: 25 pallets, 6 places on the dock, two doors at 1.5 minutes a pallet. It's the unloading of each truck, not a queue of trucks.

## Forklifts: busy is the wrong question

The forklifts are busy 3.5% of the week and drive empty 1.05% of it: 2,534 trips in four weeks, 100 seconds a pallet. Three forklifts look like two too many. But the 31-second wait for a forklift is the drive back from the racks (60 m at 2 m/s), which no number of forklifts avoids, and the next page shows that with one forklift the wait is over an hour. A fleet's busy share over the week hides that its work comes in bursts, one truck at a time; the wait for pickup is the measure that shows whether there are enough.

## How precise are these?

The report's replications check asks for a half-width within 5% of the mean. Dispatch throughput (± 0.5%) and lead time (± 4.4%) pass with 20 replications. Lead time is close to the limit because of the overnight orders: a few more or fewer in a replication moves its mean.

The warm-up check suggests the one week the experiment uses: the stock starts half full and the first trucks are ordered together, and it takes a few days for deliveries to spread out over the week.

Next: [Try this](try-this.md).
