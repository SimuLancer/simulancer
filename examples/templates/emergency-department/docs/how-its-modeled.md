# How it's modeled

The model follows a patient from the door to the way out, object by object. The numbers here are the model's settings; [Data and assumptions](data-and-assumptions.md) says where they come from.

```
 walk_ins ─ reception ─> triage ───┐              ┌─ wait_red ────────┐
                                   ├─> streaming ─┼─ wait_orange ─────┤
 ambulances ─ bay ─> handover ─────┘              ├─ wait_yellow ─────┼─> doctor ─┬─> discharge ─> home
                                                  ├─ wait_green ──────┤           ├─> boarding ──> ward
                                                  ├─ wait_blue ───────┘           └─> transfer ──> other_hospital
                                                  └─ fast_track_line ─> fast_track ─> discharge

 doctor, fast_track ─ wait_bed ─> treatment ─> lab ─> imaging ─> lab_back, imaging_back ─> doctor
```

## Arriving

- **[Walk-ins](model:sources.walk_ins)** come in at a rate that changes every hour: 1.5 an hour at 04:00, 7 an hour late in the morning, and the peak, 9.5 an hour, between 19:00 and 20:00. About 130 a day. Between two arrivals the time is random (a Poisson process at each hour's rate).
- **[Ambulances](model:sources.ambulances)** bring about 25 patients a day, fewer at night (0.6 an hour) than in the day (1.2 to 1.3 an hour).
- Walk-ins wait at [reception](model:queues.reception) for triage; ambulance crews wait in the [bay](model:queues.bay) to hand over.

## Triage

- **[Triage](model:servers.triage)** has two rooms and takes a nurse 3 to 10 minutes (triangular, 5 most often). **[Handover](model:servers.handover)** of an ambulance patient takes 5 to 20 minutes. Both need a [nurse](model:resources.nurse), and nurses go to ambulances first, then triage, then the beds, then discharge (the resource's `order`).
- **The priority is drawn at triage.** Triage `sets` the `priority` attribute with a `discrete` draw: 1 red (immediate), 2 orange (very urgent), 3 yellow (urgent), 4 green (standard), 5 blue (not urgent). Walk-ins and ambulance patients have different mixes, which is why there are two triage servers: one formula per server.
- **[Streaming](model:servers.streaming)** is a server that takes no time. It gathers both triage servers' patients and sends each to the line for their priority (`by_condition`). Real departments call this step streaming.

## Waiting for a doctor

- **One line per priority:** [red](model:queues.wait_red), [orange](model:queues.wait_orange), [yellow](model:queues.wait_yellow), [green](model:queues.wait_green) and [blue](model:queues.wait_blue), all to the [doctors](model:servers.doctor). A line per priority is what lets each priority have its own patience, its own target and its own results.
- **The fast track, when it's open,** takes green and blue patients instead, in [its own line](model:queues.fast_track_line). Streaming checks the variable `fast_track` (0 closed, 1 open): `priority >= 4 and fast_track == 1` goes to the fast track. The [Fast track](model:decisions.fast_track) decision sets the variable.
- **The doctors take the most urgent patient first:** their input rule is `{ rule: lowest, by: priority }`, which compares the patients at the front of every line coming in, the new patients and those back from tests. Ties go to whoever got there first.
- **Red patients take a doctor.** The red line has `preempts: true`: when a red patient arrives and every doctor is busy, the doctor seeing the least urgent patient (the one started last, among equals) leaves them for the red one. The patient put back waits at the front of the line, behind the red one, and later carries on where they stopped (`on_preempt: resume`).
- **Patience:** a patient in the orange, yellow, green or blue line draws how long they'll wait as they join it, and leaves without being seen if no one has called them by then. Means of 10 h for orange, 6 h for yellow, 3 h for green and 2.5 h for blue (lognormal). The fast track's line uses green's. Red patients don't leave, and the format doesn't allow patience on a line that preempts anyway.
- **Targets** are the Manchester times to the doctor, as each line's `target_wait`: 10 minutes for orange, 60 for yellow, 120 for green and 240 for blue. The fast track's line has 120 minutes, green's, for green and blue alike. Red is immediate, measured by [a measure](model:measures.red_to_doctor) instead (below).

## The doctors and the fast track

- **[Doctors](model:servers.doctor)** are the server's slots, by time of day: 4 from 07:00 to 19:00 and 3 from 19:00 to 07:00. They're slots, not a [resource](model:resources.nurse) like the nurses, because preemption takes a server's slot. When the night shift starts, a doctor seeing a patient finishes first.
- **A consultation** takes 18 minutes on average (lognormal, standard deviation 10 minutes), whether it's the first one or the review after the tests.
- **After the first one,** the doctor decides whether the patient needs a bed and tests: a share by priority, from the table [priorities](data-and-assumptions.md#by-priority). Those who don't are discharged.
- **The [fast track](model:servers.fast_track)** is closed in the base model. Open, it sees green and blue patients: 2 clinicians from 10:00 to 22:00 and 1 at night, 15 minutes per patient on average. The few who turn out to need tests go to the main area's beds and come back to the doctors for their review.

## Beds, treatment and tests

- **A bed is held from treatment to leaving.** [Treatment](model:servers.treatment) `takes` a [bed](model:resources.bed) (12 in all) with a nurse: the patient is settled, bloods are taken and treatment starts (20 minutes on average). The bed goes with the patient through the lab, imaging and the doctor's review, and comes back when [discharge](model:servers.discharge), [boarding](model:servers.boarding) or [transfer](model:servers.transfer) is done (`gives_back`).
- **Waiting for a bed:** when all beds are taken, seen patients wait in [the line for a bed](model:queues.wait_bed), most urgent first.
- **Tests:** treatment draws which tests a patient needs: blood tests only (55%), blood tests and imaging (25%), or imaging only (20%). The [lab](model:servers.lab) runs as many samples as come in, 55 minutes from sample to result on average. [Imaging](model:servers.imaging) has two rooms, 25 minutes per patient for the exam and the report.
- **The loop:** results come back to the doctors ([from the lab](model:queues.lab_back), [from imaging](model:queues.imaging_back)), who review the patient in the same priority order as new patients. 15% of the patients reviewed for the first time need the tests again, and go [back to the lab](model:queues.repeat_tests) (a second troponin, say), then back to the doctor.

## Leaving

- **After the review** the doctor decides, with a draw against the [priorities](data-and-assumptions.md#by-priority) table: admitted, transferred or home.
- **[Discharge](model:servers.discharge)** takes a nurse 5 to 15 minutes (prescriptions, instructions) and frees the bed. Everyone going home leaves this way, also those sent home after the first consultation, who have no bed to give back.
- **[Boarding](model:servers.boarding):** an admitted patient waits in their ED bed until a ward bed is free. The wait is drawn from the data file `data/ward_bed_wait.csv`. Only then is the ED bed given back. This is where the ward's crowding reaches the ED.
- **[Transfer](model:servers.transfer):** the other hospital has to accept and transport has to come, 1 to 4 hours. The patient keeps the bed meanwhile.
- **Three sinks** tell the ways out apart: [home](model:sinks.home), [ward](model:sinks.ward) and [another hospital](model:sinks.other_hospital). Each reports its own length of stay.

## Measures

- **[red_to_doctor](model:measures.red_to_doctor)** is the time red patients spend in the red line. The line's own waiting time would mix in the patients a red one put back there, who wait for the next free doctor.
- **[boarders](model:measures.boarders)** is the number of beds held, on average, by admitted patients waiting for a ward bed.

## The run

Thirty replications of four weeks, after a week of warm-up, so every result is a mean over 30 independent four-week periods with a 95% interval. The department runs around the clock, so a week is plenty to fill it from empty.

See [Results and how to read them](results.md) for what comes out.
