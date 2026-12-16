# Data and assumptions

**Every number here is illustrative.** They're in the range of a small soft-drink line, chosen so the line behaves like one, but they weren't measured at any real plant. A study would replace them with the line's own records: rated speeds from the machine makers, stops and repair times from the line's downtime log, changeover times from the shift reports.

## The production plan

The plan lives in `data/`, one file for each way of planning the week, as a project's plan would come from the planning system:

| File | Rounds of the three flavors | Lots a week | Lemon lot | Orange lot | Cola lot |
|---|---|---|---|---|---|
| `data/plan-daily.csv` | one a day | 18 | 3,240 cases (54 pallets) | 3,240 | 6,480 (108 pallets) |
| `data/plan-twice-weekly.csv` (the model's) | two a week, Monday and Thursday | 6 | 9,720 (162 pallets) | 9,720 | 19,440 (324 pallets) |
| `data/plan-weekly.csv` | one a week | 3 | 19,440 (324 pallets) | 19,440 | 38,880 (648 pallets) |

All three ask for the same week: 77,760 cases (1,296 pallets), half of it cola. Each file has one row per lot, with its planned start in hours from Monday 00:00 under its flavor's column:

```text
lemon,orange,cola
0,,
,16.7,
,,33.23
72,,
,88.7,
,,105.23
```

- **The start times** were worked out at the filler's rated 600 cases an hour plus its changeover times, with no failures: lemon runs 16.2 h, a 30 min rinse, orange 16.2 h, a 20 min rinse, then cola. A real planner would allow for stops; this plan doesn't, so the line always has its next lot waiting (see [How it's modeled](how-its-modeled.md#the-production-plan)).
- **The lot sizes** are in the model (each source's `group`), not in the file: a source releases the same number of cases each time. The *Production plan* decision changes the file and the three lot sizes together.
- **The files are read once** per run and copied into it, so a run's results can always be traced to the plan it used.

## Machines

| Machine | Time a case | Failures (time between, by working time; repair) | Changeover |
|---|---|---|---|
| depalletizer | 4.2 s | jam: exponential(2 h); exponential(8 min) | none |
| rinser | 5 s | jam: exponential(40 min); exponential(3 min) | none |
| filler | 6 s | valve: exponential(2 h); exponential(5 min). Cleaning in place: every 48 h; 2 h | 20 to 60 min, by flavor pair |
| capper | 5.5 s | jam: exponential(30 min); exponential(2 min) | 10 min |
| labeler | 5.2 s | glue: exponential(45 min); exponential(4 min). Reel: every 2,500 cases; uniform(2 min, 4 min) | 15 min |
| packer | 4.8 s | jam: exponential(1 h); exponential(6 min). Film: every 1,000 cases; uniform(3 min, 5 min) | 5 min |
| palletizer | 4 min a pallet of 60 | jam: exponential(3 h); exponential(10 min) | none |

The filler's changeovers, from the last flavor to the next:

| From \ to | lemon | orange | cola |
|---|---|---|---|
| lemon | | 30 min | 20 min |
| orange | 30 min | | 20 min |
| cola | 60 min | 60 min | |

- **Exponential times between stops** suit jams and faults: they're as likely in any minute. Exponential repairs have many short stops and a few long ones, which is what downtime logs usually show. With real records, fit them instead: every time on the Modeling page has **Fit from data…**.
- **Fixed counts** for reels and rolls: a reel lasts the same number of labels every time.
- **Process times are fixed.** A machine's speed is set on the machine; the variation comes from its stops.

## Conveyors and the forklift

| | Length | Room | |
|---|---|---|---|
| depalletizer to rinser | 20 m | 40 cases | at 0.5 m/s, one case every 0.5 m |
| rinser to filler | 15 m | 30 | |
| filler to capper | 3 m | 6 | |
| capper to labeler | 15 m | 30 | |
| labeler to packer | 20 m | 40 | |
| packer to palletizer | 15 m | 37 | one case every 0.4 m |

- **A case's worth of bottles every 0.5 m** stands for the bottles on the accumulation tables and conveyors between two machines. A real line's buffers are counted in bottles or minutes; in cases, divide the bottles by 12.
- **One forklift**, 2 m/s, 150 m to the warehouse, 0.5 s to load each case and 0.5 s to unload it (30 s a pallet each way), 60 cases a trip. It works the same schedule as the line.

## Energy and costs

| | Working | Idle or blocked | Down | Cost an hour on shift |
|---|---|---|---|---|
| depalletizer | 5 kW | 1 kW | 1 kW | 20 |
| rinser | 8 | 3 | 3 | 15 |
| filler | 25 | 10 | 6 | 60 |
| capper | 5 | 1.5 | 1.5 | 15 |
| labeler | 6 | 2 | 2 | 25 |
| packer | 55 | 35 | 35 | 30 |
| palletizer | 12 | 3 | 3 | 20 |
| forklift | 6 | 0.3 | | 35 |

- **A kWh costs 0.15.** Costs are in one unnamed currency throughout.
- **The packer's shrink tunnel stays hot** when the packer waits, so it draws 35 kW idle: it's the biggest user of energy on the line.
- **The hourly rates** are each machine's share of the crew, maintenance and depreciation, paid whether it's working or not, and nothing on Sunday.
- **The faster filler** (a decision) costs 80 an hour instead of 60, for the upgrade paid off over its life, and draws 30 kW working.
- **Not in the costs:** the materials (bottles, syrup, caps, labels, film), which cost the same per case whatever the decisions, and the warehouse.

## For the trade-offs

Two more illustrative numbers, used on [Results and how to read them](results.md#what-pays-more) to weigh the decisions. They're not in the model, so they can't change a run:

- **What a case earns:** 1.00 over its materials, if it sells.
- **Holding stock:** 0.05 a case a week, for warehouse space and the money tied up.
- **Longer conveyors:** 2,000 a metre, installed.

The stock each plan holds is worked out, not simulated: with sales spread evenly over the week, a lot of *n* cases is in the warehouse for *n* ÷ 2 cases on average until the next lot of that flavor arrives. Adding the three flavors:

| Plan | Average stock | Holding it, a week |
|---|---|---|
| Every day | 6,480 cases (108 pallets) | 324 |
| Twice a week | 19,440 cases (324 pallets) | 972 |
| Once a week | 38,880 cases (648 pallets) | 1,944 |
