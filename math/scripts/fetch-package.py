#!/usr/bin/env python3
"""Bundles a Typst package and everything it imports, from typst/packages,
into math/packages/<namespace>/<name>/<version>/: its sources, data and
licence, not its docs, examples or images. Needs `gh`.

    scripts/fetch-package.py preview/metro/0.3.0 [...]
"""
import base64, json, os, re, subprocess, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "packages")
KEEP = re.compile(r"(\.typ|\.toml|\.csv|\.json|\.wasm|\.yaml|\.yml|\.txt|/LICEN[CS]E[^/]*|^LICEN[CS]E[^/]*)$", re.I)
SKIP = re.compile(r"((^|/)(docs?|examples?|gallery|tests?|README[^/]*|CHANGELOG[^/]*|\.github)(/|$))|manual", re.I)
IMPORT = re.compile(r'"@(\w+)/([\w-]+):(\d+\.\d+\.\d+)"')

def gh(*args):
    return subprocess.run(["gh", "api", *args], check=True, capture_output=True).stdout

def fetch(ns, name, version, seen):
    key = (ns, name, version)
    if key in seen:
        return
    seen.add(key)
    base = f"packages/{ns}/{name}/{version}"
    tree = json.loads(gh(f"repos/typst/packages/git/trees/main:{base}?recursive=1"))
    out = os.path.join(ROOT, ns, name, version)
    for item in tree["tree"]:
        path = item["path"]
        if item["type"] != "blob" or SKIP.search(path) or not KEEP.search(path):
            continue
        blob = json.loads(gh(f"repos/typst/packages/git/blobs/{item['sha']}"))
        data = base64.b64decode(blob["content"])
        dest = os.path.join(out, path)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "wb") as f:
            f.write(data)
        print(f"{ns}/{name}/{version}/{path} {len(data)}")
        if path.endswith(".typ"):
            for dep in IMPORT.findall(data.decode("utf-8", "replace")):
                fetch(*dep, seen)

seen = set()
for spec in sys.argv[1:]:
    fetch(*spec.split("/"), seen)
