#!/usr/bin/env python3
"""Compare mzML scientific content by native identity, with explicit tolerances."""
import argparse
import base64
import copy
import gzip
import hashlib
import json
import math
import sqlite3
import struct
import tempfile
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

NS = '{http://psi.hupo.org/ms/mzml}'
ARRAY_TYPES = {'MS:1000514': 'mz', 'MS:1000515': 'intensity', 'MS:1000595': 'time', 'MS:1002476': 'ion_mobility', 'MS:1002816': 'inverse_mobility', 'MS:1003008': 'raw_ion_mobility'}
DTYPES = {'MS:1000523': 'd', 'MS:1000521': 'f', 'MS:1000522': 'q', 'MS:1000519': 'i'}

def digest(path):
    value = hashlib.sha256()
    with open(path, 'rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            value.update(block)
    return value.hexdigest()

def params(element):
    return {p.attrib['accession']: p.attrib for p in element.findall(NS + 'cvParam')}

def number(value):
    result = float(value)
    if not math.isfinite(result):
        raise ValueError('Nonfinite scientific value')
    return result

def param_list(element):
    result = []
    for p in element:
        if p.tag == NS + 'cvParam':
            value = p.get('value', '')
            try:
                value = number(value)
            except ValueError:
                if value.lower() in ['nan', 'inf', '-inf', 'infinity', '-infinity']:
                    raise
            result.append([p.get('accession'), value, p.get('unitAccession')])
    return sorted(result, key=lambda v: json.dumps(v))

def tree_metadata(element):
    return {'params': param_list(element), 'attributes': {k: v for k, v in element.attrib.items() if k not in ['count']}, 'children': [{c.tag.removeprefix(NS): tree_metadata(c)} for c in element if c.tag not in [NS + 'cvParam', NS + 'userParam']]}

def decode_array(element, max_values):
    cv = params(element)
    codes = [v for k, v in DTYPES.items() if k in cv]
    if len(codes) != 1:
        raise ValueError('Array requires exactly one supported numeric type')
    if not ('MS:1000574' in cv or 'MS:1000576' in cv):
        raise ValueError('Unsupported binary compression, only zlib and uncompressed supported')
    if any(k.startswith('MS:10023') and k in ['MS:1002312', 'MS:1002313', 'MS:1002314'] for k in cv):
        raise ValueError('Numpress comparison requires an external decoder')
    raw = base64.b64decode(''.join((element.findtext(NS + 'binary') or '').split()), validate=True)
    limit = max_values * struct.calcsize(codes[0])
    if 'MS:1000574' in cv:
        decoder = zlib.decompressobj()
        raw = decoder.decompress(raw, limit + 1)
        if len(raw) > limit or not decoder.eof or decoder.unused_data:
            raise ValueError('Invalid or oversized zlib array')
    if len(raw) > limit or len(raw) % struct.calcsize(codes[0]):
        raise ValueError('Invalid or oversized binary array')
    labels = [(v, cv[k].get('unitAccession')) for k, v in ARRAY_TYPES.items() if k in cv]
    if not labels:
        excluded = set(DTYPES) | {'MS:1000574', 'MS:1000576'}
        labels = [(k + ':' + v.get('value', ''), v.get('unitAccession')) for k, v in cv.items() if k not in excluded]
    if len(labels) != 1:
        raise ValueError('Ambiguous binary array identity')
    values = [x[0] for x in struct.iter_unpack('<' + codes[0], raw)]
    if any(not math.isfinite(v) for v in values):
        raise ValueError('Nonfinite binary array')
    return labels[0][0], {'unit': labels[0][1], 'values': values}

def spectra(path, ignore_zero_padding=False, max_values=10_000_000):
    opener = gzip.open if str(path).endswith('.gz') else open
    groups = {}
    found_mzml = False
    found_spectrum_list = False
    with opener(path, 'rb') as source:
        for event, element in ET.iterparse(source, events=('end',)):
            if element.tag == NS + 'mzML':
                found_mzml = True
            if element.tag == NS + 'spectrumList':
                found_spectrum_list = True
            if element.tag == NS + 'referenceableParamGroup':
                identity = element.get('id')
                if not identity or identity in groups:
                    raise ValueError('Missing or duplicate referenceable parameter group identity')
                groups[identity] = [copy.deepcopy(c) for c in element]
            if element.tag == NS + 'referenceableParamGroupRef' and element.get('ref') not in groups:
                raise ValueError('Unresolved referenceable parameter group')
            if element.tag != NS + 'spectrum':
                continue
            for parent in element.iter():
                for child in list(parent):
                    if child.tag == NS + 'referenceableParamGroupRef':
                        parent.remove(child)
                        parent.extend(copy.deepcopy(groups[child.get('ref')]))
            identity = element.get('id')
            if not identity:
                raise ValueError('Spectrum has no native identity')
            cv = params(element)
            if {'MS:1000130', 'MS:1000129'}.issubset(cv) or {'MS:1000127', 'MS:1000128'}.issubset(cv):
                raise ValueError('Contradictory polarity or continuity')
            metadata = {'ms_level': cv.get('MS:1000511', {}).get('value'), 'polarity': 'positive' if 'MS:1000130' in cv else 'negative' if 'MS:1000129' in cv else None, 'continuity': 'profile' if 'MS:1000128' in cv else 'centroid' if 'MS:1000127' in cv else None, 'scan_times_seconds': [], 'scan_mobility': [], 'precursors': []}
            for scan in element.findall(NS + 'scanList/' + NS + 'scan'):
                for p in scan.findall(NS + 'cvParam'):
                    if p.get('accession') == 'MS:1000016':
                        unit = p.get('unitAccession')
                        if unit not in ['UO:0000010', 'UO:0000031']:
                            raise ValueError('Unknown retention time unit')
                        metadata['scan_times_seconds'].append(number(p.get('value')) * (60 if unit == 'UO:0000031' else 1))
                    if p.get('accession') in ['MS:1002476', 'MS:1002815', 'MS:1001581']:
                        metadata['scan_mobility'].append([p.get('accession'), number(p.get('value')), p.get('unitAccession')])
            metadata['precursors'] = [tree_metadata(p) for p in element.findall(NS + 'precursorList/' + NS + 'precursor')]
            arrays = {}
            expected = int(element.get('defaultArrayLength', '0'))
            for a in element.findall(NS + 'binaryDataArrayList/' + NS + 'binaryDataArray'):
                key, decoded = decode_array(a, max_values)
                if key in arrays:
                    raise ValueError('Duplicate array identity')
                if len(decoded['values']) != int(a.get('arrayLength', str(expected))):
                    raise ValueError('Array length disagrees with declaration')
                arrays[key] = decoded
            if not {'mz', 'intensity'}.issubset(arrays) or len(arrays['mz']['values']) != len(arrays['intensity']['values']):
                raise ValueError('Missing or misaligned primary arrays')
            omitted = 0
            if ignore_zero_padding:
                indexes = [i for i, v in enumerate(arrays['intensity']['values']) if v != 0]
                omitted = expected - len(indexes)
                for array in arrays.values():
                    if len(array['values']) != expected:
                        raise ValueError('Cannot strip zero padding from nonaligned auxiliary array')
                    array['values'] = [array['values'][i] for i in indexes]
            yield identity, {'metadata': metadata, 'arrays': arrays}, omitted
            element.clear()
    if not found_mzml or not found_spectrum_list:
        raise ValueError('Expected mzML with a spectrum list')

def compare(left, right, *, ignore_zero_padding=False, absolute_tolerance=0.0, relative_tolerance=0.0, max_values=10_000_000):
    if absolute_tolerance < 0 or relative_tolerance < 0 or not all(math.isfinite(x) for x in [absolute_tolerance, relative_tolerance]):
        raise ValueError('Tolerances must be finite and nonnegative')
    result = {'schema_version': 1, 'status': 'equivalent', 'policy': {'identity': 'native spectrum id', 'order': 'ignored', 'zero_padding': 'excluded' if ignore_zero_padding else 'preserved', 'absolute_tolerance': absolute_tolerance, 'relative_tolerance': relative_tolerance, 'scope': 'spectrum arrays, MS level, polarity, continuity, retention time, selected scan mobility and precursor structure. Chromatograms, instrument configuration and archival metadata are not compared'}, 'actual': {'sha256': digest(left)}, 'reference': {'sha256': digest(right)}, 'spectra': {'actual': 0, 'reference': 0, 'matched': 0}, 'differences': {}, 'examples': [], 'declared_representation_differences': {'actual_zero_points_excluded': 0, 'reference_zero_points_excluded': 0}}
    def record(identity, field, details=None):
        result['status'] = 'different'
        result['differences'][field] = result['differences'].get(field, 0) + 1
        if len(result['examples']) < 20:
            result['examples'].append({'id': identity, 'field': field, 'details': details})
    def equal(a, b):
        if isinstance(a, (int, float)) and isinstance(b, (int, float)):
            return math.isclose(a, b, abs_tol=absolute_tolerance, rel_tol=relative_tolerance)
        if type(a) != type(b):
            return False
        if isinstance(a, dict):
            return a.keys() == b.keys() and all(equal(a[k], b[k]) for k in a)
        if isinstance(a, list):
            return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
        return a == b
    def differences(a, b, path=''):
        found = []
        def visit(x, y, name):
            if len(found) >= 6 or equal(x, y):
                return
            if isinstance(x, dict) and isinstance(y, dict):
                for key in sorted(x.keys() | y.keys()):
                    visit(x.get(key), y.get(key), name + '.' + key)
            elif isinstance(x, list) and isinstance(y, list):
                if len(x) != len(y):
                    found.append({'path': name + '.length', 'actual': len(x), 'reference': len(y)})
                for index, (xx, yy) in enumerate(zip(x, y)):
                    visit(xx, yy, name + '[' + str(index) + ']')
                    if len(found) >= 6:
                        break
            else:
                found.append({'path': name, 'actual': x if not isinstance(x, (dict, list)) else 'present structure', 'reference': y if not isinstance(y, (dict, list)) else 'present structure'})
        visit(a, b, path)
        return found
    with tempfile.TemporaryDirectory(prefix='msconvert-compare-') as directory:
        db = sqlite3.connect(str(Path(directory) / 'spectra.sqlite'))
        try:
            db.execute('CREATE TABLE spectra (id TEXT PRIMARY KEY, content TEXT NOT NULL, seen INTEGER DEFAULT 0)')
            for identity, content, omitted in spectra(right, ignore_zero_padding, max_values):
                db.execute('INSERT INTO spectra(id,content) VALUES (?,?)', (identity, json.dumps(content)))
                result['spectra']['reference'] += 1
                result['declared_representation_differences']['reference_zero_points_excluded'] += omitted
            for identity, content, omitted in spectra(left, ignore_zero_padding, max_values):
                result['spectra']['actual'] += 1
                result['declared_representation_differences']['actual_zero_points_excluded'] += omitted
                row = db.execute('SELECT content,seen FROM spectra WHERE id=?', (identity,)).fetchone()
                if row is None:
                    record(identity, 'missing_from_reference')
                    db.execute('INSERT INTO spectra(id,content,seen) VALUES (?,?,1)', (identity, '{}'))
                    continue
                if row[1]:
                    raise ValueError('Duplicate actual spectrum identity: ' + identity)
                db.execute('UPDATE spectra SET seen=1 WHERE id=?', (identity,))
                result['spectra']['matched'] += 1
                reference = json.loads(row[0])
                for field in content['metadata']:
                    if not equal(content['metadata'][field], reference['metadata'][field]):
                        record(identity, 'metadata.' + field, differences(content['metadata'][field], reference['metadata'][field]))
                for field in content['arrays'].keys() | reference['arrays'].keys():
                    if not equal(content['arrays'].get(field), reference['arrays'].get(field)):
                        record(identity, 'arrays.' + field, differences(content['arrays'].get(field), reference['arrays'].get(field)))
            for (identity,) in db.execute('SELECT id FROM spectra WHERE seen=0'):
                record(identity, 'missing_from_actual')
        finally:
            db.close()
    return result

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('actual', type=Path)
    p.add_argument('reference', type=Path)
    p.add_argument('--ignore-zero-padding', action='store_true')
    p.add_argument('--absolute-tolerance', type=float, default=0)
    p.add_argument('--relative-tolerance', type=float, default=0)
    p.add_argument('--max-array-values', type=int, default=10_000_000)
    args = p.parse_args()
    try:
        if args.max_array_values < 1:
            raise ValueError('max-array-values must be positive')
        result = compare(args.actual, args.reference, ignore_zero_padding=args.ignore_zero_padding, absolute_tolerance=args.absolute_tolerance, relative_tolerance=args.relative_tolerance, max_values=args.max_array_values)
    except Exception as error:
        print(json.dumps({'schema_version': 1, 'status': 'error', 'message': str(error)}))
        return 2
    print(json.dumps(result, indent=2))
    return 0 if result['status'] == 'equivalent' else 1

if __name__ == '__main__':
    raise SystemExit(main())
