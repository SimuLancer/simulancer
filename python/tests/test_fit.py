import random

import pytest

import simulancer
from simulancer._engine import _parse, supports

MINUTES = [3.1, 4.8, 2.2, 5.9, 3.7, 4.1, 6.3, 2.9, 3.4, 5.2] * 5


@pytest.fixture
def fits(engine):
    if not supports(engine, "fit", "--json"):
        pytest.skip(f"SimuLancer {engine.version} has no fit --json")
    return engine


def test_fit_suggests_distributions_best_first(fits):
    fitted = simulancer.fit(MINUTES, unit="min", engine=fits)
    assert fitted.count == 50
    assert fitted.unit == "min"
    c = fitted.candidates
    assert list(c.columns) == ["expression", "ks", "p", "mean", "sd"]
    assert c["ks"].is_monotonic_increasing
    assert fitted.best == c["expression"].iloc[0]
    assert fitted.best.endswith("min)")
    assert fitted.summary["mean"] == pytest.approx(sum(MINUTES) / 50)
    assert fitted.empirical.startswith("empirical(")


def test_a_fit_goes_into_a_model(fits, line):
    fitted = simulancer.fit(MINUTES, engine=fits)
    changed = line.with_changes({"servers.press.process_time": fitted.best})
    changed.validate(engine=fits)


def test_fit_reads_a_files_column_and_says_when_values_are_few(fits, tmp_path):
    path = tmp_path / "times.csv"
    path.write_text(
        "order,seconds\n" + "".join(f"{i},{v * 60}\n" for i, v in enumerate(MINUTES[:12]))
    )
    fitted = simulancer.fit(path, column="seconds", unit="s", engine=fits)
    assert fitted.count == 12
    assert any("are few" in w for w in fitted.warnings)
    with pytest.raises(simulancer.EngineError, match="column"):
        simulancer.fit(path, engine=fits)


def test_fit_wants_a_unit_it_knows():
    with pytest.raises(ValueError, match="unit"):
        simulancer.fit(MINUTES, unit="hours")


def test_a_fixed_time_plus_a_distribution(fits, line):
    if _parse(fits.version) < (0, 11):
        pytest.skip(f"SimuLancer {fits.version} is older than 0.11")
    rng = random.Random(1)
    fitted = simulancer.fit([5 + rng.gammavariate(2, 1) for _ in range(300)], engine=fits)
    assert " min + " in fitted.best
    line.with_changes({"servers.press.process_time": fitted.best}).validate(engine=fits)
