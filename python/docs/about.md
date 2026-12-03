# About

## License

The package is licensed under the [MIT license](https://github.com/SimuLancer/simulancer-python/blob/main/LICENSE). SimuLancer, the engine it runs, is licensed under Apache 2.0 or MIT, at your option.

## History

This repository started in 2022 as **siamese-optimizer** (*Simulation of Assembly and Manufacturing Lines*), a Python package that simulated lines on SimPy and drew them with NetworkX. Its goal was already the one here: suggest machine speeds and buffer sizes for a line. Versions 0.0.1 and 0.0.2 are still on [PyPI](https://pypi.org/project/siamese-optimizer/) and tagged here.

In 2026 it moved to the SimuLancer organization and restarted as `simulancer`: an interface to SimuLancer, which simulates and draws the line. siamese's line-design ideas went into SimuLancer itself: a line's V-graph ([SimuLancer#158](https://github.com/SimuLancer/simulancer/issues/158)) and an optimizer for speeds and buffers ([SimuLancer#159](https://github.com/SimuLancer/simulancer/issues/159)), so the app, its command line and this package share them.

## Contributing

Questions, bugs and ideas go to the [issue tracker](https://github.com/SimuLancer/simulancer-python/issues). Each phase of the plan is an issue.
