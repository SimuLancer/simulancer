"""A SimuLancer model and the changes made to it from Python."""

from __future__ import annotations

import copy
import io
import os
import re
import tempfile
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from ruamel.yaml import YAML

from ._engine import Engine, find_engine
from ._results import Comparison, Results

SCENARIO_FORMAT = "simulancer-scenario/0.1"


def _yaml() -> YAML:
    y = YAML()  # round trip, YAML 1.2: keeps order, comments and quoting
    y.preserve_quotes = True
    y.width = 4096
    return y


def _step(node: Any, key: str, path: str, done: list[str]) -> Any:
    where = ".".join(done) or "the model"
    if isinstance(node, list):
        if not key.isdigit() or int(key) >= len(node):
            raise KeyError(f"`{where}` has {len(node)} items; `{key}` isn't one of them ({path})")
        return int(key)
    if isinstance(node, Mapping):
        return key
    raise KeyError(f"`{where}` is a value, not a map or list ({path})")


def _set(tree: Any, path: str, value: Any) -> None:
    """Sets the value at a dotted path, as a scenario's change does."""
    keys = path.split(".")
    node, done = tree, []
    for key in keys[:-1]:
        k = _step(node, key, path, done)
        if isinstance(node, Mapping) and k not in node:
            has = ", ".join(map(str, node)) or "nothing"
            raise KeyError(f"`{'.'.join(done) or 'the model'}` has no `{key}` (it has: {has})")
        node, done = node[k], [*done, key]
    node[_step(node, keys[-1], path, done)] = value


def _get(tree: Any, path: str) -> Any:
    node, done = tree, []
    for key in path.split("."):
        k = _step(node, key, path, done)
        if isinstance(node, Mapping) and k not in node:
            has = ", ".join(map(str, node)) or "nothing"
            raise KeyError(f"`{'.'.join(done) or 'the model'}` has no `{key}` (it has: {has})")
        node, done = node[k], [*done, key]
    return node


def _slug(text: str) -> str:
    """A name SimuLancer accepts: letters, digits, `_` and `-`, starting with a letter or `_`."""
    slug = re.sub(r"[^a-zA-Z0-9_-]+", "-", text).strip("-") or "model"
    return slug if re.match(r"[a-zA-Z_]", slug) else f"_{slug}"


def _plain(node: Any) -> Any:
    """ruamel's round-trip types as plain dicts, lists and scalars."""
    if isinstance(node, Mapping):
        return {str(k): _plain(v) for k, v in node.items()}
    if isinstance(node, list):
        return [_plain(v) for v in node]
    if isinstance(node, str):
        return str(node)
    if isinstance(node, bool):
        return bool(node)
    if isinstance(node, int):
        return int(node)
    if isinstance(node, float):
        return float(node)
    return node


