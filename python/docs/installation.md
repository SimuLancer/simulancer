# Installation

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

`install` downloads the release archive from [GitHub](https://github.com/SimuLancer/simulancer/releases), checks it against its published SHA-256, and keeps only the binary in your cache folder (`~/.cache/simulancer` on Linux, `~/Library/Caches/simulancer` on macOS, `%LOCALAPPDATA%\simulancer` on Windows, or `SIMULANCER_CACHE`). Releases exist for Linux (x86_64), Windows (x86_64) and macOS (Intel and Apple silicon); elsewhere, [build SimuLancer from source](https://simulancer.github.io/simulancer/docs/getting-started/) and set `SIMULANCER_BIN`.

The package needs SimuLancer 0.3.0 or later; 0.4.0 for a line's V-graph (`results.line`); 0.7.0 to run models built or reduced from Python and to calibrate; 0.8.0 for Excel workbooks (`excel=True`); 0.9.0 for the run's warnings (`results.warnings`); 0.10.0 for variables and measures over time (`results.over_time`) and `simulancer.fit`; and 0.11.0 to change the limit of parts (`max_parts=`). `install()` downloads 0.11.0. A newer release than the one it was tested with works with a warning: until SimuLancer 1.0, its file formats may change.

The package's version follows SimuLancer's: simulancer 0.11 is made for SimuLancer 0.11 and installs it. Each new SimuLancer release (0.12, 0.13...) comes with a package release of the same number.

## From the repository

```sh
git clone https://github.com/SimuLancer/simulancer-python.git
cd simulancer-python
uv sync --dev
uv run pytest      # downloads the binary on the first run, unless one is found
```
