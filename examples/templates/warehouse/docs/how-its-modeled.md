# How it's modeled

The warehouse is two flows that meet at picking: stock coming in (trucks, pallets, cartons) and orders coming in. Every name below opens that object in the model.

```
trucks → dock → unload ═> putaway → racks → break pallet → shelves ─┐
                       (forklifts)                                  ├─> pick → pack → dispatch
orders ──────────────────────── backlog ────────────────────────────┘
```

## What flows

Four part types: a [pallet](model:entities.pallet), the [cartons](model:entities.carton) it's broken into, a customer [order](model:entities.order), and the [shipment](model:entities.shipment) that an order and its cartons become at picking. Keeping them as separate types means each object only deals with one thing, and the results count each where it belongs: pallets in the racks, cartons on the shelves, orders dispatched.

## When it works

Two schedules, Monday to Friday:

- [Receiving](model:schedules.receiving), 06:00 to 14:00: when trucks are unloaded.
- [Operations](model:schedules.operations), 06:00 to 22:00: when orders come in, pallets are broken, and pickers and packers work.

Unloading, putaway and the forklifts have no schedule of their own: a truck that comes at 13:50 is unloaded and put away to the end, even after 14:00. Only its arrival waits for the receiving shift.

Throughput is counted **per working hour** of operations (`throughput_per: operations`), 80 hours a week.

## Stock coming in

### Trucks: restocking the racks

[The trucks](model:sources.trucks) don't come on a clock. The source **restocks** [the racks](model:queues.racks): it watches the *stock position*, which is the pallets in the racks, plus those delivered but not yet put away, plus those on order. When a pallet leaves the racks and the position is at or below the **reorder point** (250 pallets), it orders a truck of 25.

The truck comes after a lead time of 18 to 30 hours. A truck due outside the receiving shift waits for the next one: due at 03:00 Tuesday, it's at the dock at 06:00; due on Saturday, on Monday at 06:00. All 25 pallets arrive at once, like a group arrival.

This is a continuous-review **(s, Q) policy**, s = 250 and Q = 25, the textbook way to restock one item. The reorder point has to cover what's used while a truck is on its way. That's what the [reorder point decision](model:decisions.reorder_point) explores.

### Dock and unloading

The pallets get off the truck onto [the dock](model:conveyors.dock), a 6.6 m roller conveyor with room for 6 pallets. When it's full, the rest wait on the truck; the source reports that as *blocked*. [Unloading](model:servers.unload) has two doors (`capacity: 2`), 1 to 2 minutes a pallet.

### Forklifts and putaway

From unloading, pallets go to the racks by [forklift](model:vehicles.forklifts). The [to_racks transport](model:transports.to_racks) says how: the nearest idle forklift drives to the pallet, loads it (20 s), drives 60 m at 2 m/s (30 s), unloads it (20 s) at [putaway](model:servers.putaway), and stays there until it's needed again. The next pallet then waits for a forklift to drive back the 60 m empty. That's 100 seconds of forklift time a pallet.

Putaway takes 20 to 40 seconds to place a pallet in a rack position. It has three slots, one per forklift. When the racks are full, putaway can't let its pallet go, and it's blocked.

### Racks

[The racks](model:queues.racks) are a queue with room for 300 pallets, and 150 in them when the run starts (`starts_with`). A queue has no travel time: a pallet is either in the racks or not.

### Breaking pallets onto the shelves

[Break pallet](model:servers.break_pallet) takes a pallet from the racks and, after 4 minutes, turns it into 10 cartons (`splits_into`). It works during operations only.

[The shelves](model:queues.shelves), the pick face, hold 400 cartons, 200 at the start. Break pallet can only put its 10 cartons on the shelves as there's room, one by one; until the last one is on, it's **blocked** and doesn't take the next pallet. So the shelves **pull** pallets from the racks only as cartons are picked. Nobody decides when to replenish the shelves: the room on them does.

## Orders

[Orders](model:sources.orders) come in at random during operations, one every 90 seconds on average (exponential). They wait in [the backlog](model:queues.backlog), a queue with no limit.

Each order is like one of last month's 200 orders, picked at random: [the order sizes](model:tables.order_sizes) table reads `data/order_sizes.csv`, one row per past order with its number of cartons. The source sets two [attributes](model:attributes.cartons) on each order: `past_order`, a random number from 1 to 201, and `cartons`, read from the table's row for it (`order_sizes.cartons`: the last row at or below the number). So sizes come out as often as in the file, 1 to 6 cartons, 2 on average. A new month of orders is a new file, with no change to the model.

### Picking: an assembly

[Pick](model:servers.pick) is an **assembly**: it collects a kit of one order and as many cartons as the order asks for (`assembles: { order: 1, carton: cartons }`) and turns it into one shipment (`makes: shipment`). It takes orders and cartons as they come (`input: first_come`). The count is a formula read from the order, so the order comes into the kit first; then pick knows how many cartons to collect, and the kit is complete when they're there.

- **The time of a pick** grows with the order: 1 to 3 minutes a carton, 1.5 most often (`triangular(1 min, 1.5 min, 3 min) * cartons`): walking the aisles, finding each carton. An order of two takes 3.7 minutes on average, as every order did before orders had sizes.
- **It needs a [picker](model:resources.picker)** while it works. There are 5 per shift, on the operations schedule. Pick has 8 stations (`capacity: 8`) so that the pickers, not the stations, are the limit; the decision changes the pickers.
- **Whose clock the shipment keeps:** a shipment's time in the warehouse could start from either part. Its cartons may have been on the shelf for hours, so `keeps_clock_of: order` makes it count from when the order came in. That's the order lead time a customer sees.

Picking has no schedule of its own; the pickers' shift is what stops it at 22:00.

### Packing and dispatch

Shipments go on [a conveyor to packing](model:conveyors.to_pack) (6 places), are packed at one of 2 [packing stations](model:servers.pack) in 1 to 2 minutes during operations, and go on [to dispatch](model:conveyors.to_dispatch). [Dispatch](model:sinks.dispatch) counts them and their lead time.

## The experiment

20 replications, each of 28 days after a 14-day warm-up, from seed 20261021. The racks and shelves start half full, not at their usual level, and the first trucks are ordered on the first morning, when the first pallet leaves the racks; it takes a week or two for the stock to settle into its weekly pattern. The warm-up check in the report, which cuts by whole weeks, suggests one week with some seeds and two with others, so the template takes two.

Next: [Data and assumptions](data-and-assumptions.md).
