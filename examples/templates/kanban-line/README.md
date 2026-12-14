# Kanban line

A shop makes steel shafts in two lengths to stock, and customers' orders are filled from the shelves. Nobody plans what to make: a shaft is cut only when a kanban card of its length is free, and a card comes free when an order takes a shaft off the shelf. So the line makes what customers take, no more, and the number of cards sets how much stock there is.

```
                                                            short_orders
                                                                  ↓
bars_short → saw_short ─┐                   ┌→ short_shelf → pick_short ─┐
                        ├→ lathe → grinder ─┤                            ├→ customers
bars_long  → saw_long  ─┘                   └→ long_shelf  → pick_long  ─┘
                                                                  ↑
                                                             long_orders

Cards: saw_short takes a short card, which the shaft carries to the
shelf; pick_short gives it back when an order takes the shaft. The
same for long shafts, with their own cards.
```

The lathe is the bottleneck, about 90% busy. There are 10 cards for short shafts, which sell 6 an hour, and 7 for long ones, which sell 4.

## What to try first

On the Simulation page, make a scenario with **3 cards for short shafts**, and compare it with the base. The line ships the same 10 orders an hour, but only about half of the short-shaft orders find a shaft on the shelf (89% with 10 cards), and they wait 22 minutes on average instead of 5. Then try **24 cards**: 99% are filled from stock, but the shelf holds 18 short shafts instead of 5. The cards trade stock held against orders that wait.

## The pages

- **[The concept](docs/the-concept.md):** push and pull, cards as a cap on work in process, CONWIP, and how many cards a loop needs.
- **[In SimuLancer](docs/in-simulancer.md):** the cards as resources the shafts carry, one set per length, and orders filled from the shelf.
- **[Experiments](docs/experiments.md):** cards against stock-outs and stock held, moving cards between lengths, and the same line run as push or with one CONWIP pool.
- **[Where it shows up](docs/where-it-shows-up.md):** factories, hospitals, warehouses and offices.

All times and rates are illustrative.
