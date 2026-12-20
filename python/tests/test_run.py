import pandas as pd
import pytest

import simulancer


def test_runs_and_reads_the_results(line, engine, tmp_path):
    results = line.run(replications=3, seed=7, output_dir=tmp_path, engine=engine)
    assert results.summary["replications"] == 3
    assert results.summary["seed"] == 7
    assert {"object", "measure", "mean", "half_width"} <= set(results.measures.columns)
    assert results.mean("shipping", "throughput") > 50
    reps = results.replications
    assert isinstance(reps, pd.DataFrame)
    assert sorted(reps["replication"].unique()) == [1, 2, 3]
    assert results.report.is_file()


def test_the_same_seed_gives_the_same_results(line, engine):
    a = line.run(replications=2, seed=3, engine=engine).replications
    b = line.run(replications=2, seed=3, engine=engine).replications
    pd.testing.assert_frame_equal(a, b)


def test_changes_reach_the_engine(line, engine):
    small = line.run(replications=2, engine=engine)
    big = line.with_changes({"queues.buffer.capacity": 30}).run(replications=2, engine=engine)
    blocked = (small.mean("cutter", "blocked"), big.mean("cutter", "blocked"))
    assert blocked[1] < blocked[0]


def test_compare_gives_differences_and_verdicts(line, engine):
    c = simulancer.compare(
        line, {"servers.press.process_time": "30 s"}, replications=5, engine=engine
    )
    row = c.measures.set_index(["object", "measure"]).loc[("press", "busy")]
    assert row["difference"] < 0
    assert row["verdict"] == "lower"
    assert c.data["common_random_numbers"] is not None


def test_model_errors_come_back_with_simulancers_message(line, engine):
    broken = line.with_changes({"servers.press.process_time": "fast"})
    with pytest.raises(simulancer.ModelError, match="press"):
        broken.run(engine=engine)
    with pytest.raises(simulancer.ModelError):
        broken.validate(engine=engine)


def test_validate_says_what_it_understood(line, engine):
    assert "buffer       cutter -> press      holds 5 parts" in line.validate(engine=engine)


def test_warnings_say_what_only_the_results_show(line, engine):
    if simulancer._engine._parse(engine.version) < (0, 9):
        pytest.skip("summary.json has warnings from SimuLancer 0.9.0")
    assert line.run(replications=2, engine=engine).warnings == []
    # The press is empty at times, so the ratio is undefined then.
    ratio = line.add("measures.ratio", {"track": "buffer.parts / press.parts"})
    warnings = ratio.run(replications=2, engine=engine).warnings
    assert len(warnings) == 1
    assert warnings[0].startswith("measure `ratio` (`buffer.parts / press.parts`) was undefined")


def test_excel_workbooks_come_when_asked_for(line, engine):
    if not simulancer._engine.supports(engine, "run", "--excel"):
        with pytest.raises(simulancer.EngineError, match="Excel"):
            line.run(replications=2, excel=True, engine=engine)
        return
    assert line.run(replications=2, engine=engine).excel is None
    book = line.run(replications=2, excel=True, engine=engine).excel
    assert book is not None and book.name == "results.xlsx"
    assert book.read_bytes()[:2] == b"PK"  # a zip, as .xlsx files are
    c = simulancer.compare(
        line, {"queues.buffer.capacity": 20}, replications=2, excel=True, engine=engine
    )
    assert c.excel is not None and c.excel.name == "comparison.xlsx"
