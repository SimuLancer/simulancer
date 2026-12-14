# Results and how to read them

All numbers on this page come from the template's runs: 12 replications of one production week, ± the half-width of the 95% confidence interval. Differences between decisions come from `simulancer compare`, which runs both on the same random numbers, so their intervals are much narrower than the results' own.

## The week's output

**65,775 cases a week (± 568):** 789,300 bottles, or 1,096 pallets. The plan asked for 77,760, so the line ends the week about 12,000 cases short, all of them cola, the last flavor of the second round. Lemon and orange are made in full (19,440 each); cola gets 26,895 of its 38,880.

- **Throughput** is per week (`throughput_per: week`), and the week includes Sunday off.
- **Time in system** (23 h on average) isn't a useful result here: it counts from the moment a lot is released, so it's mostly the wait for the lot ahead to finish. It says how far behind the plan the line runs, not how long a case takes to go down the line (under 10 minutes when nothing stops).

## Each machine's week

Shares of the 144 working hours, the OEE-style breakdown (*running* is *busy* minus *changeover*; *starved* is *idle*):

| Machine | Running | Changeover | Down | Blocked | Starved |
|---|---|---|---|---|---|
| depalletizer | 53.4% | | 4.0% | 42.6% | 0.0% |
| rinser | 63.6% | | 5.0% | 28.9% | 2.6% |
| **filler** | **76.2%** | **1.9%** | **5.5%** | **12.2%** | **4.1%** |
| capper | 69.9% | 0.6% | 4.6% | 8.8% | 16.1% |
| labeler | 66.1% | 0.9% | 7.0% | 6.0% | 20.1% |
| packer | 61.0% | 0.3% | 9.3% | 1.8% | 27.6% |
| palletizer | 50.8% | | 2.8% | 0.0% | 46.5% |

How to read it:

- **The filler is the bottleneck by the run too:** it's working or down for more of its time than any other machine. Every machine before it is blocked a lot (the depalletizer 43%), and every machine after it is starved a lot: they wait for the filler.
- **What the filler loses is the line's loss.** Its 12.2% blocked is 17.6 hours a week of filling, 10,500 cases at its rate. Its 4.1% starved is the depalletizer's long jams emptying both conveyors in front of it.
- **Blocked means a stop downstream.** The capper jams every 30 minutes for 2 minutes on average; with 6 cases between them, the filler fills that conveyor in 36 s and stops. The V-graph on [How it's modeled](how-its-modeled.md#the-v-graph) says the same: the conveyor needs 18 cases to cover an average capper stop.
- **Down** is the filler's valve faults (about 53 a week) and two cleanings in place, 4 hours.
- **Changeover** is small with this plan: 5 changes at the filler, 2.7 hours, 1.9%.

The forklift is busy 44% of its working time (16% of the time driving back empty), and a pallet waits 90 s for it on average: one forklift is enough.

## What pays more

Each decision against the model as it is, in cases a week and cost per case:

| Decision | Cases a week | Difference | Cost per case |
|---|---|---|---|
| As it is | 65,775 | | 0.514 |
| Filler to capper 10 m (20 cases) | 67,025 | +1,250 ± 134 | 0.504 |
| Filler to capper 20 m (40 cases) | 68,110 | +2,335 ± 186 | 0.496 |
| Accumulation after the capper doubled | 68,285 | +2,510 ± 204 | 0.495 |
| Both: 20 m and doubled | 70,280 | +4,505 ± 199 | 0.482 |
| Faster filler | 68,805 | +3,030 ± 213 | 0.534 |
| Faster filler, 20 m and doubled | 73,210 | +7,435 ± 216 | 0.503 |

- **Longer conveyors pay.** Both changes together add 4,505 cases a week and cost almost nothing to run (61 a week, the machines' power while they work more). At the illustrative prices on [Data and assumptions](data-and-assumptions.md#for-the-trade-offs), 67 m more conveyor costs 134,000 once, and 4,505 cases earn about 4,500 a week: it pays back in about 30 weeks.
- **The faster filler alone doesn't.** It adds 3,030 cases for 2,975 a week more in costs: each extra case costs about as much as it earns, and the cost per case goes up from 0.514 to 0.534. Its filling rate rises 11%, but the line's output only 4.6%: the faster filler is blocked 16.1% of its time instead of 12.2%. After failures it fills 615 cases an hour, and the capper manages 614: the tip of the V moves to the capper, and the 6-case conveyor between them now stops both.
- **Together they're nearly additive:** 7,435 against 3,030 + 4,505. The faster filler needs the conveyors; the conveyors don't need the faster filler.

This is the V-graph's lesson: a buffer that doesn't cover the stops next to the bottleneck wastes the bottleneck's time, and speeding the bottleneck up only moves the tip of the V unless the machines around it are faster still.

## The production plan

| Plan | Changeovers at the filler | Filler changing over | Cases a week | Difference | Cost per case |
|---|---|---|---|---|---|
| Every day | 14 | 5.7% | 61,070 | −4,705 ± 226 | 0.552 |
| Twice a week | 5 | 1.9% | 65,775 | | 0.514 |
| Once a week | 2 | 0.6% | 67,270 | +1,495 ± 128 | 0.502 |

- **The daily plan has 14 changeovers, not 17:** the line falls so far behind that the last four lots of the week don't start.
- **Each changeover costs more than its rinse.** The daily plan's filler spends 5.7% of its time changing over, but the line loses 7.2% of its output: during each change the capper, labeler and packer change over too, one after another, and the conveyors between them fill up and block the filler.
- **Against the stock:** once a week instead of twice makes 1,495 cases more, worth about 1,500 a week, and holds 19,440 more cases in the warehouse, about 970 a week to hold (illustrative numbers). Every day instead of twice holds 650 a week less stock but makes 4,705 fewer cases. With these numbers, longer lots win as long as the extra cases sell; with lower margins, a dearer warehouse or a shelf life to respect, the answer can turn.

## Energy per bottle and cost per pallet

- **0.213 kWh a case** (± 0.001), **18 Wh a bottle**, 12.8 kWh a pallet. The line draws 83 kW on average over the week.
- **The packer uses half of it** (40.5 kW on average), mostly its shrink tunnel kept hot while it waits. The filler is next, 18.4 kW. Energy costs 2,097 a week, 6% of the total.
- **0.514 a case** (± 0.004), **30.8 a pallet**, out of 33,777 a week. The costs per hour don't depend on how much the line makes, so anything that makes more cases makes each one cheaper, and energy per case falls the same way: idle machines still draw power.

The model reports these per case (the part); per bottle is ÷ 12 and per pallet × 60.
