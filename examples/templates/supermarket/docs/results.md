# Results and how to read them

The numbers on this page come from the template's own runs: four weeks, 20 replications, with the plan the store uses now (2, 4, 3, 5 and 2 regular lanes by period, the express lane, 4 self-checkouts and one attendant). Means are given with their 95% confidence interval (±) where it matters. Your runs will match them as long as the model and seed are unchanged.

## The key results

| Result | Value |
|---|---|
| Wait for a regular lane (lane 1) | 102 s ± 3 |
| Served within 5 minutes (lane 1) | 90.9% |
| Wait at the extra lane | 587 s ± 31 |
| Wait for the express lane | 1 s |
| Wait for a self-checkout | 1 s |
| Customers who walked out | 14.5 a week ± 1.2 |
| Customers served at the extra lane | 161 a week |
| Cashier busy (lane 1) | 75% |
| Tills serving at once | 1.4 on average over the week, 6.9 at most |
| Attendant busy | 5% |
| Staff cost | R$ 11,880 a week |

## Where the customers go

Of about 8,850 customers a week:

| Lane | Customers a week | Mean wait | Within 5 minutes |
|---|---|---|---|
| Self-checkouts | 2,395 | 1 s | 100% |
| Express | 1,940 | 1 s | 100% |
| Lane 1 | 1,647 | 102 s | 91% |
| Lane 2 | 1,277 | 62 s | 95% |
| Lanes 3 to 5 | 1,426 | 1 to 21 s | |
| Lane 6 (extra) | 161 | 587 s | 45% |
| Walked out | 15 | | |

**Half the customers never meet a cashier.** Customers with a basket have the express lane and the self-checkouts as well as the regular lanes, and those are almost never busy, so baskets hardly wait anywhere: half a second on average even at lane 1. **The waiting is for the carts:** at lane 1, big carts wait 140 s on average. That's the first thing to read in a checkout study: the average wait hides who waits.

**Lanes aren't equal either.** Lane 1 is open all day and gets ties, so it's the busiest (75% of the store's hours) and has the longest waits; lane 5 opens only in the evening and serves a few hundred a week. A wait of 102 s at lane 1 is the regular lanes' worst case, which is why it's a key result.

## When the waits happen

The mean waits are averages over a week of very different hours. The event log of the first replication, by day and hour (the mean wait at the regular lanes, in minutes):

| | 08 | 09 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Mon | 0.1 | 0.2 | **1.6** | 1.0 | 0.3 | 0.3 | 0.0 | 0.2 | 0.7 | 0.1 | 0.1 | 0.3 | 0.0 | 0.4 |
| Fri | 0.2 | 0.4 | **1.9** | 1.2 | 0.2 | 0.3 | 0.1 | 0.2 | 1.2 | 0.1 | 0.4 | 0.2 | 0.2 | 0.9 |
| Sat | 0.5 | 2.0 | **3.1** | **3.1** | **2.6** | 1.8 | 0.5 | 1.5 | 2.3 | 0.3 | 0.0 | 0.3 | 0.1 | 0.7 |
| Sun | 0.4 | 1.3 | **2.1** | **2.3** | 0.8 | 0.2 | 0.1 | 0.1 | 0.5 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |

(Tuesday to Thursday look like Monday.) Three things show:

- **The breaks.** 10:00 and 16:00 stand out every day: the morning shift's breaks take the second lane away in the morning rush, and the evening shift's take one at 16:00.
- **Weekend mornings.** The plan is the same every day, made for weekdays. On Saturday and Sunday the morning is the busiest time of the week, with 2 lanes (1 during the breaks).
- **Weekday evenings are fine.** With 5 lanes from 17:00, waits stay under half a minute even at the 18:00 peak: the evening has more lanes than it needs.

The extra lane opens almost only at those times: Saturday from 10:00 to 13:00 and at 16:00, Sunday from 10:00 to 12:00, and at 10:00 on weekdays. That's also why its wait is long (587 s, and 10% wait more than 26 minutes): it opens only when every line is already long, and big carts, which can't go anywhere else, fill it.

## Cost and use of the staff

- **Staff cost:** R$ 11,880 a week. Lane hours from the plan: 48 a day, plus 14 for the express cashier and 14 for the attendant, 76 hours a day at R$ 22. The extra lane adds about R$ 170: it serves 7.8 hours a week.
- **Cashier busy** is a share of the store's 14 hours: lane 1 75%, lane 2 56%, lane 3 29%, lane 4 20%, lane 5 8%. Lanes 3 to 5 are only open in some periods, so their share of the hours they're open is higher, but it shows what each extra lane does.
- **Tills serving at once,** a measure followed over time (`checkouts_busy`), averages 1.4 over the whole week, nights included; at most about 7 are busy at once.
- **The attendant is busy 5%** of the time and customers almost never wait for them (0.2% of the time). One attendant is plenty for 4 stations.
- **Overtime** is small: lane 1 works about 10 minutes a week after 22:00, serving the last line.

## Reading the confidence intervals

- With 20 replications the waits are known to a few percent (lane 1: ± 3 s), and the cost to a few reais: it barely varies, since it's the plan's hours.
- **Walk-outs are rare,** about 15 a week, and most come on Saturday mornings; their ± 1.2 is 9%. The report's replications check asks for 58 replications for ± 5%. For decisions that change walk-outs a lot, 20 are enough to see the difference; for a small one, compare the scenarios on the Simulation page, which uses the same random numbers for both.
- The run's warm-up check suggests a week. The store starts each day empty, so no warm-up is needed: see [Data and assumptions](data-and-assumptions.md).

## The answer, in short

The plan the store uses now keeps 91% of lane 1's customers within 5 minutes and costs R$ 11,880 a week. It has lanes where they aren't needed (weekday evenings, the express lane next to the self-checkouts) and lacks them where they are (weekend mornings, the breaks). Moving one lane from the evening to the morning and closing the express lane costs R$ 9,630 a week, R$ 2,250 less, and lane 1's wait falls from 102 s to 63 s. See [Try this](try-this.md).
