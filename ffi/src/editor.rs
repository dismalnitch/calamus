//! Calamus, the editor, across the boundary.
//!
//! A [`CalamusEditor`] holds one block's text, selection, marked text and
//! lines (`calamus::Editor`). The shell adapts its platform's text input to
//! it and draws the glyphs it hands back; every question the platform asks
//! (where is the cursor, what's under this touch, which rectangles cover
//! this selection) is one small call. That's the proof of concept's bridge,
//! chatty on purpose so there's something to type in: Calamus's plan is a
//! table of caret stops handed over with each line, looked up in the shell.
//!
//! The editor doesn't store anything. The host reads `text()` and saves it
//! wherever it keeps text.
//!
//! Text that runs right to left is set that way, and mixed with text
//! that doesn't: Calamus keeps each stretch that runs against its
//! paragraph as an isolate, so typing in one doesn't rearrange it. The
//! isolates live in the editor's history, which is
//! kept by the shell beside the block (`history`, `open`): the workspace
//! holds the text, and the history holds what the text can't say.
//!
//! Across the bridge every offset is in UTF-16 code units of the block's
//! text, and every length is in points.

use std::range::Range;
use std::sync::{Arc, Mutex, MutexGuard};

use calamus::buffer::{Edge, Unit};
use calamus::editor::{Affinity, Direction, Place};
use calamus::layout::{Font, PT};

use crate::text::{CalamusText, Open};
use crate::error::{CalamusError, Result};

/// A font file, loaded once and shared by every editor set in it.
#[derive(uniffi::Object)]
pub struct EditorFont {
    font: Arc<Font>,
}

#[uniffi::export]
impl EditorFont {
    /// Load a font file (TrueType or OpenType) from its bytes. The shell
    /// draws with the same bytes, so glyph ids mean the same thing on both
    /// sides.
    #[uniffi::constructor]
    pub fn new(data: Vec<u8>) -> Result<Arc<Self>> {
        let font = Font::from_bytes(data).map_err(|e| CalamusError::Invalid(e.to_string()))?;
        Ok(Arc::new(EditorFont { font: Arc::new(font) }))
    }
}

/// A rectangle in points, down and right from the top-left of the text.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct EditRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A range of a block's text in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EditRange {
    pub start: u32,
    pub end: u32,
}

/// Which of an offset's two places, where it has two. After a line broken
/// with no space (after a hyphen, say), the offset is the end of that line
/// and the start of the next. Where the text changes direction (Hebrew in
/// English), it's the end of what runs one way and, somewhere else on the
/// line, the start of what runs the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditAffinity {
    /// With the text before it. After typing, the cursor is here: with
    /// what was typed.
    Upstream,
    /// With the text after it. Where an offset has one place, either
    /// names it.
    Downstream,
}

/// Where the cursor is: an offset in UTF-16 code units, and which of its
/// places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EditPlace {
    pub offset: u32,
    pub affinity: EditAffinity,
}

/// The side of its offset the cursor is on, for showing the writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct EditSide {
    /// Whether what's typed next will run right to left: the cursor is in
    /// text that does.
    pub right_to_left: bool,
    /// Whether there's another side here: the cursor is at the edge of
    /// text that runs against what's round it, and could be in it or out.
    pub choice: bool,
    /// Whether the writer chose this side (`flip_side`), so that what
    /// they type stays on it whatever its script.
    pub held: bool,
}

/// Something text is made of that the cursor can move by or a tap can
/// select, as Calamus finds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditUnit {
    /// A run of letters, digits and the marks on them (meitar's
    /// `MeitarWord`): punctuation is between words, a pointed Hebrew word
    /// is one word, and an apostrophe or hyphen inside a word is part of
    /// it ("she'ol", "dub-sar"), as is the point in a number ("3.14").
    Word,
    /// To a `.`, `!` or `?` followed by whitespace, or to an empty line.
    Sentence,
    /// A run of lines with something on them.
    Paragraph,
}

/// Which side of a unit: where it starts, or just past where it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditEdge {
    Start,
    End,
}

fn unit(u: EditUnit) -> Unit {
    match u {
        EditUnit::Word => Unit::MeitarWord,
        EditUnit::Sentence => Unit::Sentence,
        EditUnit::Paragraph => Unit::Paragraph,
    }
}

fn edge(e: EditEdge) -> Edge {
    match e {
        EditEdge::Start => Edge::Start,
        EditEdge::End => Edge::End,
    }
}

/// One line to draw: glyph `i` is `glyph_ids[i]` from font
/// `glyph_fonts[i]` (0 the editor's font, 1 its first fallback, ...), its
/// origin at (`glyph_x[i]`, `baseline + glyph_y[i]`), in points from the
/// top-left of the text.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EditLine {
    pub top: f64,
    pub height: f64,
    pub baseline: f64,
    pub glyph_ids: Vec<u16>,
    pub glyph_x: Vec<f64>,
    pub glyph_y: Vec<f64>,
    pub glyph_fonts: Vec<u32>,
    /// The size the line's text is set at, in points: a heading's is
    /// larger than the editor's.
    pub size: f64,
    /// How far on each glyph moves the pen, in points.
    pub glyph_advances: Vec<f64>,
    /// How each glyph is drawn beyond its font, as bits of `GLYPH_*`: its
    /// face (when `glyph_fonts[i]` is 0, the glyph is from that face's
    /// font, or with `GLYPH_SYNTHETIC` the regular font slanted or
    /// thickened), and whether it's a Markdown marker or link text.
    pub glyph_styles: Vec<u8>,
    /// The span each glyph is in, as an index into `spans`; -1 for none.
    pub glyph_spans: Vec<i32>,
    /// The Markdown spans on the line (bold, italic, links), whole, in
    /// UTF-16 offsets into the text: a marker is drawn plainly while the
    /// cursor is in its span, faintly otherwise.
    pub spans: Vec<EditRange>,
}

