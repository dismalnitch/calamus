//! buffer
//!
//! The text being edited: the content of a currens [`Doc`], so a rope to
//! read, and a history that keeps what the rope can't say. Positions are UTF-8 byte
//! offsets, as for `str`, and must fall on `char` boundaries; one that
//! doesn't is a [`BufferError`], not a panic.
//!
//! What the history keeps for now is the text's isolates: the stretches
//! set in a direction of their own (see [`Buffer::isolates`]). They're
//! markers in the history, not characters, so nothing here that reads or
//! counts the text sees them.
use std::{fmt, range::Range};

use currens::Doc;
use currens::text::{Action, Changes, Held, ListId, MapId, TextError, TextRef, Value};
pub use currens::text::Anchor;
pub use currens::text::{Direction, Isolate, IsolateId, Kind, Paragraph, Section, SectionId};
use meitar::Rope;
pub use meitar::{Edge, Unit};

use crate::units::{Heading, Offset};

/// Where the strokes are kept in the document's root map.
const INK: &str = "ink";
/// Where objects set as blocks are kept in the document's root map.
const EMBEDS: &str = "embeds";

/// What a step is, by the code it's named with (currens#84): what an undo
/// menu would say it takes back.
pub mod step {
    /// Setting the text up (opening it, bringing it to text changed
    /// elsewhere): not the writer's, so never undone.
    pub const SETUP: &str = "calamus.setup";
    /// Typing: a run of it is one step.
    pub const TYPE: &str = "text.type";
    /// Deleting backward: a run of it is one step.
    pub const DELETE: &str = "text.delete";
    /// Any other edit to the text (a paste, a kind, a move).
    pub const EDIT: &str = "text.edit";
    /// A stroke drawn.
    pub const STROKE: &str = "ink.stroke";
    /// Strokes taken off or cut (an eraser's pass, Delete on picked ink).
    pub const ERASE: &str = "ink.erase";
    /// Strokes pasted.
    pub const PASTE: &str = "ink.paste";
    /// Strokes moved or resized.
    pub const MOVE: &str = "ink.move";
}

pub struct Buffer {
    /// The history. Its content is the text.
    doc: Doc,
    /// What the text reads as before anything's written: a document has no
    /// content until then.
    empty: Rope,
    /// The step open now, if any: what it is, and whether more of the same
    /// may join it (typing does; most things are a step each).
    step: Option<Open>,
    /// The host is holding a step open ([`Buffer::hold`]): what's done
    /// meanwhile joins it, whatever it is.
    held: bool,
    /// The set strokes are pinned in, once there is one.
    ink: Option<ListId>,
}

/// The step being made.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Open {
    code: String,
    joins: bool,
}

/// A view into the buffer: a rope of its own that shares the buffer's
/// chunks, so taking one is cheap.
pub struct Slice {
    pub text: Rope,
}

impl Slice {
    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BufferError {
    /// `at` is past the end of the buffer.
    OutOfBounds { at: usize, len: usize },
    /// `at..end` runs past the end of the buffer (or overflows).
    RangeOutOfBounds { at: usize, end: usize, len: usize },
    /// `at` falls inside a `char`'s UTF-8 encoding.
    NotCharBoundary { at: usize },
    /// There's no such isolate, or it doesn't reach where it was asked
    /// to.
    NoSuchIsolate,
    /// The range takes part of an isolate and not the rest.
    CrossesIsolate,
    /// There's no such section now: unmarked, or its first character
    /// deleted.
    NoSuchSection,
    /// The paragraph has no line break before it to carry a kind: it's
    /// the text before the first one.
    NoBreak,
    /// Bytes from another replica that aren't a message of currens's.
    NotAMessage,
}

impl fmt::Display for BufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BufferError::OutOfBounds { at, len } => {
                write!(f, "byte {at} out of bounds for buffer of {len} bytes")
            }
            BufferError::RangeOutOfBounds { at, end, len } => {
                write!(
                    f,
                    "range {at}..{end} out of bounds for buffer of {len} bytes"
                )
            }
            BufferError::NotCharBoundary { at } => {
                write!(f, "byte {at} is not a char boundary")
            }
            BufferError::NoSuchIsolate => write!(f, "no such isolate there"),
            BufferError::CrossesIsolate => write!(f, "the range takes part of an isolate"),
            BufferError::NoSuchSection => write!(f, "no such section"),
            BufferError::NoBreak => write!(f, "the paragraph has no line break before it"),
            BufferError::NotAMessage => write!(f, "not a message from another replica"),
        }
    }
}

