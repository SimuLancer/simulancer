# Part types (`entities`)

Sources create these. Process times and routing can differ by type.

```yaml
entities:
  frame: {}
  wheel: {}
```

A model has at least one part type. With several, sources can create a mix, and servers can take different times and send each type its own way. Results then include, for each sink, the throughput and time in system of each type.

## Units inside a part

When a part holds several of what the results should be counted in (12 bottles in a case, 40 boxes on a pallet), give its type `units`:

```yaml
entities:
  case: { units: 12 }
  pallet: { units: 480 }
```

The model still moves parts: a case is one part on the conveyor and one at each machine. Once a type has more than one unit, the results add, beside their per-part figures:

| Result | |
|---|---|
| *units throughput* (each sink) | The units in the parts that left through it, at the same rate as its throughput. |
| *cost per unit* (model) | With `cost:` rates: the total cost over the units shipped. |
| *energy per unit (kWh)* (model) | With `energy:` on objects: the energy used over the units shipped. |

A type without `units` holds 1. On the Modeling page it's the number beside each part type, under *Part types*.
