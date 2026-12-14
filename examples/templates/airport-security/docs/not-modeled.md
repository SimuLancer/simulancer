# Not modeled

What this model leaves out, and what each would change. Some are choices, to keep the model readable; some are things SimuLancer can't express yet, and say so.

## The passenger and their bags travel together

In a real lane, the passenger walks through the body scanner while their trays go through the X-ray, and they meet again at reclaim. In the model, the passenger and their bags are one thing: divest, then X-ray, then scanner, one after the other. So a passenger's time in the lane is the sum of the X-ray and the scanner, not the longer of the two, and a pulled bag holds its passenger at the search.

SimuLancer can split a part into several parts of one type, and put parts together again (`assembles`, or a queue that matches parts by an attribute), but it can't split a passenger into a passenger *and* bags of another type that rejoin later. The model overstates the time in the lane by up to the scanner's time (about 20 seconds) per passenger, and the lane's capacity is set by divesting anyway.

## Sending a passenger to whichever lane is free

A real officer at the head of the line sends the next passenger to the first lane with room, including the extra lane while it's open. SimuLancer routes a part to the first connection with room (`first_available`), but that doesn't know whether the lane after the connection is open now: a passenger sent to a closed lane would wait there until it opened. So the model uses a rule written with a time window and a counter (see [How it's modeled](how-its-modeled.md#the-extra-lane)), and the counter needs a step that takes no time, [extra_entry](model:servers.extra_entry), to count people going in. The rule's limit matters, as [Try this](try-this.md) shows.

## Passenger types and flights from the data

The arrival file can't give each passenger their type or departure directly: a source that replays times reads only the times. The departure comes from the same file through a table and a counter (see [How it's modeled](how-its-modeled.md#arriving)). The types are drawn with fixed shares instead of read from the file, so crew and families don't follow their flights.

## One morning only

The model is one day, from 00:00, so that the routing rule can use `now` as the time of day. SimuLancer formulas have no "time of day" (the clock counts from the start of the run), so a run of several days would need the rule written for each day. Replications are repeated mornings with the same arrivals.

## Also left out

- **Families as groups:** a family is one passenger with slower times, not two adults and their children with trays of their own.
- **Giving up and being called forward:** nobody leaves the line, and nobody is taken ahead because their flight is close (but see [Try this](try-this.md), experiment 5, for the second).
- **Alarms as a separate step:** pat-downs after a scanner alarm are in the scanner's time, not a step with its own officer.
- **Staff breaks, walking and roles:** screeners can run any X-ray or scanner, searchers any table, with no breaks and no time to walk. Real rosters also need male and female searchers.
- **What happens at the gate:** passengers at risk are counted, not taken off their flight.
- **Lanes that break down:** X-rays and scanners never fail.
- **Staff hours as a result of its own:** there's no "hours on duty" result for a resource, so the model counts them as a cost of 1 per hour.
