# Distributions (`distributions`)

Time distributions with a name, defined once and used by several objects: change one here and every object that uses it changes. Each object still draws its own random numbers.

A distribution several objects share can be defined once, with a name, under `distributions:`, and used by that name in place of one written out:

```yaml
distributions:
  machining: "triangular(1 min, 1.4 min, 2.1 min)"
  service: "empirical(file: data/service.csv, column: minutes, unit: min)"
servers:
  lathe_a: { process_time: machining }
  lathe_b: { process_time: machining }
  desk: { process_time: { walk_in: service, appointment: "4 min" } }
```

- **Any time distribution** can be named: process times (one, or one per part type), interarrival times, failures' uptime and downtime, changeovers, patience, restocking lead times, and vehicles' loading and unloading. Group sizes and formulas take distributions written out.
- **Shared definition, separate random numbers:** each object still draws from its own stream, so two machines using `machining` don't draw the same times, and changing one object's stream doesn't move the other's.
- **One change, every use:** a scenario that changes `distributions.machining`, or a decision option that does, changes it in every object that uses it.
- **Checks:** an unknown name is an error at the field, listing the model's distributions. A mistake in a definition is reported once, at the definition. A name follows the usual rule (letters, digits, `_` and `-`, starting with a letter or `_`). An unused distribution is fine.
- **On the Modeling page:** they're under **Definitions › Distributions**, each edited with the same control as any time field, with who uses it. In a time field, **One of the model's distributions** picks one.