/// Glyph style bits ([`EditLine::glyph_styles`]).
pub const GLYPH_BOLD: u8 = 1;
pub const GLYPH_ITALIC: u8 = 2;
pub const GLYPH_SYNTHETIC: u8 = 4;
pub const GLYPH_MARKER: u8 = 8;
pub const GLYPH_LINK: u8 = 16;
/// A superscript or subscript: set smaller (draw it at
/// `size * SCRIPT_SCALE`), and raised or lowered already (its `glyph_y`).
pub const GLYPH_SCRIPT: u8 = 32;
/// How much smaller a superscript or subscript is drawn than its line.
pub const SCRIPT_SCALE: f64 = calamus::display::SCRIPT_SIZE.0 as f64 / calamus::display::SCRIPT_SIZE.1 as f64;

/// A Markdown mark the editor can put on the selection, or take off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditMark {
    /// `**strong**`: ⌘B.
    Strong,
    /// `*emphasis*`: ⌘I.
    Emphasis,
    /// `[text](url)`: ⌘K.
    Link,
    /// `^superscript^`.
    Superscript,
    /// `~subscript~`.
    Subscript,
}

/// What a paragraph of a document is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditKind {
    Text,
    /// 1 a heading, 2 a subheading, and so on.
    Heading { level: u8 },
    Quote,
    Code,
    Equation,
    /// An object set as a block (a figure, a table): the host draws it in
    /// the room above the paragraph's text, which is its caption.
    Embed,
    /// One a newer version made, kept as it is.
    Other { mark: u8 },
}

impl From<calamus::editor::Kind> for EditKind {
    fn from(k: calamus::editor::Kind) -> Self {
        use calamus::editor::Kind;
        match k {
            Kind::Text => EditKind::Text,
            Kind::Heading(level) => EditKind::Heading { level },
            Kind::Quote => EditKind::Quote,
            Kind::Code => EditKind::Code,
            Kind::Equation => EditKind::Equation,
            Kind::Embed => EditKind::Embed,
            Kind::Other(mark) => EditKind::Other { mark },
        }
    }
}

impl From<EditKind> for calamus::editor::Kind {
    fn from(k: EditKind) -> Self {
        use calamus::editor::Kind;
        match k {
            EditKind::Text => Kind::Text,
            EditKind::Heading { level } => Kind::Heading(level),
            EditKind::Quote => Kind::Quote,
            EditKind::Code => Kind::Code,
            EditKind::Equation => Kind::Equation,
            EditKind::Embed => Kind::Embed,
            EditKind::Other { mark } => Kind::Other(mark),
        }
    }
}

/// One of an object's fields, or one of its lists.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditField {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditList {
    pub key: String,
    pub values: Vec<String>,
}

/// An object set as a block (a figure, a table): the host's fields and
/// lists for it, and where its paragraph's break is (UTF-16).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditEmbed {
    pub id: String,
    pub start: u32,
    pub fields: Vec<EditField>,
    pub lists: Vec<EditList>,
}

/// How the lines of a text sit across its width. Start and end follow the
/// way each paragraph reads (left and right in English, the other way round
/// in Hebrew).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditAlign {
    Start,
    Center,
    End,
    Justified,
}

impl From<calamus::layout::Align> for EditAlign {
    fn from(a: calamus::layout::Align) -> Self {
        use calamus::layout::Align;
        match a {
            Align::Ragged => EditAlign::Start,
            Align::Center => EditAlign::Center,
            Align::End => EditAlign::End,
            Align::Justified => EditAlign::Justified,
        }
    }
}

impl From<EditAlign> for calamus::layout::Align {
    fn from(a: EditAlign) -> Self {
        use calamus::layout::Align;
        match a {
            EditAlign::Start => Align::Ragged,
            EditAlign::Center => Align::Center,
            EditAlign::End => Align::End,
            EditAlign::Justified => Align::Justified,
        }
    }
}

/// How a document's paragraphs are set, kind by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditPreset {
    /// Every paragraph in the text's alignment; headings larger.
    Plain,
    /// A scholarly monograph's page, after Brill's: prose justified with
    /// its first lines indented, headings centred or set apart,
    /// quotations inset.
    Brill,
    /// Brill's page in a column too narrow to justify (a phone's): prose
    /// ragged, and what's inset, inset less.
    BrillNarrow,
}

impl From<EditPreset> for calamus::editor::Preset {
    fn from(p: EditPreset) -> Self {
        match p {
            EditPreset::Plain => Self::Plain,
            EditPreset::Brill => Self::Brill,
            EditPreset::BrillNarrow => Self::BrillNarrow,
        }
    }
}

/// When the paragraph being written is set again in full. Until then the
/// lines above the one being typed stay where they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditRetypeset {
    EveryKey,
    Word,
    Sentence,
    Line,
}

impl From<EditRetypeset> for calamus::editor::Retypeset {
    fn from(r: EditRetypeset) -> Self {
        match r {
            EditRetypeset::EveryKey => Self::EveryKey,
            EditRetypeset::Word => Self::Word,
            EditRetypeset::Sentence => Self::Sentence,
            EditRetypeset::Line => Self::Line,
        }
    }
}

