# Vehicles on roads

A store and two assembly lines joined by roads, and one fleet of tugger trains that carries bins of parts from the store to the lines. There are no machines and no buffers: every number in the results is about the vehicles. A vehicle is a server that moves, and most of what it costs is not the moving with a load: it's driving back empty, loading, waiting for more, charging and stopping for breaks.

![The animation: a tugger with four bins heads up road A while another loads three at the store](docs/images/animation.webp)

```
                      road_a (120 m)
             ┌═══════════════════════> line_a   (60% of the bins)
  store ─────┤
  (pickup)   └═══════════════════════════════> line_b   (40%)
                      road_b (200 m)
```

- **[The store](model:sources.store)** calls a bin for one of the lines about every 90 seconds during production (06:00 to 22:00, weekdays): 40 bins an hour, 60% for line A.
- **[The tuggers](model:vehicles.tuggers)**, two of them at 1.5 m/s, fetch the bins, take up to 4 a trip and wait at most 2 minutes for more. They follow their drivers' shifts, with a 30-minute break in each, and stop to charge their batteries every 4 hours of work.
- **[Road A](model:transports.road_a)** is 120 m long, **[road B](model:transports.road_b)** 200 m. After a delivery a tugger stays at that line until it's called again, so every trip starts with an empty drive back.

With two tuggers a bin waits 5.7 minutes on average for one to come (±0.1 min, 30 replications of three weeks), and the tuggers are busy 82% of their time on shift, a quarter of that driving empty.

## What to try first

On the Simulation page, make a scenario with **[Tuggers](model:decisions.tuggers)** at 3: the wait drops to about 3 minutes. Then try 4 and 5: the wait hardly moves (2.4 and 2.2 minutes). [Experiments](docs/experiments.md) explains why, and how to find the smallest fleet that keeps the wait under a target.

## The pages

- **[The concept](docs/the-concept.md):** a transport as a server that moves, where a vehicle's time goes, and why one more vehicle helps less than expected.
- **[In SimuLancer](docs/in-simulancer.md):** every property of the fleet and the roads, and the results they report.
- **[Experiments](docs/experiments.md):** the three decisions (fleet size, bins per trip, speed), with the numbers from the template's runs.
- **[Where it shows up](docs/where-it-shows-up.md):** the complete template with vehicles, and the systems this idea fits.

## Left out on purpose

The lines don't consume the bins, the store never runs out, and there is one kind of vehicle. Nothing else competes for the tuggers, so what you see is the fleet alone. The numbers are illustrative, not from a real plant.
