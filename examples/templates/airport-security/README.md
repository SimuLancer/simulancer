# Airport security checkpoint

One morning at the security checkpoint of a mid-sized airport: 22 departures between 06:00 and 11:00, and 3,229 passengers who reach security between 03:00 and 10:17, each some time before their flight. They wait in the regular line or the fast-track line, have their boarding pass checked, and go through a lane: they put their things in trays (divest), the trays go through the X-ray, they walk through the body scanner, and they repack at reclaim. About one bag in eight is pulled for a hand search and goes through the X-ray again.

The airport, its flights and every number in this project are illustrative: no real airport was measured. The pages say where each number comes from, so you can replace them with your own.

```
                ┌ regular line ──> boarding pass ─┬────────────────> regular lanes (2 to 4) ─┐
                │                                 └─┐                                        │
  passengers ───┤                                   ├─> extra lane (04:30 to 08:00) ─────────┼─> reclaim ─> airside
                │                                 ┌─┘                                        │
                └ fast-track line > boarding pass ┴─────────────────> fast-track lane ───────┘

  each lane: divest ─> X-ray ─> body scanner;  X-ray ─> bag search ─> the same X-ray again
```

## The question

**How many lanes and staff does the checkpoint need to keep the wait under 15 minutes through the morning peak, and how many passengers are at risk of missing their flight with each plan?**

With the current plan (2 regular lanes from 03:00, 4 from 04:30, 3 from 08:00, the fast-track lane all morning, and an extra lane from 04:30 to 08:00), 98% of passengers in the regular line wait at most 15 minutes, but the longest wait goes over 15 minutes in 6 of the 30 replications, and about 8 passengers a morning get airside less than 30 minutes before their departure. Closing the extra lane raises the mean wait from 4.4 to 16 minutes and puts about 260 passengers at risk; a fifth regular lane instead of the shared extra lane, with the same staff, keeps everyone under 15 minutes. Read [Results and how to read them](docs/results.md) for all the numbers.

## What you can change

On the Simulation page:

- **[Lanes open by period](model:decisions.lanes):** how many regular lanes are open before, during and after the peak, and when the extra lane takes passengers.
- **[Bag searchers per open lane](model:decisions.searchers):** the people who search pulled bags by hand.
- **[Fast-track share](model:decisions.fast_track_share):** how many passengers have fast track.

## The pages

- [How it's modeled](docs/how-its-modeled.md): the objects, step by step, and the logic that sends passengers to the extra lane.
- [Data and assumptions](docs/data-and-assumptions.md): the flight schedule, the arrival file, the passenger types, process times and staff.
- [Results and how to read them](docs/results.md): what each result means, with the numbers from the template's runs.
- [Try this](docs/try-this.md): experiments with the decisions, and what they show.
- [Not modeled](docs/not-modeled.md): what this model leaves out, and why.
