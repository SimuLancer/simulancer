# In SimuLancer

Each step of [The concept](the-concept.md), on this template's model. The commands run from the project's folder (or `examples/templates/data-to-model/` in the repository); the numbers are from this template's runs, 120 replications of a 40-hour week after a 16-hour warm-up, seed 20261213.

## Data files

The model reads the desk's times from a file instead of listing them:

```yaml
servers:
  desk:
    capacity: 2
    process_time: "empirical(file: data/service-times.csv, column: minutes, unit: min)"
```

- **`data/service-times.csv`** has a header (`ticket,minutes`) and 300 rows. `column` picks the column by its header, and `unit` says the numbers are minutes.
- **`data/time-study.xlsx`** is an Excel workbook with a sheet named Stopwatch (`reading`, `minutes`, 30 rows). The model reads it without exporting it: `empirical(file: data/time-study.xlsx#Stopwatch, column: minutes, unit: min)`. Keep durations in a workbook as plain numbers: a cell formatted as a time is read as a fraction of a day.
- **Paths are relative to the project's folder,** and every run keeps a copy of the files it read, so a result can always be traced to the data behind it.
- **On the Modeling page,** the files are under **Definitions › Data files**, and a time field's **From a data file** picks a file and a column. A workbook added there is saved as one CSV file per sheet, so the project's history shows what changed in it.

