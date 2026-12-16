# In SimuLancer

Five objects and one measure, each standing for one symbol of [the concept](the-concept.md).

## The model, object by object

- **[Arrivals](model:sources.arrivals)** (λ): `arrivals_per_hour: { "00:00-24:00": 12 }`, a Poisson process at 12 an hour all day, so the time between arrivals is exponential with a mean of 5 minutes. The [arrivals decision](model:decisions.arrivals) swaps in another rate. When the line is full, a newcomer leaves (`when_blocked: drop`) and is counted as lost.
- **[The line](model:queues.line)**: a queue, first come, first served. Queues have no travel time, so the wait in it is the textbook Wq. Its `target_wait: "5 min"` adds the share served within 5 minutes. It holds 100 customers: see below.
- **[The server](model:servers.server)** (c and μ): one server object with `capacity: 1`. Capacity is the number of customers it serves at once, so `capacity: 3` is three servers working side by side from the one line, each taking the next customer when it's free. Its `process_time: "exponential(4 min)"` is the service time 1/μ. In the animation each unit of capacity is drawn as its own counter.
- **[Out](model:queues.out)** and **[done](model:sinks.done)**: a queue with no limit into a sink that takes everyone at once, so nobody ever waits there. The sink measures the time in the system, W.
- **[in_system](model:measures.in_system)**: a measure of the customers in the line and at the server together (`level: [line, server]`), which is L. The line's own *mean parts* is Lq.
- **Experiment:** 50 replications of 1,000 hours, after a 24-hour warm-up. About 12,000 customers per replication; the whole run takes about a tenth of a second.

## Why the line holds 100

The formulas assume a line with no limit. A model can leave the limit out too, but when arrivals outrun the servers (more than 15 an hour per server) the line then grows for the whole run, and a trial run of 1,000 hours with one server and 57 arrivals an hour took over six minutes. With room for 100, the same run takes a fifth of a second: customers who find the line full leave.

Below 90% busy the limit changes nothing that can be measured. With one server, the chance that an arrival finds 101 customers there (100 waiting and 1 in service) is:

| Busy (ρ) | 80% | 90% | 93.3% | 95% |
|---|---|---|---|---|
| Arrivals turned away, (1 − ρ) ρ^101 / (1 − ρ^102) | 3 × 10⁻¹¹ | 2 × 10⁻⁶ | 6 × 10⁻⁵ | 3 × 10⁻⁴ |

With more servers at the same utilization it's smaller still.

## The results next to the formulas

The template as it comes (one server, 12 arrivals an hour, exponential service), from its runs, 50 replications, 95% intervals:

| Result on the Simulation page | Measure | The template | Formula |
|---|---|---|---|
| Servers busy (ρ) | [the server](model:servers.server)'s *busy* | 79.9% ± 0.3% | 80% |
| Wait in line (Wq) | [the line](model:queues.line)'s *waiting time* | 15.94 min ± 0.43 min | 16 min |
| Time in the system (W) | [done](model:sinks.done)'s *time in system* | 19.93 min ± 0.44 min | 20 min |
| Customers waiting (Lq) | the line's *mean parts* | 3.19 ± 0.09 | 3.2 |
| Customers in the system (L) | [in_system](model:measures.in_system)'s *mean parts* | 3.99 ± 0.09 | 4 |
| Served within 5 minutes | the line's *within target wait* | 37.9% ± 0.5% | 1 − 0.8 e^(−0.25) = 37.7% |
| Customers served per hour | done's *throughput* | 11.99 ± 0.03 | 12 |

Every formula value is inside the template's interval. **Little's law** shows in the results too: 12 an hour × 15.94 min = 3.19 waiting, the same as the line's mean parts, and 12 × 19.93 min = 3.99 in the system.

### Erlang C, at the same utilization

Keeping the servers 80% busy by raising arrivals with them (12, 24, 36 and 48 an hour):

| Servers | Erlang C | Wq, formula | Wq, the template (min) | Within 5 min, formula | Within 5 min, the template |
|---|---|---|---|---|---|
| 1 | 0.800 | 16.00 min | 15.94 ± 0.43 | 37.7% | 37.9% ± 0.5% |
| 2 | 0.711 | 7.11 min | 7.03 ± 0.13 | 56.9% | 57.2% ± 0.4% |
| 3 | 0.647 | 4.31 min | 4.29 ± 0.06 | 69.4% | 69.5% ± 0.3% |
| 4 | 0.596 | 2.98 min | 2.96 ± 0.05 | 78.1% | 78.2% ± 0.3% |

And at 12 arrivals an hour, with more servers: 0.76 min ± 0.01 with two (formula 0.76), 0.10 with three (0.09), 0.01 with four (0.01).

### Near 100% busy

With one server, from the template's runs:

| Arrivals an hour | 3 | 6 | 9 | 12 | 13 | 14 |
|---|---|---|---|---|---|---|
| Busy, formula | 20% | 40% | 60% | 80% | 86.7% | 93.3% |
| Wq, formula | 1.00 min | 2.67 min | 6.00 min | 16.00 min | 26.00 min | 56.00 min |
| Wq, the template (min) | 1.00 ± 0.02 | 2.66 ± 0.04 | 5.98 ± 0.11 | 15.94 ± 0.43 | 25.62 ± 0.95 | 54.25 ± 3.66 |
| Interval, share of the mean | ± 2.5% | ± 1.5% | ± 1.9% | ± 2.7% | ± 3.7% | ± 6.8% |

The same 50 replications give wider intervals as the server gets busier: the wait itself varies more, and one long busy spell affects many customers in a row. At 14 an hour the run warns that 50 replications aren't enough for ± 5%, and the warm-up check asks for a longer warm-up. [Experiments](experiments.md) explains both.

The engine is checked against these formulas every time it's built: `crates/engine/tests/queueing.rs` in SimuLancer's repository runs M/M/1, M/M/c, M/D/1 and M/G/1 with several distributions, and fails if a formula falls outside four standard errors of the estimate.
