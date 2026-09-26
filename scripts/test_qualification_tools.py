import base64
import hashlib
import json
import math
import struct
import tempfile
import unittest
import zipfile
import argparse
import benchmark
from pathlib import Path
import corpus
import semantic_compare as sc


def document(rows):
    spectra = []
    for row in rows:
        mz = row.get('mz', [100.0, 200.0])
        intensity = row.get('intensity', [5.0, 10.0])
        arrays = []
        for accession, values in [('MS:1000514', mz), ('MS:1000515', intensity)] + row.get('aux', []):
            payload = base64.b64encode(struct.pack('<' + 'd' * len(values), *values)).decode()
            arrays.append(f'<binaryDataArray><cvParam accession="{accession}"/><cvParam accession="MS:1000523"/><cvParam accession="MS:1000576"/><binary>{payload}</binary></binaryDataArray>')
        rt = row.get('rt', '<cvParam accession="MS:1000016" value="60" unitAccession="UO:0000010"/>')
        precursor = row.get('precursor', '')
        polarity = row.get('polarity', 'MS:1000130')
        spectra.append(f'<spectrum id="{row["id"]}" defaultArrayLength="{len(mz)}"><cvParam accession="MS:1000511" value="2"/><cvParam accession="{polarity}"/><scanList><scan>{rt}</scan></scanList>{precursor}<binaryDataArrayList>{"".join(arrays)}</binaryDataArrayList></spectrum>')
    return '<mzML xmlns="http://psi.hupo.org/ms/mzml"><run><spectrumList>' + ''.join(spectra) + '</spectrumList></run></mzML>'


class CompareTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.a = Path(self.temp.name) / 'a.mzML'
        self.b = Path(self.temp.name) / 'b.mzML'

    def compare(self, left, right, **kwargs):
        self.a.write_text(document(left))
        self.b.write_text(document(right))
        return sc.compare(self.a, self.b, **kwargs)

    def test_reordered_native_identities(self):
        self.assertEqual(self.compare([{'id': 'a'}, {'id': 'b'}], [{'id': 'b'}, {'id': 'a'}])['status'], 'equivalent')

    def test_duplicate_actual_rejected(self):
        with self.assertRaisesRegex(ValueError, 'Duplicate'):
            self.compare([{'id': 'a'}, {'id': 'a'}], [{'id': 'a'}])

    def test_missing_identity_recorded(self):
        result = self.compare([{'id': 'a'}], [{'id': 'b'}])
        self.assertEqual(result['differences'], {'missing_from_reference': 1, 'missing_from_actual': 1})

    def test_retention_time_units_normalized(self):
        self.assertEqual(self.compare([{'id': 'a'}], [{'id': 'a', 'rt': '<cvParam accession="MS:1000016" value="1" unitAccession="UO:0000031"/>'}])['status'], 'equivalent')

    def test_missing_retention_time_differs(self):
        self.assertIn('metadata.scan_times_seconds', self.compare([{'id': 'a'}], [{'id': 'a', 'rt': ''}])['differences'])

    def test_zero_padding_only_explicit(self):
        a = [{'id': 'a', 'mz': [50, 100, 200], 'intensity': [0, 5, 10]}]
        b = [{'id': 'a'}]
        self.assertEqual(self.compare(a, b)['status'], 'different')
        result = self.compare(a, b, ignore_zero_padding=True)
        self.assertEqual(result['status'], 'equivalent')
        self.assertEqual(result['declared_representation_differences']['actual_zero_points_excluded'], 1)

    def test_tolerance_is_explicit(self):
        a, b = [{'id': 'a', 'mz': [100.00001, 200]}], [{'id': 'a'}]
        self.assertEqual(self.compare(a, b)['status'], 'different')
        self.assertEqual(self.compare(a, b, absolute_tolerance=0.0001)['status'], 'equivalent')

    def test_polarity_and_precursor_changes(self):
        result = self.compare([{'id': 'a'}], [{'id': 'a', 'polarity': 'MS:1000129', 'precursor': '<precursorList><precursor spectrumRef="parent"/></precursorList>'}])
        self.assertIn('metadata.polarity', result['differences'])
        self.assertIn('metadata.precursors', result['differences'])

    def test_per_peak_mobility_and_raw_array_differences(self):
        left = [{'id': 'a', 'aux': [('MS:1002816', [1.1, 1.2])]}]
        right = [{'id': 'a', 'aux': [('MS:1002816', [1.1, 1.3])]}]
        result = self.compare(left, right)
        self.assertIn('arrays.inverse_mobility', result['differences'])
        self.assertEqual(result['examples'][0]['details'][0]['actual'], 1.2)

    def test_referenceable_parameters_expanded(self):
        plain = document([{'id': 'a'}])
        grouped = plain.replace('<cvParam accession="MS:1000523"/>', '<referenceableParamGroupRef ref="float64"/>')
        grouped = grouped.replace('<run>', '<referenceableParamGroupList><referenceableParamGroup id="float64"><cvParam accession="MS:1000523"/></referenceableParamGroup></referenceableParamGroupList><run>')
        self.a.write_text(plain)
        self.b.write_text(grouped)
        self.assertEqual(sc.compare(self.a, self.b)['status'], 'equivalent')

    def test_nonfinite_binary_rejected(self):
        with self.assertRaisesRegex(ValueError, 'Nonfinite'):
            self.compare([{'id': 'a', 'mz': [math.nan, 200]}], [{'id': 'a'}])

    def test_array_budget_enforced(self):
        with self.assertRaisesRegex(ValueError, 'oversized'):
            self.compare([{'id': 'a'}], [{'id': 'a'}], max_values=1)

    def test_reference_groups_fail_explicitly(self):
        self.a.write_text('<mzML xmlns="http://psi.hupo.org/ms/mzml"><referenceableParamGroupRef ref="x"/></mzML>')
        with self.assertRaisesRegex(ValueError, 'Unresolved'):
            list(sc.spectra(self.a))


