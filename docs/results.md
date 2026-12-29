# Results

`simulancer run` writes its results to `results/<model name>/` (`--output-dir` to change it). A run on the web app keeps the same files, which you can download from its report on the Modeling page (pick the run under *History*).

| File | What it holds |
|---|---|
| `report.html` | The report: one self-contained file with charts, which works offline and can be attached to an email. |
| `summary.json` | Every measure with its confidence interval, and the warm-up check. |
| `replications.csv` | The raw value of every measure in every replication. |
| `replications.parquet` | The same values in [Parquet](https://parquet.apache.org), typed, for pandas, R, DuckDB or Power BI. |
| `over_time.json` | The numbers behind the report's *Over time* chart, when the model has [variables](definitions/variables.md) or [measures followed over time](definitions/measures.md) (`track`). See [Over time](#over-time). |
| `events.jsonl` | The event log behind the animation, for one replication, when the model asks for it (`outputs.event_log: jsonl`). |
| `events.parquet` | The same events in Parquet, for analysis, when the model asks for it (`outputs.event_log: parquet`). |
| `layout.json` | The drawing the animation uses, when the model has a layout file. |
| `results.xlsx` | With `run --excel`, and from the web app's **Excel** link: every measure (with its interval, sd, min and max) and every replication as an Excel workbook, in the units the report shows, as numbers ready to chart. On the web app it starts with the project's key results. `compare --excel` writes `comparison.xlsx`, every measure of both models with the difference and its interval. |

The same model with the same seed gives byte-identical files, whatever the number of threads.

## Where they are

=== "Web app"

    Every run is under *History*, in the bar on the left of the Modeling page; its report opens in place of the diagram, and its files download from there.

=== "Command line"

    In `results/<model name>/`, or the `--output-dir` given to `run`.

=== "Python"

    ```python
    results = simulancer.Model("line.yaml").run()
    results.measures        # summary.json's measures, one row each
    results.replications    # replications.parquet
    results.events          # the event log, when the model asks for one
    results.over_time       # over_time.json, one row per series and stretch of the run
    results.report          # the path of report.html
    ```

=== "HTTP API"

    `GET /api/v1/runs/{id}/files/{name}`, with `name` one of the files above. See [HTTP API](api.md#get-apiv1runsidfilesname).

## The report

- **Headline tiles:** throughput and time in system at the sinks, how often sources were stopped or lost parts, and the total cost and cost per part when the model has [costs](models.md#costs). Each comes with its 95% confidence interval and the range across replications.
- **Warnings,** when the results show a mistake in the model: a queue in a [match](objects/queues.md#holding-parts-hold) that never got a part, or a [measure followed over time](definitions/measures.md) that was undefined, like a division by zero, with when it first happened; or a [formula](format.md#formulas) for a `process_time` or a `patience` that came out below zero, or not a number, with how many times: those count as zero, and `max(..., 0 s)` in the formula says that's meant. The CLI prints them too.

  ![Two warnings at the top of a report](images/run-warnings.webp)
- **The model's measures:** each of the model's own [measures](definitions/measures.md), with what it measures and its confidence interval.
- **Over time,** when the model has [variables](definitions/variables.md) or [measures followed over time](definitions/measures.md) (`track`): the path of one of them over the whole run, picked from a list, with the warm-up shaded. Each point is its mean over a stretch of the run (a 120th of it, or a day with shifts, as in the warm-up check), averaged across replications. The same numbers are in [`over_time.json`](#over-time).
- **Where each server's time goes:** busy, blocked (its output was full), failed and idle (nothing to work on), as shares of its capacity over the measured time (over its shifts, for a server with a schedule).
- **The line's V-graph**, when the model is a serial line: each machine's rate while working and after failures, the bottleneck at the tip, and the buffers between machines in time of the bottleneck's output, with whether each one covers an average stop of the machine beside it and makes it up before the next. See [The V-graph of a line](methods/v-graph.md).
- **Where the parts' time goes**, once a server is marked `value_added`: for each sink, a part's time in system split into value-added processing, other processing, travel and waiting, and the value-added share. See [Servers](objects/servers.md#how-it-works).
- **How full the conveyors run:** mean parts against capacity, and how often each conveyor was full.
- **Queues:** how many wait on average and at most, how long each waits (mean and 90th percentile), the share served within the target wait where the model sets one, and how often a limited queue is full.
- **What it costs:** with [costs](models.md#costs), each object's cost and its share of the total. With a `value_added` server too, *Where each part's cost goes* splits what the parts that left at each sink cost into value-added processing, other processing, travel and waiting, in the colors of their time, and says how much of the total is on no part.
- **How much the observed data adds**, with `input_uncertainty`: the sinks' results and those the data moves most, with the run's own interval, the interval once the data's uncertainty counts, and the data's share. See [How much the data adds](methods/input-uncertainty.md).
- **Variation across replications:** one dot per replication with the mean and its confidence interval, so a single lucky run can't pass for the answer.
- **Warm-up check:** parts in the system over time, with the model's warm-up shaded and a suggested one. See [Warm-up](methods/warmup.md).
- **Replications check:** whether the key results' intervals are as narrow as the model's precision asks (± 5% by default), and about how many replications would make them so. See [How many replications](methods/replications.md#how-many-replications).
- **All measures:** the full table.

Every chart has tooltips with the confidence intervals, and every value is also in the table, so nothing depends on hovering.

## Recording the animation

**Record**, under the animation on the Modeling page, records it as a video file while it plays, at the speed being watched, until **Stop recording** is clicked or the run ends; the clock and the counts are drawn into the video. It's MP4 where the browser records one (recent Chrome and Safari) and WebM otherwise (Firefox); a WebM file plays in browsers and most players, and a converter turns it into MP4 for a tool that needs one. The file is named for the run. The video has the animation's size on the page: make the window that size first, or zoom with **Fit**.

![A frame of a recorded animation, with its clock](images/animation-recording.webp)

## `summary.json`

Values are in standard units (seconds, fractions, parts, parts per hour), with the unit spelled out. Costs are in the model's currency: `cost` for an amount, and `cost/h`, `cost/day`, `cost/week` or `cost/working h` per period; the model's total cost and cost per part have `object_type` and `object` `model`.

```json
{
  "format": "simulancer-summary/0.1",
  "simulancer_version": "0.11.0",
  "model": "conveyor-line",
  "seed": 20261009,
  "replications": 30,
  "warmup": 28800.0,
  "run_length": 432000.0,
  "confidence": 0.95,
  "measures": [
    {
      "object_type": "source", "object": "arrivals", "measure": "blocked",
      "unit": "fraction", "n": 30,
      "mean": 0.0717, "half_width": 0.0049, "sd": 0.0130,
      "min": 0.0396, "max": 0.1040
    }
  ],
  "warmup_check": {
    "response": "parts in the system", "bin": 3840.0,
    "mean": [...], "smoothed": [...], "window": 5,
    "cut_by": "bin", "suggested": 38400.0, "settles": true
  },
  "precision_check": {
    "target": 0.05, "replications": 30,
    "results": [
      {
        "label": "time in system at shipping",
        "object_type": "sink", "object": "shipping", "measure": "time in system",
        "scale": "relative", "half_width": 0.021, "wanted": 0.05,
        "enough": true, "replications_needed": null
      }
    ]
  }
}
```

The model's own [measures](definitions/measures.md) are in `measures` like the built-in ones, with `object_type` `measure` and the measure's name as `object`: `time` (seconds), `throughput` or `mean parts`. The same goes for `replications.csv` and `replications.parquet`.

`expectations` (when the model has [expected results](models.md#expected-results-expect)) has one entry per expectation, with its limits in standard units, the mean and half-width, and `met`.

`observations` (when the model has [observed values](models.md#observed-values-observed)) has one entry per observed result: the values and their mean, the model's mean and half-width, the difference with its 95% interval, and the `verdict` (`consistent`, `close` or `off`).

`warnings` (when there are any) lists the report's warnings, as sentences.

`line` (when the model is a serial line) holds the [V-graph](methods/v-graph.md): `machines` in line order (`nominal_rate` and `effective_rate` in parts per hour, `availability`, `mean_repair` and `between_stops` in seconds, and the measured `busy`, `blocked`, `failed` and `idle` shares), `buffers` from the source to the sink (`capacity` in parts, `time` in seconds of the bottleneck's output, and for a buffer between machines `protects`: the `side`, the `machine` whose stops it absorbs, the parts an average stop `needed`, whether it's `covered`, the `recovery` time and whether it's `in_time`), `bottleneck` and `bottleneck_measured`, `arrivals` and the measured `throughput` in parts per hour. A rate that isn't known (a process time by part type) is `null`.

`precision_check` has one entry per key result. `scale` is `relative` (the half-width as a share of the mean) or `points` (shares of time, where 0.01 is one point); `replications_needed` is filled in when the interval is wider than `wanted`.

## `replications.csv`

One row per replication and measure, ready for a spreadsheet, pandas or R:

```text
replication,object_type,object,measure,unit,value
1,source,arrivals,blocked,fraction,0.05759960605324074
2,source,arrivals,blocked,fraction,0.07628457237037037
```

`replications.parquet` holds the same rows, with `replication` as an integer and `value` as a double (null where the CSV cell is empty):

```python
import pandas as pd
values = pd.read_parquet("results/conveyor-line/replications.parquet")
values.groupby(["object", "measure"])["value"].mean()
```

## Over time

`over_time.json` is written when the model has [variables](definitions/variables.md) or [measures followed over time](definitions/measures.md) (`track`). It holds what the report's *Over time* chart draws: the whole run, warm-up included, cut into equal stretches (a 120th of it, or a day with shifts), and each series' mean in each stretch, averaged across the replications.

```json
{
  "format": "simulancer-over-time/0.1",
  "bin": 1440.0,
  "series": [
    { "kind": "variable", "name": "open", "unit": "number", "mean": [1.2, 2.8, 3.1] },
    { "kind": "measure", "name": "over_limit", "unit": "share", "mean": [0.0, 0.21, null] }
  ]
}
```

- `bin` is the length of each stretch, in seconds; the first starts at time 0, so the warm-up (`warmup` in `summary.json`) covers the first ones.
- `kind` is `variable` or `measure` (a `track` measure); `unit` is `number`, `share` (a condition: 1 while it holds) or `time` (seconds).
- `mean` has one value per stretch, `null` where the series was never defined, as a division by zero.

## The event log

`events.jsonl` is [JSON Lines](https://jsonlines.org): a header with the model's structure, then one event per line, with its time in seconds (exact to the microsecond) and objects referred to by name. It covers the whole run, warm-up included. It's the largest file, about 6 MB for five days of the conveyor line, so models only write it when they ask for it.

The header's `conveyors` lists every connection: `queue` is true for a queue, `transport` says who carries a transport's parts, and any other is a conveyor. `length` (meters), `speed` (meters per second), `spacing` and `accumulating` are only a belt's, `travel_time` (seconds) only a conveyor's without them, and `capacity` is `null` when there's no limit; what doesn't apply is `null`.

`events.parquet` holds the same events, one row each, for analysis rather than the animation. Its columns are the keys of `events.jsonl`: `t` (seconds), `type`, then `part`, `source`, `server`, `sink`, `conveyor`, `entity`, `slot`, `resource`, `units`, `failure`, `attribute`, `value`, `fleet`, `vehicle`, `from`, `to`, `until` and `by` (the part carrying it, for `picked_up` and `dropped_off`). Each is null where an event of that type doesn't have it. The header of `events.jsonl` is in the file's metadata, under the key `simulancer`.

It's about a tenth of the size: 3.2 MB against 38 MB for 35 days of the warehouse template, written in about the same time. Ask for both with `event_log: [jsonl, parquet]`.

```python
import duckdb
duckdb.sql("""
    select server, count(*) as parts
    from 'results/warehouse/events.parquet'
    where type = 'finished_process' and t >= 7 * 86400   -- after the warm-up
    group by server
""")
```