class Model:
    """A SimuLancer model file, with changes made from Python.

    The file itself is never modified: changes are kept here and, to run, written to a
    scenario file whose base is the model (so data files and the layout next to it
    still work). :meth:`save` writes a whole model with the changes applied.

    Parameters
    ----------
    path : str or PathLike
        A model file, or a scenario file (its base model and changes are read).
    changes : mapping, optional
        Changes by dotted path, as in a scenario: ``{"servers.lathe.capacity": 2}``.

    Examples
    --------
    >>> line = Model("line.yaml")
    >>> line.set("queues.buffer.capacity", 20)  # doctest: +SKIP
    """

    def __init__(self, path: str | os.PathLike, changes: Mapping[str, Any] | None = None):
        path = Path(path).resolve()
        data = _yaml().load(path.read_text(encoding="utf-8"))
        self._changes: dict[str, Any] = {}
        if isinstance(data, Mapping) and str(data.get("format", "")).startswith(
            "simulancer-scenario/"
        ):
            self.path = (path.parent / str(data["base"])).resolve()
            self._changes.update(_plain(data.get("changes") or {}))
        else:
            self.path = path
        self._changes.update(changes or {})

    # --- reading -------------------------------------------------------------------

    @property
    def changes(self) -> dict[str, Any]:
        """The changes made to the model file, by dotted path."""
        return dict(self._changes)

    def tree(self) -> dict[str, Any]:
        """The model as plain dicts and lists, with the changes applied."""
        tree = _plain(_yaml().load(self.path.read_text(encoding="utf-8")))
        for path, value in self._changes.items():
            _set(tree, path, copy.deepcopy(value))
        return tree

    def get(self, path: str) -> Any:
        """The value at a dotted path (``"servers.lathe.process_time"``), changes included."""
        return _get(self.tree(), path)

    @property
    def name(self) -> str:
        """The model's ``name``."""
        return str(self.tree().get("name", self.path.stem))

    # --- changing ------------------------------------------------------------------

    def set(self, path: str, value: Any) -> Model:
        """Changes the value at a dotted path, as a scenario does, and returns the model.

        The last part of the path can be a key the model doesn't set yet
        (``"servers.lathe.capacity"``); the rest must exist.
        """
        _set(self.tree(), path, copy.deepcopy(value))  # fails here, on a wrong path
        self._changes[path] = value
        return self

    def with_changes(self, changes: Mapping[str, Any]) -> Model:
        """A copy of the model with more changes; this one stays as it is."""
        other = copy.copy(self)
        other._changes = dict(self._changes)
        for path, value in changes.items():
            other.set(path, value)
        return other

    def __repr__(self) -> str:
        more = f", {len(self._changes)} changes" if self._changes else ""
        return f"Model({str(self.path)!r}{more})"

    # --- files ---------------------------------------------------------------------

    def scenario(self, name: str | None = None, seed: int | None = None) -> str:
        """The model's changes as a scenario file's text, with the model as its base.

        ``name`` is made a valid SimuLancer name (``"bigger buffer"`` becomes
        ``"bigger-buffer"``).
        """
        changes = dict(self._changes)
        if seed is not None:
            changes["experiment.seed"] = seed
        doc = {
            "format": SCENARIO_FORMAT,
            "name": _slug(name or self.name),
            "base": self.path.as_posix(),
            "changes": changes,
        }
        out = io.StringIO()
        _yaml().dump(doc, out)
        return out.getvalue()

    def save(self, path: str | os.PathLike) -> Path:
        """Writes the whole model, changes applied, keeping the file's order and comments.

        Data files and the layout are read next to the model: copy them too if ``path``
        is in another folder.
        """
        yaml = _yaml()
        tree = yaml.load(self.path.read_text(encoding="utf-8"))
        for p, value in self._changes.items():
            _set(tree, p, copy.deepcopy(value))
        path = Path(path)
        with path.open("w", encoding="utf-8") as f:
            yaml.dump(tree, f)
        return path

    def _file(self, folder: str, name: str | None, seed: int | None) -> Path:
        """The file to give the binary: the model itself, or a scenario of it."""
        if not self._changes and seed is None:
            return self.path
        slug = _slug(name or self.name)
        path = Path(folder) / f"{slug}.yaml"
        n = 2
        while path.exists():
            path, n = Path(folder) / f"{slug}-{n}.yaml", n + 1
        path.write_text(self.scenario(name, seed), encoding="utf-8")
        return path

    # --- running -------------------------------------------------------------------

    def validate(self, engine: str | os.PathLike | Engine | None = None) -> str:
        """Checks the model with SimuLancer and returns what it understood.

        Raises
        ------
        ModelError
            With SimuLancer's messages when the model has errors.
        """
        engine = find_engine(engine)
        with tempfile.TemporaryDirectory() as folder:
            return engine.run("validate", self._file(folder, None, None))

    def run(
        self,
        replications: int | None = None,
        seed: int | None = None,
        threads: int | None = None,
        output_dir: str | os.PathLike | None = None,
        engine: str | os.PathLike | Engine | None = None,
    ) -> Results:
        """Runs the model's experiment.

        Parameters
        ----------
        replications : int, optional
            Instead of the model's ``experiment.replications``.
        seed : int, optional
            Instead of the model's ``experiment.seed``.
        threads : int, optional
            Threads to run replications on; all cores by default.
        output_dir : str or PathLike, optional
            Where SimuLancer writes its result files (the report, the replications, the
            event log). A new temporary folder by default.
        engine : str, PathLike or Engine, optional
            The binary to use; see :func:`find_engine`.

        Returns
        -------
        Results
        """
        engine = find_engine(engine)
        out = Path(output_dir) if output_dir else Path(tempfile.mkdtemp(prefix="simulancer-"))
        args: list[object] = []
        if replications is not None:
            args += ["--replications", replications]
        if threads is not None:
            args += ["--threads", threads]
        with tempfile.TemporaryDirectory() as folder:
            printed = engine.run("run", self._file(folder, None, seed), "--output-dir", out, *args)
        return Results(out, printed)

    def compare(self, scenario: Model | Mapping[str, Any], **options: Any) -> Comparison:
        """Compares this model with a scenario; see :func:`simulancer.compare`."""
        return compare(self, scenario, **options)


def compare(
    base: Model | str | os.PathLike,
    scenario: Model | str | os.PathLike | Mapping[str, Any],
    replications: int | None = None,
    seed: int | None = None,
    threads: int | None = None,
    output_dir: str | os.PathLike | None = None,
    name: str | None = None,
    engine: str | os.PathLike | Engine | None = None,
) -> Comparison:
    """Compares a scenario with a base model on common random numbers.

    Both run the same replications with the same random numbers, so each result's
    difference gets a narrow confidence interval and a verdict: *higher*, *lower*, *no
    clear difference* or *identical*.

    Parameters
    ----------
    base : Model, str or PathLike
        The model as it is.
    scenario : Model, str, PathLike or mapping
        The other model, or changes to the base by dotted path.
    replications, seed, threads, output_dir, engine
        As in :meth:`Model.run`; the seed is set on both.
    name : str, optional
        The scenario's name in the results.

    Returns
    -------
    Comparison
    """
    base = base if isinstance(base, Model) else Model(base)
    if isinstance(scenario, Mapping):
        scenario = base.with_changes(scenario)
    elif not isinstance(scenario, Model):
        scenario = Model(scenario)
    engine = find_engine(engine)
    out = Path(output_dir) if output_dir else Path(tempfile.mkdtemp(prefix="simulancer-"))
    args: list[object] = []
    if replications is not None:
        args += ["--replications", replications]
    if threads is not None:
        args += ["--threads", threads]
    if name is None and scenario.path == base.path:
        name = f"{base.name}-changed"
    with tempfile.TemporaryDirectory() as folder:
        printed = engine.run(
            "compare",
            base._file(folder, None, seed),
            scenario._file(folder, name, seed),
            "--output-dir",
            out,
            *args,
        )
    return Comparison(out, printed)
