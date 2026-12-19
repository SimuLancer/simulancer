# How it's modeled

Object by object, in the order a customer meets them. The diagram on the home page shows the whole flow.

## Customers reaching the checkouts

- **Customers per hour, from the data file:** [shoppers](model:sources.shoppers) reads `data/arrivals_by_hour.csv`, a row per hour and a column per kind of day, with `arrivals_per_hour: { file, periods: hour, days: { mon: mon_thu, ..., sun: sun } }`. Each weekday takes its column, so the rate changes by the hour and by the day of the week in one source. Outside 08:00 to 22:00 the file has no rows, so nobody comes.
- **A second source for Saturday:** [saturday](model:sources.saturday) reads the file's `sat` column, and only that day (`days: { sat: sat }`). It's apart because Saturday's customers bring bigger carts: a source has one mix of customers.
- **What they create is a customer reaching the checkouts,** after shopping. The time in the aisles isn't modeled: the store's day starts, for the model, when the first customer comes to pay.
- **Three kinds of customer:** `basket`, `small_cart` and `big_cart`. On weekdays and Sundays 45% come with a basket, 35% with a small cart and 20% with a big cart; on Saturday, the week's big shop, 35%, 35% and 30%.
- Both sources feed [choose_line](model:servers.choose_line) through short queues. Nobody waits in them: `choose_line` takes no time.

## Choosing a line

[choose_line](model:servers.choose_line) is where a customer looks at the lines and picks one. It's a server that takes no time, with two jobs.

**First, its `sets` work out five attributes,** in order:

| Attribute | Formula | What it is |
|---|---|---|
| `t` | `now / 1 h` | Hours since the run started. |
| `hour` | `t - calendar.day_starts_at` | The hour of the day: 17.5 is 17:30. |
| `lanes_open` | the plan's lanes for this period, minus the cashiers on break | Regular lanes open right now. |
| `position` | `customers.offset + uniform(0, 1)` | Where the customer falls in the item counts for their kind. |
| `items` | `items_per_customer.items` | How many items they bring. |

- **The hour of the day** comes from a table, `calendar`, since formulas have no time of day: `now` counts from the start of the run. The table's rows are the hours each day starts (0, 24, 48...), and a table found by an attribute takes the last row at or below its value, so `calendar.day_starts_at` is the start of today.
- **Lanes open** read the table `day_plan` by the hour: it says which period of the day it is (morning, midday, afternoon, evening, late) and how many cashiers are on break. Each period's number of lanes is a variable (`lanes_morning`, `lanes_evening`...), so the plan is a set of [decisions](model:decisions.lanes_evening). The formula multiplies each period's flag (1 or 0) by its number of lanes, adds them up and takes off the breaks.
- **Items** are drawn from `items_per_customer`, a table of how many items customers bring, one block of rows per kind of customer. `position` is the kind's block (0 for baskets, 1 for small carts, 2 for big carts) plus a random share, and the table gives the item count at that share: a basket at position 0.40 has 5 items (the row at 0.330). This is the usual way of drawing from an observed distribution (the inverse of its cumulative shares), written as a table. See [Data and assumptions](data-and-assumptions.md).

**Then its routes pick the line.** A customer may use:

- **the express lane** with 10 items or fewer, while it's open (`express_on`);
- **the self-checkouts** with 20 items or fewer, while they're open (`self_on`);
- **regular lanes 1 to 5,** the first `lanes_open` of them;
- **the extra lane, lane 6,** once it's open (see below).

They join the one with the fewest customers among those, the first listed on a tie. "Fewest customers" counts those waiting and the one being served. For the self-checkouts, with one line for 4 stations, it's the customers there per station, `n_self / self_stations`: with 2 customers at 4 stations (0.5), an empty express lane (0) still wins, but 6 at the self-checkouts (1.5) beat 2 at a regular lane. The order of the routes breaks ties: the extra lane, the express lane, the self-checkouts, then lanes 1 to 5. A first version compared the self-checkouts' waiting customers (`n_self - self_stations`, negative while a station is free), and the self-checkouts took nearly every basket while the express lane stood idle: how customers judge a line matters as much as how many lines there are.

