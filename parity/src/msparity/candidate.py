"""Run a candidate msconvert binary exactly the way the oracle is run.

The candidate is executed with cwd = a staging directory that contains `in` (a symlink to the input's
parent directory) and an empty `out`, and argv `in/<name> -o out <args>`. That mirrors the oracle's
`-w / -v parent:/in -v ...:/out` layout, so the MS:1001885 command line is identical; only
sourceFile/@location differs (masked by the comparators, see compare.common.normalise_location).

The special candidate `docker-oracle` runs the oracle image itself (uncached) into the staging
directory. It is the harness self-test: oracle vs oracle must reach tiers A, B and C.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import time
from dataclasses import dataclass, field
from pathlib import Path

from . import config
from .fixtures import Cell, ensure_local
from .oracle import cell_key_hash, docker_argv, rmtree_any, run_container, wine_argv

ORACLE_CANDIDATE = "docker-oracle"


@dataclass
class CandidateResult:
    staging: Path
    argv: list[str]
    exit_code: int
    duration_s: float
    stdout: str
    stderr: str
    outputs: list[str] = field(default_factory=list)

    @property
    def out_dir(self) -> Path:
        return self.staging / "out"

    @property
    def in_dir(self) -> Path:
        return self.staging / "in"


def candidate_id(binary: str) -> str:
    if binary == ORACLE_CANDIDATE:
        return ORACLE_CANDIDATE
    p = Path(binary).resolve()
    st = p.stat()
    return hashlib.sha256(f"{p}:{st.st_size}:{st.st_mtime_ns}".encode()).hexdigest()[:12]


def staging_dir(binary: str, cell: Cell) -> Path:
    return (
        config.CANDIDATE_SCRATCH
        / candidate_id(binary)
        / cell.fixture.id
        / cell_key_hash(cell.fixture.local_path.name, cell.args)
    )


def run_candidate(binary: str, cell: Cell, timeout: float = 3 * 3600, cpus: float = 1) -> CandidateResult:
    path = ensure_local(cell.fixture)
    staging = staging_dir(binary, cell)
    rmtree_any(staging)
    staging.mkdir(parents=True)
    (staging / "out").mkdir()
    (staging / "in").symlink_to(path.parent.resolve(), target_is_directory=True)
    inner = wine_argv(path.name, cell.args)
    if binary == ORACLE_CANDIDATE:
        argv = docker_argv(path.parent.resolve(), staging / "out", "msconvert", inner, cpus)
        cwd = None
    else:
        argv = [str(Path(binary).resolve()), *inner]
        cwd = staging
    env = dict(os.environ)
    t0 = time.time()
    try:
        if binary == ORACLE_CANDIDATE:
            proc = run_container(argv, timeout)
        else:
            proc = subprocess.run(argv, cwd=cwd, capture_output=True, timeout=timeout, env=env, check=False)
        rc, out, err = proc.returncode, proc.stdout, proc.stderr
    except subprocess.TimeoutExpired as exc:
        rc, out, err = -9, exc.stdout or b"", (exc.stderr or b"") + b"\n[parity] candidate timed out"
    duration = time.time() - t0
    outputs = sorted(str(p.relative_to(staging / "out")) for p in (staging / "out").rglob("*") if p.is_file())
    return CandidateResult(
        staging=staging,
        argv=argv,
        exit_code=rc,
        duration_s=round(duration, 3),
        stdout=out.decode("utf-8", "replace")[-20000:],
        stderr=err.decode("utf-8", "replace")[-20000:],
        outputs=outputs,
    )


def cleanup(result: CandidateResult) -> None:
    rmtree_any(result.staging)
