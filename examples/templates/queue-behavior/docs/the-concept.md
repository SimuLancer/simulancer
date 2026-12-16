# The concept

Queueing theory started with telephone exchanges, where a call either got a line or didn't. Most of its simple formulas assume a patient queue: everyone who arrives joins, waits as long as it takes, and is served in the order they came. Lines of people break each of those three rules. This page goes through how, and what each costs. The numbers come from this template's runs: 20 replications of 14 days after a 1-day warm-up, with 95% confidence intervals (±).

## The clinic

Patients come in about every 4 minutes at random (15 an hour), 20% of them urgent. Two doctors see them: an urgent patient takes about 15 minutes, a routine one about 7. That's 8.6 minutes on average, so the two doctors would need to work 15 × 8.6 / 60 = 2.15 doctor-hours every hour to see everyone. They have 2. **The clinic is overloaded by about 7%,** and a queue that obeyed the textbook would grow without end. This one doesn't, because people leave.

## Balking: not joining

Balking is deciding not to join: the line is too long, the room is full, the phone line is busy. In this clinic it has a hard edge: a patient who finds all [8 chairs](model:queues.waiting_room) taken turns around. [The door](model:sources.door) counts them as *lost*.

- **It's rarely the room that fills first:** 2.5% ± 0.2% of patients are turned away here, because people giving up keeps chairs free.
- **It's invisible inside:** a turned-away patient never waited, so they're not in any waiting time.
- **The fix isn't always more chairs:** with 16 chairs nobody is turned away, but more people sit down and then give up (17.7% instead of 15.4%). Fewer chairs (4) turn away 12.7% and fewer give up (6.0%). All three lose about the same share in total: 17.5% to 17.9%. Chairs decide *how* patients are lost, not how many. See [Experiments](experiments.md).

## Reneging: giving up

Reneging is joining, waiting, and leaving before being served. Each patient brings a patience, drawn when they sit down: routine patients about 30 minutes on average (three in four between 15 and 45 minutes), urgent ones about 2 hours. A patient still waiting when theirs runs out leaves.

- **It stabilizes an overloaded queue.** The patients who leave are the work the doctors couldn't do. Here 15.4% ± 0.5% give up, the doctors are busy 91% of the time, and the line stays short enough that hardly anyone finds the room full.
- **It hides the wait.** The *waiting time* of a queue counts the patients who were served. Those who gave up waited too, and longer, but they're not in it. With patience around 15 minutes, the mean wait drops from 9.2 to 4.9 minutes and *seen within 15 minutes* goes from 76% to 95%, while the share who leave without being seen goes from 17.5% to 22.8%. A clinic that only reports its waiting time looks better when its patients get less patient.
- **Who gives up isn't random:** the patients at the back of the line, and with priority, the routine ones.

## Priority: not first come, first served

Urgent patients go ahead of routine ones in [the waiting room](model:queues.waiting_room). Priority doesn't add doctors, so the total waiting is about the same; it moves the waiting from one group to the other.

- **Without anyone giving up** (to see it clearly): first come, first served, both groups wait about 19 minutes. With urgent first, urgent patients wait 3.6 minutes and routine ones 22.6.
- **With giving up,** some of that cost becomes lost patients: routine patients pushed back give up more. Total losses are 17.5% with urgent first against 15.4% first come, first served.
- **A priority rule is a decision about who pays,** and it should be judged on both groups' numbers, never the average alone.

## Preemption: taking the doctor

Priority decides who goes next. Preemption goes further: an urgent patient who arrives while every doctor is busy with a routine patient takes one of those doctors, and the routine patient goes back to the waiting room. When their turn comes again they carry on where they stopped (resume) or start over (restart).

- With preemption (and nobody giving up, which SimuLancer requires: see [In SimuLancer](in-simulancer.md)), urgent patients wait 0.8 minutes instead of 3.6, and spend 15.9 minutes in the clinic instead of 18.6.
- Doctors are interrupted about 50 times a day (698 ± 13 in 14 days).
- **Resuming costs the routine patients little** (30.0 minutes in the clinic instead of 29.6): the work is the same, only its order changes.
- **Restarting costs a lot:** the work done before the interruption is wasted, the doctors are busy 96% of the time instead of 94%, routine patients spend 34.7 minutes in the clinic, and 15.1% are turned away instead of 12.0%.

## Matching: two queues that wait for each other

At [the taxi rank](model:queues.taxi_rank), a patient can't leave until a taxi is there, and a taxi doesn't leave until a patient is. Two queues, each waiting for the other: whichever arrives first waits. This is what Arena calls Match. It also covers pairing by a value: an order with its frame, a passenger with their own bag.

- **Taxis waiting is what keeps passengers' waits short:** with up to 3 taxis waiting, a passenger waits 4.5 ± 0.8 minutes. 37.8% of taxis find the rank full and drive on.
- **If taxis don't wait,** each one takes whoever is there and leaves. Then a passenger waits for the next taxi to come by: 24.0 ± 1.1 minutes, with the same taxis on the road.

Next: [In SimuLancer](in-simulancer.md), how to declare each of these.