Reference: [Data files and tables](https://simulancer.github.io/simulancer/docs/definitions/data-files/#using-observed-data).

## Fit from data…

`simulancer fit` ranks the usual distributions by how close each is to a column of data:

```console
$ simulancer fit data/service-times.csv --column minutes
data/service-times.csv: 300 values, mean 8.183 min, sd 5.009 min, from 2.1 to 32.8 min

  distribution                                             KS D       p        mean          sd
  1.962 min + lognormal(mean: 6.261 min, sd: 5.325 min)   0.054   0.345   8.223 min   5.325 min
  lognormal(mean: 8.08 min, sd: 4.375 min)                0.096   0.007    8.08 min   4.375 min
  gamma(3.699, 2.212 min)                                 0.129   0.000   8.183 min   4.254 min
  weibull(1.797, 9.28 min)                                0.141   0.000   8.253 min   4.753 min
  ...
best fit: 1.962 min + lognormal(mean: 6.261 min, sd: 5.325 min)
```

No plain family comes close: the best, a lognormal, has p = 0.007. A lognormal with a fixed time added does, but a good fit isn't an explanation. The 300 times come from two kinds of request, and no clerk spends 1.962 minutes on something fixed: with one more parameter, the curve bends enough to follow the mix. It's fine for drawing times like these, and says nothing about a week with more of the long requests. For the 30 stopwatch times the same command finds `lognormal(mean: 8.722 min, sd: 4.156 min)` with D = 0.124 and p = 0.72: 30 values are too few to see the problem.

- **The command line reads CSV and plain lists,** not workbooks: for the stopwatch study, save the sheet as CSV, or use the Modeling page.
- **On the Modeling page,** every time field has **Fit from data…**: pick the file (a workbook too, with its sheet), the column and the unit, and the same ranking appears. **Use** writes the chosen distribution into the model.
- **`--empirical`** prints the values as `empirical(...)`, to paste into the model. With 300 values, reading the file is tidier, and it's what lets the run measure input uncertainty (below).
- The p-values are optimistic, since the parameters come from the same data: use them to rank and to spot a bad fit, not as a formal test.

The [desk's service time](model:decisions.service_time) decision offers the four combinations: each data set, as it is or fitted.

Reference: [`simulancer fit`](https://simulancer.github.io/simulancer/docs/cli/#fit), [Choosing distributions](https://simulancer.github.io/simulancer/docs/guides/distributions/).

## Observed values

What the real desk did is kept in the model, next to what the model predicts:

```yaml
observed:
  - label: Wait at the desk
    object: desk_line
    measure: waiting time
    values: [9.6 min, 12.5 min, 13.0 min, 9.8 min, 13.4 min, 11.8 min]
    source: "Ticket system, weekly means from ticket to call, weeks 1-6 (synthetic)"
  - label: Time from ticket to receipt
    object: exit
    measure: time in system
    values: [20.4 min, 23.8 min, 24.2 min, 20.9 min, 24.7 min, 23.1 min]
    source: "Ticket system and till, weekly means, weeks 1-6 (synthetic)"
  - { label: Cashier busy, object: cashier, measure: busy, value: 50%, source: "Work sampling, one week (synthetic)" }
```

- **`values`** has one value per period, here a week; **`value`** is a single period. They're in the measure's terms: a time with its unit, a percentage for shares of time.
- **`source`** says where the numbers come from.
- Every run compares them with the model and prints a verdict; the report has a section *Compared with the real system*, and `summary.json` has `observations`. As the template ships:

```text
compared with the real system:
  Wait at the desk: observed 11.68 min (mean of 6), model 11.47 min ± 0.96 min · consistent: no clear difference
  Time from ticket to receipt: observed 22.85 min (mean of 6), model 20.68 min ± 0.98 min · off
  Cashier busy: observed 50.0%, model 20.0% ± 0.2% · off
```

With several values, *consistent* means Welch's 95% interval for the difference of the two means includes zero. With one value, it means the value falls where single replications fall 95% of the time. *Close* is a clear difference within 10% (2 points for shares of time); *off* is further.

Reference: [Validating your model](https://simulancer.github.io/simulancer/docs/methods/model-validation/), [Observed values](https://simulancer.github.io/simulancer/docs/models/#observed-values-observed).

## Calibrating

The two *off* verdicts point at the cashier, the one time nobody measured. `simulancer calibrate` searches for its value:

```console
$ simulancer calibrate model.yaml --vary "servers.cashier.process_time=0.5 min..5 min" --write calibrated.yaml
calibrated model.yaml in 14 runs: distance to the observed values 0.3702 -> 0.0007 (sum of squared relative errors)

  servers.cashier.process_time             1 min -> 2.546875 min

compared with the real system, before and after:
  ...
  Time from ticket to receipt: ... model 20.68 min ± 0.98 min · off
    -> Time from ticket to receipt: ... model 22.62 min ± 0.98 min · consistent: no clear difference
  Cashier busy: observed 50.0%, model 20.0% ± 0.2% · off
    -> Cashier busy: observed 50.0%, model 50.8% ± 0.4% · consistent: within the model's spread
```

- **`--vary path=low..high`** names the number to search and its limits, by its path in the model, as a scenario writes it. Repeat it for several numbers.
- **The search** tries each number a step up and down from where it is, keeps what brings the results closer, and halves the step when nothing does. Every candidate runs on the same random numbers, so differences come from the values, not from noise.
- **`--write`** saves a scenario with the calibrated value, to run or compare. On the Simulation page, the same value is [the cashier's time](model:decisions.cashier_time) decision set to 2.55 min.
- **Only numbers** can be calibrated: a constant time, a capacity, a length. That's why the cashier's unknown time is a constant here.

The true mean behind the synthetic data is 2.5 minutes; the calibration found 2.55 from six weeks and one week of work sampling.

Reference: [Calibrating](https://simulancer.github.io/simulancer/docs/methods/model-validation/#calibrating), [`simulancer calibrate`](https://simulancer.github.io/simulancer/docs/cli/#calibrate).

## Input uncertainty

One line in the experiment asks every run how much of the uncertainty comes from the data:

```yaml
experiment:
  replications: 120
  input_uncertainty: { resamples: 20 }
```

The run resamples `data/service-times.csv` 20 times (300 rows drawn with replacement each time, a sample the desk could just as well have given), runs the experiment on each, and splits the variance of the results into the simulation's and the data's. The report's *How much the observed data adds* lists the results the data moves most. As the template ships:

| Result | ± without the data | ± with the data | From the data |
|---|---|---|---|
| Wait at the desk | 0.96 min | 8.03 min | 98% |
| Time from ticket to receipt | 0.98 min | 8.64 min | 99% |
| Clerks busy | 0.8 points | 6.3 points | 98% |
| Cashier busy | 0.2 points | 0.2 points | 0% |

The run takes 21 times as long, about half a second here. Only data files read by `empirical(file: ...)` or `discrete(file: ...)` are resampled: a distribution written in the model, fitted ones included, carries no data the run can resample, so with a fitted option the table reports nothing from the data. That doesn't mean the fitted model is certain: its parameters came from the same 300 or 30 values.

Reference: [How much the data adds](https://simulancer.github.io/simulancer/docs/methods/input-uncertainty/).

Next: [Experiments](experiments.md).
