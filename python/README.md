<p align="center"><img src="https://raw.githubusercontent.com/SimuLancer/simulancer-python/main/.github/readme-banner.webp" alt="SimuLancer" width="100%"></p>

**SimuLancer from Python.** Run and compare [SimuLancer](https://github.com/SimuLancer/simulancer) models from a notebook, with results as pandas DataFrames, and design production lines (machine speeds and the buffers between them) by the V-graph, with SimuLancer as the engine.

> **Early development.** This repository was [`siamese-optimizer`](https://pypi.org/project/siamese-optimizer/), a line simulator on SimPy (2022). It restarts as `simulancer`, built on SimuLancer instead of its own engine. Nothing is released yet. The plan, one phase at a time:
>
> 1. [Restart the repository as the `simulancer` package](https://github.com/SimuLancer/simulancer-python/issues/1)
> 2. [Run and compare SimuLancer models from Python](https://github.com/SimuLancer/simulancer-python/issues/2)
> 3. [The line and its V-graph](https://github.com/SimuLancer/simulancer-python/issues/3)
> 4. [Optimize machine speeds and buffers](https://github.com/SimuLancer/simulancer-python/issues/4)

**Documentation:** [simulancer.github.io/simulancer-python](https://simulancer.github.io/simulancer-python/)

## Development

```sh
uv sync --dev
uv run ruff check . && uv run ruff format --check .
uv run pytest
```

## License

MIT. SimuLancer itself is licensed under Apache 2.0 or MIT.
