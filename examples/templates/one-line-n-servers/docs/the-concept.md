# The concept

A queue forms whenever work arrives at random and takes a random time to do, even when there is, on average, more than enough capacity. Queueing theory gives exact answers for the simplest case, and those answers explain most of what happens in the complicated ones.

## The names

| Symbol | Meaning | In this template |
|---|---|---|
| λ (lambda) | arrival rate | 12 customers an hour |
| 1/μ | mean service time | 4 min, so μ = 15 an hour per server |
| c | servers | 1 |
| ρ (rho) | utilization: the share of time a server is busy | λ / (c·μ) = 12 / 15 = 80% |
| Wq | mean wait in line | |
| W | mean time in the system: wait plus service | Wq + 1/μ |
| Lq | mean number waiting | |
| L | mean number in the system: waiting plus being served | |

M/M/c is Kendall's notation: **M**arkovian (exponential) times between arrivals, **M**arkovian service times, *c* servers. The line is first come, first served, and has no limit.

## Utilization

Each server is busy ρ = λ / (c·μ) of the time, whatever the distributions: in the long run, the work that arrives (λ customers an hour, each needing 1/μ) is the work done. With ρ at 1 or above, the servers can't keep up and the line grows without end. Below 1, the system settles into a steady state, and the formulas below describe it.

## Little's law

In the steady state, the mean number of customers in a place equals the rate they arrive times the mean time they spend there:

```text
L  = λ · W
Lq = λ · Wq
```

It holds for any distribution, any number of servers, any order of service. It's an accounting identity, not a property of the M/M/c queue: if 12 customers an hour each spend 20 minutes inside, on average 12 × 20/60 = 4 are inside. It's why one of L and W gives the other, and why a manager can estimate the wait from a head count at the door.

## M/M/1: one server

With exponential arrivals and service and one server:

```text
Lq = ρ² / (1 − ρ)            Wq = ρ / (μ − λ) = ρ / (1 − ρ) × 1/μ
L  = ρ  / (1 − ρ)            W  = 1 / (μ − λ)
```

At 80% busy: Wq = 0.8 / 0.2 × 4 min = 16 min, W = 20 min, Lq = 3.2, L = 4.

### Why waits explode near 100%

The wait is the service time times ρ / (1 − ρ). That factor is what matters:

| Busy (ρ) | 50% | 80% | 90% | 95% | 99% |
|---|---|---|---|---|---|
| Wait in line, in service times: ρ / (1 − ρ) | 1 | 4 | 9 | 19 | 99 |

Each step closer to 100% costs more than the one before: from 80% to 90% the wait more than doubles, from 90% to 95% it doubles again. The reason is that a server can't catch up on lost time. When it's idle because nobody came, that capacity is gone; when several customers arrive close together, they wait. At high utilization there is little idle time left to absorb those bunches, so a line, once formed, takes a long time to clear, and the next bunch arrives before it has.

Two consequences: a line that runs at 95% is not "5% from trouble", it's already there; and a small cut in arrivals or service time near the top of the curve gives a large cut in waiting.

![Mean wait in line against utilization, for 1, 2 and 4 servers, the formula and the template's runs](images/wait-against-utilization.webp)

The lines are the formula, the dots the template's runs (50 replications each, with their 95% intervals, mostly smaller than the dots). At the same utilization, more servers wait less: a customer waits only when all *c* are busy, which gets less likely as *c* grows. That's the gain from pooling, and the reason one line for several counters beats a line per counter.

## M/M/c: several servers, and Erlang C

With *c* servers, an arriving customer waits only if all of them are busy. The chance of that is **Erlang C**, with *a* = λ/μ (the offered load, in servers' worth of work):

```text
                    a^c / c! × c / (c − a)
C(c, a) = ───────────────────────────────────────────
           Σ (k = 0 … c−1) a^k / k!  +  a^c / c! × c / (c − a)
```

and then:

```text
Wq = C(c, a) / (c·μ − λ)
P(wait ≤ t) = 1 − C(c, a) × e^(−(c·μ − λ)·t)
Lq = λ · Wq     W = Wq + 1/μ     L = λ · W
```

With one server, C = ρ and these are the M/M/1 formulas. The second line is the service level call centers plan with ("80% answered within 20 seconds"); this template reports it for a 5-minute target.

At 12 arrivals an hour, 4 minutes each:

| Servers (c) | Busy (ρ) | Chance of waiting C | Wait in line Wq | Served within 5 min |
|---|---|---|---|---|
| 1 | 80.0% | 0.800 | 16.00 min | 37.7% |
| 2 | 40.0% | 0.229 | 0.76 min | 94.9% |
| 3 | 26.7% | 0.052 | 0.09 min | 99.7% |
| 4 | 20.0% | 0.010 | 0.01 min | 100.0% |

The first extra server does almost all the work. This is the trade at the heart of staffing: a server that is idle 60% of the time looks wasteful, and it's what keeps the wait under a minute.

## When the formulas don't apply

These formulas need exponential arrivals and service, one line, no limit, no giving up, and a steady state. For less random service times with one server, the Pollaczek-Khinchine formula is still exact:

```text
Wq = λ · E[S²] / (2 (1 − ρ)) = (1 + cv²) / 2 × ρ / (1 − ρ) × 1/μ
```

where cv is the service time's standard deviation divided by its mean (1 for exponential, 0 for a constant). With several servers, multiplying the M/M/c wait by (1 + cv²) / 2 is a good approximation (Allen-Cunneen), not an exact answer. Everything else (shifts, breaks, failures, customers who give up, arrivals that change through the day, several steps) is what simulation is for: the formulas stop, the model carries on. [Experiments](experiments.md) tries the less random service times.

Next: [In SimuLancer](in-simulancer.md), where the template's runs are compared with every formula on this page.

## References

- Little, J. D. C. (1961). A proof for the queuing formula L = λW. *Operations Research*, 9(3), 383–387.
- Gross, D., Shortle, J. F., Thompson, J. M., Harris, C. M. *Fundamentals of Queueing Theory*. Wiley. (M/M/1, M/M/c and M/G/1.)
- Hopp, W. J., Spearman, M. L. *Factory Physics*. (The (1 + cv²)/2 approximation and why utilization near 100% costs so much.)
