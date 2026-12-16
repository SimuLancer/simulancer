# Results and how to read them

The numbers below come from the template's own runs: 20 replications of four weeks after a one-day warm-up. A value written as 23.67 ± 0.03 is the mean of the replications and the half-width of its 95% confidence interval.

## The results on the Simulation page

| Result | Value | How to read it |
|---|---|---|
| Machines shipped per working hour | 23.67 ± 0.03 | Of 24 released. 16.61 standard, 7.07 premium. |
| Lead time | 45.9 ± 1.2 min | Release to shipping, mean. Skewed by nights: see below. |
| Wiring busy | 85.4% | Of working time, averaged over the two stations. |
| Drum station blocked by a full conveyor | 0.01% | Almost never: wiring keeps up with it. |
| Packing time spent on changeovers | 24.8% | Of packing's working time; 3,173 changeovers in four weeks. |

**Busy, blocked and idle are shares of working time,** the 80 hours a week the line runs. The report also shows *off shift* (52% of the week) apart, so busy 85% means 85% of the shift, not of the week.

## Does the line keep up?

Yes. Release is blocked 0.6% of the time, when the conveyor to frame is full during a long drum jam, so 23.86 machines an hour get on the line. Of those, 0.16 an hour are scrapped (about 51 in four weeks, 0.67% of machines: 8% fail twice, 8% × 8%). What's left is the 23.67 shipped.

Every station is between 79% and 86% busy, and none is blocked for long. That's a line in balance, slightly more loaded than it looks: the drum is 85.9% busy *and* 5.4% failed, so it has only 8.7% of the shift left idle. The drum is the station closest to its limit, not wiring. [Try this](try-this.md) shows what that means when release speeds up.

## Where the drum's jams go

About 71 jams in four weeks, three or four a working day, each 15 minutes on average. During a jam:

- frame fills [the conveyor before the drum](model:conveyors.c_to_drum): it's full 17% of the time;
- frame is then blocked (3.3% of its time), and release behind it (0.6%);
- wiring works through the machines on [its conveyor](model:conveyors.c_to_wiring), then waits: part of its 14.6% idle.

Four machines of buffer absorb a short jam completely. A long one (up to 30 minutes) empties wiring's buffer and blocks frame. This is the buffer's job: without it, the drum's jams would stop frame directly, as the paced option in [Try this](try-this.md) shows.

## Lead time is two populations

The mean of 46 minutes describes almost no machine. In the event log of replication 1:

- **The median machine** takes 20 minutes from release to shipping, and 90% take under 37 minutes. Of that, about 15 minutes is work and travel (five stations, a changeover at packing on 42% of machines, six conveyors); the rest is waiting in the buffers.
- **2.4% of machines** are on the line at 22:00. They wait 8 hours until the morning, or 56 hours over a weekend, and that is most of the mean.

So the mean moves with anything that changes how many machines are on the line at closing time, like a longer buffer, more than with how fast a machine crosses the line on a normal day. When you compare scenarios on lead time, look at both. Premium machines take a little longer (47.7 ± 2.3 min against 45.1 ± 1.5 for standard) because of their longer drum and wiring times.

## Rework and scrap

[Rework](model:servers.rework) receives 1.9 machines an hour. Its *busy* is 14.8% of its three benches: about 0.45 of a bench, the 45% the arithmetic in [Data and assumptions](data-and-assumptions.md) predicted for the one technician. *Waiting for resources* is 28.6% ± 6.6%: the share of time a machine was at a free bench with no technician to take it. That's a queue of failed machines, but a short one: a reworked machine gets back to test in time, and shipping doesn't notice.

The report also shows the technician's own *busy* at about 90%, with a wide interval. Don't read it as twice the work: a rework left on the bench at 22:00 holds the technician through the night, and that night is counted as busy. Read the rework server's numbers instead.

## How precise are these?

The report's replications check asks for a half-width within 5% of the mean:

- **Shipping throughput** (± 0.14%) and **lead time** (± 2.6%) pass easily with 20 replications.
- **Scrap** doesn't: its throughput is ± 5.7% and its time in system ± 24%, and the check asks for 26 and 463 replications. Scrap is rare, about 51 machines per replication, and a scrapped machine's time in system depends on whether its rework crossed a night. It isn't one of the results this study is about, so 20 replications stay; if scrap were the question, run more, or longer.

The warm-up check finds no trend after the first day: the line starts empty, fills within a shift, and from then on holds about 9 machines at the end of each day, week after week.

Next: [Try this](try-this.md).
