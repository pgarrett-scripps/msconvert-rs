"""The candidate is run like the oracle: cwd = staging dir, argv `in/<name> -o out <args>`."""

import os
import stat

from msparity import config
from msparity.candidate import cleanup, run_candidate
from msparity.fixtures import Cell, Fixture


def test_candidate_invocation_mirrors_oracle(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "CANDIDATE_SCRATCH", tmp_path / "scratch")
    data = tmp_path / "data"
    data.mkdir()
    (data / "x.mzML").write_text("<mzML/>")
    fake = tmp_path / "msconvert"
    fake.write_text(
        '#!/bin/sh\nprintf "%s\\n" "$@" > out/argv.txt\npwd > out/cwd.txt\ncat "$1" > out/copy.txt\nexit 3\n'
    )
    fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
    fx = Fixture(
        id="t", vendor="thermo", input_format="mzML", mode="", licence="", cellsets=(), path=str(data / "x.mzML")
    )
    cell = Cell(fixture=fx, cell_id="c", args=("--mgf", "--filter", "msLevel 2"))
    res = run_candidate(str(fake), cell)
    assert res.exit_code == 3
    assert (res.out_dir / "argv.txt").read_text().splitlines() == [
        "in/x.mzML",
        "-o",
        "out",
        "--mgf",
        "--filter",
        "msLevel 2",
    ]
    assert os.path.realpath((res.out_dir / "cwd.txt").read_text().strip()) == os.path.realpath(res.staging)
    assert (res.out_dir / "copy.txt").read_text() == "<mzML/>"
    assert sorted(res.outputs) == ["argv.txt", "copy.txt", "cwd.txt"]
    cleanup(res)
    assert not res.staging.exists()
    assert (data / "x.mzML").exists()  # cleanup never follows the `in` symlink


def test_readonly_input_copy_is_race_free(tmp_path, monkeypatch):
    """Inputs outside the caches (like ~/Data) are staged once, read-only, even with concurrent callers."""
    from concurrent.futures import ThreadPoolExecutor

    from msparity.candidate import readonly_input_dir
    from msparity.fixtures import file_sha256
    from msparity.oracle import rmtree_any

    cache = tmp_path / "cache"
    monkeypatch.setattr(config, "CACHE_ROOT", cache)
    monkeypatch.setattr(config, "HASH_CACHE", cache / "parity" / "sha.json")
    data = tmp_path / "data"
    data.mkdir()
    f = data / "x.raw"
    f.write_bytes(os.urandom(1 << 20))
    fx = Fixture(
        id="t",
        vendor="thermo",
        input_format="thermo-raw",
        mode="",
        licence="",
        cellsets=(),
        path=str(f),
        sha256=file_sha256(f),
    )
    cell = Cell(fixture=fx, cell_id="c", args=())
    with ThreadPoolExecutor(8) as pool:
        dirs = list(pool.map(lambda _: readonly_input_dir(cell, f), range(8)))
    assert len(set(dirs)) == 1
    d = dirs[0]
    assert (d / "x.raw").read_bytes() == f.read_bytes()
    assert not os.access(d / "x.raw", os.W_OK) and not os.access(d, os.W_OK)
    assert str(d).startswith(str(cache))
    rmtree_any(d)
    assert not d.exists()
