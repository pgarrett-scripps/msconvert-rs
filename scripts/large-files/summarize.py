"""Summarise a large-file compare: harness tier A differences grouped by class, plus msc-msdiff head."""
import json, re, sys, collections
rep = sys.argv[1]  # reports/ID
d = json.load(open(rep + ".compare.json"))
print("tier:", d.get("tier"), "problems:", d.get("problems"))
for name, f in d.get("files", {}).items():
    ta = f.get("tier_a", {})
    print(name, "tier", f.get("tier"), "stats", ta.get("stats"), "truncated", ta.get("truncated"), "errors", ta.get("errors")[:3], "index", f.get("index_problems")[:3])
    diffs = ta.get("differences", [])
    cls = collections.Counter(re.sub(r"\[\d+[^\]]*\]", "[]", x["path"]) + " | " + x["what"] for x in diffs)
    for k, v in cls.most_common(): print(f"  {v:3d}  {k}")
    for x in diffs[:10]: print("  -", x["path"][:160], "|", x["what"], "| oracle:", str(x["oracle"])[:80], "| ours:", str(x["candidate"])[:80])
