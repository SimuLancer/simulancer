# Where it shows up

## In the complete templates

- **[Distribution warehouse](https://github.com/castle-suite/SimuLancer/tree/main/examples/templates/warehouse):** three forklifts carry pallets 60 m from the dock doors to the racks, one at a time, and drive back empty. The fleet size is a decision there too, next to pickers and packing stations, and the *wait for a forklift* is one of its results. It's the same fleet as here, inside a system where the forklifts are one bottleneck among several.

## In real systems

The same model, a fleet with a speed, loading times, trips and a schedule, fits wherever things are carried rather than conveyed and the carriers can run short:

- **Line feeding in a factory:** tugger trains or AGVs taking parts from a store to assembly lines, as here.
- **Warehouses and cross-docks:** forklifts and pallet jacks between docks, racks and staging lanes.
- **Hospitals:** carts or robots taking meals, linen, samples or medicines from central services to the wards.
- **Yards and sites:** trucks or shuttles between buildings of a plant, a port's terminal or a mine's pits and crusher.

In each, the questions are the ones in [Experiments](experiments.md): how many vehicles, how much each carries, how fast they need to be, and how much of their time goes into driving empty, waiting and charging.

## What this template leaves out

- **Traffic and paths:** each road has a distance, and vehicles never meet or wait for each other on it. Routes around obstacles, one-way aisles and crossings aren't modeled.
- **Trips with several stops:** a trip loads at one road and unloads at its end. A milk run that serves both lines on one loop is close to two roads with a large `max_wait`, but it isn't the same.
- **Loads going back:** empty bins don't return from the lines, so every trip back is empty. In a model where they did (a road from each line to the store), return trips would carry them and *empty travel* would fall.
- **A different speed loaded and empty, and a parking place:** a fleet has one speed, and an idle vehicle stays where it unloaded. See [In SimuLancer](in-simulancer.md).
- **Staggered breaks:** a fleet follows one schedule, so all tuggers stop together. Two fleets with different breaks would need each road to be served by both, and a transport is carried by one fleet.
