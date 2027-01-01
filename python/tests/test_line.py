import json
from pathlib import Path

import matplotlib
import pytest

import simulancer

matplotlib.use("Agg")


@pytest.fixture(scope="module")
def results(engine):
    return simulancer.Model(Path(__file__).parent / "models" / "line.yaml").run(
        replications=3, engine=engine
    )


def test_reads_the_line_simulancer_computed(results):
    line = results.line
    assert line is not None
    assert list(line.machines["name"]) == ["cutter", "press"]
    assert line.machines.set_index("name").loc["cutter", "nominal_rate"] == 90.0
    assert line.bottleneck == "press"
    assert line.throughput > 50


def test_buffers_flatten_what_they_protect(results):
    buffers = results.line.buffers.set_index("name")
    assert list(buffers.index) == ["to_cutter", "buffer", "to_shipping"]
    between = buffers.loc["buffer"]
    assert (between["side"], between["machine"], between["capacity"]) == ("upstream", "cutter", 5)
    assert not between["covered"]  # 5 parts, an average stop takes 12
    assert buffers.loc["to_cutter", "side"] != buffers.loc["to_cutter", "side"]  # NaN: nothing


def test_draws_the_v_graph(results):
    ax = results.line.plot()
    labels = [t.get_text() for t in ax.get_xticklabels()]
    assert labels == ["cutter", "press\nbottleneck"]
    assert any("⚠ buffer" in t.get_text() for t in ax.texts)


def test_no_line_section_means_none(tmp_path):
    """A model that isn't a serial line, or a SimuLancer older than 0.4.0."""
    (tmp_path / "summary.json").write_text(json.dumps({"model": "m", "measures": []}))
    assert simulancer.Results(tmp_path).line is None
