# Not modeled

What the model leaves out on purpose, and what SimuLancer's format can't express yet, with what the model does instead. Back to [the home page](../README.md).

## Left out on purpose

- **Customers who switch.** A customer who finds the ATMs out of cash, or gives up at an ATM, leaves; in a real branch some would take a ticket for a teller instead. Customers don't change lines either.
- **Several services in one visit.** Each customer comes for one service. A deposit and a bill payment in one visit is one longer service, inside the spread of the observed times.
- **Advisors' calendars.** Appointments arrive at their booked times, but the advisors don't keep slots free for them: a booked customer who arrives while both advisors are in a session waits. Advisors' lunch breaks and the paperwork after each session aren't modeled.
- **No-shows and late cancellations.** Everyone with an appointment comes, within 10 minutes of the booked time.
- **Refilling the ATMs before they run out.** The cash company comes only once the machines are empty.
- **Different days.** Every weekday is the same; Mondays and Fridays are often busier in real branches. Give each day its own source with its own schedule to model that.
- **Costs.** Staff wages and the cost of a customer's wait aren't in the model; see Costs in SimuLancer's documentation to add them.

## Gaps in the format

Things the issue behind this template asked for that SimuLancer can't express yet, and the closest honest version used instead:

- **A preferential teller who calls from the common line.** In SimuLancer a line feeds one server, and a server needs a fixed set of resources, so two servers can't share a line, and a server can't take "a common teller or the preferential teller". The preferential counter decides at the ticket instead: [the call display](model:servers.display) sends a regular customer there only when the counter is free. A customer already waiting in the common line doesn't move over when the counter frees up. [Results and how to read them](results-and-how-to-read-them.md#what-the-approximation-costs) measures what that costs: the counter is free while someone waits in the common line about 3% of opening hours.
- **A payday peak.** Schedules and arrivals by time of day repeat every week; nothing varies with the day of the month. A payday week is a [decision](model:decisions.week) instead, with 40% more customers at every hour, to compare with an ordinary week.
- **Each ATM with its own cash.** A failure that counts parts counts them for the whole server, all slots together, so [the ATMs](model:servers.atms) run out and are refilled together, as if their cash were one pool. One server and one line per machine would give each its own cash, but the door would send customers to a machine's line as they come in, even to one that's empty, since routing can't see that a machine is down.
- **Lunch plans with any number of tellers.** Capacity by time of day is the natural way to write a lunch plan, but the number of tellers is a decision, and both would set the same value. Lunch breaks are parts that hold a teller for an hour instead (see [How it's modeled](how-its-modeled.md#lunch-breaks)), so each plan is four teller-hours of lunch whatever the number of tellers. A lunch break is a part, so it's counted with the customers in the model's totals; it leaves through its own sink, [back_to_work](model:sinks.back_to_work), so the exit's results are customers only.
- **Finishing the work in hand with appointments from a file.** A source that replays arrival times has no schedule, so it's never off shift, and servers that follow a schedule with `finish_work` would keep waiting for its next arrival all night. The advisors don't use `finish_work`; they work until 18:00 instead, late enough that nobody is still waiting or being seen when they stop. That also keeps them clear of [#298](https://github.com/castle-suite/SimuLancer/issues/298), where a resource still busy when its shift ends counts as busy all night.
- **Service levels by service and by group in one line.** A line's *within target wait* covers everyone it served. Waits by service are reported (*waiting time of* each part type), and the model's own measures give preferential customers' waits, but a share within target for one service or one group isn't available.
- **Routes by type and by condition at once.** The validation can't tell that a route `when: "type == loan"` only takes loans, so the kiosk sends customers by type (`by_type`) and a second step, the call display, decides by condition.
