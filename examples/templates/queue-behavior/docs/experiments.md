# Experiments

Every number here comes from this template's runs: 20 replications of 14 days after a 1-day warm-up, seed 273. Where it matters, ± is the half-width of the 95% confidence interval. "Lost in total" is the share of arriving patients who were either turned away or gave up: 1 − (1 − turned away) × (1 − gave up). Patients seen per hour is 15 × (1 − lost in total).

## Shorter patience against more doctors

The question every service manager meets: the numbers look bad, so do you add a server, or do you accept that some people will leave? Set [how long routine patients wait](model:decisions.patience) and [Doctors on duty](model:decisions.doctors):

| Doctors | Patience (routine) | Turned away | Gave up | Lost in total | Seen per hour | Wait (seen) | Seen within 15 min | Doctors busy |
|---|---|---|---|---|---|---|---|---|
| 2 | about 15 min | 0.3% | 22.6% | 22.8% | 11.6 | 4.9 min | 95.0% | 87% |
| 2 | about 30 min (as it is) | 2.5% | 15.4% | 17.5% | 12.4 | 9.2 min | 75.5% | 91% |
| 2 | about 1 h | 7.7% | 6.1% | 13.3% | 13.0 | 15.0 min | 55.6% | 94% |
| 2 | nobody gives up | 11.2% | | 11.2% | 13.3 | 18.8 min | 48.4% | 95% |
| 3 | about 15 min | 0.0% | 4.4% | 4.4% | 14.3 | 1.9 min | 99.4% | 69% |
| 3 | about 30 min | 0.2% | 1.6% | 1.8% | 14.7 | 2.7 min | 96.7% | 70% |
| 3 | about 1 h | 0.5% | 0.3% | 0.7% | 14.9 | 3.3 min | 94.2% | 71% |
| 3 | nobody gives up | 0.5% | | 0.5% | 14.9 | 3.5 min | 93.6% | 71% |

The waits are within ± 0.5 minutes and the shares within ± 1.3 points.

- **With 2 doctors, the waiting-time columns and the lost-patient columns move in opposite directions.** Less patient patients make the clinic look faster (4.9 minutes, 95% within target) because the ones who would have waited longest aren't counted. More patient ones make it look slower, and it sees more of them.
- **With 2 doctors, someone always leaves.** Even when nobody gives up, 11.2% are turned away at the door: the clinic needs 2.15 doctors' worth of work an hour and has 2. Patience only decides whether they leave from the door or from a chair.
- **A third doctor fixes both at once:** under 2% lost and a wait under 3 minutes, at the price of doctors busy 70% of the time instead of 91%. Whether that's worth it is a cost question, but it can only be asked with the lost patients on the table.
- **With 3 doctors, patience hardly matters,** because few wait long enough to run out of it. Impatience is a problem of overloaded queues.
- **One doctor** (about 30 minutes' patience) loses 62.8% of patients, and the ones seen still wait 20 minutes. **Four** lose 0.1%, with a 0.7-minute wait.

## Chairs

[Chairs in the waiting room](model:decisions.chairs), with 2 doctors and about 30 minutes' patience:

| Chairs | Turned away | Gave up | Lost in total | Wait (seen) | Seen within 15 min |
|---|---|---|---|---|---|
| 4 | 12.7% | 6.0% | 17.9% | 6.8 min | 87.5% |
| 8 (as it is) | 2.5% | 15.4% | 17.5% | 9.2 min | 75.5% |
| 16 | 0.0% | 17.7% | 17.7% | 9.5 min | 74.7% |

The total barely moves: the work the doctors can't do leaves one way or the other. A small room turns people away before they've wasted any time, which is kinder to them and makes the wait look better; a big one lets them sit and then leave. Without giving up it's different: with 16 chairs and nobody leaving, routine patients wait 52 minutes and 8.4% are still turned away. A room that fits everyone just stores the overload.

## Priority

[Who is seen first](model:decisions.priority), with 2 doctors:

| | Wait, urgent | Wait, routine | Lost in total |
|---|---|---|---|
| Urgent first, about 30 min patience (as it is) | 3.9 min | 10.9 min | 17.5% |
| First come, first served, about 30 min patience | 13.0 min | 11.1 min | 15.4% |
| Urgent first, nobody gives up | 3.6 min | 22.6 min | 11.2% |
| First come, first served, nobody gives up | 18.9 min | 19.1 min | 10.7% |

Without giving up, the trade is plain: urgent patients save about 15 minutes, routine ones lose about 3.5. With giving up, the routine patients' wait hardly changes, because the ones pushed back furthest leave instead; the cost shows up as 2 more points of lost patients.

## Preemption

Preemption can't be a decision here, because a preempting queue can't have patience (see [In SimuLancer](in-simulancer.md)). To try it, set the patience decision to *Nobody gives up*, then on the Modeling page turn on preemption for [the waiting room](model:queues.waiting_room). With 2 doctors and nobody giving up:

| | Urgent: wait | Urgent: time in clinic | Routine: time in clinic | Turned away | Doctors busy | Interruptions in 14 days |
|---|---|---|---|---|---|---|
| Urgent first | 3.6 min | 18.6 min | 29.6 min | 11.2% | 95.1% | |
| Urgent first, preempting, resume | 0.8 min | 15.9 min | 30.0 min | 12.0% | 94.3% | 698 ± 13 |
| Urgent first, preempting, restart | 0.7 min | 15.7 min | 34.7 min | 15.1% | 96.0% | 712 ± 13 |

Time in the clinic is read at [home](model:sinks.home), for patients who walk out. With preemption, a routine patient who's put back waits twice, and the waiting room counts each wait, so the waiting time of routine patients isn't comparable; their time in the clinic is.

## The taxi rank

[Taxis](model:decisions.taxis):

| | Wait for a taxi | Taxis that drove on |
|---|---|---|
| Taxis wait at the rank, 3 at most (as it is) | 4.5 ± 0.8 min | 37.8% (rank full) |
| Each taxi takes whoever is waiting, or drives on | 24.0 ± 1.1 min | all that found nobody |

The same taxis on the same road: letting them wait cuts the passengers' wait by about 20 minutes. Then try 3 doctors: the clinic sees more patients, more of them reach the rank, and the wait for a taxi rises from 4.5 to 13.5 ± 2.0 minutes. Fixing one queue moves people to the next.

## Things to try

- Lower [the chairs](model:decisions.chairs) to 2 with about 15 minutes' patience: who is lost, and where?
- With *Nobody gives up*, find the fewest chairs that turn away under 1% of patients with 3 doctors.
- Compare *Seen within 15 minutes* across the patience options with 2 doctors: which way would a target on that number alone push the clinic?

Next: [Where it shows up](where-it-shows-up.md).