/// A paragraph of a document as set: what it is and where on the page.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EditBlock {
    /// Its text, in UTF-16: after the break that starts it, up to the next.
    pub range: EditRange,
    pub kind: EditKind,
    /// Down from the top of the text, in points.
    pub top: f64,
    pub height: f64,
}

/// One point of a pen stroke, in points down and right from the top-left of
/// the text: how hard (0 to 1; 1 for a mouse) and when (seconds since the
/// stroke began).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct InkPoint {
    pub x: f64,
    pub y: f64,
    pub pressure: f32,
    pub time: f32,
}

/// What a stroke is bound to: it's drawn wherever that is now, and hidden
/// while its text is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InkBinding {
    /// Its paragraph: what anything binds to that fits nothing smaller.
    Paragraph,
    /// Some words: circled, underlined or struck through.
    Words,
    /// Whole lines, from a bar beside them.
    Lines,
}

/// What a stroke was read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum InkShape {
    Free,
    Circle,
    Underline,
    Strike,
    Bar,
}

/// A stroke on the text, where what it marks is now: its points, how wide
/// the pen was (points), its colour (RGBA, as 0xRRGGBBAA), what it's bound
/// to and how sure that is (0 to 1).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct InkStroke {
    pub id: u64,
    pub points: Vec<InkPoint>,
    pub width: f64,
    pub color: u32,
    pub binding: InkBinding,
    pub shape: InkShape,
    pub confidence: f32,
}

/// A stroke steadied as it's drawn: the pen drags the line on a string
/// `radius` points long, so small wobbles don't show. 0 leaves it as drawn.
/// Run it on the whole stroke so far each time a point comes in.
#[uniffi::export]
pub fn stabilise_ink(points: Vec<InkPoint>, radius: f64) -> Vec<InkPoint> {
    let pt = PT as f64;
    let points: Vec<calamus::ink::InkPoint> = points
        .iter()
        .map(|p| calamus::ink::InkPoint { x: p.x * pt, y: p.y * pt, pressure: p.pressure, time: p.time })
        .collect();
    calamus::ink::stabilise(&points, radius * pt)
        .iter()
        .map(|p| InkPoint { x: p.x / pt, y: p.y / pt, pressure: p.pressure, time: p.time })
        .collect()
}

/// Room for one paragraph: where it starts (UTF-16) and how tall it should
/// be at least, in points.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct EditRoom {
    pub start: u32,
    pub height: f64,
}

/// An editor for one block of text.
#[derive(uniffi::Object)]
pub struct CalamusEditor {
    source: Source,
}

/// Where the editor's text is: its own, or an open text it's attached to.
enum Source {
    Own(Box<Mutex<calamus::Editor>>),
    Text(Arc<CalamusText>),
}

/// The editor, locked for one call.
enum Locked<'a> {
    Own(MutexGuard<'a, calamus::Editor>),
    Text(MutexGuard<'a, Open>),
}

impl std::ops::Deref for Locked<'_> {
    type Target = calamus::Editor;
    fn deref(&self) -> &calamus::Editor {
        match self {
            Locked::Own(e) => e,
            Locked::Text(open) => match &**open {
                Open::Shown { editor, .. } => editor,
                _ => unreachable!("an attached editor's text is shown while it lives"),
            },
        }
    }
}

impl std::ops::DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut calamus::Editor {
        match self {
            Locked::Own(e) => e,
            Locked::Text(open) => match &mut **open {
                Open::Shown { editor, .. } => editor,
                _ => unreachable!("an attached editor's text is shown while it lives"),
            },
        }
    }
}

impl Drop for CalamusEditor {
    fn drop(&mut self) {
        if let Source::Text(text) = &self.source {
            text.hide();
        }
    }
}

fn pt(sp: i64) -> f64 {
    sp as f64 / PT as f64
}

fn sp(points: f64) -> i64 {
    (points * PT as f64).round() as i64
}

fn rect(r: calamus::editor::Rect) -> EditRect {
    EditRect { x: pt(r.x), y: pt(r.y), width: pt(r.width), height: pt(r.height) }
}

/// A UTF-16 range as bytes of the editor's text.
fn bytes(e: &calamus::Editor, range: EditRange) -> Range<usize> {
    let (a, b) = (e.from_utf16(range.start as usize), e.from_utf16(range.end as usize));
    Range { start: a.min(b), end: a.max(b) }
}

/// A place from across the bridge as one in the editor's text.
fn place(e: &calamus::Editor, at: EditPlace) -> Place {
    Place {
        offset: e.from_utf16(at.offset as usize),
        affinity: match at.affinity {
            EditAffinity::Upstream => Affinity::Upstream,
            EditAffinity::Downstream => Affinity::Downstream,
        },
    }
}

/// A place in the editor's text, to hand across.
fn edit_place(e: &calamus::Editor, at: Place) -> EditPlace {
    EditPlace {
        offset: e.to_utf16(at.offset) as u32,
        affinity: match at.affinity {
            Affinity::Upstream => EditAffinity::Upstream,
            Affinity::Downstream => EditAffinity::Downstream,
        },
    }
}

/// A byte range of the editor's text in UTF-16.
fn units(e: &calamus::Editor, range: Range<usize>) -> EditRange {
    EditRange { start: e.to_utf16(range.start) as u32, end: e.to_utf16(range.end) as u32 }
}

