# Command line

`simulancer` has eight commands. Each takes `--help`. Models and [scenario files](scenarios.md) work anywhere a model is expected.

A model reads its data files (`file:`) relative to its own folder, and a scenario relative to its base's. `--data-dir` reads them from another folder, for a model written somewhere else, such as one a program generates in a temporary folder.

The text below is the output of `simulancer <command> --help`.

## `validate`

```text
Check a model or scenario file for errors without running it

Usage: simulancer validate [OPTIONS] <MODEL>

Arguments:
  <MODEL>  Path to the model or scenario YAML file

Options:
      --layout <LAYOUT>      Layout file to check [default: <model>.layout.yaml next to the model, if present]
      --data-dir <DATA_DIR>  Folder the model's data files (`file:`) are read from [default: the model's folder, or a scenario's base's]
  -h, --help                 Print help
```

Besides errors, `validate` (and `run`, after its table) warns about a server that more parts reach than it can take, where the model alone says so: a source with a mean time between arrivals and no schedule, routing by fixed shares (one output, probabilities, in turn), and a server fed by queues without a limit. Behind a limited queue or conveyor the excess blocks or loses parts upstream instead, which the run shows.

```text
warning: `machine` can take about 50 parts/h (1 at a time, 1.2 min each), but about 60 parts/h reach it: the parts waiting for it will pile up without end
```

The Modeling page shows the same warning above the diagram:

![The overload warning on the Modeling page](images/overload-warning.webp)

## `run`

```text
Run a model's experiment, print a summary and write result files

Usage: simulancer run [OPTIONS] <MODEL>

Arguments:
  <MODEL>  Path to the model or scenario YAML file

Options:
  -r, --replications <REPLICATIONS>
          Number of replications, overriding the model's `experiment.replications`
  -t, --threads <THREADS>
          Threads to run replications on [default: all CPU cores]
  -o, --output-dir <OUTPUT_DIR>
          Where to write result files [default: results/<model name>]
      --log-replication <LOG_REPLICATION>
          Which replication to write the event log for (when the model asks for one) [default: 1]
      --excel
          Also write results.xlsx: every measure and every replication, as an Excel workbook
      --layout <LAYOUT>
          Layout file for the animation [default: <model>.layout.yaml next to the model, if present]
      --data-dir <DATA_DIR>
          Folder the model's data files (`file:`) are read from [default: the model's folder, or a scenario's base's]
      --max-parts <N>
          The most parts in the model at once: a run that passes it stops with an error, before parts piling up without end take all the memory [default: 1000000]
  -h, --help
          Print help
```

## `compare`

```text
Compare a scenario against a base model: paired replications with common random numbers, and a confidence interval on each difference

Usage: simulancer compare [OPTIONS] <BASE> <SCENARIO>

Arguments:
  <BASE>      The base model
  <SCENARIO>  The scenario to compare against the base. Its experiment settings (seed, replications, warm-up, run length) must match the base's

Options:
  -r, --replications <REPLICATIONS>  Number of replications for both, overriding the models' setting
  -t, --threads <THREADS>            Threads to run replications on [default: all CPU cores]
  -o, --output-dir <OUTPUT_DIR>      Where to write comparison.json [default: results/<base>-vs-<scenario>]
      --excel                        Also write comparison.xlsx: every measure of both, their difference and its interval, as an Excel workbook
      --data-dir <DATA_DIR>          Folder both models' data files (`file:`) are read from [default: each model's folder, or a scenario's base's]
      --max-parts <N>                The most parts in the model at once: a run that passes it stops with an error, before parts piling up without end take all the memory [default: 1000000]
  -h, --help                         Print help
```

## `test`

```text
Run models and check their expected results (`expect:`); fails when one isn't met, for CI

Usage: simulancer test [OPTIONS] <MODELS>...

Arguments:
  <MODELS>...  Model or scenario files to test

Options:
  -r, --replications <REPLICATIONS>  Number of replications, overriding each model's setting
  -t, --threads <THREADS>            Threads to run replications on [default: all CPU cores]
  -o, --output-dir <OUTPUT_DIR>      Where to write each model's result files [default: results/<model name>]
      --data-dir <DATA_DIR>          Folder the model's data files (`file:`) are read from [default: the model's folder, or a scenario's base's]
      --max-parts <N>                The most parts in the model at once: a run that passes it stops with an error, before parts piling up without end take all the memory [default: 1000000]
  -h, --help                         Print help
```

