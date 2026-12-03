#!/usr/bin/env python3
"""Draws every structure in tests/corpus/structures.tex twice, by chemfig
(LaTeX, through Tectonic) and by us (alchemist, through the render example),
and puts each pair side by side in one sheet: chemfig on the left. Both in
Computer Modern at 10pt. Needs `tectonic` and `pdftoppm` (poppler), and
Pillow.

    scripts/compare-chemfig.py out-dir
"""
import os, subprocess, sys
from PIL import Image, ImageDraw

MATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
CORPUS = os.path.join(MATH, "tests", "corpus", "structures.tex")
DPI = 300
# 10pt, as LaTeX's default, at DPI: the render example draws in points at
# 1 px each, so it's scaled up to match.
SIZE = 10.0

def chemfig(tex, out):
    doc = (
        "\\documentclass[border=2pt]{standalone}\n"
        "\\usepackage{chemfig}\n"
        "\\begin{document}\n"
        f"$\\displaystyle {tex}$\n"
        "\\end{document}\n"
    )
    src = out + ".tex"
    with open(src, "w") as f:
        f.write(doc)
    subprocess.run(["tectonic", "--chatter", "minimal", "--outdir", os.path.dirname(out), src], check=True)
    subprocess.run(["pdftoppm", "-png", "-r", str(DPI), "-singlefile", out + ".pdf", out + "-chemfig"], check=True)
    return Image.open(out + "-chemfig.png").convert("RGB")

def ours(tex, out):
    png = out + "-ours.png"
    subprocess.run(
        ["cargo", "run", "-q", "--release", "-p", "calamus-math", "--example", "render", "--",
         png, tex, "--tex", "--size", str(SIZE * DPI / 72)],
        check=True, cwd=MATH,
    )
    return Image.open(png).convert("RGB")

def main():
    out_dir = os.path.abspath(sys.argv[1])
    os.makedirs(out_dir, exist_ok=True)
    lines = [l.strip() for l in open(CORPUS) if l.strip() and not l.startswith("%")]
    pairs = []
    for i, tex in enumerate(lines):
        stem = os.path.join(out_dir, f"s{i:02d}")
        try:
            pairs.append((tex, chemfig(tex, stem), ours(tex, stem)))
        except subprocess.CalledProcessError as e:
            print(f"{tex}: {e}", file=sys.stderr)
    gap = 40
    width = max(a.width for _, a, _ in pairs) + max(b.width for _, _, b in pairs) + 3 * gap
    height = sum(max(a.height, b.height) + gap for _, a, b in pairs) + gap
    sheet = Image.new("RGB", (width, height), "white")
    draw = ImageDraw.Draw(sheet)
    left = max(a.width for _, a, _ in pairs) + 2 * gap
    y = gap
    for tex, a, b in pairs:
        sheet.paste(a, (gap, y))
        sheet.paste(b, (left, y))
        y += max(a.height, b.height) + gap
        draw.line([(0, y - gap // 2), (width, y - gap // 2)], fill=(220, 220, 220))
    path = os.path.join(out_dir, "chemfig-vs-ours.png")
    sheet.save(path)
    print(path)

main()
