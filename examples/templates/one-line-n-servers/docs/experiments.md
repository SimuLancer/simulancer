# Experiments

Three decisions on the Simulation page, then three things this queue shows better than any other model: why a simulation needs replications, why it needs a warm-up, and how much the randomness of the inputs matters. All numbers come from the template's runs, with 95% intervals; formulas are from [The concept](the-concept.md).

## The decisions

### Servers (c)

[Servers](model:decisions.servers), 1 to 4, is the capacity of [the server](model:servers.server). With the arrivals as they are, the first extra server takes the wait from 16 minutes to 0.76, and the next ones take it to almost nothing (Erlang C, in [In SimuLancer](in-simulancer.md)). *Servers busy* falls in proportion, 80%, 40%, 27%, 20%: the wait falls much faster than the utilization.

Try it together with the arrivals: 1 server at 12 an hour, 2 at 24, 4 at 48 keep the servers 80% busy, and the wait goes from 16 to 7.1 to 3.0 minutes. Same utilization, a third of the wait: with more servers, a customer waits only when all of them are busy at once.

### Arrivals per hour (λ)

[Arrivals per hour](model:decisions.arrivals) offers rates from 6 to 56 an hour, most of the ones the tables on these pages use. Each server can serve 15 an hour, so:

- **Well below 15 per server**, the wait is short and grows slowly.
- **Close to 15 per server**, it grows steeply: with one server, 13 an hour gives a 26-minute wait and 14 an hour 56 minutes (the template: 25.6 ± 0.9 and 54 ± 4). With four servers, 56 an hour is just as close to the limit (93% busy), and the wait is 12.8 minutes: shorter, since a customer waits only when all four are busy.
- **At or above 15 per server**, there is no steady state: the line fills to its 100 places and newcomers leave. With one server and 18 arrivals an hour, the template serves 15.0 an hour, turns away 16.3% ± 0.3% (about the share above what one server can do: 1 − 15/18 = 16.7%), and those who stay wait 6.3 hours, about 100 customers × 4 minutes. *Customers served per hour* stops following the arrivals once the servers are full, and *Servers busy* shows 100%.

### Service times

[Service times](model:decisions.service_times) keeps the mean at 4 minutes and changes only how much it varies:

| Service times | cv | 1 server, 12 an hour: the template | formula (exact) | 2 servers, 24 an hour: the template | formula |
|---|---|---|---|---|---|
| Exponential, 4 min | 1 | 15.94 min ± 0.43 | 16.00 min | 7.03 min ± 0.13 | 7.11 min (exact) |
| Lognormal, sd 2 min | 0.5 | 10.01 min ± 0.23 | 10.00 min | 4.49 min ± 0.07 | 4.44 min (approximate) |
| Always 4 min | 0 | 7.97 min ± 0.15 | 8.00 min | 3.57 min ± 0.05 | 3.56 min (approximate) |

The numbers are the mean wait in line. cv is the standard deviation over the mean. With one server the formula is Pollaczek-Khinchine, exact for any distribution; with two it's the M/M/c wait times (1 + cv²)/2, an approximation that is close here. The share served within 5 minutes goes from 37.9% to 45.0% to 49.5% with one server.

The lesson: half the wait in an M/M/1 queue comes from the randomness of the service, not from its length. Standard work, fewer special cases and a separate line for the long jobs cut waits without adding a server. And a model that assumes exponential service where the real one is steadier overstates waits, here by a factor of two: measure the variation, not just the mean.

## Replications and confidence intervals

One run of a random model is one draw. Ten runs of 8 hours each, starting empty, gave mean waits from 5.3 to 23.5 minutes. None of them is wrong; each is one possible day.

So SimuLancer runs a model several times with different random numbers and reports the mean with a 95% confidence interval. For the wait in line in the template as it comes (1,000 hours each):

| Replications | Wait in line | Interval, share of the mean |
|---|---|---|
| 5 | 16.78 min ± 2.51 | ± 15.0% |
| 10 | 16.18 min ± 1.16 | ± 7.2% |
| 20 | 16.08 min ± 0.60 | ± 3.7% |
| 50 | 15.94 min ± 0.43 | ± 2.7% |
| 200 | 16.05 min ± 0.24 | ± 1.5% |

Four times the replications halve the interval, roughly (the first rows narrow faster, since with few replications the t value is larger too). Every interval contains 16, the formula; with 5 replications the estimate was off by 0.8 minutes and the interval said so.

How many replications a result needs depends on how much it varies, and near 100% busy waits vary a lot: at 14 arrivals an hour the same 50 replications give ± 6.8%, and the run warns that about 80 would do for ± 5%. Its *Replications check* does that sum for every key result. See [Replications and confidence intervals](https://simulancer.github.io/simulancer/docs/methods/replications/) in SimuLancer's documentation for how the interval and the suggestion are worked out.

## The warm-up

The model starts empty: no one in line, every server idle. A real counter at 3 p.m. isn't like that, so the first hours of a run show shorter waits than the steady state. Without a warm-up, from 1,000 replications of each length:

| Run length, starting empty | Wait in line | Customers in the system |
|---|---|---|
| 2 h | 6.85 min ± 0.39 | 2.23 ± 0.10 |
| 8 h | 11.95 min ± 0.55 | 3.25 ± 0.13 |
| 24 h | 14.56 min ± 0.51 | 3.75 ± 0.11 |
| 100 h | 15.73 min ± 0.30 | 3.96 ± 0.07 |
| 1,000 h (50 replications) | 15.87 min ± 0.44 | 3.97 ± 0.10 |
| Steady state (formula) | 16.00 min | 4.00 |

Short runs that start empty are biased, and more replications don't fix that: they just narrow the interval around the wrong answer (11.95 ± 0.55 doesn't contain 16). A 24-hour warm-up before 8 measured hours gives 15.67 ± 0.79, with no bias. A long run dilutes the start too, but a warm-up is cheaper.

How long is enough depends on how busy the system is. The report's *Warm-up check* plots the customers in the system over time and suggests a cut. At 12 arrivals an hour it finds the 24-hour warm-up enough. At 13 an hour it suggests 34 hours, and at 14 about 17 days: near 100% busy, the count wanders up and down for days at a time, and from the plot that is hard to tell apart from a start that hasn't settled. The warm-up and run length are in the model's experiment settings (not decisions, since every scenario must be measured over the same time). See [Warm-up](https://simulancer.github.io/simulancer/docs/methods/warmup/) in SimuLancer's documentation for how the check works.

Next: [Where it shows up](where-it-shows-up.md).
