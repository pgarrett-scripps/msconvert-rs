#!/usr/bin/env python3
"""Fetch and verify a checksum-pinned qualification corpus without modifying sources."""
import argparse
import hashlib
import json
import os
import tempfile
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path


def sha256(path):
    value = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            value.update(block)
    return value.hexdigest()


def safe_target(root, relative):
    path = Path(relative)
    if path.is_absolute() or '..' in path.parts or not path.parts:
        raise ValueError('Corpus paths must remain inside the selected root')
    target = root / path
    if not target.resolve().is_relative_to(root.resolve()):
        raise ValueError('Corpus path escapes through a symbolic link')
    return target


def extract_archive(archive, items, root, extract=False, max_bytes=100_000_000):
    results = []
    with zipfile.ZipFile(archive) as source:
        for item in items:
            target = safe_target(root, item['path'])
            if target.exists():
                status = 'verified' if target.is_file() and target.stat().st_size == item['size'] and sha256(target) == item['sha256'] else 'mismatch'
            elif extract:
                info = source.getinfo(item['member'])
                if info.file_size != item['size'] or not 0 <= info.file_size <= max_bytes:
                    raise ValueError('Archive member violates pinned size or extraction budget')
                target.parent.mkdir(parents=True, exist_ok=True)
                temporary = None
                try:
                    with tempfile.NamedTemporaryFile(dir=target.parent, prefix='.extract-', delete=False) as out:
                        temporary = Path(out.name)
                        with source.open(info) as member:
                            total = 0
                            while block := member.read(min(1024 * 1024, item['size'] + 1 - total)):
                                total += len(block)
                                if total > item['size']:
                                    raise ValueError('Archive member exceeds pinned size')
                                out.write(block)
                    if temporary.stat().st_size != item['size'] or sha256(temporary) != item['sha256']:
                        raise ValueError('Archive member checksum mismatch')
                    os.link(temporary, target)
                    status = 'verified'
                finally:
                    if temporary:
                        temporary.unlink(missing_ok=True)
            else:
                status = 'missing'
            results.append({'path': item['path'], 'status': status})
    return results


def acquire(manifest, root, fetch=False, max_download_bytes=100_000_000):
    if manifest.get('schema_version') != 1:
        raise ValueError('Unsupported corpus manifest schema')
    results = []
    seen = set()
    for acquisition in manifest['acquisitions']:
        for item in acquisition['files']:
            relative = item['path']
            if relative in seen:
                raise ValueError('Duplicate corpus destination')
            seen.add(relative)
            target = safe_target(root, relative)
            status = 'missing'
            if target.exists():
                status = 'verified' if target.is_file() and target.stat().st_size == item['size'] and sha256(target) == item['sha256'] else 'mismatch'
            elif fetch and item.get('url'):
                url = item['url']
                if urllib.parse.urlsplit(url).scheme != 'https':
                    raise ValueError('Corpus downloads require HTTPS')
                if not 0 <= item['size'] <= max_download_bytes:
                    raise ValueError('Pinned file exceeds download budget')
                target.parent.mkdir(parents=True, exist_ok=True)
                temporary = None
                try:
                    with tempfile.NamedTemporaryFile(dir=target.parent, prefix='.download-', delete=False) as out:
                        temporary = Path(out.name)
                        with urllib.request.urlopen(url, timeout=60) as response:
                            if urllib.parse.urlsplit(response.geturl()).scheme != 'https':
                                raise ValueError('Download redirected outside HTTPS')
                            total = 0
                            while block := response.read(min(1024 * 1024, item['size'] + 1 - total)):
                                total += len(block)
                                if total > item['size']:
                                    raise ValueError('Download exceeds pinned size')
                                out.write(block)
                    if temporary.stat().st_size != item['size'] or sha256(temporary) != item['sha256']:
                        raise ValueError('Downloaded file does not match pinned size and checksum')
                    os.link(temporary, target)
                    status = 'verified'
                finally:
                    if temporary:
                        temporary.unlink(missing_ok=True)
            results.append({'acquisition': acquisition['id'], 'path': relative, 'status': status})
            if item.get('extract') and status == 'verified':
                for entry in extract_archive(target, item['extract'], root, fetch, max_download_bytes):
                    entry['acquisition'] = acquisition['id']
                    results.append(entry)
    return {'schema_version': 1, 'status': 'verified' if all(v['status'] == 'verified' for v in results) else 'incomplete', 'files': results}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('manifest', type=Path)
    p.add_argument('--root', type=Path, required=True)
    p.add_argument('--fetch', action='store_true')
    p.add_argument('--max-download-bytes', type=int, default=100_000_000)
    args = p.parse_args()
    try:
        result = acquire(json.loads(args.manifest.read_text()), args.root, args.fetch, args.max_download_bytes)
    except Exception as error:
        print(json.dumps({'schema_version': 1, 'status': 'error', 'message': str(error)}))
        return 2
    print(json.dumps(result, indent=2))
    return 0 if result['status'] == 'verified' else 1


if __name__ == '__main__':
    raise SystemExit(main())
