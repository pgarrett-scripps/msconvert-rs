#!/usr/bin/env python3
"""pwiz filter help text, byte-identical, from SpectrumListFactory.cpp / ChromatogramListFactory.cpp at ed8dc8a.

  pwiz_usage.py <filterName> [--chromatogram]   print Rust literals (usage, details)
  pwiz_usage.py --json                           print the fixture tests/fixtures/pwiz_usage.json
Options: --pwiz DIR (default ~/.cache/msconvert-rs/pwiz).
Adjacent C string literals are concatenated and escapes resolved.
"""
import json, os, re, sys

args = sys.argv[1:]
pwiz = os.path.expanduser('~/.cache/msconvert-rs/pwiz')
if '--pwiz' in args:
    i = args.index('--pwiz'); pwiz = args[i + 1]; del args[i:i + 2]


def table(chrom):
    path = os.path.join(pwiz, 'pwiz/analysis',
                        'chromatogram_processing/ChromatogramListFactory.cpp' if chrom
                        else 'spectrum_processing/SpectrumListFactory.cpp')
    src = open(path).read()
    jt = re.search(r'JumpTableEntry jumpTable_\[\] =\s*\{(.*?)\n\};', src, re.S).group(1)
    jt = '\n'.join(l for l in jt.split('\n') if not l.strip().startswith('//'))
    out = []
    for name, var in re.findall(r'\{"(\w+)",\s*(usage_\w+)\s*,', jt):
        body = re.search(r'UsageInfo\s+' + var + r'\s*=\s*\{(.*?)\};', src, re.S).group(1)
        parts, cur = [], []
        for lit, comma in re.findall(r'"((?:[^"\\]|\\.)*)"|(,)', body):
            if comma:
                parts.append(cur); cur = []
            else:
                cur.append(bytes(lit, 'utf-8').decode('unicode_escape'))
        parts.append(cur)
        usage, details = [''.join(p) for p in parts if p]
        out.append({'name': name, 'usage': usage, 'details': details})
    return out


def rust(text):
    return '"' + text.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n') + '"'


if '--json' in args:
    json.dump({'reference': 'ProteoWizard ed8dc8a', 'spectrum': table(False), 'chromatogram': table(True)},
              sys.stdout, indent=1, ensure_ascii=False)
    print()
else:
    chrom = '--chromatogram' in args
    name = [a for a in args if not a.startswith('--')][0]
    e = next(e for e in table(chrom) if e['name'] == name)
    print(f'    name: "{name}",\n    usage: {rust(e["usage"])},\n    details: {rust(e["details"])},')
