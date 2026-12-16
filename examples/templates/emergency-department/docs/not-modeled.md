# Not modeled

What the model leaves out, and why. Some are choices, to keep the model readable; some are things SimuLancer's format can't express yet, written down so nobody mistakes the workaround for the real thing.

## Left out on purpose

- **Days of the week.** Mondays are usually the busiest day in an ED; here every day has the same arrivals. A source per pattern of days, each with a schedule, would add it.
- **Breaks, handovers between shifts, doctors called to the wards.** Doctors and nurses are on the floor for their whole shift.
- **Nurses looking after patients in beds.** A nurse is needed to settle a patient, at triage and at discharge, but not for the hours in between. Nurse-to-bed ratios would need the nurses as a resource held for the whole stay, which would also stop them doing triage.
- **A resuscitation room.** Red patients take a doctor at once, but go to the same beds as everyone else, most urgent first.
- **Specialists.** Consultations with cardiology, surgery or orthopedics are part of the wait for results.
- **The ward.** Its occupancy and discharges decide how long admitted patients wait; the model takes those waits from a file instead, so admitting more doesn't make the wait longer.
- **Patients who come back,** within 72 hours, after leaving without being seen or being sent home.
- **Patients who leave before triage,** or after seeing the doctor against advice.
- **Surges:** a bus crash, a flu season. A scenario with higher `arrivals_per_hour` gives a busier month, but the rates don't change from one week to the next within a run.

## What the format can't express yet

These came up building this template. Each has a workaround in the model, and each is a gap in SimuLancer.

- **A process time that depends on an attribute.** A consultation for a red patient takes longer than one for a blue patient, and a review after tests is quicker than a first consultation. Process times can differ by part type, but the priority is an attribute drawn at triage, and the visit number is another. The model uses one time for every consultation (18 minutes on average).
- **Patience that depends on an attribute.** `patience` can differ by part type, not by attribute. The workaround is one line per priority, each with its own patience: this is also why the doctors take patients from seven lines (five priorities, and the results back from the lab and imaging), and why their input rule compares the priority across lines.
- **Patience on a line that preempts.** A preempting queue can't have `patience`. Red patients never leave in this model, which is fine for them, but it's why red has a line of its own.
- **A part put back by preemption goes to the preempting line.** A patient a red one took the doctor from waits in the red line, so the red line's waiting time mixes in those waits. The measure [red_to_doctor](model:measures.red_to_doctor) counts only red patients (`when: "priority == 1"`).
- **One draw that depends on the part type.** Walk-in and ambulance patients have different triage mixes, and a formula can't pick its distribution by type. The workaround is two triage servers, [triage](model:servers.triage) and [handover](model:servers.handover), each with its own draw, and a [streaming](model:servers.streaming) server that takes no time to bring them back together.
- **Several queues between the same two objects are drawn on top of each other.** The three lines from streaming to the doctors overlap in the drawing and the animation, and so do the green and blue lines to the fast track.
- **A decision on one period of a capacity by time of day.** The documentation says `path: servers.doctor.capacity.07:00-19:00` makes the day shift's doctors a number decision, but the server refuses the path (it allows letters, digits, `.`, `_` and `-`, not `:`). The doctors decision is a choice of whole plans instead.
- **Routing can't read the time of day.** A fast track open only from 10:00 to 22:00 would still collect green patients at night, who would wait for the morning, so the fast track here runs around the clock, with one clinician at night.
- **A decision can't add or remove an object.** The layout must have exactly the model's objects, so closing the fast track can't delete it: the fast track is always in the model, and a variable, `fast_track`, decides whether streaming sends anyone there. Its results are empty while it's closed, and the green and blue lines' are empty while it's open.

Back to [the template's home page](../README.md).
