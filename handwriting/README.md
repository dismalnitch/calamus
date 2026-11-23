# calamus-handwriting

Handwriting recognition for calamus. Two jobs, one set of types:

- **Scribble**: write with the pen over the text and it becomes text; scratch
  over words to delete them, circle to select, draw a bar to split or join.
  This is `Scribble` (in `src/scribble.rs`) on top of an `InkRecognizer`, which
  reads strokes in the order they were drawn ("online" recognition).
- **Text from pictures**: an `ImageRecognizer` reads the lines in a scan,
  photo or screenshot ("offline" recognition).

Every recognizer is a backend behind a cargo feature, so we can try them side
by side. None is the default.

## The interface

```rust
pub trait InkRecognizer {
    fn recognize_ink(&self, ink: &Ink, hints: &Hints) -> Result<Vec<Candidate>, Error>;
}
pub trait ImageRecognizer {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error>;
}
```

- `Ink` is a list of `Stroke`s of `Point { x, y, t, pressure }`, and serializes
  to JSON (the format `tools/inkpad.html` saves).
- `Hints` carry BCP 47 languages, the text before and after the insertion
  point, and how many candidates to return.
- `Rasterized(r)` turns any image recognizer into an ink recognizer by drawing
  the ink first. It loses stroke order and timing, but it's the only way to
  run Apple's recognizer on ink.
- `LineByLine(finder, reader)` lets a recognizer that only reads one line
  (TrOCR) read a page: `Projection` (rows with no ink, no model needed) or
  ocrs's detector find the lines.

### Scribble

`Scribble::stroke(stroke, surface)` takes each finished stroke and returns
`ScribbleEvent`s:

- `Gesture { gesture, bounds, stroke }` comes out at once when the stroke has
  a gesture's shape, lands on existing text (the `Surface` says), and isn't
  part of the word being written. A bar right after fresh ink is an "l", not a
  split.
- `Write { bounds, first_point, ink, candidates }` comes out when the pen rests
  (`tick`, 600 ms by default) or the next stroke starts a new word somewhere
  else.

The session works only in geometry. The editor maps `bounds` to an offset
with its own hit-testing, which keeps it neutral to writing direction
(vertical CJK, RTL). It asks the surface for the text around the insertion
point and passes that on to the recognizer as context.

Gestures come from a `GestureClassifier`. There are two: `Heuristic`
(measured shape with fixed thresholds, the default) and `DollarP` (the $P
point-cloud recognizer, which can learn from user-drawn examples).

On iPad, Apple's own Scribble also works on any custom text view that adopts
`UITextInput` or `UIIndirectScribbleInteraction`. It costs us nothing there
and it's what iPad users already know. This crate is the version that works on
every platform and that we can tune. We should probably ship both on iPad,
which is a product decision.

## Backends

| backend | feature | reads | where it runs | notes |
|---|---|---|---|---|
| Claude | `claude` | images (ink via `Rasterized`) | Anthropic's servers | Haiku / Sonnet / Opus 5.5. **Sends the image to Anthropic**; paid per call. Key or proxy is configurable (BYOK or subscription). |
| Google Input Tools | `google` | ink | Google's servers | Unofficial endpoint. **Sends the ink to Google.** ~100 languages, CJK. |
| Apple Vision | `vision` | images (ink via `Rasterized`) | on device, Apple only | `VNRecognizeTextRequest`, accurate mode. Free; reads handwriting. |
| TrOCR | `trocr` (`trocr-metal`) | one line per image | on device, pure Rust (candle) | `microsoft/trocr-base-handwritten`, trained on IAM. English. 1.3 GB download. |
| ocrs | `ocrs` | whole pages | on device, pure Rust (rten) | Printed Latin text; its line detector is the useful part. 12 MB of models. |
| Tesseract | `tesseract` | whole pages | on device, C++ library | `brew install tesseract`. Printed text; the baseline. |

Models download on first use into `~/Library/Caches/calamus-handwriting`
(override with `CALAMUS_HANDWRITING_CACHE`).

### Considered, not wired up yet

- **Google ML Kit Digital Ink Recognition**: Google Input Tools' models,
  supported and on device, ~300 languages, free. Android and iOS only, through
  Swift/Kotlin, so it would sit behind the platform shell rather than in this
  crate. Probably the strongest on-device candidate for Scribble on mobile.
- **MyScript iink**: the best commercial ink recognizer (math, diagrams,
  reflow-aware editing gestures). Licensed per seat, C++ SDK.
