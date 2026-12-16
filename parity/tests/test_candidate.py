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
