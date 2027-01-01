"""SimuLancer from Python.

Build, change, run, compare and calibrate SimuLancer models, and fit distributions to
data, with the ``simulancer`` binary as the engine; get the results as pandas DataFrames.
"""

from importlib.metadata import version

from ._engine import (
    MIN_VERSION,
    TESTED_VERSION,
    Engine,
    EngineError,
    EngineNotFound,
    ModelError,
    SimulancerError,
    find_engine,
)
from ._fit import Fit, fit
from ._install import cache_dir, install
from ._line import Line
from ._model import Model, compare
from ._results import Calibration, Comparison, Results

__version__ = version("simulancer")

__all__ = [
    "MIN_VERSION",
    "TESTED_VERSION",
    "Calibration",
    "Comparison",
    "Engine",
    "Line",
    "EngineError",
    "EngineNotFound",
    "Fit",
    "Model",
    "ModelError",
    "Results",
    "SimulancerError",
    "__version__",
    "cache_dir",
    "compare",
    "find_engine",
    "fit",
    "install",
]
