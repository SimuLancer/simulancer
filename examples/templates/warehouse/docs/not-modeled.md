# Not modeled

What the model leaves out, and which way each gap pushes the answers.

## Products and orders

- **Many products.** Every pallet and carton is the same product, so stock is one number and one reorder point. A real warehouse runs out of one product while the racks are full of others; this model can't show that. Each product would need its own part type, racks, shelves and restocking source, which is a different model.
- **Orders of different sizes.** Every order takes two cartons. An order list in `data/` with each order's lines would be the natural data for this, but an assembly's kit has a fixed count, so it can't be read yet; see [Data and assumptions](data-and-assumptions.md#an-order-list-from-a-file). Larger orders would take longer to pick and empty the shelves faster; the mean load would be the same if the mean size stays two.
- **Order peaks.** [Orders](model:sources.orders) come at one steady rate from 06:00 to 22:00. Real orders peak (before a carrier's cut-off, on Mondays). `arrivals_per_hour` on the source would give a rate by time of day; the pickers would then matter more at the peak than these averages suggest.
- **Order deadlines.** Nothing says when an order must leave. A due time per order and a measure of orders late would turn the lead time into a service level.

## Receiving

- **Dock appointments.** Trucks come whenever their lead time ends, within the [receiving shift](model:schedules.receiving). Real docks book slots, and several trucks may come at once; the two doors and six places on the dock would then be tested harder.
- **Short or late deliveries.** A truck always brings 25 pallets, and the supplier is never short. Late trucks are covered only by the 18 to 30 hours of lead time.
- **Rack positions and aisles.** Every putaway is the same 60 m trip. Real racks have near and far positions, aisles and heights, and forklifts that meet each other. The forklifts' share would grow, though from 3.5% there's a lot of room.
- **Forklift shifts and charging.** The [forklifts](model:vehicles.forklifts) have no schedule and never stop. Adding a schedule or battery charging as failures is a line each in the model.

## Picking and packing

- **Pick paths.** A pick takes 2 to 6 minutes, whatever the order. Pick time really depends on where the cartons are, how many lines, and batching several orders in one walk.
- **Replenishing the shelves.** [Break pallet](model:servers.break_pallet) works whenever there's room on the shelves, and needs no person or forklift. In a real warehouse it competes with putaway for forklifts and with picking for people.
- **The end of the day.** Pickers finish the pick in hand at 22:00 but packers stop on the dot, so the last orders wait for the morning (see [Results](results.md)). `finish_work: true` on the [operations schedule](model:schedules.operations) would have both finish everything in hand, and the report would show the overtime.
- **Dispatch by carrier.** Shipments leave as soon as they're packed. Real shipments wait for their carrier's truck, which would add hours to the lead time and make the end-of-day cut-off matter.

Back to the [home page](../README.md).