class CorpusTests(unittest.TestCase):
    def test_no_overwrite_mismatches(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'data').write_bytes(b'wrong')
            manifest = {'schema_version': 1, 'acquisitions': [{'id': 'test', 'files': [{'path': 'data', 'size': 5, 'sha256': hashlib.sha256(b'right').hexdigest(), 'url': 'https://invalid.example/data'}]}]}
            result = corpus.acquire(manifest, root, fetch=True)
            self.assertEqual(result['files'][0]['status'], 'mismatch')
            self.assertEqual((root / 'data').read_bytes(), b'wrong')

    def test_traversal_and_symlink_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaises(ValueError):
                corpus.safe_target(root, '../escape')
            (root / 'link').symlink_to('/tmp')
            with self.assertRaises(ValueError):
                corpus.safe_target(root, 'link/escape')

    def test_archive_extraction_pins_content_and_destination(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / 'data.zip'
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('raw/data', b'abc')
            item = {'member': 'raw/data', 'path': 'extracted/data', 'size': 3, 'sha256': hashlib.sha256(b'abc').hexdigest()}
            self.assertEqual(corpus.extract_archive(archive, [item], root, True)[0]['status'], 'verified')
            self.assertEqual((root / 'extracted/data').read_bytes(), b'abc')
            item['path'] = '../escape'
            with self.assertRaises(ValueError):
                corpus.extract_archive(archive, [item], root, True)

    def test_archive_size_and_checksum_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / 'data.zip'
            with zipfile.ZipFile(archive, 'w') as output:
                output.writestr('data', b'abc')
            item = {'member': 'data', 'path': 'output', 'size': 2, 'sha256': 'wrong'}
            with self.assertRaises(ValueError):
                corpus.extract_archive(archive, [item], root, True)
            item['size'] = 3
            with self.assertRaises(ValueError):
                corpus.extract_archive(archive, [item], root, True)
            self.assertFalse((root / 'output').exists())
            self.assertEqual(list(root.glob('.extract-*')), [])

    def test_verified_local_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'data').write_bytes(b'data')
            manifest = {'schema_version': 1, 'acquisitions': [{'id': 'test', 'files': [{'path': 'data', 'size': 4, 'sha256': hashlib.sha256(b'data').hexdigest()}]}]}
            self.assertEqual(corpus.acquire(manifest, root)['status'], 'verified')


class BenchmarkTests(unittest.TestCase):
    def test_records_measured_process_and_source_integrity(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / 'fake-converter'
            binary.write_text("#!/usr/bin/env python3\nimport pathlib,sys\nif '--version' in sys.argv:\n print('test 1.0')\nelse:\n p=pathlib.Path(sys.argv[sys.argv.index('-o')+1])\n p.mkdir()\n (p/'output.mzML').write_text('data')\n print('{}')\n")
            binary.chmod(0o755)
            (root / 'input').write_bytes(b'source')
            config = root / 'config.json'
            config.write_text(json.dumps({'schema_version': 1, 'cases': [{'id': 'fake', 'input': 'input'}]}))
            args = argparse.Namespace(binary=binary, config=config, root=root, out=root/'results', repeats=2, warmups=1, timeout_seconds=10)
            result = benchmark.run(args)
            self.assertEqual(result['status'], 'complete')
            self.assertTrue(result['cases'][0]['source_unchanged'])
            self.assertEqual(len(result['cases'][0]['samples']), 2)
            self.assertEqual(result['cases'][0]['median']['output_bytes'], 4)
            self.assertEqual((root / 'input').read_bytes(), b'source')



if __name__ == '__main__':
    unittest.main()
