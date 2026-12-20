# Results and how to read them

The numbers on this page come from the template's own runs: four weeks, 20 replications, with the plan the store uses now (2, 4, 3, 5 and 2 regular lanes by period, the express lane, 4 self-checkouts and one attendant). Means are given with their 95% confidence interval (±) where it matters. Your runs will match them as long as the model and seed are unchanged.

## The key results

| Result | Value |
|---|---|
| Wait for a regular lane (lane 1) | 119 s ± 3 |
| Served within 5 minutes (lane 1) | 89.0% |
| Wait at the extra lane | 560 s ± 21 |
| Wait for the express lane | 13 s |
| Wait for a self-checkout | under 1 s |
| Customers who walked out | 16.9 a week ± 0.9 |
| Customers served at the extra lane | 211 a week |
| Cashier busy (lane 1) | 77% |
| Tills serving at once | 1.5 on average over the week, 7 at most |
| Attendant busy | 5% |
| Staff cost | R$ 11,920 a week |

## Where the customers go

Of about 8,860 customers a week:

| Lane | Customers a week | Mean wait | Within 5 minutes |
|---|---|---|---|
| Self-checkouts | 1,984 | under 1 s | 100% |
| Express | 2,186 | 13 s | 100% |
| Lane 1 | 1,653 | 119 s | 89% |
| Lane 2 | 1,314 | 77 s | 93% |
| Lanes 3 to 5 | 1,495 | 5 to 32 s | |
| Lane 6 (extra) | 211 | 560 s | 48% |
| Walked out | 17 | | |

**The waiting is for the carts.** Customers with a basket have the express lane and the self-checkouts as well as the regular lanes, so they hardly wait anywhere: 19 s on average even at lane 1, where big carts wait 163 s. That's the first thing to read in a checkout study: the average wait hides who waits.

**The self-checkouts are the least busy tills:** 19% of the time, against 77% at lane 1. Customers count heads (see [How it's modeled](how-its-modeled.md)), and 4 people at 4 stations look like a longer line than one person at a till, so baskets that could be through a self-checkout at once wait at the express lane or a regular lane instead.

**Lanes aren't equal either.** Lane 1 is open all day and gets ties, so it's the busiest and has the longest waits; lane 5 opens only in the evening and serves about 230 customers a week. A wait of 119 s at lane 1 is the regular lanes' worst case, which is why it's a key result.

## When the waits happen

The mean waits are averages over a week of very different hours. The event log of the first replication, by day and the hour the customer joined the line (the mean wait at lanes 1 to 5 over the four weeks, in minutes):

| | 08 | 09 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Mon | 0.1 | 0.2 | **3.0** | 2.3 | 0.5 | 0.2 | 0.1 | 0.2 | 1.9 | 0.1 | 0.5 | 0.4 | 0.1 | 0.5 |
| Fri | 0.2 | 0.8 | **3.3** | 2.9 | 0.3 | 0.5 | 0.2 | 0.2 | 1.2 | 0.3 | 0.6 | 0.4 | 0.1 | 0.3 |
| Sat | 1.0 | 3.0 | **24.0** | **27.6** | **11.2** | 3.2 | 1.6 | 2.4 | 6.1 | 0.5 | 0.2 | 0.1 | 0.1 | 0.7 |
| Sun | 0.1 | 1.4 | **9.6** | **5.0** | 0.6 | 0.5 | 0.1 | 0.1 | 0.5 | 0.0 | 0.0 | 0.0 | 0.0 | 0.1 |

(Tuesday to Thursday look like Monday.) Three things show:

- **The breaks.** 10:00 and 16:00 stand out every day: the morning shift's breaks take the second lane away in the morning rush, and the evening shift's take one at 16:00.
- **Weekend mornings.** The plan is the same every day, made for weekdays. On Saturday and Sunday the morning is the busiest time of the week, with 2 lanes (1 during the breaks): on Saturday from 10:00 to 12:00 the carts at the regular lanes wait about 25 minutes. Most of the week's long waits and walk-outs happen then.
- **Weekday evenings are fine.** With 5 lanes from 17:00, waits stay under a minute even at the 18:00 peak: the evening has more lanes than it needs.

The extra lane opens almost only at those times: Saturday from 09:00 to 13:00 and at 16:00, Sunday from 10:00 to 12:00, and at 10:00 on weekdays. That's also why its wait is long (560 s, and 10% wait more than 25 minutes): it opens only when every line is already long, and big carts, which can't go anywhere else, fill it.

## Cost and use of the staff

- **Staff cost:** R$ 11,920 a week. Lane hours from the plan: 48 a day, plus 14 for the express cashier and 14 for the attendant, 76 hours a day at R$ 22. The extra lane adds about R$ 220: it serves 9.9 hours a week.
- **Cashier busy** is a share of the store's 14 hours: lane 1 77%, lane 2 58%, lane 3 30%, lane 4 22%, lane 5 9%. Lanes 3 to 5 are only open in some periods, so their share of the hours they're open is higher, but it shows what each extra lane does.
- **Tills serving at once,** a measure followed over time (`checkouts_busy`), averages 1.5 over the whole week, nights included; at most 7 are busy at once.
- **The attendant is busy 5%** of the time and customers almost never wait for them (under 0.1% of the time). One attendant is plenty for 4 stations.
- **Overtime** is small: lane 1 works about 10 minutes a week after 22:00, serving the last line.

## Reading the confidence intervals

- With 20 replications the waits are known to a few percent (lane 1: ± 3 s), and the cost to a few reais: it barely varies, since it's the plan's hours.
- **Walk-outs are rare,** about 17 a week, and most come on Saturday mornings; their ± 0.9 is 6%. The report's replications check asks for 25 replications for ± 5%. For decisions that change walk-outs a lot, 20 are enough to see the difference; for a small one, compare the scenarios on the Simulation page, which uses the same random numbers for both.
- The run's warm-up check suggests a week. The store starts each day empty, so no warm-up is needed: see [Data and assumptions](data-and-assumptions.md).

## The answer, in short

The plan the store uses now keeps 89% of lane 1's customers within 5 minutes and costs R$ 11,920 a week. It has lanes where they aren't needed (weekday evenings, the express lane next to the self-checkouts) and lacks them where they are (weekend mornings, the breaks). Moving one lane from the evening to the morning and closing the express lane costs R$ 9,710 a week, R$ 2,210 less, and lane 1's wait falls from 119 s to 98 s. See [Try this](try-this.md).
