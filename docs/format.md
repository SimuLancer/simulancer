# Format specification

This page specifies SimuLancer's file formats precisely enough for another program to read and write them. [How a model works](models.md) and the object and definition pages explain what each key *does*; this page says what's *valid*. Where they differ, the implementation (`crates/model`) is the reference, and the difference is a bug in one of them.

## Files and versions

Every file starts with its format and version:

| File | `format` | Written by |
|---|---|---|
| Model | `simulancer/1` | people, the Modeling page |
| Scenario | `simulancer-scenario/1` | people |
| Layout (`<model>.layout.yaml`) | `simulancer-layout/1` | the Modeling page |
| Project (`project.yaml`) | `simulancer-project/1` | the server |
| Summary (`summary.json`) | `simulancer-summary/1` | `run`, the server |
| Replications (`replications.parquet`, in its metadata) | `simulancer-replications/1` | `run`, the server |
| Over time (`over_time.json`) | `simulancer-over-time/1` | `run`, the server |
| Event log (`events.jsonl`, first line; `events.parquet`, in its metadata) | `simulancer-events/1` | `run`, the server |
| Drawing (`layout.json`) | `simulancer-layout/1` | `run`, the server |
| Comparison (`comparison.json`) | `simulancer-comparison/1` | `compare` |
| Calibration (`calibration.json`) | `simulancer-calibration/1` | `calibrate` |
| Fit (printed) | `simulancer-fit/1` | `fit --json` |

### Compatibility

From SimuLancer 1.0 on, for every format above at version `1`:

- **Your files keep working.** A model, scenario, layout or project that a 1.x release reads is read by every later 1.x release, with the same meaning.
- **Names stay.** Keys, their values, measure names and the fields of the result files aren't renamed or removed in 1.x.
- **Releases add.** A 1.x release can add optional keys, values, measures and fields without changing the version. A file that uses a new key isn't valid for older releases, and a program that reads the results should ignore the fields it doesn't know.
- **A fix can change numbers.** The same model, seed and release always give the same results. A later release can change them when it corrects the engine, and its release notes say so.
- **Version `2`** of a format can only come with SimuLancer 2.0.

Until 1.0 is out, a release can still change a format, and its release notes say so. Files at version `0.1`, from SimuLancer 0.11 and earlier, are refused, not converted.

**New words in formulas** never take a name from a model. When a release adds a word (as `month` and the `pert` distribution were), an attribute or a variable that already has that name keeps its meaning in that model.

## YAML

- **YAML 1.2**, so `yes`, `no` and `on` are strings.
- **Strict:** unknown keys are errors, reported with their line and column.
- **Strings for anything with a unit** (`"8 h"`, `"0.5 m/s"`) and for distributions, so YAML never guesses their type. Quoting is optional where YAML would read a string anyway (`8 h`), but recommended.
- **Maps keep their order.** Object order affects nothing in the results, but writers should keep it so files diff cleanly.

## Values

```ebnf
number      = ["-"], digits, [".", digits], [("e" | "E"), ["+" | "-"], digits] ;
time-unit   = "ms" | "s" | "min" | "h" | "d" ;
length-unit = "mm" | "cm" | "m" | "km" ;
time        = number, " ", time-unit | number ;           (* bare: needs units.time *)
length      = number, " ", length-unit | number ;         (* bare: needs units.length *)
speed       = number, " ", length-unit, "/", time-unit ;
percentage  = number, "%" ;
clock       = hh, ":", mm ;                               (* "00:00" to "24:00" *)
name        = (letter | "_"), {letter | digit | "_"} ;
hyphenated  = (letter | "_"), {letter | digit | "_" | "-"} ;
```

- Objects, measures, attributes, variables and tables have a `name`, since `-` means minus in formulas. A model, part types, schedules, lines, failures, signals and named distributions can have a `hyphenated` one.
- A bare number is in the model's default unit (`units: { time: min, length: m }`); without a default, it's an error.
- Times are rounded to the microsecond when converted. A time the model fixes (a run length, a takt, a wait) can be at most about 36,000 years; a drawn time longer than that, which ends after any run, is cut there.

