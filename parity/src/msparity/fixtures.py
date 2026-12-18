"""Fixture manifest (parity/fixtures.toml): loading, hashing, fetching and cell expansion."""

from __future__ import annotations

import fnmatch
import hashlib
import json
import os
import shutil
import tarfile
import threading
import tomllib
import urllib.request
from dataclasses import dataclass, field, replace
from pathlib import Path

from . import config

OPEN_INPUT_FORMATS = {"mzML", "mzXML", "MGF", "MS1", "MS2", "mzMLb", "mz5"}


@dataclass(frozen=True)
class Fixture:
    id: str
    vendor: str
    input_format: str
    mode: str
    licence: str
    cellsets: tuple[str, ...]
    path: str | None = None
    archive: str | None = None
    member: str | None = None
    url: str | None = None
    sha256: str | None = None
    size: int | None = None
    precision: float | None = None
    notes: str = ""
    tags: tuple[str, ...] = ()

    @property
    def local_path(self) -> Path:
        if self.path:
            return config.expand(self.path)
        if self.archive:
            return archive_dir(self.archive) / (self.member or "")
        if self.url:
            name = self.url.rstrip("/").rsplit("/", 1)[-1]
            return config.FIXTURE_ROOT / "url" / (self.sha256 or "unknown") / name
        raise ValueError(f"fixture {self.id}: needs path, archive+member or url")

    @property
    def diff_precision(self) -> float:
        if self.precision is not None:
            return self.precision
        if self.input_format in OPEN_INPUT_FORMATS:
            return config.DEFAULT_PRECISION
        return config.VENDOR_PRECISION.get(self.vendor.lower(), config.DEFAULT_PRECISION)

    @property
    def is_open_format(self) -> bool:
        return self.input_format in OPEN_INPUT_FORMATS

    @property
    def heavy(self) -> bool:
        return (self.size or 0) > config.HEAVY_INPUT_BYTES or "heavy" in self.tags


@dataclass(frozen=True)
class Cell:
    fixture: Fixture
    cell_id: str
    args: tuple[str, ...]
    kind: str = "format"
    note: str = ""
    ub_reason: str | None = None  # oracle undefined behaviour: reported as tier "UB", never pass/fail

    @property
    def key(self) -> str:
        return f"{self.fixture.id}::{self.cell_id}"

    @property
    def flags_hash(self) -> str:
        return flags_hash(self.args)


def flags_hash(args) -> str:
    return hashlib.sha256(json.dumps(list(args)).encode()).hexdigest()[:16]


@dataclass
class Manifest:
    fixtures: list[Fixture]
    cellsets: dict[str, list[dict]]
    path: Path = field(default=config.MANIFEST)
    oracle_ub: list[dict] = field(default_factory=list)

    def ub_reason(self, key: str) -> str | None:
        for entry in self.oracle_ub:
            if fnmatch.fnmatchcase(key, entry["cell"]):
                return entry["reason"]
        return None

    def fixture(self, fixture_id: str) -> Fixture:
        for f in self.fixtures:
            if f.id == fixture_id:
                return f
        raise KeyError(f"unknown fixture {fixture_id!r}")

    def cells(self, fixtures: str | None = None, cells: str | None = None) -> list[Cell]:
        """Expand fixtures x cellsets. `fixtures` and `cells` are glob patterns (comma-separated)."""
        out = []
        for f in self.fixtures:
            if fixtures and not _match_any(f.id, fixtures):
                continue
            for setname in f.cellsets:
                if setname not in self.cellsets:
                    raise KeyError(f"fixture {f.id}: unknown cellset {setname!r}")
                for spec in self.cellsets[setname]:
                    cell = Cell(
                        fixture=f,
                        cell_id=spec["id"],
                        args=tuple(spec.get("args", [])),
                        kind=spec.get("kind", setname),
                        note=spec.get("note", ""),
                    )
                    reason = self.ub_reason(cell.key)
                    if reason:
                        cell = replace(cell, ub_reason=reason)
                    if cells and not (_match_any(cell.key, cells) or _match_any(cell.cell_id, cells)):
                        continue
                    out.append(cell)
        seen = set()
        for c in out:
            if c.key in seen:
                raise ValueError(f"duplicate cell {c.key}")
            seen.add(c.key)
        return out


def _match_any(value: str, patterns: str) -> bool:
    return any(fnmatch.fnmatchcase(value, p.strip()) for p in patterns.split(",") if p.strip())


def load_manifest(path: Path | None = None) -> Manifest:
    path = path or config.MANIFEST
    with open(path, "rb") as fh:
        data = tomllib.load(fh)
    fixtures = []
    ids = set()
    for raw in data.get("fixture", []):
        raw = dict(raw)
        for key in ("cellsets", "tags"):
            raw[key] = tuple(raw.get(key, ()))
        fx = Fixture(**raw)
        if fx.id in ids:
            raise ValueError(f"duplicate fixture id {fx.id}")
        ids.add(fx.id)
        fixtures.append(fx)
    cellsets = {name: list(body.get("cells", [])) for name, body in data.get("cellset", {}).items()}
    ub = list(data.get("oracle_ub", []))
    for entry in ub:
        if not entry.get("cell") or not entry.get("reason"):
            raise ValueError(f"oracle_ub entry needs cell and reason: {entry}")
    return Manifest(fixtures=fixtures, cellsets=cellsets, path=path, oracle_ub=ub)


