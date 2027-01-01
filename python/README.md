<p align="center"><img src="https://raw.githubusercontent.com/SimuLancer/simulancer/main/docs/assets/readme-banner.webp" alt="SimuLancer" width="100%"></p>

**SimuLancer from Python.** Build, run, compare and calibrate [SimuLancer](https://github.com/SimuLancer/simulancer) models from a notebook or a script, with results as pandas DataFrames. The package is an interface: SimuLancer's binary does the simulating, and every number comes from it.

```python
import simulancer

simulancer.install()  # once: downloads SimuLancer's binary and checks it (or put it on PATH)

line = simulancer.Model("line.yaml")
line.run(replications=30).mean("shipping", "throughput")  # parts per hour

comparison = simulancer.compare(line, {"queues.buffer.capacity": 20})
comparison.measures  # each result's difference, its confidence interval and a verdict
```

**Documentation:** [simulancer.github.io/simulancer/docs/python](https://simulancer.github.io/simulancer/docs/python/)

The package is developed with SimuLancer, in the [`python` folder](https://github.com/SimuLancer/simulancer/tree/main/python) of its repository, and released with it, with the same version. [CONTRIBUTING.md](https://github.com/SimuLancer/simulancer/blob/main/CONTRIBUTING.md) says how to test a change.

## License

MIT. SimuLancer itself is licensed under Apache 2.0 or MIT.