### Distributions

```ebnf
distribution = time
             | [time, "+"], name, "(", [argument, {",", argument}], ")" ;
argument     = value | parameter, ":", value ;     (* positional, then named *)
```

| Name | Parameters, in order |
|---|---|
| `constant` | `value` (time) |
| `exponential` | `mean` (time) |
| `uniform` | `min`, `max` (times; `min` < `max`) |
| `triangular` | `min`, `mode`, `max` (times; `min` ≤ `mode` ≤ `max`, `min` < `max`) |
| `pert` | `min`, `mode`, `max` (times, as for `triangular`); mean = (min + 4 × mode + max) / 6 |
| `beta` | `alpha`, `beta` (numbers), `min`, `max` (times; `min` < `max`); mean = min + (max − min) × alpha / (alpha + beta) |
| `normal` | `mean`, `sd` (times); cut at zero: a negative draw is drawn again |
| `lognormal` | `mean`, `sd` (times: of the distribution itself) |
| `weibull` | `shape` (number), `scale` (time) |
| `gamma` | `shape` (number), `scale` (time); mean = shape × scale |
| `empirical` | two or more observed values (times), in any order; up to 10,000 |
| `discrete` | values, each with a percentage (`2 min: 30%`, adding up to 100%), a weight (`2 min: 3`) or nothing (equally likely) |

`empirical` and `discrete` also take their values from a data file: `empirical(file: data/x.csv, column: minutes, unit: min)`. `file` is relative to the model file and stays inside its folder (no `..`, no absolute path; `.csv`, `.tsv`, `.txt`, or an Excel workbook `.xlsx`, whose first sheet is read, or the one named after `#`: `data/plant.xlsx#Times`); `column` is a header name or a 1-based position, needed when the file has several columns; `unit` is the unit of the numbers, the model's `units.time` by default. Values can't be negative; up to 1,000,000. `discrete(file: ...)` weighs each value by how often it appears.

