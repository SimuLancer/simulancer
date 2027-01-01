# Installation

!!! note "These pages describe 1.0, now a release candidate"
    `pip install --pre simulancer` installs it. Without `--pre`, pip installs v0.11.0, which reads the earlier file format, without the names used here.

```sh
pip install simulancer            # or: uv add simulancer
pip install "simulancer[plot]"    # with matplotlib, to draw a line's V-graph
```

## The SimuLancer binary

The package runs SimuLancer's `simulancer` binary. It looks for it, in order:

1. at `SIMULANCER_BIN`, if set;
2. on `PATH`;
3. where `simulancer.install()` puts it.

The easiest is to let the package download it:

```python
import simulancer

simulancer.install()  # the release this package is tested with, for this computer
```

`install` downloads the release archive from [GitHub](https://github.com/castle-suite/SimuLancer/releases), checks it against its published SHA-256, and keeps only the binary in your cache folder (`~/.cache/simulancer` on Linux, `~/Library/Caches/simulancer` on macOS, `%LOCALAPPDATA%\simulancer` on Windows, or `SIMULANCER_CACHE`). Releases exist for Linux (x86_64), Windows (x86_64) and macOS (Intel and Apple silicon); elsewhere, [build SimuLancer from source](../getting-started.md) and set `SIMULANCER_BIN`.

The package and SimuLancer are released together, with the same version: simulancer 1.0.0 is tested with SimuLancer 1.0.0, and `install()` downloads it. A pre-release is written each language's way: SimuLancer 1.0.0-rc.1 is 1.0.0rc1 for pip, which installs it only with `--pre`. Another SimuLancer 1.x works too, as long as it has what you call; an older one is refused, since it reads another model format.

## From the repository

```sh
git clone https://github.com/castle-suite/SimuLancer.git
cd SimuLancer
cargo build -p simulancer
cd python
SIMULANCER_BIN=../target/debug/simulancer uv run pytest
```
