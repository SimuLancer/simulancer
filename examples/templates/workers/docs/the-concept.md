# The concept

## One person, several machines

Many machines need a person only at the start and the end of a cycle: someone loads a blank, closes the door, presses start, and comes back to take the finished part out. While the machine cuts, presses or cures, the person is free. So a factory gives one operator two, three or more machines: the operator tends one while the others run.

A cycle of one machine then has three kinds of time:

- **Attended time** (*a*): the operator and the machine work together. Here, loading (40 to 80 s, 57 s on average) and unloading (30 to 60 s, 43 s on average): *a* = 1.67 min.
- **Unattended time** (*t*): the machine works alone. Here, 2 to 5 minutes, 3.5 min on average.
- **Operator time away** (*b*): what the operator does in between that the machine doesn't: walking to the next machine, mostly. Here, 10 m at 1.2 m/s, about 8 s.

A man-machine chart (or multiple-activity chart) draws them side by side, one column per machine and one for the person. With regular times, the operator settles into a rhythm:

```
time  operator          machine A          machine B
 0    unload+load A     attended           running
 1.7  walk to B         running            running
 1.8  unload+load B     running            attended
 3.5  walk to A         running            running
 3.6  idle              running            running
 5.2  unload+load A     attended           running
```

## How many machines one person can run

If every cycle took exactly its average, one operator could run

> *n'* = (*a* + *t*) / (*a* + *b*)

machines without any of them ever waiting. Here *n'* = (1.67 + 3.5) / (1.67 + 0.14) = 2.9. Two machines is below that, so on paper the operator has slack and the machines never stop. Above *n'*, the operator is always busy and the machines take turns waiting.

The template's runs show what that misses. With no walking and no breaks (to isolate the effect), two operators, one per machine, make 23.2 parts an hour: the cycle's 5.17 minutes, exactly. One operator for both makes 22.3 parts an hour, 3.8% less, although they're busy only 62% of the time. Each machine stands finished, waiting to be unloaded, 3.9% of the time.

The loss comes from **variability**. When one part runs 2 minutes and the next 5, the two machines sometimes finish within a minute of each other, and one of them waits while the operator is busy at the other. Make the running time a fixed 3.5 minutes and the loss almost disappears: one operator makes 23.2 parts an hour, and the machines wait 0.3% of the time. This waiting, a machine stopped because its operator is busy with another machine, is **machine interference**. It grows with:

- **the number of machines per operator,** as it gets close to *n'*;
- **variability** in the running and attended times;
- **time the operator spends away** from the machines: walking, breaks, other tasks.

The classic results (Palm's machine repair model, and Ashcraft's tables) give the interference for random running times; a simulation gives it for any times, layout and shift pattern.

## Utilization of people against machines

In a cell like this, the people and the machines can't both be fully used. Each machine of this template spends its time this way, with one operator and with two (the template's runs, 20 replications of a week; the ± are under 0.3 points):

| Machine A's time | One operator | Two operators |
|---|---|---|
| Running | 58.7% | 62.4% |
| Being loaded or unloaded | 28.0% | 29.7% |
| Done, waiting to be unloaded | 11.5% | 5.8% |
| Empty, waiting to be loaded (or for the operator to walk there) | 1.8% | 2.1% |
| **Operator busy** (of their shift, walking included) | **66.9%** | **33.8% each** |
| **Parts per hour, both machines** | **20.1** | **21.4** |

A second operator makes the machines 6% more productive and the people half as productive: 21.4 parts an hour for two people, against 20.1 for one. Which one is right depends on what costs more, an hour of a machine or an hour of a person, and on whether the second person could do something else in their idle time. Where machines are expensive and labor cheap, each machine gets its own operator; where labor is the larger cost, one operator runs as many machines as interference allows. The waiting that's left with two operators is the breaks: both are away at once, so the machines finish their parts and stand.

Next: how the model says all this, in [In SimuLancer](in-simulancer.md).
