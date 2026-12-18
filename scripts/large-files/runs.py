import json, sys, glob, os
for p in sorted(glob.glob(os.path.expanduser("~/.cache/msconvert-rs/large/reports/*.json"))):
    if ".compare." in p: continue
    d = json.load(open(p))
    print(f"{d['id']:16s} {d['tool']:6s} rc={d['exit_code']} wall={d['wall_s']}s rss={d['peak_rss_mb']}MB cpu={d['cpu_s']} bytes={d['out_bytes']} spec={d['spectra']} chrom={d['chromatograms']}")
