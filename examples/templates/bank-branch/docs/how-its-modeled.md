# How it's modeled

Each part of the branch, the model objects behind it, and why it's built that way. Back to [the home page](../README.md).

## Customers and services

Customers are part types, one per service: [withdrawal](model:entities.withdrawal), [deposit](model:entities.deposit), [bill payment](model:entities.bill_payment), [account opening](model:entities.account_opening) and [loan](model:entities.loan). The model calls what flows "customers" (`parts: { one: customer, many: customers }`), so the pages and results say customers, not parts.

Whether a customer is preferential (a senior, a pregnant woman, a person with a disability) isn't a service, so it's an attribute, [priority](model:attributes.priority): 1 for preferential customers, 0 for the others. [The door](model:sources.door) draws it for each customer as they come in: 12% are preferential. A second attribute, [ticket](model:attributes.ticket), keeps the time a customer joined a line, to measure waits by group.

## Opening hours and the staff day

- **The doors** are open from 10:00 to 16:00, Monday to Friday ([doors_open](model:schedules.doors_open)). Nobody comes in outside those hours.
- **Tellers and the kiosk** work from 09:45 to 16:00 ([staff_hours](model:schedules.staff_hours)), with `finish_work: true`: after 16:00 they keep serving until everyone inside has been served, and the results report that time as overtime.
- **Advisors** work from 09:45 to 18:00 ([advisor_hours](model:schedules.advisor_hours)): the last two hours are for paperwork after the doors close. They don't use `finish_work`, for a reason given on [Not modeled](not-modeled.md#gaps-in-the-format).

Arrivals at [the door](model:sources.door) change during the day: 40 an hour from 10:00 to 12:00, 70 from 12:00 to 14:00 (lunchtime), 45 from 14:00 to 16:00. That's 310 a day.

## The lobby and the ATMs

[The door](model:sources.door) sends 70% of withdrawals to [the ATM line](model:queues.atm_line) and everyone else to [the entrance](model:queues.entrance), where they take a ticket at [the kiosk](model:servers.kiosk) (10 to 25 seconds). Both lines have a limit (12 people at the ATMs, 5 at the kiosk): a customer who finds one full turns around and leaves, which [the door](model:sources.door) counts as *lost*.

[The ATMs](model:servers.atms) are one server with a slot per machine (3). A withdrawal takes about 1.5 minutes. The machines run out of cash: their failure, `out_of_cash`, counts parts (`counts: parts`), so after 300 withdrawals (cash for about 100 per machine) they stop until the cash company comes, 1 to 4 hours later. Customers waiting at an ATM that's out of cash give up after 10 minutes on average ([patience](model:queues.atm_line)).

SimuLancer counts the withdrawals for the whole server, not per slot, so the three machines run out together, as if their cash were one pool. That's the closest honest version of separate machines with their own cash: see [Not modeled](not-modeled.md#gaps-in-the-format).

## The call display and the preferential counter

After the kiosk, teller customers go to [the call display](model:servers.display), a step that takes no time and decides which line the ticket joins:

- With the preferential counter on ([pref_on](model:variables.pref_on) = 1), preferential customers go to [the preferential line](model:queues.pref_line), and so does a regular customer when nobody is at the preferential counter, waiting or being served. Everyone else joins [the common line](model:queues.teller_line).
- With it off (`pref_on` = 0), everyone joins the common line, where preferential customers go first (`order: { highest: priority }`).

