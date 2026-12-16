#!/usr/bin/env python3
"""Print a pwiz filter's usage text as Rust string literals (usage, details).

Usage: pwiz_usage.py <filterName> [--chromatogram] [--pwiz DIR]
Reads the jump table and UsageInfo literals from SpectrumListFactory.cpp (or
ChromatogramListFactory.cpp) at ed8dc8a, concatenating adjacent C string
literals and resolving escapes, so the text is byte-identical to pwiz.
"""
import os, re, sys

args = sys.argv[1:]
chrom = '--chromatogram' in args
pwiz = os.path.expanduser('~/.cache/msconvert-rs/pwiz')
if '--pwiz' in args:
    pwiz = args[args.index('--pwiz') + 1]
name = [a for a in args if not a.startswith('--') and a != pwiz][0]
path = os.path.join(pwiz, 'pwiz/analysis',
                    'chromatogram_processing/ChromatogramListFactory.cpp' if chrom
                    else 'spectrum_processing/SpectrumListFactory.cpp')
src = open(path).read()
table = dict(re.findall(r'\{"(\w+)",\s*(usage_\w+)\s*,', src))
var = table[name]
body = re.search(r'UsageInfo\s+' + var + r'\s*=\s*\{(.*?)\};', src, re.S).group(1)
parts, cur = [], []
for lit, comma in re.findall(r'"((?:[^"\\]|\\.)*)"|(,)', body):
    if comma:
        parts.append(cur); cur = []
    else:
        cur.append(bytes(lit, 'utf-8').decode('unicode_escape'))
parts.append(cur)
parts = [''.join(p) for p in parts if p]
for label, text in zip(('usage', 'details'), parts):
    rust = '"' + text.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n') + '"'
    print(f'    {label}: {rust},')
