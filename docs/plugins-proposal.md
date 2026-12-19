# Plugins, Document, and Markdown: a proposal

Status: discussed 2026-12-19, nothing built. The rule for all of it: **commit to nothing unless it saves us work now.**

## Why now

Craig asked for "the rest of what Obsidian does". That means opening, reading and composing Markdown, and above all **backlinks**, which matter more than the fact that it's Markdown. Doing that well needs a way to read text, Markdown included, and draw it typeset. That turns out to be the first plugin seam.

## Two plugin families, two contracts

| | Calamus / Quire | Postillae (core) |
|---|---|---|
| What | file types and rendering: Markdown, equations, Mermaid | transfer protocols, sync types, cloud, MCP |
| Shape | **pure**: source and width in, how it looks out. No I/O | **effects**: network, credentials, long-running, can fail halfway |
| Who writes them | **anyone**, through an approved PR | **us**, and only where it's convenient |
| How you get one | automatically, when a file needs it, safely | built in. Never public: credentials are high trust |

They're opposite in shape, so they don't share an interface. A renderer never needs permissions or retries, and a sync job never needs a layout call.

### Open, and never a chore

When you open a file that needs a renderer you don't have, it arrives for you, and it's safe. Nobody on a team has to agree on a plugin set or install anything. Anyone can contribute a renderer by getting a PR approved. Being pure is what makes this workable: a renderer with no I/O can be fetched and run in a sandbox (WASM, say) without trusting its author.

We don't own layout engines for other people's formats. Mermaid comes from the open-source renderer, and we draw what it gives us.

## Render plugins: the contract

Each declares:

- **What it claims:** a fence language (```` ```mermaid ````), a file extension, a block kind.

and provides:

- **Reading:** source, width and typography in; a size and something to draw out. Pure, and cached by those inputs.
- **State carried across paragraphs:** `(paragraph, state in) → (look, state out)`. Markdown isn't per paragraph: a fence opened ten paragraphs up changes how this one reads, and so do lists and tables. After an edit, reading reruns from the changed paragraph until the state coming out matches what was there before, then stops, as syntax highlighters do. **This goes in the signature from the start**, because adding it later means changing every plugin.
- **Failure:** show the source with the error. A broken fence never loses its text.
- **References found:** the links it recognises (`[[Note]]`, page links, citations), reported and not acted on. The host indexes them (see Backlinks).
- **Mapping back to source** (later, when a plugin needs it): source offsets for points in the drawing, so the cursor, selection and ink can land inside it. A plugin without it is atomic: you select it whole, and editing shows its source.

### What's there already

Calamus already reads Markdown's inline marks from the text as a pure function, `inline::spans(text)`: strong, emphasis, links, super- and subscript. The markers stay in the text and are drawn faintly. Paragraph kinds (headings, quotes, code, equations) are stored in the log, apart from the text, and typing `# ` turns a paragraph into a heading and removes the `#`.

So the reading trait goes at the one place the display asks "what kind is this paragraph, and what are its spans?", with two implementations from day one:

- **Drafts:** kinds stored in the log, plus `inline::spans`, as now.
- **Markdown files:** kinds read from the text (`#`, `>`, list marks, fences, `$$`), the markers kept as text, and fences handed to the plugin that claims their language.

That passes the rule. Without the trait, a "Markdown mode" flag spreads through the display and the editor.

## Document: the composition layer

Docs go on canvases. **Canvases don't go in docs**: recursive canvases are a gimmick that just gets us in trouble. So a Document composes text-shaped pieces, of two kinds:

1. **Regions of one text, drawn by a plugin:** a `$$ … $$` run, a Mermaid fence, the Markdown itself. The text stays the source, so a save writes back exactly what was typed.
2. **Blocks with data of their own:** a figure's image, a table. Their data is containers in the same log, not files of their own, so undo stays one history across text and ink, as decided for the M4 format.

The Document owns what crosses pieces:

- the flow from top to bottom;
- selection and find across pieces;
- the one undo history;
- **the ink layer over the page.** That's calamus#85: the live stroke is hidden under embeds and past the end of the text because the ink canvas belongs to one text view.

Today Postillae draws figures and tables into room the text leaves (`DocumentHandle.embeds`). That's an informal version of this, and replacing it with block plugins passes the rule.

Where Document lives is open. It starts inside Calamus, depending on nothing in Quire, so it can move out later.

## Markdown, in order

1. **Reading:** open a `.md` and show it typeset. Markers are faded, not hidden, so lines don't reflow as the cursor moves. Hiding markers while reading is the goal, but later, and not polished to Typora's standard until someone wants that.
2. **Basic composing:** markers stay visible as text, `#` stays `#` (the shortcuts that turn it into a kind are off for Markdown files), Return continues a list, and fences hand off to their plugins.
3. **Files:** a `.md` is plain text, not a log. It opens as a text made from plain text and saves its text back. That's a function, not a plugin layer. Open: where does ink on a `.md` live? Probably a log beside the file.

## Backlinks: where the two families meet

Calamus recognises links as part of reading (references found). Postillae-core indexes them across the workspace or folder and answers "what links here". `backlinks.rs` already does the indexing half for page links, so backlinks over `.md` files mean feeding it what Markdown reading finds.

## Not now

- The Postillae plugin contract. It gets designed when sync or MCP needs a second implementation, and stays internal.
- A typing-plugin layer (shortcuts, list continuation, vim motions). That's plain code until a second user arrives, probably vim.
- Fetching and sandboxing renderers. The pure contract keeps it possible, but nothing needs it until a renderer comes from outside.

## Open

- Where Document lives.
- Ink on `.md` files.
- Whether mapping back to source is in the first version, or waits for its first plugin.
