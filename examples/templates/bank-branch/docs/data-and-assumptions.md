# Data and assumptions

Every number in the model, where it comes from, and the files in `data/`. **All of them are illustrative:** they're made up to be plausible for a small branch, not taken from any real bank. The files in `data/` were generated to look like what a branch would collect. Replace them with your own and the rest of the model works as it is. Back to [the home page](../README.md).

## The files in `data/`

| File | What it holds | Read by |
|---|---|---|
| `teller_times.csv` | 150 observed service times per service, in minutes, one column each: `withdrawal`, `deposit`, `bill_payment` | [the tellers](model:servers.tellers) and [the preferential counter](model:servers.preferential) |
| `advisor_times.csv` | 80 observed session times per service, in minutes: `account_opening`, `loan` | [the advisors](model:servers.advisors) |
| `appointments.csv` | the four weeks of appointments: day, booked time, minutes late (negative: early) and the arrival time in minutes from Monday 00:00 of week 1 | [the appointments source](model:sources.appointments) |

The service times are used with `empirical(file: data/teller_times.csv, column: withdrawal, unit: min)`: each draw falls between two observed values, so the model never draws a time shorter or longer than the data. If you'd rather smooth them, **Fit from data…** on the Modeling page suggests a distribution for each column. What the files hold:

| Service | Mean | Spread (sd) | Shortest | Longest |
|---|---|---|---|---|
| Withdrawal at a teller | 2.3 min | 1.0 min | 0.7 min | 9.3 min |
| Deposit | 3.3 min | 1.8 min | 1.1 min | 14.3 min |
| Bill payment | 2.9 min | 1.5 min | 0.8 min | 10.1 min |
| Account opening | 25.2 min | 8.4 min | 11.8 min | 58.4 min |
| Loan | 33.4 min | 10.7 min | 16.2 min | 59.8 min |

`appointments.csv` has 80 appointments, four a day on the 20 weekdays of the run, booked on the hour or half hour between 10:00 and 15:30. Customers arrive 2.4 minutes early on average, from 10 minutes early to 10 minutes late. The source reads only the `arrival_minute` column; the others are there for people. Every replication sees the same appointments, which the report says next to the results: the confidence intervals cover everything else.

## Arrivals

- **310 customers a day** through the door: 40 an hour from 10:00 to 12:00, 70 from 12:00 to 14:00, 45 from 14:00 to 16:00, at random (a Poisson process within each period).
- **The mix of services:** withdrawals 35%, deposits 21.5%, bill payments 40%, account openings 1.5%, loans 2%. A real branch would take this from a month of kiosk tickets.
- **70% of withdrawals** are done at an ATM; the rest (large amounts, no card) go to a teller.
- **12% of customers are preferential.** The share is the same for every service.
- **4 appointments a day** with the advisors, from the file: 40% account openings and 60% loans, drawn for each appointment.
- **A payday week** brings 40% more customers at every hour: 56, 98 and 63 an hour. This is a [decision](model:decisions.week), not a calendar: see [Not modeled](not-modeled.md#gaps-in-the-format).

## People and equipment

| | Default | Notes |
|---|---|---|
| Tellers at the common counters | 3 | 5 counters; a [decision](model:decisions.tellers), from 2 to 5 |
| Preferential teller | 1 | a [decision](model:decisions.preferential_teller): on or off |
| Account advisors | 2 | 3 desks |
| ATMs | 3 | a [decision](model:decisions.atms): 2, 3 or 4 |
| Kiosk | 1 | 10 to 25 s per ticket |

## Behavior

- **Giving up:** customers waiting for a teller leave after 20 minutes on average, walk-ins waiting for an advisor after 45, ATM users after 10. Each customer draws their own patience (exponential). Customers with an appointment, and anyone at the preferential counter, don't give up.
- **Full lines:** 5 people can wait at the kiosk and 12 at the ATMs; a customer who finds either full leaves at once. The common line has room for 15 and the advisors' line for 7; when one is full, the kiosk stops giving tickets until there's room.
- **ATM cash:** each machine holds cash for about 100 withdrawals, so the three run out after 300 withdrawals between them. A refill takes 1 to 4 hours (uniform), the time for the cash company to come. These numbers set how often the ATMs are down; a real branch has them in its ATM logs.
- **Lunch:** an hour per teller, one teller away at a time from 11:00 to 15:00 by default. The [lunch decision](model:decisions.lunch) offers two other plans.
- **Overtime:** tellers serve everyone still inside after 16:00.

## Service-level targets

| Service | Target |
|---|---|
| Teller (withdrawal, deposit, bill payment), common line or preferential counter | 5 minutes |
| Account advisor, walk-in | 20 minutes |
| Account advisor, appointment | 5 minutes after arriving |
| ATM | 3 minutes |

Targets like these are often in a bank's service charter or set by local rules on waiting times; set your own in each line's *Target wait*.
