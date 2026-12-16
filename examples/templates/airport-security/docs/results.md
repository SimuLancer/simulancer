# Results and how to read them

The numbers on this page come from the template's own runs: 30 replications of the morning, with the seed in the model, as means with their 95% confidence interval (±). Your runs give the same numbers until you change the model. All of them are illustrative, like the data: see [Data and assumptions](data-and-assumptions.md).

## The current plan

| Result | Mean | |
|---|---|---|
| Waited at most 15 minutes in the regular line | 98.1% | ± 1.7 points |
| Wait in the regular line | 4.4 min | ± 0.3 min |
| Wait in the regular line, families | 4.4 min | ± 0.3 min |
| Longest wait in the regular line | 13.4 min | ± 0.8 min |
| Wait in the fast-track line (and crew) | about 1 s | |
| Time through security, regular | 8.6 min | ± 0.3 min |
| Time through security, families | 11.2 min | ± 0.3 min |
| Time through security, fast track | 3.9 min | ± 0.1 min |
| Time through security, crew | 2.8 min | ± 0.1 min |
| Passengers at risk of missing their flight | 8.0 a morning | ± 2.7 |
| Passengers airside after their gate closed | 0.07 a morning | ± 0.09 |
| Regular lanes busy (X-ray) | 54% | |
| Fast-track lane busy (X-ray) | 33% | |
| Extra lane busy (X-ray) | 67% | |
| Bag searchers busy | 35% | ± 1 point |
| Staff hours | 124.5 | |

So the current plan nearly answers the question: through the peak, 98% of passengers wait less than 15 minutes. But in 6 of the 30 replications someone waits longer, up to 17.7 minutes: the longest wait ranges from 9.7 to 17.7 minutes over the replications, and in one of them only 85% waited 15 minutes or less. A plan that keeps *everyone* under 15 minutes needs a little more, as the table below shows.

## Reading each result

- **Waits** are the time in [the regular line](model:queues.regular_line) or [the fast-track line](model:queues.fast_line), from arriving at security until the boarding-pass officer takes you: the queue reports a wait for each type of passenger in it. Regular passengers and families share a line, so they wait the same; families take longer later, in the lane. *Waited at most 15 minutes* is the line's service level (its `target_wait`), the share of passengers who waited 15 minutes or less.
- **The longest wait** is the longest single wait of the morning, averaged over the replications. It's the result to watch for "nobody waits more than 15 minutes": a mean of 4.4 minutes hides a peak where the line holds 137 people on average (between 100 and 178, depending on the replication).
- **Time through security** is the time from arriving to leaving reclaim (the time in system at [airside](model:sinks.airside), by type). It adds what happens in the lanes: divesting, the X-ray, the scanner, waiting for a searcher when a bag is pulled, repacking. When a lane is overloaded, passengers wait inside it, in front of the X-ray, and that shows here, not in the line.
- **At risk** ([at_risk](model:measures.at_risk)) counts passengers who got airside less than 30 minutes before departure, per morning. Most of them arrived at security 40 to 45 minutes before their flight, at the peak: they'd have been fine with a short wait. **After their gate closed** ([missed_gate](model:measures.missed_gate)) counts those airside less than 20 minutes before. The [time to spare](model:measures.time_to_spare) measure gives the mean (82 minutes) and the smallest of each morning (26 minutes on average).
- **Lanes busy** is the share of the X-ray's time on duty it was working, across the lanes of that kind. It's under 100% even at the peak because the X-ray waits for passengers who are still divesting: in the regular lanes, divesting is the slowest step (3 places, 75 seconds each, about 144 passengers an hour per lane), and the X-ray could do more. The extra lane is busier than the regular ones because it only opens for the peak.
- **Busy over time on duty:** the lanes and the staff have a number on duty for each period, so their *busy* is a share of the time they were on duty, not of the whole day.
- **Staff hours** is the model's *total cost*: both resources cost 1 per hour on duty, so the cost counts hours. It doesn't change with what happens in the run, only with the plan.

## The decisions, one at a time

Each row changes one decision and keeps the others as they are:

| Plan | Within 15 min | Wait | Longest | At risk | Staff hours |
|---|---|---|---|---|---|
| **Current** | 98% | 4.4 min | 13.4 min | 8.0 | 124.5 |
| No extra lane | 49% | 16.1 min | 36.5 min | 259 ± 24 | 117.5 |
| 5 regular lanes at the peak, no extra lane (same staff) | 100% | 2.5 min | 8.3 min | 1.0 ± 0.6 | 124.5 |
| 3 regular lanes at the peak, with the extra lane | 28% | 25.3 min | 48.6 min | 566 ± 31 | 117.5 |
| Extra lane from 04:00 to 07:00 | 98% | 4.6 min | 13.5 min | 8.0 ± 2.7 | 124.5 |
| Fewer searchers at the peak (4 instead of 6) | 98% | 4.5 min | 13.6 min | 11.2 ± 3.5 | 117.5 |
| Two searchers per lane | 98% | 4.4 min | 13.4 min | 8.1 ± 2.8 | 166 |
| Fast track for 25% of passengers | 100% | 1.2 min | 5.6 min | 21 ± 7 | 124.5 |
| Fast track for 8% of passengers | 75% | 7.4 min | 20.7 min | 52 ± 8 | 124.5 |

What they show:

- **The peak needs six lanes.** Without the extra lane, or with one regular lane fewer, the regular line can't keep up from 05:00 to 06:30 (about 850 arrivals an hour, for lanes that do about 140 each), and the wait grows for as long as the peak lasts. Each lane less puts hundreds of passengers at risk.
- **A fifth regular lane beats the shared extra lane,** with the same staff. The extra lane is fed by a rule (send a passenger while fewer than 6 are in it), and 6 is too few: when two or three passengers wait for its X-ray, the rule stops sending more, and its divest places sit empty while the regular line is long. Its divest places are busy 74% of the time it's open. A regular lane takes from its line whenever a place is free. The fast-track lane is only 33% busy, so at 15% fast track gains nothing from sharing. [Try this](try-this.md) shows what a higher limit does.
- **Opening the extra lane earlier and closing it at 07:00** changes nothing within the noise: what matters is having it at 05:00 to 06:30.
- **Searchers aren't the limit** at one per lane: they're busy 35% of the morning, and a second one per lane adds 41.5 staff hours for nothing. With 4 at the peak, bags wait for a searcher (the bag search waits for a searcher 16% of the time, against 3%), the X-rays stop now and then, and more passengers are at risk. Cut them further and bags pile up faster than they're searched.
- **The fast-track share moves passengers between lanes.** At 25%, the regular line empties, but the single fast-track lane is overloaded: fast-track passengers take 11.1 minutes to get through (± 1.0), more than regular ones (5.3), and they're most of those at risk. At 8%, the fast-track lane is idle most of the time while the regular line waits longer.

The confidence intervals are narrow for the waits (the arrivals are the same in every replication, so only the types, process times and searches vary). They're wider for the counts at risk, which depend on a few passengers.

## The replications

30 replications are enough for the report's precision check (time through security within ± 3.5%, against the 5% wanted). The warm-up check flags the run: that's expected, because this is one morning that starts and ends empty, not a system that runs on and settles. See [How it's modeled](how-its-modeled.md#the-run).

Next: [Try this](try-this.md).