Each route is one lane's condition: the customer may use it, and for every other lane they may use, this one is no longer. For lane 2, shortened:

```yaml
- to: to_lane_2
  when: "(lanes_open >= 2) and (not (items <= 10 and express_on == 1) or n_lane_2 <= n_express) and ... and (not (lanes_open >= 1) or n_lane_2 <= n_lane_1) and ..."
```

The routes are long because the format has no rule for "the shortest among some connections": `shortest_queue` looks at all of them, and can't see past a connection to the line behind it. They were generated by a short script, so they all follow the same pattern; if you add a lane, add a term for it to every route.

**Line lengths are counted with variables.** Routes can't read how many parts a queue holds, but they can read variables. Each lane has one (`n_express`, `n_self`, `n_lane_1`...): the lane's `join_` server adds one as a customer joins, and the till takes one off when the customer leaves it. [join_lane_1](model:servers.join_lane_1) is a server that takes no time and does only that.

## Walking out

The first route sends a customer to [walked_out](model:sinks.walked_out) when **every** line they may use has at least `walk_out_at` customers (6), and a draw says so: half of the customers with a basket walk out then, a quarter of those with a small cart, a tenth of those with a big cart (`customers.walk_out`). People with a full cart have more to lose by leaving it. Nobody gives up once in a line: see [Not modeled](not-modeled.md).

## The extra lane

[Lane 6](model:servers.lane_6) is closed until every open regular line has at least `extra_at` customers (4): then a member of the floor staff opens it. It comes first in the routes, so the customer who finds the lines that long goes there. It stays open while it has customers (`n_lane_6 > 0` keeps it among the lanes customers may use), and closes when its line empties.

The issue suggested a lane whose queue is held (`hold: { until }`) until the other lines are long. That doesn't fit: a held queue keeps the customers who joined it until the condition holds again, so when the lines get shorter they would wait at a closed till while other lanes are free. Opening it in the routes does what a supervisor does: it opens when lines are long and closes when nobody is left.

## The tills

- **Regular lanes** [lane_1](model:servers.lane_1) to [lane_5](model:servers.lane_5), each one till with its own line ([line_lane_1](model:queues.line_lane_1)...). A lane closed by the plan just gets no customers. When a period ends or a break starts, the lane stops taking new customers but serves those in its line: the cashier puts up the "closed" sign.
- **The express lane** [express](model:servers.express), the same, for customers with 10 items or fewer.
- **The self-checkouts** [self_checkout](model:servers.self_checkout), 4 stations with one line ([line_self](model:queues.line_self)), the first free station taking the next customer. Customers scan their own items, more slowly than a cashier.
- **The attendant.** After a self-checkout, some customers need the [attendant](model:resources.attendant): a scan failed, an age check, an item to weigh (10% of those with a basket, 25% with a small cart). They go to [help](model:servers.help), which needs the attendant for about 45 seconds. There is one attendant by default, a resource with the store's hours.
- **Process times** are lognormal, one per kind of customer and lane. They come from the checkout lookup table: a start (greeting, the receipt), a scan time per item and a payment time by method. See [Data and assumptions](data-and-assumptions.md) for how, and for what this leaves out.
- All tills and the attendant follow the schedule `checkouts`, 08:00 to 22:00 with `finish_work`: at closing time they serve who's still in line, then stop. Their *busy* is a share of those hours.

## What's measured

- **Each line** ([line_lane_1](model:queues.line_lane_1) and the others) reports its waiting time and the share served within 5 minutes (`target_wait`).
- **[walked_out](model:sinks.walked_out)** counts the customers who left, per week (`throughput_per: week`); [paid](model:sinks.paid) counts those served, and their time at the checkouts (*time in system*).
- **Two measures followed over time:** `staff_cost`, what the staff cost per week, and `checkouts_busy`, how many tills are serving at once. `staff_cost` is the plan's lane hours (4 hours of morning, 3 of midday, 2 of afternoon, 4 of evening, 1 late, each times its lanes), plus 14 hours a day for the express cashier and each attendant, times 7 days and the hourly `wage`, plus the hours lane 6 spends serving (`lane_6.parts` is 1 while it serves). See [Results and how to read them](results.md).
