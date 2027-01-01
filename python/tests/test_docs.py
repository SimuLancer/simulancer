"""The documentation's examples run, and its model is the test model."""

import re
import shutil
from pathlib import Path

import pytest
from ruamel.yaml import YAML

import simulancer
from simulancer._engine import _parse, supports

DOCS = Path(__file__).parents[2] / "docs" / "python"
MODELS = Path(__file__).parent / "models"


def blocks(page: str, language: str) -> list[str]:
    text = (DOCS / page).read_text(encoding="utf-8")
    return re.findall(rf"```{language}\n(.*?)```", text, flags=re.S)


def test_the_quick_starts_model_is_the_test_model():
    (shown,) = blocks("quickstart.md", "yaml")
    tested = simulancer.Model(MODELS / "line.yaml").tree()
    assert YAML(typ="safe").load(shown) == tested


@pytest.mark.parametrize("page", ["index.md", "quickstart.md", "building.md", "validation.md"])
def test_the_examples_run(page, engine, tmp_path, monkeypatch):
    if page in ("building.md", "validation.md") and not supports(engine, "run", "--data-dir"):
        pytest.skip(f"SimuLancer {engine.version} has no --data-dir")
    shutil.copy(MODELS / "line.yaml", tmp_path)
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("SIMULANCER_BIN", str(engine.path))
    namespace: dict = {}
    for code in blocks(page, "python"):
        if "simulancer.fit(" in code and not supports(engine, "fit", "--json"):
            continue  # fit --json comes with SimuLancer 0.10.0
        if "people_per_lane" in code and _parse(engine.version) < (0, 11):
            continue  # numbers that follow a variable come with SimuLancer 0.11.0
        exec(code, namespace)
