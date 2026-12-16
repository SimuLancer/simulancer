# Failures

Machines stop: they break down, jam, wait for a technician or need a new tool. This template is the smallest line that shows how those stops behave: a [press](model:servers.press) that breaks down at random, then a [trimmer](model:servers.trim) that changes its tool every 250 parts, with a [buffer of 10 parts](model:queues.buffer) between them.

```
                 waiting                buffer (10)               done
  orders ───────────────> press ─────────────────> trim ─────────────> shipping
  48 parts/h              60 parts/h               66.7 parts/h
  (exponential)           breaks down at random:   changes its tool
                          MTBF 2 h of work,        every 250 parts,
                          MTTR 12 min              8 to 12 min
```

The idea in one paragraph: a machine's **availability** is the share of the time it can work: MTBF / (MTBF + MTTR), the mean time between failures over the mean length of a whole cycle of working and being repaired. The press's is 2 h / (2 h + 12 min) = 90.9%, so it can make 60 × 0.909 = 54.5 parts an hour, a little more than the 48 that arrive. Availability tells you how much a machine can make. It doesn't tell you how long parts wait: stops of 72 minutes every 12 hours give the same 90.9% as stops of 2 minutes every 20, and in this template's runs parts take five times longer to get through the line with the long ones.

Every number is illustrative: it's a small model for learning, not a real plant.

## What to try first

1. **Run it as it is** and look at the press on the results: about 80% *busy*, 8% *failed*, 268 breakdowns in the 28 days measured, and parts in the system about 12 minutes.
2. **Change the shape of the stops, not their share:** on the Simulation page, set [the MTBF](model:decisions.mtbf) to 12 hours and [the MTTR](model:decisions.mttr) to 72 minutes. The press is still down 8% of the time and ships the same 48 parts an hour, but the lead time triples. Then try 20 minutes and 2 minutes.
3. **Break the balance:** keep the MTBF at 2 hours and set the MTTR to 36 minutes. Availability falls to 77%, below what arrives, and the line can no longer keep up.

## The pages

- **[The concept](docs/the-concept.md):** availability, MTBF and MTTR; why long, rare stops hurt more than short, frequent ones; wear by time, by work or by parts.
- **[In SimuLancer](docs/in-simulancer.md):** each property of the two failures, what the results report, and what this model leaves out.
- **[Experiments](docs/experiments.md):** each decision on the Simulation page, with numbers from this template's runs.
- **[Where it shows up](docs/where-it-shows-up.md):** the other templates where failures matter.
