#!/usr/bin/env python3
"""Review probes, not the passing regression suite. Requires lxml.

Records observed behavior so each finding can become a targeted regression test.
Creates only the requested new output directory and uses synthetic spectra.
"""
from pathlib import Path
import subprocess, json, base64, struct, zlib
from lxml import etree
import argparse
parser=argparse.ArgumentParser(description="Reproduce metadata and validation findings against the local alpha")
parser.add_argument("--binary", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
args=parser.parse_args()
root=args.out.resolve()
root.mkdir(parents=True, exist_ok=False)
binary=args.binary.resolve()
ns={'m':'http://psi.hupo.org/ms/mzml'}
results={}
def run(*args):
    r=subprocess.run([str(binary),*map(str,args)],capture_output=True,text=True,timeout=20)
    return {'code':r.returncode,'stdout':r.stdout,'stderr':r.stderr}
def save(name, tree):
    p=root/(name+'.mzML')
    p.write_bytes(etree.tostring(tree,xml_declaration=True,encoding='UTF-8'))
    return p
seed=root/'seed.mgf'
seed.write_text('BEGIN IONS\nTITLE=scan=1\nPEPMASS=500\nRTINSECONDS=60\n100 20\n200 40\nEND IONS\nBEGIN IONS\nTITLE=scan=2\nPEPMASS=600\nRTINSECONDS=120\n150 30\n250 50\nEND IONS\n')
assert run(seed,'--noindex','-o',root/'base')['code']==0
base=root/'base/seed.mzML'
# A broken chromatogram is never decoded by validate.
tree=etree.parse(str(base))
tree.find('.//m:chromatogram/m:binaryDataArrayList/m:binaryDataArray/m:binary',ns).text='NOT_BASE64'
p=save('corrupt-chromatogram',tree)
results['corrupt_chromatogram_validate']=run('validate',p,'--json')
results['corrupt_chromatogram_convert']=run(p,'-o',root/'corrupt-output','--json')
# Explicit zero energy is a known measured value, not missing metadata.
tree=etree.parse(str(base))
for a in tree.findall('.//m:activation',ns):
    etree.SubElement(a,'{'+ns['m']+'}cvParam',cvRef='MS',accession='MS:1000045',name='collision energy',value='0',unitCvRef='UO',unitAccession='UO:0000266',unitName='electronvolt')
p=save('zero-energy',tree)
results['zero_energy_convert']=run(p,'-o',root/'zero-output','--json')
out=etree.parse(str(root/'zero-output/zero-energy.mzML'))
results['zero_energy_terms_after']=len(out.xpath('//m:cvParam[@accession="MS:1000045"]',namespaces=ns))
# Missing retention time is promoted to a real zero and used by filters.
p=root/'missing-rt.mgf'
p.write_text('BEGIN IONS\nTITLE=unknown-time\nPEPMASS=500\n100 20\nEND IONS\n')
results['missing_rt_convert']=run(p,'--mgf','--filter','scanTime 0 1','-o',root/'rt-output','--json')
results['missing_rt_text']=(root/'rt-output/missing-rt.mgf').read_text()
# Filtering repairs precursor links but leaves scan links dangling.
tree=etree.parse(str(base))
scans=tree.findall('.//m:spectrum/m:scanList/m:scan',ns)
scans[1].set('spectrumRef','scan=1')
p=save('scan-ref',tree)
results['scan_reference_filter']=run(p,'--filter','scanTime 100 130','-o',root/'ref-output','--json')
out=etree.parse(str(root/'ref-output/scan-ref.mzML'))
results['retained_ids']=[s.get('id') for s in out.findall('.//m:spectrum',ns)]
results['retained_scan_refs']=[s.get('spectrumRef') for s in out.findall('.//m:scan',ns)]
# Writer chooses 64-bit arrays but summary calculation still narrows intensities.
p=root/'large-intensity.mgf'
p.write_text('BEGIN IONS\nTITLE=large\nPEPMASS=500\nRTINSECONDS=1\n100 1e40\nEND IONS\n')
results['large_intensity_convert']=run(p,'-o',root/'large-output','--json')
if results['large_intensity_convert']['code']==0:
    out=etree.parse(str(root/'large-output/large-intensity.mzML'))
    results['large_intensity_summary']=[(x.get('name'),x.get('value')) for x in out.findall('.//m:spectrum/m:cvParam',ns)]
    results['large_intensity_validate']=run('validate',root/'large-output/large-intensity.mzML','--json')
# Unknown charge and invalid precursors in mzML.
tree=etree.parse(str(base))
for x in tree.xpath('//m:selectedIon/m:cvParam[@accession="MS:1000744"]',namespaces=ns):x.set('value','NaN')
p=save('nan-precursor',tree)
results['nan_precursor_validate']=run('validate',p,'--json')
results['nan_precursor_convert']=run(p,'-o',root/'nan-output','--json')
(root/'results.json').write_text(json.dumps(results,indent=2)+'\n')
for k,v in results.items():
    print(k, {'code':v['code'],'stderr':v['stderr'][-400:]} if isinstance(v,dict) else v)

results={}
# Negative charge must not produce a positive scan label.
p=root/'negative.mgf'
p.write_text('BEGIN IONS\nTITLE=negative\nPEPMASS=500\nCHARGE=2-\nRTINSECONDS=1\n100 20\nEND IONS\n')
results['negative_conversion']=run(p,'-o',root/'negative-output','--json')
tree=etree.parse(str(root/'negative-output/negative.mzML'))
results['negative_polarity']=[x.get('name') for x in tree.xpath('//m:spectrum/m:cvParam[@accession="MS:1000130" or @accession="MS:1000129"]',namespaces=ns)]
results['negative_charge']=[x.get('value') for x in tree.xpath('//m:selectedIon/m:cvParam[@accession="MS:1000041"]',namespaces=ns)]
# Unit normalization for injection time.
tree=etree.parse(str(root/'base/seed.mzML'))
for x in tree.xpath('//m:scan/m:cvParam[@accession="MS:1000927"]',namespaces=ns):
    x.set('value','0.025')
    x.set('unitAccession','UO:0000010')
    x.set('unitName','second')
p=root/'injection-seconds.mzML'
p.write_bytes(etree.tostring(tree))
results['injection_conversion']=run(p,'-o',root/'injection-output','--json')
tree=etree.parse(str(root/'injection-output/injection-seconds.mzML'))
results['injection_after']=[dict(x.attrib) for x in tree.xpath('//m:scan/m:cvParam[@accession="MS:1000927"]',namespaces=ns)]
# Unknown representation is relabeled as centroid.
tree=etree.parse(str(root/'base/seed.mzML'))
for x in tree.xpath('//m:spectrum/m:cvParam[@accession="MS:1000127"]',namespaces=ns):x.getparent().remove(x)
p=root/'unknown-representation.mzML'
p.write_bytes(etree.tostring(tree))
results['unknown_representation_conversion']=run(p,'-o',root/'representation-output','--json')
tree=etree.parse(str(root/'representation-output/unknown-representation.mzML'))
results['representation_after']=[x.get('name') for x in tree.xpath('//m:spectrum/m:cvParam[@accession="MS:1000127"]',namespaces=ns)]
# Derived chromatograms can overflow although peak values are finite f64.
tree=etree.parse(str(root/'large-output/large-intensity.mzML'))
values=[]
for a in tree.findall('.//m:chromatogram/m:binaryDataArrayList/m:binaryDataArray',ns):
    cv={p.get('accession') for p in a.findall('m:cvParam',ns)}
    if 'MS:1000515' not in cv:continue
    raw=base64.b64decode(a.findtext('m:binary',namespaces=ns))
    if 'MS:1000574' in cv:raw=zlib.decompress(raw)
    code='d' if 'MS:1000523' in cv else 'f'
    decoded=struct.unpack('<'+code*(len(raw)//struct.calcsize(code)),raw)
    values.extend(str(v) for v in decoded)
results['derived_chromatogram_values']=values
(root/'metadata-results.json').write_text(json.dumps(results,indent=2)+'\n')
for k,v in results.items():print(k,v['code'] if isinstance(v,dict) and 'code' in v else v)

report_probe=run(seed,"-o",root/"new-output","--report",root/"new-output/report.json","--json")
(root/"report-path-result.json").write_text(json.dumps(report_probe,indent=2)+"\n")
print("report_inside_new_output",report_probe["code"],report_probe["stderr"])