/// The byte offset of UTF-16 offset `units` in `text` (clamped, and moved
/// back off the middle of a surrogate pair).
fn byte_in(text: &str, units: u32) -> usize {
    let mut seen = 0u32;
    for (i, c) in text.char_indices() {
        seen += c.len_utf16() as u32;
        if seen > units {
            return i;
        }
    }
    text.len()
}

impl CalamusEditor {
    fn editor(&self) -> Locked<'_> {
        match &self.source {
            // A panic while the lock was held leaves the editor as it was;
            // carrying on beats poisoning every later call.
            Source::Own(e) => Locked::Own(e.lock().unwrap_or_else(|e| e.into_inner())),
            Source::Text(t) => Locked::Text(t.lock()),
        }
    }

    fn own(editor: calamus::Editor) -> Arc<Self> {
        Arc::new(CalamusEditor { source: Source::Own(Box::new(Mutex::new(editor))) })
    }
}

#[uniffi::export]
impl CalamusEditor {
    /// An editor for `text`, set in `font` (and `fallback` for what it
    /// lacks) at `size` and `line_height` points, `width` points wide.
    #[uniffi::constructor]
    pub fn new(
        text: String,
        font: Arc<EditorFont>,
        fallback: Vec<Arc<EditorFont>>,
        size: f64,
        line_height: f64,
        width: f64,
    ) -> Arc<Self> {
        let fallback = fallback.iter().map(|f| f.font.clone()).collect();
        let editor = calamus::Editor::new(&text, font.font.clone(), fallback, sp(size), sp(line_height), sp(width));
        Self::own(editor)
    }

