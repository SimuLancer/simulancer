"""A run's V-graph, as SimuLancer computed it (the ``line`` section of ``summary.json``)."""

from __future__ import annotations

from functools import cached_property
from typing import Any

import pandas as pd


class Line:
    """The V-graph of a serial line: machines in order, the bottleneck, the buffers.

    SimuLancer computes everything; this only reads it. See SimuLancer's
    `The V-graph of a line <https://simulancer.github.io/simulancer/docs/methods/v-graph/>`_
    for what each number means. Rates are in parts per hour and times in seconds.

    Attributes
    ----------
    data : dict
        The ``line`` section as it is.
    bottleneck : str or None
        The machine with the lowest rate after failures; ``None`` when a rate isn't
        known (a process time by part type).
    bottleneck_measured : str or None
        The machine the run found working (busy or failed) the largest share of the time.
    throughput : float or None
        The line's measured throughput, in parts per hour.
    arrivals : float or None
        The parts per hour the source sends, when its rate is fixed.
    """

    def __init__(self, data: dict[str, Any]):
        self.data = data
        self.bottleneck = data.get("bottleneck")
        self.bottleneck_measured = data.get("bottleneck_measured")
        self.throughput = data.get("throughput")
        self.arrivals = data.get("arrivals")

    @cached_property
    def machines(self) -> pd.DataFrame:
        """One row per machine, in line order: ``nominal_rate`` (while working),
        ``availability``, ``effective_rate`` (after failures), ``mean_repair``,
        ``between_stops``, and the measured ``busy``, ``blocked``, ``failed`` and
        ``idle`` shares."""
        return pd.DataFrame(self.data["machines"])

    @cached_property
    def buffers(self) -> pd.DataFrame:
        """One row per buffer, from the source to the sink: its ``capacity`` in parts
        and ``time`` of the bottleneck's output. For a buffer between machines, the
        ``side`` of the bottleneck it's on, the ``machine`` whose stops it absorbs, the
        parts an average stop ``needed``, whether it's ``covered``, the ``recovery``
        time and whether it's ``in_time`` (otherwise empty)."""
        rows = []
        for b in self.data["buffers"]:
            row = {k: v for k, v in b.items() if k != "protects"}
            row.update(b.get("protects") or {})
            rows.append(row)
        columns = ["name", "kind", "from", "to", "capacity", "time", "side", "machine"]
        columns += ["needed", "covered", "recovery", "in_time"]
        return pd.DataFrame(rows).reindex(columns=columns)

    def plot(self, ax: Any = None) -> Any:
        """Draws the V-graph with matplotlib (``pip install "simulancer[plot]"``).

        The rate after failures makes the V; the rate while working is dashed; the
        measured throughput and the arrivals are horizontal lines. The gaps between
        machines are the buffers, in time of the bottleneck's output, labeled below.

        Parameters
        ----------
        ax : matplotlib Axes, optional
            Where to draw; a new figure by default.

        Returns
        -------
        matplotlib Axes
        """
        try:
            import matplotlib.pyplot as plt
        except ImportError as e:  # pragma: no cover - depends on the extra
            raise ImportError('Drawing needs matplotlib: pip install "simulancer[plot]"') from e
        if ax is None:
            _, ax = plt.subplots(figsize=(9, 4.5))
        machines = self.data["machines"]
        inner = self.data["buffers"][1:-1]
        # Gaps proportional to the buffers' time, at least a fifth of the widest;
        # a buffer without a limit is as wide as the widest.
        times = [b["time"] for b in inner]
        known = [t for t in times if t is not None]
        widest = max(known) if known else 1.0
        gaps = [max(t if t is not None else widest, widest / 5) for t in times]
        xs = [0.0]
        for g in gaps:
            xs.append(xs[-1] + g)

        def series(key: str) -> tuple[list[float], list[float]]:
            pts = [(x, m[key]) for x, m in zip(xs, machines, strict=True) if m[key] is not None]
            return [p[0] for p in pts], [p[1] for p in pts]

        ax.plot(
            *series("nominal_rate"),
            ls="--",
            color="0.35",
            marker="o",
            mfc="white",
            lw=1.5,
            label="Rate while working",
        )
        ax.plot(
            *series("effective_rate"),
            color="#2a78d6",
            marker="o",
            lw=2,
            label="Rate after failures",
        )
        if self.throughput is not None:
            ax.axhline(self.throughput, color="black", lw=1.2, label="Measured throughput")
        if self.arrivals is not None:
            ax.axhline(self.arrivals, color="0.55", lw=1.2, ls=":", label="Arrivals")
        for x, m in zip(xs, machines, strict=True):
            if m["name"] == self.bottleneck and m["effective_rate"] is not None:
                ax.plot([x], [m["effective_rate"]], "o", ms=11, color="#2a78d6", mec="white", mew=2)
        ax.set_xticks(
            xs,
            [
                m["name"] + ("\nbottleneck" if m["name"] == self.bottleneck else "")
                for m in machines
            ],
        )
        for k, b in enumerate(inner):
            p = b.get("protects")
            warn = p is not None and (not p["covered"] or p["in_time"] is False)
            size = (
                "no limit"
                if b["capacity"] is None
                else f"{b['capacity']} · {b['time'] / 60:.1f} min"
            )
            ax.annotate(
                f"{'⚠ ' if warn else ''}{b['name']}\n{size}",
                ((xs[k] + xs[k + 1]) / 2, 0),
                xycoords=("data", "axes fraction"),
                xytext=(0, -38),
                textcoords="offset points",
                ha="center",
                va="top",
                fontsize=8,
                color="0.3",
            )
        ax.set_ylabel("parts per hour")
        ax.set_title("V-graph")
        ax.grid(axis="y", color="0.9")
        ax.spines[["top", "right"]].set_visible(False)
        ax.legend(
            loc="upper center", bbox_to_anchor=(0.5, -0.28), ncol=4, frameon=False, fontsize=8
        )
        return ax

    def __repr__(self) -> str:
        names = " → ".join(m["name"] for m in self.data["machines"])
        return f"Line({names}, bottleneck={self.bottleneck!r})"
