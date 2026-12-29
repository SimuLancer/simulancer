# How it's modeled

Object by object, in the order a customer meets them. The diagram on the home page shows the whole flow.

## Customers reaching the checkouts

- **Customers per hour, from the data file:** [shoppers](model:sources.shoppers) reads `data/arrivals_by_hour.csv`, a row per hour and a column per kind of day, with `arrivals_per_hour: { file, periods: hour, days: { mon: mon_thu, ..., sun: sun } }`. Each weekday takes its column, so the rate changes by the hour and by the day of the week in one source. Outside 08:00 to 22:00 the file has no rows, so nobody comes.
- **A second source for Saturday:** [saturday](model:sources.saturday) reads the file's `sat` column, and only that day (`days: { sat: sat }`). It's apart because Saturday's customers bring bigger carts: a source has one mix of customers.
- **What they create is a customer reaching the checkouts,** after shopping. The time in the aisles isn't modeled: the store's day starts, for the model, when the first customer comes to pay.
- **Three kinds of customer:** `basket`, `small_cart` and `big_cart`. On weekdays and Sundays 45% come with a basket, 35% with a small cart and 20% with a big cart; on Saturday, the week's big shop, 35%, 35% and 30%.
- Both sources feed [choose_line](model:servers.choose_line) through short queues. Nobody waits in them: `choose_line` takes no time.

## Choosing a line

Two servers that take no time do the choosing: [choose_line](model:servers.choose_line) works out what the customer brings and may use, and sends them out if every line is long; [pick_lane](model:servers.pick_lane) sends the rest to the shortest line.

**First, `choose_line`'s `sets` work out six attributes,** in order:

