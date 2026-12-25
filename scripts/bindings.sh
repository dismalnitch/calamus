#!/usr/bin/env bash
# Writes the Swift side of Calamus's bridge (ffi/) into the CalamusKit
# package (apple/):
#   apple/Sources/CalamusFFI/calamus_ffi.swift
#   apple/Sources/calamus_ffiFFI/include/calamus_ffiFFI.h
# Both are committed, so a host can use the package straight from git. Run
# after any change to ffi/, and commit what it writes with the change.
#
# The package carries no compiled Rust. The host links calamus-ffi into its
# own library (its Rust core depends on it), from the same revision as
# the package: the generated Swift checks, when it starts, that the library
# matches it.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
cargo build -q -p calamus-ffi
GEN="$ROOT/target/swift"
rm -rf "$GEN" && mkdir -p "$GEN"
cargo run -q -p uniffi-bindgen -- generate \
  --library "${CARGO_TARGET_DIR:-$ROOT/target}/debug/libcalamus_ffi.a" \
  --language swift --out-dir "$GEN"
cp "$GEN/calamus_ffi.swift" "$ROOT/apple/Sources/CalamusFFI/calamus_ffi.swift"
cp "$GEN/calamus_ffiFFI.h" "$ROOT/apple/Sources/calamus_ffiFFI/include/calamus_ffiFFI.h"
echo "✓ bindings written to apple/Sources"
