# How it's modeled

The model follows a week of production, from Monday 00:00 on a clean, empty line to Sunday 24:00. Each replication is one such week, with its own failures and repair times; the plan is the same in all of them.

## What flows: a case

**One part is one case: 12 bottles that go down the line together.** A real filler handles bottles one by one, at thousands an hour. Simulating each of the 790,000 bottles a week would take ten times longer and change nothing the decisions depend on, since every machine here works at a steady rate. So each machine's time is the time it takes for 12 bottles: the filler fills 7,200 bottles an hour, so it takes 6 s a case. Results per case convert to bottles by dividing by 12, and to pallets by multiplying by 60.

The part types are the three flavors, [lemon, orange and cola](model:entities.cola). A case is tagged with its flavor from the start, even as empty bottles: they're the bottles the plan has set aside for that flavor.

## The production plan

Each flavor has a source that releases its lots at the times the plan gives: [plan_lemon](model:sources.plan_lemon), [plan_orange](model:sources.plan_orange) and [plan_cola](model:sources.plan_cola). They read the start times from a file in `data/` (see [Data and assumptions](data-and-assumptions.md#the-production-plan)), and each lot is a group of cases, a whole number of pallets:

```yaml
plan_cola:
  creates: cola
  arrival_times: { file: data/plan-twice-weekly.csv, column: cola, unit: h }
  group: 19440                   # 324 pallets
  sets: { released: "now" }
```

- **Each case remembers when its lot was released** (the attribute `released`).
- **The depalletizer takes the oldest lot first:** its input rule is `{ rule: lowest, by: released }`, so the line works through the lots in the plan's order, whichever flavor is waiting. A lot doesn't start until the one before it has all gone in.
- **A lot that can't start yet waits at its source.** The three queues in front of the depalletizer, [q_lemon](model:queues.q_lemon), [q_orange](model:queues.q_orange) and [q_cola](model:queues.q_cola), hold one case each: they're where the next case steps up, not a store. (Holding whole lots in them works too, but makes the run about 20 times slower.)
- **The plan asks for more than the line makes.** It was worked out at the filler's rated speed, with no failures, so the line falls behind it during the week and never waits for a lot. That's deliberate: the line always has work, so the week's output measures what the line can do. The cases the plan asked for but the line didn't make are the week's shortfall.

The order within the plan is **light to dark**: lemon, then orange, then cola. Each change then needs only a short rinse, and the one long clean, from cola back to lemon, happens once per round.

## The machines

Seven [servers](model:servers.depalletizer) in a row, each working on one case at a time, all on the schedule [production](model:schedules.production) (Monday to Saturday, 24 hours):

| Machine | Time a case | Cases an hour | Stops |
|---|---|---|---|
| [depalletizer](model:servers.depalletizer) | 4.2 s | 857 | jams |
| [rinser](model:servers.rinser) | 5 s | 720 | jams |
| [filler](model:servers.filler) | 6 s | 600 | valve faults; cleaning in place |
| [capper](model:servers.capper) | 5.5 s | 655 | jams |
| [labeler](model:servers.labeler) | 5.2 s | 692 | glue faults; label reel changes |
| [packer](model:servers.packer) | 4.8 s | 750 | jams; film roll changes |
| [palletizer](model:servers.palletizer) | 4 min a pallet of 60 | 900 | jams |

Off shift (Sunday), a machine stops as if it had failed: a case in it waits for Monday, and its failure clocks pause.

### Changeovers

A machine starting a case of another flavor than its last changes over first. The time is part of the machine's *busy* time, and is reported on its own as *changeover*.

- **The filler** rinses its product side. Going lighter takes longer, since a dark flavor leaves more behind: lemon to orange 30 min, orange to cola 20 min, cola back to lemon 60 min. Each pair has its own time (`lemon->orange: "30 min"`).
- **The capper** (cap color, 10 min), **labeler** (labels, 15 min) and **packer** (printed film, 5 min) take the same time whatever the change.
- Each machine changes over when the first case of the new lot reaches it, one after another down the line. The conveyors between them absorb the downstream changeovers, as they absorb a jam.

### Cleaning in place and failures

Each stop is a failure with a time (or a count) between stops and a time to repair. All of them pause the machine; the case in it resumes afterwards.

- **By time:** jams, glue and valve faults happen after a random time of working (`exponential`), so a machine that runs more stops more. Repairs are random too.
- **By count:** the labeler changes its label reel every 2,500 cases (30,000 labels) and the packer its film roll every 1,000 cases (`counts: parts`). Unlike a time, these follow the speed: a faster labeler would change reels more often per hour.
- **Cleaning in place:** the filler stops for a full clean every 48 hours of filling, for 2 hours (`uptime: "48 h"`, a fixed time). That's on top of the rinse at each flavor change and the weekly clean on Sunday.

The filler's *failed* share counts both its faults and its cleaning.

### The palletizer and the forklift

The [palletizer](model:servers.palletizer) is a **batch** server: it collects 60 cases, then builds and wraps the pallet in 4 minutes, and collects the next pallet's cases meanwhile. The lots are whole numbers of pallets, so a pallet never mixes flavors.

A finished pallet's cases wait on [to_warehouse](model:transports.to_warehouse), a transport carried by the [forklifts](model:vehicles.forklifts): one forklift that takes 60 cases a trip (`carries: 60`), loads and unloads them in 30 s each way, and drives 150 m to the warehouse at 2 m/s. Two pallets at most can wait for it; a third would block the palletizer.

## Buffers

The machines are linked by accumulating conveyors, one case every 0.5 m (0.4 m after the packer, where the cases are wrapped). A conveyor's room is its length ÷ spacing: the 15 m conveyor after the capper holds 30 cases. A machine whose conveyor ahead is full is *blocked*; one whose conveyor behind is empty is *starved* (*idle* in the results).

The filler and capper are close together, as they usually are, with 3 m (6 cases) between them. That turns out to matter: see [Results](results.md#each-machines-week).

## The V-graph

The line's rates, from the model's numbers (rate after failures = cases an hour × availability; availability = 1 / (1 + Σ mean repair ÷ mean time between stops)):

| Machine | Cases an hour | Availability | After failures | Mean stop | Running between stops |
|---|---|---|---|---|---|
| depalletizer | 857 | 93.8% | 804 | 8 min | 2 h |
| rinser | 720 | 93.0% | 670 | 3 min | 40 min |
| **filler** | 600 | 92.3% | **554** | 9.6 min | 1.9 h |
| capper | 655 | 93.8% | 614 | 2 min | 30 min |
| labeler | 692 | 90.7% | 628 | 3.8 min | 37 min |
| packer | 750 | 87.0% | 652 | 5.1 min | 34 min |
| palletizer | 900 | 94.7% | 853 | 10 min | 3 h |

```
cases an hour, after failures (each █ is 25)
depalletizer ████████████████████████████████ 804
rinser       ███████████████████████████ 670
filler       ██████████████████████ 554   <- the tip of the V
capper       █████████████████████████ 614
labeler      █████████████████████████ 628
packer       ██████████████████████████ 652
palletizer   ██████████████████████████████████ 853
```

The filler is the tip: every machine around it is faster once their stops are counted. Each conveyor has to absorb the stops of the machine on the far side from the filler, in cases of the filler's output (mean stop × 554 an hour):

| Conveyor | Holds | Absorbs stops of | An average stop takes | Covered? |
|---|---|---|---|---|
| [c_dep](model:conveyors.c_dep) | 40 | depalletizer (upstream) | 74 | no |
| [c_rin](model:conveyors.c_rin) | 30 | rinser (upstream) | 28 | yes |
| [c_fill](model:conveyors.c_fill) | 6 | capper (downstream) | 18 | no |
| [c_cap](model:conveyors.c_cap) | 30 | labeler | 35 | no |
| [c_lab](model:conveyors.c_lab) | 40 | packer | 48 | no |
| [c_pack](model:conveyors.c_pack) | 37 | palletizer | 92 | no |

Every machine makes its stops up in time (it's fast enough to empty or refill its conveyor before its next stop), so the gaps are in size, not speed. The two upstream conveyors work together: c_dep and c_rin hold 70 cases between them, about the depalletizer's average stop.

**Why the V-graph is in this page, not the report:** SimuLancer's report draws the V-graph for serial lines with one source. This plant has one source per flavor, so the plan can set the order of the flavors, and the report leaves the V-graph out. The numbers above come from the same formulas, worked out from a copy of the model with one source (see [Methods: the V-graph](https://simulancer.github.io/simulancer/methods/v-graph/)). Changeovers aren't in these rates: they're what the simulation adds.

## Energy and costs

Every machine has a power draw in each state (working, idle, failed; off on Sunday draws nothing), and the model has a price per kWh, so the run reports each machine's mean power, the energy per case and the energy's cost. Machines and the forklift have a cost per hour on shift, for the crew, maintenance and depreciation. Costs are worked out from each replication's results and never change what happens. The numbers are on [Data and assumptions](data-and-assumptions.md#energy-and-costs).
