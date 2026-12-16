# Try this

Experiments to run on the Simulation page (**+ New scenario**, pick the decisions, then compare with the current plan), and a few on the Modeling page. The numbers are from the template's runs (30 replications); [Results and how to read them](results.md) explains each result.

## 1. Take the extra lane away

Set [Lanes open by period](model:decisions.lanes) to *no extra lane*. The regular line can't keep up from 05:00: the mean wait goes from 4.4 to 16.1 minutes, the longest from 13.4 to 36.5, and passengers at risk from 8 to about 260 a morning, 88 of them airside after their gate closed. It saves 7 screener hours.

Watch it in the animation: the regular line grows from about 05:00 and doesn't shrink until after 06:30, when arrivals fall below what four lanes can do.

## 2. A fifth regular lane instead of the extra lane

*2, 5, then 3 regular lanes; no extra lane (same staff)*: the same people, the same hours, a lane more for regular passengers and none shared. Everyone waits less than 15 minutes in every replication, the longest wait falls to 8.3 minutes, and about 1 passenger a morning is at risk.

Then add *Fast-track share: 25%* to the same scenario. The regular line is almost empty (0.3 minutes), but the single fast-track lane can't cope: fast-track passengers wait 4.9 minutes in their line, and then longer in front of the X-ray, and 154 passengers a morning are at risk, most of them with fast track. With the extra lane (*current* plan) and 25% fast track, only 21 are. A shared lane is worth it when the fast-track lane is the one that fills.

## 3. Feed the extra lane better (Modeling page)

The officers send passengers to the extra lane while fewer than [`extra_limit`](model:variables.extra_limit) are in it. Change it from 6 to 8 or 10 under *Definitions*, *Variables*, and run:

| `extra_limit` | Within 15 min | Wait | Longest | At risk | Extra lane busy |
|---|---|---|---|---|---|
| 6 | 98.1% | 4.4 min | 13.4 min | 8.0 | 67% |
| 8 | 99.6% | 3.8 min | 11.6 min | 4.7 | 75% |
| 10 | 100% | 3.4 min | 10.8 min | 3.2 | 78% |

Same lanes, same staff: only the rule changes. The extra lane's divest places sit empty less often. A real officer at the head of the line does something similar by eye; the model needs the rule written down.

## 4. Fewer searchers, more lanes

Combine *2, 5, then 3 regular lanes* with *Bag searchers: fewer at the peak*: 117.5 staff hours instead of 124.5, and still everyone within 15 minutes (2.5 minutes on average, 8.3 at the longest), 3.2 ± 1.9 passengers at risk. Fewer searchers alone, with the current lanes, put more passengers at risk (11 instead of 8), because bags then wait for a searcher and the X-rays stop. Two searchers per lane add 41.5 hours and change nothing.

## 5. Call late passengers forward (Modeling page)

Many checkpoints take passengers whose flight is close to the front of the line. In the model, that's the regular line's order: open [the regular line](model:queues.regular_line) and set *which part goes next* to the lowest `departure`, or in the model file:

```yaml
regular_line: { from: passengers, to: regular_check, target_wait: "15 min", order: { lowest: departure } }
```

Nobody is at risk any more (0 in every replication), and the mean wait is the same (4.4 minutes). But those who came early pay for it: the longest wait jumps to 93 minutes, and the share within 15 minutes falls to 90%. It's a choice of who waits, not less waiting.

## 6. Change the passengers

- **Fewer with fast track** (*8%*): 7% of all passengers move to the regular line, and with the current lanes 75% wait less than 15 minutes, with 52 at risk. Even five regular lanes then leave the longest wait just over 15 minutes (15.3).
- **Your own morning:** replace `data/passengers.csv` with your arrivals (see [Data and assumptions](data-and-assumptions.md)). Keep it sorted by arrival and the row numbers in order. Change the periods of the lanes and staff to fit, and look at the longest wait and the passengers at risk first.

## Questions to try next

- When can the peak shift (04:30 to 08:00) end, and how many lanes does the day shift need after the bank of departures?
- What does a family lane (a lane only for families, with more divest places) do to the families' time through security?
- What if 20% of bags are pulled instead of 12% (a new rule on liquids, say)? Change the X-rays' routing weights on the Modeling page.

Next: [Not modeled](not-modeled.md).
