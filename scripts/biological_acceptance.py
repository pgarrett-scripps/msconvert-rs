#!/usr/bin/env python3
"""Run paired biological Sage searches with fixed inputs, repeats and explicit gates.

This evaluates the supplied acquisition and recipe only. A reported q value is a
search-engine estimate, not an independently measured false discovery rate.
"""
import argparse
import csv
import hashlib
import json
import math
import os
import shutil
import signal
from pathlib import Path
import statistics
import subprocess
import time


def identity(path):
    path = Path(path).resolve()
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return {'path': str(path), 'bytes': path.stat().st_size, 'sha256': digest.hexdigest()}


def finite(value):
    result = float(value)
    if not math.isfinite(result):
        raise ValueError(f'Non-finite search value: {value}')
    return result


def read_psms(path, q_value=0.01):
    required = {'scannr', 'rank', 'label', 'peptide', 'charge', 'spectrum_q',
                'precursor_ppm', 'rt', 'hyperscore', 'matched_peaks'}
    records = {}
    with Path(path).open(newline='') as stream:
        reader = csv.DictReader(stream, delimiter='\t')
        if not required.issubset(reader.fieldnames or []):
            raise ValueError(f'Missing required Sage columns in {path}')
        for row in reader:
            if int(row['rank']) != 1:
                continue
            scan = row['scannr']
            if not scan or scan in records:
                raise ValueError(f'Empty or duplicate rank-one scan identity in {path}: {scan}')
            q = finite(row['spectrum_q'])
            if not 0 <= q <= 1:
                raise ValueError(f'Invalid spectrum q value: {q}')
            records[scan] = {
                'peptide': row['peptide'], 'charge': int(row['charge']),
                'label': int(row['label']), 'q_value': q,
                'accepted_target': int(row['label']) == 1 and q <= q_value,
                **{key: finite(row[key]) for key in ['precursor_ppm', 'rt', 'hyperscore', 'matched_peaks']},
            }
    return records


def distribution(values):
    values = sorted(values)
    if not values:
        return {'n': 0, 'median': None, 'p95': None, 'maximum': None}
    return {'n': len(values), 'median': statistics.median(values),
            'p95': values[math.ceil(len(values) * 0.95) - 1], 'maximum': values[-1]}


def summary(records):
    accepted = [row for row in records.values() if row['accepted_target']]
    return {'rank_one_matches': len(records), 'target_psms_at_q_threshold': len(accepted),
            'modified_peptides_at_q_threshold': len({r['peptide'] for r in accepted}),
            'absolute_precursor_error_ppm': distribution([abs(r['precursor_ppm']) for r in accepted]),
            'retention_time_minutes': distribution([r['rt'] for r in accepted])}


def assignment(row):
    return row['peptide'], row['charge'], row['label']


def compare(reference, native):
    common = set(reference) & set(native)
    matched = [scan for scan in common if assignment(reference[scan]) == assignment(native[scan])]
    ref_accepted = {(scan, *assignment(r)) for scan, r in reference.items() if r['accepted_target']}
    native_accepted = {(scan, *assignment(r)) for scan, r in native.items() if r['accepted_target']}
    intersection = ref_accepted & native_accepted
    union = ref_accepted | native_accepted
    return {
        'common_rank_one_scans': len(common),
        'reference_only_rank_one_scans': len(set(reference) - set(native)),
        'native_only_rank_one_scans': len(set(native) - set(reference)),
        'same_scan_peptide_charge_label': len(matched),
        'assignment_agreement': len(matched) / len(common) if common else None,
        'accepted_target_intersection': len(intersection),
        'accepted_target_union': len(union),
        'accepted_target_jaccard': len(intersection) / len(union) if union else None,
        'reference_accepted_target_recovery': len(intersection) / len(ref_accepted) if ref_accepted else None,
        'native_accepted_target_recovery': len(intersection) / len(native_accepted) if native_accepted else None,
        'paired_absolute_deltas': {
            key: distribution([abs(reference[s][key] - native[s][key]) for s in matched])
            for key in ['precursor_ppm', 'rt', 'hyperscore', 'matched_peaks', 'q_value']
        },
    }


