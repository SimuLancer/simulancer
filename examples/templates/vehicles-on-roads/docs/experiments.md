# Experiments

The Simulation page has three decisions: [Tuggers](model:decisions.tuggers) (1 to 6), [Bins per trip](model:decisions.bins_per_trip) (2 to 8) and [Tugger speed](model:decisions.speed) (0.5 to 3 m/s). Every number below comes from the template's runs: 30 replications of 21 days after a one-day warm-up, the same random numbers in each scenario. The 95% confidence intervals are ±0.3 minutes or less for every wait under 10 minutes (±0.9 for the hour-long ones), so the differences in the tables are real ones.

The base model is two tuggers, 4 bins a trip, 1.5 m/s.

## Fleet size

| Tuggers | Wait, line A bins | Wait, line B bins | Busy | Empty travel | Bins per trip | Charging or broken down | Store blocked |
|---|---|---|---|---|---|---|---|
| 1 | 56.0 min | 53.2 min | 87.6% | 24.5% | 3.94 | 12.4% | 4.3% |
| **2** | **5.7 min** | **5.5 min** | **82.2%** | **21.8%** | **2.77** | **11.7%** | **0%** |
| 3 | 2.9 min | 3.1 min | 72.1% | 19.3% | 2.10 | 10.6% | 0% |
| 4 | 2.4 min | 2.5 min | 62.5% | 16.9% | 1.80 | 9.3% | 0% |
| 5 | 2.2 min | 2.3 min | 53.8% | 14.6% | 1.66 | 8.2% | 0% |
| 6 | 2.1 min | 2.3 min | 46.3% | 12.7% | 1.60 | 7.3% | 0% |

- **One tugger can't keep up.** It runs nearly full (4 bins a trip on average), bins wait close to an hour, and 4% of the time both staging lanes are full and the store can't call bins: in a real plant, the lines would starve.
- **The second and third remove the queue.** The fourth saves half a minute, the fifth and sixth almost nothing. What's left is the drive back from the line and the drivers' breaks (see [The concept](the-concept.md#why-one-more-vehicle-helps-less-than-expected)).
- **Busy falls slower than the fleet grows.** Three tuggers are 72% busy, not 55%: with more of them, each trip carries fewer bins, so there are more trips, more empty drives and more waiting to fill up for the same 40 bins an hour.

## Finding the smallest fleet that meets a target

Say the lines need a bin to be picked up within 4 minutes on average, on both roads. Go up one tugger at a time and stop at the first that meets it:

1. **2 tuggers:** 5.7 and 5.5 minutes. Not enough.
2. **3 tuggers:** 2.9 and 3.1 minutes. Met, with a minute to spare.

Three is the answer at today's speed and load. Before buying the third, try the other two decisions with two tuggers:

| Two tuggers, and | Wait, line A | Wait, line B | Meets 4 min? |
|---|---|---|---|
| 8 bins a trip | 4.3 min | 4.3 min | no |
| 2.5 m/s | 3.6 min | 3.6 min | yes |
| 3 m/s | 3.3 min | 3.2 min | yes |
| 3 m/s and 8 bins a trip | 2.8 min | 2.8 min | yes |
| *for comparison:* three tuggers at 1 m/s | 4.3 min | 4.5 min | no |

So two faster tuggers can do what three slow ones do. Which is cheaper is a question for the price list, not the model; the model says both work. To compare two of these properly, make each a scenario and compare them on the Simulation page: the comparison pairs the replications and gives a confidence interval on the difference.

The mean is what the results report for a transport. A target like "90% of bins within 5 minutes" needs the distribution of the wait, which transports don't report: the mean is a fair guide when, as here, the waits are short and similar on both roads.

## Bins per trip

| Bins per trip (most) | Wait, line A | Wait, line B | Call to delivery, line A | Empty travel | Bins per trip (actual) |
|---|---|---|---|---|---|
| 2 | 16.8 min | 16.4 min | 19.2 min | 29.9% | 1.93 |
| 3 | 7.4 min | 7.0 min | 10.4 min | 24.2% | 2.47 |
| **4** | **5.7 min** | **5.5 min** | **9.2 min** | **21.8%** | **2.77** |
| 6 | 4.7 min | 4.6 min | 8.8 min | 20.2% | 3.01 |
| 8 | 4.3 min | 4.3 min | 8.7 min | 19.7% | 3.10 |

Going from 2 to 4 bins a trip is worth as much as a second tugger. Past 4, trips are rarely full: in 2 minutes of waiting, few more bins come for the same line (one every 2.5 minutes for line A, one every 3.75 for line B). The *call to delivery* time gains less than the wait, because the bins that do get on wait longer on board.

## Speed

| Speed | Wait, line A | Wait, line B | Busy | Empty travel | Store blocked |
|---|---|---|---|---|---|
| 0.5 m/s | 62.8 min | 60.4 min | 87.5% | 34.7% | 6.2% |
| 1 m/s | 9.9 min | 9.3 min | 85.8% | 27.2% | 0% |
| **1.5 m/s** | **5.7 min** | **5.5 min** | **82.2%** | **21.8%** | **0%** |
| 2 m/s | 4.3 min | 4.3 min | 78.8% | 18.1% | 0% |
| 2.5 m/s | 3.6 min | 3.6 min | 76.0% | 15.4% | 0% |
| 3 m/s | 3.3 min | 3.2 min | 73.7% | 13.3% | 0% |

Speed only shortens the drives. At 3 m/s a trip to line A takes 40 s each way instead of 80, but loading, unloading, waiting to fill up and charging take as long as before, so the busy share falls by 8 points, not by half. At 0.5 m/s, a walking pace, the two tuggers can't keep up at all.

## Beyond the decisions

These change the model itself (on the Modeling page, or in `model.yaml`), not a decision, and show where the rest of the wait comes from. Same runs, waits for line A bins:

- **No drivers' breaks** (drivers on `06:00-14:00` and `14:00-22:00`): 3.9 minutes with two tuggers, 1.6 with three, 1.1 with five. With five tuggers, the breaks are half the wait.
- **No charging or breakdowns** (no `failures`): 3.7 minutes with two tuggers, 2.5 with three.
- **No waiting to fill up** (`max_wait: "0 s"`): the wait for a tugger hardly changes (5.6 minutes), but bins get to the line sooner (8.2 minutes from call to delivery instead of 9.2), with 2.15 bins a trip and 28% empty travel instead of 22%. Waiting 5 minutes does the opposite: 3.3 bins a trip, 18% empty travel, 9.9 minutes to the line.

[Where it shows up](where-it-shows-up.md) lists the templates and systems where the same questions come up.
