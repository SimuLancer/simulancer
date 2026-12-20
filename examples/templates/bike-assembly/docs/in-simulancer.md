# In SimuLancer

The model has five objects that matter (two sources, two servers, a sink), four queues between them, and a timer used only by one option. Everything about kits and batches is a property of the two servers.

## The kit: an assembly server

[The assembly](model:servers.assembly) is a server that `assembles` a kit and `makes` a new part type:

```yaml
assembly:
  capacity: 2                            # two stations: two kits at once
  assembles: { frame: 1, wheel: 2 }      # the kit
  makes: bike                            # what a complete kit becomes
  keeps_clock_of: frame                  # a bike is timed from its frame
  process_time: "triangular(4 min, 5 min, 7 min)"
  input: { rule: first_come }            # frames and wheels come in on two queues
```

- **Collecting:** each station collects one kit. It takes a waiting part only if its kit still needs that type, so a third wheel waits on the rack while a station has two. It collects even while the other station is working.
- **Starting:** the work starts when the kit is complete, and the frame and wheels become one bike. After that, only the bike exists: routing, results and the oven see bikes.
- **Whose clock:** a bike's time in system counts from one of its parts. By default that's the earliest to arrive, which here would often be a wheel that sat on the rack for a quarter of an hour. `keeps_clock_of: frame` times the bike from its frame, so the lead time is the frame's: from when the frame came in until the bike leaves the oven.
- **Two inputs:** the assembly has two queues coming in, so it needs an `input` rule; `first_come` takes parts in the order they arrived.

The frames come on [their own queue](model:queues.frames_in), with no limit. The wheels come on [the wheel rack](model:queues.wheel_rack), a queue with `capacity: 12`. When it's full, [the wheel supplier](model:sources.wheels) waits for room (a source's `when_blocked: wait`, the default), and its *blocked* result says how often: 20% of the time here. That's what keeps a faster supplier from piling up wheels; [The concept](the-concept.md) explains why the two streams need it.

## The batch: a batch server

[The oven](model:servers.oven) is a server with a `batch` size:

```yaml
oven:
  batch: 8                               # waits for 8 bikes, cures them together
  process_time: "20 min"                 # one time for the whole batch
```

- **Collecting:** the oven takes bikes in until it has 8. Then it cures them all at once, for one process time, whatever the batch size.
- **Leaving:** the bikes leave one by one when the cure ends, still as bikes. A batch isn't a new part: nothing is joined, so nothing needs splitting afterwards.
- **Capacity:** one batch at a time, by default. `capacity: 16` with `batch: 8` would be two ovens' worth, curing two batches at once.
- **A partial batch waits** until it's full. There's no time limit (see below).

**Where the waiting shows.** Bikes collected for a batch are inside the oven, not on [the line before it](model:queues.oven_line): that queue only holds bikes while a batch is curing and the oven can't take more. So the line's *waiting time* is close to zero with a batch of 8, and the wait to fill is hidden in the oven. The model measures it with a measure of its own, the time between two points:

```yaml
measures:
  at_the_oven: { from: oven_line, to: oven }   # finished assembly to out of the oven
```

*at_the_oven* is the time from when a bike leaves assembly until it leaves the oven: waiting in line, waiting for the batch to fill, and curing. Take away the cycle (20 minutes) and what's left is the waiting the batch causes.

**Busy, for a batch server,** is the share of the time a batch is curing. The oven's capacity per hour is the batch size times 60 over the cycle in minutes, and *busy* is the bikes per hour divided by it: 15 / 24 = 62% with batches of 8.

## Assembly, batch, split

Three server properties change how many parts go in and come out:

| Property | Parts in | Parts out | Example |
|---|---|---|---|
| `assembles` + `makes` | a kit of several types | one part of a new type | a frame and two wheels make a bike |
| `batch` | several of any type | the same parts, together | 8 bikes cured at once |
| `splits_into` | one | several of a new type | a pallet broken into cartons |

This template uses the first two. `splits_into` is the opposite of assembling: the warehouse template uses it to break pallets into cartons. A batch is neither: the parts go in and come out as themselves.

## The oven on a timetable

The decision [Oven loads, and how long the oven waits for them](model:decisions.oven_batch) offers batch sizes from 4 to 16, each waiting for a full batch (they only change `batch`), and two timetables: the oven starts every 30 or 60 minutes with whatever bikes are waiting. The timetables use three things the model already has:

- **[The oven timer](model:sources.oven_timer),** a source that makes a `tick` every 30 minutes. The ticks go straight to [their own sink](model:sinks.timer_done); they're not products. As written, the timer does nothing else, and it's there so the options can use it without adding objects the drawing doesn't have.
- **A hold on [the line before the oven](model:queues.oven_line):** `hold: { signal: oven_start, releases: 16 }` keeps the bikes until the timer sends `oven_start` (the option adds `signals: oven_start` to the timer), then lets up to 16 of them go.
- **A plain oven with 16 places:** the option removes `batch` and sets `capacity: 16`. The bikes let go at the same moment go in together, start together and, with one fixed cycle, finish together.

```yaml
# What "At most 30 min" changes:
servers.oven.batch: null
servers.oven.capacity: 16
queues.oven_line.hold: { signal: oven_start, releases: 16 }
sources.oven_timer.signals: oven_start
# "At most 60 min" also sets sources.oven_timer.interarrival: "60 min"
```

Why batch sizes and timetables are options of one decision: on the Simulation page, each thing in the model is changed by one decision only, so that two decisions never undo each other. A timetable has to remove the oven's `batch`, which is what a batch size sets, so both live in one list.

Three things to know when reading the timetables:

- **There's no batch size.** The oven takes everything waiting, up to 16: the largest batch the Simulation page offers, taken as the oven's room.
- **The cycle must fit in the interval.** The oven is empty at each start only because a cycle (at most 30 minutes on the Simulation page) ends before the next tick. With a longer cycle, bikes let go mid-cure would take free places in a running oven, which no real oven does. That's why the cycle stops at 30 minutes.
- **Busy means something else:** for a plain server with 16 places, *busy* is the share of the places in use, not the share of the time curing.

## What the format can't say

The usual rule in real ovens is a mix: wait for a full batch, but start anyway once the first bike has waited some time. SimuLancer can't model that yet:

- A batch server has no time limit: "a partial batch never leaves on a timer" ([Batches and assembly](https://simulancer.github.io/simulancer/docs/objects/batches/), *Notes and limits*).
- A held queue waits for a signal or for a condition on the model's variables, one or the other. A condition can't read the time, and a signal can't be sent "when 8 are waiting".

The timetable is the closest rule the format can say honestly: it caps the wait, but it doesn't start a full batch early. The difference matters when bikes come fast, and [Experiments](experiments.md) shows by how much here.

## The results on the Simulation page

| Result | Object and measure | What it tells |
|---|---|---|
| Bikes shipped per hour | [shipping](model:sinks.shipping), *throughput* | Whether the oven keeps up: 15 an hour when it does. |
| Lead time (frame in to bike out) | shipping, *time in system* | The whole wait, from the frame's arrival. |
| Time at the oven (waiting and curing) | *at_the_oven*, *time* | Waiting to fill, waiting in line and curing. |
| Frames waiting to be assembled | [frames_in](model:queues.frames_in), *waiting time* | The kit's side: a frame waits in its line until a station collecting a kit takes it. |
| Oven busy | oven, *busy* | How close the oven is to its limit. |
