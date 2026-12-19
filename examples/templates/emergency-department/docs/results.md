# Results and how to read them

The numbers on this page come from the template's runs: 30 replications of four weeks each, after a week of warm-up, with the model as it is (4 doctors by day and 3 by night, 12 beds, no fast track). Each is a mean over the replications; ± is the half-width of its 95% interval. They're illustrative: the inputs are ([Data and assumptions](data-and-assumptions.md)).

## Time to doctor, by priority

| Priority | Target | Seen within target | Mean wait | 90th percentile | Left without being seen |
|---|---|---|---|---|---|
| Red | immediate | | 2 s ± 1 s | | none (red patients don't leave) |
| Orange | 10 min | 93.2% ± 0.6 | 3.0 min | 8.6 min | none |
| Yellow | 60 min | 99.7% ± 0.2 | 5.9 min ± 0.2 | 16 min | under 0.1% |
| Green | 120 min | 94.4% ± 0.5 | 28 min ± 1 | 95 min | 7.0% ± 0.5 |
| Blue | 240 min | 98.7% ± 0.3 | 25 min ± 1 | 83 min | 28.5% ± 1.2 |

How to read it:

- **Seen within target** is the share of the patients *seen* who waited at most the target, from each line's `target_wait`. Those who left aren't in it: they're in the last column. Read the two together. Blue looks fine at 98.7%, but more than a quarter of blue patients left before anyone saw them.
- **Waits are from the end of triage.** The Manchester times count to the first medical contact; triage itself takes 5 to 12 minutes more, and a minute or two in the queue for it.
- **Priority works as intended:** the more urgent, the shorter the wait. The doctors always take the most urgent patient waiting, so yellow patients rarely wait long, and green and blue patients absorb the evening peak. That's why they leave: a green patient's wait grows from minutes in the morning to well over an hour at 20:00, longer than many are willing to wait.
- **Orange is the hard target.** Orange patients go first among those who can't take a doctor, but when all four doctors are busy, an orange patient waits for the first to finish, about 18 minutes on average divided among the busy doctors. 10 minutes leaves little room. Only more doctors on duty, or fewer patients for them, moves it (see [Try this](try-this.md)).

## Red patients and preemption

- **Red patients wait about 2 seconds** ([red_to_doctor](model:measures.red_to_doctor)): only when every doctor is already with a red patient, which almost never happens.
- **The doctors were interrupted 36 times in four weeks** (± 3; the doctor's *preempted*). About 60 red patients come in over four weeks, so more than half of them find every doctor busy and take one from someone else.
- **The patients put back by a red one** wait in the red line until a doctor is free: the line reports that apart, as its *wait after preemption*, so its *waiting time* is the red patients' own (about 2 seconds, the same as the measure [red_to_doctor](model:measures.red_to_doctor)).

## Beds and boarding

- **Beds are 62% occupied** (± 0.8), and seen patients who need a bed wait 11 minutes for one on average (90th percentile 28 minutes). About a third of all patients get a bed.
- **About 2.8 beds** ([boarders](model:measures.boarders)), nearly a quarter of the department's 12, are held on average by admitted patients waiting for a ward bed. That's the ward's crowding showing in the ED: those beds aren't free for new patients, though nothing in the ED is wrong.
- **Occupancy is a mean over the day and night.** Beds fill in the evening, when arrivals peak, and empty overnight, which is when waits for a bed build up and clear.

## Length of stay

| Way out | Patients a day | Mean length of stay |
|---|---|---|
| Home | 130 | 1.5 h |
| Ward | 14 (9%) | 7.3 h |
| Another hospital | 2 (1.4%) | 5.0 h |
| Left without being seen | about 9 (5.6%) | |

- **Length of stay** is from the door to leaving the department (the sink's *time in system*). Most patients sent home never get a bed: seen, discharged, gone in about an hour and a half.
- **Admitted patients stay 7.3 hours**, and about 4.7 of them are the wait for a ward bed. The ED part of their stay is under 3 hours.
- **Ambulance patients** stay longer when sent home (1.7 h against 1.5 h for walk-ins): more of them need tests.

## Staff

- **Doctors are busy 74% of their time** (± 0.4), with first consultations and reviews after the tests. Busy is a share of the doctors on duty at each moment, so the third night doctor isn't counted as idle by day.
- **Nurses are busy 53%** at triage, handovers, treatment and discharges. The model doesn't count the time they spend with patients in beds (see [Not modeled](not-modeled.md)), so this is lower than a real nurse's day.
- **Imaging rooms are busy 20%,** and patients wait under a minute for them: imaging isn't a constraint here.

## The checks

- **Replications:** with 30, every key result in the report's replications check is within ± 5% (transfers, the rarest way out, needed about 29).
- **Warm-up:** the report's warm-up check finds the department full after about 7 hours; the week of warm-up is plenty.
- A run takes well under a second on a laptop, so trying decisions is quick: see [Try this](try-this.md).
