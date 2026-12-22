# Running a model

A run plays the model's experiment: its replications, each for the run length after the warm-up, every one on its own random numbers. Every result is a mean over the replications with its 95% confidence interval. The same model with the same seed gives the same numbers, on any computer and with any number of threads.

## Running it

=== "Web app"

    On the **Modeling** page, click **▶ Run**. It runs what's on the page, saved or not. The report opens in place of the diagram, and *History*, in the bar on the left, lists the run with the others. **Back to the model** (or Esc) closes it.

    [![The report: headline results with confidence intervals](../images/tutorial/report.webp)](../images/tutorial/report.webp)

    The replications, run length, warm-up and seed are under *Definitions › Experiment*.

    While a run goes, **Cancel** under its progress bar (or the × next to it in *History*) stops it, and nothing of it is kept. A shared server also refuses a run far bigger than usual: see [Sizing](../deploy.md#sizing).

    ![A run in progress, with Cancel under its progress bar](../images/run-cancel.webp)

=== "Command line"

    ```console
    $ simulancer run examples/conveyor-line.yaml
    conveyor-line: 30 replications × 5 d after 8 h warm-up, seed 20261009 (0.05 s on 12 threads)

                           mean      95% CI        min        max
    ...
    sink shipping
      throughput        55.9 /h    ± 0.3 /h    53.6 /h    57.2 /h
      time in system  25.76 min  ± 0.54 min  22.72 min  29.20 min
    ```

    The result files go to `results/<model name>/`, or `--output-dir`. `--replications` overrides the model's; `--threads` limits the cores. A [scenario file](../scenarios.md) runs the same way. See [Command line](../cli.md#run).

=== "Python"

    ```python
    import simulancer

    line = simulancer.Model("conveyor-line.yaml")
    results = line.run(replications=30)
    results.mean("shipping", "throughput")  # parts per hour
    results.measures                        # one row per object and measure
    ```

    The [Python package](https://simulancer.github.io/simulancer-python/) runs the `simulancer` binary and reads its files back as DataFrames. `seed=`, `replications=`, `threads=` and `output_dir=` work as on the command line.

=== "HTTP API"

    ```python
    import time, requests

    api = "http://simulator:8080/api/v1"
    run = requests.post(f"{api}/runs", json={"project": "conveyor-line", "version": "latest"}).json()
    while (run := requests.get(f"{api}/runs/{run['id']}").json())["status"] in ("queued", "running"):
        time.sleep(0.5)
    summary = requests.get(f"{api}/runs/{run['id']}/files/summary.json").json()
    ```

    Without `version`, the run is of the project's working copy; `latest` or `vN` runs a published version. `changes` runs it with changes on top, as a scenario does. See [HTTP API](../api.md#post-apiv1runs).

## What a run checks

- **The warm-up:** every run checks whether the warm-up was long enough, and warns when the parts in the system settle later or never do. See [Warm-up](../methods/warmup.md).
- **The precision:** when the key results' intervals are wider than the model asks, the run says how many replications would do. See [How many replications](../methods/replications.md#how-many-replications).
- **Expected and observed results,** when the model has them: see [Checking a model](checking.md).

## What it writes

| File | |
|---|---|
| `report.html` | The report, a single file that works offline: headline results, where each server's time goes, the warm-up check, the full table. |
| `summary.json` | Every measure with its mean, interval, standard deviation, minimum and maximum, in standard units, and the checks. |
| `replications.csv`, `replications.parquet` | One row per replication and measure. |
| `over_time.json` | Variables and `track` measures over the run, when the model has any. |
| `events.jsonl`, `events.parquet` | The event log of one replication, when the model asks for one: what the animation replays. |
| `model.yaml` | The exact model that ran (web app and HTTP API). |

See [Results](../results.md) for each file and each section of the report.

## Notes

- **Replications run in parallel** on every core. The numbers don't depend on how many.
- **Same seed, same numbers:** two runs of the same model with the same seed and replications give byte-identical files. Change `experiment.seed` for an independent set of replications.
