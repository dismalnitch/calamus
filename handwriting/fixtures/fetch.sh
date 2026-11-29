#!/bin/sh
# Download the test fixtures we don't keep in git into fixtures/fetched/
# (git-ignored), each checked against its SHA-256. Files already there and
# correct are left alone.
#
# scripts.jhf: Hershey "Script Simplex", a cursive single-stroke font from
# the 1967 Hershey set, used to synthesize handwriting-like ink for trying
# recognizers; greek, mathlow and mathupp for symbols. The Hershey fonts are free to use with the original notice;
# this copy is from kamalmostafa/hershey-fonts.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
dir="$here/fetched"
mkdir -p "$dir"

hershey=https://raw.githubusercontent.com/kamalmostafa/hershey-fonts/1356bf2f83d380fcef68c887e88675eb9d445d86/hershey-fonts

# name, SHA-256, where from
files="
greek.jhf 827d2e1dc4f5a5a235efd7c78d30b559822a7c7f3984206c41d382bd14e2ce29 $hershey
mathlow.jhf 746f23a6dfd61adee3a33819e8d57df3a9f42421e5d2337b9ed0efa2d70e87a1 $hershey
mathupp.jhf 2b73f9c3ef94194597186a23a588e5a9d1ddbd9bf3961a5f2b49f95a721e617e $hershey
scripts.jhf 6b391b2ea3a0771cf18caff0ed111db3d05681fa586d423a740cc0b2b155a873 $hershey
"

sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

echo "$files" | while read -r name want from; do
    [ -n "$name" ] || continue
    file="$dir/$name"
    if [ -f "$file" ] && [ "$(sha "$file")" = "$want" ]; then
        continue
    fi
    echo "fetching $name" >&2
    curl -fsSL --retry 3 -o "$file.part" "$from/$name"
    got=$(sha "$file.part")
    if [ "$got" != "$want" ]; then
        rm -f "$file.part"
        echo "$name from $from has SHA-256 $got, not $want" >&2
        exit 1
    fi
    mv "$file.part" "$file"
done
