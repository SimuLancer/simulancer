# Try this

Each decision on the Simulation page, what it changes in the model, and what it teaches. The numbers come from the template's runs (30 replications of four weeks each); the base is 4 doctors by day, 3 by night, 12 beds and no fast track. They're illustrative, like the inputs.

## Doctors on each shift

[Doctors on duty](model:decisions.doctors) picks the doctor server's capacity for 07:00 to 19:00 and for 19:00 to 07:00, from seven plans. It's a choice rather than two numbers because a decision can't yet change one period of a capacity by time of day (see [Not modeled](not-modeled.md)).

| Doctors (day / night) | Doctor hours a day | Orange within 10 min | Yellow mean wait | Green left | Blue left |
|---|---|---|---|---|---|
| 3 / 2 | 60 | 80.6% | 19.4 min | 34.4% | 65.7% |
| 3 / 3 | 72 | 87.8% | 9.8 min | 17.2% | 55.2% |
| 4 / 2 | 72 | 86.2% | 14.5 min | 23.2% | 40.3% |
| **4 / 3 (base)** | 84 | 93.2% | 5.9 min | 7.0% | 28.5% |
| 5 / 3 | 96 | 94.9% | 4.5 min | 5.3% | 21.2% |
| 4 / 4 | 96 | 96.3% | 3.7 min | 1.3% | 14.0% |
| 5 / 4 | 108 | 97.8% | 2.2 min | 0.5% | 6.5% |

What it teaches:

- **Where the hours go matters as much as how many.** 5/3 and 4/4 cost the same 96 doctor hours a day, but the fourth night doctor does far more: the evening peak, 17:00 to 22:00, falls mostly on the night shift, which starts at 19:00. Matching staff to arrivals by hour is the first thing a real department would look at.
- **A little capacity goes a long way near the limit.** Going from 84 to 72 hours (one doctor less on a shift) more than doubles the green and blue patients who leave. The doctors are busy 74% of the time on average, but much more at the peak, and queues grow fast as busy nears 100%.
- **No plan here reaches every target at once.** Even 5/4, 108 hours, leaves orange just under 98% and 6.5% of blue patients leaving. Each extra doctor buys less than the one before, and the department has to decide which target it can live without.
- **Red patients don't notice:** they wait seconds in every row, because they take a doctor. The interruptions fall on everyone else.

## Beds

[Beds in the department](model:decisions.beds) is the [bed](model:resources.bed) resource's capacity.

| Beds | Occupied | Wait for a bed | Length of stay, sent home | Length of stay, admitted |
|---|---|---|---|---|
| 8 | 92% | 4.4 h | 2.9 h | 9.2 h |
| 10 | 74% | 42 min | 1.7 h | 7.6 h |
| **12 (base)** | 62% | 11 min | 1.5 h | 7.3 h |
| 16 | 47% | 1.5 min | 1.5 h | 7.2 h |

What it teaches:

- **Beds have a cliff.** From 12 to 10 the wait for a bed quadruples; from 10 to 8 it goes from minutes to hours. Occupancy of 74% sounds comfortable, but beds are held for hours at a time, so a few long stays block them for everyone.
- **Fewer beds look good on the doctors' results.** With 8 beds, fewer green and blue patients leave (4.4% and 23.4%, against 7.0% and 28.5%), because patients waiting for a bed aren't back for their review yet, and the doctors see new patients meanwhile. A results list with only times to doctor would call that an improvement. Always read the bed wait and the length of stay too.

## Fast track

[Fast track](model:decisions.fast_track) sets the variable `fast_track` to 1, so streaming sends green and blue patients to [the fast track's line](model:queues.fast_track_line) and its 2 clinicians by day, 1 by night (36 hours a day).

| | Clinician hours a day | Orange within 10 min | Yellow mean wait | Green and blue left |
|---|---|---|---|---|
| Base, no fast track | 84 | 93.2% | 5.9 min | 7.0% and 28.5% |
| Fast track open | 120 | 97.3% | 2.3 min | 0.7% |
| Fast track, 3 / 2 doctors | 96 | 87.9% | 12.4 min | 0.6% |
| No fast track, 4 / 4 doctors | 96 | 96.3% | 3.7 min | 1.3% and 14.0% |

What it teaches:

- **Opening a fast track adds staff.** Everything improves, but compare at the same hours: a fast track paid for with a doctor from each shift (3/2, 96 hours) protects green and blue patients (99.6% seen within 120 minutes, almost nobody leaves) but leaves orange at 88% and yellow waiting twice as long as the base. The same 96 hours as a fourth night doctor serve the urgent patients better and the minor ones worse.
- **Pooling against separating.** One pool of doctors is used more fully: a doctor is never idle while anyone waits. A separate fast track is idle at times when the main area is full, but it guarantees the minor patients a clinician, however busy the main area is. Which is better depends on what the department values: the urgent targets, or the patients who leave.
- **Reading the results:** with the fast track open, the green and blue lines are empty and their results show nothing; read *Fast track, seen within 120 minutes* and *Fast track, left without being seen* instead. With it closed, it's the other way round ([why](not-modeled.md)).

## Wait for a ward bed

[Wait for a ward bed](model:decisions.ward_admissions) replaces the waits from `data/ward_bed_wait.csv` (mean about 4.7 h) with a faster ward: lognormal, mean 2.5 h.

| | Beds held by boarders | Wait for a bed | Length of stay, admitted |
|---|---|---|---|
| As in the data | 2.8 | 11 min | 7.3 h |
| Faster ward admissions | 1.5 | 4.2 min | 5.0 h |
| Faster, with only 10 beds | 1.5 | 12.7 min | 5.0 h |

What it teaches:

- **The ED's beds depend on the ward.** Admitting faster frees about 1.3 beds on average, and with only 10 beds the department does as well as with 12 today. Two beds' worth of capacity come from outside the ED, without hiring anyone in it.
- **The doctors' results don't move:** boarding holds beds, not doctors. Crowding from boarding shows in the wait for a bed and the length of stay, which is why both are on the results list.

## Going further

- **Change the arrivals** in the [walk-ins](model:sources.walk_ins) source by hour, to see when the peak has to be staffed.
- **Make the night doctors' shift start earlier,** with periods like `"07:00-17:00": 4, "17:00-07:00": 4` in the [doctors](model:servers.doctor)' capacity, so the evening peak has the extra doctor. The choices of the doctors decision name the periods, so change them in `project.yaml` too.
- **Change the shares in `data/priorities.csv`:** more patients needing tests means more beds held, and more reviews for the doctors.

What the model can't do yet is on [Not modeled](not-modeled.md).
