from importlib.metadata import version

import simulancer


def test_version_comes_from_the_installed_package():
    assert simulancer.__version__ == version("simulancer")