def gates(pair, ref_summary, native_summary, minimum_psms, minimum_agreement, tolerance):
    failures = []
    if min(ref_summary['target_psms_at_q_threshold'], native_summary['target_psms_at_q_threshold']) < minimum_psms:
        failures.append('insufficient accepted target PSMs')
    if pair['reference_only_rank_one_scans'] or pair['native_only_rank_one_scans']:
        failures.append('rank-one scan set differs')
    for key in ['assignment_agreement', 'accepted_target_jaccard']:
        if pair[key] is None or pair[key] < minimum_agreement:
            failures.append(f'{key} below threshold')
    for key in ['precursor_ppm', 'rt', 'hyperscore', 'matched_peaks']:
        maximum = pair['paired_absolute_deltas'][key]['maximum']
        if maximum is None or maximum > tolerance:
            failures.append(f'{key} paired difference exceeds tolerance')
    return failures


def run_command(command, log_path, threads, timeout):
    started = time.monotonic()
    with log_path.open('w') as stream:
        process = subprocess.Popen(list(map(str, command)), stdout=stream, stderr=subprocess.STDOUT,
                                   start_new_session=os.name != 'nt',
                                   env={**os.environ, 'RAYON_NUM_THREADS': str(threads)})
        try:
            code = process.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            if os.name == 'nt':
                process.terminate()
            else:
                os.killpg(process.pid, signal.SIGINT)
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                if os.name == 'nt':
                    process.kill()
                else:
                    os.killpg(process.pid, signal.SIGKILL)
                process.wait()
            raise
    elapsed = time.monotonic() - started
    if code:
        raise RuntimeError(f'Command exited {code}. See {log_path}')
    return {'command': list(map(str, command)), 'elapsed_seconds': elapsed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['converter', 'sage', 'source', 'fasta', 'config', 'out']:
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--reference', type=Path, help='Independent reference. Defaults to source for open-format roundtrip.')
    parser.add_argument('--provenance', type=Path, help='JSON provenance statement recorded unchanged in evidence')
    parser.add_argument('--conversion-options', type=Path, help='JSON array of conversion arguments. Default ["--mzML"].')
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--threads', type=int, default=2)
    parser.add_argument('--timeout', type=float, default=900)
    parser.add_argument('--q-value', type=float, default=0.01)
    parser.add_argument('--minimum-psms', type=int, default=100)
    parser.add_argument('--minimum-agreement', type=float, default=1.0)
    parser.add_argument('--numeric-tolerance', type=float, default=0.000001)
    args = parser.parse_args()
    if args.repeats < 2 or args.threads < 1 or args.minimum_psms < 1 or not 0 < args.q_value <= 1 or not 0 < args.minimum_agreement <= 1 or not math.isfinite(args.numeric_tolerance) or args.numeric_tolerance < 0 or not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error('Invalid repeats, threads, PSM minimum, threshold, tolerance or timeout')
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    paths = {key: getattr(args, key).resolve() for key in ['converter', 'sage', 'source', 'fasta', 'config']}
    paths['reference'] = (args.reference or args.source).resolve()
    supplied_executables = {key: identity(paths[key]) for key in ['converter', 'sage']}
    binary_dir = args.out / 'bin'
    binary_dir.mkdir()
    for key in ['converter', 'sage']:
        pinned = binary_dir / paths[key].name
        shutil.copy2(paths[key], pinned)
        if identity(pinned)['sha256'] != supplied_executables[key]['sha256']:
            raise ValueError(f'{key} changed while copying the executable')
        paths[key] = pinned
    before = {key: identity(path) for key, path in paths.items()}
    config = json.loads(paths['config'].read_text())
    config['database']['fasta'] = str(paths['fasta'])
    config['output_filter'] = {'psm_q_value': 1.0}
    config['report_psms'] = 1
    config['chimera'] = False
    for key in ['mzml_paths', 'output_directory', 'quant', 'spectral_library']:
        config.pop(key, None)
    effective = args.out / 'sage-config.json'
    effective.write_text(json.dumps(config, indent=2) + '\n')
    options = json.loads(args.conversion_options.read_text()) if args.conversion_options else ['--mzML']
    if not isinstance(options, list) or not all(isinstance(x, str) for x in options):
        raise ValueError('Conversion options must be a JSON array of strings')
    converted_dir = args.out / 'converted'
    commands = [run_command([paths['converter'], paths['source'], *options, '-o', converted_dir],
                            args.out / 'conversion.log', args.threads, args.timeout)]
    outputs = list(converted_dir.glob('*.mzML')) + list(converted_dir.glob('*.mzML.gz'))
    if len(outputs) != 1:
        raise ValueError(f'Expected one mzML output, found {len(outputs)}')
    native = outputs[0]
    runs = {'reference': [], 'native': []}
    for repeat in range(args.repeats):
        for name, spectra in [('reference', paths['reference']), ('native', native)]:
            output = args.out / f'{name}-{repeat + 1}'
            command = [paths['sage'], effective, spectra, '-o', output,
                       '--disable-telemetry-i-dont-want-to-improve-sage']
            commands.append(run_command(command, args.out / f'{name}-{repeat + 1}.log', args.threads, args.timeout))
            results = list(output.glob('*.sage.tsv'))
            if len(results) != 1:
                raise ValueError(f'Expected one Sage TSV in {output}')
            records = read_psms(results[0], args.q_value)
            runs[name].append({'records': records, 'summary': summary(records), 'tsv': identity(results[0])})
            print(json.dumps({'finished': name, 'repeat': repeat + 1, **summary(records)}), flush=True)
    comparisons = []
    for repeat in range(args.repeats):
        comparisons.append((f'paired-{repeat + 1}', runs['reference'][repeat], runs['native'][repeat]))
    for name in runs:
        for repeat in range(1, args.repeats):
            comparisons.append((f'{name}-repeat-{repeat + 1}', runs[name][0], runs[name][repeat]))
    results = []
    for name, reference_run, native_run in comparisons:
        pair = compare(reference_run['records'], native_run['records'])
        failures = gates(pair, reference_run['summary'], native_run['summary'], args.minimum_psms,
                         args.minimum_agreement, args.numeric_tolerance)
        results.append({'name': name, 'passed': not failures, 'failures': failures, **pair})
    after = {key: identity(path) for key, path in paths.items()}
    unchanged = before == after
    report = {
        'schema_version': 1, 'passed': unchanged and all(r['passed'] for r in results),
        'scope': 'supplied biological acquisition and recipe only, not cross-instrument sensitivity or independently validated FDR',
        'reference_mode': 'independent supplied reference' if args.reference else 'source open-format roundtrip',
        'provenance': json.loads(args.provenance.read_text()) if args.provenance else {'status': 'not supplied'},
        'identities': before, 'supplied_executables': supplied_executables, 'inputs_unchanged': unchanged, 'native_output': identity(native),
        'effective_search_config': config, 'effective_search_config_identity': identity(effective),
        'thresholds': {'q_value': args.q_value, 'minimum_psms': args.minimum_psms,
                       'minimum_agreement': args.minimum_agreement, 'numeric_tolerance': args.numeric_tolerance},
        'repeats': args.repeats, 'threads': args.threads, 'commands': commands,
        'runs': {name: [{k: v for k, v in run.items() if k != 'records'} for run in group] for name, group in runs.items()},
        'comparisons': results,
    }
    (args.out / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'passed': report['passed'], 'summary': str(args.out / 'summary.json')}))
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
