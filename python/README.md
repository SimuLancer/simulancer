<p align="center"><img src="https://raw.githubusercontent.com/SimuLancer/simulancer-python/main/.github/readme-banner.webp" alt="SimuLancer" width="100%"></p>

**SimuLancer from Python.** Run and compare [SimuLancer](https://github.com/SimuLancer/simulancer) models from a notebook, with results as pandas DataFrames, and design production lines (machine speeds and the buffers between them) by the V-graph, with SimuLancer as the engine.

> **Early development.** This repository was [`siamese-optimizer`](https://pypi.org/project/siamese-optimizer/), a line simulator on SimPy (2022). It restarts as `simulancer`, built on SimuLancer instead of its own engine, one phase at a time: running and comparing models works ([#2](https://github.com/SimuLancer/simulancer-python/issues/2)); the line's V-graph ([#3](https://github.com/SimuLancer/simulancer-python/issues/3)) and the optimizer ([#4](https://github.com/SimuLancer/simulancer-python/issues/4)) come next.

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
