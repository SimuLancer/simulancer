"""What a run says beyond its measures, calibration, and older binaries."""

import pytest

import simulancer
from simulancer import _model
from simulancer._engine import supports


def test_expected_and_observed_results(line, engine):
    line.set("expect", [{"object": "shipping", "measure": "throughput", "at_least": 40}])
    line.set("observed", [{"object": "shipping", "measure": "throughput", "value": 55}])
    results = line.run(replications=3, engine=engine)
    (expected,) = results.expectations.to_dict("records")
    assert expected["met"]
    (observed,) = results.observations.to_dict("records")
    assert observed["observed_mean"] == 55
    assert observed["verdict"] in ("consistent", "close", "off")
    assert results.input_uncertainty is None
    assert results.events is None
    assert results.warmup_check is not None


@pytest.mark.parametrize("kind", ["jsonl", "parquet"])
def test_the_event_log(line, engine, kind):
    line.set("outputs", {"event_log": kind})
    events = line.run(replications=2, engine=engine).events
    assert {"t", "type"} <= set(events.columns)
    assert len(events) > 100


def test_input_uncertainty(engine, tmp_path):
    if not supports(engine, "run", "--data-dir"):
        pytest.skip(f"SimuLancer {engine.version} has no --data-dir")
    (tmp_path / "data").mkdir()
    values = "\n".join(str(30 + 5 * i) for i in range(13))
    (tmp_path / "data" / "service.csv").write_text(f"seconds\n{values}\n")
    desk = simulancer.Model.from_dict(
        {
            "format": "simulancer/0.1",
            "name": "desk",
            "entities": {"customer": {}},
            "sources": {"door": {"creates": "customer", "interarrival": "exponential(2 min)"}},
            "servers": {"desk": {"process_time": "empirical(file: data/service.csv, unit: s)"}},
            "queues": {
                "line": {"from": "door", "to": "desk"},
                "out": {"from": "desk", "to": "exit"},
            },
            "sinks": {"exit": {}},
            "experiment": {
                "replications": 4,
                "warmup": "1 h",
                "run_length": "1 d",
                "seed": 3,
                "input_uncertainty": {"resamples": 3},
            },
        },
        folder=tmp_path,
    )
    table = desk.run(engine=engine).input_uncertainty
    assert {"object", "measure", "half_width", "simulation_half_width", "input_share"} <= set(
        table.columns
    )
    assert (table["half_width"] >= table["simulation_half_width"]).all()


def test_calibrate(line, engine):
    if not supports(engine, "calibrate", "--output-dir"):
        pytest.skip(f"SimuLancer {engine.version} can't write calibration.json")
    # The real press takes longer than the model's 50 s: its line moves fewer parts.
    line.set("observed", [{"object": "press", "measure": "busy", "value": "95%"}])
    c = line.calibrate({"servers.press.process_time": ("40 s", "70 s")}, replications=3)
    before, after = c.distance
    assert after < before
    assert c.parameters.loc[0, "path"] == "servers.press.process_time"
    value = c.changes["servers.press.process_time"]
    assert value.endswith(" s") and float(value.split()[0]) > 50
    assert c.model.get("servers.press.process_time") == value
    assert list(c.observed["measure"]) == ["busy"]


def test_an_older_binary_runs_changes_as_a_scenario(line, engine, monkeypatch):
    monkeypatch.setattr(_model, "supports", lambda *_: False)
    small = line.with_changes({"queues.buffer.capacity": 1}).run(replications=2, engine=engine)
    assert small.summary["model"] == "line"
    built = simulancer.Model.new("nothing")
    with pytest.raises(simulancer.EngineError, match="--data-dir"):
        built.run(engine=engine)
