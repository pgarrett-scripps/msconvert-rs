import csv
import tempfile
import unittest
from pathlib import Path
import biological_acceptance as bio


class BiologicalAcceptanceTests(unittest.TestCase):
    def row(self, peptide='PEPTIDE', accepted=True, **overrides):
        return {'peptide': peptide, 'charge': 2, 'label': 1,
                'q_value': 0.001 if accepted else 0.1, 'accepted_target': accepted,
                'precursor_ppm': 1.2, 'rt': 25.0, 'hyperscore': 40.0,
                'matched_peaks': 12.0, **overrides}

    def test_reordering_does_not_change_assignment(self):
        a = {'scan=1': self.row(), 'scan=2': self.row('SECOND')}
        b = {'scan=2': self.row('SECOND'), 'scan=1': self.row()}
        result = bio.compare(a, b)
        self.assertEqual(result['assignment_agreement'], 1.0)
        self.assertEqual(result['accepted_target_jaccard'], 1.0)
        self.assertEqual(bio.gates(result, bio.summary(a), bio.summary(b), 1, 1.0, 0), [])

    def test_missing_scan_and_different_peptide_fail(self):
        a = {'scan=1': self.row(), 'scan=2': self.row('SECOND')}
        b = {'scan=1': self.row('WRONG')}
        result = bio.compare(a, b)
        failures = bio.gates(result, bio.summary(a), bio.summary(b), 1, 1.0, 0)
        self.assertIn('rank-one scan set differs', failures)
        self.assertIn('assignment_agreement below threshold', failures)

    def test_empty_or_all_decoy_cannot_pass(self):
        for data in [{}, {'scan=1': self.row(accepted=False, label=-1)}]:
            result = bio.compare(data, data)
            self.assertIsNone(result['accepted_target_jaccard'])
            self.assertTrue(bio.gates(result, bio.summary(data), bio.summary(data), 1, 1, 0))

    def test_precursor_and_retention_time_changes_fail(self):
        a = {'scan=1': self.row()}
        b = {'scan=1': self.row(precursor_ppm=3.0, rt=26.0)}
        result = bio.compare(a, b)
        failures = bio.gates(result, bio.summary(a), bio.summary(b), 1, 1, 1e-6)
        self.assertIn('precursor_ppm paired difference exceeds tolerance', failures)
        self.assertIn('rt paired difference exceeds tolerance', failures)

    def test_q_threshold_movement_detected(self):
        a = {'scan=1': self.row()}
        b = {'scan=1': self.row(accepted=False)}
        result = bio.compare(a, b)
        self.assertEqual(result['assignment_agreement'], 1.0)
        self.assertEqual(result['accepted_target_jaccard'], 0)

    def test_duplicate_scan_and_nan_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'results.tsv'
            header = ['scannr', 'rank', 'label', 'peptide', 'charge', 'spectrum_q',
                      'precursor_ppm', 'rt', 'hyperscore', 'matched_peaks']
            row = ['scan=1', 1, 1, 'PEPTIDE', 2, 0.001, 1.2, 25, 40, 12]
            for rows, error in [([row, row], 'duplicate'), ([row[:6] + ['nan'] + row[7:]], 'Non-finite')]:
                with path.open('w', newline='') as stream:
                    writer = csv.writer(stream, delimiter='\t')
                    writer.writerow(header)
                    writer.writerows(rows)
                with self.assertRaisesRegex(ValueError, error):
                    bio.read_psms(path)

    def test_label_and_charge_are_part_of_identity(self):
        reference = {'scan=1': self.row()}
        for difference in [{'charge': 3}, {'label': -1, 'accepted_target': False}]:
            result = bio.compare(reference, {'scan=1': self.row(**difference)})
            self.assertEqual(result['same_scan_peptide_charge_label'], 0)


if __name__ == '__main__':
    unittest.main()
