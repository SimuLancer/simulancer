# In SimuLancer

The model is as small as the idea allows: one source, two machines, three conveyors and a sink.

## The objects

- **[arrivals](model:sources.arrivals)** has an interarrival time of 0 s: a raw part is always ready. It waits while [conveyor c1](model:conveyors.c1) is full, so c1 always holds its 3 parts and [the lathe](model:servers.lathe) never waits for work. With random arrivals the line's throughput would follow the arrivals as well as the buffer; with a part always there, it measures what the line can make.
- **[The lathe](model:servers.lathe)** takes 45 s a part on average (triangular, 30 to 60 s). It breaks down after an exponential 45 minutes of work, and a repair takes 4 to 12 minutes (uniform).
- **[The mill](model:servers.mill)** takes 54 s a part on average (triangular, 42 to 66 s). It breaks down after an exponential 60 minutes of work, and a repair takes about 10 minutes (lognormal, sd 4 minutes).
- **Failures** count `busy_time`: a machine wears only while it works, so a blocked or starved machine doesn't fail. A part interrupted by a failure continues where it stopped (`on_failure: resume`).
- **[Conveyor c2](model:conveyors.c2)** is the buffer. It's an accumulating conveyor: parts close up at its end when the mill can't take them. It holds `floor(length / spacing)` parts, and with a spacing of 1 m, its length in metres is its size in parts. The [buffer decision](model:decisions.buffer) sets its length.
- **[Conveyor c3](model:conveyors.c3)** takes parts to [shipping](model:sinks.shipping). A sink always takes parts, so c3 never fills and the mill is never blocked.

**Left out on purpose:** random arrivals, operators, shifts, quality and rework, more machines. Each would add a cause of waiting, and this template is about one: the neighbour's stops.

**About the drawing:** the drawn c2 is 8 m long. With another buffer size, validation warns that the drawn length differs from the model's, and the animation stretches the parts along the drawn path. That's expected.

## Blocked and starved in the results

Each server reports the share of its time in four states, with a confidence interval:

| State | Means | In this line |
|---|---|---|
| *busy* | working on a part | |
| *failed* | down for repair | |
| *blocked* | holding a finished part, with no room on the conveyor after it | the lathe, when c2 is full |
| *idle* | waiting for a part: **starved** | the mill, when c2 is empty |

The Simulation page shows two of them as key results: **Lathe blocked by a full buffer** and **Mill starved by an empty buffer**, beside the parts shipped per hour, the lead time and the parts in the buffer (c2's time-weighted mean). In the report, each conveyor also has its *full* share: how often c2 was full, which is when the lathe gets blocked.

With the 8-part buffer, in this template's runs (30 replications):

| | Busy | Failed | Blocked | Idle (starved) |
|---|---|---|---|---|
| Lathe | 68.8% | 12.5% | 18.6% | 0% |
| Mill | 82.6% | 13.2% | 0% | 4.2% |

The lathe is never starved (a part is always there), and the mill never blocked (shipping always takes parts). Everything else is the buffer at work.

## The V-graph

The report of a serial line, a source, machines one after another with a buffer between each two, and a sink, has a section called **The line's V-graph**. It's described in full in the documentation's [V-graph page](https://simulancer.github.io/simulancer/docs/methods/v-graph/). For this line it shows:

| | Rate while working | Availability | Rate after failures | Mean repair | Uptime between stops |
|---|---|---|---|---|---|
| Lathe | 80 /h | 84.9% | 67.9 /h | 8 min | 45 min |
| Mill | 66.7 /h | 85.7% | 57.1 /h | 10 min | 60 min |

- **The rates.** Rate while working is capacity ÷ mean process time. Availability is uptime ÷ (uptime + downtime), from the means. Rate after failures is the two multiplied. The mill's is lower, so it's the bottleneck, the tip of the V. The run agrees: the mill was the machine working (or down) the most.
- **The buffers in minutes of the bottleneck's output.** A buffer's size in parts ÷ the bottleneck's rate after failures: how long it can feed the mill on its own. c2's 8 parts are 8.4 minutes of the mill's output; c1's 3 parts are 3.1 minutes and c3's 4 parts 4.2 minutes. Minutes make buffers comparable across lines that make parts at different speeds.
- **The checks on c2.** It's upstream of the bottleneck, so it protects the mill from the lathe's stops:
    - *Does it cover an average stop?* An average lathe stop takes 8 min × 57.1 /h = 7.6 parts. c2 holds 8: yes, barely.
    - *Does it make the stop up in time?* The lathe refills it at 67.9 − 57.1 = 10.8 parts an hour, so 7.6 parts take 42 minutes. The lathe works 45 minutes between stops on average: in time, barely.

Both checks pass, and still a bigger buffer ships more: the checks use averages, and the simulation has long stops and stops close together. The V-graph says where to look; the runs say how much it matters. See [Experiments](experiments.md).

In `summary.json` the same numbers are in the `line` section.

Back to [the concept](the-concept.md).
