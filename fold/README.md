# calamus-fold

What a search term turns into, and why, one character at a time.

Search folds text before matching: `H₂O` finds `H2O`, `µm` (micro sign)
finds `μm` (Greek mu), `∑` finds `Σ`, `ƒ` finds `f`. Folding the user can't
see makes search look broken, so every view that takes a search term can ask
for the explanation:

```rust
let folding = Folding::default();
folding.fold("5 µm");          // "5 μm", what the index matches
folding.explain("5 µm");       // per grapheme: byte range, folded text, steps
Builtin.romanize("µ", &[]);    // "micro" (by name); "ж" → "zh" (by sound)
unicode_name("µ");             // "MICRO SIGN"
```

`fold` is the concatenation of `explain`'s pieces, so a view shows exactly
what the index does. Folding is idempotent (tested on every BMP character).

Rules, in order, repeated until nothing changes; each can be turned off:

| rule | example | |
|---|---|---|
| compatibility | `₂` → `2`, `ℓ` → `l`, `µ` → `μ`, `ﬁ` → `fi` | NFKC |
| equivalents | `∑` → `Σ`, `−` → `-`, `ς` → `σ`, `ם` → `מ`, maqaf → space | our table |
| lookalikes | `ƒ` → `f`, `ɑ` → `a`, `ɸ` → `φ` | our table |
| case | `Σ` → `σ` | |
| marks | `é` → `e`, `ά` → `α` | Latin, Greek, Cyrillic only; `が` stays `が` |
| points | `שָׁלוֹם` → `שלום` | Hebrew vowel points and accents, each its own switch |
| whitespace | `H2 O` → `H2O` | off by default |

`Folding::find(text, term)` is where a term is in a text, as byte ranges of
the text as written: both folded, each match widened to whole graphemes. A
Hebrew word typed with points or accents is held to them (`שָׁלוֹם` finds only
that pointing; `שלום` finds every one). The editor's find (calamus#49) uses it.

`Rule::is_surprising` is false for case, whitespace and Hebrew points, which
nobody needs pointed out.

`Romanizer` spells a grapheme in Latin letters. `Builtin` names Greek letters
and math and science symbols (`alpha`, `integral`, `not equal`), then falls
back to `deunicode`, which doesn't know the language (a kanji gets its
Mandarin reading). A language-aware romanizer, such as ICU4X's
transliterators or a kana table, fits behind the same trait.

Try it: `cargo run -p calamus-fold --example explain -- "5 µm" "∂ƒ/∂x"`.
