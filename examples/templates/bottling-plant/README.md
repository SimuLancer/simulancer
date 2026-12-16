# Bottling plant

A soft-drink plant fills 500 ml bottles of three flavors, lemon, orange and cola, on one line of seven machines. The flavors run in lots, in the order a weekly production plan gives. The line runs six days a week, Monday to Saturday, around the clock; Sunday is for the weekly full clean and maintenance.

```
plan_lemon  ┐
plan_orange ┼─> depalletizer ─> rinser ─> filler ─> capper ─> labeler ─> packer ─> palletizer ═══> warehouse
plan_cola   ┘        20 m        15 m      3 m       15 m       20 m      15 m      (60 cases)  forklift, 150 m
```

The [filler](model:servers.filler) is the key machine: the most expensive, and the slowest once its stops are counted. The machines after it get faster the farther they are from it, so the conveyors between them can empty after a stop. That shape is the line's V-graph, worked out on [How it's modeled](docs/how-its-modeled.md#the-v-graph).

## The question

**Where is the bottleneck, and what pays more: a bigger buffer or a faster filler?** And how often should the plan change flavor, when every change costs filling time but longer lots fill the warehouse?

From the template's runs (12 replications of one production week each):

- **The line makes 65,775 cases a week** (± 568), 789,300 bottles, out of the 77,760 the plan asks for.
- **The filler fills 76% of its working time.** It's blocked 12% of the time, mostly by the 3 m conveyor to the capper, which holds 6 cases: less than a capper jam takes.
- **Longer conveyors after the filler add 4,505 cases a week** (± 199) for almost no running cost. **A faster filler adds 3,030** (± 213), but costs 2,975 a week more, so the cost per case goes up.
- **One lot of each flavor a week** instead of two makes 1,495 cases more (± 128); **one a day** makes 4,705 fewer (± 226), and keeps the least stock.

## The pages

- [How it's modeled](docs/how-its-modeled.md): the plan, the machines, changeovers, cleaning, failures, the palletizer and the forklift, energy and costs, and the V-graph.
- [Data and assumptions](docs/data-and-assumptions.md): every number in the model, the plan files in `data/`, and what's illustrative.
- [Results and how to read them](docs/results.md): throughput, each machine's time, the decisions compared, energy per bottle and cost per pallet.
- [Try this](docs/try-this.md): experiments to run on the Simulation page or in the model.
- [Not modeled](docs/not-modeled.md): what the model leaves out, and what that does to the answers.

The times, rates and prices are illustrative, not measured at a real plant. Replace them with your own line's data before deciding anything.
