"""What a run or a comparison wrote, as DataFrames."""

from __future__ import annotations

import json
from functools import cached_property
from pathlib import Path
from typing import Any

import pandas as pd

from ._line import Line


class Results:
    """The results of a run, read from the files SimuLancer wrote.

    Attributes
    ----------
    output_dir : Path
        The folder with SimuLancer's files: ``report.html``, ``summary.json``,
        ``replications.parquet`` and, when the model asks for it, the event log.
    text : str
        What ``simulancer run`` printed.
    """

    def __init__(self, output_dir: Path, text: str = ""):
        self.output_dir = Path(output_dir)
        self.text = text

    @cached_property
    def summary(self) -> dict[str, Any]:
        """``summary.json``: the experiment, each measure's statistics and the checks."""
        return json.loads((self.output_dir / "summary.json").read_text(encoding="utf-8"))

    @cached_property
    def measures(self) -> pd.DataFrame:
        """One row per object and measure: the mean over replications with its confidence
        interval's half width, the standard deviation, minimum and maximum."""
        return pd.DataFrame(self.summary["measures"])

    @cached_property
    def replications(self) -> pd.DataFrame:
        """One row per replication, object and measure, with its value."""
        return pd.read_parquet(self.output_dir / "replications.parquet")

    @cached_property
    def line(self) -> Line | None:
        """The line's V-graph, when the model is a serial line (SimuLancer 0.4.0 or
        later computes it); ``None`` otherwise."""
        data = self.summary.get("line")
        return Line(data) if data else None

    @property
    def report(self) -> Path:
        """The HTML report, to open in a browser."""
        return self.output_dir / "report.html"

    def mean(self, object: str, measure: str) -> float:
        """The mean of one measure of one object: ``results.mean("shipping", "throughput")``."""
        rows = self.measures[
            (self.measures["object"] == object) & (self.measures["measure"] == measure)
        ]
        if rows.empty:
            raise KeyError(f"no measure `{measure}` of `{object}` in the results")
        return float(rows["mean"].iloc[0])

    def __repr__(self) -> str:
        s = self.summary
        return f"Results({s['model']!r}, {s['replications']} replications, {self.output_dir})"


class Comparison:
    """A scenario compared with a base model, read from ``comparison.json``.

    Attributes
    ----------
    output_dir : Path
        The folder with ``comparison.json``.
    text : str
        What ``simulancer compare`` printed, the verdicts in words.
    """

    def __init__(self, output_dir: Path, text: str = ""):
        self.output_dir = Path(output_dir)
        self.text = text

    @cached_property
    def data(self) -> dict[str, Any]:
        """``comparison.json`` as it is."""
        return json.loads((self.output_dir / "comparison.json").read_text(encoding="utf-8"))

    @cached_property
    def measures(self) -> pd.DataFrame:
        """One row per object and measure: the base's and the scenario's means, the
        difference (scenario minus base) with its confidence interval's half width, and
        the verdict (``higher``, ``lower``, ``no clear difference`` or ``identical``)."""
        rows = []
        for m in self.data["measures"]:
            rows.append(
                {
                    "object_type": m["object_type"],
                    "object": m["object"],
                    "measure": m["measure"],
                    "unit": m["unit"],
                    "base": m["base"]["mean"],
                    "scenario": m["scenario"]["mean"],
                    "difference": m["difference"]["mean"],
                    "half_width": m["difference"]["half_width"],
                    "verdict": m["verdict"],
                }
            )
        return pd.DataFrame(rows)

    def __repr__(self) -> str:
        d = self.data
        return f"Comparison({d['base']!r} vs {d['scenario']!r}, {d['replications']} replications)"
