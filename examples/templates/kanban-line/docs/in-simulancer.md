# In SimuLancer

SimuLancer has no kanban object. The loop is built from three general tools: resources that parts carry, routing by part type, and assembly.

## The cards are resources the shafts carry

[The short cards](model:resources.short_cards) are a resource with a capacity of 10. [The short saw](model:servers.saw_short) `takes` one as it starts a shaft:

```yaml
resources:
  short_cards: { capacity: 10 }
servers:
  saw_short:
    process_time: "triangular(2 min, 3 min, 4 min)"
    takes: { short_cards: 1 }
```

`takes` works like `needs`, except that the shaft keeps the card after it leaves the saw: through the lathe, the grinder and the time it sits on the shelf. It gives the card back at [the short picking station](model:servers.pick_short), whose `gives_back` names the cards. A saw with no free card waits, so the capacity is the cap on short shafts on the floor and on the shelf together. The card going back is the only signal: no logic, no reorder point.

The resource's *busy* result is the share of cards out. Here it's 99.5%: a card is almost never idle, because it's either on a shaft on the floor or on a shaft on the shelf.

## One set of cards per length

`takes` belongs to a server, not to a part type, so a card taken at the lathe would be the same card for both lengths. That's CONWIP, not kanban. So each length has its own saw and its own cards: [saw_short](model:servers.saw_short) takes [short cards](model:resources.short_cards), [saw_long](model:servers.saw_long) takes [long cards](model:resources.long_cards). They meet at [the lathe](model:servers.lathe), which takes them first come, first served, and [the grinder](model:servers.grinder) sends each shaft to its own shelf (`by_type`).

Each picking station gives back both kinds of card, `gives_back: [short_cards, long_cards]`. A short shaft only carries a short card, so only that one goes back. Naming both is needed because the check on loading follows the connections, not the part types: it sees that a short shaft could, as far as the drawing goes, leave the grinder for the long shelf, and it wants every way to the customers to give the card back.

## Bars are always there

[The bar sources](model:sources.bars_short) have an interarrival of 0 s and a queue of 1 in front of each saw, so a bar is always waiting. The saw is never short of material, only of cards: the cards alone decide when a shaft is started. A real shop would also have to keep bars in stock; that's another loop, left out on purpose.

## Orders are filled from the shelf

The shelves are queues with no capacity of their own ([short_shelf](model:queues.short_shelf), [long_shelf](model:queues.long_shelf)): the cards cap them. Orders come from their own sources, 6 short and 4 long an hour at random, into a backlog queue each ([short_backlog](model:queues.short_backlog)).

[pick_short](model:servers.pick_short) `assembles` one order and one short shaft into a shipment. It starts as soon as it has both, so an order waits only while its shelf is empty, and a shaft waits on the shelf until an order comes. `keeps_clock_of: short_order` times the shipment from when the order came in, so the customers' *time in system* is the order lead time. The backlog's `target_wait: "1 min"` counts the orders that waited at most a minute: the ones filled from stock (the picking takes a minute, so an order that finds stock may wait for the order before it).

## What the Simulation page offers

- **Decisions:** [the cards for short shafts](model:decisions.short_cards), 3 to 24, and [for long shafts](model:decisions.long_cards), 2 to 24. Below that, the cards can barely keep up with demand: with 3 short cards, half of the short orders already wait.
- **Results:** orders shipped per hour, the order lead time, the share of orders of each length filled from stock, the shafts on the shelves and on the floor (two measures that add up queues and machines), and how busy the lathe is.

## The run

Four weeks measured after a two-day warm-up, 400 replications, about 2 s. The share of orders filled from stock is known within ± 0.4 points. The mean order lead time is harder: it's mostly the few hours when a shelf runs dry, so a handful of replications with a long stock-out move it. With 400 replications it's 5.2 ± 0.3 minutes, slightly wider than the ± 5% the run asks for, and asking for more replications mostly finds longer stock-outs. Read it with its interval, and lean on the share filled from stock.

## Left out on purpose

- **Machine failures, operators and changeovers at the lathe.** They'd lengthen the replenishment lead time, which more cards would cover; the idea is the same.
- **Cards moved in batches.** Each card goes back to its saw as soon as its shaft is picked. Real cards often wait in a post box until someone collects them, which adds to the lead time.
- **Orders for several shafts.** Each order is one shaft.
- **Packing and shipping.** They come after the card is freed, so they don't change the loop.

Next: [Experiments](experiments.md).
