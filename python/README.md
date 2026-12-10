<p align="center"><img src="https://raw.githubusercontent.com/SimuLancer/simulancer-python/main/.github/readme-banner.webp" alt="SimuLancer" width="100%"></p>

**SimuLancer from Python.** Build, run, compare and calibrate [SimuLancer](https://github.com/SimuLancer/simulancer) models from a notebook or a script, with results as pandas DataFrames. The package is an interface: SimuLancer's binary does the simulating, and every number comes from it.

> **Early development.** This repository was [`siamese-optimizer`](https://pypi.org/project/siamese-optimizer/), a line simulator on SimPy (2022). It restarts as `simulancer`, an interface to SimuLancer. Its line-design ideas went into SimuLancer itself: a line's V-graph ([SimuLancer#158](https://github.com/SimuLancer/simulancer/issues/158)) and an optimizer for speeds and buffers ([SimuLancer#159](https://github.com/SimuLancer/simulancer/issues/159)), which the package will read and call.

```python
import simulancer

simulancer.install()  # once: downloads SimuLancer's binary and checks it (or put it on PATH)

line = simulancer.Model("line.yaml")
line.run(replications=30).mean("shipping", "throughput")  # parts per hour

comparison = simulancer.compare(line, {"queues.buffer.capacity": 20})
comparison.measures  # each result's difference, its confidence interval and a verdict
```

**Documentation:** [simulancer.github.io/simulancer-python](https://simulancer.github.io/simulancer-python/)

## Development

```sh
uv sync --dev
uv run ruff check . && uv run ruff format --check .
uv run pytest      # downloads the binary on the first run, unless one is found
```

## License

MIT. SimuLancer itself is licensed under Apache 2.0 or MIT.
