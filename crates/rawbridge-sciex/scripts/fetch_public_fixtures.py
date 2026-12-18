"""Fetch the public SCIEX test acquisitions at a pinned ProteoWizard revision.

Files go to corpus/public (git-ignored) and are SHA-256 checked; nothing is committed.
"""
import hashlib
import json
import urllib.request
from pathlib import Path

root = Path(__file__).resolve().parent.parent
manifest = json.loads((root / "scripts/public-fixtures.json").read_text())
destination = root / "corpus/public"
destination.mkdir(parents=True, exist_ok=True)
base = (
    "https://raw.githubusercontent.com/ProteoWizard/pwiz/"
    + manifest["revision"]
    + "/"
    + manifest["directory"]
)
for name, expected in manifest["files"].items():
    path = destination / name
    if path.exists() and hashlib.sha256(path.read_bytes()).hexdigest() == expected:
        continue
    with urllib.request.urlopen(base + name, timeout=60) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != expected:
        raise RuntimeError(f"Fixture digest mismatch: {name}")
    path.write_bytes(data)
    print(f"Verified {name}")
