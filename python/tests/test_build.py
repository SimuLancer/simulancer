"""Models built, extended and reduced from Python, and run as whole models."""

import pytest

import simulancer
from simulancer._engine import supports


@pytest.fixture
def whole(engine):
    """Running a whole model needs SimuLancer's --data-dir (after 0.6.0)."""
    if not supports(engine, "run", "--data-dir"):
        pytest.skip(f"SimuLancer {engine.version} has no --data-dir")
    return engine


def stations(n: int) -> simulancer.Model:
    """A line of ``n`` stations, built in a loop."""
    line = simulancer.Model.new("generated")
    line.add("entities.part", {})
    line.add("sources.arrivals", {"creates": "part", "interarrival": "exponential(2 min)"})
    previous = "arrivals"
    for i in range(1, n + 1):
        line.add(f"servers.s{i}", {"process_time": "exponential(90 s)"})
        line.add(f"queues.q{i}", {"from": previous, "to": f"s{i}", "capacity": 5})
        previous = f"s{i}"
    line.add("sinks.done", {})
    line.add("queues.out", {"from": previous, "to": "done"})
    line.set("experiment", {"replications": 3, "warmup": "2 h", "run_length": "1 d", "seed": 1})
    return line


def test_add_creates_what_the_model_doesnt_have(line):
    line.add("vehicles.forklifts", {"count": 2, "speed": "2 m/s", "home": "cutter"})
    assert line.get("vehicles.forklifts.count") == 2
    line.add("vehicles.tugger", {"count": 1, "speed": "1 m/s", "home": "press"})
    assert sorted(line.get("vehicles")) == ["forklifts", "tugger"]
    assert line.changes["vehicles"] == {
        "forklifts": {"count": 2, "speed": "2 m/s", "home": "cutter"}
    }


def test_set_still_refuses_a_misspelled_path(line):
    with pytest.raises(KeyError, match="has no `presss`"):
        line.set("servers.presss.capacity", 2)


def test_remove(line):
    line.remove("servers.cutter.failures.0")
    assert line.get("servers.cutter.failures") == []
    line.remove("servers.cutter.failures")
    assert "failures" not in line.get("servers.cutter")
    assert line.removed == ["servers.cutter.failures.0", "servers.cutter.failures"]
    with pytest.raises(KeyError, match="has no `lathe`"):
        line.remove("servers.lathe")
    with pytest.raises(ValueError, match="can't remove"):
        line.scenario()


def test_a_new_model_is_built_in_a_loop_and_runs(whole):
    line = stations(6)
    assert repr(line) == f"Model(new 'generated', {len(line.changes)} changes)"
    assert "s6" in line.validate(engine=whole)
    results = line.run(engine=whole)
    assert results.mean("done", "throughput") > 20


def test_objects_added_to_a_model_that_needs_them(line, whole):
    # The buffer becomes a transport: the base alone would have a cutter with no way out.
    line.remove("queues.buffer")
    line.add("vehicles.forklifts", {"count": 1, "speed": "2 m/s", "home": "cutter"})
    line.add(
        "transports.to_press",
        {"from": "cutter", "to": "press", "by": "forklifts", "distance": "30 m"},
    )
    results = line.run(replications=2, engine=whole)
    assert results.mean("to_press", "waiting for pickup") >= 0


def test_data_files_are_read_from_the_models_folder(whole, tmp_path):
    (tmp_path / "data").mkdir()
    (tmp_path / "data" / "service.csv").write_text("seconds\n30\n45\n60\n75\n90\n")
    desk = simulancer.Model.new("desk", folder=tmp_path)
    desk.set("entities", {"customer": {}})
    desk.set("sources", {"door": {"creates": "customer", "interarrival": "exponential(2 min)"}})
    desk.set("servers", {"desk": {"process_time": "empirical(file: data/service.csv, unit: s)"}})
    desk.set(
        "queues", {"line": {"from": "door", "to": "desk"}, "out": {"from": "desk", "to": "exit"}}
    )
    desk.set("sinks", {"exit": {}})
    desk.set("experiment", {"replications": 3, "warmup": "1 h", "run_length": "1 d", "seed": 2})
    assert desk.run(engine=whole).mean("desk", "busy") > 0.3
    saved = desk.save(tmp_path / "desk.yaml")
    assert simulancer.Model(saved).run(engine=whole).mean("desk", "busy") > 0.3


def test_a_built_model_compares_with_a_change(whole):
    line = stations(2)
    c = line.compare({"servers.s1.process_time": "exponential(60 s)"}, engine=whole)
    assert c.data["scenario"] == "generated-changed"
    assert "s1" in set(c.measures["object"])
