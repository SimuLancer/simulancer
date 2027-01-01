from pathlib import Path

import pytest

import simulancer

MODELS = Path(__file__).parent / "models"


@pytest.fixture(scope="session")
def engine():
    """SIMULANCER_BIN, PATH, or the release the package downloads. CI sets the first, to the
    binary built from the same commit."""
    try:
        return simulancer.find_engine()
    except simulancer.EngineNotFound:
        return simulancer.install()


@pytest.fixture
def line():
    return simulancer.Model(MODELS / "line.yaml")
