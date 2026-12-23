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

    @cached_property
    def expectations(self) -> pd.DataFrame:
        """The model's expected results (``expect:``), one row each, with ``met`` and the
        sentence SimuLancer prints. Empty when the model has none."""
        return pd.DataFrame(self.summary.get("expectations", []))

    @cached_property
    def observations(self) -> pd.DataFrame:
        """The real system's observed values (``observed:``) against the model's results,
        one row each: the observed and model means, the difference with its interval, and
        the verdict (``consistent``, ``close`` or ``off``). Empty when the model has none."""
        return pd.DataFrame(self.summary.get("observations", []))

    @cached_property
    def input_uncertainty(self) -> pd.DataFrame | None:
        """How much the observed data's sample size adds to each result's uncertainty,
        when the experiment asks for it (``experiment.input_uncertainty``): the run's own
        half width, the half width with the data's uncertainty, and the data's share of
        the variance. ``None`` otherwise."""
        data = self.summary.get("input_uncertainty")
        return pd.DataFrame(data["rows"]) if data else None

    @property
    def warmup_check(self) -> dict[str, Any] | None:
        """The warm-up check (Welch's method and the MSER rule), as in the report."""
        return self.summary.get("warmup_check")

    @property
    def precision_check(self) -> dict[str, Any] | None:
        """Whether the replications were enough for the key results' precision."""
        return self.summary.get("precision_check")

    @property
    def warnings(self) -> list[str]:
        """Mistakes in the model that only its results show, as sentences, as the report
        and ``simulancer run`` give them: a queue in a match that never got a part, a
        measure followed over time that was undefined (a division by zero). Empty when
        there are none, and with SimuLancer before 0.9.0, which doesn't write them."""
        return list(self.summary.get("warnings") or [])

    @cached_property
    def events(self) -> pd.DataFrame | None:
        """The event log of one replication, one row per event, when the model asks for
        one (``event_log``); ``None`` otherwise."""
        parquet = self.output_dir / "events.parquet"
        if parquet.is_file():
            return pd.read_parquet(parquet)
        jsonl = self.output_dir / "events.jsonl"
        if jsonl.is_file():
            lines = jsonl.read_text(encoding="utf-8").splitlines()
            # The first line describes the run; the events follow.
            return pd.DataFrame([json.loads(x) for x in lines[1:] if x.strip()])
        return None

    @cached_property
    def over_time(self) -> pd.DataFrame | None:
        """The model's variables and ``track`` measures over the whole run, warm-up
        included, as the report's *Over time* chart draws them: one row per series and
        stretch of the run (a 120th of it, or a day with shifts), with ``start`` and
        ``end`` in seconds and ``mean``, the series' mean in that stretch averaged across
        replications (NaN where it was never defined). ``kind`` is ``variable`` or
        ``measure``; ``unit`` is ``number``, ``share`` (a condition: 1 while it holds) or
        ``time`` (seconds). ``None`` when the model has neither, and with SimuLancer
        before 0.10.0, which doesn't write ``over_time.json``."""
        path = self.output_dir / "over_time.json"
        if not path.is_file():
            return None
        data = json.loads(path.read_text(encoding="utf-8"))
        width = data["bin"]
        rows = [
            {
                "kind": s["kind"],
                "name": s["name"],
                "unit": s["unit"],
                "start": i * width,
                "end": (i + 1) * width,
                "mean": float("nan") if mean is None else mean,
            }
            for s in data["series"]
            for i, mean in enumerate(s["mean"])
        ]
        columns = ["kind", "name", "unit", "start", "end", "mean"]
        return pd.DataFrame(rows, columns=columns)

    @property
    def report(self) -> Path:
        """The HTML report, to open in a browser."""
        return self.output_dir / "report.html"

    @property
    def excel(self) -> Path | None:
        """``results.xlsx``, every measure and every replication as an Excel workbook,
        when the run was asked for one (``run(excel=True)``); ``None`` otherwise."""
        path = self.output_dir / "results.xlsx"
        return path if path.is_file() else None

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

    @property
    def excel(self) -> Path | None:
        """``comparison.xlsx``, every measure of both with their difference and its
        interval, when the comparison was asked for one (``compare(..., excel=True)``);
        ``None`` otherwise."""
        path = self.output_dir / "comparison.xlsx"
        return path if path.is_file() else None

    def __repr__(self) -> str:
        d = self.data
        return f"Comparison({d['base']!r} vs {d['scenario']!r}, {d['replications']} replications)"


class Calibration:
    """What :meth:`Model.calibrate` found, read from ``calibration.json``.

    Attributes
    ----------
    output_dir : Path
        The folder with ``calibration.json``.
    text : str
        What ``simulancer calibrate`` printed.
    """

    def __init__(self, output_dir: Path, model: Any, text: str = ""):
        self.output_dir = Path(output_dir)
        self.text = text
        self._model = model

    @cached_property
    def data(self) -> dict[str, Any]:
        """``calibration.json`` as it is."""
        return json.loads((self.output_dir / "calibration.json").read_text(encoding="utf-8"))

    @property
    def changes(self) -> dict[str, Any]:
        """The calibrated values by dotted path, written as in the model (``"7.5 min"``)."""
        return dict(self.data["changes"])

    @property
    def model(self) -> Any:
        """The model with the calibrated values, to run or compare."""
        return self._model.with_changes(self.changes)

    @property
    def parameters(self) -> pd.DataFrame:
        """One row per number varied: its path, limits, unit, and the value it started
        from and the one found."""
        return pd.DataFrame(self.data["parameters"])

    @property
    def distance(self) -> tuple[float, float]:
        """The distance to the observed values before and after: the sum of the observed
        results' squared relative errors."""
        return (self.data["distance_before"], self.data["distance"])

    @property
    def runs(self) -> int:
        """How many candidates were run."""
        return int(self.data["runs"])

    @cached_property
    def observed(self) -> pd.DataFrame:
        """One row per observed result: the observed mean, the model's before and after,
        and the verdict before and after."""
        rows = []
        for o in self.data["observed"]:
            before, after = o["before"], o["after"]
            rows.append(
                {
                    "object": before["object"],
                    "measure": before["measure"],
                    "unit": before["unit"],
                    "observed": before["observed_mean"],
                    "before": before["model_mean"],
                    "after": after["model_mean"],
                    "verdict_before": before["verdict"],
                    "verdict_after": after["verdict"],
                }
            )
        return pd.DataFrame(rows)

    def __repr__(self) -> str:
        before, after = self.distance
        return f"Calibration({self.runs} runs, distance {before:.4g} -> {after:.4g})"
