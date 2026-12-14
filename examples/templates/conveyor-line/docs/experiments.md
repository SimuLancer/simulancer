# Experiments

The Simulation page has three decisions. The numbers below come from this template's runs: 30 replications of 120 hours after a one-day warm-up, ± is the 95% confidence interval. To compare two setups, use a comparison on the Simulation page: it runs both on the same random numbers, so the difference has a narrower interval than the two results alone.

## Buffer between the lathe and the mill

[The buffer](model:decisions.buffer) is the length of [conveyor c2](model:conveyors.c2), from 2 to 48 m, one part per metre. **Grow it until throughput stops rising:**

| Buffer | Parts shipped per hour | Lathe blocked | Mill starved | Parts in the buffer | Lead time |
|---|---|---|---|---|---|
| 2 m | 52.2 ± 0.3 | 22.7% | 9.1% | 1.7 | 8.8 min |
| 4 m | 53.4 ± 0.3 | 21.1% | 7.1% | 3.2 | 10.4 min |
| **8 m (as now)** | **55.0 ± 0.3** | **18.6%** | **4.2%** | **6.1** | **13.2 min** |
| 12 m | 56.0 ± 0.3 | 17.2% | 2.5% | 9.1 | 16.3 min |
| 16 m | 56.5 ± 0.3 | 16.5% | 1.6% | 12.4 | 19.6 min |
| 24 m | 57.0 ± 0.3 | 15.8% | 0.7% | 19.4 | 26.9 min |
| 32 m | 57.3 ± 0.3 | 15.4% | 0.3% | 26.9 | 34.7 min |
| 40 m | 57.4 ± 0.3 | 15.3% | 0.1% | 34.7 | 42.7 min |
| 48 m | 57.4 ± 0.3 | 15.2% | 0.0% | 42.4 | 50.8 min |

**What to see:**

- **Each step pays less than the one before.** The first 4 parts (from 4 to 8) add about 1.7 parts an hour; the 16 from 32 to 48 add 0.2, within the noise.
- **The ceiling is the mill.** Throughput levels off at about 57 parts an hour, the mill's rate after failures in the [V-graph](in-simulancer.md#the-v-graph). Past that, the mill is never starved and nothing upstream can help it.
- **The lathe stays blocked about 15% of the time,** even with the largest buffer: it's faster than the mill, so it fills any buffer and waits.
- **The buffer keeps costing.** The parts in it grow with its size, and so does the lead time: 34.7 minutes at 32 m against 13.2 at 8 m, for 4% more output.

So for this line, *enough* is somewhere around 24 to 32 parts, about half an hour of the mill's output. **Find the best values** on the Simulation page does the same search on its own; give it a target on the lead time to see the trade-off.

## Breakdowns

[Breakdowns](model:decisions.lathe_maintenance) halves how often one machine fails, or both, as preventive maintenance might. Repairs take as long as before.

| Breakdowns | Buffer 8 m | Buffer 32 m |
|---|---|---|
| As now | 55.0 ± 0.3 | 57.3 ± 0.3 |
| The lathe fails half as often | 56.5 ± 0.3 | 57.4 ± 0.3 |
| The mill fails half as often | 58.7 ± 0.3 | 61.3 ± 0.2 |
| Both fail half as often | 60.5 ± 0.2 | 61.7 ± 0.2 |

Parts shipped per hour. **What to see:**

- **Fewer stops on the bottleneck are worth much more.** Halving the mill's failures adds 3.7 parts an hour with an 8 m buffer; halving the lathe's adds 1.5. Every minute the mill is down is lost for the line; the lathe's stops are partly covered by the buffer.
- **A big buffer makes the lathe's failures almost irrelevant.** With 32 m, halving them changes nothing that the runs can tell apart (57.3 against 57.4): the mill already hardly starves.
- **The buffer and maintenance replace each other, partly.** Halving the lathe's failures with an 8 m buffer gives the same as doubling the buffer to 16 m (56.5). Which is cheaper is a question the simulation can frame, not answer.
- **A more reliable mill raises the ceiling.** It makes 61.5 parts an hour after failures instead of 57.1, so a larger buffer now has more to gain (58.7 to 61.3).

## Speed of the mill

[The mill decision](model:decisions.mill) speeds up the slower machine.

| The mill | Its rate after failures | Bottleneck | Buffer 8 m | Buffer 32 m | Mill starved (8 m) |
|---|---|---|---|---|---|
| As now, 54 s | 57.1 /h | the mill | 55.0 ± 0.3 | 57.3 ± 0.3 | 4.2% |
| 10% faster, 49 s | 63.5 /h | the mill | 59.6 ± 0.3 | 62.7 ± 0.4 | 6.7% |
| 20% faster, 43 s | 71.4 /h | **the lathe** (67.9 /h) | 63.0 ± 0.4 | 66.4 ± 0.4 | 12.2% |

**What to see:**

- **Speeding up the bottleneck raises throughput directly,** more than any buffer: a 10% faster mill with an 8 m buffer ships more than the current mill with 48 m.
- **A balanced line needs more buffer.** With the mill 10% faster, the two machines are close (68 against 64 an hour), and the lathe refills the buffer slowly: the V-graph says an average stop now takes 108 minutes to make up. The buffer from 8 to 32 m now adds 3.1 parts an hour, against 2.2 before.
- **Make the bottleneck fast enough and it moves.** A mill 20% faster than now is faster than the lathe, and the lathe becomes the bottleneck. The V-graph's tip moves to the lathe, and c2 now protects the lathe from the mill's stops by having room for its parts. The mill is now the one starved, about 7 to 12% of the time, as the lathe was blocked before: the faster machine waits for the slower one.

Back to [the concept](the-concept.md), or see [where it shows up](where-it-shows-up.md).