With a time before it (`5 min + gamma(2, 1 min)`), that time is added to every draw, and to the mean. It can't be negative, and the distribution can't be one fitted to a file (`fit:`). Anything more than that sum is a [formula](#formulas), which only some fields take.

All parameters are positive (`min` and `constant` may be zero). Inside a [formula](#formulas), a distribution whose arguments have no units draws plain numbers.

### Counts

A whole number of parts, from 1 to 100,000: `20`, `{ min: 20, max: 30 }` (each value equally likely), `"discrete(10: 20%, 20: 80%)"`, or `"discrete(file: data/loads.csv)"` (whole numbers from a data file).

### Formulas

Formulas compute attribute and variable values, route conditions and held queues' conditions. Precedence, lowest first:

```ebnf
formula    = or ;
or         = and, {"or", and} ;
and        = not, {"and", not} ;
not        = "not", not | comparison ;
comparison = "type", ("==" | "!="), part-type
           | sum, [("<" | "<=" | ">" | ">=" | "==" | "!="), sum] ;
sum        = product, {("+" | "-"), product} ;
product    = unary, {("*" | "/"), unary} ;
unary      = "-", unary | atom ;
atom       = "(", formula, ")" | number, [" ", time-unit] | time-of-day
           | "now" | "time_of_day" | "weekday" | day | date
           | attribute | variable | lookup
           | state | distribution | function ;
state      = object, ".", ("parts" | "busy" | "free" | "capacity" | "down") ;
time-of-day = hh, ":", mm ;                 (* 00:00 to 24:00, a time *)
day        = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun" ;
date       = "day_of_month" | "month" | "days_in_month" ;  (* with experiment.starts_on *)
function   = ("if" | "min" | "max" | "floor" | "mod"), "(", formula, {",", formula}, ")" ;
lookup     = table, ".", column ;
```

`now` is the time since the run started, and the run starts on a Monday at 00:00, as [schedules](definitions/schedules.md) do. `time_of_day` is the time since midnight (`mod(now, 1 d)`), so `time_of_day >= 08:00 and time_of_day < 20:00` holds from 8 in the morning to 8 at night on every day of a run. `weekday` is the day of the week as a plain number, 1 for Monday to 7 for Sunday; `mon` ... `sun` are those numbers, so `weekday == sat` and `weekday >= sat` read as they say. A time of day like `08:30` is a time (8.5 h).

When the run has a date (`experiment: { starts_on: 2027-03-01 }`, a Monday), formulas also read the date at `now`: `day_of_month` (1 to 31), `month` (1 for January to 12) and `days_in_month` (28 to 31), so `day_of_month > days_in_month - 3` holds on the last three days of each month. Without a date they're refused. The date counts from the start of the run, warm-up included.

The functions: `if(condition, a, b)` is `a` where the condition holds and `b` otherwise (`a` and `b` of the same kind; only the one it picks is worked out, or draws); `min(a, b)` and `max(a, b)` of two times or two numbers; `floor(x)`, the whole number at or below a plain number (`floor(now / 1 d)` is the day of the run, from 0); `mod(a, b)`, the remainder after dividing by `b`, of two times or two numbers.

A `state` reads an object as it is when the formula is worked out, without changing it: the parts in a server or a connection (`lane_1.parts`: a queue's waiting line, a conveyor's or transport's parts on it, a server's parts in its slots and those collected for a batch or kit); a server's slots working on a part (`busy`, counting those a failure paused), how many more it could start now (`free`, 0 while it's down or off shift), its slots on duty now (`capacity`, its capacity at this time of day, 0 off shift), and whether it's down for a failure (`down`, a condition); a resource's units in use (`busy`), free now (`free`, 0 off shift) and on duty now (`capacity`, 0 off shift). All plain numbers but `down`. A queue's `order` can't read them, since a part's place in line is worked out once, as it joins.

A variable is always a plain number. A held queue's `until` reads what a route's condition reads: variables, the clock, and the part at the front (its attributes, type and table values); not random draws. Each formula
 has a kind: a time, a plain number or a condition. Kinds are checked: a time plus a number is an error, a time divided by a time is a number, and only conditions combine with `and`, `or` and `not`. Bare numbers in formulas are plain numbers; default units don't apply. A `lookup` is a [table](definitions/data-files.md#tables-tables)'s column for the part: a time when the column has a unit, a plain number otherwise.

A formula has at most 1,000 terms (numbers, names, draws), and goes at most 64 levels deep in parentheses, functions, `not` and minus signs.

## A model file

| Key | Required | Contents |
|---|---|---|
| `format` | yes | `simulancer/1` |
| `name` | yes | the model's name |
| `description` | no | text |
| `parts` | no | `{ one, many }`: what flows, for people |
| `units` | no | `{ time, length }`: defaults for bare numbers |
| `entities` | yes | part types: `name: {}`, at least one |
| `attributes` | no | `name: { default }`, at most 8 |
| `variables` | no | `name: starting value` (a plain number) |
| `distributions` | no | `name: distribution`: time distributions with a name, used by that name in any time field |
| `tables` | no | `name: { file, key }`, or `{ rows }` (`key: { column: number }`), or all three; optional `by` (a plain-number attribute) and `units` (`column: s \| min \| h \| d`): values read from a CSV data file, written in the model, or both |
| `sources` | yes | at least one |
| `servers`, `conveyors`, `queues`, `transports`, `vehicles`, `lines`, `sinks`, `resources`, `schedules` | no | maps of name → object |
| `experiment` | yes | `replications` (≥ 1), `run_length` (> 0); optional `seed` (1 if left out), `warmup`, `precision`, `input_uncertainty` (`{ resamples }`, 2 to 200), `starts_on` (the run's first date, a Monday: `2027-03-01`, for formulas that read the date) |
| `energy_price` | no | what a kWh costs, a number of zero or more |
| `outputs` | no | `event_log`, `throughput_per` |
| `measures` | no | the model's own measures: `name: { from, to }`, `{ count }`, `{ level }`, `{ record, at }` or `{ track }`, optional `of` and `when` (not with `level` or `track`); at most 8 with `from` and `to` |
| `expect` | no | expected results: `object`, `measure`, `at_least` and/or `at_most`, optional `check` |
| `observed` | no | what the real system did: `object`, `measure`, `value` or `values`, optional `source`, `close_within`, `holdout` |

Each object's keys are on its page: [sources](objects/sources.md), [servers](objects/servers.md), [conveyors](objects/conveyors.md), [queues](objects/queues.md), [sinks](objects/sinks.md), and the [definitions](models.md#definitions). Beyond the keys, a model is valid only if:

- **Names** are unique across sources, servers, conveyors, queues, transports, vehicles, sinks, resources and measures; part types, schedules and lines each have their own, and attributes and variables share one.
- **Signals** (`signals:` on sources, servers and sinks) are each awaited by at least one queue's `hold: { signal }`, and every such hold names a signal some object sends. A hold has `signal` (with optional `releases`: a whole number ≥ 1, or `all`), `until`, or `match` (other queues, with optional `by`: an attribute), one of them. A queue listed in a `match` has no `hold` of its own, and is in one match at most.
- **Connections** (conveyors, queues, transports) go from a source or server to a server or sink. An object with several outgoing connections has an `output` rule; a server with several incoming ones has an `input` rule. Rules name existing connections.
- **Every part can reach a sink**, and every server can be reached from a source.
- **Part types fit:** every part type that can reach a server has a process time and a route; an assembly's kit and the types that reach it match.
- **Carried resources** (`takes`) are given back (`gives_back`) on every way to a sink.
- **Measures name what they can measure:** `from` isn't a sink, `level` lists only servers and connections, and `when` is a condition that draws nothing.
- **Values are in range:** probabilities add up to 1, percentages are between 0 and 100, times aren't negative.
- **Periods of the day** (`arrivals_per_hour`, a `capacity` by time of day) are written `"HH:MM-HH:MM"`, don't overlap, and have at least one value above zero; a capacity's values are whole numbers. A batch server's or a paced line station's capacity is a number.
- **Plain numbers worked out from variables** (`capacity: "lanes * 2"`; [where](definitions/variables.md#numbers-that-follow-a-variable)) read only variables no `sets` changes, draw nothing, and are whole where a whole number goes.
- **Named distributions** are time distributions; a field that names one must name a distribution the model defines. A distribution written out always has parentheses or a number, so a name can't be mistaken for one.
- **Failures** counting parts (`counts: parts`) are only on servers, and their `uptime` is a [count](#counts). Vehicles' failures count `busy_time` or `clock_time`.
- **Vehicles:** `carries` is a whole number ≥ 1 and `max_wait` a time of zero or more; `schedule` names a schedule.
- **Preemption** (`preempts: true` on a queue, with optional `on_preempt: resume | restart`): the queue's `order` ranks parts (by an attribute or by type), it has no `patience`, and it feeds a server that takes one part at a time per slot (not a batch, a kit or a paced line's station).
- **Units that walk** (`walks` on a resource: `speed`, `home`, optional `distance` and `distances`): `home` is a server; every pair of servers that need it, and its home, has a distance (under `distances`, either way, or `distance`), none negative; parts don't carry (`takes`) a resource that walks.
- **Tables:** a table's name isn't an attribute's or a variable's; its file has a header and at least one row, `key` is one of its columns, and keys don't repeat. `rows` replace the file's values or add whole rows, and need no `key` without a file. Columns' units are times. By an attribute, keys are numbers. A formula's `table.column` names a table and a column, and a table by part type used in a formula has a row for every part type. A `process_time` written `table.column` reads a time column of a table by part type.
- **Measures recording a formula** (`record`) have `at`, an object parts leave or a sink, and the formula draws nothing.
- **Energy** (`energy` on servers and vehicles: `working`, `idle`, `failed`, `off`): each a power of zero or more, a plain number in kW or a string with `kW` or `W`.
- **Costs** (`cost` on sources, servers, queues, vehicles and resources) are numbers of zero or more, and only the rates that kind of object takes.

The loader reports every problem it finds, not only the first, each with its line.

## A layout file

| Key | Required | Contents |
|---|---|---|
| `format` | yes | `simulancer-layout/1` |
| `model` | no | the model file it draws, for people |
| `units` | no | a length unit for every position; `m` if left out |
| `objects` | no | source, server or sink → `{ position, model }`: `[x, y, z]`, and what it's drawn as |
| `conveyors` | no | conveyor → `{ path }`: two or more `[x, y, z]` |
| `connections` | no | conveyor, queue or transport → `{ model, via }`: what it's drawn as, and where a transport's road bends |
| `vehicles`, `entities` | no | fleet or part type → `{ model }` |
| `resources` | no | resource → `{ position, model }`: where its idle units wait |
| `floor` | no | `{ model }` |
| `background` | no | a floor plan: `{ image, position, width, opacity }` |

## Measure names

`expect`, `observed`, a project's `results` and every result file name a result by its object and its measure, as text. These are all the measures. In a name, `<type>` is a part type, `<resource>` a resource and `<server>` a server. When each one is reported, and what it means, is on its object's page.

| `object_type` | `measure` |
|---|---|
| `source` | `blocked`, `held back`, `lost`, `orders placed`, `on order`, `cost` |
| `server` | `idle`, `busy`, `blocked`, `off shift`, `overtime per week`, `waiting for resources`, `waiting only for <resource>`, `waiting for several at once`, `changeover`, `changeovers`, `failed`, `failures`, `mean stop`, `scrapped`, `preempted`, `mean power (kW)`, `cost` |
| `resource` | `busy`, `walking`, `meters walked`, `off shift`, `hours on duty`, `overtime per week`, `cost` |
| `queue` | `mean parts`, `max parts`, `waiting time`, `waiting time (90th percentile)`, `longest wait`, `within target wait`, `waiting time of <type>`, `within target wait of <type>`, `gave up of <type>`, `full`, `wait after preemption`, `gave up`, `empty`, `throughput`, `cost` |
| `conveyor` | `mean parts`, `max parts`, `full`, `throughput`, `cost` |
| `transport` | `mean parts`, `waiting for pickup`, `waiting for pickup (90th percentile)`, `longest wait for pickup`, `picked up within target wait`, `throughput` |
| `vehicles` | `busy`, `empty travel`, `trips`, `parts per trip`, `failed`, `failures`, `off shift`, `mean power (kW)`, `cost` |
| `line` | `stopped`, `stops`, `moves`, `stops caused by <server>` |
| `sink` | `throughput`, `units throughput`, `time in system`, `throughput of <type>`, `time in system of <type>`, `value-added time`, `other processing time`, `travel time`, `waiting time`, `value-added share`, `value-added cost`, `other processing cost`, `travel cost`, `waiting cost` |
| `measure` | `time`, `throughput`, `mean parts`, `mean`, `minimum`, `maximum` |
| `variable` | `mean`, `maximum` |
| `energy` | `cost` (its object is `energy`) |
| `model` | `total cost`, `cost per part`, `cost per unit`, `cost not on parts`, `mean power (kW)`, `energy per part (kWh)`, `energy per unit (kWh)` (its object is `model`) |

The `unit` of a measure in the files is one of `s`, `fraction` (0 to 1), `parts`, `count` (a plain number), `parts/h`, `parts/day`, `parts/week`, `parts/working h`, `cost`, `cost/h`, `cost/day`, `cost/week` and `cost/working h`.

## Semantics

How objects behave (when a server takes a part, how a conveyor accumulates, how a failure clock runs, how a shift ends) is described on each object's page and, rule by rule, at the top of `crates/engine/src/sim.rs`. Costs aren't simulated: they're worked out from each replication's results, as [Costs](models.md#costs) says. Two rules any implementation must follow to give the same numbers:

- **Time is integer microseconds**, and events at the same time run in the order they were scheduled.
- **Random streams are named:** each object draws from a stream derived from the seed, the replication number and the object's name, using SimuLancer's generator and sampling methods (`crates/engine/src/rng.rs`). Results are only identical with the same streams.
