# Ink in Calamus

Written 29 November 2026. A design. **Built so far** (stages 1 and 2, interim storage):

- Strokes bind to the most specific thing that explains them (`ink::read`): a loop round words to those words, a flat line under words as an underline and through their letters as a strike, a tall bar beside lines to those lines, and anything else to its paragraph. Each keeps its shape and a confidence; under 0.4, it falls back to the paragraph. Lines are chosen by where their letters sit, not their boxes, so a low underline still belongs to the line above.
- Bindings are held by two mamre-text anchors and redrawn relative to their text's box now: a circle stays on its word through edits and reflow, a bar stretches with its lines, and a mark hides while its text is deleted.
- Strokes are steadied as they're drawn (`ink::stabilise`, `CalamusStyle.inkStability`, 4pt by default).
- An underline or strike whose words wrap onto more than one line is drawn in a piece under each line's part.
- They save with the host (`ink()` / `set_ink()`, format 2; stage 1's format still opens), kept beside the history until mamre#6 puts them in the log.
- On iPad the Pencil draws (`CalamusSettings.drawWithFinger` lets a finger draw too); the Mac shows ink but can't draw yet. Ink can start up to `CalamusStyle.inkMargin` (24pt) past either side of the text, so a bar can sit in the margin.

Not yet: one undo step per stroke (#37), merging strokes between devices (mamre#6), links and re-binding (stage 3).

Ink in a Calamus document comes in two kinds, and they're stored differently:

- **Marks on the text**: underlines, circles, margin bars, strokes joining two words, scribbles beside a paragraph. They belong to the text they mark, follow it through edits and reflow, and go when it goes. **This is first.**
- **Handwriting as content**: paragraphs you write by hand, in the flow like typed paragraphs. A handwriting block is a block of its own (like a figure), because it has to take up room and push the text below it down the page. Recognising it (handwriting to text) is its own crate and its own epic. Later.

The rest of this document is about marks on the text.

## Why it matters beyond ink

Marks are the first real test of mamre's central claim: one log per document, holding text and the things pinned to it, with one undo history and one sync stream (mamre#6, mamre#69). If ink works as events in the log, pinned to text and following it, the model holds. If it breaks, it breaks on something real, and Loro remains the fallback.

## The rule: most specific box that explains the stroke

Layout already knows a nest of boxes around every piece of text:

> cluster → word → run of words on one line → line → paragraph → block → page

A finished stroke is scored against the boxes near it, at every level, and **binds to the most specific box that still explains it well**. "Explains" is a fit score from the stroke's geometry against the box:

| Stroke | Fits best | Binds to |
|---|---|---|
| A closed loop tightly enclosing a word | word | that word |
| A roughly horizontal line under a run of words | run | those words |
| The same line through the middle of the letters | run | those words, as a strike-through |
| A vertical line beside several lines | lines of a paragraph | those lines |
| A line whose two ends sit on two marks | two marks | a link between the two marks' anchors |
| Anything else (a scribble, a star, a note in the margin) | paragraph | the paragraph |

The paragraph is the floor: every stroke binds at least there, and that's never badly wrong. A more specific binding has to earn it: a circle must enclose its word tightly, an underline must start and end near word edges. Each binding keeps its **confidence**, so the app can show weak ones and let the writer change them.

This is the "fractal proximity" idea: a stroke shares a box with everything it's near, and closest kinship (the smallest box it fits well) wins.

## What's stored

- **The stroke, once**: its points (with pressure and time), width, colour and tool, in its own coordinates. It's an event in the document's log; its identity is that event (mamre#6).
- **Its anchor**:
  - the level it bound at (word, run, lines, paragraph, link);
  - the text it's pinned to: a start and an end in the text, as mamre pinned positions (mamre#85, #86). A word or a run is a range. A paragraph is its first character. A link is two anchors.
  - where it sits relative to its box (offset, and scale for a range);
  - the confidence, and whether the writer confirmed or changed it.

## What happens to a mark

- **Text edited or reflowed**: the mark is redrawn relative to its box's new place. A circle stays on its word; a margin bar stretches or shrinks with its lines.
- **Its text moved**: the anchor follows the text (mamre#85: follow by default).
- **Its text deleted**: the mark is hidden with it. Undo brings both back, as themselves.
- **Undo**: one stroke is one undo step, in the same history as typing. Calamus marks where a step ends (a stroke is complete when the pen lifts).
- **Two people editing**: strokes are a set in the log. Concurrent strokes and edits merge; a stroke whose text was deleted by someone else hides with it.

## Building it, broad first

1. **Every stroke binds to its paragraph.** Points stored relative to the paragraph's box; redrawn on reflow; hidden with the paragraph; one undo step; merged as a set. This alone gets ink through editing, and it's the mamre test.
2. **Words and runs.** Circles and underlines by the most-specific rule, with confidence. Strike-through by height against the letters. A stroke can span lines or paragraphs: its anchor is a range.
3. **Links and changing your mind.** A line between two marks becomes a link. Tap a mark to see what it's bound to and re-bind it.

**Pen stabilisation** (smoothing the stroke as it's drawn, as drawing apps do) went in with stage 2. Steadier lines make wobbly underlines read as underlines, not as crossings-out, so the rule has less to guess.

## Known hard cases

- **An underline across a line break**, once the text reflows: the stroke has to split across two lines, or be redrawn in the writer's style.
- **A link between two circles** after one word moves far away: stretch the line, or hide it.
- **A wobbly underline** that drifts into the letters: stabilisation, then the confidence score, then the writer's correction.
- **A mark on deleted text that comes back** through someone else's undo while you've marked nearby.

These belong to stage 3, where the writer steps in.

## Answers to mamre#6's questions

1. **Is a set enough?** Yes, to start: strokes newest on top, no reordering.
2. **What else goes in the log?** Comments and audio comments too, eventually, so mamre should offer one generic "set of things pinned to text", not a stroke type.
3. **Undo grouping**: Calamus marks where an action ends (a stroke ends when the pen lifts; typing ends as it does today). The undo stack surviving a reload is wanted but not needed for stage 1.
4. **Can a stroke span paragraphs?** Yes, from stage 2: its anchor is a range, two pinned positions. Stage 1 pins to one.

## Who does what

- **Calamus** works out the binding (it owns layout and every box), keeps the anchor, and redraws marks.
- **mamre** stores strokes as events, pins them to text, merges them and undoes them.
- **The app** (Postillae) passes Pencil input through and draws the ink layer.
