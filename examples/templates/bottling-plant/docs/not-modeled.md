# Not modeled

What the model leaves out, and which way each would move the answers on [Results and how to read them](results.md).

## The line

- **Bottles one by one.** A part is a case of 12 bottles (see [How it's modeled](how-its-modeled.md#what-flows-a-case)). Fine for rates, stops and buffers. Not for what happens to single bottles: a filling valve's rejects, a fallen bottle, a label put on crooked.
- **Rejects and scrap.** Every case that starts reaches the warehouse. A real line rejects a share of bottles at the fill-level checker and the labeler; that output is lost after the filler has spent time on it, which makes the filler's time more valuable still.
- **Speeds that change.** Real machines slow down when their conveyor ahead fills, and speed up to empty it, instead of stopping and starting. Fixed speeds make blocking a little worse than on a line with speed control.
- **Mass accumulation tables.** The conveyors hold a case every 0.5 m in a single lane. Wide tables that hold many bottles in a small space are drawn as longer conveyors.
- **The blow molder.** Many plants blow their own bottles just before the filler. Here the empty bottles come on pallets, always available.
- **Operators.** No crew is modeled: every stop is repaired at once by someone who's there. With fewer people than machines, two stops at once would wait for each other.

## The plan and the warehouse

- **Demand and stock.** The plan is a fixed list of lots, and the warehouse is a sink: nothing is shipped. The stock each plan holds is worked out by hand on [Data and assumptions](data-and-assumptions.md#for-the-trade-offs), assuming sales spread evenly through the week.
- **A plan that adapts.** The line never catches up with this plan, and nothing changes the plan in response. A planner would cut the last lot or move it to next week; here it's simply unfinished when the week ends.
- **Partial pallets.** Lots are whole numbers of pallets and nothing is rejected, so every pallet holds one flavor. A lot that isn't a multiple of 60 would put two flavors on one pallet, since the palletizer only finishes a pallet when it has 60 cases.
- **Sunday.** The weekly full clean and maintenance happen while the line is off shift; their length isn't simulated, and every week starts clean and empty on Monday.
- **The changeover crew.** Each machine changes over on its own, when the new flavor reaches it. A real crew often changes several machines at once while the line runs out.

## Costs and energy

- **Materials and the warehouse** aren't in the costs (see [Data and assumptions](data-and-assumptions.md#energy-and-costs)).
- **What a longer conveyor costs to buy** isn't in the model: conveyors take no cost rates in SimuLancer's format. It's on the trade-offs on [Results](results.md#what-pays-more), from an illustrative price per metre.
- **Standby.** Machines draw their idle power whenever they wait. Switching the shrink tunnel down during a long stop would save energy that the model counts as spent.

## In SimuLancer's format

Two things this plant needed that the format doesn't have yet, each modeled the closest honest way:

- **A V-graph for a line with several sources.** The report draws the V-graph only for a serial line with one source and one sink. Here each flavor needs its own source so the plan can set their order, so the V-graph is worked out on [How it's modeled](how-its-modeled.md#the-v-graph) from the same formulas.
- **One source following a sequence of part types.** A source creates one type, or a random mix. A plan that says "lemon, then orange, then cola" needs one source per flavor, each reading its own column of the plan, and an input rule that takes the oldest lot first.
