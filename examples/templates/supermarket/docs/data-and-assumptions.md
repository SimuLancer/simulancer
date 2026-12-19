# Data and assumptions

The inputs of a checkout study, as a store would collect them, in the folder `data/`. Five of the files are read by the model; one is the data its checkout times were worked out from. All the numbers are illustrative: typical of a mid-sized store, not taken from any real one. Replace them with your own and the model follows (see the last section for what needs a change in the model too).

| File | What it holds | Read by the model |
|---|---|---|
| `arrivals_by_hour.csv` | Customers reaching the checkouts per hour, by kind of day | Yes, by both sources |
| `items_per_customer.csv` | How many items customers bring, by kind | Yes, table `items_per_customer` |
| `customer_types.csv` | Each kind's row in the item table, and how they behave | Yes, table `customers` |
| `checkout_times.csv` | The lookup table: start, scan per item, payment by method | No: worked into the process times |
| `day_plan.csv` | Periods of the day, and cashiers on break | Yes, table `day_plan` |
| `calendar.csv` | The hour each day starts | Yes, table `calendar` |

## Arrivals: `arrivals_by_hour.csv`

Customers who come to pay, per hour, from 08:00 to 22:00. In a store, these come from the tickets: the time each sale was opened, counted per hour and averaged over a few weeks of each kind of day.

| | Mon to Thu | Fri | Sat | Sun |
|---|---|---|---|---|
| A day | 1,220 | 1,400 | 1,520 | 1,055 |
| Busiest hour | 18:00, 140 | 18:00, 165 | 11:00, 165 | 11:00, 150 |

Weekdays have a lunch peak and a bigger evening peak, after work. Saturday is busy from 10:00 to 14:00 and stays busy all afternoon; Sunday is a morning day. About 8,850 customers a week.

The sources read these numbers from the file itself: [shoppers](model:sources.shoppers) takes the `mon_thu` column from Monday to Thursday, `fri` on Friday and `sun` on Sunday, and [saturday](model:sources.saturday) takes `sat`. A new count of customers is a new file, with no change to the model. Within each hour, arrivals are random (a Poisson process), so each replication sees a different day with the same averages.

**The kinds of customer:** 45% with a basket, 35% with a small cart and 20% with a big cart, except on Saturday (35%, 35%, 30%), when families do the week's shopping.

## Items per customer: `items_per_customer.csv`

| Kind | Items | Mean | 10 or fewer | 20 or fewer |
|---|---|---|---|---|
| Basket | 1 to 20 | 7 | 85% | 100% |
| Small cart | 8 to 40, in steps of 2 | 20 | 5% | 63% |
| Big cart | 25 to 100, in steps of 5 | 54 | none | none |

The file is the cumulative distribution of each kind, one block of rows after the other: `position` is the kind's number (basket 0, small cart 1, big cart 2) plus the share of that kind's customers with fewer items than the row's `items`. The first rows:

```text
position,items
0.000,1
0.010,2
0.074,3
0.192,4
...
1.000,8        <- small carts start here
```

So 1% of baskets have 1 item, 6.4% have 2, and so on. [choose_line](model:servers.choose_line) draws `position` as the customer's kind plus a uniform share, and the table, found by that attribute, gives the row at or below it. A store gets this from its tickets: items per ticket, split by whether the customer took a basket or a cart (or, without that, by ranges of items).

## How customers behave: `customer_types.csv`

| Kind | `offset` | `walk_out` | `help` |
|---|---|---|---|
| Basket | 0 | 0.5 | 0.10 |
| Small cart | 1 | 0.25 | 0.25 |
| Big cart | 2 | 0.1 | 0.40 |

- `offset` is the kind's block in `items_per_customer`.
- `walk_out` is the share who walk out when every line they may use has 6 customers or more (`walk_out_at`). People with a basket leave it easily; a full cart is an hour of shopping. This is the hardest number to get, and one to try at other values: see [Try this](try-this.md).
- `help` is the share who need the attendant after a self-checkout. Big carts never get there (more than 20 items), so their 0.40 is never used.

## The checkout lookup table: `checkout_times.csv`

