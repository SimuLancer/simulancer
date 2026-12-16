# Bank branch

A bank branch on weekdays, open from 10:00 to 16:00. About 310 customers come in each day for five services: withdrawals, deposits, bill payments, account openings and loans. Most withdrawals are done at the ATMs in the lobby. Everyone else takes a ticket at the kiosk and waits for a teller or an account advisor. Some customers have an appointment with an advisor. Seniors, pregnant women and people with disabilities are served first.

The question this project answers: **how many tellers does the branch need, and is a dedicated preferential teller worth it?** Along the way it shows when the tellers should take their lunch, what a payday week does to the lines, and how much the ATMs running out of cash costs.

```
door ─┬─> ATM line ──> ATMs ──> exit
      └─> kiosk ─┬─> call display ─┬─> common line ──> tellers ──> exit
                 │                 └─> preferential line ──> preferential counter ──> exit
                 └─> advisors' line (walk-ins) ───┐
appointments (from a file) ──> appointments' line ┴─> advisors ──> exit
```

## What's in it

- **Five services,** each with its own service times, read from a file of observed times in `data/`.
- **A preferential counter** with a teller of its own, who serves other customers when the counter is free. Without it, preferential customers go first in the common line.
- **Account advisors** who see customers with an appointment (arrival times from `data/appointments.csv`) before walk-ins.
- **ATMs** that run out of cash after a number of withdrawals and are closed until the cash company refills them.
- **Opening hours** with staff who start before the doors open and serve everyone still inside after closing; **lunch breaks** taken in turns.
- **Service-level targets:** 5 minutes for a teller, 20 minutes for an advisor (walk-ins), 5 minutes past the appointment, 3 minutes at the ATMs.

## The answer, in short

With the default setup (three tellers at the common counters, one at the preferential counter), 95% of customers reach a teller within 5 minutes and preferential customers wait about 1.7 minutes. Moving the preferential teller to the common counters, with preferential customers first in the one line, does better for everyone: 99% within 5 minutes, and preferential customers wait about 0.2 minutes. Lunch breaks taken outside the 12:00 to 14:00 peak matter about as much as a fourth teller. [Results and how to read them](docs/results-and-how-to-read-them.md) has the numbers.

## The pages

- [How it's modeled](docs/how-its-modeled.md): each part of the branch and the model objects behind it.
- [Data and assumptions](docs/data-and-assumptions.md): where each number comes from, and the files in `data/`.
- [Results and how to read them](docs/results-and-how-to-read-them.md): the default run and the comparisons behind the answer.
- [Try this](docs/try-this.md): experiments to run on the Simulation page.
- [Not modeled](docs/not-modeled.md): what the model leaves out, and what the format can't express yet.
