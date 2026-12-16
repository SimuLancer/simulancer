# The concept

A line is machines one after another, each feeding the next. Every machine stops now and then: a breakdown, a jam, a tool change. What happens to the others while it's stopped depends on what's between them.

## Blocking and starving

Two words describe a machine that's up and not working:

- **Blocked:** it has finished a part and can't put it down, because the place after it is full. It waits with the part.
- **Starved:** it's ready for a part and the place before it is empty. It waits for one.

Neither is the machine's own fault: both come from its neighbours. A machine that's blocked is waiting for the one after it; a starved one, for the one before it.

```
the mill stops:      lathe ■■■■■■■■ mill (down)    the buffer fills, then the lathe is blocked
the lathe stops:     lathe (down) ········ mill    the buffer empties, then the mill is starved
```

## Why a buffer absorbs failures

With nothing between two machines, they work as one: a stop of either stops both. In this template, the lathe is up 85% of the time and the mill 86%, so together they'd both be up only about 73% of the time (0.85 × 0.86), and the line would make roughly 48 parts an hour.

A buffer between them **decouples** them. While the lathe is down, the mill works from the buffer; while the mill is down, the lathe fills it. With a buffer large enough, each machine runs on its own, and the line makes what its slower machine makes after its own failures: about 57 parts an hour here.

Every real buffer is somewhere in between. In this template's runs (30 replications each, ± is the 95% confidence interval):

| Buffer | Parts shipped per hour | Lathe blocked | Mill starved | Lead time |
|---|---|---|---|---|
| 2 parts | 52.2 ± 0.3 | 22.7% | 9.1% | 8.8 min |
| 8 parts | 55.0 ± 0.3 | 18.6% | 4.2% | 13.2 min |
| 16 parts | 56.5 ± 0.3 | 16.5% | 1.6% | 19.6 min |
| 32 parts | 57.3 ± 0.3 | 15.4% | 0.3% | 34.7 min |
| 48 parts | 57.4 ± 0.3 | 15.2% | 0.0% | 50.8 min |

The mill's starved share falls to nothing as the buffer grows: it's the share the buffer is there to remove. The lathe's blocked share doesn't: the lathe is faster than the mill, so it fills any buffer and then waits for the mill. That blocking is the price of having a faster machine before a slower one, and no buffer removes it.

## How much buffer is enough

A first answer is **one average stop of the machine on the far side**, counted in parts of the bottleneck's output. The lathe's stops take 8 minutes on average, and the mill makes about 57 parts an hour, so the mill needs about 8 parts to work through an average lathe stop.

That's only the start, for two reasons:

- **Stops vary.** The lathe's take from 4 to 12 minutes. An 8-part buffer covers the average one and runs dry in the long ones.
- **The buffer has to refill.** After a stop, the lathe refills it only as fast as it outruns the mill: 68 − 57 = about 11 parts an hour. Getting 8 parts back takes about 42 minutes, and the lathe works only 45 minutes between stops on average, so sometimes the next stop comes before the buffer is full again.

So throughput keeps rising past the 8-part buffer, more and more slowly: from 55.0 parts an hour to 56.5 at 16 parts and 57.3 at 32. Past about 32 it stops rising, because the mill is hardly ever starved.

**A buffer isn't free.** Every part in it is work in progress, and it adds to the lead time. Little's law says so directly: parts in the line = throughput × lead time. With a 48-part buffer, a part spends 51 minutes in the line instead of 13, for 4% more output. *Enough* is where the next few parts of buffer stop paying for the wait.

## The bottleneck

The **bottleneck** is the machine with the lowest rate once its failures are counted: here the mill, at about 57 parts an hour. The line can never make more than it does. Two things follow:

- **A minute lost at the bottleneck is a minute lost for the line.** When the mill stops or starves, nothing makes up for it later: the lathe can't go faster than the mill takes its parts. When the lathe stops, the buffer covers for it.
- **Improving another machine helps only through the bottleneck.** Fewer lathe failures help only while they starve the mill. With a large buffer, the mill no longer starves, and fewer lathe failures change nothing.

The machines next to the bottleneck should be **faster than it**, so they can refill (or empty) the buffer after a stop. Drawn in line order with their rates, the machines of a well-designed line make a V, with the bottleneck at its tip: the [V-graph](in-simulancer.md#the-v-graph).

Make the bottleneck fast enough, and another machine becomes the bottleneck: try a mill 20% faster in [Experiments](experiments.md#speed-of-the-mill).