impl std::error::Error for BufferError {}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Buffer {
    /// An empty buffer. Its history is written as one writer's, named
    /// "calamus": right for text no one else edits. Text shared between
    /// replicas needs [`Buffer::with_writer`].
    pub fn new() -> Self {
        Self::with_writer("calamus")
    }

    /// An empty buffer edited by `writer`: a name no other replica of the
    /// same text uses (a user on a device, say).
    pub fn with_writer(writer: &str) -> Self {
        Self::over(Doc::new(writer))
    }

    /// The buffer a history holds: its text, and everything the history
    /// keeps beside it, edited from now on by `writer`. `None` if the
    /// bytes aren't a history ([`Buffer::history`] wrote).
    pub fn open(writer: &str, history: &[u8]) -> Option<Self> {
        Doc::open(writer, history).ok().map(Self::over)
    }

    /// The buffer's whole history, to keep: the text, every edit that
    /// made it, and its isolates. [`Buffer::open`] reads it back.
    pub fn history(&mut self) -> Vec<u8> {
        let mut file = Vec::new();
        self.doc.save(&mut file);
        file
    }

    /// A place in the text that stays put through every edit, move, merge
    /// and undo (currens's anchor): between the characters either side of
    /// byte `at`, wherever they go. Let it go with [`Buffer::release`].
    pub fn anchor(&mut self, at: usize) -> Option<Anchor> {
        self.doc.content_mut().anchor(at).ok()
    }

    /// Where `anchor` is now, in bytes; `None` while the characters either
    /// side of it are both deleted (an undo can bring them back).
    pub fn position(&self, anchor: &Anchor) -> Option<usize> {
        match self.content() {
            Some(c) => c.position(anchor),
            // Nothing's written: there's only the start.
            None => Some(0),
        }
    }

    pub fn release(&mut self, anchor: Anchor) {
        self.doc.content_mut().release(anchor);
    }

