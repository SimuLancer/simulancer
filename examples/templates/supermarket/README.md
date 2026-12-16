# Supermarket

The checkout area of a mid-sized supermarket, open every day from 08:00 to 22:00. Customers finish shopping and come to pay with a basket, a small cart or a big cart. There are five regular lanes, an express lane for 10 items or fewer, four self-checkouts for 20 items or fewer with one attendant, and a sixth lane the floor staff open when the lines get long.

```
                 ┌─> extra lane (lane 6, opens when lines are long) ─┐
                 ├─> express lane (10 items or fewer) ───────────────┤
aisles ──> choose a line ─> self-checkouts (20 items or fewer) ─┬────┼──> paid
 (4 kinds        ├─> regular lanes 1 to 5 (open by period) ─────│────┤
  of day)        │                              attendant help <┘────┘
                 └─> walk out (every line they may use is long)
```

**The question it answers:** how many checkouts of each kind to open, and when, to keep the wait under 5 minutes at the lowest staff cost. Lanes cost wages whether busy or not; too few, and lines grow, customers walk out and the extra lane is open all evening.

## The system in short

- **Customers** come to the checkouts at rates that change by the hour and the day of the week: a lunch peak on weekdays, a bigger evening peak, and a long, busy Saturday morning. Each brings a number of items drawn for their kind of customer, from 1 to 20 in a basket to 25 to 100 in a big cart.
- **They join the shortest line they may use:** the express lane with 10 items or fewer, the self-checkouts with 20 or fewer, and any open regular lane. When every one of those lines is long, some walk out and leave their shopping.
- **Regular lanes open by period of the day,** with one fewer while cashiers take their breaks. The express lane and the self-checkouts are open all day.
- **Checkout times** come from a lookup table: a start, a scan time per item, and a payment time by method (card, Pix, cash).
- **At the self-checkouts,** customers scan more slowly, and some need the attendant.

## What to try first

1. Run it as it is, and look at the waits in [Results and how to read them](docs/results.md): the plan holds on weekdays and the extra lane covers the peaks.
2. On the Simulation page, close the [express lane](model:decisions.express): the express customers spread over the other lanes, and the lines get longer for everyone.
3. Take one lane off the [evening plan](model:decisions.lanes_evening) and see the extra lane, walk-outs and cost move.

[Try this](docs/try-this.md) has more, with what each teaches.

## The pages

- [How it's modeled](docs/how-its-modeled.md): object by object, and how the customers choose a line.
- [Data and assumptions](docs/data-and-assumptions.md): the files in `data/` and the numbers in them.
- [Results and how to read them](docs/results.md): what the runs give, and what to look at.
- [Try this](docs/try-this.md): the decisions, and what each one teaches.
- [Not modeled](docs/not-modeled.md): what's left out, and what the format can't express yet.

All numbers in this template are illustrative: they're typical of a mid-sized store, not taken from any real one.
