from pathlib import Path

import pytest

import simulancer

MODELS = Path(__file__).parent / "models"


def test_reads_values_by_path(line):
    assert line.name == "line"
    assert line.get("queues.buffer.capacity") == 5
    assert line.get("servers.cutter.failures.0.downtime") == "exponential(10 min)"


def test_changes_dont_touch_the_file(line):
    before = line.path.read_text()
    line.set("queues.buffer.capacity", 20).set("servers.press.capacity", 2)
    assert line.get("queues.buffer.capacity") == 20
    assert line.get("servers.press.capacity") == 2  # a key the model didn't set
    assert line.changes == {"queues.buffer.capacity": 20, "servers.press.capacity": 2}
    assert line.path.read_text() == before


def test_with_changes_leaves_the_original_alone(line):
    bigger = line.with_changes({"queues.buffer.capacity": 20})
    assert bigger.get("queues.buffer.capacity") == 20
    assert line.get("queues.buffer.capacity") == 5


def test_a_wrong_path_says_what_exists(line):
    with pytest.raises(KeyError, match=r"`servers` has no `presss` \(it has: cutter, press\)"):
        line.set("servers.presss.capacity", 2)
    with pytest.raises(KeyError, match="has 1 items"):
        line.set("servers.cutter.failures.3.downtime", "5 min")


def test_a_scenario_file_opens_as_its_base_with_its_changes():
    scenario = simulancer.Model(MODELS / "bigger-buffer.yaml")
    assert scenario.path == MODELS.resolve() / "line.yaml"
    assert scenario.changes == {"queues.buffer.capacity": 20}


def test_save_keeps_comments_and_order(line, tmp_path):
    saved = line.set("queues.buffer.capacity", 20).save(tmp_path / "saved.yaml").read_text()
    assert saved.startswith("# A two-machine line")
    assert '"40 s"   # faster than the press' in saved
    assert "buffer: {from: cutter, to: press, capacity: 20}" in saved
    assert simulancer.Model(tmp_path / "saved.yaml").get("queues.buffer.capacity") == 20


def test_scenario_names_are_made_valid(line):
    assert "name: bigger-buffer" in line.scenario("bigger buffer")