- **Zinnia**: small C++ SVM recognizer for single CJK characters (Tomoe
  models). It isn't in Homebrew, and Google covers CJK for now.
- **Windows Ink InkAnalyzer**: on device on Windows only.
- **Cloud image OCR** (Azure AI Vision Read, Google Cloud Vision, AWS
  Textract), and math-specific recognizers (Mathpix, MyScript Math, Pix2Text,
  TexTeller). Each would fit behind `ImageRecognizer`.

## Trying them

```sh
cargo run -p calamus-handwriting --example hw \
  --features google,vision,tesseract,ocrs,trocr -- backends
```

- `hw image page.png [backend…]`: text from a picture, with every built
  backend by default. `lines+trocr` and `ocrs+trocr` read a page with TrOCR
  one line at a time.
- `hw ink ink.json [backend…]`: text from ink.
- `hw scribble ink.json [backend]`: ink through a Scribble session, printing
  each event.
- `hw synth "text" ink.json`: synthetic handwriting ink in the Hershey Script
  Simplex single-stroke font (run `fixtures/fetch.sh` first).
- `hw render ink.json out.png`: the ink as the image backends see it.
- `--lang <bcp47>` adds a language hint; repeat it for more than one.

To write real ink, serve `tools/inkpad.html` (for example
`python3 -m http.server -d handwriting/tools`), write on it with a pen, finger
or mouse, and save. Opened from an iPad on the same network, it records Apple
Pencil pressure too.

### First results: synthetic ink only

\* Includes loading the 1.3 GB model, on the CPU in a debug build of the
example (dependencies are optimized).

These come from the Hershey script font, which is much cleaner than anyone's
real handwriting, so take them as a smoke test, not a ranking.

| | "hello world" (ink) | two-line pangram (ink) | two-line pangram (image) |
|---|---|---|---|
| google | ✓ 0.4 s | 2nd candidate right ("for" for "fox" first) 0.6 s | n/a |
| vision | ✓ 0.3 s | ✓ 0.2 s | ✓ 0.2 s |
| ocrs | "hello warld" | "The guick brown poa / Jumpa over the lapy dog" | same |
| tesseract | "hells world" | "brown pow … the lay dog" | "brown foo … the lagy dog" |
| trocr | "hello world ." 3.7 s* | n/a (one line) | ✓ with either line finder, 8.5 s* |

The next step is a real test set: a few dozen lines written on the ink pad
(ink and its rendering), and some photographed pages. We'd score them by
character error rate across backends, and on a CJK sample for the CJK goal.

### Symbols: Greek, math, chemistry

15 lines of notes-style symbols (Greek letters, `Δ = b² - 4ac`, `5 μm at 37°C`,
`2H₂ + O₂ → 2H₂O`, `∫ x dx`, `∂f/∂x`, `a ≠ b`, `n → ∞`, …), synthesized from
Hershey's Greek and math fonts (`hw synth "{greek:D} = b{sup:2} - 4ac"`), read
as rasterized ink. Scored after the normalization search would do anyway
(NFKC, so ₂ → 2 and ϑ → θ; ∑ → Σ; case and spaces ignored):

| | google | vision | trocr | claude-haiku | claude-sonnet | claude-opus |
|---|---|---|---|---|---|---|
| exact lines | 2/15 | 0/15 | 1/15 | 15/15 | 15/15 | 15/15 |
| mean character error | 43% | 56% | 72% | 0% | 0% | 0% |
| time per line | ~0.2 s | ~0.25 s | ~4 s* | ~0.6 s | ~1.3 s | ~1.1 s |

All three Claude models used `effort: low`. The whole run cost about $0.03:
$0.0005 for Haiku, $0.008 for Sonnet and $0.018 for Opus. The set is too easy
to separate the three Claude tiers. Real handwriting will.

The `claude` backend asks for its answer through structured outputs. Each
line comes back with the spans that could be read another way (`ß`/`β`,
`n`/`η`, `b`/`ℓ`), and every alternative becomes another `Candidate`. Search
can index all of them. Over two Haiku runs of this set, the best reading was
right on 14 of 15 lines each time, and the right reading was somewhere in the
candidates on 15 of 15. The misses were `ℓ²` for `b²` in one run and the florin `ƒ` for
`f` in the other. The schema and the longer prompt raise a call from about 210 to about
730 input tokens, still about $0.0001 a line on Haiku.
