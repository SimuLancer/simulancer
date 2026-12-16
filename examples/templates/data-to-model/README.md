# From data to a model

How measured times become a model you can trust: read them from a file, choose between the values as they are and a fitted distribution, check the model against what the real system did, calibrate the one time nobody measured, and see how much the size of the sample limits what the model can say.

The system is as small as the idea allows: a service desk. Customers take a ticket, wait for one of two clerks, then pay at a cashier and leave.

```
                  2 clerks              1 cashier
door ──> desk_line ──> desk ──> cashier_line ──> cashier ──> exit
 12 an hour          times from              time never
 (counted)           data/ files             measured: 1 min, a guess
```

- **[The door](model:sources.door):** 12 customers an hour, at random (exponential). They were counted, so this is known.
- **[The desk](model:servers.desk):** two clerks. Its service time is read from [data files](docs/in-simulancer.md#data-files): 300 times the ticket system logged (`data/service-times.csv`) and an earlier stopwatch study of 30 (`data/time-study.xlsx`).
- **[The cashier](model:servers.cashier):** one person. Nobody ever timed it: the model starts from a guess of 1 minute, and the observed values show it's wrong.
- **What the real desk did:** six weeks of mean waits and times from ticket to receipt, and the cashier's busy share from one week of work sampling, are kept in the model as `observed:` values. Every run says whether the model agrees with them.

**The data is synthetic.** The CSV, the workbook and the observed weeks were generated with fixed seeds from a "true" desk that the pages describe in [The concept](docs/the-concept.md#where-this-data-comes-from), so you can see what each method gets right and wrong. No real organization's data is used.

## What to try first

1. **Run it as it is.** The wait at the desk agrees with the real weeks; the time from ticket to receipt and the cashier's busy share are *off*. The desk's data is fine; the cashier's guess isn't.
2. **Calibrate the cashier:** `simulancer calibrate model.yaml --vary "servers.cashier.process_time=0.5 min..5 min"` finds 2.55 minutes, and then every observed result is *consistent*. On the Simulation page, set [the cashier's time](model:decisions.cashier_time) to 2.55 min.
3. **Swap the data:** with [the desk's service time](model:decisions.service_time) set to the 30 stopwatch times, the model predicts waits of 16 minutes where the real desk had 12, although a lognormal fits those 30 times well.
4. **Read *How much the observed data adds*** in the report: even with 300 logged times, almost all the uncertainty about the wait comes from the data, not from the simulation.

## The pages

- [The concept](docs/the-concept.md): why the average alone is wrong, fitted against empirical, validating against the real system, calibrating, input uncertainty.
- [In SimuLancer](docs/in-simulancer.md): data files, `simulancer fit` and Fit from data…, `observed:`, `simulancer calibrate` and `input_uncertainty`, step by step on this model.
- [Experiments](docs/experiments.md): 30 values against 300, fitted against as they are, calibrating and checking on weeks left out, with the numbers from this template's runs.
- [Where it shows up](docs/where-it-shows-up.md): the same steps in other systems.

## Left out on purpose

Opening hours (a week is modeled as 40 opening hours in a row, after a 16-hour warm-up), customers who give up, kinds of request, breaks. They would change the numbers, not the method, and the "true" desk the data comes from leaves them out too.
