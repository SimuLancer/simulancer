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

from ._engine import Engine, EngineError, ModelError, SimulancerError, find_engine, supports
from ._results import Calibration, Comparison, Results

SCENARIO_FORMAT = "simulancer-scenario/0.1"
MODEL_FORMAT = "simulancer/0.1"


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


_SET, _REMOVE = "set", "remove"


def _remove(tree: Any, path: str) -> None:
    """Removes the key or list item at a dotted path."""
    keys = path.split(".")
    parent = _get(tree, ".".join(keys[:-1])) if len(keys) > 1 else tree
    k = _step(parent, keys[-1], path, keys[:-1])
    if isinstance(parent, Mapping) and k not in parent:
        has = ", ".join(map(str, parent)) or "nothing"
        where = ".".join(keys[:-1]) or "the model"
        raise KeyError(f"`{where}` has no `{keys[-1]}` (it has: {has})")
    del parent[k]


def _missing(tree: Any, path: str) -> tuple[str, Any] | None:
    """For a path whose parents don't all exist: the first missing one, and the value that
    creates the rest (``servers.mill`` on a model without servers: ``servers``, a map with
    ``mill``). None when the parents exist."""
    keys = path.split(".")
    node = tree
    for i, key in enumerate(keys[:-1]):
        if isinstance(node, Mapping) and key not in node:
            return ".".join(keys[: i + 1]), keys[i + 1 :]
        node = node[_step(node, key, path, keys[:i])]
    return None


def _paths_by_line(text: str) -> dict[int, str]:
    """For a model file's text, the dotted path each line (1-based) starts."""
    found: dict[int, str] = {}

    def walk(node: Any, path: list[str]) -> None:
        if isinstance(node, Mapping):
            for key, value in node.items():
                line = node.lc.key(key)[0] + 1
                found.setdefault(line, ".".join([*path, str(key)]))
                walk(value, [*path, str(key)])
        elif isinstance(node, list):
            for i, value in enumerate(node):
                line = node.lc.item(i)[0] + 1
                found.setdefault(line, ".".join([*path, str(i)]))
                walk(value, [*path, str(i)])

    walk(_yaml().load(text), [])
    return found


def _explained(error: ModelError, written: Path) -> ModelError:
    """SimuLancer's message about a model the package wrote, with each line it points at
    named by its path in the model (the file itself was temporary)."""
    try:
        paths = _paths_by_line(written.read_text(encoding="utf-8"))
    except Exception:
        return error
    lines = []
    for line in str(error).splitlines():
        m = re.match(r"(\s*-->\s*)(.+):(\d+):(\d+)$", line)
        if m and Path(m.group(2)) == written:
            n = int(m.group(3))
            at = paths.get(n) or next(
                (paths[k] for k in sorted(paths, reverse=True) if k < n), None
            )
            line = (
                f"{m.group(1)}the model{f', at {at}' if at else ''} (line {n} of the whole model)"
            )
        lines.append(line)
    return ModelError("\n".join(lines))


def _layout_of(path: Path | None) -> Path | None:
    if path is None:
        return None
    layout = path.with_name(f"{path.stem}.layout.yaml")
    return layout if layout.is_file() else None