To know whether anybody is at the preferential counter, the model keeps a count in a variable, [at_pref](model:variables.at_pref). [pref_ticket](model:servers.pref_ticket), another step that takes no time, adds one for each customer sent to the counter, and [the preferential counter](model:servers.preferential) takes one off as it finishes each customer. The display's route reads it: `pref_on == 1 and (priority == 1 or at_pref == 0)`. This is how a ticket system works: the preferential counter's teller calls the next ticket when they're free. The one thing the model can't do is send a customer who is already waiting in the common line to the preferential counter when it frees up; [Not modeled](not-modeled.md#gaps-in-the-format) says why, and [Results and how to read them](results-and-how-to-read-them.md#what-the-approximation-costs) measures what it costs.

Nobody gives up in the preferential line: a customer who gave up would leave without passing the counter, and the count would stay one too high. The preferential line puts preferential customers first too, so a regular customer called there never holds back a preferential one who arrives later, except for the one being served: nobody is interrupted.

## Tellers

[The tellers' counters](model:servers.tellers) are a server with 5 slots, one per counter. Each customer also needs a [teller](model:resources.teller) (3 on duty), so only as many counters are open as there are tellers. A service takes the time of its kind: the server's `process_time` has one distribution per service, each read from a column of `data/teller_times.csv` (see [Data and assumptions](data-and-assumptions.md)). The preferential counter uses the same times, and has a teller of its own: its one slot.

Customers waiting for a teller give up after 20 minutes on average, each with their own patience (exponential). Those who give up are counted in the line's *gave up*.

## Lunch breaks

Each teller takes an hour for lunch, in turns. A lunch break is modeled as a part of its own, [lunch_break](model:entities.lunch_break): [the lunch bell](model:sources.lunch_bell) sends one every hour while [the lunch rota](model:schedules.lunch_rota) is on (from 11:00 to 15:00: at 11:00, 12:00, 13:00 and 14:00), and [the break room](model:servers.break_room) holds a teller for an hour with each. The teller resource serves the break room first (`order: [break_room, tellers]`), so a teller leaves for lunch as soon as they finish the customer in hand, and comes back an hour later.

Why not change the number of tellers by time of day (capacity by time)? Because the number of tellers is a decision. A decision sets one number; a lunch plan written as capacity by time would set the whole plan and overwrite it. Lunch breaks that take a teller away work with any number of tellers. Four lunch hours are one for each of the four tellers of the default setup: the three at the common counters and the preferential teller, whose counter stays open while a common teller covers the gap. With another number of tellers, the plan still has four lunch hours.

## Account advisors

[The advisors' desks](model:servers.advisors) (3 desks, 2 [advisors](model:resources.advisor) on duty) see two kinds of customers:

- **Customers with an appointment** come from [the appointments source](model:sources.appointments), which replays the arrival times in `data/appointments.csv`: four booked slots a day for four weeks, each customer arriving a few minutes early or late. They wait in [their own line](model:queues.appointment_line), which the desks take from first (`input: { rule: priority, order: [appointment_line, advisor_line] }`).
- **Walk-ins** (account openings and loans without an appointment) come through the kiosk to [the advisors' line](model:queues.advisor_line). They give up after 45 minutes on average.

An advisor's session takes 25 minutes on average for an account opening and 33 for a loan, from `data/advisor_times.csv`.

## Service levels and results by group

Each line has a target wait (`target_wait`), and reports *within target wait*: the share of the customers it served who waited at most that long. Customers who gave up aren't in that share; they're in *gave up*.

| Line | Who waits there | Target |
|---|---|---|
| [ATM line](model:queues.atm_line) | withdrawals at the ATMs | 3 min |
| [Common line](model:queues.teller_line) | withdrawals, deposits, bill payments | 5 min |
| [Preferential line](model:queues.pref_line) | preferential customers, and others called to that counter | 5 min |
| [Advisors' line](model:queues.advisor_line) | walk-ins for an account or a loan | 20 min |
| [Appointments' line](model:queues.appointment_line) | customers with an appointment | 5 min |

Every line also reports the waiting time of each service. For waits by group, the model has its own measures: [wait_preferential](model:measures.wait_preferential) records `now - ticket` for each preferential customer leaving the preferential line (the moment a teller calls them), [wait_preferential_common](model:measures.wait_preferential_common) the same in the common line, and [wait_others_at_counter](model:measures.wait_others_at_counter) for regular customers at the preferential counter. [pref_free_line_waiting](model:measures.pref_free_line_waiting) follows how often the preferential counter is free while people wait in the common line.

## The experiment

100 replications of four weeks each, no warm-up: the branch is empty every morning, so each day starts the same way, and the warm-up check in the report agrees. The run takes under half a second. The [results page](results-and-how-to-read-them.md) explains what to read first.