| Step | At a cashier | At a self-checkout |
|---|---|---|
| Start (greeting, CPF on the receipt, bags) | 15 s ± 5 | 20 s ± 8 |
| Scan, per item | 3.0 s ± 0.8 | 5.5 s ± 1.5 |
| Pay by card | 35 s ± 12 (60%) | 40 s ± 15 (70%) |
| Pay by Pix | 45 s ± 15 (25%) | 50 s ± 18 (30%) |
| Pay in cash | 70 s ± 25 (15%) | not taken |

A customer's checkout time is the start, plus their items times the scan time per item, plus the payment of the method they use. Each step is lognormal with that mean and standard deviation. In a store, the scan rate and payment times come from the till's log (the time between the first and last item, and from the total to the receipt); the shares by method from the sales.

**How the model uses it.** The model can't compute a process time from a customer's own items (see [Not modeled](not-modeled.md)), so the times were worked out ahead, by drawing 40,000 customers of each kind from the item table and adding up their steps. For each lane, only the customers who can use it count: those with 10 items or fewer at the express lane, 20 or fewer at the self-checkouts. The result, as mean ± standard deviation, fitted as a lognormal:

| Kind | Regular lane | Express lane | Self-checkout |
|---|---|---|---|
| Basket | 78 s ± 23 | 74 s ± 21 | 100 s ± 28 |
| Small cart | 117 s ± 28 | 86 s ± 20 | 150 s ± 26 |
| Big cart | 220 s ± 52 | (never) | (never) |

These are the process times of [lane_1](model:servers.lane_1) to [lane_6](model:servers.lane_6), [express](model:servers.express) and [self_checkout](model:servers.self_checkout). A big cart takes three times as long as a basket at a cashier; a basket takes about a third longer at a self-checkout than with a cashier. Help from the attendant takes 45 s ± 25 more, at [help](model:servers.help).

## The day plan: `day_plan.csv`

| From | Period | Cashiers on break |
|---|---|---|
| 08:00 | morning | |
| 10:00 | morning | 1 (the morning shift's breaks, one at a time) |
| 11:00 | morning | |
| 12:00 | midday | |
| 15:00 | afternoon | |
| 16:00 | afternoon | 1 (the evening shift's breaks) |
| 17:00 | evening | |
| 21:00 | late | |
| 22:00 | closed | |

The file has one column per period, 1 while it's that period, and a column `breaks`. With the regular lanes per period (the decisions), [choose_line](model:servers.choose_line) works out the lanes open: from 10:00 to 11:00, with 2 lanes in the morning, only lane 1 takes new customers. Two shifts are assumed, 08:00 to 15:00 and 15:00 to 22:00; each cashier's break is 30 minutes, so two breaks fill the hour.

**The plan the store uses now,** and the model's starting point:

| | Morning | Midday | Afternoon | Evening | Late |
|---|---|---|---|---|---|
| Regular lanes | 2 | 4 | 3 | 5 | 2 |

Plus the express lane and the attendant, all day. The same plan every day of the week.

## The calendar: `calendar.csv`

Rows of `hours_from_start` and `day_starts_at`, both 0, 24, 48... for 371 days. It's there only because formulas have no time of day: see [How it's modeled](how-its-modeled.md).

## Other assumptions

- **Wages:** R$ 22 an hour for a cashier or an attendant, with charges (variable `wage`). Every open lane costs its hours, busy or not; the extra lane costs only the hours it serves, as the floor staff would be at work anyway.
- **No warm-up:** the store opens empty every morning and closes empty every night, so every day starts the same way. The run's warm-up check suggests a week, as it does for any model with weekly patterns; it isn't needed here, since nothing carries over from one day to the next.
- **Four weeks, 20 replications:** 80 weeks of the store, enough for the wait at lane 1 to ± 3% and the staff cost to ± 0.1%. Walk-outs are rare (about 15 a week) and vary more: ± 7%, where 36 replications would give ± 5%.

## Changing the data

- **A new item distribution, wages or walk-out shares:** edit the files; the model reads them.
- **New checkout times:** work out the lognormal for each kind and lane again, as above, and change the process times.
- **New arrival rates:** edit `arrivals_by_hour.csv`; the sources read it. A new kind of day is a new column, named in the sources' `days`.
- **A new day plan:** edit `day_plan.csv`; if the periods change, change the variables and the `staff_cost` measure's hours to match.
