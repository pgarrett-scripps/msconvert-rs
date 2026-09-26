#!/usr/bin/env python3
"""Reproducible local conversion benchmarks with GNU time and source integrity checks."""
import argparse
import hashlib
import json
import math
import os
import platform
import signal
import statistics
import subprocess
import time
from pathlib import Path


def digest(path):
    result = []
    files = sorted(p for p in path.rglob('*') if p.is_file()) if path.is_dir() else [path]
    for file in files:
        h = hashlib.sha256()
        with file.open('rb') as source:
            for block in iter(lambda: source.read(1024 * 1024), b''):
                h.update(block)
        result.append({'path': str(file.relative_to(path)) if path.is_dir() else file.name, 'size': file.stat().st_size, 'sha256': h.hexdigest()})
    return result


def run(args):
    config = json.loads(args.config.read_text())
    if config.get('schema_version') != 1:
        raise ValueError('Unsupported benchmark config')
    if args.repeats < 1 or args.warmups < 0:
        raise ValueError('Repeat count must be positive and warmups nonnegative')
    binary = args.binary.resolve(strict=True)
    root = args.root.resolve(strict=True)
    args.out.mkdir(parents=True, exist_ok=False)
    result = {'schema_version': 1, 'binary': {'path': str(binary), 'sha256': digest(binary)[0]['sha256'], 'version': subprocess.check_output([str(binary), '--version'], text=True).strip()}, 'environment': {'platform': platform.platform(), 'machine': platform.machine(), 'python': platform.python_version(), 'cpu_count': os.cpu_count(), 'cache_policy': 'warm cache, no privileged cache eviction', 'memory_metric': 'GNU time maximum RSS in KiB, not aggregate concurrent process RSS'}, 'config': config, 'warmups': args.warmups, 'repeats': args.repeats, 'cases': []}
    try:
        for index, case in enumerate(config['cases']):
            source = (root / case['input']).resolve(strict=True)
            before = digest(source)
            samples = []
            entry = {'id': case['id'], 'source': before, 'flags': case.get('flags', []), 'samples': samples}
            result['cases'].append(entry)
            for iteration in range(args.warmups + args.repeats):
                work = args.out / f'case-{index}-run-{iteration}'
                work.mkdir()
                metrics = work / 'time.txt'
                command = ['/usr/bin/time', '-f', '%e %M %U %S', '-o', str(metrics), str(binary), str(source), *case.get('flags', []), '-o', str(work / 'output'), '--json', '--timeout-seconds', str(math.ceil(args.timeout_seconds))]
                started = time.monotonic()
                with (work / 'stdout.json').open('wb') as stdout, (work / 'stderr.log').open('wb') as stderr:
                    process = subprocess.Popen(command, stdout=stdout, stderr=stderr, start_new_session=True)
                    try:
                        code = process.wait(timeout=args.timeout_seconds + 5)
                        finished = time.monotonic()
                    except (subprocess.TimeoutExpired, KeyboardInterrupt):
                        os.killpg(process.pid, signal.SIGINT)
                        try:
                            process.wait(timeout=5)
                        except subprocess.TimeoutExpired:
                            os.killpg(process.pid, signal.SIGKILL)
                            process.wait()
                        raise
                if code:
                    raise ValueError(f"Benchmark {case['id']} failed, see {work / 'stderr.log'}")
                elapsed, rss, user, system = metrics.read_text().splitlines()[-1].split()
                artifacts = digest(work / 'output')
                sample = {'wall_seconds': finished - started, 'gnu_time_seconds': float(elapsed), 'max_rss_kib': int(rss), 'user_seconds': float(user), 'system_seconds': float(system), 'output_bytes': sum(a['size'] for a in artifacts), 'artifacts': artifacts}
                if iteration >= args.warmups:
                    samples.append(sample)
            if before != digest(source):
                raise ValueError('Source changed during benchmark')
            entry['source_unchanged'] = True
            entry['median'] = {key: statistics.median(s[key] for s in samples) for key in ['wall_seconds', 'max_rss_kib', 'output_bytes', 'user_seconds', 'system_seconds']}
        if digest(binary)[0]['sha256'] != result['binary']['sha256']:
            raise ValueError('Benchmark executable changed during measurement')
        result['status'] = 'complete'
    except BaseException as error:
        result['status'] = 'error'
        result['error'] = str(error)
        raise
    finally:
        (args.out / 'benchmark.json').write_text(json.dumps(result, indent=2) + '\n')
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary', type=Path, required=True)
    p.add_argument('--config', type=Path, required=True)
    p.add_argument('--root', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--repeats', type=int, default=3)
    p.add_argument('--warmups', type=int, default=1)
    p.add_argument('--timeout-seconds', type=float, default=300)
    args = p.parse_args()
    result = run(args)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
