# Try this

Each decision on the Simulation page, what it does, and what the template's runs give (four weeks, 20 replications, against the plan the store uses now). The table at the end puts them side by side.

## Regular lanes by period

[Morning](model:decisions.lanes_morning), [midday](model:decisions.lanes_midday), [afternoon](model:decisions.lanes_afternoon), [evening](model:decisions.lanes_evening) and [late](model:decisions.lanes_late): how many of lanes 1 to 5 are open in each period. Each lane-hour costs R$ 22, so a lane in the morning (4 hours) costs R$ 616 a week, and the same in the evening.

- **One lane fewer in the evening (5 to 4):** R$ 616 a week less, and lane 1's wait goes from 119 s to 128 s, within the noise of what customers notice. The fifth evening lane serves about 30 customers a day. *Teaches:* a lane that's almost always idle still costs its full hours; look at each lane's *busy* before adding one.
- **One lane fewer at midday (4 to 3):** R$ 430 less, but lane 1's wait rises to 140 s and walk-outs to 22 a week. Lunch is busier than it looks from a weekday.
- **One lane more in the morning (2 to 3), one fewer in the evening:** the same hours, R$ 110 less in all (the extra lane is needed less), and lane 1's wait falls from 119 s to 79 s, walk-outs from 17 a week to 1. *Teaches:* where the hours go matters more than how many there are. The morning loses a lane to the breaks, and weekend mornings are the week's busiest.

## Express lane

[Express lane](model:decisions.express): open all day, or closed.

- **Closed:** about R$ 2,090 a week less (14 hours a day of a cashier), and lane 1's wait rises only from 119 s to 129 s. Its customers, with 10 items or fewer, go mostly to the self-checkouts (3,050 a week instead of 1,980), whose wait rises from under a second to 2 s, and the extra lane serves 298 a week instead of 211. *Teaches:* an express lane next to self-checkouts serves the same customers twice. It made sense before the self-checkouts; with them, it's the first thing to question.
- Try it with the self-checkouts closed too, and the express lane becomes essential again.

## Self-checkouts and attendants

[Self-checkouts](model:decisions.self_checkout): 4 stations with 1 attendant, 6 stations with 1 or 2 attendants, or closed.

- **Closed:** the 1,980 customers a week who used them go to the express lane and the regular lanes. Lane 1's wait nearly doubles (223 s), walk-outs go from 17 to 135 a week, the extra lane serves 490 customers a week, and the cost falls by only R$ 1,930 (the attendant's wage, less the extra lane's hours). *Teaches:* the self-checkouts take a fifth of the customers for one person's wage, and keep the lines short for everyone else.
- **6 stations, 1 attendant:** nothing changes: the same customers go there, since they count heads and more stations don't make the line look shorter, and the stations are busy 12% of the time instead of 19%. With 4 stations there was no queue to remove. Stations aren't priced in the model: see [Not modeled](not-modeled.md).
- **6 stations, 2 attendants:** one attendant is busy 5% of the time already, so the second costs R$ 2,156 a week for nothing. In a store with many more help calls (an age check on every beer, a scale at every station), the attendant's *busy* and the help server's *waiting for resources* are where it would show.

## Opening the extra lane

[Open the extra lane when every regular line has this many customers](model:decisions.extra_at): 4 now, counting the customer being served.

- **At 3:** the extra lane opens sooner and serves 264 customers a week instead of 211; lane 1's wait falls to 107 s, for about R$ 50 a week more. Walk-outs barely change: they happen when even the extra lane is long.
- **At 10 (about never):** lane 1's wait rises to 176 s, the share within 5 minutes falls from 89% to 84%, and walk-outs go from 17 to 29 a week. Even "never" still opens the lane for 117 customers a week: on Saturday mornings lines of 10 happen.
- *Teaches:* a flexible lane is a cheap way to absorb peaks, but it treats a symptom. When the extra lane opens at the same hours every week, those hours need a lane in the plan.

## Putting it together

The plan the store uses now, against some changes (means of 20 replications; the costs vary by a few reais):

| Plan | Lane 1 wait | Within 5 min (lane 1) | Walked out a week | Extra lane customers a week | Staff cost a week |
|---|---|---|---|---|---|
| **Now** (2, 4, 3, 5, 2; express; 4 self, 1 attendant) | 119 s | 89% | 17 | 211 | R$ 11,920 |
| Evening 4 | 128 s | 88% | 17 | 213 | R$ 11,310 |
| Midday 3 | 140 s | 87% | 22 | 242 | R$ 11,490 |
| Morning 3, evening 4 | 79 s | 93% | 1 | 103 | R$ 11,810 |
| Express closed | 129 s | 88% | 20 | 298 | R$ 9,830 |
| **Morning 3, evening 4, express closed** | 98 s | 91% | 3 | 178 | R$ 9,710 |
| Self-checkouts closed | 223 s | 83% | 135 | 493 | R$ 9,990 |
| Extra lane at 3 | 107 s | 92% | 16 | 264 | R$ 11,970 |
| Extra lane at 10 | 176 s | 84% | 29 | 117 | R$ 11,830 |

The second plan in bold is the answer to the template's question so far: R$ 2,210 a week less than now, with shorter waits and few walk-outs. Morning 3, evening 4 with the express lane kept open waits less still (79 s), for R$ 2,100 a week more.

## Going further

- **A plan for the weekend.** The plan is the same every day, and the waits that are left are on Saturday and Sunday mornings. Formulas read the day of the week, so `lanes_open` could take a weekend plan from variables of its own: `if(weekday >= sat, lanes_weekend_morning, lanes_morning)`, and the `staff_cost` measure's hours to match.
- **Change the assumptions you're least sure of:** `walk_out_at` and the walk-out shares in `customer_types.csv`, or the `wage`. If the best plan changes when they do, that's worth knowing before deciding.
- **Find the cheapest plan that keeps lane 1 within 5 minutes for 95% of customers:** on the Simulation page, **Try every value** on the period decisions, with the staff cost as the key result.
