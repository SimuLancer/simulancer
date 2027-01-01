"""Checks that SimuLancer and its Python package have the same version.

The package downloads the SimuLancer release of its own version, so the two are
released together, from one tag:

    python3 packaging/check_versions.py            # Cargo.toml against python/pyproject.toml
    python3 packaging/check_versions.py v1.2.3     # and both against a tag

Python writes a pre-release its own way: 1.0.0-rc.1 is 1.0.0rc1 on PyPI.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).parent.parent


def python_version(version):
    """A Cargo version as Python writes it: 1.0.0-rc.1 is 1.0.0rc1."""
    found = re.fullmatch(r"(\d+\.\d+\.\d+)(?:-(alpha|beta|rc)\.(\d+))?", version)
    if not found:
        sys.exit(f"Cargo.toml: {version} isn't like 1.2.3, or 1.2.3-rc.1 (alpha, beta or rc)")
    release, stage, number = found.groups()
    return release + ({"alpha": "a", "beta": "b", "rc": "rc"}[stage] + number if stage else "")


cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
package = tomllib.loads((ROOT / "python" / "pyproject.toml").read_text(encoding="utf-8"))
version = cargo["workspace"]["package"]["version"]
expected = python_version(version)
if package["project"]["version"] != expected:
    sys.exit(
        f"Cargo.toml has {version}, so python/pyproject.toml should have {expected}, "
        f"not {package['project']['version']}"
    )
if len(sys.argv) > 1 and sys.argv[1] != f"v{version}":
    sys.exit(f"The tag is {sys.argv[1]}, but Cargo.toml has {version}: its tag is v{version}")
print(f"SimuLancer {version}, Python package {expected}")