    /// The document's content: `None` until something's written.
    fn content(&self) -> Option<TextRef<'_>> {
        self.doc.content()
    }

    /// The text, to read.
    fn rope(&self) -> &Rope {
        self.content().map_or(&self.empty, |c| c.rope())
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.rope().len()
    }

    pub fn is_empty(&self) -> bool {
        self.rope().is_empty()
    }

    pub fn prev_grapheme_boundary(&self, offset: usize) -> Option<Offset> {
        let position: Option<usize> = self.rope().prev_grapheme_boundary(offset);
        {
            let position = position?;
            Some(Offset {
                offset: position,
                heading: Heading::East,
            })
        }
    }

    pub fn next_grapheme_boundary(&self, offset: usize) -> Option<Offset> {
        let position: Option<usize> = self.rope().next_grapheme_boundary(offset);
        {
            let position = position?;
            Some(Offset {
                offset: position,
                heading: Heading::East,
            })
        }
    }

    /// The first `edge` of a `unit` after byte `at`: where the next word
    /// starts, say. `None` if there's none before the end.
    ///
    /// "After" is a higher offset; which way that is on the page is the
    /// layout's business. Words and sentences are found by scanning near
    /// `at`; so are paragraphs and sections, as the rope counts nothing.
    pub fn next_boundary(&self, at: usize, unit: Unit, edge: Edge) -> Result<Option<usize>, BufferError> {
        self.check_offset(at)?;
        Ok(self.rope().next_boundary(at, unit, edge))
    }

    /// The last `edge` of a `unit` before byte `at`: where the word the
    /// cursor is in (or the one before) starts, say.
    pub fn prev_boundary(&self, at: usize, unit: Unit, edge: Edge) -> Result<Option<usize>, BufferError> {
        self.check_offset(at)?;
        Ok(self.rope().prev_boundary(at, unit, edge))
    }

    /// The `unit` holding byte `at`, start to just past its end; `None`
    /// between units (on a space between words, say) and at the end.
    ///
    /// The rope's `unit_at` finds units by number, which needs a measure
    /// that counts them; this one counts nothing, so this goes by
    /// neighbours: the last start at or before `at`, then the end after it.
    pub fn unit_range_at(&self, at: usize, unit: Unit) -> Result<Option<Range<usize>>, BufferError> {
        self.check_offset(at)?;
        if at == self.len() {
            return Ok(None);
        }
        let next_char = self.rope().char_to_offset(self.rope().offset_to_char(at) + 1);
        let Some(start) = self.rope().prev_boundary(next_char, unit, Edge::Start) else {
            return Ok(None);
        };
        Ok(self
            .rope()
            .next_boundary(start, unit, Edge::End)
            .filter(|&end| end > at)
            .map(|end| Range { start, end }))
    }

    /// Replaces the bytes in `range` with `text`. Returns the number of
    /// bytes added.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Result<usize, BufferError> {
        self.ensure_step();
        let len = self.len();
        if range.start > range.end || range.end > len {
            return Err(BufferError::RangeOutOfBounds {
                at: range.start,
                end: range.end,
                len,
            });
        }
        self.check_boundary(range.start)?;
        self.check_boundary(range.end)?;
        let _ = self
            .doc.content_mut()
            .replace(range.start..range.end, text)
            .expect("the range was checked");
        Ok(text.len())
    }

    /// Inserts `text` at byte `at`. Returns the number of bytes added.
    pub fn insert(&mut self, at: usize, text: &str) -> Result<usize, BufferError> {
        self.ensure_step();
        let len = self.len();
        if at > len {
            return Err(BufferError::OutOfBounds { at, len });
        }
        self.check_boundary(at)?;
        let _ = self.doc.content_mut().insert(at, text).expect("the offset was checked");
        Ok(text.len())
    }

    /// Reads `len` bytes starting at byte `at`.
    pub fn read(&self, at: usize, len: usize) -> Result<Slice, BufferError> {
        let buf_len = self.len();
        let end = at.saturating_add(len);
        if end > buf_len {
            return Err(BufferError::RangeOutOfBounds {
                at,
                end,
                len: buf_len,
            });
        }
        self.check_boundary(at)?;
        self.check_boundary(end)?;
        Ok(Slice {
            text: self.rope().slice(at..end),
        })
    }

    /// Makes the text what `text` is, changed somewhere that isn't this
    /// buffer. What's the same keeps its place in the history, so its
    /// isolates; the rest is edits like any other.
    pub fn reconcile(&mut self, text: &str) {
        self.ensure_step();
        let _ = self.doc.content_mut().reconcile(text);
    }

    /// The stretches set in a direction of their own, in order of where
    /// they start, each before the ones nested in it.
    pub fn isolates(&self) -> Vec<Isolate> {
        self.content().map_or_else(Vec::new, |c| c.isolates())
    }

    /// Makes the text in `range` an isolate set in `direction`; on an
    /// isolate's own range, sets its direction.
    pub fn mark_isolate(&mut self, range: Range<usize>, direction: Direction) -> Result<IsolateId, BufferError> {
        self.ensure_step();
        self.check_range(&range)?;
        match self.doc.content_mut().mark_isolate(range.start..range.end, direction) {
            Ok((id, _)) => Ok(id),
            Err(TextError::CrossesIsolate) => Err(BufferError::CrossesIsolate),
            Err(_) => Err(BufferError::RangeOutOfBounds { at: range.start, end: range.end, len: self.len() }),
        }
    }

    /// Makes isolate `id` no isolate: its text stays.
    pub fn remove_isolate(&mut self, id: IsolateId) -> Result<(), BufferError> {
        self.ensure_step();
        self.doc.content_mut().remove_isolate(id).map(|_| ()).map_err(|_| BufferError::NoSuchIsolate)
    }

    /// Inserts `text` at byte `at`, inside isolate `id`: at its very start
    /// or end, where [`Buffer::insert`] would put it outside. Returns the
    /// number of bytes added.
    pub fn insert_in(&mut self, at: usize, text: &str, id: IsolateId) -> Result<usize, BufferError> {
        self.ensure_step();
        self.check_offset(at)?;
        self.doc.content_mut().insert_in(at, text, id).map(|_| text.len()).map_err(|_| BufferError::NoSuchIsolate)
    }

    /// Every paragraph, in order, with what it is. A paragraph's kind is
    /// a mark on the line break that starts it, so the text before the
    /// first break is always plain.
    pub fn paragraphs(&self) -> Vec<Paragraph> {
        // Before anything's written there's still a paragraph to write in.
        let first = || vec![Paragraph { starts: None, range: 0..0, kind: Kind::Text, id: None }];
        self.content().map_or_else(first, |c| c.paragraphs())
    }

    /// What the paragraph a cursor at byte `at` is in is.
    pub fn kind_at(&self, at: usize) -> Kind {
        self.content().map_or(Kind::Text, |c| c.kind_at(at))
    }

    /// Makes the paragraph a cursor at byte `at` is in a `kind`.
    pub fn set_kind(&mut self, at: usize, kind: Kind) -> Result<(), BufferError> {
        self.ensure_step();
        self.check_offset(at)?;
        self.doc.content_mut().set_kind(at, kind).map(|_| ()).map_err(|_| BufferError::NoBreak)
    }

    /// The sections the text shows, in order: each a mark on the
    /// character that starts it, with a level (1 the outermost).
    pub fn sections(&self) -> Vec<Section> {
        self.content().map_or_else(Vec::new, |c| c.sections())
    }

    /// Makes the character at byte `at` start a section at `level` (0: no
    /// section). Its id is the same through every edit, move and merge.
    pub fn mark_section(&mut self, at: usize, level: u8) -> Result<SectionId, BufferError> {
        self.ensure_step();
        let len = self.len();
        if at >= len {
            return Err(BufferError::OutOfBounds { at, len });
        }
        self.check_boundary(at)?;
        self.doc.content_mut().mark_section(at, level).map(|(id, _)| id).map_err(|_| BufferError::OutOfBounds { at, len })
    }

    /// Where section `id` runs: from its first character to the next
    /// section at its level or above, or the end.
    pub fn section_range(&self, id: SectionId) -> Option<Range<usize>> {
        self.content()?.section_range(id).map(|r| Range { start: r.start, end: r.end })
    }

    /// Moves section `id`, subsections and all, to byte `to` (an offset
    /// before the move). To inside itself, or where it is, does nothing.
    pub fn move_section(&mut self, id: SectionId, to: usize) -> Result<(), BufferError> {
        let range = self.section_range(id).ok_or(BufferError::NoSuchSection)?;
        self.move_text(range, to)
    }

    /// Moves the text in `range` to byte `to` (an offset before the
    /// move): the same characters somewhere else, so sections and
    /// isolates in them go along.
    pub fn move_text(&mut self, range: Range<usize>, to: usize) -> Result<(), BufferError> {
        self.ensure_step();
        self.check_range(&range)?;
        self.check_offset(to)?;
        self.doc.content_mut()
            .move_text(range.start..range.end, to)
            .map(|_| ())
            .map_err(|_| BufferError::RangeOutOfBounds { at: range.start, end: range.end, len: self.len() })
    }

    /// [`Buffer::open`], to keep by appending to its file
    /// ([`Buffer::append`]): the buffer, and how many of the history's
    /// bytes are good. A save cut off by a crash leaves bytes after them
    /// that opening never reads past: cut the file back to them before
    /// appending, or what's appended is lost.
    pub fn open_to_append(writer: &str, history: &[u8]) -> Option<(Self, usize)> {
        Doc::open_to_append(writer, history).ok().map(|(t, good)| (Self::over(t), good))
    }

    /// What to append to the file the buffer was opened from, or last kept
    /// in: its history since, and with `snapshot` the text as it is now
    /// (see currens's `Doc::append`). Without a snapshot it costs only what
    /// changed; take one now and then, such as when the text is closed, so
    /// opening stays quick. A buffer with no file yet gives a whole one.
    pub fn append(&mut self, snapshot: bool) -> Vec<u8> {
        self.doc.append(snapshot)
    }

    // Another replica's edits

    /// What this replica has, for another replica to answer with what it
    /// lacks.
    pub fn hello(&self) -> Vec<u8> {
        self.doc.hello()
    }

    /// Takes a message from another replica (a hello, or edits): what to
    /// send back, and what changed here. Their edits come in as they are,
    /// beside any step open here, which stays open: they're never part
    /// of the writer's steps, so never undone here.
    pub fn receive(&mut self, message: &[u8]) -> Result<(Vec<Vec<u8>>, Changes), BufferError> {
        let got = self.doc.receive(message).map_err(|_| BufferError::NotAMessage)?;
        if self.ink.is_none() {
            self.ink = self.find_ink();
        }
        Ok((got.reply, got.changes))
    }

    fn over(doc: Doc) -> Self {
        let mut b = Self { doc, empty: Rope::new(), step: None, held: false, ink: None };
        b.ink = b.find_ink();
        b
    }

    // Steps: what one undo takes back

    /// Starts a step that's a `code` ([`step`]): the edits from here are
    /// undone together. The step open ends first, unless this is more of
    /// the same and both say they `join` (typing, letter by letter), or the
    /// host is holding one.
    pub fn begin(&mut self, code: &str, join: bool) {
        if self.held {
            return;
        }
        if let Some(open) = &self.step {
            if open.joins && join && open.code == code {
                return;
            }
            self.end();
        }
        self.doc.begin_group_named(Action::new(code));
        self.step = Some(Open { code: code.to_string(), joins: join });
    }

    /// The code of the step open now, if any.
    pub fn open_code(&self) -> Option<&str> {
        self.step.as_ref().map(|o| o.code.as_str())
    }

    /// Ends the step open, unless the host is holding it.
    pub fn end(&mut self) {
        if self.held {
            return;
        }
        if self.step.take().is_some() {
            let _ = self.doc.end_group();
        }
    }

    /// The host starts a step of its own (an eraser's whole pass, a paste
    /// of many strokes): everything until [`Buffer::let_go`] is one step.
    pub fn hold(&mut self, code: &str) {
        self.let_go();
        self.end();
        self.begin(code, false);
        self.held = true;
    }

    /// Ends the step the host held.
    pub fn let_go(&mut self) {
        if self.held {
            self.held = false;
            self.end();
        }
    }

    /// An edit with no step said for it gets one of its own.
    fn ensure_step(&mut self) {
        if self.step.is_none() {
            self.begin(step::EDIT, false);
        }
    }

    /// Whether there's a step of the writer's to undo: never setting the
    /// text up, which isn't theirs to take back.
    pub fn can_undo(&self) -> bool {
        match &self.step {
            Some(open) => open.code != step::SETUP,
            None => self.doc.undo_action().is_some_and(|a| a.code != step::SETUP),
        }
    }

    pub fn can_redo(&self) -> bool {
        self.step.is_none() && self.doc.redo_action().is_some()
    }

    /// What the next undo would take back, by its code ([`step`]).
    pub fn undo_code(&self) -> Option<String> {
        match &self.step {
            Some(open) => Some(open.code.clone()),
            None => self.doc.undo_action().map(|a| a.code),
        }
        .filter(|c| c != step::SETUP)
    }

    /// Undoes the writer's latest step: what changed, or `None`.
    pub fn undo(&mut self) -> Option<Changes> {
        self.let_go();
        if !self.can_undo() {
            return None;
        }
        self.end();
        let changes = self.doc.undo();
        self.ink = self.find_ink();
        changes
    }

    /// Redoes what [`Buffer::undo`] last took back, if nothing's been done
    /// since.
    pub fn redo(&mut self) -> Option<Changes> {
        self.let_go();
        self.end();
        let changes = self.doc.redo();
        self.ink = self.find_ink();
        changes
    }

    // Ink: strokes pinned to the text (currens#6)

    fn find_ink(&self) -> Option<ListId> {
        match self.doc.get(MapId::ROOT, INK) {
            Some(Held::List(list)) => Some(list),
            _ => None,
        }
    }

    /// The set strokes go in, made if there's none yet.
    pub fn ink_set(&mut self) -> ListId {
        if let Some(list) = self.find_ink() {
            self.ink = Some(list);
            return list;
        }
        self.ensure_step();
        let (list, _) = self.doc.set_list(MapId::ROOT, INK).expect("the root is a map");
        self.ink = Some(list);
        list
    }

    /// Every stroke, oldest first: its id, and where it's pinned: `None`
    /// for one on no text (drawn where there was none), `Some(None)` while
    /// its text is deleted.
    pub fn strokes(&self) -> Vec<(MapId, Option<Option<Range<usize>>>)> {
        let Some(set) = self.ink else { return Vec::new() };
        let pinned: std::collections::HashMap<MapId, Option<Range<usize>>> = self
            .content()
            .and_then(|c| c.pins(set))
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.id, p.span.map(|r| Range { start: r.start, end: r.end })))
            .collect();
        self.doc
            .list(set)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(_, held)| match held {
                Held::Map(id) => Some((id, pinned.get(&id).cloned())),
                _ => None,
            })
            .collect()
    }

    /// Pins a stroke to `span` (not empty), with its `fields`.
    pub fn pin(&mut self, span: Range<usize>, fields: Vec<(&str, Value)>) -> Option<MapId> {
        let set = self.ink_set();
        self.ensure_step();
        self.doc.content_mut().pin(set, span.start..span.end, fields).ok().map(|(id, _)| id)
    }

    /// A stroke on no text: drawn where there's none to pin it to.
    pub fn add_loose(&mut self, fields: Vec<(&str, Value)>) -> Option<MapId> {
        let set = self.ink_set();
        self.ensure_step();
        let len = self.doc.list(set)?.len();
        let (id, _) = self.doc.add_map(set, len).ok()?;
        for (key, value) in fields {
            let _ = self.doc.set(id, key, value).ok()?;
        }
        Some(id)
    }

    /// Takes a stroke off. An undo puts it back as itself.
    pub fn remove_stroke(&mut self, id: MapId) -> bool {
        let Some((set, index)) = self.doc.map_place(id) else { return false };
        self.ensure_step();
        self.doc.list_remove(set, index).is_ok()
    }

    /// One of a stroke's fields.
    pub fn field(&self, id: MapId, key: &str) -> Option<Value> {
        match self.doc.get(id, key)? {
            Held::Value(v) => Some(v),
            _ => None,
        }
    }

    // Objects set as blocks (currens#54): each pinned to its paragraph's
    // break, in the document's "embeds" set.

    fn find_embeds(&self) -> Option<ListId> {
        match self.doc.get(MapId::ROOT, EMBEDS) {
            Some(Held::List(list)) => Some(list),
            _ => None,
        }
    }

    /// Pins a new object to the break at byte `at`, with its `fields`.
    pub fn add_embed(&mut self, at: usize, fields: Vec<(&str, Value)>) -> Option<MapId> {
        self.ensure_step();
        let set = match self.find_embeds() {
            Some(set) => set,
            None => self.doc.set_list(MapId::ROOT, EMBEDS).ok()?.0,
        };
        self.doc.content_mut().pin(set, at..at + 1, fields).ok().map(|(id, _)| id)
    }

    /// Every object, oldest first: its id, and its break's byte while it's
    /// shown (`None` while its paragraph's break is deleted).
    pub fn embeds(&self) -> Vec<(MapId, Option<usize>)> {
        let Some(set) = self.find_embeds() else { return Vec::new() };
        self.content().and_then(|c| c.pins(set)).unwrap_or_default().into_iter().map(|p| (p.id, p.span.map(|r| r.start))).collect()
    }

    /// What an object holds: its plain fields, and its lists (a table's
    /// rows and columns), by key.
    pub fn embed_entries(&self, id: MapId) -> (Vec<(String, Value)>, Vec<(String, ListId)>) {
        let mut fields = Vec::new();
        let mut lists = Vec::new();
        for (key, held) in self.doc.entries(id) {
            match held {
                Held::Value(v) => fields.push((key, v)),
                Held::List(l) => lists.push((key, l)),
                _ => {}
            }
        }
        (fields, lists)
    }

    /// The plain values in list `list`, in order.
    pub fn list_values(&self, list: ListId) -> Vec<Value> {
        self.doc
            .list(list)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(_, h)| match h {
                Held::Value(v) => Some(v),
                _ => None,
            })
            .collect()
    }

    /// Sets one of an object's fields.
    pub fn set_embed_field(&mut self, id: MapId, key: &str, value: Value) -> bool {
        self.ensure_step();
        self.doc.set(id, key, value).is_ok()
    }

    /// An object's list `key`, made if it has none.
    pub fn embed_list(&mut self, id: MapId, key: &str) -> Option<ListId> {
        if let Some(Held::List(l)) = self.doc.get(id, key) {
            return Some(l);
        }
        self.ensure_step();
        self.doc.set_list(id, key).ok().map(|(l, _)| l)
    }

    pub fn list_insert(&mut self, list: ListId, index: usize, value: Value) -> bool {
        self.ensure_step();
        self.doc.list_insert(list, index, vec![value]).is_ok()
    }

    pub fn list_remove(&mut self, list: ListId, index: usize) -> bool {
        self.ensure_step();
        self.doc.list_remove(list, index).is_ok()
    }

    pub fn list_move(&mut self, list: ListId, from: usize, to: usize) -> bool {
        self.ensure_step();
        self.doc.list_move(list, from, to).is_ok()
    }

    fn check_range(&self, range: &Range<usize>) -> Result<(), BufferError> {
        let len = self.len();
        if range.start > range.end || range.end > len {
            return Err(BufferError::RangeOutOfBounds { at: range.start, end: range.end, len });
        }
        self.check_boundary(range.start)?;
        self.check_boundary(range.end)
    }

    /// Errors unless `at` is in bounds (the end counts) and a char
    /// boundary.
    fn check_offset(&self, at: usize) -> Result<(), BufferError> {
        let len = self.len();
        if at > len {
            return Err(BufferError::OutOfBounds { at, len });
        }
        self.check_boundary(at)
    }

    /// Errors unless `at`, already known to be in bounds, is a char
    /// boundary.
    fn check_boundary(&self, at: usize) -> Result<(), BufferError> {
        if self.is_char_boundary(at) {
            Ok(())
        } else {
            Err(BufferError::NotCharBoundary { at })
        }
    }

    /// Whether byte `at` (at most the length) starts a `char`, or is the
    /// end.
    ///
    /// The rope has this check but keeps it private, and everything public
    /// that takes a byte offset panics off a boundary. So: binary search the
    /// char offsets, each found in O(log n), for one landing on `at`. Swap
    /// for the rope's own O(log n) check once it's public.
    fn is_char_boundary(&self, at: usize) -> bool {
        let (mut lo, mut hi) = (0, self.rope().summary().chars);
        // The first char whose offset is at or past `at`.
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.rope().char_to_offset(mid) < at {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        self.rope().char_to_offset(lo) == at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer nothing's been written in has no content in its document,
    /// and reads as empty text: every reader works on it, opened from its
    /// file too.
    #[test]
    fn a_buffer_with_nothing_written_reads_as_empty_text() {
        let mut b = Buffer::with_writer("me");
        let kept = b.history();
        for mut b in [b, Buffer::open("me", &kept).unwrap()] {
            assert_eq!((b.len(), b.is_empty()), (0, true));
            assert_eq!(b.read(0, 0).unwrap().text.to_string(), "");
            assert_eq!(b.paragraphs(), [Paragraph { starts: None, range: 0..0, kind: Kind::Text, id: None }]);
            assert_eq!(b.kind_at(0), Kind::Text);
            assert_eq!((b.isolates(), b.sections(), b.strokes(), b.embeds()), (vec![], vec![], vec![], vec![]));
            let caret = b.anchor(0).unwrap();
            assert_eq!(b.position(&caret), Some(0));
            b.insert(0, "a").unwrap();
            assert_eq!(b.position(&caret), Some(0));
            assert!(b.undo().is_some());
            assert_eq!(b.paragraphs().len(), 1);
        }
    }

    #[test]
    fn insert_returns_bytes_added() {
        let mut b = Buffer::new();
        assert_eq!(b.insert(0, "héllo"), Ok(6));
        assert_eq!(b.insert(6, " 👍"), Ok(5));
    }

    #[test]
    fn insert_out_of_bounds() {
        let mut b = Buffer::new();
        assert_eq!(
            b.insert(1, "x"),
            Err(BufferError::OutOfBounds { at: 1, len: 0 })
        );
    }

    #[test]
    fn read_slice() {
        let mut b = Buffer::new();
        b.insert(0, "hello world").unwrap();
        let s = b.read(6, 5).unwrap();
        assert_eq!(s.text.to_string(), "world");
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn read_out_of_bounds() {
        let mut b = Buffer::new();
        b.insert(0, "abc").unwrap();
        assert!(matches!(
            b.read(2, 5),
            Err(BufferError::RangeOutOfBounds {
                at: 2,
                end: 7,
                len: 3
            })
        ));
        assert!(matches!(
            b.read(1, usize::MAX),
            Err(BufferError::RangeOutOfBounds { .. })
        ));
    }

    #[test]
    fn char_boundaries() {
        // a: 1 byte, é: 2, ✓: 3, 👍: 4. Boundaries at 0, 1, 3, 6, 10.
        let mut b = Buffer::new();
        b.insert(0, "aé✓👍").unwrap();
        let boundaries: Vec<usize> = (0..=b.len()).filter(|&at| b.is_char_boundary(at)).collect();
        assert_eq!(boundaries, [0, 1, 3, 6, 10]);
    }

    #[test]
    fn char_boundaries_across_chunks() {
        // Enough multi-byte text to span many 512-byte chunks.
        let text = "é✓👍".repeat(200);
        let mut b = Buffer::new();
        b.insert(0, &text).unwrap();
        for at in 0..=text.len() {
            assert_eq!(
                b.is_char_boundary(at),
                text.is_char_boundary(at),
                "byte {at}"
            );
        }
    }

    #[test]
    fn word_boundaries() {
        let mut b = Buffer::new();
        b.insert(0, "hello  wide world").unwrap();
        assert_eq!(b.next_boundary(0, Unit::Word, Edge::End), Ok(Some(5)));
        assert_eq!(b.next_boundary(5, Unit::Word, Edge::Start), Ok(Some(7)));
        assert_eq!(b.prev_boundary(9, Unit::Word, Edge::Start), Ok(Some(7)));
        assert_eq!(b.prev_boundary(0, Unit::Word, Edge::Start), Ok(None));
        assert_eq!(b.next_boundary(12, Unit::Word, Edge::Start), Ok(None));
    }

    #[test]
    fn unit_range_at_a_word_and_between() {
        let mut b = Buffer::new();
        b.insert(0, "hello  wide world").unwrap();
        assert_eq!(b.unit_range_at(7, Unit::Word), Ok(Some(Range { start: 7, end: 11 })));
        assert_eq!(b.unit_range_at(10, Unit::Word), Ok(Some(Range { start: 7, end: 11 })));
        assert_eq!(b.unit_range_at(5, Unit::Word), Ok(None));
        assert_eq!(b.unit_range_at(b.len(), Unit::Word), Ok(None));
    }

    #[test]
    fn isolates_are_kept_and_arent_text() {
        // אבג is bytes 4..10.
        let mut b = Buffer::new();
        b.insert(0, "abc אבג def").unwrap();
        let id = b.mark_isolate(Range { start: 4, end: 10 }, Direction::RightToLeft).unwrap();
        assert_eq!(b.len(), 14);
        assert_eq!(b.read(0, 14).unwrap().text.to_string(), "abc אבג def");
        // At its end: outside, unless it's put in.
        b.insert(10, "X").unwrap();
        b.insert_in(10, "ד", id).unwrap();
        let all = b.isolates();
        assert_eq!((all.len(), all[0].range.clone()), (1, 4..12));
        assert_eq!(b.unit_range_at(6, Unit::Word), Ok(Some(Range { start: 4, end: 13 })));
        // Text changed elsewhere keeps the isolates of what's the same.
        b.reconcile("so abc אבגדX def.");
        assert_eq!(b.isolates()[0].id, id);
        assert_eq!(b.isolates()[0].range, 7..15);
        assert_eq!(
            b.mark_isolate(Range { start: 5, end: 9 }, Direction::LeftToRight),
            Err(BufferError::CrossesIsolate)
        );
        assert_eq!(b.remove_isolate(id), Ok(()));
        assert_eq!(b.isolates(), []);
        assert_eq!(b.remove_isolate(id), Err(BufferError::NoSuchIsolate));
    }

    #[test]
    fn a_history_brings_everything_back() {
        let mut b = Buffer::with_writer("me");
        b.insert(0, "abc אבג def").unwrap();
        let id = b.mark_isolate(Range { start: 4, end: 10 }, Direction::RightToLeft).unwrap();
        b.insert_in(10, " x", id).unwrap();
        let kept = b.history();
        // The same writer carries on where they left off.
        let mut back = Buffer::open("me", &kept).unwrap();
        assert_eq!(back.read(0, back.len()).unwrap().text.to_string(), "abc אבג x def");
        assert_eq!(back.isolates(), b.isolates());
        back.insert_in(12, "y", id).unwrap();
        assert_eq!(back.isolates()[0].range, 4..13);
        // And what they add is kept in turn.
        let again = Buffer::open("me", &back.history()).unwrap();
        assert_eq!(again.isolates(), back.isolates());
        assert_eq!(again.len(), back.len());
        // Bytes that aren't a history are nothing.
        assert!(Buffer::open("me", b"abc").is_none());
        assert!(Buffer::open("me", b"").is_none());
    }

    #[test]
    fn hebrew_words() {
        // Two bytes a letter: שלום is 0..8, the space 8, עולם 9..17.
        let mut b = Buffer::new();
        b.insert(0, "שלום עולם").unwrap();
        assert_eq!(b.unit_range_at(2, Unit::Word), Ok(Some(Range { start: 0, end: 8 })));
        assert_eq!(b.next_boundary(0, Unit::Word, Edge::Start), Ok(Some(9)));
        assert_eq!(b.next_boundary(1, Unit::Word, Edge::Start), Err(BufferError::NotCharBoundary { at: 1 }));
    }
}
