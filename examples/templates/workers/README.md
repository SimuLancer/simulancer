# Workers

One operator runs two machines. The operator loads a machine, starts it, and walks to the other while the first runs on its own. When both machines finish close together, one of them stands still until the operator gets there. That lost machine time is called **machine interference**, and it is the price of letting one person look after several machines. This template shows people as a resource of the model: shared by servers, held for some steps and not others, walking between machines, and on shifts with breaks.

```
           machine A (runs on its own)
          ^                          |
          |                          v
stock A -> load A                unload A --+
             :      the operator     :      +--> done
             :      walks 10 m       :      |
stock B -> load B                unload B --+
          |                          ^
          v                          |
           machine B (runs on its own)
```

Each machine is three steps: [loading](model:servers.load_a) (the operator, 40 to 80 s), [running](model:servers.run_a) (no one, 2 to 5 minutes depending on the part) and [unloading](model:servers.unload_a) (the operator again, 30 to 60 s). [The operator](model:resources.operator) walks 10 m between the machines at 1.2 m/s and takes a 30-minute break in each 8-hour shift. Stock is always waiting, so the machines wait only for the operator, never for material. All times are illustrative.

## What to try first

1. **Run it as it is.** With one operator the cell makes about 20.1 parts an hour. Each machine runs 59% of the time and stands finished, waiting to be unloaded, 11.5% of the time. The operator is busy 67% of their shift.
2. **Add a second operator** ([Operators](model:decisions.operators): 2). Output rises only to 21.4 parts an hour (+6%), and each operator is busy 34% of the time. The machines gain a little; the people lose half their work.
3. **Move the machines apart** ([Distance between the machines](model:decisions.distance): 50 m). With one operator, output drops to 18.1 parts an hour and the operator spends 24% of the shift walking. With two operators, distance changes nothing: each one stays at their own machine.

## The pages

- [The concept](docs/the-concept.md): machine interference, and why people and machines can't both be busy.
- [In SimuLancer](docs/in-simulancer.md): how the model says it, property by property.
- [Experiments](docs/experiments.md): each decision on the Simulation page, with the numbers from this template's runs.
- [Where it shows up](docs/where-it-shows-up.md): the other templates that share people between servers.
