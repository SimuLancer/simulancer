# The concept

A line that makes to stock has to decide when to start the next part. There are two ways to decide, and kanban is one way of doing the second.

## Push and pull

- **Push:** work is released by a plan. A forecast says 6 short shafts an hour, so 6 bars an hour are cut, whatever happens downstream. Or, simpler still, every machine works whenever it has material. The release doesn't look at what the shelf holds or how much work is already on the floor.
- **Pull:** work is released by a signal from downstream. A part is started because one was used: a customer took a shaft, so another one is cut. The release follows actual demand, not a forecast of it.

Push isn't wrong because plans are wrong; it's wrong because nothing corrects them. If a push line releases a little faster than it sells, stock grows without limit. If it releases a little slower, orders pile up. Even releasing exactly at the average demand doesn't settle: the shelf is the difference between two random flows, and it wanders further from where it started the longer the line runs. The [Experiments](experiments.md#push-to-stock) page shows both.

## Cards cap the work in process

Kanban (Japanese for "signboard" or "card") makes pull concrete with a fixed number of cards:

1. Every part on the floor and on the shelf has a card attached.
2. A part can be started only with a free card.
3. When a customer takes a part off the shelf, its card is freed and goes back to the start of the line, which is the signal to make one more.

So the number of cards is a hard cap on the parts in the loop, on the floor and on the shelf together. The line can't overproduce: with every card on the shelf, it stops. And it can't drift: each part used is replaced by exactly one part started.

The cards don't change how much the line makes. Over a long run, it makes what customers take. They change where the parts wait: on the shelf, ready for an order, or not at all, so that an order waits for one to be made.

## How many cards

The cards in a loop are of two kinds at any moment:

- **Cards on the floor** belong to parts being made. By Little's law, their average number is the demand rate times the time a card takes to go round the floor (the replenishment lead time). In this template a short shaft takes about 40 minutes from saw to shelf, most of it waiting for the lathe, and they sell 6 an hour: about 4 cards on the floor on average.
- **Cards on the shelf** are the stock. They're the safety against demand coming faster than replenishment for a while.

So cards = demand × replenishment lead time + safety stock. With too few, the loop is all floor and no shelf, and orders wait. With too many, the shelf is full of parts nobody needs yet. The extra cards hardly add work on the floor: once the shelf has stock, a new card waits on the shelf, not in front of the lathe. The [Experiments](experiments.md#cards-against-stock-outs-and-stock-held) page measures the trade.

A product that sells more, or takes longer to replenish, needs more cards. Here short shafts sell 6 an hour against 4 and wait longer for the lathe, so with 10 cards against 7 they still run out more often.

## CONWIP: one pool of cards

CONWIP ("constant work in process") is the simplest pull system: one pool of cards for the whole line, taken when a job is released and freed when it leaves. It caps the total work in process, but a card says nothing about what to make. That's a strength when the line makes to order: a free card releases the next order in the queue, whatever it is.

To stock, it fails. When a card comes free, something has to decide which product to make with it, and the pool doesn't know which shelf is short. If the free card goes to whichever product asks first, the products share the cards evenly, whatever they sell. The one that sells less fills its shelf and keeps the cards there; the one that sells more runs dry. That's why a kanban to stock has a set of cards for each product. The [Experiments](experiments.md#one-conwip-pool) page shows it happening.

Next: [how SimuLancer models the cards](in-simulancer.md).
