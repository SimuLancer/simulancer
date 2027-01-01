"""Finding and running the ``simulancer`` binary."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import warnings
from dataclasses import dataclass
from importlib.metadata import version as _installed_version
from pathlib import Path


def _release(version: str) -> str:
    """The SimuLancer release of a package version: 1.0.0rc1 on PyPI is 1.0.0-rc.1."""
    stages = {"a": "alpha", "b": "beta", "rc": "rc"}
    return re.sub(r"(a|b|rc)(\d+)$", lambda m: f"-{stages[m[1]]}.{m[2]}", version)


#: The oldest SimuLancer release the package works with: the first with format version 1.
MIN_VERSION = "1.0.0"
#: The release the package is tested with and released with, of the same version;
#: :func:`simulancer.install` downloads it.
TESTED_VERSION = _release(_installed_version("simulancer"))


class SimulancerError(Exception):
    """Base class of the package's errors."""


class EngineNotFound(SimulancerError):
    """No ``simulancer`` binary was found."""


class EngineError(SimulancerError):
    """The binary can't be used, or it failed for a reason other than the model."""


class ModelError(SimulancerError):
    """SimuLancer refused the model; the message is SimuLancer's, with its lines."""


def _parse(version: str) -> tuple[int, ...]:
    return tuple(int(n) for n in re.findall(r"\d+", version)[:3])


@dataclass(frozen=True)
class Engine:
    """A ``simulancer`` binary and its version.

    Attributes
    ----------
    path : Path
        Where the binary is.
    version : str
        Its version, as ``simulancer --version`` prints it (``"1.0.0"``).
    """

    path: Path
    version: str

    def run(self, *args: object) -> str:
        """Runs the binary with ``args`` and returns what it printed.

        Raises
        ------
        ModelError
            When SimuLancer refuses the model.
        EngineError
            When it fails otherwise.
        """
        done = subprocess.run(
            [str(self.path), *(str(a) for a in args)],
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        if done.returncode != 0:
            message = (done.stderr or done.stdout).strip()
            if "-->" in message or "has errors" in message or "with this change" in message:
                raise ModelError(message)
            raise EngineError(message or f"simulancer exited with code {done.returncode}")
        return done.stdout


_found: dict[Path, Engine] = {}
_helps: dict[tuple[Path, str], str] = {}


def supports(engine: Engine, command: str, option: str) -> bool:
    """Whether the binary's ``command`` takes ``option`` (``"--data-dir"``), from its help."""
    key = (engine.path, command)
    if key not in _helps:
        done = subprocess.run(
            [str(engine.path), command, "--help"], capture_output=True, text=True, encoding="utf-8"
        )
        _helps[key] = done.stdout
    return option in _helps[key]


def _check(path: Path) -> Engine:
    path = path.resolve()
    if path in _found:
        return _found[path]
    try:
        printed = subprocess.run(
            [str(path), "--version"], capture_output=True, text=True, check=True
        ).stdout
    except (OSError, subprocess.CalledProcessError) as e:
        raise EngineError(f"{path} doesn't run as simulancer: {e}") from e
    version = printed.strip().split()[-1] if printed.strip() else ""
    if not version or _parse(version) < _parse(MIN_VERSION):
        raise EngineError(
            f"{path} is SimuLancer {version or '(unknown version)'}; this package needs "
            f"{MIN_VERSION} or later. simulancer.install() downloads {TESTED_VERSION}."
        )
    if _parse(version)[0] > _parse(TESTED_VERSION)[0]:
        warnings.warn(
            f"SimuLancer {version} is a major version ahead of the {TESTED_VERSION} this package "
            "was tested with; its file formats may have changed.",
            stacklevel=3,
        )
    engine = Engine(path, version)
    _found[path] = engine
    return engine


def find_engine(path: str | os.PathLike | Engine | None = None) -> Engine:
    """Finds the ``simulancer`` binary and checks its version.

    Looks, in order: at ``path``; at the ``SIMULANCER_BIN`` environment variable; on
    ``PATH``; and at the release :func:`simulancer.install` downloads.

    Parameters
    ----------
    path : str, PathLike or Engine, optional
        A binary to use instead of searching.

    Returns
    -------
    Engine

    Raises
    ------
    EngineNotFound
        When there's no binary anywhere.
    EngineError
        When the binary is older than the package supports.
    """
    if isinstance(path, Engine):
        return path
    if path is not None:
        return _check(Path(path))
    if os.environ.get("SIMULANCER_BIN"):
        return _check(Path(os.environ["SIMULANCER_BIN"]))
    on_path = shutil.which("simulancer")
    if on_path:
        return _check(Path(on_path))
    from ._install import installed

    cached = installed(TESTED_VERSION)
    if cached is not None:
        return _check(cached)
    raise EngineNotFound(
        "The simulancer binary wasn't found (on PATH or at SIMULANCER_BIN). "
        "simulancer.install() downloads it, or get it from "
        "https://github.com/castle-suite/SimuLancer/releases."
    )
