# In SimuLancer

The model has two kinds of resource: [the operator](model:resources.operator), a person shared by four servers, and the two machines ([machine A](model:resources.machine_a), [machine B](model:resources.machine_b)), each held by one part from loading to unloading. This page goes through each property. The [concept](the-concept.md) explains why they matter.

## A machine in three steps

A machine is three servers in a row, joined by queues:

- **[load_a](model:servers.load_a)** takes 40 to 80 s (`triangular(40 s, 50 s, 80 s)`) and `needs: { operator: 1 }`: it starts a part only when an operator is free, and gives the operator back as soon as the part is loaded.
- **[run_a](model:servers.run_a)** takes 2 to 5 minutes (`uniform(2 min, 5 min)`) and needs nobody: the machine runs unattended.
- **[unload_a](model:servers.unload_a)** takes 30 to 60 s and needs the operator again.

Three servers in a row alone would let the operator load the next part while the machine is still running the last one. A real machine holds one part at a time, from the moment it's loaded until it's unloaded. So the machine is a resource with `capacity: 1`, and the part carries it across the three steps:

- `takes: { machine_a: 1 }` on `load_a`: the part takes the machine as loading starts, and keeps it.
- `gives_back: [machine_a]` on `unload_a`: it gives the machine back when unloading ends.

`load_a` starts only when it can have the operator and the machine at once. So a part waits in `load_a` while the machine is busy with the part before it: `load_a` shows *waiting for resources* most of the time (84%). It splits that by resource: *waiting only for machine_a* (31%, the machine still busy and the operator free), *waiting for several at once* (51%, the machine busy and the operator away too) and *waiting only for operator* (under 2%, the machine empty and the operator busy at the other one or on a break), which is the interference at loading. Read `unload_a`'s too: a part is there only when the machine has finished, so its *waiting for resources* is the share of the time the machine stood finished, waiting for the operator. That's the machine interference, on the Simulation page as *Machine A done and waiting to be unloaded*.

The machine's own *busy* (machine_a's) is the share of the time it held a part, about 99%: the rest is the machine empty, waiting for the operator to load it.

## The operator

```yaml
resources:
  operator:
    capacity: 1
    schedule: operator_shifts
    walks:
      speed: "1.2 m/s"
      home: load_a
      distances:
        load_a: { unload_a: "4 m", load_b: "10 m", unload_b: "10.8 m" }
        unload_a: { load_b: "10.8 m", unload_b: "10 m" }
        load_b: { unload_b: "4 m" }
```

- **`capacity`:** how many operators there are. The [Operators](model:decisions.operators) decision changes it.
- **Who goes first:** when several servers wait for an operator, the one that has waited longest goes first. `load_a` has usually waited since the last unload began, so after unloading a machine the operator loads it again before going anywhere else, as a person would. An `order:` list on the resource would change that.
- **`walks`:** each operator is at a server, and walking to another takes time. They start at `home`, stay where they finished, and the nearest free one goes. The part waits in its server until the operator gets there, and that wait counts as the server's *waiting for resources*. Each pair of servers that needs the operator has a distance; the ones here are measured from the drawing (**Distances from the drawing** on the Modeling page measures them again). The [Distance between the machines](model:decisions.distance) decision swaps the whole table.
- **Results of walking:** the operator reports *walking*, the share of the shift spent walking (*busy* includes it), and *meters walked*: 49,400 m in the measured week, about 7 km a day, in the template's runs.

## Shifts and breaks

```yaml
schedules:
  operator_shifts:
    shifts: ["06:00-09:45", "10:15-14:00", "14:00-17:45", "18:15-22:00", "22:00-01:45", "02:15-06:00"]
```

Three 8-hour shifts a day, every day, with a 30-minute break in the middle of each: a schedule's shifts are the times the operator is on duty, so a break is a gap between two of them. Adjacent ones (`14:00`) join up. The [Breaks](model:decisions.breaks) decision gives other lists.

- **Off shift, a resource hands out no units.** An operator who is loading when the break starts finishes that part first; then nobody loads or unloads until the break ends.
- **The machines have no schedule:** a machine loaded before the break runs through it, finishes, and waits. That's why breaks cost less than their length.
- **The operator's results are over working time:** *busy* 66.9% is of the 22.5 hours a day on duty, not of the whole day. The machines' results are over the whole week.
- **Staggered breaks,** where one of two operators is always on duty, would need the operators' number by time of day (`capacity: { "06:00-09:45": 2, ... }`) instead of a schedule. The template keeps one schedule so that the number of operators and the breaks are two separate decisions.

## Stock and the rest

- **[stock_a](model:sources.stock_a)** creates a part every 4 minutes into a queue of 5. That's more than a machine can take (one part every 5 minutes or more), so the queue stays full and the source waits (`blocked` about 33% of the time): the machines never starve.
- **[done](model:sinks.done)** collects both machines' parts; *Parts made per hour* is its throughput. Time in system isn't shown: it's mostly the time parts sit in stock, which means nothing here.
- **The experiment:** 20 replications of a 7-day week after a 1-day warm-up. Parts per hour comes out at 20.13 ± 0.03, well inside the replications check (0.2% of the mean, against 5% wanted).

## Left out on purpose

- **Other work for the operator** (inspection, paperwork, setups), which would add to the time away from the machines.
- **Failures.** A machine that breaks down would also call the operator away; failures are a separate idea, with a concept template of their own.
- **Routes around obstacles.** Walking is in a straight line, at the distances given.
- **Different machines.** Both are the same, so the results of machine B are those of machine A, within the noise.

See [Experiments](experiments.md) for what each decision does.
