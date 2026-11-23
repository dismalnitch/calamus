import sys, unicodedata, re
def norm(s):
    s = unicodedata.normalize("NFKC", s).replace("∑", "Σ").replace("−", "-").lower()
    return re.sub(r"\s+", "", s)
def lev(a, b):
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]
results = {}
for path in sys.argv[1:]:
    case = backend = None
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("=== "):
            case, want = line[4:].split("\t"); results.setdefault(case, {"want": want})
        elif line.startswith("── "):
            backend = line[3:].split(" (")[0]; results[case][backend] = ""
        elif backend and case and not line.startswith(("usage", "downloading")) and results[case][backend] == "":
            results[case][backend] = line.split(" | ")[0]
backends = ["google", "vision", "trocr", "claude-haiku", "claude-sonnet", "claude-opus"]
print(f"{'case':10}" + "".join(f"{b:>15}" for b in backends))
tot = {b: [0, 0] for b in backends}
for case, r in results.items():
    w = norm(r["want"]); row = f"{case:10}"
    for b in backends:
        got = norm(r.get(b, "")); cer = lev(got, w) / max(len(w), 1)
        tot[b][0] += got == w; tot[b][1] += cer
        row += f"{('✓' if got == w else f'{cer:.0%}'):>15}"
    print(row)
n = len(results)
print(f"{'exact':10}" + "".join(f"{f'{tot[b][0]}/{n}':>15}" for b in backends))
print(f"{'mean CER':10}" + "".join(f"{tot[b][1]/n:>15.0%}" for b in backends))