| Attribute | Formula | What it is |
|---|---|---|
| `hour` | `time_of_day / 1 h` | The hour of the day: 17.5 is 17:30. |
| `lanes_open` | the plan's lanes for this period, minus the cashiers on break | Regular lanes open right now. |
| `position` | `customers.offset + uniform(0, 1)` | Where the customer falls in the item counts for their kind. |
| `items` | `items_per_customer.items` | How many items they bring. |
| `pays` | `uniform(0, 1)` | A draw that says how they'll pay: card, Pix or cash. |
| `extra_open` | 1 while the extra lane is open, else 0 | See [The extra lane](#the-extra-lane). |

- **Lanes open** read the table `day_plan` by the hour: it says which period of the day it is (morning, midday, afternoon, evening, late) and how many cashiers are on break. Each period's number of lanes is a variable (`lanes_morning`, `lanes_evening`...), so the plan is a set of [decisions](model:decisions.lanes_evening). The formula multiplies each period's flag (1 or 0) by its number of lanes, adds them up and takes off the breaks.
- **Items** are drawn from `items_per_customer`, a table of how many items customers bring, one block of rows per kind of customer. `position` is the kind's block (0 for baskets, 1 for small carts, 2 for big carts) plus a random share, and the table gives the item count at that share: a basket at position 0.40 has 5 items (the row at 0.330). This is the usual way of drawing from an observed distribution (the inverse of its cumulative shares), written as a table. See [Data and assumptions](data-and-assumptions.md).

**Then `pick_lane` picks the line,** with `rule: shortest_queue`, `count: with_server` and a route per lane. A customer may use:

- **the extra lane, lane 6,** while it's open (`extra_open == 1`);
- **the express lane** with 10 items or fewer, while it's open (`express_on`);
- **the self-checkouts** with 20 items or fewer, while they're open (`self_on`);
- **regular lane 1** always, and **lanes 2 to 5** while the plan has them open (`lanes_open >= 2` and so on).

```yaml
pick_lane:
  process_time: "0 s"
  output:
    rule: shortest_queue
    count: with_server
    routes:
      - { to: line_lane_6, when: "extra_open == 1" }
      - { to: line_express, when: "items <= 10 and express_on == 1" }
      - { to: line_self, when: "items <= 20 and self_on == 1" }
      - { to: line_lane_1 }
      - { to: line_lane_2, when: "lanes_open >= 2" }
      ...
```

They join the one with the fewest customers among those, the first listed on a tie. With `count: with_server`, "fewest customers" counts those waiting and the one being served. **For the self-checkouts that means everyone there:** with 4 customers at the 4 stations and nobody waiting, a lane with one customer at the till looks shorter. That's how people judge a line by eye, counting heads, and one line for 4 stations looks longer than it is. A customer who worked out the customers per station would go to the self-checkouts more often; [Try this](try-this.md) and [Not modeled](not-modeled.md) say what that changes.

**Lane 1 is always among the choices,** even when the plan has no regular lane open (a period set to 1 lane, during a break): a route without a condition is every customer's way out, and someone covers lane 1 when the store is open.

## Walking out

`choose_line`'s first route sends a customer to [walked_out](model:sinks.walked_out) when **every** line they may use has at least `walk_out_at` customers (6), and a draw says so: half of the customers with a basket walk out then, a quarter of those with a small cart, a tenth of those with a big cart (`customers.walk_out`). People with a full cart have more to lose by leaving it. The lines are read as they are now: `line_lane_2.parts + lane_2.parts` is lane 2's line and the customer at its till. At the self-checkouts it's 6 for each station on duty (`walk_out_at * self_checkout.capacity`): 24 people for 4 stations, a line nobody would join. Everyone else goes on to `pick_lane`. Nobody gives up once in a line: see [Not modeled](not-modeled.md).

## The extra lane

[Lane 6](model:servers.lane_6) is closed until every open regular line has at least `extra_at` customers (4), counting the one at the till: then a member of the floor staff opens it. It stays open while it has customers (`line_lane_6.parts + lane_6.parts > 0`), and closes when its line empties. `choose_line` works this out once per customer into `extra_open`, for the walk-out and for `pick_lane`.

The issue suggested a lane whose queue is held (`hold: { until }`) until the other lines are long. That doesn't fit: a held queue keeps the customers who joined it until the condition holds again, so when the lines get shorter they would wait at a closed till while other lanes are free. Opening it in the routes does what a supervisor does: it opens when lines are long and closes when nobody is left.

## The tills

- **Regular lanes** [lane_1](model:servers.lane_1) to [lane_5](model:servers.lane_5), each one till with its own line ([line_lane_1](model:queues.line_lane_1)...). A lane closed by the plan just gets no customers. When a period ends or a break starts, the lane stops taking new customers but serves those in its line: the cashier puts up the "closed" sign.
- **The express lane** [express](model:servers.express), the same, for customers with 10 items or fewer.
- **The self-checkouts** [self_checkout](model:servers.self_checkout), 4 stations with one line ([line_self](model:queues.line_self)), the first free station taking the next customer. Customers scan their own items, more slowly than a cashier.
- **The attendant.** After a self-checkout, some customers need the [attendant](model:resources.attendant): a scan failed, an age check, an item to weigh (10% of those with a basket, 25% with a small cart). They go to [help](model:servers.help), which needs the attendant for about 45 seconds. There is one attendant by default, a resource with the store's hours.
- **Process times** are worked out for each customer from their items, as the checkout lookup table says: a start, the items times a scan time, and a payment by method. At a cashier:

    ```yaml
    process_time: "lognormal(mean: 15 s, sd: 5 s) + items * lognormal(mean: 3 s, sd: 0.8 s) + if(pays < 0.6, lognormal(mean: 35 s, sd: 12 s), if(pays < 0.85, lognormal(mean: 45 s, sd: 15 s), lognormal(mean: 70 s, sd: 25 s)))"
    ```

    The scan time per item is drawn once per customer, as a pace: a customer with a lot of loose fruit scans slowly all the way. `pays` picks card (below 0.6), Pix (to 0.85) or cash. The self-checkouts have their own start, scan and payment, and take no cash: the customers who'd pay cash pay by Pix there. See [Data and assumptions](data-and-assumptions.md).
- All tills and the attendant follow the schedule `checkouts`, 08:00 to 22:00 with `finish_work`: at closing time they serve who's still in line, then stop. Their *busy* is a share of those hours.

## What's measured

- **Each line** ([line_lane_1](model:queues.line_lane_1) and the others) reports its waiting time and the share served within 5 minutes (`target_wait`).
- **[walked_out](model:sinks.walked_out)** counts the customers who left, per week (`throughput_per: week`); [paid](model:sinks.paid) counts those served, and their time at the checkouts (*time in system*).
- **Two measures followed over time:** `staff_cost`, what the staff cost per week, and `checkouts_busy`, how many tills are serving at once. `staff_cost` is the plan's lane hours (4 hours of morning, 3 of midday, 2 of afternoon, 4 of evening, 1 late, each times its lanes), plus 14 hours a day for the express cashier and each attendant, times 7 days and the hourly `wage`, plus the hours lane 6 spends serving (`lane_6.parts` is 1 while it serves). See [Results and how to read them](results.md).
