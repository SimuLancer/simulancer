# Where it shows up

Every model with a split or a merge has these rules, and the complete templates use most of them. Start a project from one to see them in a full model (*New project*, *Complete projects*).

- **Bank branch:** the kiosk sends each customer to the teller line or the advisor line **by type** (quick, priority or advice). There the type is what the customer needs, so it isn't a choice of balance: only advisors give advice. Inside the teller line, priority customers go first: an order on the queue, the same idea as an input rule.
- **Washing machine assembly line:** the test station sends each machine on **by condition**: scrapped after a second failure, to rework after a first, to packing otherwise. It draws the outcome once into an attribute, so the two conditions use the same draw. Test takes retested machines first, with a **priority** input rule, so rework doesn't wait behind new machines.
- **Distribution warehouse:** picking takes from two ways in, the order backlog and the shelves, with **first come**. It doesn't choose between them: it assembles an order with two cartons.

Patterns to recognize in any model:

- **Parallel machines doing the same work:** an output rule that looks (shortest queue, or first available with short conveyors) unless something forces the split. One shared queue in front of a server with capacity 2 or more is simpler still, when the machines are truly the same.
- **Different paths for different parts:** by type, or by condition when it depends on a value the part carries. Then the split comes from the product mix, so check the load on each path, as [Experiments](experiments.md) does for by type.
- **Rework or urgent orders joining a line:** a priority input rule, or lowest by due date.

Back to [the concept](the-concept.md).
