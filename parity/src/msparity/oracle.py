"""Run ProteoWizard msconvert/msdiff 3.0.26121 in docker with fixed mount points, and cache outputs.

Layout of one cache entry:
    ~/.cache/msconvert-rs/oracle/<input-sha256>/<flags-hash>/
        meta.json     exact docker + wine argv, exit code, duration, output names and hashes
        stdout.txt    msconvert stdout
        stderr.txt    msconvert stderr
        out/          the files msconvert wrote (names chosen by msconvert, from run.id)

Mounts are fixed so that sourceFile/@location is stable: the input's parent directory is mounted
read-only at /in, the output directory at /out, the container working directory is `/` and msconvert is
called with relative paths (`in/<name> -o out ...`). The candidate is run the same way (see candidate.py),
so the MS:1001885 command-line parameters value is identical on both sides.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

from . import config
from .fixtures import Cell, ensure_local, file_sha1, file_sha256, input_sha256

_CHOWN = f"chown -R {os.getuid()}:{os.getgid()} /out"


class OracleInfraError(RuntimeError):
    """Docker itself failed (image missing, daemon down); never cached."""


def cell_key_hash(input_name: str, args) -> str:
    payload = json.dumps({"input": input_name, "args": list(args)}, sort_keys=True)
    return hashlib.sha256(payload.encode()).hexdigest()[:16]


@dataclass
class OracleResult:
    dir: Path
    meta: dict

    @property
    def out_dir(self) -> Path:
        return self.dir / "out"

    @property
    def exit_code(self) -> int:
        return self.meta["exit_code"]

    @property
    def outputs(self) -> dict:
        return self.meta["outputs"]


def cache_dir_for(input_sha: str, input_name: str, args) -> Path:
    return config.ORACLE_CACHE / input_sha / cell_key_hash(input_name, args)


def cached(cell: Cell) -> OracleResult | None:
    if not cell.fixture.sha256:
        return None
    d = cache_dir_for(cell.fixture.sha256, cell.fixture.local_path.name, cell.args)
    meta = d / "meta.json"
    if meta.exists():
        return OracleResult(d, json.loads(meta.read_text()))
    return None


def wine_argv(input_name: str, args) -> list[str]:
    return [f"in/{input_name}", "-o", "out", *args]


def docker_argv(
    input_parent: Path,
    out_dir: Path,
    tool: str,
    tool_args: list[str],
    cpus: float,
    extra_mounts: list[tuple[Path, str]] = (),
) -> list[str]:
    argv = ["docker", "run", "--rm", "--cpus", str(cpus), "-e", "WINEDEBUG=-all", "-w", "/"]
    if input_parent is not None:
        argv += ["-v", f"{input_parent}:{config.CONTAINER_IN}:ro"]
    for host, target in extra_mounts:
        argv += ["-v", f"{host}:{target}:ro"]
    argv += [
        "-v",
        f"{out_dir}:{config.CONTAINER_OUT}",
        config.ORACLE_IMAGE,
        "sh",
        "-c",
        f'wine {tool} "$@"; rc=$?; {_CHOWN}; exit $rc',
        "sh",
        *tool_args,
    ]
    return argv


def run_oracle(cell: Cell, cpus: float = 1, force: bool = False, timeout: float = 3 * 3600) -> OracleResult:
    """Run (or fetch from cache) the oracle conversion for one cell."""
    fx = cell.fixture
    path = ensure_local(fx)
    sha = fx.sha256 or input_sha256(path)
    final = cache_dir_for(sha, path.name, cell.args)
    if not force and (final / "meta.json").exists():
        return OracleResult(final, json.loads((final / "meta.json").read_text()))

    final.parent.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix=final.name + ".", dir=final.parent))
    out = work / "out"
    out.mkdir()
    inner = wine_argv(path.name, cell.args)
    argv = docker_argv(path.parent.resolve(), out, "msconvert", inner, cpus)
    t0 = time.time()
    try:
        proc = subprocess.run(argv, capture_output=True, timeout=timeout)
    except FileNotFoundError as exc:
        shutil.rmtree(work, ignore_errors=True)
        raise OracleInfraError(f"docker not available: {exc}") from exc
    except subprocess.TimeoutExpired as exc:
        shutil.rmtree(work, ignore_errors=True)
        raise OracleInfraError(f"oracle timed out after {timeout}s for {cell.key}") from exc
    duration = time.time() - t0
    stderr = proc.stderr.decode("utf-8", "replace")
    if proc.returncode in (125, 126, 127) or "Unable to find image" in stderr:
        shutil.rmtree(work, ignore_errors=True)
        raise OracleInfraError(f"docker failed (rc={proc.returncode}): {stderr[-2000:]}")
    (work / "stdout.txt").write_bytes(proc.stdout)
    (work / "stderr.txt").write_bytes(proc.stderr)
    outputs = {}
    for p in sorted(out.rglob("*")):
        if p.is_file():
            outputs[str(p.relative_to(out))] = {
                "size": p.stat().st_size,
                "sha1": file_sha1(p),
                "sha256": file_sha256(p),
            }
    meta = {
        "cell": cell.key,
        "fixture": fx.id,
        "input_name": path.name,
        "input_sha256": sha,
        "args": list(cell.args),
        "wine_argv": ["wine", "msconvert", *inner],
        "docker_argv": argv,
        "image": config.ORACLE_IMAGE,
        "exit_code": proc.returncode,
        "duration_s": round(duration, 3),
        "outputs": outputs,
        "created": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
    }
    (work / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")
    if final.exists():
        shutil.rmtree(final)
    work.rename(final)
    return OracleResult(final, meta)


def run_tool(
    tool: str, tool_args: list[str], mounts: list[tuple[Path, str]], cpus: float = 1, timeout: float = 3600
) -> subprocess.CompletedProcess:
    """Run another pwiz tool (msdiff, msaccess) with read-only mounts; output dir is a throwaway."""
    with tempfile.TemporaryDirectory(dir=config.CACHE_ROOT) as tmp:
        argv = docker_argv(None, Path(tmp), tool, tool_args, cpus, extra_mounts=mounts)
        return subprocess.run(argv, capture_output=True, timeout=timeout)


def msdiff(a: Path, b: Path, precision: float = 1e-6, ignore_metadata: bool = False) -> dict:
    """Run the image's msdiff on two files. Each file's parent is mounted read-only at /a or /b."""
    args = ["-p", repr(precision)]
    if ignore_metadata:
        args.append("-i")
    args += [f"a/{a.name}", f"b/{b.name}"]
    proc = run_tool("msdiff", args, [(a.parent.resolve(), "/a"), (b.parent.resolve(), "/b")])
    stdout = proc.stdout.decode("utf-8", "replace")
    stderr = proc.stderr.decode("utf-8", "replace")
    raw_equal = proc.returncode == 0 and not stdout.strip()
    return {
        "exit_code": proc.returncode,
        "equal": raw_equal or only_reader_location_differs(stdout),
        "raw_equal": raw_equal,
        "stdout": stdout[:20000],
        "stderr": stderr[-4000:],
        "argv": ["wine", "msdiff", *args],
    }


_MSDIFF_CONTEXT_KEYS = {
    "msdata:",
    "id:",
    "version:",
    "fileDescription:",
    "fileContent:",
    "sourceFileList:",
    "sourceFile:",
    "name:",
    "location:",
}


def only_reader_location_differs(stdout: str) -> bool:
    """msdiff reads each file through pwiz's reader, which appends a sourceFile for the file itself
    (location = its directory). The two files are mounted at /a and /b, so that one location always
    differs. True when that is the ONLY difference: the '+' and '-' blocks are identical after masking
    /a and /b, and contain nothing but the msdata/sourceFile context lines."""
    text = stdout.replace("\r\n", "\n").replace("file:///Z:\\a", "<DIR>").replace("file:///Z:\\b", "<DIR>")
    lines = [ln for ln in text.split("\n") if ln.strip()]
    if not lines or lines[0].strip() != "+":
        return False
    try:
        minus = next(i for i, ln in enumerate(lines) if ln.strip() == "-")
    except StopIteration:
        return False
    plus_block, minus_block = lines[1:minus], lines[minus + 1 :]
    if plus_block != minus_block:
        return False
    return all(ln.strip().split(" ", 1)[0] in _MSDIFF_CONTEXT_KEYS for ln in plus_block)


def cache_size_bytes() -> int:
    total = 0
    for root, _dirs, files in os.walk(config.ORACLE_CACHE):
        for f in files:
            try:
                total += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return total
