# One line, N servers

Customers arrive at random, wait in one line, and go to the first of *c* identical servers that is free. It's the textbook queue: with one server it's called M/M/1, with several M/M/c. Its results have exact formulas, so this template is the place to see how a simulation's answers compare with them, and why a line that is busy 80% of the time already makes people wait four times as long as they are served.

```
arrivals ──> line ──> server × c ──> done
             (one line for all servers, first come, first served)
```

- **Arrivals:** 12 customers an hour on average, at random (a Poisson process: the time between two arrivals is exponential).
- **Service:** 4 minutes on average, exponential, so one server can serve 15 an hour.
- **One server** to start with: busy 80% of the time.
- **Results** over 1,000 hours after a 24-hour warm-up, 50 replications.

The template's runs give a mean wait in line of 15.9 min ± 0.4 min. The formula says 16 min.

## What to try first

1. **Raise the arrivals from 12 to 14 an hour** on the Simulation page. Arrivals go up by a sixth, the servers' busy time from 80% to 93%, and the mean wait more than triples, from 16 to about 55 minutes. [The concept](docs/the-concept.md) explains why.
2. **Then add a second server.** The wait falls to about a minute (1.1 min). Two servers, each busy less than half the time, don't halve the wait: they almost remove it.
3. **Make service times less random** (*Service times*, *Always 4 min*). With the same arrivals and the same mean service time, the wait halves.

## The pages

- [The concept](docs/the-concept.md): utilization, Little's law, why waits explode near 100% busy, and Erlang C.
- [In SimuLancer](docs/in-simulancer.md): the model object by object, and its results next to the formulas.
- [Experiments](docs/experiments.md): each decision on the Simulation page, and three things every simulation study needs: replications and confidence intervals, the warm-up, and how random the inputs really are.
- [Where it shows up](docs/where-it-shows-up.md): the same queue in counters, call centers, machines and the other templates.

## Left out on purpose

No travel time, no breaks or shifts, no failures, no customers who give up, no priorities. Each would make the formulas wrong or much harder, and each has its own concept template. The line holds 100 customers, which only matters when the servers can't keep up (see [In SimuLancer](docs/in-simulancer.md)).

The numbers (12 an hour, 4 minutes) are illustrative.