`test` runs each model and checks its [expected results](models.md#expected-results-expect). It prints each one with its value and a verdict, and exits with status 1 if any isn't met, so it can run in CI:

```console
$ simulancer test examples/conveyor-line.yaml
examples/conveyor-line.yaml (30 replications): expected results: 3 of 3 met
  throughput at shipping: 55.9 /h ± 0.3 /h, expected the mean at least 54.0 /h · met
  time in system at shipping: 25.76 min ± 0.54 min, expected the whole interval at most 40.00 min · met
  Lathe busy: 77.6% ± 0.4%, expected the mean between 70.0% and 85.0% · met

3 of 3 expected results met
```

`run` prints the same lines after its table, and the report has an *Expected results* section.

## `serve`

```text
Serve the web application and its HTTP API

Usage: simulancer serve [OPTIONS]

Options:
      --data <DATA>                Data folder: `projects/` (one git repository per project), `scenarios/` (managers' scenarios) and `runs/`. Created if missing. A new one starts with no projects [default: data]
      --host <HOST>                Address to listen on. The default only accepts connections from this machine; use 0.0.0.0 to serve other machines, which then have to sign in (see `--login`) [default: 127.0.0.1]
      --login <WHEN>               Whether people sign in with an account of this server. `auto`: when it listens to other machines and `--role-header` doesn't say who's who. `always`: also on this machine only, for a proxy that adds HTTPS and no logins. `never`: whoever reaches the server can do everything [default: auto] [possible values: auto, always, never]
      --allowed-host <NAME>        A name people reach the server by, such as the proxy's public name (repeat it, or separate names with commas). The server answers only requests for its IP address, `localhost` and these names, so a page on another site can't reach it by pointing a name of its own at it
      --port <PORT>                [default: 8080]
  -t, --threads <THREADS>          Threads per run [default: all CPU cores]
      --role-header <ROLE_HEADER>  Turns roles on: the header the reverse proxy sets with the user's groups (e.g. `X-Forwarded-Groups`). Users in a modeler group can build and publish models; everyone else only builds and compares scenarios. The proxy signs people in then, not this server
      --modelers <MODELERS>        The groups, in the role header, of people who build models (comma-separated) [default: modeler]
      --max-replications <N>       The most replications a run may ask for, resampling included; a bigger one is refused, so a typo can't hold the server for days [default: 10000]
      --max-simulated-days <DAYS>  The longest a replication may simulate, warm-up included, in days [default: 3650]
      --max-parts <N>              The most parts in a model at once: a run that passes it stops with an error, before parts piling up without end take all the memory [default: 1000000]
  -h, --help                       Print help
```

## `reset-password`

```text
Give an account of the server a new password, printed once: for an administrator who lost theirs. Works while the server runs

Usage: simulancer reset-password [OPTIONS] <NAME>

Arguments:
  <NAME>  The account's name

Options:
      --data <DATA>  The server's data folder [default: data]
  -h, --help         Print help
```

Run it on the server, as the user it runs as or as root; the account is signed out everywhere. See [Accounts](deploy.md#accounts-and-signing-in).

## `fit`

```text
Suggest a distribution for observed durations: a column of a CSV file or an Excel sheet, or a plain list with one value per line

Usage: simulancer fit [OPTIONS] <FILE>

Arguments:
  <FILE>  The CSV file (or plain list) with the observed durations, or an Excel workbook: `times.xlsx` reads its first sheet, `times.xlsx#Sheet` the sheet named Sheet

Options:
  -c, --column <COLUMN>  The column to fit, by header name or position (1 is the first). Needed when the file has more than one column
  -u, --unit <UNIT>      The unit the values are in: s, min, h or d [default: min]
      --empirical        Print the values as `empirical(...)`, to use the data as they are
      --json             Print the fit as JSON, for scripts: the data's summary, every candidate with its numbers, the best fit and the warnings
  -h, --help             Print help
```

For example, for a CSV file with the minutes each order took in a column named `minutes`:

```console
$ simulancer fit service.csv --column minutes
service.csv: 200 values, mean 4.841 min, sd 3.06 min, from 0.9 to 19.1 min

  distribution                                KS D       p        mean          sd
  lognormal(mean: 4.83 min, sd: 3.033 min)   0.052   0.641    4.83 min   3.033 min
  gamma(3.123, 1.55 min)                     0.092   0.062   4.842 min    2.74 min
  weibull(1.729, 5.474 min)                  0.110   0.014   4.879 min   2.909 min
  pert(0.4166 min, 2.262 min, 19.58 min)     0.117   0.008   4.842 min   3.053 min
  exponential(4.842 min)                     0.265   0.000   4.842 min   4.842 min
  triangular(0.9 min, 0.9 min, 19.1 min)     0.272   0.000   6.967 min    4.29 min
  uniform(0.9 min, 19.1 min)                 0.488   0.000      10 min   5.254 min

best fit: lognormal(mean: 4.83 min, sd: 3.033 min)
```

The file can be separated by commas, semicolons or tabs, with or without a header row; with semicolons or tabs, a decimal comma is read too. Each distribution's parameters are estimated by maximum likelihood (uniform and triangular from the range, with the mode that matches the mean; PERT and beta from the range, the mean and the standard deviation). A beta is listed only when none of the others is close (p below 0.05): with four parameters it follows almost any data, and it cuts the long times at its max. An exponential, lognormal, gamma or Weibull is also tried with a fixed time added, as in `4.98 min + gamma(2.22, 0.925 min)`, for data that never go below a minimum; it's listed only when it's clearly closer than all the others, with a *KS D* of at most two thirds of theirs. A normal is tried only when the data's mean is at least three standard deviations above zero: nearer zero the data are skewed, and a lognormal or gamma fits them better. *KS D* is the largest gap between the fitted distribution and the data's, so smaller is better. The p-values come from the Kolmogorov distribution and are optimistic, since the parameters were estimated from the same data: use them to rank, not as a test. Several distributions often fit about equally well; then prefer the simpler one, or the one that matches how the process works (Law, *Simulation Modeling and Analysis*, chapter 6).

With `--json` it prints the same as JSON, for scripts and the [Python package](https://simulancer.github.io/simulancer-python/): numbers stay numbers, in the `unit` given.

```json
{
  "format": "simulancer-fit/1",
  "file": "service.csv",
  "column": "minutes",
  "unit": "min",
  "count": 200,
  "mean": 4.841, "sd": 3.06, "min": 0.9, "max": 19.1,
  "candidates": [
    { "expression": "lognormal(mean: 4.83 min, sd: 3.033 min)", "ks": 0.052, "p": 0.641, "mean": 4.83, "sd": 3.033 },
    ...
  ],
  "best": "lognormal(mean: 4.83 min, sd: 3.033 min)",
  "empirical": "empirical(0.9 min, ...)",
  "warnings": []
}
```

`candidates` are best first, as in the table. `empirical` is the values as `empirical(...)`, or `null` above 1,000 values, where it would make the model unreadable. `warnings` are the sentences the table prints after `warning:`, for a best fit far from the data or too few values.

## `calibrate`

```text
Find the values of some numbers in a model, within limits, that make its results closest to what the real system did (`observed:`)

Usage: simulancer calibrate [OPTIONS] --vary <VARY> <MODEL>

Arguments:
  <MODEL>  The model, with `observed:` values

Options:
      --vary <VARY>                  A number to calibrate and its limits: `path=low..high`, like `servers.mill.failures.0.downtime=4 min..20 min`. Repeat for several
  -r, --replications <REPLICATIONS>  Number of replications for each candidate, overriding the model's
  -t, --threads <THREADS>            Threads to run replications on [default: all CPU cores]
      --write <WRITE>                Write a scenario file with the calibrated values
  -o, --output-dir <OUTPUT_DIR>      Write calibration.json (the values, the distances and the observed results before and after) in this folder
      --data-dir <DATA_DIR>          Folder the model's data files (`file:`) are read from [default: the model's folder, or a scenario's base's]
      --max-parts <N>                The most parts in the model at once: a run that passes it stops with an error, before parts piling up without end take all the memory [default: 1000000]
  -h, --help                         Print help
```

Finds the values of some numbers in the model, within the limits given, that bring its results closest to what the real system did (`observed:`). For example, a repair time nobody measured:

```console
$ simulancer calibrate two-cells.yaml --vary "servers.mill_b.failures.0.downtime=4 min..20 min" --write two-cells-calibrated.yaml
```

It prints the values before and after, each observed result before and after, and with `--write`, a scenario file with the calibrated values, to run or compare. With `--output-dir`, it also writes the same in `calibration.json`, for scripts: each number's limits, start and calibrated value, the changes as a scenario would list them, both distances and the observed results before and after. See [Calibrating](methods/model-validation.md#calibrating).