class Model:
    """A SimuLancer model, read from a file or built from nothing, and changed from Python.

    The file itself is never modified: changes are kept here. To run, the whole model with
    its changes is written to a temporary file, and SimuLancer reads its data files from
    the model's folder. :meth:`save` writes the whole model with the changes applied.

    Parameters
    ----------
    path : str or PathLike
        A model file, or a scenario file (its base model and changes are read).
    changes : mapping, optional
        Changes by dotted path, as in a scenario: ``{"servers.lathe.capacity": 2}``.

    Attributes
    ----------
    path : Path or None
        The model file; ``None`` for a model built with :meth:`new`.
    folder : Path
        Where the model's data files (``file:``) are read from: the model file's folder,
        or the one given to :meth:`new`.

    Examples
    --------
    >>> line = Model("line.yaml")
    >>> line.set("queues.buffer.capacity", 20)  # doctest: +SKIP
    """

    def __init__(self, path: str | os.PathLike, changes: Mapping[str, Any] | None = None):
        path = Path(path).resolve()
        data = _yaml().load(path.read_text(encoding="utf-8"))
        self._start: Any = None
        self._ops: list[tuple[str, str, Any]] = []
        if isinstance(data, Mapping) and str(data.get("format", "")).startswith(
            "simulancer-scenario/"
        ):
            self.path: Path | None = (path.parent / str(data["base"])).resolve()
            self._ops += [(_SET, p, v) for p, v in _plain(data.get("changes") or {}).items()]
        else:
            self.path = path
        self.folder = self.path.parent
        for p, v in (changes or {}).items():
            self.set(p, v)

    @classmethod
    def new(cls, name: str, folder: str | os.PathLike | None = None) -> Model:
        """A model with nothing in it but its name, to build from Python.

        Parameters
        ----------
        name : str
            The model's ``name``.
        folder : str or PathLike, optional
            Where its data files (``file:``) are read from; the current folder by default.

        Examples
        --------
        >>> line = Model.new("line")
        >>> line.add("entities.part", {})  # doctest: +SKIP
        """
        return cls.from_dict({"format": MODEL_FORMAT, "name": name}, folder)

    @classmethod
    def from_dict(cls, tree: Mapping[str, Any], folder: str | os.PathLike | None = None) -> Model:
        """A model from a dict shaped like the model file, such as one a program builds.

        Parameters
        ----------
        tree : mapping
            The model, as the YAML file would read: ``{"format": "simulancer/0.1", ...}``.
        folder : str or PathLike, optional
            Where its data files (``file:``) are read from; the current folder by default.
        """
        model = cls.__new__(cls)
        model.path = None
        model.folder = Path(folder or ".").resolve()
        model._start = copy.deepcopy(_plain(dict(tree)))
        model._ops = []
        return model

    # --- reading -------------------------------------------------------------------

    @property
    def changes(self) -> dict[str, Any]:
        """The changes made, by dotted path (see :attr:`removed` for what was removed)."""
        out: dict[str, Any] = {}
        for op, path, value in self._ops:
            if op == _SET:
                out[path] = value
        return out

    @property
    def removed(self) -> list[str]:
        """The paths removed with :meth:`remove`, in order."""
        return [path for op, path, _ in self._ops if op == _REMOVE]

    def _round_trip(self) -> Any:
        """The model as ruamel's round-trip tree (comments and order kept), changes applied."""
        if self.path is None:
            tree = copy.deepcopy(self._start)
        else:
            tree = _yaml().load(self.path.read_text(encoding="utf-8"))
        for op, path, value in self._ops:
            if op == _SET:
                _set(tree, path, copy.deepcopy(value))
            else:
                _remove(tree, path)
        return tree

    def tree(self) -> dict[str, Any]:
        """The model as plain dicts and lists, with the changes applied."""
        return _plain(self._round_trip())

    def get(self, path: str) -> Any:
        """The value at a dotted path (``"servers.lathe.process_time"``), changes included."""
        return _get(self.tree(), path)

    @property
    def name(self) -> str:
        """The model's ``name``."""
        return str(self.tree().get("name", self.path.stem if self.path else "model"))

    # --- changing ------------------------------------------------------------------

    def set(self, path: str, value: Any) -> Model:
        """Changes the value at a dotted path, as a scenario does, and returns the model.

        The last part of the path can be a key the model doesn't set yet
        (``"servers.lathe.capacity"``); the rest must exist, so a misspelled path fails
        here. :meth:`add` creates what's missing.
        """
        _set(self.tree(), path, copy.deepcopy(value))  # fails here, on a wrong path
        self._ops.append((_SET, path, value))
        return self

    def add(self, path: str, value: Any) -> Model:
        """Sets the value at a dotted path, creating the maps on the way that the model
        doesn't have yet, and returns the model.

        ``model.add("servers.mill", {"process_time": "2 min"})`` adds a server, even to a
        model without ``servers``.
        """
        missing = _missing(self.tree(), path)
        if missing is None:
            return self.set(path, value)
        first, rest = missing
        nested = copy.deepcopy(value)
        for key in reversed(rest):
            nested = {key: nested}
        return self.set(first, nested)

    def remove(self, path: str) -> Model:
        """Removes the key or list item at a dotted path (an object, a property, a
        failure), and returns the model."""
        _remove(self.tree(), path)  # fails here, on a wrong path
        self._ops.append((_REMOVE, path, None))
        return self

    def with_changes(self, changes: Mapping[str, Any]) -> Model:
        """A copy of the model with more changes; this one stays as it is."""
        other = copy.copy(self)
        other._ops = list(self._ops)
        for path, value in changes.items():
            other.set(path, value)
        return other

    def __repr__(self) -> str:
        n = len(self._ops)
        more = f", {n} changes" if n else ""
        where = repr(str(self.path)) if self.path else f"new {self.name!r}"
        return f"Model({where}{more})"

    # --- files ---------------------------------------------------------------------

    def scenario(self, name: str | None = None, seed: int | None = None) -> str:
        """The model's changes as a scenario file's text, with the model as its base.

        ``name`` is made a valid SimuLancer name (``"bigger buffer"`` becomes
        ``"bigger-buffer"``).

        Raises
        ------
        ValueError
            For a model built with :meth:`new`, which has no file to be the base, or one
            with removals, which a scenario can't write.
        """
        if self.path is None:
            raise ValueError("a model built with Model.new has no file to be a scenario's base")
        if self.removed:
            raise ValueError(
                "a scenario only changes values; it can't remove " + ", ".join(self.removed)
            )
        changes = self.changes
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
        path = Path(path)
        with path.open("w", encoding="utf-8") as f:
            _yaml().dump(self._round_trip(), f)
        return path

    def _file(
        self, folder: str, name: str | None, seed: int | None, engine: Engine, command: str
    ) -> tuple[Path, list[object]]:
        """The file to give the binary, and the options it needs: the model itself; the
        whole model written to ``folder``, with ``--data-dir``; or, with a binary too old
        for that, a scenario of the model."""
        if self.path is not None and not self._ops and seed is None and name is None:
            return self.path, []
        if not supports(engine, command, "--data-dir"):
            if self.path is None or self.removed:
                raise EngineError(
                    f"SimuLancer {engine.version} can't run a model built or reduced from "
                    "Python: it needs the --data-dir option of a later release "
                    "(simulancer.install() downloads one)."
                )
            slug = _slug(name or self.name)
            path = _free(Path(folder), slug)
            path.write_text(self.scenario(name, seed), encoding="utf-8")
            return path, []
        tree = self._round_trip()
        if name is not None:
            tree["name"] = _slug(name)
        if seed is not None:
            if "experiment" not in tree:
                tree["experiment"] = {}
            tree["experiment"]["seed"] = seed
        path = _free(Path(folder), _slug(name or self.name))
        with path.open("w", encoding="utf-8") as f:
            _yaml().dump(tree, f)
        options: list[object] = ["--data-dir", self.folder]
        layout = _layout_of(self.path)
        if layout is not None and command in ("run", "validate"):
            options += ["--layout", layout]
        return path, options

    def _written(self, path: Path) -> list[Path]:
        """``[path]`` when it's a whole model the package wrote, not the model's own file
        or a scenario of it."""
        if path == self.path or "simulancer-scenario/" in path.read_text(encoding="utf-8"):
            return []
        return [path]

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
            path, options = self._file(folder, None, None, engine, "validate")
            return _run(engine, self._written(path), "validate", path, *options)

    def run(
        self,
        replications: int | None = None,
        seed: int | None = None,
        threads: int | None = None,
        output_dir: str | os.PathLike | None = None,
        excel: bool = False,
        engine: str | os.PathLike | Engine | None = None,
        max_parts: int | None = None,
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
        excel : bool, default False
            Also write ``results.xlsx``, every measure and every replication as an Excel
            workbook (:attr:`Results.excel`). Needs SimuLancer 0.8.0 or later.
        engine : str, PathLike or Engine, optional
            The binary to use; see :func:`find_engine`.
        max_parts : int, optional
            The most parts in the model at once: a run that passes it stops with an
            :class:`EngineError`, before parts piling up without end take all the memory.
            1,000,000 by default. Needs SimuLancer 0.11.0 or later.

        Returns
        -------
        Results
        """
        engine = find_engine(engine)
        out = Path(output_dir) if output_dir else Path(tempfile.mkdtemp(prefix="simulancer-"))
        args = _excel(engine, "run", excel) + _max_parts(engine, "run", max_parts)
        if replications is not None:
            args += ["--replications", replications]
        if threads is not None:
            args += ["--threads", threads]
        with tempfile.TemporaryDirectory() as folder:
            path, options = self._file(folder, None, seed, engine, "run")
            printed = _run(
                engine, self._written(path), "run", path, "--output-dir", out, *options, *args
            )
        return Results(out, printed)

    def compare(self, scenario: Model | Mapping[str, Any], **options: Any) -> Comparison:
        """Compares this model with a scenario; see :func:`simulancer.compare`."""
        return compare(self, scenario, **options)

    def calibrate(
        self,
        vary: Mapping[str, tuple[Any, Any]],
        replications: int | None = None,
        threads: int | None = None,
        engine: str | os.PathLike | Engine | None = None,
        max_parts: int | None = None,
    ) -> Calibration:
        """Finds the values of some numbers, within limits, that bring the model's results
        closest to what the real system did (the model's ``observed:`` values).

        Parameters
        ----------
        vary : mapping
            Each number's dotted path and its limits, written as in the model:
            ``{"servers.mill.failures.0.downtime": ("4 min", "20 min")}``.
        replications : int, optional
            Replications for each candidate, instead of the model's.
        threads : int, optional
            Threads to run replications on; all cores by default.
        engine : str, PathLike or Engine, optional
            The binary to use; see :func:`find_engine`.
        max_parts : int, optional
            As in :meth:`Model.run`.

        Returns
        -------
        Calibration
            The values found, the observed results before and after, and the model with
            the values (:attr:`Calibration.model`).
        """
        engine = find_engine(engine)
        if not supports(engine, "calibrate", "--output-dir"):
            raise EngineError(
                f"SimuLancer {engine.version} can't calibrate from Python: it needs "
                "calibrate --output-dir, from a later release (simulancer.install() downloads one)."
            )
        if not vary:
            raise ValueError("name at least one number to vary: {path: (low, high)}")
        args = _max_parts(engine, "calibrate", max_parts)
        for path, (low, high) in vary.items():
            args += ["--vary", f"{path}={low}..{high}"]
        if replications is not None:
            args += ["--replications", replications]
        if threads is not None:
            args += ["--threads", threads]
        out = Path(tempfile.mkdtemp(prefix="simulancer-"))
        with tempfile.TemporaryDirectory() as folder:
            path, options = self._file(folder, None, None, engine, "calibrate")
            printed = _run(
                engine, self._written(path), "calibrate", path, "--output-dir", out, *options, *args
            )
        return Calibration(out, self, printed)


def _run(engine: Engine, written: list[Path], *args: object) -> str:
    """Runs the binary; a model error about a file the package wrote (``written``) names
    paths in the model instead of that file's lines."""
    try:
        return engine.run(*args)
    except ModelError as e:
        for f in written:
            e = _explained(e, f)
        raise e from None


def _free(folder: Path, slug: str) -> Path:
    path, n = folder / f"{slug}.yaml", 2
    while path.exists():
        path, n = folder / f"{slug}-{n}.yaml", n + 1
    return path


def compare(
    base: Model | str | os.PathLike,
    scenario: Model | str | os.PathLike | Mapping[str, Any],
    replications: int | None = None,
    seed: int | None = None,
    threads: int | None = None,
    output_dir: str | os.PathLike | None = None,
    name: str | None = None,
    excel: bool = False,
    engine: str | os.PathLike | Engine | None = None,
    max_parts: int | None = None,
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
    replications, seed, threads, output_dir, engine, max_parts
        As in :meth:`Model.run`; the seed is set on both.
    name : str, optional
        The scenario's name in the results.
    excel : bool, default False
        Also write ``comparison.xlsx``, every measure of both with their difference and
        its interval, as an Excel workbook (:attr:`Comparison.excel`). Needs SimuLancer
        0.8.0 or later.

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
    args = _excel(engine, "compare", excel) + _max_parts(engine, "compare", max_parts)
    if replications is not None:
        args += ["--replications", replications]
    if threads is not None:
        args += ["--threads", threads]
    if name is None and scenario.path == base.path:
        name = f"{base.name}-changed"
    with tempfile.TemporaryDirectory() as folder:
        base_file, base_options = base._file(folder, None, seed, engine, "compare")
        scenario_file, scenario_options = scenario._file(folder, name, seed, engine, "compare")
        options = base_options or scenario_options
        if options and base.folder != scenario.folder:
            raise SimulancerError(
                "SimuLancer reads both models' data files from one folder, and these two "
                f"have different ones ({base.folder} and {scenario.folder}): save them "
                "in one folder first"
            )
        printed = _run(
            engine,
            base._written(base_file) + scenario._written(scenario_file),
            "compare",
            base_file,
            scenario_file,
            "--output-dir",
            out,
            *options,
            *args,
        )
    return Comparison(out, printed)


def _excel(engine: Engine, command: str, excel: bool) -> list[object]:
    """``--excel`` when asked for, or an error if the binary can't write workbooks."""
    if not excel:
        return []
    if not supports(engine, command, "--excel"):
        raise EngineError(
            f"SimuLancer {engine.version} can't write Excel workbooks: `{command} --excel` "
            "is in a later release (simulancer.install() downloads one)."
        )
    return ["--excel"]


def _max_parts(engine: Engine, command: str, max_parts: int | None) -> list[object]:
    """``--max-parts`` when given, or an error if the binary has no such limit."""
    if max_parts is None:
        return []
    if not supports(engine, command, "--max-parts"):
        raise EngineError(
            f"SimuLancer {engine.version} has no limit of parts to change: `{command} "
            "--max-parts` is in a later release (simulancer.install() downloads one)."
        )
    return ["--max-parts", max_parts]
