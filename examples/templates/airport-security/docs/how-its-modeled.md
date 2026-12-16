# How it's modeled

The model follows a passenger from the moment they reach security to the moment they leave reclaim and go airside. Each step is an object in the model; click a name to see it on the Modeling page.

## Arriving

[The passengers source](model:sources.passengers) replays the arrival times in `data/passengers.csv`: one row per passenger, in minutes from midnight. Every replication sees the same 3,229 arrivals, so the confidence intervals cover only what changes from one replication to the next: passenger types, process times and which bags are pulled. See [Data and assumptions](data-and-assumptions.md) for how the file was made.

Each passenger needs to know their flight's departure time, to tell whether they're at risk of missing it. An arrival file gives only times, so the model finds each passenger's row in the same file:

- the [variable `arrived`](model:variables.arrived) counts passengers as they come in, and each new passenger copies it into its [attribute `seq`](model:attributes.seq): the 1st passenger gets 1, the 2nd gets 2;
- [the table `manifest`](model:tables.manifest) reads `data/passengers.csv` by `seq`, so passenger *n* reads row *n*, and copies its `departure` into the passenger's [attribute `departure`](model:attributes.departure).

This works because the source replays arrivals in time order and the file is sorted by time, with no two passengers at exactly the same time.

Each passenger's type is drawn as they arrive: 72% regular, 15% fast track, 10% families and 3% crew (the [Fast-track share](model:decisions.fast_track_share) changes the first two). Regular passengers and families join [the regular line](model:queues.regular_line); fast track and crew join [the fast-track line](model:queues.fast_line).

## The lines and the boarding-pass check

The lines are queues with no limit: everybody who arrives waits. At the head of each, an officer checks the boarding pass and sends the passenger to a lane: two officers at [the regular check](model:servers.regular_check), one at [the fast-track check](model:servers.fast_check), 5 to 12 seconds each.

From the regular check, passengers go to [the regular lanes' entrance](model:queues.regular_to_lanes), which holds 6 people. When it's full, the officer waits with the next passenger, and the line stops moving: the line is where the waiting shows. The fast-track lane's entrance holds 3.

## The extra lane

The extra lane is shared: while it's open, it takes passengers from both lines. The officers at both checks send the next passenger to the extra lane when:

- the time of day is between [`extra_opens`](model:variables.extra_opens) and [`extra_closes`](model:variables.extra_closes) (04:30 and 08:00), and
- fewer than [`extra_limit`](model:variables.extra_limit) people (6) are in the extra lane, counted by the [variable `extra_in`](model:variables.extra_in).

Otherwise they go to their own lanes. The count goes up at [the extra lane's entrance](model:servers.extra_entry), a step that takes no time, and down when a passenger leaves [the extra lane's scanner](model:servers.extra_scanner). The entrance takes fast-track passengers first. After 08:00 nobody new is sent, and the lane empties by 08:30, when its capacity goes to zero.

The model can't say "send the passenger to whichever lane is free, among those open now" directly, so this rule (a time window and a count) stands in for it. The run is one day long and starts at 00:00, so `now` in the routing condition is the time of day.

## A lane

Every lane has the same three steps. The regular lanes are one set of servers whose capacity changes with the time of day: 2 lanes from 03:00, 4 from 04:30, 3 from 08:00.

| Step | Regular lanes | Fast-track lane | Extra lane | Per lane |
|---|---|---|---|---|
| **Divest:** things into trays | [regular_divest](model:servers.regular_divest) | [fast_divest](model:servers.fast_divest) | [extra_divest](model:servers.extra_divest) | 3 places |
| **X-ray:** the trays go through | [regular_xray](model:servers.regular_xray) | [fast_xray](model:servers.fast_xray) | [extra_xray](model:servers.extra_xray) | 1 machine, 1 screener |
| **Body scanner** | [regular_scanner](model:servers.regular_scanner) | [fast_scanner](model:servers.fast_scanner) | [extra_scanner](model:servers.extra_scanner) | 1 scanner, 1 screener |

- **Divest** takes 3 places per lane, so three passengers can empty their pockets at once. When a lane closes, nobody is interrupted: the passengers already in it finish.
- **X-ray** sends 12% of the passengers' bags to [the bag search](model:servers.bag_search) (a probability, drawn each time) and the rest to the scanner. The X-ray takes searched bags back before new trays, so a bag that was searched doesn't wait behind the line.
- **The bag search** is shared by all lanes: 8 tables, and a [searcher](model:resources.searcher) for each bag. After the search, the bag goes back through the X-ray of the lane it came from (the passenger's [attribute `lane`](model:attributes.lane), set at divest), where it can be pulled again, with the same 12%. That's the loop. Each lane has room for 2 bags waiting for a searcher ([regular lanes'](model:queues.regular_to_search) has 8 for 4 lanes); when it's full, the lane's X-ray stops until a searcher takes one.
- **The body scanner** includes the pat-downs after an alarm: its times have a long tail.

In the model a passenger goes through the X-ray and then the scanner, one after the other. In a real lane the passenger walks through the scanner while their trays are in the X-ray: see [Not modeled](not-modeled.md).

## Staff

Two resources, both with a number on duty for each period of the morning (their shifts):

- **[Screeners](model:resources.screener)** run the X-rays and the scanners: two per open lane, 6 from 03:00, 12 from 04:30, 8 from 08:00 to 12:00.
- **[Searchers](model:resources.searcher)** search pulled bags: one per open lane, 3, 6, then 4.

An X-ray or a scanner works only with a screener, and a search only with a searcher. The lane plan and the screeners go together (a lane without its two screeners can't run), so [Lanes open by period](model:decisions.lanes) changes both. The searchers are a separate decision.

Both resources cost 1 per hour on duty (`cost: { per_hour: 1 }`), so the model's *total cost* is the staff hours of the morning. That's a use of costs to count hours, not a wage.

## Leaving

After the scanner, passengers repack at [reclaim](model:servers.reclaim) (40 places on the benches) and go [airside](model:sinks.airside). Four measures follow them there:

- **[at_risk](model:measures.at_risk)** counts the passengers who got airside less than 30 minutes before their departure: gates close 20 minutes before, and the walk to the gate takes up to 10.
- **[missed_gate](model:measures.missed_gate)** counts those who got airside less than 20 minutes before: their gate was already closing.
- **[time_to_spare](model:measures.time_to_spare)** is how long before departure each passenger got airside.
- **[extra_lane](model:measures.extra_lane)** follows the number of people in the extra lane over time.

The model counts these passengers; they still go airside. What happens to them at the gate (a call, a run, a missed flight) isn't modeled.

## The run

30 replications of one day from 00:00, with no warm-up: the checkpoint starts empty at 03:00 and is empty again before noon, and the question is about that morning, not about a steady state. The report's warm-up check flags this (the number of passengers inside settles only after about 10.6 hours, when the morning is over), which is expected for a morning that starts and ends empty. Throughputs are counted per day (`throughput_per: day`), so a count like *at_risk* reads as passengers per morning. A run takes under half a second.

Next: [Data and assumptions](data-and-assumptions.md).
