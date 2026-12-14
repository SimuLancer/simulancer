# Not modeled

What the model leaves out, and why. Some are choices; others are things the format can't express yet, marked **(format)**, each with what the model does instead.

## Left out on purpose

- **Shopping.** Customers appear at the checkouts; the time in the aisles, the deli and the bakery counters isn't modeled. The arrival rates are of customers *ready to pay*, which is what a ticket log gives.
- **Switching lines.** A customer stays in the line they joined, even if the next one empties. Real customers jockey a little; the effect is to even out the lines, which the shortest-line choice already does at the moment of joining.
- **Giving up in line.** Customers who joined a line stay until served. The model has no way to take a customer who gives up off the lane's count (`patience` makes them leave, but nothing runs as they do), so the counts would drift. People with their shopping on the belt rarely leave anyway; the model's walk-outs happen before joining, when every line is long.
- **Cashiers' speed.** All cashiers scan at the same speed; a new cashier is slower. A second set of process times for some lanes would show it.
- **Bagging help, price checks, voided items, a till's failures.** Part of the spread in the checkout times, not separate events.
- **The cashiers' exact shifts.** The plan gives lanes open per period, and the cost counts lane hours: who covers which hours, and the overlap at shift change, are left to the store's own roster.
- **Delay to open the extra lane.** Lane 6 opens the moment lines are long; in a store it takes the floor staff a minute or two to get there.
- **A station held while the attendant comes.** A customer who needs help moves to [help](model:servers.help) and frees the station; in a store they stay at it. With the attendant busy 5% of the time, the wait for them is a fraction of a second, so the difference doesn't show; with many more help calls it would, and the stations would look less busy than they are.
- **Equipment.** The cost counts staff only: tills and self-checkout stations, bought or rented, aren't in it, so more stations look free.
- **The work the floor staff leave.** The extra lane costs their wage while it serves; the shelves they weren't stocking meanwhile aren't counted.

## Not in the format yet

- **A process time from the part's attributes (format).** The checkout time should be the start, plus the customer's own items times the scan time, plus their payment: Arena would write it as an expression. SimuLancer's process times are distributions, one per part type, so each lane has one lognormal per kind of customer, worked out from the lookup table for the items the lane's customers bring (see [Data and assumptions](data-and-assumptions.md)). The means and spreads are right; what's lost is that a basket with 3 items is no faster than one with 15 at the same lane.
- **The shortest line among some connections (format).** `shortest_queue` compares all of an object's connections, and only the parts on the connection itself. Here the customer may use only some lanes, and the line is past a connection. The routes do it by hand, one long condition per lane, with the lengths counted in variables (see [How it's modeled](how-its-modeled.md)).
- **A queue's length in a formula (format).** Measures followed over time read `line_lane_1.parts`; routes and held queues don't, so each lane needs a `join_` server and a variable to count its customers.
- **The time of day in a formula (format).** `now` counts from the start of the run, and formulas have no remainder or rounding, so the hour of the day comes from the `calendar` table, which has rows for 371 days. A run longer than that would need more rows.
- **Arrival rates from a file (format).** `arrivals_per_hour` is written in the model, so the rates in `data/arrivals_by_hour.csv` are copied into the four sources. A change in the file needs the same change in the model.
- **Rates that change by day of the week in one source (format).** Hence four sources, one per kind of day.
- **Staff cost of lanes opened by routing.** Costs in SimuLancer go with capacity on shift. Here a lane is open when the routes send it customers, not by a schedule, so the cost is worked out in a measure (`staff_cost`) from the plan's numbers. The same goes for the attendants: their number is in `resources.attendant.capacity` and again in the variable `attendants`, and the decision changes both.
