# Where it shows up

The four ways of arriving and the three properties of a connection (travel time, room, and what happens when the end is blocked) come back in almost every model. Some places to recognize them:

## Arrivals

- **A steady random rate:** customers walking into a shop, calls to a help desk, orders on a website, patients at an emergency department, parcels from many couriers. Many independent sources, none coordinating with the others, give arrivals close to Poisson. Check it with data: if the standard deviation of the gaps is close to their mean, exponential gaps fit. Planned arrivals (appointments, a production schedule) are more even than that, and modeling them as exponential overstates the waiting.
- **A rate that changes with the time of day:** lunch at a bank or a restaurant, morning and evening peaks at a station, a warehouse's trucks in the early morning. Plan room and staff for the peak periods, not the daily average: [The concept](the-concept.md) shows how far apart they can be.
- **Arrivals in groups:** trucks of pallets at a dock, passengers off a bus or a plane at security, a batch from an upstream process, a family at a table. The rate of groups and the size of each group are two separate things to measure.
- **Arrival times from data:** a door counter, a gate log, timestamps from an order system, a ticket machine. Replay them to check the model against a known day or week; fit a distribution to them to ask what other weeks could bring.

## Connections

- **A queue (no travel time):** a line of people, a buffer on the floor, stock on a shelf, an order backlog, documents in a tray. Its room matters when what comes after it can make parts wait: a waiting room with 15 chairs in front of a counter.
- **A conveyor with a travel time:** a belt or roller line between machines, a baggage belt at an airport, a corridor people walk along, a cooling or curing section where parts must spend a minimum time.
- **Room and the entrance:** a dock where a truck waits until its pallets fit on the infeed, a conveyor that takes one tote every few seconds, a palletizer's infeed.
- **Accumulating:** zero-pressure roller conveyors in warehouses and distribution centers, gravity rollers, a buffer that packs parts tight when the next station stops.
- **Non-accumulating:** belts, chain and slat conveyors, overhead conveyors with fixed hooks, lines where parts must keep their pitch, like bottles between a filler and a capper. When the next station stops, everything stops, and the line's buffer is smaller than its length suggests.

## The lessons to carry

- **The rate and the time between arrivals** are the same thing; the spread around the mean is what decides the waiting.
- **Random arrivals bunch,** and a step that is busy most of the time turns that bunching into lines that grow fast as it approaches full.
- **Mean parts in a connection = rate × time spent in it** (Little's law), for any connection.
- **Room is set by the peaks,** and more room can't save a step that is slower than its arrivals.
- **Accumulating or not** only matters where the end can be blocked; where it can, a non-accumulating conveyor holds less and blocks its entrance sooner.

To see them in the template's own runs, go back to [Experiments](experiments.md).
