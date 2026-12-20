# Bike assembly

Two ideas in one small line. **Kits:** a bike needs a frame and two wheels, and the assembly can't start until all three are there. **Batches:** the oven cures eight bikes at a time, so a bike that comes out of assembly waits for seven others before it goes in.

```
frames ──frames_in───┐
                     ├──> assembly ──oven_line──> oven ──shipped──> shipping
wheels ──wheel_rack──┘    (a kit:                (8 bikes
                          1 frame + 2 wheels)     at a time)

oven_timer ──ticks──> timer_done     (only used when the oven runs on a timetable)
```

A frame arrives about every 4 minutes and a wheel about every 1.6 minutes, at random. Two stations assemble a bike in about 5 minutes. The oven waits for a full batch of 8 and cures it for 20 minutes, whatever the batch size. A bike's lead time runs from its frame's arrival until it leaves the oven: 42.7 minutes, and 34 of them are spent at the oven, 14 of those waiting for the batch to fill.

## The pages

- [The concept](docs/the-concept.md): why a kit waits for its scarcest part, why a batch adds waiting, and the batch size that balances waiting against the oven's capacity.
- [In SimuLancer](docs/in-simulancer.md): how the model says it: an assembly server, a batch server, the wheel rack, and the oven timer.
- [Experiments](docs/experiments.md): batch size, oven cycle and the timetable, with numbers from this template's runs.
- [Where it shows up](docs/where-it-shows-up.md): kits and batches outside a bike plant.

## What to try first

On the Simulation page:

The first decision, *Oven loads, and how long the oven waits for them*, has the batch sizes and the timetables; the others are the oven's cycle and the wheel rack.

1. **Make the batch smaller.** At 6, bikes wait less to fill the oven, but the oven is busy 83% of the time instead of 62%. At 5, it can barely keep up and the lead time goes from 43 to about 170 minutes. At 4, it can't: 12 bikes an hour leave for 15 that come in.
2. **Make the batch bigger.** At 12 or 16, the oven has room to spare and the lead time grows by about 4 minutes for every 2 bikes added to the batch.
3. **Make the cycle longer** (30 minutes) and try the batch sizes again: the best batch moves up, from 7 to about 10.
4. **Put the oven on a timetable:** it starts every 30 or 60 minutes with whatever is waiting. Compare the lead times with the full-batch rule.
5. **Shrink the wheel rack** to 4: frames wait for wheels more often, and the oven doesn't notice.

## What's left out on purpose

No shifts, no operators, no failures, no travel between the stations. Each would add waiting of its own and blur the two waits this template is about. The template's earlier version had two shifts, fitters and curing carts; the guides [Shared operators and tools](https://simulancer.github.io/simulancer/docs/guides/shared-resources/) and [Shifts and working hours](https://simulancer.github.io/simulancer/docs/guides/shifts/) cover those.

All times and rates are illustrative.
