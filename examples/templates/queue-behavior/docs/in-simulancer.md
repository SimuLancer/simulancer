# In SimuLancer

Everything on [The concept](the-concept.md) is a property of a queue, or of the object feeding it. This page goes through them as this model uses them; the full reference is the documentation's *Queues* page.

## The waiting room

```yaml
sources:
  door:
    creates: { urgent: 0.2, routine: 0.8 }
    interarrival: "exponential(4 min)"
    when_blocked: drop
queues:
  waiting_room:
    from: door
    to: doctors
    capacity: 8
    order: { by_type: [urgent, routine] }
    patience:
      urgent: "lognormal(mean: 2 h, sd: 1 h)"
      routine: "lognormal(mean: 30 min, sd: 15 min)"
    target_wait: "15 min"
```

- **`capacity`** on [the waiting room](model:queues.waiting_room): how many can wait. With no capacity, there's no limit. The [Chairs in the waiting room](model:decisions.chairs) decision changes it.
- **`when_blocked: drop`** on [the door](model:sources.door) is the balking: a patient who finds no room is dropped and counted in the door's *lost*. The default, `wait`, would stop the door until a chair frees up, which is right for a machine feeding a buffer and wrong for people: nobody waits outside a full room for the next arrival to be let in.
- **`patience`** is the reneging: a time or a distribution, drawn for each patient as they join, or one per part type as here (every type that reaches the queue needs one). A patient still waiting when it's up leaves and counts in *gave up*. Patients a queue starts with (`starts_with`) don't give up. The [patience](model:decisions.patience) decision swaps the routine patients' distribution, or removes `patience` (*Nobody gives up*).
- **`order`** is the priority. `{ by_type: [urgent, routine] }` takes urgent patients first; types not listed would come after. Ties go first in, first out. Other orders: `first_in` (the default, and the [Who is seen first](model:decisions.priority) decision's other option), `last_in`, and an attribute or formula, `{ lowest: due }` or `{ highest: "severity * 10 + age / 10" }`, worked out for each patient as they join. Priority by attribute is how you'd model a triage score instead of two types.
- **`target_wait`** adds *within target wait*: the share of patients served who waited at most 15 minutes. Like the waiting time, it counts only patients who were served.

## Preemption

```yaml
    preempts: true
    on_preempt: resume     # or restart
```

- **`preempts: true`:** when a patient gets to the front ahead of one a doctor is seeing, and no doctor is free, they take that doctor. The order has to rank patients (by type or attribute). The one taken out is the furthest back by the order (of equals, the latest started), and goes back in the queue behind the one who took their place.
- **`on_preempt`:** `resume` (the default) does what was left, `restart` all of it again.
- [The doctors](model:servers.doctors) then report *preempted*: how many patients they put back.
- **A preempting queue can't have `patience`.** That's why preemption isn't a decision in this template: it would clash with the patience decision. To try it, open the waiting room on the Modeling page, remove *Patience*, and turn on preemption. [Experiments](experiments.md) has the numbers.

## The taxi rank: holding until matched

```yaml
queues:
  taxi_rank: { from: doctors, to: away, hold: { match: [cabs] } }
  cabs:      { from: taxis, to: away, capacity: 3 }
```

- **`hold: { match: [cabs] }`:** patients wait in [the taxi rank](model:queues.taxi_rank), and taxis in [the cabs queue](model:queues.cabs), until each has one waiting; then one of each goes on, together. Each goes to its own queue's `to`, here both to [away](model:sinks.away).
- **The listed queue has no `hold` of its own:** on the Modeling page, it says which queue holds it.
- **`by`:** `hold: { match: [cabs], by: party }` would pair only parts with the same value of the attribute `party`, like a passenger with their own bag. This model pairs any patient with any taxi.
- **Taxis balk too:** [the taxis](model:sources.taxis) drop a taxi that finds 3 already waiting. Their *lost* is the share of taxis that drove on.
- **Meanwhile** a held patient counts as waiting: the taxi rank's *waiting time* is the wait for a taxi.

## Holding until a signal or a condition

The [Taxis](model:decisions.taxis) decision's other option holds the rank until a signal instead:

```yaml
sources:
  taxis: { creates: taxi, interarrival: "exponential(10 min)", signals: taxi_in }
queues:
  taxi_rank: { from: doctors, to: away, hold: { signal: taxi_in, releases: 1 } }
```

- **`signals:`** on a source, server or sink sends a signal each time a part is created there, finishes there or arrives there.
- **`hold: { signal, releases }`:** each signal lets go the patients waiting at that moment, `releases` of them at most (all, without it). Patients who arrive later wait for the next one. Here each taxi takes one passenger, or nobody: the taxis no longer wait in [the cabs queue](model:queues.cabs), they pass straight through it.
- **`hold: { until: "..." }`** is the third kind: the front part waits while a condition on the model's variables is false, like `inside < 20` to cap the people in a shop. This model doesn't need it; the documentation's *Queues* and *Variables* pages show it.
- A queue has one `hold` at most.

## Where to read the results

| On the Simulation page | Object and measure |
|---|---|
| Turned away (waiting room full) | [door](model:sources.door), *lost* |
| Gave up waiting | [waiting_room](model:queues.waiting_room), *gave up* |
| Wait for a doctor, of each type | waiting_room, *waiting time*, *waiting time of urgent*, *of routine* |
| Seen within 15 minutes | waiting_room, *within target wait* |
| Doctors busy | [doctors](model:servers.doctors), *busy* |
| Wait for a taxi | [taxi_rank](model:queues.taxi_rank), *waiting time* |

The report also has the waiting room's *full* (the share of time every chair was taken, which here equals the share turned away, since arrivals are random) and the 90th percentile of the wait.

Next: [Experiments](experiments.md).
