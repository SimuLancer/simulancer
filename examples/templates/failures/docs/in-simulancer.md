# In SimuLancer

The model is a [source](model:sources.orders), two servers, three queues and a [sink](model:sinks.shipping). The failures are the point; everything else is as plain as it can be.

## The objects

- **[orders](model:sources.orders):** a part every 1.25 minutes on average (exponential), 48 an hour.
- **[waiting](model:queues.waiting):** the queue in front of the press, with no limit, so arrivals never stop and the wait shows in full.
- **[press](model:servers.press):** 0.8 to 1.2 minutes a part (triangular, 1 minute on average), 60 parts an hour while it works. It breaks down at random.
- **[buffer](model:queues.buffer):** 10 parts between the press and the trimmer. When it's full, the press holds its finished part and is *blocked*.
- **[trim](model:servers.trim):** 0.9 minutes a part, 66.7 parts an hour while it works. It changes its tool every 250 parts.
- **[done](model:queues.done)** and **[shipping](model:sinks.shipping):** where parts leave.

## The press's breakdowns

```yaml
failures:
  - name: breakdown
    uptime: "exponential(2 h)"
    downtime: "lognormal(mean: 12 min, sd: 6 min)"
    counts: busy_time
    on_failure: resume
```

- **`uptime` is the MTBF.** The time worked between a restart and the next breakdown, drawn anew after each repair. An exponential says a breakdown is as likely in any minute of work, however long ago the last one was: the usual assumption for random breakdowns. For wear, where an old part fails sooner, a Weibull with a shape above 1 fits better.
- **`downtime` is the MTTR,** from the stop to the restart. A lognormal because most repairs are quick and a few take much longer; its spread (`sd`) is half its mean in every option of [the MTTR decision](model:decisions.mttr).
- **`counts: busy_time`:** the uptime runs only while the press works on a part. While it waits for parts or is blocked, it doesn't wear. `clock_time` would make it run always.
- **`on_failure: resume`:** the part in hand carries on after the repair. `restart` makes it start again: see [the part in hand](model:decisions.part_in_hand).

## The trimmer's tool changes

```yaml
failures:
  - name: tool_change
    uptime: 250
    downtime: "uniform(8 min, 12 min)"
    counts: parts
```

With `counts: parts`, the uptime is a number of parts. The trimmer stops once its 250th part is done, before it takes the next one, and the count starts again after the change. Nothing is interrupted, so `on_failure` doesn't matter here. A planned stop like this is still a failure to the model: it takes the machine away for a while, and its results show it the same way.

## What the results report

On the Simulation page:

| Result | What it is | As it is |
|---|---|---|
| *Parts shipped per hour* | throughput at shipping | 48.0 |
| *Lead time* | mean time from arrival to shipping | 12.1 ± 0.5 min |
| *Wait for the press, 90th percentile* | 9 parts in 10 wait less than this | 26.3 ± 1.4 min |
| *Press down* | the press's *failed*: its share of the time down | 8.0% |
| *Press breakdowns* | how many, in the 28 days measured | 268 |
| *Trimmer tool changes* | how many, in the 28 days measured | 129 |

The ± is the 95% confidence interval over the 40 replications of 28 days each, after a 1-day warm-up. The report has more:

- **Where each server's time goes:** *busy*, *blocked*, *failed* and *idle*. The press is 80.1% busy, 8.0% failed, 11.8% idle and 0.1% blocked. The trimmer is 72.1% busy, 3.2% down for tool changes and 24.7% idle, starved when the press is down long enough to empty the buffer.
- **The line's V-graph:** each machine's rate while it works and after failures. The press: availability 90.9%, mean repair 12 minutes, effective rate 54.5 parts an hour, the bottleneck. The trimmer: availability 95.7% (225 minutes of work for a 10-minute change), 63.8 parts an hour. It also checks the buffer: an average tool change of 10 minutes needs room for 9.1 parts from the press, and the buffer holds 10, so the press is hardly ever blocked by it.
- **The queues:** waiting time, its 90th percentile and the longest wait, and the mean and most parts waiting.

There's no "mean repair" measured in the results: the mean repair the V-graph shows is the model's MTTR. Divide the time down (*failed* × the measured time) by *failures* to check it.

## What this model leaves out

- **A repair that needs a technician.** A failure's downtime can't hold a [resource](https://simulancer.github.io/simulancer/docs/definitions/resources/), so a technician shared between the two machines, who makes the second one wait when both are down, can't be modeled, and neither can the number of technicians as a decision. The waiting for a technician goes into the downtime instead, as the MTTR does in maintenance records: an MTTR of 36 minutes can be 12 minutes of repair and 24 of waiting for someone to come. That's right on average, but it misses that the wait is longest exactly when several machines are down at once.
- **Scrap.** A part interrupted by a breakdown either carries on or starts again; it can't be thrown away.
- **Wear that depends on age.** The press's breakdowns are exponential, so a press just repaired is as likely to fail as one that has worked for days.

See [Breakdowns and repairs](https://simulancer.github.io/simulancer/docs/guides/failures/) and [Servers](https://simulancer.github.io/simulancer/docs/objects/servers/#failures) for every option. Next: [Experiments](experiments.md).
