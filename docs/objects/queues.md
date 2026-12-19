# Queues

A line where parts wait between two objects, with no travel time: customers waiting for a teller, a buffer between two machines, a store of goods, an order backlog. A queue decides which part goes next, can be limited, can let parts give up, can hold them until a signal, and can let an urgent part take a server from one in service.

Use a queue when the time to get from one object to the next doesn't matter, or for any line of people or store of goods. Use a [conveyor](conveyors.md) when travel time and room along the way matter.

## Declaring it

=== "Modeling page"

    1. Drag from the dot on the right edge of an object to the next one, and choose **Queue**.
    2. Its fields: *Capacity*, which part goes next (*first in*, *last in*, lowest or highest of an attribute, or by part type), a *Target wait* for a service level, how long parts wait before giving up, whether it *Holds* parts, and the parts it *Starts with*.

    [![The bank template's teller line: 15 places, priority customers first, a 5-minute target wait, customers who give up](../images/objects/queues.webp)](../images/objects/queues.webp)

=== "YAML"

    ```yaml
    queues:
      teller_line: { from: kiosk, to: tellers, capacity: 15, target_wait: "5 min", patience: "exponential(20 min)" }
      backlog:     { from: orders, to: pick }        # no capacity: no limit
    ```

=== "Python"

    With the [Python package](https://simulancer.github.io/simulancer-python/):

    ```python
    from simulancer import Model

    line = Model("line.yaml")
    line.set("queues.buffer.capacity", 20)
    line.set("queues.buffer.order", {"lowest": "due"})
    ```

## Properties

| Property | Value | Default | |
|---|---|---|---|
| `from` | a source or server | required | Where parts come from. |
| `to` | a server or sink | required | Where they go. |
| `capacity` | a whole number | no limit | Parts that can wait. When it's full, the object feeding it is blocked (or a source drops the part, with `when_blocked: drop`). |
| `order` | `first_in`, `last_in`, `{ lowest: attr }`, `{ highest: attr }` (an attribute or a formula), `{ by_type: [...] }` | `first_in` | Which part goes next. |
| `patience` | a time or distribution, one per part type, or a [formula](../format.md#formulas) that gives a time | | How long each part waits before giving up. A formula reads the part as it joins: `"if(priority >= 2, 10 min, 1 h)"`. |
| `on_give_up` | another connection from the same object | lost | Where a part that gives up goes instead of leaving the model: from an empty ATM's line to the tellers' line. |
| `target_wait` | a time, zero or more | | A service level: the share of parts that waited at most this long. `"0 s"` gives the share served without waiting. |
| `starts_with` | a count, or `{ pallet: 150 }` | 0 | Parts in it at time 0. |
| `hold` | `{ signal, releases }`, `{ until }` or `{ match, by }` | | Keeps parts until a signal, a condition, or a part in each of some other queues: see [below](#holding-parts-hold). |
| `preempts`, `on_preempt` | `true`; `resume` or `restart` | | A part ahead by the order takes the server from one in service: see below. |
| `cost` | `per_part_hour` | | Each part waiting, per hour: see [Costs](../models.md#costs). |

## How it works

- **Waiting in line:** parts are at the queue's end as soon as they get on, and leave in its `order`. `lowest` and `highest` take an attribute or a formula of the part's attributes and the model's variables, worked out for each part as it joins: `{ lowest: "due - now" }` serves the closest due date first, `{ lowest: work }` serves the shortest job first when the server's process time is that attribute (`process_time: work`, with `work` drawn by the source), and a condition puts the parts it holds for first, as Arena's Search does: `{ highest: "type == rush" }`. With `by_type`, types not listed come after those listed. Ties go first in, first out. A part in service stays there, unless the queue preempts.
- **Giving up:** with `patience`, each part draws how long it will wait as it gets on. If it's still waiting when that time is up, it leaves and is counted as lost, which makes room in a full queue. Parts a queue starts with don't give up.
- **Going elsewhere:** with `on_give_up: teller_line`, a part that gives up goes back to the object this queue comes from and onto that connection, with its attributes and the time it has spent, and isn't lost. If that connection has no room then, it's lost. Measures from the object it goes back to keep counting from its first time there.
- **Service level:** with `target_wait`, the queue also reports *within target wait*, the share of parts that waited at most that long ("95% served within 5 minutes"). With `target_wait: "0 s"` it's the share that didn't wait at all: for M/M/c, 1 minus Erlang C.
- **Preemption:** with `preempts: true`, a part that gets to the front ahead of a part the server is working on, when the server has no slot free, takes that part's slot: an emergency patient takes the doctor from a routine one.
    - The order has to rank parts, by an attribute or by type.
    - The part taken out (the furthest back by the order, the latest started of equals) goes back in this queue, behind the one that took its place.
    - When it starts again, it does what it had left (`on_preempt: resume`, the default) or all of it again (`restart`). Resources it held go back meanwhile.
    - The queue's `capacity` doesn't keep a part taken out from coming back.
    - Its wait there is reported apart, as *wait after preemption*: the queue's *waiting time* is the wait before service.
    - A preempting queue can have `patience`; a part taken out and put back has been served, and doesn't give up.
    - The server takes one part at a time per slot: not a batch, a kit or a paced line's station.
- **Drawing:** queues aren't in the layout file. They're drawn straight between their objects, as a lane painted on the floor where parts wait, so moving an object never changes a queue.

### Holding parts (`hold`)

A queue can keep its parts until something else lets them go, like Arena's Hold and Signal or Simio's Wait and Fire:

```yaml
queues:
  staging:  { from: cutting, to: kitting, hold: { signal: truck_in } }              # until a signal
  dock:     { from: kitting, to: loading, hold: { signal: truck_in, releases: 20 } }  # 20 at most per signal
  gate:     { from: orders, to: door, hold: { until: "inside < limit" } }           # until a condition holds
  frames_in: { from: frames, to: frames_out, hold: { match: [orders_in], by: order_id } }  # with a part from orders_in
sinks:
  trucks: { signals: truck_in }
```

- **Until a signal:** `signals:` on a source, server or sink sends one each time a part is created there, finishes there or arrives there (after its `sets`). Each signal lets go the parts waiting in the queue at that moment, `releases` of them at most (all by default), front first. Parts that get on later wait for the next signal. A signal must be awaited by some queue, and a queue's signal must be sent by some object.
- **Until a condition:** the front part waits while `until` is false. It reads what a route's condition reads, except random draws: the model's [variables](../definitions/variables.md) (`inside < limit` caps the parts in an area, CONWIP with a counter; `line_on == 1` follows a switch another object sets), the clock (`time_of_day >= 08:00 and time_of_day < 20:00` opens a fast track by day, on every day of the run), the front part's attributes and type (`type == urgent or time_of_day >= 07:00`), and the objects' state (`press.busy == 0` lets the next part go only once the press is empty; `crew.free > 0`). It's checked again when a variable changes, when a new part gets to the front, and after anything happens in the model if it reads the objects' state; a condition that reads the clock is also checked at every whole minute while a part waits, so it opens within the minute it comes true (at once for a time like `08:00`).
- **Until matched** (Arena's Match): parts wait in this queue and in each queue `match` lists until every one has a part waiting; then one from each goes on, together. With `by`, only parts with the same value of that attribute go together (an order with its frame), the first value every queue has waiting going first; it's a number they share, not a time, which two parts almost never have to the microsecond. If one of the queues never gets a part, the run ends with a warning saying which. The listed queues have no `hold` of their own: on the Modeling page they say which queue holds them.

  ![A queue ordered by a formula (priority customers first) and held until matched with the advisors' line](../images/match-search.webp)
- **Meanwhile** a held part counts as waiting in the queue: its waiting time and the queue's results include the hold, and it can give up.

## Results

| Result | |
|---|---|
| *mean parts*, *max parts* | Parts waiting. |
| *waiting time*, *waiting time (90th percentile)*, *longest wait* | The mean, the 90th percentile and the longest. The percentile comes from a histogram with bins 1% apart, within about half a percent of the exact value. |
| *waiting time of*, *within target wait of*, *gave up of* each part type | When several types wait there (the last two with `target_wait` and `patience`). |
| *full* | With a `capacity`: the share of time it was full. |
| *gave up* | With `patience`: the share that left without being served (with `on_give_up`, they went on elsewhere). |
| *wait after preemption* | When it preempts: the mean wait of the parts taken out of service and put back. |
| *within target wait* | With `target_wait`. |
| *empty* | When a source [restocks](sources.md#restocking-a-queue) it: the share of time out of stock. |
| *throughput* | Parts that left it, per `throughput_per`. |

## Examples

A clinic where emergencies go first and take the doctor from a routine patient, who then carries on where they stopped:

```yaml
queues:
  waiting_room:
    from: triage
    to: doctor
    order: { by_type: [emergency, routine] }
    preempts: true
    on_preempt: resume
```

A store of 300 pallets that starts half full:

```yaml
queues:
  racks: { from: putaway, to: break_pallet, capacity: 300, starts_with: 150 }
```

See also [Priorities, due dates and impatience](../guides/priorities.md) for a complete model.

## Notes and limits

- **No dwell time:** a part can leave a queue at once. A minimum time in a buffer (cooling, curing) is a conveyor with that travel time, or a server with a large capacity.
- **Preemption takes a server's slot only,** not a resource the server holds.

**In other tools:**

| Tool | What they call it |
|---|---|
| [Arena](../why/arena.md) | Queue; Search for an `order` by a formula; Hold and Signal for `hold`, Match for `hold: { match }` |
| [Simio](../why/simio.md) | Connector; Wait and Fire for `hold` |
| [FlexSim](../why/flexsim.md) | Queue |
| [AnyLogic](../why/anylogic.md) | Queue |
| [Plant Simulation](../why/plant-simulation.md) | Buffer |
