# Part types (`entities`)

Sources create these. Process times and routing can differ by type.

```yaml
entities:
  frame: {}
  wheel: {}
```

A model has at least one part type. With several, sources can create a mix, and servers can take different times and send each type its own way. Results then include, for each sink, the throughput and time in system of each type.