# ---------------------------------------------------------------- hashing


def _load_hash_cache() -> dict:
    try:
        return json.loads(config.HASH_CACHE.read_text())
    except (OSError, ValueError):
        return {}


def _save_hash_cache(cache: dict) -> None:
    config.HASH_CACHE.parent.mkdir(parents=True, exist_ok=True)
    tmp = config.HASH_CACHE.with_suffix(f".{os.getpid()}.{threading.get_ident()}.tmp")
    tmp.write_text(json.dumps(cache, indent=0, sort_keys=True))
    tmp.replace(config.HASH_CACHE)  # atomic; concurrent writers may drop each other's entries (only a cache)


def file_sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for block in iter(lambda: fh.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def file_sha1(path: Path) -> str:
    h = hashlib.sha1()
    with open(path, "rb") as fh:
        for block in iter(lambda: fh.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def _stat_key(path: Path) -> list:
    if path.is_dir():
        entries = []
        for p in sorted(path.rglob("*")):
            if p.is_file():
                st = p.stat()
                entries.append([str(p.relative_to(path)), st.st_size, st.st_mtime_ns])
        return entries
    st = path.stat()
    return [st.st_size, st.st_mtime_ns]


def input_sha256(path: Path) -> str:
    """SHA-256 of a file, or of a directory tree (sorted 'relpath\\0sha256\\n' lines). Cached by stat."""
    path = path.resolve()
    cache = _load_hash_cache()
    key = str(path)
    stat = _stat_key(path)
    hit = cache.get(key)
    if hit and hit.get("stat") == stat:
        return hit["sha256"]
    if path.is_dir():
        h = hashlib.sha256()
        for p in sorted(path.rglob("*")):
            if p.is_file():
                h.update(f"{p.relative_to(path)}\0{file_sha256(p)}\n".encode())
        digest = h.hexdigest()
    else:
        digest = file_sha256(path)
    cache[key] = {"stat": stat, "sha256": digest}
    _save_hash_cache(cache)
    return digest


def input_size(path: Path) -> int:
    if path.is_dir():
        return sum(p.stat().st_size for p in path.rglob("*") if p.is_file())
    return path.stat().st_size


# ---------------------------------------------------------------- fetching


def archive_dir(archive: str) -> Path:
    name = Path(archive).name
    for suffix in (".tar.bz2", ".tar.gz", ".tgz", ".tar"):
        if name.endswith(suffix):
            name = name[: -len(suffix)]
            break
    return config.FIXTURE_ROOT / name


def ensure_local(fx: Fixture) -> Path:
    """Make the fixture available locally (extract tarball / download URL). Returns its path."""
    if fx.archive:
        dest = archive_dir(fx.archive)
        marker = dest / ".extracted"
        if not marker.exists():
            src = config.expand(fx.archive)
            tmp = dest.with_name(dest.name + ".partial")
            shutil.rmtree(tmp, ignore_errors=True)
            tmp.mkdir(parents=True)
            with tarfile.open(src) as tar:
                tar.extractall(tmp, filter="data")
            # pwiz tarballs contain a top-level Reader_X_Test.data/ directory; flatten it.
            children = [p for p in tmp.iterdir()]
            if len(children) == 1 and children[0].is_dir():
                inner = children[0]
                for p in inner.iterdir():
                    p.rename(tmp / p.name)
                inner.rmdir()
            (tmp / ".extracted").write_text(str(src) + "\n")
            shutil.rmtree(dest, ignore_errors=True)
            tmp.rename(dest)
    elif fx.url and not fx.path:
        dest = fx.local_path
        if not dest.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            tmp = dest.with_name(dest.name + ".partial")
            req = urllib.request.Request(fx.url, headers={"User-Agent": "msparity"})
            with urllib.request.urlopen(req) as resp, open(tmp, "wb") as out:
                shutil.copyfileobj(resp, out)
            if fx.sha256 and file_sha256(tmp) != fx.sha256:
                tmp.unlink()
                raise ValueError(f"fixture {fx.id}: downloaded sha256 mismatch")
            tmp.rename(dest)
    path = fx.local_path
    if not path.exists():
        raise FileNotFoundError(f"fixture {fx.id}: {path} not found")
    return path


def verify(fx: Fixture, rehash: bool = True) -> list[str]:
    """Return a list of problems (empty if the fixture matches the manifest)."""
    problems = []
    try:
        path = ensure_local(fx)
    except Exception as exc:  # noqa: BLE001
        return [str(exc)]
    size = input_size(path)
    if fx.size is not None and size != fx.size:
        problems.append(f"size {size} != manifest {fx.size}")
    if rehash and fx.sha256:
        digest = input_sha256(path)
        if digest != fx.sha256:
            problems.append(f"sha256 {digest} != manifest {fx.sha256}")
    return problems


def describe_env() -> dict:
    return {"cache_root": str(config.CACHE_ROOT), "pwiz_root": str(config.PWIZ_ROOT), "uid": os.getuid()}
