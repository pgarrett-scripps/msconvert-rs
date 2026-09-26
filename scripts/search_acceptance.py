#!/usr/bin/env python3
"""Compare a downstream Sage search on a known peptide before and after conversion.

Uses only local binaries and fixtures. Requires lxml. This checks interoperability,
not broad identification sensitivity or real-instrument centroid equivalence.
"""
import argparse
import base64
import csv
import hashlib
import json
import math
import os
import struct
import subprocess
import zlib
from pathlib import Path
from lxml import etree

NS={"m":"http://psi.hupo.org/ms/mzml"}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--converter",type=Path,required=True)
    parser.add_argument("--sage",type=Path,required=True)
    parser.add_argument("--mgf",type=Path,required=True)
    parser.add_argument("--fasta",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    args=parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=False)
    converter=args.converter.resolve()
    sage=args.sage.resolve()
    mgf=args.mgf.resolve()
    fasta=args.fasta.resolve()
    def command(parts,log):
        result=subprocess.run(list(map(str,parts)),capture_output=True,text=True,timeout=120,env={**os.environ,"RAYON_NUM_THREADS":"1"})
        (args.out/log).write_text(result.stdout+"\n"+result.stderr)
        if result.returncode:
            raise RuntimeError(f"Command failed ({result.returncode}): {parts}. See {log}")
        return result
    command([converter,mgf,"--noindex","-o",args.out/"converted"],"convert.log")
    converted=args.out/"converted"/(mgf.stem+".mzML")
    tree=etree.parse(str(converted))
    spectra=tree.findall(".//m:spectrum",NS)
    assert len(spectra)==1
    spectrum=spectra[0]
    arrays={}
    elements={}
    for array in spectrum.findall("m:binaryDataArrayList/m:binaryDataArray",NS):
        cv={p.get("accession") for p in array.findall("m:cvParam",NS)}
        key="mz" if "MS:1000514" in cv else "intensity"
        raw=base64.b64decode(array.findtext("m:binary",namespaces=NS))
        if "MS:1000574" in cv:raw=zlib.decompress(raw)
        arrays[key]=struct.unpack("<"+"d"*(len(raw)//8),raw)
        elements[key]=array
    profile_mz=[]
    profile_intensity=[]
    for mz,intensity in zip(arrays["mz"],arrays["intensity"]):
        for j in range(-5,6):
            x=mz+j*0.0005
            profile_mz.append(x)
            profile_intensity.append(0.0 if abs(j)==5 else intensity*math.exp(-0.5*((x-mz)/0.0007)**2))
    for key,values in [("mz",profile_mz),("intensity",profile_intensity)]:
        array=elements[key]
        raw=struct.pack("<"+"d"*len(values),*values)
        encoded=base64.b64encode(zlib.compress(raw)).decode()
        array.find("m:binary",NS).text=encoded
        array.set("encodedLength",str(len(encoded)))
    spectrum.set("defaultArrayLength",str(len(profile_mz)))
    term=spectrum.find("m:cvParam[@accession='MS:1000127']",NS)
    term.set("accession","MS:1000128")
    term.set("name","profile spectrum")
    profile=args.out/"synthetic-profile.mzML"
    tree.write(str(profile),encoding="UTF-8",xml_declaration=True)
    command([converter,profile,"--filter","peakPicking native-local-max","--allow-experimental","--mgf","-o",args.out/"centroid"],"centroid.log")
    centroid=args.out/"centroid/synthetic-profile.mgf"
    config={"database":{"fasta":str(fasta),"generate_decoys":True},"deisotope":False,"precursor_tol":{"ppm":[-10,10]},"fragment_tol":{"ppm":[-10,10]},"output_filter":{"psm_q_value":1.0}}
    config_path=args.out/"sage.json"
    config_path.write_text(json.dumps(config,indent=2)+"\n")
    results={}
    for name,path in [("source_mgf",mgf),("converted_mzml",converted),("native_centroid_mgf",centroid)]:
        output=args.out/name
        command([sage,config_path,path,"-o",output,"--disable-telemetry-i-dont-want-to-improve-sage"],name+".log")
        candidates=list(output.glob("*.sage.tsv"))
        if not candidates:candidates=list(output.glob("results*.tsv"))
        assert candidates,f"No search result in {output}"
        with candidates[0].open() as stream:
            rows=list(csv.DictReader(stream,delimiter="\t"))
        assert rows,f"No peptide match in {name}"
        peptide=rows[0].get("peptide") or rows[0].get("sequence")
        assert peptide and "ASPEPTIDEAAK" in peptide,rows[0]
        results[name]={"matches":len(rows),"top_peptide":peptide,"matched_peaks":rows[0].get("matched_peaks"),"hyperscore":rows[0].get("hyperscore"),"spectrum_id":rows[0].get("scannr")}
    assert len({v["top_peptide"] for v in results.values()})==1
    assert len({v["matched_peaks"] for v in results.values()})==1
    report={"scope":"synthetic single-peptide interoperability, not broad sensitivity qualification","results":results,"converter_sha256":hashlib.sha256(converter.read_bytes()).hexdigest(),"sage_sha256":hashlib.sha256(sage.read_bytes()).hexdigest(),"source_sha256":hashlib.sha256(mgf.read_bytes()).hexdigest(),"fasta_sha256":hashlib.sha256(fasta.read_bytes()).hexdigest()}
    (args.out/"summary.json").write_text(json.dumps(report,indent=2)+"\n")
    print(json.dumps(report,indent=2))

if __name__=="__main__":main()
