"""Fetch the public ProteoWizard Waters test acquisitions at an immutable pwiz revision.

Each member file of a `.raw` directory is downloaded on its own, checked against its SHA-256 in
scripts/public-fixtures.json and written under corpus/public/<acquisition>/<member>. Names come
from the manifest, never from the server.
"""
import hashlib
import json
from pathlib import Path
import urllib.request

root = Path(__file__).resolve().parent.parent
manifest = json.loads((root / "scripts/public-fixtures.json").read_text())
base = (
    "https://raw.githubusercontent.com/ProteoWizard/pwiz/"
    + manifest["revision"]
    + "/"
    + manifest["base"]
    + "/"
)
for acquisition, members in manifest["acquisitions"].items():
    destination = root / "corpus/public" / Path(acquisition).name
    destination.mkdir(parents=True, exist_ok=True)
    for name, expected in members.items():
        path = destination / Path(name).name
        if path.exists() and hashlib.sha256(path.read_bytes()).hexdigest() == expected:
            continue
        with urllib.request.urlopen(base + acquisition + "/" + name, timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != expected:
            raise RuntimeError(f"Fixture digest mismatch: {acquisition}/{name}")
        path.write_bytes(data)
    print(f"Verified {acquisition} ({len(members)} files)")