    /// An editor for a block whose history was kept (`history`): the
    /// text as it was left, with what the characters alone can't say,
    /// such as English kept in a Hebrew phrase. `writer` names this
    /// device's person, as no other device editing the block does.
    ///
    /// `text` is the block's text as the workspace has it, which is what
    /// counts: if the history says otherwise (the block was edited where
    /// this history never went), the history is brought to the text, and
    /// what's the same keeps what it had. With no history, or bytes that
    /// aren't one, this is `new`.
    #[uniffi::constructor]
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        history: Vec<u8>,
        writer: String,
        text: String,
        font: Arc<EditorFont>,
        fallback: Vec<Arc<EditorFont>>,
        size: f64,
        line_height: f64,
        width: f64,
    ) -> Arc<Self> {
        let fallback = fallback.iter().map(|f| f.font.clone()).collect();
        let editor = calamus::Editor::open(
            &history,
            &writer,
            &text,
            font.font.clone(),
            fallback,
            sp(size),
            sp(line_height),
            sp(width),
        );
        Self::own(editor)
    }

    /// An editor showing an open text (`CalamusText`), set in `font` as
    /// for `new`. It edits that text itself: what's typed is in what the
    /// host saves from it, and what another replica sends it shows here at
    /// once. More than one editor may show a text; they share one
    /// selection. When the last lets go, the text keeps what was typed.
    #[uniffi::constructor]
    pub fn attach(
        text: Arc<CalamusText>,
        font: Arc<EditorFont>,
        fallback: Vec<Arc<EditorFont>>,
        size: f64,
        line_height: f64,
        width: f64,
    ) -> Arc<Self> {
        let fallback: Vec<_> = fallback.iter().map(|f| f.font.clone()).collect();
        text.show(|buffer| {
            calamus::Editor::over_buffer(buffer, font.font.clone(), fallback, sp(size), sp(line_height), sp(width))
        });
        Arc::new(CalamusEditor { source: Source::Text(text) })
    }

    /// The editor's history, to keep beside the block's text: every edit
    /// made here, and the stretches set in a direction of their own.
    /// `open` takes it back.
    pub fn history(&self) -> Vec<u8> {
        self.editor().history()
    }

    // Documents

    /// Makes the text a document: one text whose paragraphs are headings,
    /// quotations, code or plain. It then opens with a line break that
    /// isn't shown and can't be reached (offsets count it: the first
    /// place is 1). Return, Backspace and Markdown shorthand ("# ", "> ")
    /// change what a paragraph is.
    pub fn set_document(&self, on: bool) {
        self.editor().set_document(on);
    }

    /// What the paragraph the cursor's in is.
    pub fn kind(&self) -> EditKind {
        self.editor().kind().into()
    }

    /// Makes every paragraph the selection touches a `kind`.
    pub fn set_kind(&self, kind: EditKind) {
        self.editor().set_kind(kind.into());
    }

    /// Makes the paragraph a cursor at `offset` would be in a `kind`.
    pub fn set_kind_at(&self, offset: u32, kind: EditKind) {
        let mut e = self.editor();
        let at = e.from_utf16(offset as usize);
        e.set_kind_at(at, kind.into());
    }

    /// Puts a new object in as a paragraph of its own after the cursor's,
    /// with `caption` as its text and `fields` (an `id` among them). One
    /// step. `false` outside a document, or with no `id`.
    pub fn insert_embed(&self, caption: String, fields: Vec<EditField>) -> bool {
        let fields: Vec<(String, String)> = fields.into_iter().map(|f| (f.key, f.value)).collect();
        self.editor().insert_embed(&caption, &fields)
    }

    /// Every object shown, in the order of the text.
    pub fn embeds(&self) -> Vec<EditEmbed> {
        let e = self.editor();
        e.embeds()
            .into_iter()
            .map(|x| EditEmbed {
                id: x.id,
                start: e.to_utf16(x.at) as u32,
                fields: x.fields.into_iter().map(|(key, value)| EditField { key, value }).collect(),
                lists: x.lists.into_iter().map(|(key, values)| EditList { key, values }).collect(),
            })
            .collect()
    }

    /// Sets field `key` of object `id` (not its `id`). One step.
    pub fn set_embed_field(&self, id: String, key: String, value: String) -> bool {
        self.editor().set_embed_field(&id, &key, &value)
    }

    /// Puts `value` in list `list` of object `id` at `index`. One step.
    pub fn embed_list_insert(&self, id: String, list: String, index: u32, value: String) -> bool {
        self.editor().embed_list_insert(&id, &list, index as usize, &value)
    }

    /// Takes item `index` out of list `list` of object `id`. One step.
    pub fn embed_list_remove(&self, id: String, list: String, index: u32) -> bool {
        self.editor().embed_list_remove(&id, &list, index as usize)
    }

    /// Moves item `from` of list `list` of object `id` to `to`. One step.
    pub fn embed_list_move(&self, id: String, list: String, from: u32, to: u32) -> bool {
        self.editor().embed_list_move(&id, &list, from as usize, to as usize)
    }

    /// The document's paragraphs as set, in order.
    pub fn blocks(&self) -> Vec<EditBlock> {
        let e = self.editor();
        e.blocks()
            .into_iter()
            .map(|b| EditBlock {
                range: units(&e, b.range),
                kind: b.kind.into(),
                top: pt(b.top),
                height: pt(b.height),
            })
            .collect()
    }

    /// Moves the paragraphs in `range` (from the break that starts the
    /// first, so `range.start - 1`, to the end of the last) to before the
    /// paragraph that starts at `before`, or to the end with `None`.
    /// The cursor goes with them.
    pub fn move_blocks(&self, range: EditRange, before: Option<u32>) {
        let mut e = self.editor();
        let r = bytes(&e, range);
        let from = Range { start: r.start.saturating_sub(1), end: r.end };
        let to = match before {
            Some(at) => e.from_utf16(at as usize).saturating_sub(1),
            None => e.len(),
        };
        let _ = e.move_text(from, to);
    }

    // The text

    pub fn text(&self) -> String {
        self.editor().text().to_string()
    }

    /// The text in `range`.
    pub fn text_in(&self, range: EditRange) -> String {
        let e = self.editor();
        e.text_in(bytes(&e, range)).to_string()
    }

    /// The text's length in UTF-16 code units.
    pub fn length(&self) -> u32 {
        self.editor().len_utf16() as u32
    }

    /// Replace everything, as when the block changed somewhere else. The
    /// cursor stays where it was if it can.
    pub fn set_text(&self, text: String) {
        self.editor().set_text(&text);
    }

    /// Replace `range` with `text`; the cursor goes after it, and any
    /// marked text is forgotten.
    pub fn replace(&self, range: EditRange, text: String) {
        let mut e = self.editor();
        let range = bytes(&e, range);
        e.replace(range, &text);
    }

    /// Delete the grapheme cluster before the cursor, or the selection.
    pub fn delete_backward(&self) {
        self.editor().delete_backward();
    }

    // Selection and marked text

    pub fn selection(&self) -> EditRange {
        let e = self.editor();
        units(&e, e.selection())
    }

    /// Where the cursor is: the selection's end, and while nothing is
    /// selected, which of that offset's places.
    pub fn caret(&self) -> EditPlace {
        let e = self.editor();
        edit_place(&e, e.caret())
    }

    /// Put the cursor at `at`, selecting nothing.
    pub fn set_caret(&self, at: EditPlace) {
        let mut e = self.editor();
        let at = place(&e, at);
        e.set_caret(at);
    }

    /// The cursor's side: which way typing will run, and whether the
    /// writer has a choice here.
    pub fn caret_side(&self) -> EditSide {
        let side = self.editor().caret_side();
        EditSide {
            right_to_left: side.direction == Direction::RightToLeft,
            choice: side.choice,
            held: side.held,
        }
    }

    /// Puts the cursor on the other side of where it is, without moving
    /// it on the page, and holds it there: what's typed stays on that
    /// side until the cursor's moved. At the right of Hebrew that ends an
    /// English line, that's between "before the Hebrew's first letter"
    /// and "after everything". `false` where there's one side.
    pub fn flip_side(&self) -> bool {
        self.editor().flip_side()
    }

    /// The cursor's just been put somewhere by a touch, and the keyboard
    /// types text that runs this way: where two places share the spot
    /// (the right of Hebrew that ends an English line is both "before the
    /// Hebrew" and "after it"), it takes the one that runs the keyboard's
    /// way. It doesn't move on the page. Says whether it changed.
    pub fn settle(&self, right_to_left: bool) -> bool {
        let direction = if right_to_left { Direction::RightToLeft } else { Direction::LeftToRight };
        self.editor().settle(direction)
    }

    /// The keyboard now types text that runs this way: the cursor goes
    /// to the side that runs with it, if it has one and isn't held. Says
    /// whether it moved.
    pub fn face(&self, right_to_left: bool) -> bool {
        let direction = if right_to_left { Direction::RightToLeft } else { Direction::LeftToRight };
        self.editor().face(direction)
    }

    /// The rectangles of the stretch that typing is being kept in, to
    /// show the writer: the one the cursor's in, while they hold its side
    /// or the cursor stays put. English typed into Hebrew this way is in
    /// the Hebrew. Empty when typing goes where its script takes it.
    pub fn kept_in_rects(&self) -> Vec<EditRect> {
        let e = self.editor();
        let Some(isolate) = e.kept_in() else {
            return Vec::new();
        };
        let range = Range { start: isolate.range.start, end: isolate.range.end };
        e.selection_rects(range).into_iter().map(rect).collect()
    }

    /// Whether the cursor stays where the writer put it at the edge of
    /// text that runs against what's round it. Off (as an editor starts),
    /// it's as other editors are: English typed at the end of a Hebrew
    /// phrase leaves the phrase, and a change of keyboard turns the
    /// cursor. On, everything typed goes to the cursor's side, and only
    /// the writer takes it to the other (`flip_side`, an arrow, a touch).
    pub fn set_stays_put(&self, on: bool) {
        self.editor().set_stays_put(on);
    }

    pub fn stays_put(&self) -> bool {
        self.editor().stays_put()
    }

    /// Select `range`, widened to whole grapheme clusters. The cursor is
    /// downstream; `set_caret` says otherwise.
    pub fn set_selection(&self, range: EditRange) {
        let mut e = self.editor();
        let range = bytes(&e, range);
        e.set_selection(range);
    }

    pub fn marked(&self) -> Option<EditRange> {
        let e = self.editor();
        e.marked().map(|m| units(&e, m))
    }

    /// What an input method that composes is in the middle of: `text`
    /// replaces the marked text (or the selection, if none), is marked, and
    /// `selected` (within `text`) is selected.
    pub fn set_marked_text(&self, text: String, selected: EditRange) {
        let selected = Range { start: byte_in(&text, selected.start), end: byte_in(&text, selected.end) };
        self.editor().set_marked_text(&text, selected);
    }

    /// Keep the marked text as it is, unmarked.
    pub fn unmark_text(&self) {
        self.editor().unmark_text();
    }

    // Moving

    /// The grapheme boundary `count` clusters away from `offset` (negative
    /// is back), clamped to the text.
    pub fn offset_by_clusters(&self, offset: u32, count: i32) -> u32 {
        let e = self.editor();
        e.to_utf16(e.offset_by_clusters(e.from_utf16(offset as usize), count as isize)) as u32
    }

    /// The `edge` of a `unit` `count` away from `offset` (negative is
    /// back), stopping at the text's ends: the end of the word ahead is
    /// `(Word, End, 1)`, the start of the word behind `(Word, Start, -1)`.
    pub fn offset_by_units(&self, offset: u32, unit: EditUnit, edge: EditEdge, count: i32) -> u32 {
        let e = self.editor();
        let at = e.offset_by_units(e.from_utf16(offset as usize), self::unit(unit), self::edge(edge), count as isize);
        e.to_utf16(at) as u32
    }

    /// The `unit` holding `offset`: the word under a double tap, say.
    /// `None` between units (on a space between words) and at the end.
    ///
    /// A word stops where the text changes direction: English and Hebrew
    /// typed with no space between are one word to Unicode, and two
    /// here. The platform moves a touch to a word's nearer end, and the
    /// place between the two has to be one a touch can reach.
    pub fn unit_range_at(&self, offset: u32, unit: EditUnit) -> Option<EditRange> {
        let e = self.editor();
        let at = e.from_utf16(offset as usize);
        let mut range = e.unit_range_at(at, self::unit(unit))?;
        if unit == EditUnit::Word {
            for isolate in e.isolates() {
                for edge in [isolate.range.start, isolate.range.end] {
                    if range.start < edge && edge <= at {
                        range.start = edge;
                    }
                    if at < edge && edge < range.end {
                        range.end = edge;
                    }
                }
            }
        }
        Some(units(&e, range))
    }

    /// The place `lines` lines up (negative) or down from `at`, nearest
    /// `goal_x` (or the cursor's own x). `None` past the first or last line.
    pub fn place_by_lines(&self, at: EditPlace, lines: i32, goal_x: Option<f64>) -> Option<EditPlace> {
        let e = self.editor();
        e.place_by_lines(place(&e, at), lines as isize, goal_x.map(sp)).map(|p| edit_place(&e, p))
    }

    /// The place beside `at` on the page, to its right or its left: what
    /// an arrow key moves to, whichever way the text there runs. Off a
    /// line's end it's the next line or the one before, as the paragraph
    /// reads. `None` past the text's ends.
    ///
    /// Where the text changes direction, a step can keep the cursor
    /// where it is on the page and change which text it's with.
    pub fn place_beside(&self, at: EditPlace, right: bool) -> Option<EditPlace> {
        let e = self.editor();
        e.place_beside(place(&e, at), right).map(|p| edit_place(&e, p))
    }

    // Geometry

    /// The cursor at `at`: a thin rectangle the line's height.
    pub fn caret_rect(&self, at: EditPlace) -> EditRect {
        let e = self.editor();
        let r = rect(e.caret_rect(place(&e, at)));
        EditRect { x: r.x - 1.0, width: 2.0, ..r }
    }

    /// The place under (`x`, `y`): the caret stop nearest it on the line at
    /// that height. Past the end of a line broken with no space, that's the
    /// upstream place of the offset the next line starts with.
    pub fn closest_place(&self, x: f64, y: f64) -> EditPlace {
        let e = self.editor();
        edit_place(&e, e.closest_place(sp(x), sp(y)))
    }

    /// The rectangles covering `range`, one per line it touches. A range
    /// that ends where a line does stays on that line.
    pub fn selection_rects(&self, range: EditRange) -> Vec<EditRect> {
        let e = self.editor();
        e.selection_rects(bytes(&e, range)).into_iter().map(rect).collect()
    }

    // Finding

    /// Look for `term` in the text as search does: case and accents
    /// don't matter, nor Hebrew's vowel points and accents unless `term`
    /// has them. Selects the first match from the selection on (round to
    /// the start if need be) and says which it is. A blank term stops
    /// looking; the same term again changes nothing.
    pub fn set_find(&self, term: String) -> Option<u32> {
        self.editor().set_find(&term).map(|i| i as u32)
    }

    /// What's being looked for, if anything.
    pub fn find_term(&self) -> Option<String> {
        self.editor().find_term().map(str::to_string)
    }

    /// Where the term being looked for is, in order: kept up with the
    /// text as it changes. Empty when nothing's being looked for.
    pub fn found(&self) -> Vec<EditRange> {
        let mut e = self.editor();
        let found = e.found();
        found.into_iter().map(|r| units(&e, r)).collect()
    }

    /// Which match is selected, if one is.
    pub fn found_current(&self) -> Option<u32> {
        self.editor().found_current().map(|i| i as u32)
    }

    /// Select the next match after the selection, or the one before it,
    /// round from the end to the start; `None` when there are none.
    pub fn find_step(&self, forward: bool) -> Option<u32> {
        self.editor().find_step(forward).map(|i| i as u32)
    }

    // Drawing and layout

    pub fn lines(&self) -> Vec<EditLine> {
        use calamus::inline::Face;
        let e = self.editor();
        let all = e.display().spans();
        e.lines()
            .iter()
            .map(|l| {
                // The spans on this line, each once.
                let mut on: Vec<usize> = Vec::new();
                let glyph_spans = l
                    .styles
                    .iter()
                    .map(|g| match g.span {
                        Some(k) => {
                            let i = on.iter().position(|&o| o == k).unwrap_or_else(|| {
                                on.push(k);
                                on.len() - 1
                            });
                            i as i32
                        }
                        None => -1,
                    })
                    .collect();
                EditLine {
                    top: pt(l.top),
                    height: pt(l.height),
                    baseline: pt(l.baseline),
                    glyph_ids: l.glyphs.iter().map(|g| g.id).collect(),
                    glyph_x: l.glyphs.iter().map(|g| pt(g.x)).collect(),
                    glyph_y: l.glyphs.iter().map(|g| pt(g.y)).collect(),
                    glyph_fonts: l.glyphs.iter().map(|g| g.font as u32).collect(),
                    size: pt(l.size),
                    glyph_advances: l.glyphs.iter().map(|g| pt(g.advance)).collect(),
                    glyph_styles: l
                        .styles
                        .iter()
                        .map(|g| {
                            let face = match g.face {
                                Face::Regular => 0,
                                Face::Bold => GLYPH_BOLD,
                                Face::Italic => GLYPH_ITALIC,
                                Face::BoldItalic => GLYPH_BOLD | GLYPH_ITALIC,
                            };
                            face | if g.synthetic { GLYPH_SYNTHETIC } else { 0 }
                                | if g.marker { GLYPH_MARKER } else { 0 }
                                | if g.link { GLYPH_LINK } else { 0 }
                                | if g.script != calamus::inline::Script::Base { GLYPH_SCRIPT } else { 0 }
                        })
                        .collect(),
                    glyph_spans,
                    spans: on
                        .iter()
                        .map(|&k| units(&e, Range { start: all[k].range.start, end: all[k].range.end }))
                        .collect(),
                }
            })
            .collect()
    }

    // Markdown's inline marks

    /// The fonts for bold, italic and both. Any left out is drawn from
    /// the regular font (see `GLYPH_SYNTHETIC`).
    pub fn set_faces(
        &self,
        bold: Option<Arc<EditorFont>>,
        italic: Option<Arc<EditorFont>>,
        bold_italic: Option<Arc<EditorFont>>,
    ) {
        self.editor().set_faces(calamus::display::Faces {
            bold: bold.map(|f| f.font.clone()),
            italic: italic.map(|f| f.font.clone()),
            bold_italic: bold_italic.map(|f| f.font.clone()),
        });
    }

    /// The url of the link at UTF-16 offset `at`, if it's in one.
    pub fn link_at(&self, at: u32) -> Option<String> {
        let e = self.editor();
        let b = e.from_utf16(at as usize);
        e.link_at(b)
    }

    /// Put `mark` on the selection, or take it off if the selection is
    /// already inside one: ⌘B, ⌘I, ⌘K.
    pub fn toggle_mark(&self, mark: EditMark) {
        self.editor().toggle_mark(match mark {
            EditMark::Strong => calamus::inline::Mark::Strong,
            EditMark::Emphasis => calamus::inline::Mark::Emphasis,
            EditMark::Link => calamus::inline::Mark::Link,
            EditMark::Superscript => calamus::inline::Mark::Superscript,
            EditMark::Subscript => calamus::inline::Mark::Subscript,
        });
    }

    /// The lines' heights added up, in points.
    pub fn height(&self) -> f64 {
        pt(self.editor().height())
    }

    /// Set the text again `width` points wide.
    pub fn set_width(&self, width: f64) {
        self.editor().set_width(sp(width));
    }

    /// How every paragraph's lines sit across the width. The host keeps
    /// it; it isn't part of the text.
    pub fn set_align(&self, align: EditAlign) {
        self.editor().set_align(align.into());
    }

    pub fn align(&self) -> EditAlign {
        self.editor().align().into()
    }

    /// How each kind of paragraph is set. The host keeps it.
    pub fn set_preset(&self, preset: EditPreset) {
        self.editor().set_preset(preset.into());
    }

    /// Whether Markdown's markers (`**`, `[`, `](url)`) take no room: for
    /// print, where they aren't drawn and the words they mark close up.
    pub fn set_markers_hidden(&self, hidden: bool) {
        self.editor().set_markers_hidden(hidden);
    }

    /// Room the host draws in, for paragraphs: each at least `height`
    /// points tall, the extra below its lines. Replaces what was given.
    pub fn set_room(&self, room: Vec<EditRoom>) {
        let mut e = self.editor();
        let room: Vec<(usize, i64)> = room.iter().map(|r| (e.from_utf16(r.start as usize), sp(r.height))).collect();
        e.set_room(&room);
    }

    /// When the paragraph being written is set again in full. The host
    /// keeps it.
    pub fn set_retypeset(&self, retypeset: EditRetypeset) {
        self.editor().set_retypeset(retypeset.into());
    }

    /// Whether the paragraph being written is waiting to be set in full.
    pub fn is_holding(&self) -> bool {
        self.editor().is_holding()
    }

    /// Set the paragraph being written in full now (after a pause).
    pub fn retypeset_now(&self) {
        self.editor().retypeset_now();
    }

    // Ink: marks on the text

    /// Puts a finished stroke on the text, bound to what it marks (the
    /// words it circles, underlines or strikes, the lines a bar beside them
    /// covers) or else the paragraph it was drawn on. It follows what it's
    /// bound to through edits and reflow, and hides while its text is
    /// deleted. Returns its id, or nothing for a stroke with no points.
    pub fn add_stroke(&self, points: Vec<InkPoint>, width: f64, color: u32) -> Option<u64> {
        let points = points
            .into_iter()
            .map(|p| calamus::ink::InkPoint { x: p.x * PT as f64, y: p.y * PT as f64, pressure: p.pressure, time: p.time })
            .collect();
        self.editor().add_stroke(calamus::ink::Stroke { points, width: width * PT as f64, color })
    }

    /// Every stroke whose text is there, where it is now, oldest first (so
    /// draw them in order and the newest is on top). An underline whose
    /// words wrap comes as a piece per line, each with the stroke's id.
    pub fn strokes(&self) -> Vec<InkStroke> {
        self.editor()
            .strokes()
            .into_iter()
            .map(|d| InkStroke {
                id: d.id,
                points: d
                    .stroke
                    .points
                    .iter()
                    .map(|p| InkPoint { x: p.x / PT as f64, y: p.y / PT as f64, pressure: p.pressure, time: p.time })
                    .collect(),
                width: d.stroke.width / PT as f64,
                color: d.stroke.color,
                binding: match d.binding {
                    calamus::ink::Binding::Paragraph => InkBinding::Paragraph,
                    calamus::ink::Binding::Words => InkBinding::Words,
                    calamus::ink::Binding::Lines => InkBinding::Lines,
                },
                shape: match d.shape {
                    calamus::ink::Shape::Free => InkShape::Free,
                    calamus::ink::Shape::Circle => InkShape::Circle,
                    calamus::ink::Shape::Underline => InkShape::Underline,
                    calamus::ink::Shape::Strike => InkShape::Strike,
                    calamus::ink::Shape::Bar => InkShape::Bar,
                },
                confidence: d.confidence,
            })
            .collect()
    }

    /// Takes a stroke off the text; `false` if there's none with `id`.
    pub fn remove_stroke(&self, id: u64) -> bool {
        self.editor().remove_stroke(id)
    }

    // Undo: one history for typing and ink

    /// Takes back the writer's latest step (a run of typing, a stroke, an
    /// eraser's pass). Whether there was one.
    pub fn undo(&self) -> bool {
        self.editor().undo()
    }

    /// Puts back what `undo` last took back. Whether there was anything.
    pub fn redo(&self) -> bool {
        self.editor().redo()
    }

    pub fn can_undo(&self) -> bool {
        self.editor().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.editor().can_redo()
    }

    /// What the next undo takes back: "text.type", "text.delete",
    /// "text.edit", "ink.stroke", "ink.erase" or "ink.paste".
    pub fn undo_code(&self) -> Option<String> {
        self.editor().undo_code()
    }

    /// Everything until `end_step` is one undo (an eraser's pass, a paste
    /// of several strokes), named by `code` as `undo_code` says.
    pub fn begin_step(&self, code: String) {
        self.editor().begin_step(&code);
    }

    /// Ends the step `begin_step` started, or with none, the run of typing
    /// open (at a pause, or when the text loses the keyboard).
    pub fn end_step(&self) {
        self.editor().end_step();
    }

    /// The strokes as bytes, in the format kept beside the history before
    /// the history held them: for a build that still reads it there.
    /// `set_ink` reads it into a history with no strokes of its own.
    pub fn ink(&self) -> Vec<u8> {
        self.editor().ink()
    }

    /// Replaces the strokes with those in `bytes` (from `ink`). `false`,
    /// and no change, if the bytes aren't strokes.
    pub fn set_ink(&self, bytes: Vec<u8>) -> bool {
        self.editor().set_ink(&bytes)
    }
}
