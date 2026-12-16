# Try this

Each decision on the Simulation page, what it does, and what the template's runs give (four weeks, 20 replications, against the plan the store uses now). The table at the end puts them side by side.

## Regular lanes by period

[Morning](model:decisions.lanes_morning), [midday](model:decisions.lanes_midday), [afternoon](model:decisions.lanes_afternoon), [evening](model:decisions.lanes_evening) and [late](model:decisions.lanes_late): how many of lanes 1 to 5 are open in each period. Each lane-hour costs R$ 22, so a lane in the morning (4 hours) costs R$ 616 a week, and the same in the evening.

- **One lane fewer in the evening (5 to 4):** R$ 616 a week less, and lane 1's wait goes from 102 s to 107 s, within the noise of what customers notice. The fifth evening lane serves about 30 customers a day. *Teaches:* a lane that's almost always idle still costs its full hours; look at each lane's *busy* before adding one.
- **One lane fewer at midday (4 to 3):** R$ 440 less, but lane 1's wait rises to 117 s and walk-outs to 19 a week. Lunch is busier than it looks from a weekday.
- **One lane more in the morning (2 to 3), one fewer in the evening:** the same hours, R$ 100 less in all (the extra lane is needed less), and lane 1's wait falls from 102 s to 61 s, walk-outs from 15 a week to 1. *Teaches:* where the hours go matters more than how many there are. The morning loses a lane to the breaks, and weekend mornings are the week's busiest.

## Express lane

[Express lane](model:decisions.express): open all day, or closed.

- **Closed:** about R$ 2,150 a week less (14 hours a day of a cashier), and lane 1's wait doesn't get worse (97 s). Its customers, with 10 items or fewer, go to the self-checkouts, whose wait rises from 1 s to 4 s. *Teaches:* an express lane next to self-checkouts serves the same customers twice. It made sense before the self-checkouts; with them, it's the first thing to question.
- Try it with the self-checkouts closed too, and the express lane becomes essential again.

## Self-checkouts and attendants

[Self-checkouts](model:decisions.self_checkout): 4 stations with 1 attendant, 6 stations with 1 or 2 attendants, or closed.

- **Closed:** the 2,400 customers a week who used them go to the express lane and the regular lanes. Lane 1's wait doubles (214 s), walk-outs go from 15 to 130 a week, the extra lane serves 480 customers a week, and the cost falls by only R$ 1,900 (the attendant's wage, less the extra lane's hours). *Teaches:* the self-checkouts take a third of the customers for one person's wage.
- **6 stations, 1 attendant:** nothing changes that matters (the self-checkout wait goes from 1 s to under 0.1 s). With 4 stations busy 21% of the time, there's no queue to remove. Stations aren't priced in the model: see [Not modeled](not-modeled.md).
- **6 stations, 2 attendants:** one attendant is busy 5% of the time already, so the second costs R$ 2,156 a week for nothing. In a store with many more help calls (an age check on every beer, a scale at every station), the attendant's *busy* and the help server's *waiting for resources* are where it would show.

## Opening the extra lane

[Open the extra lane when every regular line has this many customers](model:decisions.extra_at): 4 now, counting the customer being served.

- **At 3:** the extra lane opens sooner and serves 197 customers a week instead of 160; lane 1's wait falls to 90 s, for about R$ 30 a week more. Walk-outs don't change: they happen when even the extra lane is long.
- **At 10 (about never):** lane 1's wait rises to 154 s, the share within 5 minutes falls from 91% to 86%, and walk-outs go from 15 to 26 a week. Even "never" still opens the lane 94 times a week: on Saturday mornings lines of 10 happen.
- *Teaches:* a flexible lane is a cheap way to absorb peaks, but it treats a symptom. When the extra lane opens at the same hours every week, those hours need a lane in the plan.

## Putting it together

The plan the store uses now, against some changes (means of 20 replications; the costs vary by a few reais):

| Plan | Lane 1 wait | Within 5 min (lane 1) | Walked out a week | Extra lane customers a week | Staff cost a week |
|---|---|---|---|---|---|
| **Now** (2, 4, 3, 5, 2; express; 4 self, 1 attendant) | 102 s | 91% | 15 | 160 | R$ 11,880 |
| Evening 4 | 107 s | 91% | 15 | 162 | R$ 11,260 |
| Midday 3 | 117 s | 90% | 19 | 183 | R$ 11,440 |
| Morning 3, evening 4 | 61 s | 95% | 1 | 68 | R$ 11,780 |
| Express closed | 97 s | 92% | 15 | 169 | R$ 9,730 |
| **Morning 3, evening 4, express closed** | 63 s | 95% | 1 | 76 | R$ 9,630 |
| Self-checkouts closed | 214 s | 84% | 130 | 479 | R$ 9,970 |
| Extra lane at 3 | 90 s | 93% | 14 | 197 | R$ 11,910 |
| Extra lane at 10 | 154 s | 86% | 26 | 94 | R$ 11,810 |

The second plan in bold is the answer to the template's question so far: R$ 2,250 a week less than now, with shorter waits and almost no walk-outs.

## Going further

- **A plan for the weekend.** The plan is the same every day, and the waits that are left are on Saturday and Sunday mornings. `day_plan.csv` is found by the hour of the day; found by the hour of the week instead (the `calendar` table can give the start of each week as it gives each day's), it could hold a different plan for each day.
- **Change the assumptions you're least sure of:** `walk_out_at` and the walk-out shares in `customer_types.csv`, or the `wage`. If the best plan changes when they do, that's worth knowing before deciding.
- **Find the cheapest plan that keeps lane 1 within 5 minutes for 95% of customers:** on the Simulation page, **Try every value** on the period decisions, with the staff cost as the key result.
