# Results and how to read them

What the default run shows, the comparisons behind the answer on [the home page](../README.md), and what to read first in the report. All numbers come from this template's runs: 100 replications of four weeks each. A ± is the half-width of the 95% confidence interval over the replications.

## The default setup

Three tellers at the common counters, one at the preferential counter, lunch one at a time from 11:00 to 15:00, three ATMs, an ordinary week.

| Result | Value |
|---|---|
| Served by a teller within 5 minutes, common line | 95.4% ± 0.2% |
| Mean wait for a teller, common line | 0.97 ± 0.02 min (90th percentile: 3.4 min) |
| Gave up waiting for a teller | 5.1% ± 0.1% |
| Served within 5 minutes at the preferential counter | 97.9% ± 0.1% |
| Preferential customers' mean wait | 1.66 ± 0.03 min |
| Tellers busy (common counters, while on duty) | 54.8% ± 0.1% |
| Preferential teller busy | 66.1% ± 0.2% |
| Tellers' overtime | 7.6 ± 0.4 min a week |
| Walk-ins seen by an advisor within 20 minutes | 93.1% ± 0.5%; 10.9% ± 0.4% gave up |
| Appointments seen within 5 minutes | 82.2% ± 0.9% |
| Advisors busy | 41.6% ± 0.4% |
| ATMs out of cash (share of working time) | 6.7% ± 0.3%, about 4 times in four weeks |
| Gave up at the ATMs | 6.1% ± 0.4% |

How to read them:

- **Service levels are of the customers served.** *Within target wait* counts those who reached a teller; those who gave up are in *gave up*. Read both together: a line can look good because the impatient left.
- **Busy is a share of working time** for anything with a schedule, so a teller busy 55% was serving customers 55% of their hours on duty, lunch hours included as busy. A teller at lunch counts as busy, because the lunch break holds a unit of the resource. The preferential teller is busier than the others because the display sends regular customers to a free preferential counter.
- **The mean wait hides the peak.** Most of the waiting happens between 12:00 and 14:00, when arrivals almost double. The 90th percentile and the share within 5 minutes say more than the mean.
- **Appointments miss their target more than walk-ins** (82% against 93%) because the target is tighter (5 minutes against 20) and an advisor in a 30-minute session can't be interrupted. The desks take booked customers first, but they don't keep a slot free for them.
- **Nobody is turned away at the door** in an ordinary week: the kiosk's line and the ATM line never fill.

## Is a preferential teller worth it?

The fair comparison keeps the staff the same: four tellers either way.

| Four tellers | Common line within 5 min | Wait, common line | Gave up | Preferential customers' wait |
|---|---|---|---|---|
| 3 common + 1 preferential (default) | 95.4% ± 0.2% | 0.97 min | 5.1% | 1.66 ± 0.03 min |
| 4 common, preferential first in the line | 98.6% ± 0.1% | 0.52 min | 2.8% | 0.24 ± 0.01 min |

One line with preferential customers first is better for everyone. Regular customers gain because no teller sits at a counter they can't use. Preferential customers gain more: in one line, the next teller to finish calls them, out of four; at their own counter, they wait for one particular teller, who is often serving someone else. This is the pooling effect: a shared line with priorities beats a dedicated server, as long as the priority is kept.

A preferential counter is still a policy choice for reasons the model doesn't weigh: a counter that's easy to reach, a seat, staff trained for it. The model gives the price of that choice in waiting time.

### What the approximation costs

The model can't let the preferential teller call someone already waiting in the common line: the display decides at the ticket, and sends a regular customer there only when the counter is free (see [How it's modeled](how-its-modeled.md#the-call-display-and-the-preferential-counter)). [pref_free_line_waiting](model:measures.pref_free_line_waiting) measures how often that matters: the preferential counter is free while someone waits in the common line 0.6% of the week, about 3% of opening hours. A real ticket system would use that time, so the default setup is a little worse here than in reality, but not by enough to close a gap of 3 points of service level and 1.4 minutes of preferential wait.

## How many tellers?

With the preferential counter on (one more teller besides these):

| Common tellers | Within 5 min | Mean wait | Gave up | Busy |
|---|---|---|---|---|
| 2 | 63.3% ± 0.4% | 4.6 min | 24.0% | 72.2% |
| 3 (default) | 95.4% ± 0.2% | 0.97 min | 5.1% | 54.8% |
| 4 | 99.8% ± 0.0% | 0.22 min | 1.2% | 42.2% |

Without it, three tellers in one line reach 84.2% ± 0.3% (2.1 minutes' mean wait, 11.3% gave up): taking the preferential teller away without moving them to the common counters costs a lot.

## When to take lunch

The three plans all take four teller-hours of lunch; only the timing changes.

| Lunch plan (3 common + preferential) | Within 5 min | Mean wait | Gave up |
|---|---|---|---|
| One at a time, 11:00 to 15:00 (default) | 95.4% | 0.97 min | 5.1% |
| One at a time, before and after the peak (10:00 to 12:00, 14:00 to 16:00) | 99.4% ± 0.1% | 0.44 min | 2.3% |
| Two at a time, 12:00 to 14:00 | 73.7% ± 0.3% | 3.2 min | 17.9% |

Keeping everyone at the counters from 12:00 to 14:00 is worth about as much as a fourth common teller. With four tellers in one line and lunch around the peak, the branch reaches 99.9% within 5 minutes and preferential customers wait 0.15 minutes on average. Lunch at the peak, two at a time, is the worst plan by far: the branch loses half a teller exactly when arrivals almost double.

## A payday week

With 40% more customers at every hour (the [week decision](model:decisions.week)):

| Payday week | Within 5 min | Mean wait | Gave up | Preferential wait |
|---|---|---|---|---|
| 3 common + preferential | 79.1% ± 0.4% | 2.6 min | 13.3% | 2.13 min |
| 4 common + preferential | 97.8% ± 0.1% | 0.71 min | 3.7% | 2.13 min |
| 4 common, one line | 89.5% ± 0.3% | 1.5 min | 8.1% | 0.44 min |

A payday week needs one more teller. The ATMs are out of cash more often (9.7% of working time, against 6.7%), because they pay out more, and the advisors' walk-ins within 20 minutes drop to 87.7%.

## The ATMs

The lobby's machines run out together after paying out their cash (about 100 withdrawals each), so more machines mean more cash between refills:

| ATMs | Out of cash | Gave up at the ATMs |
|---|---|---|
| 2 | 10.8% ± 0.3% | 10.5% ± 0.4% |
| 3 (default) | 6.7% ± 0.3% | 6.1% ± 0.4% |
| 4 | 5.4% ± 0.3% | 5.1% ± 0.3% |

Those who are served hardly wait (99.7% within 3 minutes, 0.04 minutes on average), so the people who give up are those who arrive while the machines are out of cash. The lever is the refill, not the number of machines: a refill before the cash runs out isn't in the model (see [Not modeled](not-modeled.md)).

## Checks in the report

- **Replications:** the report's replications check is satisfied with 100 replications for every result it checks.
- **Warm-up:** none needed; the check finds no trend over the four weeks, because the branch is empty every morning.
- **Arrival times from a file:** the report says that every replication sees the same appointments, so the intervals don't cover the appointment times' randomness.

Next: [Try this](try-this.md).
