# Try this

Experiments to run on the Simulation page, each with what to look for. The numbers quoted come from this template's runs (100 replications of four weeks); [Results and how to read them](results-and-how-to-read-them.md) has the tables. Back to [the home page](../README.md).

## On the Simulation page

1. **Same staff, two policies.** Set [Tellers on duty](model:decisions.tellers) to 4 and [Preferential counter](model:decisions.preferential_teller) to off, and compare with the default (3 tellers and the counter on). Both have four tellers. Watch *Served by a teller within 5 minutes* and the two preferential waits: one line with priority wins on both.
2. **Lunch around the peak.** Change [Tellers' lunch breaks](model:decisions.lunch) to *before and after the lunchtime peak*. The share within 5 minutes goes from about 95% to 99% with no one hired. Then try *two at a time, 12:00 to 14:00* to see the opposite.
3. **A payday week.** Set [Week](model:decisions.week) to payday, then find the fewest tellers that keep 95% within 5 minutes. The page can also try every combination of two decisions, such as tellers and the lunch plan.
4. **Fewer ATMs.** Set [ATMs in the lobby](model:decisions.atms) to 2 and watch *ATMs out of cash* and *Gave up at the ATMs*: two machines hold less cash, so they're empty more often.
5. **Two tellers and a preferential counter.** The common line falls to about 63% within 5 minutes and a quarter of its customers give up. The preferential counter, with its own line, doesn't notice.

## On the Modeling page

- **Your own service times.** Replace `data/teller_times.csv` in the **Data** tab with your branch's ticket log, one column per service, in minutes. Or open a teller's process time and use **Fit from data…** to see which distribution fits each column.
- **Your appointment book.** `data/appointments.csv` has one row per appointment; the model reads only `arrival_minute`, counted from Monday 00:00 of the first week. Add rows to book more, or try eight a day and watch the walk-ins' wait.
- **Patience.** The common line's customers give up after 20 minutes on average ([teller_line](model:queues.teller_line)). Halve it and the service level rises while more customers leave: the reason to read *gave up* next to every service level.
- **Refill sooner.** The ATMs' `out_of_cash` failure has a downtime of 1 to 4 hours ([atms](model:servers.atms)). A cash company that comes within an hour cuts the giving up at the ATMs; compare the two runs.
- **Who goes first at the counter.** The preferential line puts preferential customers first ([pref_line](model:queues.pref_line)); set its order to *first in* and see how much of the preferential customers' wait was the priority.
- **Another share of preferential customers.** The door sets [priority](model:attributes.priority) with `discrete(1: 12%, 0: 88%)`. At 25%, the dedicated counter gets busier and its case changes.

## Questions to ask of your own branch

- How long is the peak, and does the lunch plan avoid it?
- Is the preferential counter free while the common line waits? [pref_free_line_waiting](model:measures.pref_free_line_waiting) says how often.
- What does the cash company's response time cost, in customers who leave the ATMs?

What the model can't answer yet is on [Not modeled](not-modeled.md).
