"""Suggesting a distribution for observed durations, through ``simulancer fit``."""

from __future__ import annotations

import json
import os
import tempfile
from collections.abc import Iterable
from pathlib import Path
from typing import Any

import pandas as pd

from ._engine import Engine, EngineError, find_engine, supports

UNITS = ("s", "min", "h", "d")


class Fit:
    """The distributions that fit some observed durations, best first.

    Attributes
    ----------
    data : dict
        What ``simulancer fit --json`` printed, as it is.
    """

    def __init__(self, data: dict[str, Any]):
        self.data = data

    @property
    def best(self) -> str | None:
        """The best fit as a model takes it, ready to paste:
        ``"lognormal(mean: 4.593 min, sd: 3.057 min)"``."""
        return self.data.get("best")

    @property
    def candidates(self) -> pd.DataFrame:
        """One row per distribution, best (smallest KS distance) first: the expression,
        the KS distance ``ks``, its optimistic p-value ``p``, and the distribution's
        ``mean`` and ``sd`` in :attr:`unit`."""
        return pd.DataFrame(
            self.data["candidates"], columns=["expression", "ks", "p", "mean", "sd"]
        )

    @property
    def empirical(self) -> str | None:
        """The values as they are, as ``empirical(...)``; ``None`` above 1,000 values,
        where it would make the model unreadable."""
        return self.data.get("empirical")

    @property
    def warnings(self) -> list[str]:
        """A best fit far from the data, or too few values to tell distributions apart."""
        return list(self.data.get("warnings") or [])

    @property
    def unit(self) -> str:
        """The unit of the values, the means and the expressions."""
        return self.data["unit"]

    @property
    def count(self) -> int:
        """How many values were fitted."""
        return self.data["count"]

    @property
    def summary(self) -> dict[str, float]:
        """The data's own mean, standard deviation, minimum and maximum, in :attr:`unit`."""
        return {k: self.data[k] for k in ("mean", "sd", "min", "max")}

    def __repr__(self) -> str:
        return f"Fit({self.count} values, best {self.best!r})"


def fit(
    data: str | os.PathLike | Iterable[float],
    column: str | int | None = None,
    unit: str = "min",
    engine: str | os.PathLike | Engine | None = None,
) -> Fit:
    """Suggests a distribution for observed durations, as SimuLancer's ``fit`` command
    and the Modeling page's *Fit from data* do.

    Parameters
    ----------
    data : str, PathLike or iterable of numbers
        A CSV file, a plain list with one value per line or an Excel workbook
        (``"times.xlsx#Sheet"`` for a sheet), or the values themselves: a list, a NumPy
        array or a pandas Series.
    column : str or int, optional
        The file's column, by header name or position (1 is the first). Needed when the
        file has more than one.
    unit : str, default "min"
        The unit the values are in: ``s``, ``min``, ``h`` or ``d``.
    engine : str, PathLike or Engine, optional
        The binary to use; see :func:`find_engine`.

    Returns
    -------
    Fit
    """
    if unit not in UNITS:
        raise ValueError(f"unit is one of {', '.join(UNITS)}, got {unit!r}")
    engine = find_engine(engine)
    if not supports(engine, "fit", "--json"):
        raise EngineError(
            f"SimuLancer {engine.version} can't fit from Python: it needs `fit --json`, "
            "from a later release (simulancer.install() downloads one)."
        )
    args: list[object] = ["--unit", unit, "--json"]
    if column is not None:
        args += ["--column", column]
    if isinstance(data, (str, os.PathLike)):
        return Fit(json.loads(engine.run("fit", Path(data), *args)))
    values = [float(v) for v in data]
    values = [v for v in values if v == v]  # NaN: a missing value
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "values.txt"
        path.write_text("".join(f"{v!r}\n" for v in values), encoding="utf-8")
        result = json.loads(engine.run("fit", path, *args))
    result["file"] = None
    return Fit(result)
