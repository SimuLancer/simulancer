# The concept

A failure is any stop of a machine that isn't planned around the work: a breakdown, a jam, a tool that wears out, a power cut. While it's stopped, the part in hand waits, the parts in front of it pile up, and the machine after it runs out of work.

## Availability, MTBF and MTTR

Maintenance records usually give two numbers:

- **MTBF, mean time between failures:** how long the machine works, on average, from a restart to the next stop.
- **MTTR, mean time to repair:** how long a stop lasts, on average, from the stop to the restart. It's everything in between: waiting for the technician, finding the fault, the spare part, the repair, the test.

The machine goes through cycles of working (MTBF on average) and being down (MTTR on average). Its **availability** is the share of each cycle it works:

```
availability = MTBF / (MTBF + MTTR)
```

For [the press](model:servers.press): 2 h / (2 h + 12 min) = 120 / 132 = 90.9%. Its rate while it works is 60 parts an hour, so working flat out it makes 60 × 0.909 = **54.5 parts an hour**. That's its *effective rate*. Since 48 parts arrive each hour, it has 6.5 parts an hour to spare: enough on average, but not by much.

Two consequences follow straight from the formula:

- **Only the ratio matters to availability.** 20 min / 2 min, 2 h / 12 min, 6 h / 36 min and 12 h / 72 min all give 90.9%.
- **When availability falls below the load, nothing saves the line.** At 2 h / 36 min it's 77%, so 46.2 parts an hour; with 48 arriving, the queue in front of the press grows for as long as the run lasts.

## The same availability, two shapes

Availability says how much a machine can make. It says nothing about how long parts wait. Look at the queue in front of the press over two days of one run, for three shapes with the same 90.9%:

![Parts waiting for the press over 48 hours of one replication, for MTBF 20 min and MTTR 2 min, MTBF 2 h and MTTR 12 min, and MTBF 12 h and MTTR 72 min. Short stops leave a few parts waiting; each 72-minute stop piles up more than 100 and takes hours to clear.](images/three-shapes.webp)

With stops of 2 minutes, a stop catches one or two parts and the press clears them in a few minutes. With a stop of 72 minutes, about 58 parts arrive while it's down (48 an hour × 1.2 h). Once it's back, the press makes only 12 parts an hour more than arrive (60 − 48), so catching up takes about 5 hours of uninterrupted work, and more when it breaks down again meanwhile. Every part that arrives during those hours waits too.

So a long stop costs much more waiting than the same downtime cut into short stops. Doubling the length of each stop, at the same availability, means half as many stops, but each one catches twice as many parts and takes twice as long to clear: the total waiting roughly doubles. In this template's runs, every minute added to the MTTR (with the MTBF scaled to keep 90.9%) adds about half a minute to the mean lead time. The spread of the repairs matters for the same reason: a few very long repairs do more harm than many average ones, which is why repair times are better described by a lognormal than by a single number. See [Experiments](experiments.md) for the numbers.

This is the practical lesson behind preventive maintenance and quick fixes: if you can't stop the press from failing, shorter stops are worth more than their share of the downtime suggests.

## What happens to the part in hand

When the press breaks down in the middle of a part, the part stays in it. Two things can happen after the repair:

- **It carries on** where it stopped, like a machine that was paused.
- **It starts again** from the beginning, like a heat treatment or a glue that has set: the work already done is lost.

Starting again costs, per breakdown, the time the part had already been in the press: about half a process time on average. That matters only when breakdowns are frequent compared with the process time. Here, with a 1-minute process time, it's barely visible with a breakdown every 12 hours, and adds 2 points of busy time with a breakdown every 20 minutes.

## Wear by time, by work or by parts

What makes a machine fail decides which clock its MTBF runs on:

- **Clock time:** power cuts, a supplier's shortage, a sensor that drifts. They happen whether the machine works or not, so a machine idle half the day fails just as often.
- **Working time:** tool wear, jams, a belt that stretches. They happen only while it works: a machine busy half the time fails half as often per day. The press's breakdowns count this way.
- **Parts made:** a tool change every 250 parts, a cleaning every 200 batches. Stops follow the count, not the hours. [The trimmer](model:servers.trim) changes its tool this way, so it stops 48 / 250 = 0.19 times an hour at today's load, and more often if more parts arrive or if it works faster.

The clock changes what the formula means. MTBF / (MTBF + MTTR) is the availability of a machine that works all the time. The press works 80% of the time, so in this template's runs it's down 80% × 12 min / 2 h = 8.0% of the time, not 9.1%: it doesn't wear while it waits for parts. Its *effective rate*, what it can make when it's busy, is still 54.5 parts an hour.

Next: [In SimuLancer](in-simulancer.md), how the model writes all this.
