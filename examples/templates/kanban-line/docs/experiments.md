# Experiments

All numbers come from this template's runs: four weeks measured after a two-day warm-up, 400 replications for the card experiments, with 95% intervals where they matter. The first two experiments only change the [decisions](in-simulancer.md#what-the-simulation-page-offers), so they can be made on the Simulation page. The last two change the model: make them on a copy of the project, on the Modeling page.

## Cards against stock-outs and stock held

Change [the cards for short shafts](model:decisions.short_cards), with 7 for long shafts:

| Short cards | Short orders filled from stock | Short orders' mean wait | Short shafts on the shelf | Shafts on the floor (both) |
|---:|---:|---:|---:|---:|
| 3 | 51.9% | 22.2 min | 0.3 | 4.1 |
| 4 | 63.0% | 17.0 min | 0.7 | 4.6 |
| 6 | 76.0% | 11.5 min | 1.9 | 5.3 |
| 8 | 84.1% | 7.8 min | 3.3 | 5.7 |
| **10** | **89.2% ± 0.4** | **5.4 min ± 0.4** | **4.9** | **6.0** |
| 12 | 92.6% | 3.7 min | 6.7 | 6.2 |
| 16 | 96.5% | 1.8 min | 10.4 | 6.4 |
| 24 | 99.1% | 0.4 min | 18.2 | 6.6 |

What it shows:

- **The line ships 10.0 orders an hour in every row,** and the lathe is 90% busy. The cards don't change what's made, only whether an order finds it on the shelf.
- **Each extra card ends up on the shelf.** From 10 to 24 cards, the shelf grows by 13 shafts and the floor by less than one. Once there's stock, a freed card waits on the shelf, not in front of the lathe.
- **Stock buys service with diminishing returns.** The first 7 cards above 3 take short orders from 52% to 89% filled from stock; the next 14 take them to 99%. Cutting the stock-outs from 11% to 3.5% (10 to 16 cards) doubles the stock, from 4.9 to 10.4 shafts.
- **Below about 4 cards, the loop is all floor.** About 4 short cards are on the floor on average (6 an hour × 40 minutes from saw to shelf), so with 3 the shelf is nearly always empty and orders wait for a shaft to be made.

The same for [long shafts](model:decisions.long_cards), with 10 short cards:

| Long cards | Long orders filled from stock | Long orders' mean wait | Long shafts on the shelf |
|---:|---:|---:|---:|
| 2 | 65.3% | 8.0 min | 0.2 |
| 3 | 82.4% | 3.5 min | 0.6 |
| 4 | 90.3% | 2.0 min | 1.3 |
| 5 | 94.6% | 1.1 min | 2.1 |
| **7** | **98.3% ± 0.1** | **0.4 min** | **4.0** |
| 10 | 99.7% | 0.1 min | 6.9 |
| 16 | 100.0% | 0.0 min | 12.9 |

Long shafts need fewer cards for the same service: they sell 4 an hour, not 6, and spend less time on the floor (about 30 minutes, against 40 for a short shaft). Changing one length's cards leaves the other's results where they were, within their intervals: each length has its own loop.

## Moving cards between lengths

Keep 17 cards in all and move them:

| Short / long cards | Short filled from stock | Long filled from stock | All orders filled from stock | Order lead time | Shafts on the shelves |
|---|---:|---:|---:|---:|---:|
| 9 / 8 | 86.9% | 99.0% | 91.7% | 5.9 min | 9.0 |
| **10 / 7** | **89.2%** | **98.3%** | **92.8%** | **5.2 min** | **8.9** |
| 11 / 6 | 91.0% | 96.9% | 93.4% | 4.7 min | 8.8 |
| 12 / 5 | 92.6% | 94.6% | 93.4% | 4.5 min | 8.8 |
| 13 / 4 | 93.9% | 90.3% | 92.5% | 4.7 min | 8.9 |
| 14 / 3 | 94.9% | 82.4% | 89.9% | 5.4 min | 9.1 |

The same stock serves customers best at 11 or 12 short cards: the base model gives long shafts more cards than they need. Past 12, the long shelf starts running dry. (*All orders* weighs the two lengths by demand, 60% short.)

## Push to stock

Take the cards out: delete `takes` from both saws and `gives_back` from both picking stations, and the `resources` section. The saws now cut whenever they have a bar, which is always. Over 50 replications:

| Measured over | Shafts on the floor | Long shafts on the shelf | Short orders waiting | Orders shipped |
|---|---:|---:|---:|---:|
| 1 week | 3,855 | 182 | 77 | 9.4 an hour |
| 4 weeks | 11,203 | 538 | 225 | 9.4 an hour |

The saws can cut 20 shafts an hour each, so shafts pile up in front of the lathe without limit. Worse, the lathe takes them first come, so it makes about as many long shafts as short ones (5.4 an hour each, at 100% busy). Long shafts pile up on the shelf, short orders pile up in the backlog, and the line ships fewer orders than with cards (9.4 an hour against 10.0), with almost no short order filled from stock (0.1%).

A sensible push line releases to a forecast instead. Keep the cards out and set the bar sources to the average demand: `interarrival: "10 min"` for short bars and `"15 min"` for long ones. Over 200 replications:

| Measured over | Shafts on the floor | Short shafts on the shelf | Short orders waiting | Short orders filled from stock | Order lead time |
|---|---:|---:|---:|---:|---:|
| 1 week | 2.6 | 8.9 | 11.1 | 48% (0% to 100%) | 130 min |
| 4 weeks | 2.6 | 14.9 | 18.0 | 48% (0% to 100%) | 202 min |
| 16 weeks | 2.6 | 29.3 | 34.7 | 48% (0% to 100%) | 385 min |

The floor is fine: the lathe is 90% busy and has little work in front of it. The shelf isn't. Releases and orders run at the same average rate but at random against each other, so the shelf wanders: in some replications it fills up, in others it runs dry and the backlog grows, and it never comes back. The longer the run, the further it goes (roughly with the square root of the time). On average half the orders are filled from stock, but a given replication is at anything from 0% to 100%. With cards, the same line holds 9 shafts on the shelves and fills 93% of orders from stock, week after week.

## One CONWIP pool

Give both saws the same cards: replace the two resources with `cards: { capacity: 17 }`, make both saws `takes: { cards: 1 }`, and both picking stations `gives_back: [cards]`. Over 200 replications:

| Cards in the pool | Orders shipped | Short orders filled from stock | Short orders waiting | Long shafts on the shelf | Lathe busy |
|---:|---:|---:|---:|---:|---:|
| 17 | 8.0 an hour | 0% | 753 | 13.2 | 74% |
| 30 | 8.0 an hour | 0% | 740 | 26.2 | 74% |
| 60 | 8.0 an hour | 0% | 710 | 56.1 | 74% |

The pool caps the total, but a free card goes to whichever saw asked first, and both saws are always asking, so they take turns. The cards come back at the rate the line ships, and half of them go to long shafts. Long shafts are made 4 an hour, which is what they sell, so their shelf holds most of the cards. Short shafts are made 4 an hour too, against 6 sold: every short shaft goes straight to an order that's been waiting, the backlog grows by about 2 an hour, and the lathe has spare time while short orders wait. More cards don't help: they only end up on the long shelf.

This is why the base model has a set of cards per length. CONWIP needs something else to say what to make, such as releasing work in order of the backlog: it suits a line that makes to order.

Next: [where it shows up](where-it-shows-up.md).
