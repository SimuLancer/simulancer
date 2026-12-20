# Where it shows up

Every model with measured inputs goes through the steps of [The concept](the-concept.md). What changes from one system to another is where the data comes from and which step is the hard one. The situations below are general patterns, not studies of particular organizations.

## Where the data comes from

- **Logs that already exist:** ticket systems, tills, manufacturing execution systems, warehouse scanners, hospital admission records. They give hundreds or thousands of values for free, but measure what the system records, not always what the model needs: a ticket closed late because the clerk forgot is a long "service time" that never happened. Clean the data before fitting (a histogram shows the impossible values), and say in the project's documentation what was removed.
- **Time studies:** a stopwatch, a video, an observer with a clipboard. Precise about what's measured, but short: 20 to 50 readings is typical. The [Experiments](experiments.md#30-values-against-300) page shows what a sample that size can and can't tell, and the input uncertainty run says whether it's enough for the decision at hand.
- **People who do the work:** when nothing was measured, ask for the shortest, usual and longest time and use a triangular distribution. Then find out which inputs move the results, and measure those.

## Which step is the hard one

- **Service desks, call centers, clinics, check-in counters:** busy close to capacity on purpose, so waits are very sensitive to the mean service time, as in this template. Input uncertainty is usually the largest part of the uncertainty; the decision (one more clerk or not) may be clear even so, when every plausible sample points the same way.
- **Machining and assembly lines:** cycle times vary little and come from machine logs, so fitting is easy. Failures and repairs are the hard inputs: few events, long tails, and repair times that include waiting for a technician. Downtime is the usual candidate for calibration against observed output.
- **Warehouses and order picking:** times depend on the order (lines, distance), so one distribution per task is too coarse; a [table](https://simulancer.github.io/simulancer/docs/definitions/data-files/#tables-tables) of times by order type, or an attribute, often fits the data better than any family.
- **Hospitals and emergency departments:** several kinds of patient mixed in one column of data give two or three humps, like the two kinds of request here. Separate them into part types, each with its own distribution, when the data says which is which; use the empirical distribution of the mix when it doesn't.
- **Any system with a step nobody records:** a handover, a walk, a check by a supervisor. That's what calibration is for, against results that were recorded, with some periods kept out for the check.

## The same steps, in short

1. Read the data from files, kept with the model.
2. Plot it, fit it, and choose between a family and the values as they are.
3. Put what the real system did in `observed:` and read the verdicts.
4. Calibrate only what nobody measured, and check on periods left out.
5. Run with `input_uncertainty`, and collect more data where the data dominates.

[In SimuLancer](in-simulancer.md) has the commands for each.
