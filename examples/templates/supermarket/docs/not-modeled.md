# Not modeled

What the model leaves out, and why. Some are choices; others are things the format can't express yet, marked **(format)**, each with what the model does instead.

## Left out on purpose

- **Shopping.** Customers appear at the checkouts; the time in the aisles, the deli and the bakery counters isn't modeled. The arrival rates are of customers *ready to pay*, which is what a ticket log gives.
- **Switching lines.** A customer stays in the line they joined, even if the next one empties. Real customers jockey a little; the effect is to even out the lines, which the shortest-line choice already does at the moment of joining.
- **Giving up in line.** Customers who joined a line stay until served. People with their shopping on the belt rarely leave; the model's walk-outs happen before joining, when every line is long. A `patience` on the lines would add it: the lines are read as they are, so a customer who leaves is gone from the count.
- **Cashiers' speed.** All cashiers scan at the same speed; a new cashier is slower. A second set of process times for some lanes would show it.
- **Bagging help, price checks, voided items, a till's failures.** Part of the spread in the checkout times, not separate events.
- **The cashiers' exact shifts.** The plan gives lanes open per period, and the cost counts lane hours: who covers which hours, and the overlap at shift change, are left to the store's own roster.
- **Delay to open the extra lane.** Lane 6 opens the moment lines are long; in a store it takes the floor staff a minute or two to get there.
- **A station held while the attendant comes.** A customer who needs help moves to [help](model:servers.help) and frees the station; in a store they stay at it. With the attendant busy 5% of the time, the wait for them is a fraction of a second, so the difference doesn't show; with many more help calls it would, and the stations would look less busy than they are.
- **Equipment.** The cost counts staff only: tills and self-checkout stations, bought or rented, aren't in it, so more stations look free.
- **The work the floor staff leave.** The extra lane costs their wage while it serves; the shelves they weren't stocking meanwhile aren't counted.

## Not in the format yet

- **The customers per station (format).** `shortest_queue` with `count: with_server` counts the customers at each line and its till, so 4 customers at the 4 self-checkouts count as 4, and the self-checkouts look longer than a lane with one customer. People do judge by eye that way, but a customer who thought it through would count per station. The format has no count per station; with `by_condition` routes the model could compare `(line_self.parts + self_checkout.parts) / self_checkout.capacity` with every other line by hand, a long condition per lane.
- **A mix of customers by day of the week (format).** A source's mix of baskets and carts is the same every day, so Saturday, with bigger carts, has a source of its own.
- **Staff cost of lanes opened by routing.** Costs in SimuLancer go with capacity on shift. Here a lane is open when the routes send it customers, not by a schedule, so the cost is worked out in a measure (`staff_cost`) from the plan's numbers. The same goes for the attendants: their number is in `resources.attendant.capacity` and again in the variable `attendants`, and the decision changes both.
