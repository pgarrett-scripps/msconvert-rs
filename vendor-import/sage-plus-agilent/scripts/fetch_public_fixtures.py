"""Fetch the public ProteoWizard Agilent test acquisitions at a fixed pwiz revision.

Usage: python scripts/fetch_public_fixtures.py [DEST]   (default: corpus/public)

Files land in DEST/Reader_Agilent_Test.data/; point AGILENT_PUBLIC_CORPUS there and run
`cargo test -p sage-plus-agilent --test public_fixtures -- --ignored`. Every file is checked
against its SHA-256 in scripts/public-fixtures.json; files already present and correct are
not downloaded again. Output paths come from the manifest, never from the archive.
"""
import hashlib
import io
import json
import sys
import tarfile
import urllib.parse
import urllib.request
from pathlib import Path, PurePosixPath

root = Path(__file__).resolve().parent.parent
manifest = json.loads((root / "scripts/public-fixtures.json").read_text())
destination = Path(sys.argv[1]) if len(sys.argv) > 1 else root / "corpus/public"
base = manifest["base"].format(revision=manifest["revision"])
agent = "sage-plus-agilent fixture fetch"


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def target(name):
    rel = PurePosixPath(name)
    if rel.is_absolute() or ".." in rel.parts:
        raise RuntimeError(f"Unsafe fixture path in manifest: {name}")
    return destination.joinpath(*rel.parts)


def present(name, expected):
    path = target(name)
    return path.is_file() and sha256(path.read_bytes()) == expected


def write(name, data, expected):
    if sha256(data) != expected:
        raise RuntimeError(f"Fixture digest mismatch: {name}")
    path = target(name)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def get(rel):
    url = base + urllib.parse.quote(rel)
    request = urllib.request.Request(url, headers={"User-Agent": agent})
    with urllib.request.urlopen(request, timeout=120) as response:
        return response.read()


fetched = 0
for name, expected in manifest["files"].items():
    if present(name, expected):
        continue
    write(name, get(name), expected)
    fetched += 1

for archive, spec in manifest.get("archives", {}).items():
    missing = {m: h for m, h in spec["members"].items() if not present(m, h)}
    if not missing:
        continue
    data = get(archive)
    if sha256(data) != spec["sha256"]:
        raise RuntimeError(f"Fixture digest mismatch: {archive}")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:bz2") as bundle:
        for member, expected in missing.items():
            handle = bundle.extractfile(member)
            if handle is None:
                raise RuntimeError(f"Fixture missing from {archive}: {member}")
            write(member, handle.read(), expected)
            fetched += 1

total = len(manifest["files"]) + sum(len(s["members"]) for s in manifest.get("archives", {}).values())
print(f"{total} fixture files verified in {destination} ({fetched} downloaded)")
