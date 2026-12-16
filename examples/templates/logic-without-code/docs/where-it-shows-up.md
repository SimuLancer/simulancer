# Where it shows up

Attributes, variables, tables and conditions are how a model says anything beyond "parts flow from here to there". Some places they show up:

- **The *Assembly line* template** gives each washing machine two attributes: `tests` (how many times it was tested) and `outcome` (its last test's draw). Its test station routes by condition: scrapped after a second failure, sent to rework after a first, packed otherwise. The draw is set into an attribute first, so the two conditions read the same draw: the pattern [In SimuLancer](in-simulancer.md) recommends.
- **Rework and scrap:** the SimuLancer guide *Rework and scrap* counts tries in an attribute and scraps a part after too many, with a routing condition.
- **Capping work in an area (CONWIP with a counter):** a variable counts the parts inside, as `open` does here, and a queue holds new parts `until: "inside < limit"`. This model sends work elsewhere when the count is high; a held queue makes it wait instead.
- **Due dates and lateness:** an attribute set on arrival (`due: "now + 4 h"`, or an allowance from a table by customer class) and a measure recording `now - due` at shipping, like [`flow_factor`](model:measures.flow_factor) here.
- **Overflow and helpers in services:** a second counter, a supervisor or a slower machine that opens when the line is long is the same condition as this model's: a variable that counts, a threshold that is a decision.

Back to [the home page](../README.md).
