# The concept

A simulation model needs state: numbers it remembers and decides with. A board's length decides which saw can cut it. The number of boards in the shop decides whether the main saw has too much work. Simulation tools keep that state in two places, and the whole logic of a model is formulas that read and change them.

## State a part carries: attributes

An **attribute** belongs to one part. Every part has its own copy, set when the part is made or after a step, and it travels with the part to the end. Two boards in the shop have two lengths, and changing one changes nothing for the other.

Attributes answer questions about *this* part: how long is it, when did it arrive, how many times was it reworked, when is it due. Arena sets them with an Assign module; Simio calls them state variables of the entity.

## State the system carries: variables

A **variable** belongs to the model. There is one copy, every part and every object sees the same value, and a change made by one part is seen by all the others at once.

Variables answer questions about *the system now*: how many boards are in the shop, how many were cut today, whether the line is on. Arena calls them Variables; Simio, state variables of the model.

```
attributes: one value per board            variable: one value for the shop

  board 17   length 1.2  arrived 08:03         open = 5
  board 18   length 3.6  arrived 08:06            ^      |
  board 19   length 0.9  arrived 08:11            |      v
                                            +1 at arrival, -1 at the stack;
  each value goes where the board goes      read by every routing decision
```

The test for which one to use: **if two parts can have different values at the same moment, it's an attribute; if the value describes the whole system, it's a variable.**

A common mistake is to keep a counter in an attribute (each board counts only itself) or a part's due date in a variable (the next part overwrites it).

## Data the model reads: tables

A **table** is data, not state: cutting times by wood, allowances by customer class. It's read, never written during a run. A table is found by a key the part has (its type, or an attribute), so the same formula gives each part its own value. Arena reads them from Expressions or arrays; spreadsheets call it a lookup.

## Decisions written as conditions

A **condition** is a formula that is true or false, like `open > limit and length <= 2`. Routing by condition takes the first route whose condition holds. Because a condition can read both kinds of state, one line can say "a short board, when the shop is busy": the first half is about the part, the second about the system. This is Arena's Decide module, by condition.

## Two ways to measure a formula

A formula can also be a result, measured in one of two ways that give different averages:

- **Once per part** (an observation, Arena's Record or a tally): the formula is worked out as each part passes a point, and the mean is over parts. A board's time in the shop over its cutting time is a value per board.
- **Over time** (time-persistent, Arena's time-persistent statistic): the formula is followed as what it reads changes, and the mean is weighted by how long each value held. The number of boards in the shop is a value at every moment, not per board.

The difference matters. "The shop held more than 4 boards" is a fact about time: its mean is the share of the time it held. Averaged over boards instead, it would be the share of boards that *found* the shop that full, which is a different number in general.

Next: [how SimuLancer writes all this](in-simulancer.md).
