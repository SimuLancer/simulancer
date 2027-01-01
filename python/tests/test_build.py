"""Models built, extended and reduced from Python, and run as whole models."""

import pytest

import simulancer
from simulancer._engine import _parse, supports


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


@pytest.fixture
def whole_0_11(whole):
    if _parse(whole.version) < (0, 11):
        pytest.skip(f"SimuLancer {whole.version} is older than 0.11")
    return whole


def test_numbers_that_follow_a_variable(line, whole_0_11):
    line.add("variables", {"lanes": 1, "people_per_lane": 2})
    line.set("servers.press.capacity", "lanes")
    line.add("resources.operators", {"capacity": "lanes * people_per_lane"})
    line.set("servers.press.needs", {"operators": 2})
    written = line.with_changes({"servers.press.capacity": 2, "resources.operators.capacity": 4})
    followed = line.with_changes({"variables.lanes": 2})
    runs = [m.run(replications=2, engine=whole_0_11).replications for m in (written, followed)]
    # Only the variable's own rows differ.
    runs = [r[r["object_type"] != "variable"] for r in runs]
    assert runs[0].equals(runs[1])


def test_table_values_in_the_model(line, whole_0_11):
    line.add("tables.times", {"units": {"press": "s"}, "rows": {"part": {"press": 50}}})
    from_table = line.with_changes({"servers.press.process_time": "times.press"})
    runs = [m.run(replications=2, engine=whole_0_11).replications for m in (line, from_table)]
    assert runs[0].equals(runs[1])
    slower = from_table.with_changes({"tables.times.rows.part.press": 70})
    slow = slower.run(replications=2, engine=whole_0_11)
    assert slow.mean("press", "busy") > from_table.run(replications=2, engine=whole_0_11).mean(
        "press", "busy"
    )


def test_the_distributions_of_0_11(line, whole_0_11):
    for time in [
        "pert(30 s, 40 s, 90 s)",
        "beta(alpha: 2, beta: 5, min: 30 s, max: 90 s)",
        "30 s + gamma(2, 5 s)",
    ]:
        line.with_changes({"servers.press.process_time": time}).validate(engine=whole_0_11)


def test_two_fleets_share_a_transport(line, whole_0_11):
    line.remove("queues.to_shipping")
    for fleet in ("forklifts", "tuggers"):
        line.add(f"vehicles.{fleet}", {"count": 1, "speed": "1 m/s", "home": "press"})
    line.add(
        "transports.to_shipping",
        {"from": "press", "to": "shipping", "by": ["forklifts", "tuggers"], "distance": "20 m"},
    )
    results = line.run(replications=2, engine=whole_0_11)
    assert results.mean("shipping", "throughput") > 0
