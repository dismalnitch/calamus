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
- **Structures** (`src/tex/chemfig.rs`): chemfig's `\chemfig{..}` to
  alchemist's `skeletize({..})` and back; see below.

Size and speed of embedding Typst 0.15.1 (measured on iOS arm64, release,
thin LTO, `opt-level = "s"`, stripped): the linked library is 21.9 MB
installed, 8.8 MB gzipped; the math font is 1.3 MB; one equation takes about
1.5 ms warm and 9 ms cold. About 46% of Typst's code (4.9 of 10.7 MB) is
parts math doesn't use, but typst-library has no Cargo features to leave
them out (typst/typst#3857), so it's embedded unmodified.

## Fonts (`fonts/`)

| Font | Licence |
|---|---|
| New Computer Modern Math (Regular), from typst-assets 0.15.1 | GUST Font License (LPPL 1.3c): `NewCMMath-GUST-FONT-LICENSE.txt` |
| STIX Two Math 2.13, from CTAN (`fonts/stix2-otf`) | SIL OFL 1.1: `STIXTwoMath-OFL.txt` |

Both stay: a host picks one per equation (`MathFace`).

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
| `@preview/alchemist:0.2.0` | skeletal structures | typst/packages | MIT |
| `@preview/cetz:0.5.2` | (alchemist's) drawing, with its WebAssembly core `cetz-core` | typst/packages | **LGPL-3.0-or-later**; can be swapped, see below |
| `@preview/oxifmt:1.0.0` | (CeTZ's) | typst/packages | MIT OR Apache-2.0 |

Looked at and left out: whalogen (mhchem port) needs xarrow, GPL-3.0-only;
metro (siunitx port) 0.3.0 doesn't compile on Typst 0.15.

### CeTZ is LGPL, and can be swapped

CeTZ's licence lets whoever has the app use a modified CeTZ. It's shipped
as it came (source, its `LICENSE`, and `cetz-core`'s WebAssembly), and
`replace_cetz(Some(dir))` (across the bridge, `math_replace_cetz`; in
CalamusKit, `CalamusMathPicture.replaceCetz(with:)`) uses the package in
`dir` in its place; `None` goes back. The swap is jailed:

- only `@preview/cetz:0.5.2` is swapped; every other import gets what's
  bundled;
- the folder is read once, as data: links aren't followed, nothing outside
  it is read, 64 MB at most;
- Typst gives a package no files, network or clock, and runs WebAssembly in
  wasmi, an interpreter, with bytes in and bytes out.

So a broken or hostile CeTZ can draw structures wrongly or slowly, and
nothing else. Slowly is bounded: every equation, structure or not, is set
on a thread of its own and given 2 s (`TIME_LIMIT`; debug builds set a
first structure in about 0.2 s). Typst can't be stopped part way, so one
that runs over is left to finish on its own, its result unused, and comes
back as a problem: "took too long to set". At most two may run on like
that (`RUNAWAYS_ALLOWED`); while they do, other equations are refused
rather than piling up threads. The same covers a runaway loop typed
straight into an equation.

## Structures: chemfig and alchemist

alchemist was made after chemfig and draws as it does, so `\chemfig{..}`
maps onto it piece for piece: atoms (alchemist's fragments), the nine bonds
(`-` `=` `~` `>` `<` `>:` `<:` `>|` `<|`) with angle (`[2]`, `[:30]`,
`[::30]`), length and departure and arrival atoms, branches, rings
(`*6(..)`, and `**6(..)` with a circle), fused rings and a starting angle.
The defaults agree too: a bond with no angle takes the starting angle
(chemfig's leading `[..]`, alchemist's `base-angle`), not the previous
bond's. Lines are drawn at chemfig's weight, 0.4pt at 10pt (0.04em), rather
than CeTZ's 1pt. A bond's TikZ styling is left out of the drawing (the TeX
keeps it). Hooks (`?`), named bonds (`@{..}`) and chemfig's macros
(`\charge`, `\lewis`, ...) say they aren't supported yet. alchemist (and
so CeTZ) is imported only into an equation that draws a structure: the
first takes about 150 ms (CeTZ loading), each after about 30 ms (Mac,
release). The corpus is `tests/corpus/structures.tex`.
`scripts/compare-chemfig.py` draws each structure by chemfig (through
Tectonic) beside ours; they match, but for one thing: inline, chemfig puts
a structure's baseline at its first atom, and ours is centred on the math
axis.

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
cargo run -p calamus-math --example render -- out.png '\chemfig{**6(------)}' --tex
cargo run --release -p calamus-math --example bench_structures # structures, first and after
```

Known gaps: an `aligned` nested inside a line sits high (MiTeX's scope
sets it as a raised block); an equation that's all one `aligned` is right.
