# Data and assumptions

**Every number in this template is illustrative.** None comes from a real hospital: they were chosen to be plausible for a mid-sized department seeing about 155 patients a day, and to make the trade-offs visible. Before using the model for a real department, replace each with that department's own data, as the last section says.

## Files in `data/`

### By priority

`data/priorities.csv` is read as the table [priorities](model:tables.priorities), by the `priority` attribute: each patient finds their row by their priority.

| priority | workup | admit | transfer |
|---|---|---|---|
| 1 red | 0.90 | 0.70 | 0.15 |
| 2 orange | 0.80 | 0.45 | 0.08 |
| 3 yellow | 0.55 | 0.25 | 0.03 |
| 4 green | 0.15 | 0.08 | 0.01 |
| 5 blue | 0.05 | 0.02 | 0.00 |

- **workup** is the share who need a bed and tests after the first consultation (the doctor's or the fast track's). The others go home.
- **admit** and **transfer** are shares of the patients reviewed after their tests. Those who are neither go home.
- In the model, the doctor draws `outcome` and `disposition` (uniform between 0 and 1) and routes on them: `outcome < priorities.workup` sends a patient to a bed. Changing the file changes the routing without touching the model.

With the arrival mix below, about 35% of patients get a bed, about 9% are admitted and about 1.4% are transferred.

### The wait for a ward bed

`data/ward_bed_wait.csv` has 240 waits, in hours, between an admission decision and the ward taking the patient. [Boarding](model:servers.boarding) draws from them with `empirical(...)`: any value between the smallest and the largest, with the data's shape. The file was generated for this template (lognormal, mean about 5 h): half the waits are under 4 h, and a few go past 20 h, which is the long tail real ward-bed waits have.

A real department would export this from its bed-management system: one row per admission, the time from the decision to admit to leaving the ED.

## Arrivals

| | Per day | Busiest | Quietest |
|---|---|---|---|
| Walk-ins | about 130 | 9.5 an hour, 19:00 to 20:00 | 1.5 an hour, 03:00 to 06:00 |
| Ambulances | about 25 | 1.3 an hour, 12:00 to 18:00 | 0.6 an hour, 00:00 to 07:00 |

The hourly rates are in the [walk-ins](model:sources.walk_ins) and [ambulances](model:sources.ambulances) sources (`arrivals_per_hour`), the same every day of the week. Within an hour, arrivals are random.

## Triage mix

| Priority | Manchester name | Target to doctor | Walk-ins | Ambulances |
|---|---|---|---|---|
| 1 red | Immediate | 0 min | 0.5% | 6% |
| 2 orange | Very urgent | 10 min | 6% | 24% |
| 3 yellow | Urgent | 60 min | 30% | 50% |
| 4 green | Standard | 120 min | 55% | 18% |
| 5 blue | Not urgent | 240 min | 8.5% | 2% |

Ambulance patients are sicker on average, so each arrival mode has its own mix. The targets are the Manchester triage system's maximum times to the first medical contact; the model measures them from the end of triage.

## Times

| Step | Time | Distribution |
|---|---|---|
| Triage | 3 to 10 min, 5 most often | triangular |
| Ambulance handover | 5 to 20 min, 10 most often | triangular |
| Doctor's consultation (first or review) | mean 18 min, sd 10 min | lognormal |
| Fast track consultation | mean 15 min, sd 8 min | lognormal |
| Settling in a bed, first treatment | mean 20 min, sd 10 min | lognormal |
| Lab, sample to result | mean 55 min, sd 20 min | lognormal |
| Imaging, exam and report | mean 25 min, sd 10 min | lognormal |
| Discharge | 5 to 15 min | uniform |
| Transfer, acceptance and transport | 1 to 4 h | uniform |
| Wait for a ward bed | from `data/ward_bed_wait.csv` | empirical |

Lognormal suits service times in health care: never negative, most of them short, a few much longer.

## Patience

| Line | Mean patience | sd |
|---|---|---|
| Red | none: red patients don't leave | |
| Orange | 10 h | 4 h |
| Yellow | 6 h | 3 h |
| Green | 3 h | 1.5 h |
| Blue | 2.5 h | 1.5 h |

Patience is hard to observe: only those who leave show theirs. Real studies estimate it from the waits of the patients who left and of those who stayed. Here it falls with the urgency, as it does in published studies of patients who leave without being seen.

## Staff and beds

| | 07:00 to 19:00 | 19:00 to 07:00 |
|---|---|---|
| Doctors | 4 | 3 |
| Nurses (triage, beds, discharge) | 5 | 4 |
| Fast track clinicians, when it's open | 2 (10:00 to 22:00) | 1 (22:00 to 10:00) |

12 beds, 2 triage rooms, 2 imaging rooms. Staff are the same every day of the week, in two 12-hour shifts that cover the 24 hours: 84 doctor hours a day, and 36 more with the fast track open.

## Assumptions worth checking

- **One consultation time for everyone.** A red patient takes longer than a blue one, and a review is quicker than a first consultation; the model uses one distribution for both. See [Not modeled](not-modeled.md).
- **Doctors stay on the floor.** They don't go to the wards, take breaks or hand over between shifts.
- **The ward is outside the model.** Its crowding reaches the ED only through the waits in `data/ward_bed_wait.csv`, which don't depend on how many patients the ED admits.

## With real data

1. **Arrivals:** a year of registration times, counted by hour of the day (and by day of the week, if they differ much). One source per arrival mode.
2. **Triage mix:** the share of each priority, by arrival mode, from the triage records.
3. **Times:** from timestamps in the electronic record: triage start and end, first doctor contact, test requests and results, decision and departure. `simulancer fit` suggests a distribution for each column.
4. **The table:** the shares of workup, admission and transfer by priority, from the same records.
5. **Ward bed waits:** replace `data/ward_bed_wait.csv`, keeping the column `hours`.
6. **Check it:** compare the model's waits and lengths of stay with the real ones over the same months before trying changes.

The results of these numbers are in [Results and how to read them](results.md).
