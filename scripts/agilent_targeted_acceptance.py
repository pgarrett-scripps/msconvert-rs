#!/usr/bin/env python3
"""Qualify Agilent targeted metadata and reconstructed traces against a vendor export."""
import argparse
import base64
import hashlib
import json
import zlib
from pathlib import Path
import numpy as np
from lxml import etree
from instrument_expansion_acceptance import arrays, cvs, NS, MZ, INTENSITY


def sha(path):
    with path.open('rb') as handle:
        return hashlib.file_digest(handle, 'sha256').hexdigest()


def time_array(chrom):
    for array in chrom.findall('m:binaryDataArrayList/m:binaryDataArray', NS):
        params = cvs(array)
        if 'MS:1000595' not in params:
            continue
        data = base64.b64decode(array.findtext('m:binary', namespaces=NS) or '')
        if 'MS:1000574' in params:
            data = zlib.decompress(data)
        dtype = '<f8' if 'MS:1000523' in params else '<f4'
        return np.frombuffer(data, dtype=dtype)
    raise AssertionError('Missing chromatogram time array')


def number(node, path, accession):
    child = node.find(path, NS)
    assert child is not None, path
    return float(cvs(child)[accession])


def channel(node):
    return int(node.find('m:userParam[@name="Agilent MRM channel"]', NS).get('value'))


def main():
    parser = argparse.ArgumentParser()
    for name in ('source', 'mzml', 'reference', 'schema', 'out'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    xml_parser = etree.XMLParser(resolve_entities=False, no_network=True)
    native = etree.parse(str(args.mzml), xml_parser)
    reference = etree.parse(str(args.reference), xml_parser)
    schema_root = native.getroot()
    if etree.QName(schema_root).localname == "indexedmzML":
        schema_root = schema_root.find("m:mzML", NS)
    etree.XMLSchema(etree.parse(str(args.schema))).assertValid(schema_root)
    spectra = native.findall('.//m:spectrum', NS)
    refs = reference.findall('.//m:spectrum', NS)
    assert len(spectra) == len(refs) > 0
    rt_error = q1_error = ce_error = 0.0
    transitions = {}
    for own, ref in zip(spectra, refs):
        assert own.get('id') == ref.get('id')
        own_arrays, ref_arrays = arrays(own), arrays(ref)
        np.testing.assert_array_equal(own_arrays[MZ], ref_arrays[MZ])
        np.testing.assert_array_equal(own_arrays[INTENSITY], ref_arrays[INTENSITY])
        for accession in ('MS:1000130', 'MS:1000127', 'MS:1000583'):
            assert accession in cvs(own) and accession in cvs(ref)
        q1 = number(own, 'm:precursorList/m:precursor/m:isolationWindow', 'MS:1000827')
        ref_q1 = number(ref, 'm:precursorList/m:precursor/m:isolationWindow', 'MS:1000827')
        ce = number(own, 'm:precursorList/m:precursor/m:activation', 'MS:1000045')
        ref_ce = number(ref, 'm:precursorList/m:precursor/m:activation', 'MS:1000045')
        rt = number(own, 'm:scanList/m:scan', 'MS:1000016')
        ref_rt = number(ref, 'm:scanList/m:scan', 'MS:1000016')
        rt_error = max(rt_error, abs(rt-ref_rt))
        q1_error = max(q1_error, abs(q1-ref_q1))
        ce_error = max(ce_error, abs(ce-ref_ce))
        assert abs(rt-ref_rt) < 1e-12 and abs(q1-ref_q1) < 1e-5 and ce == ref_ce
        precursor = own.find('m:precursorList/m:precursor', NS)
        assert precursor.get('spectrumRef') is None
        iw = cvs(precursor.find('m:isolationWindow', NS))
        assert 'MS:1000828' not in iw and 'MS:1000829' not in iw
        q3 = float(own.find('m:userParam[@name="Agilent method Q3 target m/z"]', NS).get('value'))
        transitions[channel(own)] = (q1, q3, ce)
    chromatograms = native.findall('.//m:chromatogram', NS)
    ref_chroms = [c for c in reference.findall('.//m:chromatogram', NS) if 'MS:1001473' in cvs(c)]
    assert len(chromatograms) == len(ref_chroms) == len(transitions)
    remaining = list(ref_chroms)
    point_count = 0
    chrom_rt_error = q3_difference = 0.0
    for own in chromatograms:
        q1, q3, ce = transitions[channel(own)]
        assert 'MS:1001473' in cvs(own) and 'MS:1000130' in cvs(own)
        assert own.find('m:precursorList', NS) is None and own.find('m:productList', NS) is None
        assert abs(number(own, 'm:precursor/m:isolationWindow', 'MS:1000827')-q1) < 1e-5
        assert abs(number(own, 'm:product/m:isolationWindow', 'MS:1000827')-q3) < 1e-5
        candidates = [c for c in remaining if abs(number(c, 'm:precursor/m:isolationWindow', 'MS:1000827')-q1) < 1e-5 and abs(number(c, 'm:product/m:isolationWindow', 'MS:1000827')-q3) < 0.01 and number(c, 'm:precursor/m:activation', 'MS:1000045') == ce]
        assert len(candidates) == 1
        ref = candidates[0]
        remaining.remove(ref)
        np.testing.assert_array_equal(arrays(own)[INTENSITY], arrays(ref)[INTENSITY])
        own_time, ref_time = time_array(own), time_array(ref)
        assert len(own_time) == len(ref_time)
        chrom_rt_error = max(chrom_rt_error, float(np.max(np.abs(own_time-ref_time))))
        assert np.all(np.abs(own_time-ref_time) < 1e-12)
        q3_difference = max(q3_difference, abs(number(ref, 'm:product/m:isolationWindow', 'MS:1000827')-q3))
        point_count += len(own_time)
    evidence = {
        'schema_version': 1,
        'fixture': 'PXD004747 Cdc19_ubp2_AQUA.d',
        'native_sha256': sha(args.mzml), 'reference_sha256': sha(args.reference),
        'source_sha256': {name: sha(args.source / 'AcqData' / name) for name in ('MSScan.bin', 'MSPeak.bin', 'acqmethod.xml')},
        'spectra_exact_stored_arrays': len(spectra), 'polarity_and_q1_ce_compared': len(spectra),
        'spectrum_rt_max_error_minutes': rt_error, 'q1_max_error_mz': q1_error, 'ce_max_error_ev': ce_error,
        'transition_chromatograms': len(chromatograms), 'transition_points_exact_intensity': point_count,
        'chromatogram_rt_max_error_minutes': chrom_rt_error,
        'method_q3_vs_vendor_calibrated_target_max_difference_mz': q3_difference,
        'xsd_valid': True,
        'limitations': ['One positive-polarity QQQ DynamicMRM fixture, stride196 format3', 'Nominal method Q3 targets differ from vendor calibrated Q3 targets', 'Numeric quadrupole isolation widths are unavailable', 'Non-MS chromatograms and source TIC are not copied', 'Transition chromatograms are reconstructed from unfiltered raw stored MRM points', 'Negative polarity parser has synthetic tests only'],
    }
    args.out.write_text(json.dumps(evidence, indent=2) + '\n')
    print(json.dumps(evidence, indent=2))


if __name__ == '__main__':
    main()
