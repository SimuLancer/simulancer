"""SimuLancer from Python.

Run and compare SimuLancer models with the ``simulancer`` binary as the engine, and
design production lines by the V-graph. The plan, one phase at a time, is in the
repository's issues; this release only sets the package up.
"""

from importlib.metadata import version

__version__ = version("simulancer")

__all__ = ["__version__"]
