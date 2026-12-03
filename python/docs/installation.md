# Installation

Nothing is on PyPI yet. Once the first release is out:

```sh
pip install simulancer            # or: uv add simulancer
pip install "simulancer[plot]"    # with matplotlib, for the V-graph
```

The package runs the `simulancer` binary, which it finds on `PATH` or at `SIMULANCER_BIN`. Install it from [SimuLancer's releases](https://simulancer.github.io/simulancer/getting-started/). A helper that downloads the right release for your platform and checks its checksum, `simulancer.install()`, comes with [phase 1](https://github.com/SimuLancer/simulancer-python/issues/2).

## From the repository

```sh
git clone https://github.com/SimuLancer/simulancer-python.git
cd simulancer-python
uv sync --dev
uv run pytest
```
