# Queues that behave like people

Parts on a conveyor wait as long as it takes. People don't. They look at a full waiting room and leave, they give up after a while, and some of them are let in ahead of the others. This template is a walk-in clinic, kept as small as those ideas allow, to show what each of them does to a queue and to the numbers you read from it.

```
            waiting_room                walk_out
  door ─────────────────> doctors ──────────────> home
   15 an hour  8 chairs   2 doctors  \
   20% urgent  urgent first           \ taxi_rank (3 in 10)
               people give up          └──────────> away
                                                     ^  a patient and a taxi
  taxis ─────────────────────────── cabs ───────────┘  leave together
   6 an hour                         3 at most
```

- **Turning away (balking):** [the door](model:sources.door) drops a patient who finds all 8 chairs of [the waiting room](model:queues.waiting_room) taken, and counts them as lost.
- **Giving up (reneging):** each patient brings a patience: about 30 minutes for routine patients, about 2 hours for urgent ones. Whoever is still waiting when it runs out leaves.
- **Priority:** urgent patients are seen before routine ones, whatever time they came in.
- **Holding until matched:** at [the taxi rank](model:queues.taxi_rank), a patient leaves only with a taxi from [the cabs waiting](model:queues.cabs), one of each. A signal can do the same job differently: see [In SimuLancer](docs/in-simulancer.md).

## What it shows

With two doctors, the clinic looks fine on the usual numbers: the patients who see a doctor waited 9.2 minutes on average, and the doctors are busy 91% of the time. But 2.5% of patients turned around at the door and 15.4% of those who sat down gave up: about one patient in six left without being seen. Those patients don't appear in the waiting time at all. That's the main thing this template teaches: **when people can leave, a queue's waiting time measures the ones who stayed.**

## Try this first

1. Run it as it is, and read *Turned away*, *Gave up waiting* and *Wait for a doctor* together.
2. Set [how long routine patients wait](model:decisions.patience) to *About 15 minutes*. The wait drops to about 5 minutes and *Seen within 15 minutes* rises to 95%: the clinic looks better, and it loses more patients.
3. Put it back, and set [Doctors on duty](model:decisions.doctors) to 3. Now the wait drops *and* almost nobody leaves.

## The pages

- [The concept](docs/the-concept.md): balking, reneging, priority and preemption, and what each costs.
- [In SimuLancer](docs/in-simulancer.md): every property of a queue, and how this model uses it.
- [Experiments](docs/experiments.md): shorter patience against more doctors, chairs, priority, preemption, and the taxi rank.
- [Where it shows up](docs/where-it-shows-up.md): call centers, shops, hospitals, ride hailing.

## Left out on purpose

Opening hours, staff, the reception desk, and different kinds of visit beyond urgent and routine: the clinic is open day and night with the same two doctors, so the queues are all there is to look at. The numbers are illustrative, not from a real clinic.
