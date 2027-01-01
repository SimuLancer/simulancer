"""Downloading SimuLancer's release binary."""

from __future__ import annotations

import hashlib
import io
import os
import platform
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

from ._engine import TESTED_VERSION, Engine, EngineError, EngineNotFound, _check

RELEASES = "https://github.com/castle-suite/SimuLancer/releases/download"


def cache_dir() -> Path:
    """Where :func:`install` keeps binaries: ``SIMULANCER_CACHE``, or the system's cache folder."""
    if os.environ.get("SIMULANCER_CACHE"):
        return Path(os.environ["SIMULANCER_CACHE"])
    if sys.platform == "win32":
        base = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    elif sys.platform == "darwin":
        base = Path.home() / "Library" / "Caches"
    else:
        base = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    return base / "simulancer"


def _target() -> str:
    machine = platform.machine().lower()
    arch = {"x86_64": "x86_64", "amd64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}.get(
        machine
    )
    system = {"linux": "linux", "darwin": "macos", "win32": "windows"}.get(sys.platform)
    target = f"{arch}-{system}"
    if None in (arch, system) or target in ("aarch64-linux", "aarch64-windows"):
        raise EngineNotFound(
            f"SimuLancer has no release binary for {sys.platform} on {machine}. Build it from "
            "source (https://github.com/castle-suite/SimuLancer) and set SIMULANCER_BIN."
        )
    return target


def _binary_name() -> str:
    return "simulancer.exe" if sys.platform == "win32" else "simulancer"


def installed(version: str) -> Path | None:
    """The binary :func:`install` downloaded for ``version``, if it's there."""
    path = cache_dir() / f"v{version.lstrip('v')}" / _binary_name()
    return path if path.is_file() else None


def _download(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "simulancer-python"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def _extract(archive: bytes, name: str, member: str) -> bytes:
    """The bytes of one file in the archive, without extracting anything else."""
    if name.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            return z.read(member)
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as t:
        found = t.getmember(member)
        if not found.isfile():
            raise EngineError(f"{member} in {name} isn't a file")
        return t.extractfile(found).read()


def install(version: str | None = None, *, force: bool = False) -> Engine:
    """Downloads SimuLancer's release binary for this computer, and checks it.

    The archive's SHA-256 must match the checksum published with the release. Only the
    binary is kept, in :func:`cache_dir`, where :func:`simulancer.find_engine` looks
    last. A binary already downloaded is reused.

    Parameters
    ----------
    version : str, optional
        The release, such as ``"1.0.0"``. By default, the one this package is tested with.
    force : bool
        Download again even if the binary is already there.

    Returns
    -------
    Engine
    """
    version = (version or TESTED_VERSION).lstrip("v")
    target = cache_dir() / f"v{version}" / _binary_name()
    if target.is_file() and not force:
        return _check(target)
    stem = f"simulancer-v{version}-{_target()}"
    name = stem + (".zip" if sys.platform == "win32" else ".tar.gz")
    url = f"{RELEASES}/v{version}/{name}"
    try:
        archive = _download(url)
        expected = _download(url + ".sha256").decode().split()[0].lower()
    except OSError as e:
        raise EngineError(f"Couldn't download {url}: {e}") from e
    actual = hashlib.sha256(archive).hexdigest()
    if actual != expected:
        raise EngineError(f"{name} doesn't match its published checksum: nothing was installed.")
    binary = _extract(archive, name, f"{stem}/{_binary_name()}")
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as f:
        f.write(binary)
    os.chmod(f.name, 0o755)
    os.replace(f.name, target)
    return _check(target)
