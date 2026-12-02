# calamus-math

Equations for Calamus, set by [Typst](https://typst.app) 0.15 (upstream,
unmodified, embedded) and handed back as paths a platform draws with its
own primitives: glyphs outlined from the font, rules and radicals as
strokes and fills. The same drawing on every platform.

- **World** (`src/world.rs`): Typst's standard library, our math fonts,
  the packages we bundle. No files, no downloads: an import of anything
  else fails.
- **Drawing** (`src/draw.rs`): a set page as `Shape`s of `Segment`s, in
  points from the top-left, y down, with the first baseline.
- **TeX in** (`src/tex/`): LaTeX math to Typst's by MiTeX, set in MiTeX's
  scope (bundled as `@calamus/mitex`).
- **TeX out** (`src/tex/out.rs`): Typst math (MiTeX's, or as people write
  it) back to LaTeX, by Typst's syntax tree and MiTeX's spec read
  backwards. The corpus (`tests/corpus/`) goes TeX, Typst, TeX and sets
  the same to a hundredth of a point.

Size and speed of embedding Typst: Ganderworks/postillae#108.

## Fonts (`fonts/`)

| Font | Licence |
|---|---|
| New Computer Modern Math (Regular), from typst-assets 0.15.1 | GUST Font License (LPPL 1.3c): `NewCMMath-GUST-FONT-LICENSE.txt` |
| STIX Two Math 2.13, from CTAN (`fonts/stix2-otf`) | SIL OFL 1.1: `STIXTwoMath-OFL.txt` |

Both are bundled while we choose one; the other goes once we have.

## Packages (`packages/<namespace>/<name>/<version>/`)

Every equation can call chemistry (typsium's `ce`) and units (unify's
`qty`, `unit`, `num`, `qtyrange`, `numrange`); TeX's mhchem (`\ce`) and
siunitx (`\qty`, `\SI`, `\unit`, `\si`, `\num`) map onto them and back.
`build.rs` bundles whatever is under `packages/`; `scripts/fetch-package.py`
fetches a package and its imports from typst/packages (sources, data and
licence only).

| Package | What for | From | Licence |
|---|---|---|---|
| `@calamus/mitex:0.2.7` | TeX in | mitex-rs/mitex tag 0.2.7, `packages/mitex/specs` only (not its WASM) | Apache-2.0 |
| `@preview/typsium:0.3.2` | chemical formulas and reactions | typst/packages | MIT |
| `@preview/elembic:1.1.1` | (typsium's) | typst/packages | MIT OR Apache-2.0 |
| `@preview/unify:0.8.1` | numbers and units | typst/packages | MIT |

Looked at and left out: whalogen (mhchem port) needs xarrow, GPL-3.0-only;
alchemist (skeletal structures) needs CeTZ, LGPL-3.0-or-later; metro
(siunitx port) 0.3.0 doesn't compile on Typst 0.15. Structures wait on
whether CeTZ's licence is all right in the App Store (postillae#108).

`packages/calamus/mitex/0.2.7/spec.rkyv` is MiTeX's command spec, generated from that
scope by our own Typst; the test `mitex_spec_is_current` checks it and
writes it with `CALAMUS_WRITE_SPEC=1`.

## MiTeX's converter

`src/tex/mitex.rs` is MiTeX's converter from the `mitex` 0.2.4 crate,
vendored to fix one line: upstream writes Typst with its own prebuilt spec
(2024, with symbol names Typst 0.15 dropped) whatever spec it's given.

## Trying it

```sh
cargo run --release -p calamus-math --example bench            # cold and per-keystroke times
cargo run -p calamus-math --example render -- out.png 'sqrt(x^2 + y^2)' [--stix] [--size 24]
cargo run -p calamus-math --example render -- out.png '\frac{a}{b}' --tex
```

Known gaps: an `aligned` nested inside a line sits high (MiTeX's scope
sets it as a raised block); an equation that's all one `aligned` is right.
