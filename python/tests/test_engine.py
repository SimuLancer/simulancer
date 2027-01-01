import hashlib
import io
import tarfile

import pytest

import simulancer
from simulancer import _install


def test_finds_the_engine_and_its_version(engine):
    assert engine.version == simulancer.find_engine(engine.path).version
    assert simulancer._engine._parse(engine.version) >= simulancer._engine._parse(
        simulancer.MIN_VERSION
    )


@pytest.mark.parametrize(
    ("package", "release"),
    [("1.0.0", "1.0.0"), ("1.0.0rc1", "1.0.0-rc.1"), ("1.2.0b3", "1.2.0-beta.3")],
)
def test_install_downloads_the_release_of_the_packages_version(package, release):
    assert simulancer._engine._release(package) == release


def test_simulancer_bin_wins(monkeypatch, engine):
    monkeypatch.setenv("SIMULANCER_BIN", str(engine.path))
    assert simulancer.find_engine().path == engine.path


def test_install_refuses_an_archive_that_doesnt_match_its_checksum(monkeypatch, tmp_path):
    monkeypatch.setenv("SIMULANCER_CACHE", str(tmp_path))
    monkeypatch.setattr(_install, "_target", lambda: "x86_64-linux")
    monkeypatch.setattr(_install.sys, "platform", "linux")
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode="w:gz") as t:
        info = tarfile.TarInfo("simulancer-v9.9.9-x86_64-linux/simulancer")
        info.size = 4
        t.addfile(info, io.BytesIO(b"evil"))
    files = {
        ".tar.gz": archive.getvalue(),
        ".sha256": hashlib.sha256(b"other").hexdigest().encode(),
    }
    monkeypatch.setattr(
        _install,
        "_download",
        lambda url: files[".sha256" if url.endswith(".sha256") else ".tar.gz"],
    )
    with pytest.raises(simulancer.EngineError, match="checksum"):
        simulancer.install("9.9.9")
    assert not list(tmp_path.rglob("simulancer"))
