//! editor
//!
//! A walking skeleton of the editor: the text, the selection and marked
//! text, and edits to them, with a [`Display`] of the text set into lines
//! for the answers about where things are. It began as a proof of concept
//! so a host app could type in it while the real pieces were built.
//!
//! Offsets are UTF-8 byte offsets into the whole text, as in
//! [`Buffer`]; lengths are scaled points, as in [`layout`](crate::layout).
//! [`Editor::to_utf16`] and [`Editor::from_utf16`] are for bridges to
//! platforms that count in UTF-16.
//!
//! What's rough, and where the real thing is meant to come from (and see
//! [`display`](crate::display)'s list):
//! - Every edit copies the buffer out to a `String` and hands the whole
//!   text to the display again.
//! - Undo is currens's, a step at a time ([`Editor::undo`]); its stacks
//!   aren't saved, so a text opened has nothing to undo yet.
//! - Line ends are `\n` only: `\r\n` and `\r` become `\n` on the way in.

use std::range::Range;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;

use crate::bidi::{self, Stretch};
use crate::buffer::{step, Buffer, BufferError, Edge, Isolate, Unit};
use currens::text::{Changes, Edit, MapId, Value};
use crate::ink::{self, Binding, DrawnStroke, LineBox, Saved, Shape, Stroke, WordBox};
pub use crate::buffer::{Direction, Kind, Section, SectionId};
/// An object set as a block (currens#54): a figure, a table. Its fields and
/// lists are the host's; `at` is its paragraph's break.
#[derive(Debug, Clone, PartialEq)]
pub struct Embed {
    pub id: String,
    pub at: usize,
    pub fields: Vec<(String, String)>,
    pub lists: Vec<(String, Vec<String>)>,
}

pub use crate::display::{Affinity, Display, Hold, Line, Place, Preset, Rect, Stop, StopIndex};
use crate::inline::Mark as InlineMark;
use crate::layout::Font;

/// The side of its offset the cursor is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    /// Which way what's typed here will run: the isolate's the cursor is
    /// in, or the paragraph's.
    pub direction: Direction,
    /// Whether the offset has another side: the edge of an isolate, or
    /// two places on the page.
    pub choice: bool,
    /// Whether the writer chose this side, so typing won't leave it.
    pub held: bool,
}

/// A stroke on the text, bound to a paragraph, some words or some lines:
/// pinned in the document's log (currens#6), so it's undone, saved and synced
/// with the text. Its points are relative to the box that text was in when
/// it was bound (`reference`: x, y, width, height); it's drawn relative to
/// where that box is now.
#[derive(Clone)]
struct Mark {
    id: u64,
    key: MapId,
    stroke: Stroke,
    /// Where it's pinned: `None` for a stroke drawn on no text at all,
    /// `Some(None)` while its text is deleted.
    span: Option<Option<Range<usize>>>,
    /// For a stroke on a paragraph, which line breaks round it its span
    /// takes in: [`BREAK_BEFORE`], [`BREAK_AFTER`], both or neither.
    beside: i64,
    binding: Binding,
    shape: Shape,
    confidence: f32,
    reference: [f64; 4],
}

/// A paragraph stroke's span starts with the line break before the
/// paragraph.
const BREAK_BEFORE: i64 = 1;
/// A paragraph stroke's span ends with the line break after it.
const BREAK_AFTER: i64 = 2;

pub struct Editor {
    /// Strokes on the text (`ink`), oldest first, so newest on top: read
    /// from the log after every change.
    marks: Vec<Mark>,
    /// The ids handed out for strokes, the same while the editor's open.
    ids: std::collections::HashMap<MapId, u64>,
    next_mark: u64,
    /// Where typing (or deleting backward) left off, so the next keystroke
    /// there joins its step.
    typed_to: Option<usize>,
    buffer: Buffer,
    /// The buffer's text, copied out at the last layout.
    flat: String,
    /// For every byte offset that starts a character (and the end), its
    /// UTF-16 offset.
    utf16_of_byte: Vec<u32>,
    /// For every UTF-16 offset (and the end), the byte offset of the
    /// character it's in.
    byte_of_utf16: Vec<usize>,
    display: Display,
    selection: Range<usize>,
    /// Which of its offset's places the cursor is at, while the selection
    /// is empty.
    affinity: Affinity,
    /// Whether the writer chose the cursor's side ([`Editor::flip_side`]):
    /// then what's typed stays on it, whatever its script, until the
    /// cursor's moved.
    held: bool,
    /// Whether only the writer moves the cursor between sides
    /// ([`Editor::set_stays_put`]).
    stays_put: bool,
    marked: Option<Range<usize>>,
    /// Every grapheme cluster boundary in the text, in order.
    boundaries: Vec<usize>,
    /// Whether the text is a document ([`Editor::set_document`]).
    document: bool,
    /// When the paragraph being written is set again in full.
    retypeset: Retypeset,
    /// The paragraph typed into since it was last set in full, whose
    /// lines above the cursor's stay where they are until then.
    holding: Option<usize>,
    /// The lines to keep at the next layout (and only that one).
    hold_next: Option<Hold>,
    /// What's being looked for ([`Editor::find`]), and where it is.
    find: Option<Find>,
}

/// A term being looked for, and where it is in the text.
struct Find {
    term: String,
    /// Byte ranges, in order; `None` once the text has changed, until
    /// they're asked for.
    found: Option<Vec<Range<usize>>>,
}

/// When a paragraph being written is set again in full (its breaks chosen
/// over the whole paragraph, which can move every line of it). Until then
/// the lines above the one being typed stay where they are, and the rest
/// is set first fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Retypeset {
    /// On every keystroke.
    #[default]
    EveryKey,
    /// When a word ends: a space or punctuation is typed.
    Word,
    /// When a sentence ends: a space after `.`, `!`, `?`, `;` or `:`.
    Sentence,
    /// When the line being typed fills and the text goes on to the next.
    Line,
}

/// A paragraph as set: what it is and where it is on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Its text, in bytes: after the break that starts it, up to the next.
    pub range: Range<usize>,
    pub kind: Kind,
    /// Down from the top of the text, in scaled points.
    pub top: i64,
    pub height: i64,
}

/// What typed at the start of a plain paragraph, then a space, makes it.
const SHORTHAND: [(&str, Kind); 7] = [
    ("#", Kind::Heading(1)),
    ("##", Kind::Heading(2)),
    ("###", Kind::Heading(3)),
    (">", Kind::Quote),
    ("```", Kind::Code),
    ("$$", Kind::Equation),
    ("\u{201c}", Kind::Quote),
];

impl Editor {
    /// An editor for `text`, set in `font` (and `fallback` for what it
    /// lacks) at `size` and `line_height`, `width` wide, all in scaled
    /// points.
    pub fn new(
        text: &str,
        font: Arc<Font>,
        fallback: Vec<Arc<Font>>,
        size: i64,
        line_height: i64,
        width: i64,
    ) -> Self {
        let mut editor = Self::over(Buffer::new(), font, fallback, size, line_height, width);
        editor.buffer.begin(step::SETUP, false);
        editor.splice(Range { start: 0, end: 0 }, text);
        editor.buffer.ink_set();
        editor.buffer.end();
        editor.refresh_marks();
        editor
    }

    /// An editor for `text` whose history was kept ([`Editor::history`]):
    /// the text as it was left, isolates and all, edited from now on by
    /// `writer` (a name no other device editing the same text uses).
    ///
    /// The history is what's kept beside the text; `text` is the text
    /// itself, as whatever stores it has it. If they differ (it was
    /// edited somewhere this history never heard of), the history is
    /// brought to the text: what's the same keeps its isolates. With no
    /// history, or bytes that aren't one, it's a new editor for `text`.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        history: &[u8],
        writer: &str,
        text: &str,
        font: Arc<Font>,
        fallback: Vec<Arc<Font>>,
        size: i64,
        line_height: i64,
        width: i64,
    ) -> Self {
        let buffer = Buffer::open(writer, history).unwrap_or_else(|| Buffer::with_writer(writer));
        let mut editor = Self::over(buffer, font, fallback, size, line_height, width);
        editor.buffer.begin(step::SETUP, false);
        editor.buffer.reconcile(&line_ends(text));
        editor.buffer.ink_set();
        editor.layout();
        editor.buffer.end();
        editor
    }

    /// An editor over a buffer opened already ([`Buffer::open_to_append`],
    /// say), whose history is the text: nothing is brought to a text from
    /// elsewhere, as [`Editor::open`] does. Taken back by
    /// [`Editor::into_buffer`].
    pub fn over_buffer(
        buffer: Buffer,
        font: Arc<Font>,
        fallback: Vec<Arc<Font>>,
        size: i64,
        line_height: i64,
        width: i64,
    ) -> Self {
        let mut editor = Self::over(buffer, font, fallback, size, line_height, width);
        editor.buffer.begin(step::SETUP, false);
        editor.buffer.ink_set();
        editor.layout();
        editor.buffer.end();
        editor
    }

    /// The buffer, once the editor's done with it: its text and history as
    /// the editor left them, with no step open.
    pub fn into_buffer(mut self) -> Buffer {
        self.buffer.let_go();
        self.buffer.end();
        self.buffer
    }

    /// What to append to the text's file: see [`Buffer::append`].
    pub fn append(&mut self, snapshot: bool) -> Vec<u8> {
        self.buffer.append(snapshot)
    }

    /// What this replica has, for another replica: see [`Buffer::hello`].
    pub fn hello(&self) -> Vec<u8> {
        self.buffer.hello()
    }

    /// Takes a message from another replica, and shows what it changed:
    /// the text set again, the selection carried along with the text
    /// around it (their typing before the cursor pushes it on; their
    /// deleting the selected text leaves the cursor where it was). Their
    /// edits are never in the writer's steps, so undo here doesn't take
    /// them back. What to send back.
    pub fn receive(&mut self, message: &[u8]) -> Result<Vec<Vec<u8>>, BufferError> {
        let (reply, changes) = self.buffer.receive(message)?;
        if !changes.is_empty() {
            self.after_theirs(&changes);
        }
        Ok(reply)
    }

    /// Shows another replica's changes: as [`Editor::after`], but the
    /// selection is carried through them rather than moved to them.
    fn after_theirs(&mut self, changes: &Changes) {
        let (mut start, mut end) = (self.selection.start, self.selection.end);
        for edit in &changes.content {
            match edit {
                Edit::Insert { at, text } => {
                    // At the cursor, theirs goes after it: the writer's
                    // place doesn't move under them.
                    if *at < start {
                        start += text.len();
                    }
                    if *at < end {
                        end += text.len();
                    }
                }
                Edit::Delete { range } => {
                    let through = |p: usize| {
                        if p >= range.end {
                            p - (range.end - range.start)
                        } else if p > range.start {
                            range.start
                        } else {
                            p
                        }
                    };
                    start = through(start);
                    end = through(end);
                }
                _ => {}
            }
        }
        // Their edit may have split a run of the writer's typing: the next
        // keystroke starts a step of its own.
        self.typed_to = None;
        self.marked = None;
        self.layout();
        self.set_selection(Range { start, end });
    }

    /// The editor's whole history, to keep beside its text: every edit,
    /// and the isolates. [`Editor::open`] takes it.
    pub fn history(&mut self) -> Vec<u8> {
        self.buffer.history()
    }

    fn over(
        buffer: Buffer,
        font: Arc<Font>,
        fallback: Vec<Arc<Font>>,
        size: i64,
        line_height: i64,
        width: i64,
    ) -> Self {
        Editor {
            marks: Vec::new(),
            ids: std::collections::HashMap::new(),
            next_mark: 1,
            typed_to: None,
            buffer,
            flat: String::new(),
            utf16_of_byte: Vec::new(),
            byte_of_utf16: Vec::new(),
            display: Display::new(font, fallback, size, line_height, width),
            selection: Range { start: 0, end: 0 },
            affinity: Affinity::Downstream,
            held: false,
            stays_put: false,
            marked: None,
            boundaries: Vec::new(),
            document: false,
            retypeset: Retypeset::EveryKey,
            holding: None,
            hold_next: None,
            find: None,
        }
    }

    /// An edit that's a step of its own: a kind, a section, a move.
    fn edit_step(&mut self) {
        self.typed_to = None;
        self.buffer.end();
        self.buffer.begin(step::EDIT, false);
    }

    fn buffer_step_is(&self, code: &str) -> bool {
        self.buffer.open_code() == Some(code)
    }

    // Undo: one history for typing and ink (calamus#37)

    /// Takes back the writer's latest step: a run of typing, a stroke, an
    /// eraser's pass. Whether there was one. The cursor goes to where the
    /// change was.
    pub fn undo(&mut self) -> bool {
        match self.buffer.undo() {
            Some(changes) => {
                self.after(changes);
                true
            }
            None => false,
        }
    }

    /// Puts back what [`Editor::undo`] last took back, if nothing's been
    /// done since. Whether there was anything.
    pub fn redo(&mut self) -> bool {
        match self.buffer.redo() {
            Some(changes) => {
                self.after(changes);
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        self.buffer.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.buffer.can_redo()
    }

    /// What the next undo takes back, by its code ([`crate::buffer::step`]):
    /// for an undo menu's "Undo Typing".
    pub fn undo_code(&self) -> Option<String> {
        self.buffer.undo_code()
    }

    /// Everything until [`Editor::end_step`] is one step, whatever it is:
    /// for a host's gesture that's many calls (an eraser's pass, pasting
    /// several strokes). `code` names it ([`crate::buffer::step`]).
    pub fn begin_step(&mut self, code: &str) {
        self.typed_to = None;
        self.buffer.hold(code);
    }

    /// Ends the step [`Editor::begin_step`] started; with none, ends the
    /// one open (a run of typing, at a pause).
    pub fn end_step(&mut self) {
        self.typed_to = None;
        self.buffer.let_go();
        self.buffer.end();
    }

    /// After an undo or a redo: set the text again, and put the cursor
    /// where the last change was.
    fn after(&mut self, changes: Changes) {
        self.typed_to = None;
        let mut at = None;
        for edit in &changes.content {
            match edit {
                Edit::Insert { at: a, text } => at = Some(a + text.len()),
                Edit::Delete { range } => at = Some(range.start),
                _ => {}
            }
        }
        self.layout();
        self.marked = None;
        match at {
            Some(at) => self.set_selection(Range { start: at, end: at }),
            None => self.set_selection(self.selection),
        }
    }

    // Ink: marks on the text

    /// Binds a stroke (its points down and right from the top-left of the
    /// text) to what it marks: the words it circles, underlines or strikes
    /// through, the lines a bar beside them covers, or else the paragraph
    /// it was drawn on (the one with a line at its middle, or the nearest).
    /// It's a step of its own (one undo), in the same history as typing.
    /// Returns its id; `None` with no points.
    pub fn add_stroke(&mut self, stroke: Stroke) -> Option<u64> {
        if stroke.points.is_empty() {
            return None;
        }
        let (lo, hi) = stroke.points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let reading = ink::read(&stroke.points, &self.line_boxes(lo, hi));
        let (start, end) = match reading.range {
            Some(r) if reading.binding != Binding::Paragraph => r,
            _ => {
                let (start, end, _) = self.paragraph_near((lo + hi) / 2.0)?;
                (start, end)
            }
        };
        let reference = self.reference(reading.binding, start, end)?;
        let points: Vec<ink::InkPoint> =
            stroke.points.iter().map(|p| ink::InkPoint { x: p.x - reference[0], y: p.y - reference[1], ..*p }).collect();
        let stroke = Stroke { points, ..stroke };
        self.typed_to = None;
        self.buffer.begin(step::STROKE, false);
        let key = self.pin_stroke(&stroke, start, end, reading.binding, reading.shape, reading.confidence, reference)?;
        self.refresh_marks();
        self.ids.get(&key).copied()
    }

    /// Pins a stroke to `start..end`. A stroke on a paragraph is pinned to
    /// the line breaks round it, so it stays through any edit inside it
    /// (all its words retyped, say) and goes when the paragraph does; one
    /// on a text with no characters at all is pinned to nothing. Its key.
    #[allow(clippy::too_many_arguments)]
    fn pin_stroke(
        &mut self,
        stroke: &Stroke,
        start: usize,
        end: usize,
        binding: Binding,
        shape: Shape,
        confidence: f32,
        reference: [f64; 4],
    ) -> Option<MapId> {
        let mut fields = ink::fields(stroke, binding, shape, confidence, reference);
        if binding != Binding::Paragraph && start < end {
            return self.buffer.pin(Range { start, end }, fields);
        }
        let before = start > 0 && self.flat[..start].ends_with('\n');
        let after = self.flat[end..].starts_with('\n');
        if !before && !after {
            if start < end {
                return self.buffer.pin(Range { start, end }, fields);
            }
            return self.buffer.add_loose(fields);
        }
        let span = Range { start: if before { start - 1 } else { start }, end: if after { end + 1 } else { end } };
        let beside = if before { BREAK_BEFORE } else { 0 } | if after { BREAK_AFTER } else { 0 };
        fields.push(("beside", Value::Int(beside)));
        self.buffer.pin(span, fields)
    }

    /// Reads the strokes from the log again: after any change, since a
    /// stroke's text may have moved, gone or come back, and an undo may have
    /// taken a stroke off or put one back. Strokes already read keep what
    /// was read; only where they are is read again.
    fn refresh_marks(&mut self) {
        let mut was: std::collections::HashMap<MapId, Mark> =
            std::mem::take(&mut self.marks).into_iter().map(|m| (m.key, m)).collect();
        for (key, span) in self.buffer.strokes() {
            let mark = match was.remove(&key) {
                Some(m) => Mark { span, ..m },
                None => {
                    let Some(read) = ink::from_fields(|k| self.buffer.field(key, k)) else { continue };
                    let next = &mut self.next_mark;
                    let id = *self.ids.entry(key).or_insert_with(|| {
                        let id = *next;
                        *next += 1;
                        id
                    });
                    let beside = match self.buffer.field(key, "beside") {
                        Some(Value::Int(b)) => b,
                        _ => 0,
                    };
                    Mark {
                        id,
                        key,
                        stroke: read.stroke,
                        span,
                        beside,
                        binding: read.binding,
                        shape: read.shape,
                        confidence: read.confidence,
                        reference: read.reference,
                    }
                }
            };
            self.marks.push(mark);
        }
    }

    /// Every stroke whose text is there, where that text is now, oldest
    /// first. A stroke on words keeps to them (stretched across, if they've
    /// grown or shrunk on one line); a bar beside lines stretches with them.
    /// An underline or strike whose words now wrap onto more than one line
    /// is cut into a piece for each line, all with the stroke's id.
    pub fn strokes(&self) -> Vec<DrawnStroke> {
        let mut out = Vec::new();
        for m in &self.marks {
            let Some((start, end)) = self.mark_range(m) else { continue };
            let Some(now) = self.reference(m.binding, start, end) else { continue };
            let was = m.reference;
            let drawn = |points: Vec<ink::InkPoint>| DrawnStroke {
                id: m.id,
                stroke: Stroke { points, ..m.stroke.clone() },
                binding: m.binding,
                shape: m.shape,
                confidence: m.confidence,
            };
            if m.binding == Binding::Words && matches!(m.shape, Shape::Underline | Shape::Strike) {
                let rects = self.selection_rects(Range { start, end });
                if rects.len() > 1 && was[2] > 0.0 {
                    let pieces: Vec<[f64; 3]> = rects.iter().map(|r| [r.x as f64, r.y as f64, r.width as f64]).collect();
                    out.extend(split_along(&m.stroke.points, was[2], &pieces).into_iter().map(drawn));
                    continue;
                }
            }
            let sx = if m.binding == Binding::Words && was[2] > 0.0 && now[2] > 0.0 && self.one_line(start, end) {
                now[2] / was[2]
            } else {
                1.0
            };
            let sy = if m.binding == Binding::Lines && was[3] > 0.0 && now[3] > 0.0 { now[3] / was[3] } else { 1.0 };
            out.push(drawn(m.stroke.points.iter().map(|p| ink::InkPoint { x: now[0] + p.x * sx, y: now[1] + p.y * sy, ..*p }).collect()));
        }
        out
    }

    /// Takes a stroke off the text: a step of its own, unless the host is
    /// holding one ([`Editor::begin_step`]). An undo puts it back. `false`
    /// if there's none with `id`.
    pub fn remove_stroke(&mut self, id: u64) -> bool {
        let Some(key) = self.marks.iter().find(|m| m.id == id).map(|m| m.key) else { return false };
        self.typed_to = None;
        self.buffer.begin(step::ERASE, false);
        let removed = self.buffer.remove_stroke(key);
        self.refresh_marks();
        removed
    }

    /// The strokes as bytes, in the format kept beside the history before
    /// strokes were in the log: for a build that still reads them there.
    /// Strokes whose text is gone aren't kept.
    pub fn ink(&self) -> Vec<u8> {
        let saved: Vec<Saved> = self
            .marks
            .iter()
            .filter_map(|m| {
                let (start, end) = self.mark_range(m)?;
                Some(Saved {
                    id: m.id,
                    start,
                    end,
                    stroke: m.stroke.clone(),
                    binding: m.binding,
                    shape: m.shape,
                    confidence: m.confidence,
                    reference: m.reference,
                })
            })
            .collect();
        ink::save(&saved)
    }

    /// How many strokes there are whose text is there (or that are on no
    /// text).
    pub fn stroke_count(&self) -> usize {
        self.marks.iter().filter(|m| self.mark_range(m).is_some()).count()
    }

    /// Strokes kept beside the history ([`Editor::ink`]), for a text whose
    /// history has none: each is pinned where its was, once, as setting up
    /// (never undone). A history with strokes of its own keeps them, and
    /// the bytes are left. `false` if the bytes aren't strokes.
    pub fn set_ink(&mut self, bytes: &[u8]) -> bool {
        let Some(saved) = ink::load(bytes) else { return false };
        if !self.marks.is_empty() {
            return true;
        }
        let len = self.flat.len();
        self.typed_to = None;
        self.buffer.end();
        self.buffer.begin(step::SETUP, false);
        for s in saved {
            let (start, end, reference) = if s.binding == Binding::Paragraph {
                let Some((start, end)) = self.paragraph_range(s.start.min(len)) else { continue };
                // Stage one kept no box: its points were from the paragraph's top, x from the text's left.
                let Some(top) = self.paragraph_top(start) else { continue };
                let reference = if s.reference == [0.0; 4] { [0.0, top as f64, 0.0, 0.0] } else { s.reference };
                (start, end, reference)
            } else {
                let (start, end) = (self.floor_char(s.start.min(len)), self.floor_char(s.end.min(len)));
                (start, end, s.reference)
            };
            // It keeps its id.
            if let Some(key) = self.pin_stroke(&s.stroke, start, end, s.binding, s.shape, s.confidence, reference) {
                self.ids.insert(key, s.id);
                self.next_mark = self.next_mark.max(s.id + 1);
            }
        }
        self.buffer.end();
        self.refresh_marks();
        true
    }

    /// The bytes a mark is bound to now; `None` while its text is gone.
    fn mark_range(&self, m: &Mark) -> Option<(usize, usize)> {
        match &m.span {
            None => Some((0, 0)),
            Some(None) => None,
            Some(Some(r)) => {
                let start = r.start + usize::from(m.beside & BREAK_BEFORE != 0);
                let end = r.end - usize::from(m.beside & BREAK_AFTER != 0);
                Some((start, end.max(start)))
            }
        }
    }

    /// The box a mark's points are relative to, for what it's bound to:
    /// a paragraph's first line top (x from the text's left), the first
    /// piece of some words as set, or the lines from the first's top to
    /// the last's bottom.
    fn reference(&self, binding: Binding, start: usize, end: usize) -> Option<[f64; 4]> {
        match binding {
            Binding::Paragraph => Some([0.0, self.paragraph_top(start)? as f64, 0.0, 0.0]),
            Binding::Words => {
                let r = *self.selection_rects(Range { start, end }).first()?;
                Some([r.x as f64, r.y as f64, r.width as f64, r.height as f64])
            }
            Binding::Lines => {
                let lines = self.display.lines();
                let first = lines.partition_point(|l| l.start <= start).checked_sub(1)?;
                let last = lines.partition_point(|l| l.start < end.max(start + 1)).checked_sub(1)?.max(first);
                let (a, b) = (&lines[first], &lines[last]);
                Some([0.0, a.top as f64, 0.0, (b.top + b.height - a.top) as f64])
            }
        }
    }

    /// Whether `start..end` is set on one line.
    fn one_line(&self, start: usize, end: usize) -> bool {
        self.selection_rects(Range { start, end }).len() <= 1
    }

    fn floor_char(&self, mut at: usize) -> usize {
        while !self.flat.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// The lines from a line above `lo` to a line below `hi`, with their
    /// words (as a double click picks them) and where each is: what a
    /// stroke there is read against.
    fn line_boxes(&self, lo: f64, hi: f64) -> Vec<LineBox> {
        let lines = self.display.lines();
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let (top, bottom) = (l.top as f64, (l.top + l.height) as f64);
            if bottom + l.height as f64 <= lo || top - l.height as f64 >= hi {
                continue;
            }
            let end = lines.get(i + 1).map(|n| n.start).unwrap_or(self.flat.len());
            let mut words = Vec::new();
            let mut at = l.start;
            while at < end {
                let next = self.flat[at..].chars().next().map(|c| at + c.len_utf8()).unwrap_or(end);
                match self.unit_range_at(at, Unit::MeitarWord) {
                    Some(r) if r.start >= at && r.end > r.start => {
                        let wend = r.end.min(end);
                        if let Some(rect) = self.selection_rects(Range { start: r.start, end: wend }).first() {
                            words.push(WordBox {
                                start: r.start,
                                end: wend,
                                x: rect.x as f64,
                                y: rect.y as f64,
                                width: rect.width as f64,
                                height: rect.height as f64,
                            });
                        }
                        at = wend.max(next);
                    }
                    _ => at = next,
                }
            }
            // The line's own end: before its break, if it ends a paragraph.
            let lend = if self.flat[..end].ends_with('\n') { end - 1 } else { end }.max(l.start);
            out.push(LineBox {
                start: l.start,
                end: lend,
                top,
                height: l.height as f64,
                baseline: l.baseline as f64,
                size: l.size as f64,
                words,
            });
        }
        out
    }

    /// The paragraph with a line at `y` (scaled points down from the top),
    /// or the nearest line's: its byte range, and its first line's top.
    fn paragraph_near(&self, y: f64) -> Option<(usize, usize, i64)> {
        let lines = self.display.lines();
        let line = lines.iter().min_by_key(|l| {
            let (top, bottom) = (l.top as f64, (l.top + l.height) as f64);
            if y < top { (top - y) as i64 } else if y > bottom { (y - bottom) as i64 } else { 0 }
        })?;
        let (start, end) = self.paragraph_range(line.start)?;
        Some((start, end, self.paragraph_top(start)?))
    }

    /// The byte range of the paragraph `at` is in, without its line break.
    fn paragraph_range(&self, at: usize) -> Option<(usize, usize)> {
        let lines = self.display.lines();
        let i = lines.partition_point(|l| l.start <= at).checked_sub(1)?;
        let p = lines[i].paragraph;
        let first = lines.iter().position(|l| l.paragraph == p)?;
        let start = lines[first].start;
        let end = lines
            .iter()
            .find(|l| l.paragraph > p)
            .map(|l| l.start.saturating_sub(1).max(start))
            .unwrap_or(self.flat.len());
        Some((start, end))
    }

    /// The top of the first line of the paragraph `at` is in.
    fn paragraph_top(&self, at: usize) -> Option<i64> {
        let lines = self.display.lines();
        let i = lines.partition_point(|l| l.start <= at).checked_sub(1)?;
        let p = lines[i].paragraph;
        lines.iter().find(|l| l.paragraph == p).map(|l| l.top)
    }

    // pub fn measure() -> Measure {
    //     let m = Measure:
    //
    // }

    // The text

    pub fn text(&self) -> &str {
        &self.flat
    }

    /// The text in `range` (clamped to the text and to whole characters).
    pub fn text_in(&self, range: Range<usize>) -> &str {
        let r = self.clamp(range);
        &self.flat[r.start..r.end]
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.flat.len()
    }

    pub fn is_empty(&self) -> bool {
        self.flat.is_empty()
    }

    /// Length in UTF-16 code units.
    pub fn len_utf16(&self) -> usize {
        self.byte_of_utf16.len() - 1
    }

    /// Replace everything, as when the text changed somewhere else. The
    /// cursor stays where it was if it can, and marked text is forgotten.
    pub fn set_text(&mut self, text: &str) {
        let selection = self.selection;
        // Not the writer's step: undo stops here.
        self.typed_to = None;
        self.buffer.end();
        self.buffer.begin(step::SETUP, false);
        // Not a retyping of the whole text: what's the same keeps its
        // place in the buffer's history, and so its isolates.
        self.buffer.reconcile(&line_ends(text));
        self.layout();
        self.buffer.end();
        self.marked = None;
        self.set_selection(selection);
    }

    /// Replace `range` with `text`; the cursor goes after it, and any
    /// marked text is forgotten.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let range = self.clamp(range);
        // Typing at the cursor where typing left off joins its step; a line
        // break, or anything put over a selection, is a step of its own.
        let typing = range.start == range.end && !text.is_empty() && !text.contains('\n');
        if self.typed_to != Some(range.start) || !typing {
            self.buffer.end();
        }
        self.buffer.begin(if typing { step::TYPE } else { step::EDIT }, typing);
        // In a document, Return carries code and quotations on to the
        // next paragraph, and in an empty one ends them.
        let carried = (self.document && text == "\n")
            .then(|| self.buffer.kind_at(range.start))
            .filter(|k| matches!(k, Kind::Code | Kind::Quote));
        if carried.is_some() && range.start == range.end && self.paragraph_at(range.start).is_empty() {
            let _ = self.buffer.set_kind(range.start, Kind::Text);
            self.layout();
            self.marked = None;
            self.typed_to = None;
            return;
        }
        // Typing into a paragraph set in full only now and then: keep the
        // lines above the cursor's, and see afterwards whether it's time.
        let held = (typing && self.retypeset != Retypeset::EveryKey && self.marked.is_none())
            .then(|| self.display.hold_at(range.start))
            .flatten();
        let lines_before = held.as_ref().map(|h| self.display.lines_of(h.paragraph));
        let paragraph = held.as_ref().map(|h| h.paragraph);
        self.hold_next = held;
        let (start, added) = self.splice(range, text);
        self.selection = Range {
            start: start + added,
            end: start + added,
        };
        if let Some(p) = paragraph {
            self.holding = Some(p);
            if self.time_to_retypeset(text, start, p, lines_before.unwrap_or(0)) {
                self.retypeset_now();
            }
        } else if self.holding.is_some() {
            self.holding = None;
        }
        self.typed_to = typing.then_some(start + added);
        if !typing {
            self.buffer.end();
        }
        self.marked = None;
        if let Some(kind) = carried {
            let _ = self.buffer.set_kind(start + added, kind);
            self.layout();
        } else if self.document && text == " " {
            self.shorthand();
        }
    }

    // Documents: paragraphs and what they are

    /// Makes the text a document: its paragraphs have kinds
    /// ([`Editor::set_kind`]), headings are set larger, and Return,
    /// Backspace and Markdown shorthand ("# ", "> ") change them.
    ///
    /// A document opens with a line break that isn't shown and can't be
    /// deleted or selected: a paragraph's kind is kept on the break that
    /// starts it, so the first paragraph needs one. It's in
    /// [`Editor::text`], and offsets count it: the first place is 1.
    pub fn set_document(&mut self, on: bool) {
        self.document = on;
        if on && !self.flat.starts_with('\n') {
            self.buffer.end();
            self.buffer.begin(step::SETUP, false);
            self.buffer.insert(0, "\n").expect("0 is in bounds");
            self.buffer.end();
            self.selection = Range {
                start: self.selection.start + 1,
                end: self.selection.end + 1,
            };
        }
        self.layout();
        self.set_selection(self.selection);
    }

    pub fn is_document(&self) -> bool {
        self.document
    }

    /// What the paragraph the cursor's in is (the selection's first).
    pub fn kind(&self) -> Kind {
        self.buffer.kind_at(self.selection.start)
    }

    /// Makes every paragraph the selection touches a `kind`.
    pub fn set_kind(&mut self, kind: Kind) {
        self.edit_step();
        let sel = self.selection;
        for p in self.buffer.paragraphs() {
            if p.starts.is_some() && p.range.start <= sel.end && sel.start <= p.range.end {
                let _ = self.buffer.set_kind(p.range.start, kind);
            }
        }
        self.layout();
    }

    /// Makes the paragraph a cursor at byte `at` would be in a `kind`,
    /// leaving the selection alone.
    pub fn set_kind_at(&mut self, at: usize, kind: Kind) {
        let at = self.clamp(Range { start: at, end: at }).start;
        self.edit_step();
        let _ = self.buffer.set_kind(at, kind);
        self.layout();
    }

    // MARK: Objects set as blocks (currens#54)

    /// Puts a new object (a figure, a table) in as a paragraph of its own
    /// after the one the cursor's in, with `caption` as its text and
    /// `fields` (`id` among them: the host's name for it) pinned to its
    /// break. One step. The cursor goes to the end of the caption.
    /// `false` outside a document, or with no `id`.
    pub fn insert_embed(&mut self, caption: &str, fields: &[(String, String)]) -> bool {
        if !self.document || !fields.iter().any(|(k, _)| k == "id") {
            return false;
        }
        let at = self.selection.end.min(self.flat.len());
        let end = self.flat[at..].find('\n').map_or(self.flat.len(), |i| at + i);
        self.edit_step();
        let caption = caption.replace('\n', " ");
        let (start, added) = self.splice(Range { start: end, end }, &format!("\n{caption}"));
        let _ = self.buffer.set_kind(start + 1, Kind::Embed);
        let fields: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), Value::Str(v.clone()))).collect();
        let pinned = self.buffer.add_embed(start, fields).is_some();
        self.buffer.end();
        self.selection = Range { start: start + added, end: start + added };
        self.marked = None;
        self.layout();
        pinned
    }

    /// Every object shown, in the order of the text: its fields (its `id`
    /// among them), its lists, and its break.
    pub fn embeds(&self) -> Vec<Embed> {
        let mut out: Vec<Embed> = self
            .buffer
            .embeds()
            .into_iter()
            .filter_map(|(id, at)| {
                let at = at?;
                let (fields, lists) = self.buffer.embed_entries(id);
                let text = |v: Value| match v {
                    Value::Str(s) => Some(s),
                    Value::Int(n) => Some(n.to_string()),
                    Value::Float(f) => Some(f.to_string()),
                    Value::Bool(b) => Some(b.to_string()),
                    _ => None,
                };
                let fields: Vec<(String, String)> =
                    fields.into_iter().filter_map(|(k, v)| Some((k, text(v)?))).collect();
                let id = fields.iter().find(|(k, _)| k == "id")?.1.clone();
                let lists = lists
                    .into_iter()
                    .map(|(k, l)| (k, self.buffer.list_values(l).into_iter().filter_map(text).collect()))
                    .collect();
                Some(Embed { id, at, fields, lists })
            })
            .collect();
        out.sort_by_key(|e| e.at);
        out
    }

    fn embed_pin(&self, id: &str) -> Option<MapId> {
        self.buffer.embeds().into_iter().map(|(pin, _)| pin).find(|&pin| {
            self.buffer.embed_entries(pin).0.iter().any(|(k, v)| k == "id" && *v == Value::Str(id.to_string()))
        })
    }

    /// Sets field `key` of object `id`. One step.
    pub fn set_embed_field(&mut self, id: &str, key: &str, value: &str) -> bool {
        let Some(pin) = self.embed_pin(id) else { return false };
        if key == "id" {
            return false;
        }
        self.edit_step();
        let done = self.buffer.set_embed_field(pin, key, Value::Str(value.to_string()));
        self.buffer.end();
        done
    }

    /// Puts `value` in list `list` of object `id` at `index` (a table's new
    /// row, say). One step.
    pub fn embed_list_insert(&mut self, id: &str, list: &str, index: usize, value: &str) -> bool {
        let Some(pin) = self.embed_pin(id) else { return false };
        self.edit_step();
        let done = self
            .buffer
            .embed_list(pin, list)
            .is_some_and(|l| self.buffer.list_insert(l, index, Value::Str(value.to_string())));
        self.buffer.end();
        done
    }

    /// Takes item `index` out of list `list` of object `id`. One step.
    pub fn embed_list_remove(&mut self, id: &str, list: &str, index: usize) -> bool {
        let Some(pin) = self.embed_pin(id) else { return false };
        self.edit_step();
        let done = self.buffer.embed_list(pin, list).is_some_and(|l| self.buffer.list_remove(l, index));
        self.buffer.end();
        done
    }

    /// Moves item `from` of list `list` of object `id` to `to`. One step.
    pub fn embed_list_move(&mut self, id: &str, list: &str, from: usize, to: usize) -> bool {
        let Some(pin) = self.embed_pin(id) else { return false };
        self.edit_step();
        let done = self.buffer.embed_list(pin, list).is_some_and(|l| self.buffer.list_move(l, from, to));
        self.buffer.end();
        done
    }

    /// The paragraphs as set, in order: what each is, and where on the
    /// page. In a document the hidden opening one is left out. An object's
    /// paragraph takes in its room above the caption, where the host draws
    /// it.
    pub fn blocks(&self) -> Vec<Block> {
        let paragraphs = self.buffer.paragraphs();
        let mut out: Vec<Block> = Vec::new();
        let mut last = None;
        for line in self.display.lines() {
            if last == Some(line.paragraph) {
                let b = out.last_mut().expect("a line was seen");
                b.height = line.top + line.height - b.top;
                continue;
            }
            last = Some(line.paragraph);
            let Some(p) = paragraphs.get(line.paragraph) else { continue };
            let above = if p.kind == Kind::Embed { self.display.room_of(line.paragraph) } else { 0 };
            out.push(Block {
                range: Range { start: p.range.start, end: p.range.end },
                kind: p.kind,
                top: line.top - above,
                height: line.height + above,
            });
        }
        out
    }

    /// The text of the paragraph a cursor at `at` is in.
    fn paragraph_at(&self, at: usize) -> &str {
        let start = self.flat[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = self.flat[at..].find('\n').map_or(self.flat.len(), |i| at + i);
        &self.flat[start..end]
    }

    /// After a space: if a plain paragraph so far is only Markdown's mark
    /// for a kind, it becomes that kind and the mark goes.
    fn shorthand(&mut self) {
        let at = self.selection.start;
        let start = self.flat[..at].rfind('\n').map_or(0, |i| i + 1);
        let typed = &self.flat[start..at];
        let Some(&(_, kind)) = SHORTHAND.iter().find(|(mark, _)| typed.strip_suffix(' ') == Some(mark)) else {
            return;
        };
        if self.buffer.kind_at(at) != Kind::Text || self.buffer.set_kind(at, kind).is_err() {
            return;
        }
        self.buffer.replace(Range { start, end: at }, "").expect("within the text");
        self.layout();
        self.selection = Range { start, end: start };
    }

    /// The sections of the text, in order: each a mark on the character
    /// that starts it, with a level (1 the outermost).
    pub fn sections(&self) -> Vec<Section> {
        self.buffer.sections()
    }

    /// Makes the character at byte `at` start a section at `level` (0: no
    /// section).
    pub fn mark_section(&mut self, at: usize, level: u8) -> Result<SectionId, BufferError> {
        self.edit_step();
        self.buffer.mark_section(at, level)
    }

    /// Where section `id` runs: to the next section at its level or
    /// above, or the end.
    pub fn section_range(&self, id: SectionId) -> Option<Range<usize>> {
        self.buffer.section_range(id)
    }

    /// Moves section `id`, subsections and all, to byte `to` (an offset
    /// before the move). The cursor goes to where it starts now.
    pub fn move_section(&mut self, id: SectionId, to: usize) -> Result<(), BufferError> {
        let range = self.buffer.section_range(id).ok_or(BufferError::NoSuchSection)?;
        self.edit_step();
        self.buffer.move_section(id, to)?;
        self.layout();
        self.marked = None;
        if to < range.start || to > range.end {
            let at = self.buffer.section_range(id).map_or(to, |r| r.start);
            self.set_selection(Range { start: at, end: at });
        }
        Ok(())
    }

    /// Moves the text in `range` to byte `to` (an offset before the
    /// move): the same characters, so sections and isolates in them go
    /// along. The cursor goes to where the text starts now, and marked
    /// text is forgotten. To inside itself does nothing.
    pub fn move_text(&mut self, range: Range<usize>, to: usize) -> Result<(), BufferError> {
        self.edit_step();
        self.buffer.move_text(range, to)?;
        self.layout();
        self.marked = None;
        if to < range.start || to > range.end {
            let start = if to > range.end { to - (range.end - range.start) } else { to };
            self.set_selection(Range { start, end: start });
        }
        Ok(())
    }

    /// Delete the grapheme cluster before the cursor, or the selection.
    pub fn delete_backward(&mut self) {
        let sel = self.selection;
        // Deleting where deleting left off joins its step.
        let joins = sel.start == sel.end && self.typed_to == Some(sel.start) && self.buffer_step_is(step::DELETE);
        self.typed_to = None;
        let range = if sel.start != sel.end {
            sel
        } else if sel.start == 0 {
            return;
        } else if self.document && self.flat[..sel.start].ends_with('\n') && self.buffer.kind_at(sel.start) != Kind::Text {
            // At the start of a heading or quotation: it goes back to
            // plain text before it joins anything.
            self.edit_step();
            let _ = self.buffer.set_kind(sel.start, Kind::Text);
            self.layout();
            return;
        } else if self.document && sel.start == 1 {
            return;
        } else {
            Range {
                start: self.boundary_before(sel.start),
                end: sel.start,
            }
        };
        if !joins {
            self.buffer.end();
        }
        self.buffer.begin(step::DELETE, sel.start == sel.end);
        let held = (sel.start == sel.end && self.retypeset != Retypeset::EveryKey && !self.flat[range.start..range.end].contains('\n'))
            .then(|| self.display.hold_at(range.start))
            .flatten();
        self.holding = held.as_ref().map(|h| h.paragraph);
        self.hold_next = held;
        let (start, _) = self.splice(range, "");
        self.selection = Range { start, end: start };
        self.marked = None;
        self.typed_to = (sel.start == sel.end).then_some(start);
    }

    // Selection and marked text

    pub fn selection(&self) -> Range<usize> {
        self.selection
    }

    /// Where the cursor is: the selection's end, and while the selection
    /// is empty, which of that offset's places.
    pub fn caret(&self) -> Place {
        Place { offset: self.selection.end, affinity: self.affinity }
    }

    /// Put the cursor at `at` (moved back to a whole grapheme cluster),
    /// selecting nothing.
    pub fn set_caret(&mut self, at: Place) {
        // Told where it already is, it's still where the writer put it.
        let held = self.held && self.selection.start == self.selection.end && at == self.caret();
        self.set_selection(Range { start: at.offset, end: at.offset });
        self.affinity = at.affinity;
        self.held = held;
    }

    /// How the cursor behaves at the edge of text that runs against
    /// what's round it.
    ///
    /// Off, the way most editors do it: a letter that runs the other way
    /// from the cursor's side goes to the other side (English typed at
    /// the end of a Hebrew phrase leaves the phrase), and a change of
    /// keyboard turns the cursor ([`Editor::face`]). The letter, or the
    /// cursor, jumps to the phrase's other end.
    ///
    /// On, the cursor stays where the writer put it: everything typed
    /// goes to its side, whatever its script, and nothing but the writer
    /// ([`Editor::flip_side`], an arrow key, a touch) takes it to the
    /// other. English typed at the end of a Hebrew phrase is in the
    /// phrase until they step out.
    pub fn set_stays_put(&mut self, on: bool) {
        self.stays_put = on;
    }

    pub fn stays_put(&self) -> bool {
        self.stays_put
    }

    /// The cursor's side, for showing the writer: which way what's typed
    /// next will run, and whether there's another side here to choose.
    pub fn caret_side(&self) -> Side {
        let at = self.selection.end;
        let here = self.home(at, self.affinity);
        let caret = self.selection.start == self.selection.end;
        Side {
            direction: self.runs(&here, at),
            choice: caret && (self.display.twin(self.caret()).is_some() || self.apart()),
            held: self.held,
        }
    }

    /// Whether the cursor's offset is the edge of an isolate: in it on one
    /// side, out of it on the other.
    fn apart(&self) -> bool {
        let at = self.selection.end;
        let (here, there) = (self.home(at, self.affinity), self.home(at, self.other_side()));
        here.map(|i| i.id) != there.map(|i| i.id)
    }

    /// The isolate that what's typed is being kept in, whatever its
    /// script: the cursor's, while the writer holds its side or the
    /// cursor stays put. For showing them, since English typed into
    /// Hebrew this way is in the Hebrew and looks it. `None` when typing
    /// goes where its script takes it, or the cursor's in no isolate.
    pub fn kept_in(&self) -> Option<Isolate> {
        if self.selection.start != self.selection.end || !(self.held || self.stays_put) {
            return None;
        }
        self.home(self.selection.end, self.affinity)
    }

    /// The way text typed at `at` would run.
    fn runs_at(&self, at: Place) -> Direction {
        self.runs(&self.home(at.offset, at.affinity), at.offset)
    }

    /// Puts the cursor on the other side of where it is, without moving
    /// it on the page, and holds it there: what's typed next stays on
    /// that side whatever its script, until the cursor's moved.
    ///
    /// At a change of direction two places share the cursor's spot: at
    /// the right of Hebrew that ends an English line, "before the
    /// Hebrew's first letter" and "after everything, where English goes
    /// on". This goes from one to the other. Where an isolate's edge
    /// isn't a change of direction, it goes in or out of the isolate.
    /// `false`, and nothing changes, where there's one side.
    pub fn flip_side(&mut self) -> bool {
        if self.selection.start != self.selection.end {
            return false;
        }
        if let Some(twin) = self.display.twin(self.caret()) {
            self.selection = Range { start: twin.offset, end: twin.offset };
            self.affinity = twin.affinity;
        } else if self.apart() {
            self.affinity = self.other_side();
        } else {
            return false;
        }
        self.held = true;
        true
    }

    /// The cursor has just been put somewhere (a touch), and the keyboard
    /// types text that runs `direction`: where two places share its spot,
    /// it takes the one that runs the keyboard's way. A touch at the
    /// right of Hebrew that ends an English line is "before the Hebrew"
    /// with a Hebrew keyboard, "after it" with an English one. Says
    /// whether it changed. Not if the writer is holding a side.
    pub fn settle(&mut self, direction: Direction) -> bool {
        if self.held || self.selection.start != self.selection.end {
            return false;
        }
        let here = self.caret();
        let Some(twin) = self.display.twin(here) else {
            return false;
        };
        if self.runs_at(here) == direction || self.runs_at(twin) != direction {
            return false;
        }
        self.selection = Range { start: twin.offset, end: twin.offset };
        self.affinity = twin.affinity;
        true
    }

    /// The writer is about to type text that runs `direction` (they've
    /// changed keyboard): if the cursor's other side runs that way and
    /// this one doesn't, it goes over, to where that text will show.
    /// That's the other end of the phrase it's at, as other editors have
    /// it. Not if they're holding the side, or the cursor stays put.
    /// Says whether it moved.
    pub fn face(&mut self, direction: Direction) -> bool {
        let at = self.selection.end;
        if self.held || self.stays_put || self.selection.start != self.selection.end || !self.apart() {
            return false;
        }
        let (here, there) = (self.home(at, self.affinity), self.home(at, self.other_side()));
        if self.runs(&here, at) == direction || self.runs(&there, at) != direction {
            return false;
        }
        self.affinity = self.other_side();
        true
    }

    fn other_side(&self) -> Affinity {
        match self.affinity {
            Affinity::Upstream => Affinity::Downstream,
            Affinity::Downstream => Affinity::Upstream,
        }
    }

    /// Select `range`, widened to whole grapheme clusters: a selection never
    /// starts or ends inside one. The cursor is downstream; [`set_caret`]
    /// says otherwise.
    ///
    /// [`set_caret`]: Editor::set_caret
    pub fn set_selection(&mut self, range: Range<usize>) {
        self.affinity = Affinity::Downstream;
        self.held = false;
        let len = self.len();
        // A document's opening break isn't a place.
        let floor = usize::from(self.document).min(len);
        let (a, b) = (
            range.start.min(range.end).min(len).max(floor),
            range.start.max(range.end).min(len).max(floor),
        );
        let start = self.boundary_at_or_before(a);
        let end = if a == b {
            start
        } else {
            self.boundary_at_or_after(b)
        };
        self.selection = Range { start, end };
        if let Some(p) = self.holding
            && self.paragraph_index(start) != p
        {
            self.retypeset_now();
        }
    }

    /// Look for `term` in the text as search does: folded
    /// ([`calamus_fold::Folding::find`]), so case and accents don't
    /// matter, nor Hebrew's vowel points and accents unless the term has
    /// them. The first match at or after the selection's start (or the
    /// first in the text, after the last) is selected, and its index
    /// returned. A blank term stops looking. The same term again changes
    /// nothing.
    pub fn set_find(&mut self, term: &str) -> Option<usize> {
        if term.trim().is_empty() {
            self.find = None;
            return None;
        }
        if self.find.as_ref().is_some_and(|f| f.term == term) {
            return self.found_current();
        }
        self.find = Some(Find {
            term: term.to_string(),
            found: None,
        });
        let found = self.found();
        let from = self.selection.start;
        let at = found
            .iter()
            .position(|r| r.start >= from)
            .or((!found.is_empty()).then_some(0))?;
        self.set_selection(found[at].clone());
        Some(at)
    }

    /// What's being looked for, if anything.
    pub fn find_term(&self) -> Option<&str> {
        self.find.as_ref().map(|f| f.term.as_str())
    }

    /// Where the term being looked for is: byte ranges, in order, whole
    /// grapheme clusters. Kept up with the text.
    pub fn found(&mut self) -> Vec<Range<usize>> {
        let Some(find) = &mut self.find else {
            return Vec::new();
        };
        if find.found.is_none() {
            let mut found: Vec<Range<usize>> = calamus_fold::Folding::default()
                .find(&self.flat, &find.term)
                .into_iter()
                .map(Range::from)
                .collect();
            // A document's opening break isn't text.
            if self.document {
                found.retain(|r| r.start > 0 || r.end > 1);
            }
            find.found = Some(found);
        }
        find.found.clone().unwrap_or_default()
    }

    /// Which match is selected, if one is.
    pub fn found_current(&mut self) -> Option<usize> {
        let selection = self.selection.clone();
        self.found().iter().position(|r| *r == selection)
    }

    /// Select the next match after the selection (or before it, going
    /// back), round from the end to the start, and say which it is.
    /// `None` when there are none.
    pub fn find_step(&mut self, forward: bool) -> Option<usize> {
        let found = self.found();
        if found.is_empty() {
            return None;
        }
        let Range { start, end } = self.selection.clone();
        let at = if forward {
            found.iter().position(|r| r.start >= end).unwrap_or(0)
        } else {
            found.iter().rposition(|r| r.end <= start).unwrap_or(found.len() - 1)
        };
        self.set_selection(found[at].clone());
        Some(at)
    }

    /// When the paragraph being written is set again in full.
    pub fn set_retypeset(&mut self, retypeset: Retypeset) {
        self.retypeset = retypeset;
        self.retypeset_now();
    }

    pub fn retypeset(&self) -> Retypeset {
        self.retypeset
    }

    /// Whether a paragraph has been typed into since it was set in full.
    pub fn is_holding(&self) -> bool {
        self.holding.is_some()
    }

    /// Set the paragraph being written again in full now (after a pause,
    /// say), if it's waiting.
    pub fn retypeset_now(&mut self) {
        if self.holding.take().is_some() {
            self.layout();
        }
    }

    /// Which paragraph byte `at` is in, counting the text's line ends.
    fn paragraph_index(&self, at: usize) -> usize {
        self.flat[..at.min(self.flat.len())].matches('\n').count()
    }

    /// Whether `typed`, just put in at `at` in paragraph `paragraph` (which
    /// was `lines_before` lines), ends what [`Retypeset`] waits for.
    fn time_to_retypeset(&self, typed: &str, at: usize, paragraph: usize, lines_before: usize) -> bool {
        let ends_word = |c: char| c.is_whitespace() || ",.;:!?)]}\u{201D}\u{2019}".contains(c);
        match self.retypeset {
            Retypeset::EveryKey => true,
            Retypeset::Word => typed.chars().any(ends_word),
            Retypeset::Sentence => {
                typed.chars().any(char::is_whitespace)
                    && self.flat[..at]
                        .trim_end_matches(|c: char| "\"'\u{201D}\u{2019})]".contains(c))
                        .ends_with(['.', '!', '?', ';', ':'])
            }
            Retypeset::Line => self.display.lines_of(paragraph) > lines_before,
        }
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked
    }

    /// What an input method that composes is in the middle of: `text`
    /// replaces the marked text (or the selection, if none), is marked, and
    /// `selected` (byte offsets within `text`) is selected.
    pub fn set_marked_text(&mut self, text: &str, selected: Range<usize>) {
        let range = self.marked.unwrap_or(self.selection);
        if self.marked.is_none() && self.typed_to != Some(range.start) {
            self.buffer.end();
        }
        self.buffer.begin(step::TYPE, true);
        let (start, added) = self.splice(range, text);
        self.marked = (added > 0).then_some(Range {
            start,
            end: start + added,
        });
        self.typed_to = Some(start + added);
        let inside = |at: usize| {
            let mut at = start + at.min(added);
            while !self.flat.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        self.selection = Range {
            start: inside(selected.start),
            end: inside(selected.end),
        };
    }

    /// Keep the marked text as it is, unmarked.
    pub fn unmark_text(&mut self) {
        if let Some(m) = self.marked.take() {
            self.selection = Range {
                start: m.end,
                end: m.end,
            };
        }
    }

    // Moving

    /// The grapheme boundary `count` clusters away from `offset` (negative
    /// is back), clamped to the text.
    pub fn offset_by_clusters(&self, offset: usize, count: isize) -> usize {
        let i = self.boundaries.partition_point(|&b| b < offset) as isize;
        let j = (i + count).clamp(0, self.boundaries.len() as isize - 1);
        self.boundaries[j as usize]
    }

    /// The `edge` of a `unit` `count` away from `offset` (negative is
    /// back), stopping at the text's ends: option-arrow is
    /// `(Unit::Word, Edge::End, 1)` forward and `(Unit::Word, Edge::Start,
    /// -1)` back. Lands on a grapheme boundary, rounding the way it moves.
    pub fn offset_by_units(&self, offset: usize, unit: Unit, edge: Edge, count: isize) -> usize {
        let mut at = self
            .clamp(Range {
                start: offset,
                end: offset,
            })
            .start;
        for _ in 0..count.unsigned_abs() {
            let next = if count > 0 {
                self.buffer.next_boundary(at, unit, edge)
            } else {
                self.buffer.prev_boundary(at, unit, edge)
            }
            .expect("clamped to the text, on a char boundary");
            match next {
                Some(b) => at = b,
                None => {
                    at = if count > 0 { self.len() } else { 0 };
                    break;
                }
            }
        }
        if count > 0 {
            self.boundary_at_or_after(at)
        } else {
            self.boundary_at_or_before(at)
        }
    }

    /// The `unit` holding `offset`, widened to whole grapheme clusters: the
    /// word a double click selects, say. `None` between units.
    pub fn unit_range_at(&self, offset: usize, unit: Unit) -> Option<Range<usize>> {
        let at = self
            .clamp(Range {
                start: offset,
                end: offset,
            })
            .start;
        let r = self
            .buffer
            .unit_range_at(at, unit)
            .expect("clamped to the text, on a char boundary")?;
        Some(Range {
            start: self.boundary_at_or_before(r.start),
            end: self.boundary_at_or_after(r.end),
        })
    }

    /// The place `lines` lines up (negative) or down from `at`, nearest
    /// `goal_x` (or the cursor's own x). `None` past the first or last line.
    pub fn place_by_lines(&self, at: Place, lines: isize, goal_x: Option<i64>) -> Option<Place> {
        self.display.place_by_lines(at, lines, goal_x)
    }

    // Geometry, from the display

    /// The text as set, and where everything in it is.
    pub fn display(&self) -> &Display {
        &self.display
    }

    /// Where the cursor stands at `at`; see [`Display::caret_rect`].
    pub fn caret_rect(&self, at: Place) -> Rect {
        self.display.caret_rect(at)
    }

    /// The place beside `at` on the page, to its right or left: what an
    /// arrow key moves to. See [`Display::place_beside`].
    pub fn place_beside(&self, at: Place, right: bool) -> Option<Place> {
        self.display.place_beside(at, right)
    }

    /// The stretches of the text set in a direction of their own.
    pub fn isolates(&self) -> Vec<Isolate> {
        self.buffer.isolates()
    }

    /// The place under (`x`, `y`); see [`Display::closest_place`].
    pub fn closest_place(&self, x: i64, y: i64) -> Place {
        self.display.closest_place(x, y)
    }

    /// The rectangles covering `range`; see [`Display::selection_rects`].
    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Rect> {
        self.display.selection_rects(range)
    }

    /// The text as set. Never empty: an empty text is one empty line.
    pub fn lines(&self) -> &[Line] {
        self.display.lines()
    }

    /// The lines' heights added up.
    pub fn height(&self) -> i64 {
        self.display.height()
    }

    pub fn width(&self) -> i64 {
        self.display.width()
    }

    /// Set the text again `width` scaled points wide.
    pub fn set_width(&mut self, width: i64) {
        self.display.set_width(width, &self.flat, &self.buffer.isolates());
    }

    /// How every paragraph's lines sit across the width (the whole text's,
    /// not kept in it: the host keeps it).
    pub fn set_align(&mut self, align: crate::layout::Align) {
        if align != self.display.align() {
            self.display.set_align(align);
            self.layout();
        }
    }

    pub fn align(&self) -> crate::layout::Align {
        self.display.align()
    }

    /// How each kind of paragraph is set (the host keeps it, as alignment).
    pub fn set_preset(&mut self, preset: Preset) {
        if preset != self.display.preset() {
            self.display.set_preset(preset);
            self.layout();
        }
    }

    pub fn preset(&self) -> Preset {
        self.display.preset()
    }

    /// Whether Markdown's markers take no room: for print, where they
    /// aren't drawn (the host keeps it, as alignment).
    pub fn set_markers_hidden(&mut self, hidden: bool) {
        if self.display.set_markers_hidden(hidden) {
            self.layout();
        }
    }

    // Markdown's inline marks

    /// The fonts for bold and italic (the host keeps them, as the font).
    /// Without one, that face is the regular one, slanted or thickened
    /// when drawn.
    pub fn set_faces(&mut self, faces: crate::display::Faces) {
        self.display.set_faces(faces);
        self.layout();
    }

    /// The url of the link whose text (or markers) `at` is in, if any.
    pub fn link_at(&self, at: usize) -> Option<String> {
        self.display
            .spans()
            .iter()
            .filter(|s| s.mark == InlineMark::Link && s.range.start <= at && at < s.range.end)
            .find_map(|s| s.url.clone())
            .map(|u| self.text()[u].to_string())
    }

    /// Mark the selection `mark`, or unmark it: ⌘B, ⌘I and ⌘K.
    ///
    /// Inside a span of that mark already (the selection between its
    /// markers), its markers come off. Otherwise the selection, less any
    /// spaces at its ends, is wrapped in them and stays selected; with
    /// nothing selected, the markers go in with the cursor between them.
    /// A link's text is wrapped as `[text]()`, the cursor left in the
    /// parentheses for its url. One step, undone at once.
    ///
    /// With nothing selected it's for the typing to come, so at the end of
    /// a span the cursor steps out past its closing marker instead (spaces
    /// just typed go out with it), and markers with nothing between them
    /// yet are taken away.
    pub fn toggle_mark(&mut self, mark: InlineMark) {
        if self.leave_mark(mark) {
            return;
        }
        let sel = self.selection;
        let text = self.text().to_string();
        let found = self
            .display
            .spans()
            .iter()
            .filter(|s| s.mark == mark && s.markers.len() == 2)
            .filter(|s| s.markers[0].end <= sel.start && sel.end <= s.markers[1].start)
            .min_by_key(|s| s.range.len())
            .cloned();
        self.begin_step(step::EDIT);
        if let Some(span) = found {
            let (open, close) = (span.markers[0].clone(), span.markers[1].clone());
            self.replace(Range { start: close.start, end: close.end }, "");
            self.replace(Range { start: open.start, end: open.end }, "");
            let shift = open.len();
            self.set_selection(Range { start: sel.start - shift, end: sel.end - shift });
        } else {
            let (before, after) = match mark {
                InlineMark::Strong => ("**", "**"),
                InlineMark::Emphasis => ("*", "*"),
                InlineMark::Link => ("[", "]()"),
                InlineMark::Superscript => ("^", "^"),
                InlineMark::Subscript => ("~", "~"),
            };
            // The marks hug the text: spaces at the selection's ends stay out.
            let picked = &text[sel.start..sel.end];
            let start = sel.start + (picked.len() - picked.trim_start().len());
            let end = (sel.end - (picked.len() - picked.trim_end().len())).max(start);
            self.replace(Range { start: end, end }, after);
            self.replace(Range { start, end: start }, before);
            let inner = Range { start: start + before.len(), end: end + before.len() };
            if mark == InlineMark::Link && inner.start != inner.end {
                // Into the parentheses, for the url.
                let at = inner.end + 2;
                self.set_selection(Range { start: at, end: at });
            } else {
                self.set_selection(inner);
            }
        }
        self.end_step();
        // Marks change how the line is set: set it in full now.
        if self.is_holding() {
            self.retypeset_now();
        }
    }

    /// Step out of the `mark` the cursor is at the end of, or take away its
    /// empty markers. False if the cursor is at neither.
    ///
    /// Read from the text, not the spans: `**bold **` isn't bold until its
    /// space is out, and `****` is nothing at all.
    fn leave_mark(&mut self, mark: InlineMark) -> bool {
        let (sign, len) = match mark {
            InlineMark::Strong => ('*', 2),
            InlineMark::Emphasis => ('*', 1),
            InlineMark::Superscript => ('^', 1),
            InlineMark::Subscript => ('~', 1),
            InlineMark::Link => return false,
        };
        let Range { start: at, end } = self.selection;
        if at != end {
            return false;
        }
        let text = self.text().to_string();
        let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
        let (before, after) = (&text[line..at], &text[at..]);
        // A run of three is both bold and italic.
        let run = after.len() - after.trim_start_matches(sign).len();
        let marked = if len == 2 { run == 2 || run == 3 } else { run == 1 || (sign == '*' && run == 3) };
        if !marked {
            return false;
        }
        let opened = before.len() - before.trim_end_matches(sign).len();
        if opened == run {
            self.begin_step(step::EDIT);
            self.replace(Range { start: at - len, end: at + len }, "");
            self.end_step();
        } else {
            let typed = before.trim_end_matches([' ', '\t']);
            let ends_span = (self.display.spans().iter())
                .any(|s| s.mark == mark && s.markers.len() == 2 && s.markers[1].start == at);
            if !ends_span && !closes(typed, sign, run) {
                return false;
            }
            let spaces = before[typed.len()..].to_string();
            let marker = sign.to_string().repeat(len);
            self.begin_step(step::EDIT);
            if !spaces.is_empty() {
                self.replace(Range { start: at - spaces.len(), end: at + len }, &format!("{marker}{spaces}"));
            }
            let out = at + len;
            self.set_selection(Range { start: out, end: out });
            self.end_step();
        }
        if self.is_holding() {
            self.retypeset_now();
        }
        true
    }

    /// Room for paragraphs, by the byte they start at: each at least that
    /// tall (scaled points), the extra below its lines. Replaces what was
    /// given before.
    pub fn set_room(&mut self, room: &[(usize, i64)]) {
        let by_paragraph = room.iter().map(|&(at, h)| (self.paragraph_index(at), h)).collect();
        if self.display.set_room(by_paragraph) {
            self.layout();
        }
    }

    // UTF-16, for platforms that count in it

    /// The UTF-16 offset of byte `offset` (clamped, and moved back to the
    /// start of its character).
    pub fn to_utf16(&self, offset: usize) -> usize {
        let mut at = offset.min(self.len());
        while !self.flat.is_char_boundary(at) {
            at -= 1;
        }
        self.utf16_of_byte[at] as usize
    }

    /// The byte offset of UTF-16 offset `units` (clamped, and moved back
    /// off the middle of a surrogate pair).
    pub fn from_utf16(&self, units: usize) -> usize {
        self.byte_of_utf16[units.min(self.len_utf16())]
    }

    // Inside

    /// `range`, put in order, clamped to the text and moved back to whole
    /// characters.
    fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let len = self.len();
        let floor = |at: usize| {
            let mut at = at.min(len);
            while !self.flat.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        // A document's opening break stays.
        let least = usize::from(self.document).min(len);
        let (a, b) = (floor(range.start).max(least), floor(range.end).max(least));
        Range {
            start: a.min(b),
            end: a.max(b),
        }
    }

    /// Put `text` in place of `range` in the buffer and set the text again.
    /// Returns where it went and how many bytes it came to.
    fn splice(&mut self, range: Range<usize>, text: &str) -> (usize, usize) {
        let range = self.clamp(range);
        let text = line_ends(text);
        // Typed at the cursor, text goes to the cursor's side. Typed or
        // pasted over text, it goes where that text began: in the isolate
        // its first character was in, if any of that isolate is left.
        let typed = range.start == range.end
            && self.selection.start == self.selection.end
            && range.start == self.selection.end;
        let began = (range.start < range.end).then(|| self.home(range.start, Affinity::Downstream).map(|i| i.id));
        self.buffer
            .replace(range, "")
            .expect("the range is clamped to the buffer and to whole characters");
        let side = match began {
            None => typed.then_some(self.affinity),
            Some(began) => [Affinity::Upstream, Affinity::Downstream]
                .into_iter()
                .find(|&side| self.home(range.start, side).map(|i| i.id) == began),
        };
        let added = self.put(range.start, &text, side);
        self.layout();
        // The cursor stays with what was just typed: where its offset has
        // two places, the one that's the end of the text before it.
        self.affinity = Affinity::Upstream;
        (range.start, added)
    }

    /// The innermost isolate on `side` of byte `at`: the one holding the
    /// character before it (upstream) or after it (downstream).
    fn home(&self, at: usize, side: Affinity) -> Option<Isolate> {
        self.buffer
            .isolates()
            .into_iter()
            .filter(|i| match side {
                Affinity::Upstream => i.range.start < at && at <= i.range.end,
                Affinity::Downstream => i.range.start <= at && at < i.range.end,
            })
            .min_by_key(|i| i.range.len())
    }

    /// The way text in `home` runs: the isolate's, or with none, the way
    /// the paragraph at `at` does.
    fn runs(&self, home: &Option<Isolate>, at: usize) -> Direction {
        if let Some(isolate) = home {
            return isolate.direction;
        }
        let text = self
            .buffer
            .read(0, self.buffer.len())
            .expect("the whole buffer is in bounds")
            .text
            .to_string();
        let from = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let to = text[at..].find('\n').map_or(text.len(), |i| at + i);
        if bidi::base(&text[from..to]) % 2 == 1 {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        }
    }

    /// Puts `text` in at `at`. Returns the bytes added.
    ///
    /// Typed at the cursor (`side` is the cursor's), it goes to the
    /// cursor's side: at an isolate's edge, into the isolate or outside
    /// it, as the cursor is. So a space typed after a Hebrew word stays
    /// with the word, and the cursor stays where it was going.
    ///
    /// A strong letter chooses for itself, unless the writer is holding
    /// the side or the cursor stays put ([`Editor::set_stays_put`]): one
    /// that runs against the cursor's side and with the
    /// other goes to the other. English typed at the end of a Hebrew
    /// phrase leaves the phrase, and takes the spaces at its end along:
    /// they were typed on the way out.
    ///
    /// Put in anywhere else (`side` is `None`), a strong letter at the
    /// edge of an isolate that runs its way joins it, and anything else
    /// goes outside.
    fn put(&mut self, at: usize, text: &str, side: Option<Affinity>) -> usize {
        let done = "the offset is clamped to the buffer and to whole characters";
        let strong = bidi::first_strong(text);
        let Some(side) = side.filter(|_| !text.contains('\n')) else {
            let home = strong.filter(|_| !text.contains('\n')).and_then(|direction| {
                self.buffer
                    .isolates()
                    .into_iter()
                    .filter(|i| (i.range.start == at || i.range.end == at) && i.direction == direction)
                    .min_by_key(|i| i.range.len())
            });
            return match home {
                Some(isolate) => self.buffer.insert_in(at, text, isolate.id),
                None => self.buffer.insert(at, text),
            }
            .expect(done);
        };
        let other = match side {
            Affinity::Upstream => Affinity::Downstream,
            Affinity::Downstream => Affinity::Upstream,
        };
        let (here, there) = (self.home(at, side), self.home(at, other));
        let apart = here.as_ref().map(|i| i.id) != there.as_ref().map(|i| i.id);
        let leaves = strong.is_some_and(|d| {
            !self.held && !self.stays_put && apart && self.runs(&here, at) != d && self.runs(&there, at) == d
        });
        if !leaves {
            return match here {
                Some(isolate) => self.buffer.insert_in(at, text, isolate.id),
                None => self.buffer.insert(at, text),
            }
            .expect(done);
        }
        // Out of `here`, and the spaces at its end with it: taken out,
        // and put back on the far side with the text.
        let mut from = at;
        if let (Affinity::Upstream, Some(left)) = (side, &here) {
            if left.range.end == at {
                let inside = self
                    .buffer
                    .read(left.range.start, at - left.range.start)
                    .expect("an isolate is in the buffer")
                    .text
                    .to_string();
                let kept = inside.trim_end_matches(' ').len();
                // Not all of it: an isolate of nothing but spaces goes.
                if kept > 0 {
                    from = left.range.start + kept;
                }
            }
        }
        let spaces = " ".repeat(at - from);
        if from < at {
            self.buffer.replace(Range { start: from, end: at }, "").expect(done);
        }
        let all = format!("{spaces}{text}");
        // `there` may have gone with the spaces' isolate; look again.
        let there = if from < at { self.home(from, Affinity::Downstream) } else { there };
        match there.filter(|i| i.range.start <= from && from <= i.range.end) {
            Some(isolate) => self.buffer.insert_in(from, &all, isolate.id),
            None => self.buffer.insert(from, &all),
        }
        .expect(done);
        text.len()
    }

    /// Makes isolates of the text that has none and wants them: each
    /// paragraph's stretches that run against it, as Unicode's algorithm
    /// finds them (see [`bidi::propose`]). What's in an isolate already
    /// is left as it is.
    fn propose(&mut self) {
        let text = self
            .buffer
            .read(0, self.buffer.len())
            .expect("the whole buffer is in bounds")
            .text
            .to_string();
        // An isolate is one paragraph's. One with a line end in it (Return
        // pressed inside it) is made one for each line it's on.
        for isolate in self.buffer.isolates() {
            let inside = &text[isolate.range.clone()];
            if !inside.contains('\n') {
                continue;
            }
            let _ = self.buffer.remove_isolate(isolate.id);
            let mut from = isolate.range.start;
            for piece in inside.split('\n') {
                // Not where its line now runs its way anyhow.
                let line_from = text[..from].rfind('\n').map_or(0, |i| i + 1);
                let line_to = text[from..].find('\n').map_or(text.len(), |i| from + i);
                let runs = if bidi::base(&text[line_from..line_to]) % 2 == 1 {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                };
                if !piece.trim().is_empty() && runs != isolate.direction {
                    let range = Range { start: from, end: from + piece.len() };
                    let _ = self.buffer.mark_isolate(range, isolate.direction);
                }
                from += piece.len() + 1;
            }
        }
        let mut start = 0;
        for paragraph in text.split('\n') {
            let end = start + paragraph.len();
            // Each step makes one isolate of more text than before, so
            // there are fewer steps than characters.
            for _ in 0..=paragraph.len() {
                let top: Vec<_> = self
                    .buffer
                    .isolates()
                    .into_iter()
                    .filter(|i| i.parent.is_none() && start <= i.range.start && i.range.end <= end)
                    .collect();
                let stretches: Vec<Stretch> = top
                    .iter()
                    .map(|i| Stretch {
                        range: i.range.start - start..i.range.end - start,
                        direction: i.direction,
                    })
                    .collect();
                let Some(proposal) = bidi::propose(paragraph, &stretches) else {
                    break;
                };
                for &i in &proposal.remove {
                    let _ = self.buffer.remove_isolate(top[i].id);
                }
                let range = Range {
                    start: start + proposal.mark.range.start,
                    end: start + proposal.mark.range.end,
                };
                if self.buffer.mark_isolate(range, proposal.mark.direction).is_err() {
                    break;
                }
            }
            start = end + 1;
        }
    }

    fn boundary_at_or_before(&self, offset: usize) -> usize {
        let i = self.boundaries.partition_point(|&b| b <= offset);
        self.boundaries[i.saturating_sub(1)]
    }

    fn boundary_at_or_after(&self, offset: usize) -> usize {
        let i = self.boundaries.partition_point(|&b| b < offset);
        self.boundaries[i.min(self.boundaries.len() - 1)]
    }

    fn boundary_before(&self, offset: usize) -> usize {
        let i = self.boundaries.partition_point(|&b| b < offset);
        self.boundaries[i.saturating_sub(1)]
    }

    /// Copy the buffer out, find its grapheme boundaries, and hand it to
    /// the display to set.
    fn layout(&mut self) {
        self.propose();
        self.flat = self
            .buffer
            .read(0, self.buffer.len())
            .expect("the whole buffer is in bounds")
            .text
            .to_string();
        self.index_utf16();
        self.boundaries = self
            .flat
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(self.flat.len()))
            .collect();
        if self.document {
            let kinds = self.buffer.paragraphs().into_iter().map(|p| p.kind).collect();
            self.display.set_kinds(kinds, true);
        } else {
            self.display.set_kinds(Vec::new(), false);
        }
        self.display.set_hold(self.hold_next.take());
        self.display.set(&self.flat, &self.buffer.isolates());
        self.display.set_hold(None);
        self.refresh_marks();
        if let Some(find) = &mut self.find {
            find.found = None;
        }
    }

    fn index_utf16(&mut self) {
        let text = &self.flat;
        let mut of_byte = vec![0u32; text.len() + 1];
        let mut of_unit = Vec::with_capacity(text.len() + 1);
        let mut units = 0u32;
        for (i, c) in text.char_indices() {
            of_byte[i] = units;
            for _ in 0..c.len_utf16() {
                of_unit.push(i);
            }
            units += c.len_utf16() as u32;
        }
        of_byte[text.len()] = units;
        of_unit.push(text.len());
        self.utf16_of_byte = of_byte;
        self.byte_of_utf16 = of_unit;
    }
}

/// `text` with every line end a `\n`.
fn line_ends(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

/// A buffer's strokes as bytes, as [`Editor::ink`] gives them, for a
/// text no editor shows: numbered from 1 in order, oldest first, since ids are an
/// editor's. Strokes whose text is gone aren't kept.
pub fn ink_of(buffer: &Buffer) -> Vec<u8> {
    let mut saved = Vec::new();
    for (key, span) in buffer.strokes() {
        let Some(read) = ink::from_fields(|k| buffer.field(key, k)) else { continue };
        let beside = match buffer.field(key, "beside") {
            Some(Value::Int(b)) => b,
            _ => 0,
        };
        let (start, end) = match span {
            None => (0, 0),
            Some(None) => continue,
            Some(Some(r)) => {
                let start = r.start + usize::from(beside & BREAK_BEFORE != 0);
                let end = r.end - usize::from(beside & BREAK_AFTER != 0);
                (start, end.max(start))
            }
        };
        saved.push(Saved {
            id: saved.len() as u64 + 1,
            start,
            end,
            stroke: read.stroke,
            binding: read.binding,
            shape: read.shape,
            confidence: read.confidence,
            reference: read.reference,
        });
    }
    ink::save(&saved)
}

/// How many of a buffer's strokes have their text there (or are on none).
pub fn stroke_count_of(buffer: &Buffer) -> usize {
    buffer.strokes().into_iter().filter(|(_, span)| !matches!(span, Some(None))).count()
}

/// Whether a run of `run` signs after `typed` closes just what `typed`
/// leaves open. A run with text right before it closes what's open, if
/// anything is; else, with text right after it, it opens.
fn closes(typed: &str, sign: char, run: usize) -> bool {
    let mut open = 0;
    let mut at = 0;
    while let Some(found) = typed[at..].find(sign) {
        let start = at + found;
        let end = typed.len() - typed[start..].trim_start_matches(sign).len();
        let text = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
        if open > 0 && text(typed[..start].chars().next_back()) {
            open -= open.min(end - start);
        } else if text(typed[end..].chars().next()) {
            open += end - start;
        }
        at = end;
    }
    open == run
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::PT;

    fn editor(text: &str, width: i64) -> Editor {
        let inter =
            Font::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        Editor::new(text, Arc::new(inter), vec![], 17 * PT, 24 * PT, width * PT)
    }

    fn r(start: usize, end: usize) -> Range<usize> {
        Range { start, end }
    }

    fn document(text: &str) -> Editor {
        let mut e = editor(text, 300);
        e.set_document(true);
        e
    }

    fn kinds(e: &Editor) -> Vec<(Kind, String)> {
        e.blocks().iter().map(|b| (b.kind, e.text()[b.range].to_string())).collect()
    }

    fn k(kind: Kind, s: &str) -> (Kind, String) {
        (kind, s.to_string())
    }

    #[test]
    fn a_document_opens_with_a_break_nobody_can_reach() {
        let mut e = document("Title\nbody");
        assert_eq!(e.text(), "\nTitle\nbody");
        // Two paragraphs show, not three; the first place is 1.
        assert_eq!(e.blocks().len(), 2);
        assert_eq!(e.lines().len(), 2);
        e.set_selection(r(0, 0));
        assert_eq!(e.selection(), r(1, 1));
        e.delete_backward();
        assert_eq!(e.text(), "\nTitle\nbody");
        // Typing over everything leaves the break.
        e.replace(r(0, 11), "x");
        assert_eq!(e.text(), "\nx");
        // An empty document is one empty line.
        let empty = document("");
        assert_eq!((empty.text(), empty.lines().len(), empty.selection()), ("\n", 1, r(1, 1)));
    }

    #[test]
    fn a_heading_is_set_larger_and_its_kind_follows_the_writer() {
        let mut e = document("Title\nbody");
        e.set_selection(r(3, 3));
        e.set_kind(Kind::Heading(1));
        assert_eq!(kinds(&e), [k(Kind::Heading(1), "Title"), k(Kind::Text, "body")]);
        let (title, body) = (&e.lines()[0], &e.lines()[1]);
        assert_eq!((title.size, body.size), (17 * PT * 3 / 2, 17 * PT));
        assert!(title.height > body.height);

        // Return at the heading's end: plain text under it.
        e.set_selection(r(6, 6));
        e.replace(r(6, 6), "\n");
        assert_eq!(kinds(&e), [k(Kind::Heading(1), "Title"), k(Kind::Text, ""), k(Kind::Text, "body")]);
        assert_eq!(e.kind(), Kind::Text);

        // Backspace at a heading's start makes it plain, and only then joins.
        e.set_selection(r(1, 1));
        e.delete_backward();
        assert_eq!(kinds(&e)[0], k(Kind::Text, "Title"));
        assert_eq!(e.text(), "\nTitle\n\nbody");
        e.set_selection(r(8, 8));
        e.delete_backward();
        assert_eq!(e.text(), "\nTitle\nbody");
    }

    #[test]
    fn marks_wrap_and_unwrap_the_selection() {
        use crate::inline::Mark as M;
        let mut e = editor("creep after the first hour", 400);
        // Wrapped, the spaces at the ends left out; the words stay selected.
        e.set_selection(r(5, 12));
        e.toggle_mark(M::Strong);
        assert_eq!((e.text(), e.text_in(e.selection())), ("creep **after** the first hour", "after"));
        // Again, inside it: unwrapped, still selected.
        e.toggle_mark(M::Strong);
        assert_eq!((e.text(), e.selection()), ("creep after the first hour", r(6, 11)));
        // One step each.
        assert!(e.undo());
        assert_eq!(e.text(), "creep **after** the first hour");
        // Emphasis inside strong.
        e.set_selection(r(8, 13));
        e.toggle_mark(M::Emphasis);
        assert_eq!(e.text(), "creep ***after*** the first hour");
        let faces: Vec<_> = e.lines()[0].styles.iter().map(|g| (g.face, g.marker)).collect();
        assert!(faces.contains(&(crate::inline::Face::BoldItalic, false)), "{faces:?}");
        // Nothing selected: the markers go in, the cursor between them.
        let mut e = editor("a ", 400);
        e.set_selection(r(2, 2));
        e.toggle_mark(M::Emphasis);
        assert_eq!((e.text(), e.selection()), ("a **", r(3, 3)));
    }

    #[test]
    fn scripts_are_set_smaller_and_off_the_line() {
        use crate::inline::Script;
        let e = editor("x^2^ H~2~O x2", 4000);
        let line = &e.lines()[0];
        let of = |script: Script| {
            line.glyphs.iter().zip(&line.styles).find(|(_, s)| s.script == script && !s.marker).map(|(g, _)| *g).unwrap()
        };
        let (sup, sub) = (of(Script::Super), of(Script::Sub));
        // The plain "2" at the end, for comparison.
        let plain = *line.glyphs.last().unwrap();
        assert_eq!((sup.id, sub.id), (plain.id, plain.id));
        assert!(sup.advance < plain.advance && sub.advance < plain.advance);
        assert!(sup.y < plain.y && sub.y > plain.y, "raised and lowered: {} {} {}", sup.y, sub.y, plain.y);
        // And the line is no taller for them.
        assert_eq!(line.height, editor("x2 H2O x2", 4000).lines()[0].height);
    }

    #[test]
    fn hidden_markers_take_no_room() {
        let mut e = editor("creep **after** the [first](https://ex.org) hour", 4000);
        let width = |e: &Editor| e.lines()[0].width;
        let shown = width(&e);
        e.set_markers_hidden(true);
        let hidden = width(&e);
        assert!(hidden < shown, "{hidden} < {shown}");
        // The marks are still read: bold stays bold, the link a link.
        let line = &e.lines()[0];
        assert!(line.styles.iter().any(|g| g.face == crate::inline::Face::Bold && !g.marker));
        assert!(line.styles.iter().any(|g| g.link));
        // Every marker glyph is set with no advance.
        for (g, s) in line.glyphs.iter().zip(&line.styles) {
            if s.marker {
                assert_eq!(g.advance, 0, "{g:?}");
            }
        }
        // A line with hidden markers is as tall as one without.
        let mut plain = editor("creep after the first hour", 4000);
        plain.set_markers_hidden(true);
        assert_eq!(e.lines()[0].height, plain.lines()[0].height);
        // And back.
        e.set_markers_hidden(false);
        assert_eq!(width(&e), shown);
    }

    #[test]
    fn a_link_wraps_its_text_and_waits_for_its_url() {
        use crate::inline::Mark as M;
        let mut e = editor("see the paper", 400);
        e.set_selection(r(4, 13));
        e.toggle_mark(M::Link);
        assert_eq!((e.text(), e.selection()), ("see [the paper]()", r(16, 16)));
        e.replace(r(16, 16), "https://ex.org");
        assert_eq!(e.link_at(6).as_deref(), Some("https://ex.org"));
        assert_eq!(e.link_at(1), None);
        let link: Vec<bool> = e.lines()[0].styles.iter().map(|g| g.link).collect();
        assert!(link.iter().any(|&l| l) && !link[0]);
    }

    #[test]
    fn shorthand_and_a_selection_set_kinds() {
        let mut e = document("");
        for c in ["#", "#", " "] {
            let at = e.selection().start;
            e.replace(r(at, at), c);
        }
        assert_eq!((e.text(), e.kind(), e.selection()), ("\n", Kind::Heading(2), r(1, 1)));
        // Only at a paragraph's start, and only in plain text.
        e.replace(r(1, 1), "a > ");
        assert_eq!((e.text(), e.kind()), ("\na > ", Kind::Heading(2)));

        // Every paragraph the selection touches.
        let mut e = document("one\ntwo\nthree");
        e.set_selection(r(2, 6));
        e.set_kind(Kind::Quote);
        assert_eq!(kinds(&e), [k(Kind::Quote, "one"), k(Kind::Quote, "two"), k(Kind::Text, "three")]);
    }

    #[test]
    fn return_carries_code_on_and_an_empty_line_ends_it() {
        let mut e = document("let x;");
        e.set_kind(Kind::Code);
        e.set_selection(r(7, 7));
        e.replace(r(7, 7), "\n");
        assert_eq!(kinds(&e), [k(Kind::Code, "let x;"), k(Kind::Code, "")]);
        e.replace(r(8, 8), "\n");
        assert_eq!(kinds(&e), [k(Kind::Code, "let x;"), k(Kind::Text, "")]);
        assert_eq!(e.text(), "\nlet x;\n");
    }

    #[test]
    fn a_word_wider_than_the_page_breaks_inside_itself() {
        let long = "asdf".repeat(16);
        for document in [false, true] {
            let mut e = editor(&format!("short {long} words"), 200);
            if document {
                e.set_document(true);
                e.set_kind_at(1, Kind::Heading(1));
            }
            assert!(e.lines().len() > 2);
            assert!(e.lines().iter().all(|l| l.width <= 200 * PT), "no line runs past the page");
            // Every place is still on the page, and the text is whole.
            let last = e.len();
            assert!(e.caret_rect(Place::downstream(last)).x <= 200 * PT);
            assert!(e.text().ends_with(" words"));
        }
        // A word that fits is never broken.
        let e = editor("the quick brown fox jumps over the lazy dog", 120);
        let starts: Vec<usize> = e.lines().iter().map(|l| l.start).collect();
        assert!(starts[1..].iter().all(|&at| e.text()[..at].ends_with(' ')), "lines start after a space");
    }

    #[test]
    fn a_section_moves_with_its_subsections_and_keeps_its_mark() {
        let text = "One\none's text\nSub\nsub's text\nTwo\ntwo's text\n";
        let mut e = editor(text, 300);
        let at = |e: &Editor, word: &str| e.text().find(word).unwrap();
        let one = e.mark_section(at(&e, "One"), 1).unwrap();
        let sub = e.mark_section(at(&e, "Sub"), 2).unwrap();
        let two = e.mark_section(at(&e, "Two"), 1).unwrap();
        assert_eq!(e.section_range(one), Some(r(0, at(&e, "Two"))));
        assert_eq!(e.section_range(sub), Some(r(at(&e, "Sub"), at(&e, "Two"))));

        // Two goes above One; One takes Sub along.
        e.move_section(two, 0).unwrap();
        assert_eq!(e.text(), "Two\ntwo's text\nOne\none's text\nSub\nsub's text\n");
        assert_eq!(e.selection(), r(0, 0));
        let levels: Vec<(usize, u8)> = e.sections().iter().map(|s| (s.at, s.level)).collect();
        assert_eq!(levels, [(0, 1), (at(&e, "One"), 1), (at(&e, "Sub"), 2)]);
        assert_eq!(e.section_range(one), Some(r(at(&e, "One"), e.len())));

        // And back: One, with Sub, to the top.
        e.move_section(one, 0).unwrap();
        assert_eq!(e.text(), text);
        assert_eq!(e.section_range(sub), Some(r(at(&e, "Sub"), at(&e, "Two"))));

        // Into itself does nothing; a section that's gone is an error.
        let before = e.text().to_string();
        e.move_section(one, 5).unwrap();
        assert_eq!(e.text(), before);
        e.mark_section(at(&e, "Sub"), 0).unwrap();
        assert_eq!(e.move_section(sub, 0), Err(BufferError::NoSuchSection));
        assert_eq!(e.sections().len(), 2);
    }

    #[test]
    fn typing_and_deleting_by_cluster() {
        let mut e = editor("", 300);
        // e + accent: 3 bytes; the emoji: 4; the family: 18.
        e.replace(r(0, 0), "e\u{301}😀👨‍👩‍👧");
        assert_eq!(e.selection(), r(25, 25));
        e.delete_backward(); // the family, all of it
        assert_eq!(e.text(), "e\u{301}😀");
        e.delete_backward(); // the emoji
        e.delete_backward(); // e and its accent
        assert_eq!(e.text(), "");
        e.delete_backward();
        assert_eq!(e.text(), "");
    }

    #[test]
    fn selections_widen_to_whole_clusters() {
        // The family is bytes 1..19; the girl starts at 15.
        let mut e = editor("a👨‍👩‍👧b", 300);
        e.set_selection(r(15, 19));
        assert_eq!(e.selection(), r(1, 19));
        e.delete_backward();
        assert_eq!(e.text(), "ab");
        e.set_selection(r(1, 1));
        assert_eq!(e.selection(), r(1, 1));
    }

    #[test]
    fn marked_text_composes_and_commits() {
        let mut e = editor("ab", 300);
        e.set_selection(r(1, 1));
        e.set_marked_text("k", r(1, 1));
        e.set_marked_text("か", r(3, 3));
        e.set_marked_text("漢字", r(6, 6));
        assert_eq!(e.text(), "a漢字b");
        assert_eq!(e.marked(), Some(r(1, 7)));
        e.unmark_text();
        assert_eq!((e.marked(), e.selection()), (None, r(7, 7)));
    }

    #[test]
    fn utf16_offsets_both_ways() {
        // a: 1 byte, 1 unit; é: 2 bytes, 1 unit; 😀: 4 bytes, 2 units.
        let e = editor("aé😀b", 300);
        assert_eq!([0, 1, 3, 7, 8].map(|b| e.to_utf16(b)), [0, 1, 2, 4, 5]);
        assert_eq!([0, 1, 2, 4, 5].map(|u| e.from_utf16(u)), [0, 1, 3, 7, 8]);
        // Inside the emoji, either way, is its start.
        assert_eq!(e.from_utf16(3), 3);
        assert_eq!(e.to_utf16(5), 2);
        assert_eq!((e.len_utf16(), e.from_utf16(99), e.to_utf16(99)), (5, 8, 5));
    }

    #[test]
    fn set_text_keeps_the_cursor_in_bounds() {
        let mut e = editor("hello world", 300);
        e.set_selection(r(11, 11));
        e.set_text("hi");
        assert_eq!((e.text(), e.selection()), ("hi", r(2, 2)));
        e.set_text("one\r\ntwo\rthree");
        assert_eq!(e.text(), "one\ntwo\nthree");
        assert_eq!(e.lines().len(), 3);
    }

    #[test]
    fn moves_by_words() {
        let e = editor("one two  three", 300);
        assert_eq!(e.offset_by_units(0, Unit::Word, Edge::End, 1), 3);
        assert_eq!(e.offset_by_units(0, Unit::Word, Edge::End, 2), 7);
        assert_eq!(e.offset_by_units(0, Unit::Word, Edge::End, 9), e.len());
        assert_eq!(e.offset_by_units(10, Unit::Word, Edge::Start, -1), 9);
        assert_eq!(e.offset_by_units(10, Unit::Word, Edge::Start, -2), 4);
        assert_eq!(e.offset_by_units(10, Unit::Word, Edge::Start, -9), 0);
        assert_eq!(e.offset_by_units(5, Unit::Word, Edge::End, 0), 5);
    }

    #[test]
    fn unit_moves_land_on_clusters() {
        // Vim's word ends between the e and its combining accent; the
        // cursor can't, so it goes on past the cluster.
        let e = editor("e\u{301}x y", 300);
        assert_eq!(e.offset_by_units(0, Unit::VimWord, Edge::End, 1), 3);
        assert_eq!(
            e.unit_range_at(0, Unit::VimWord),
            Some(Range { start: 0, end: 3 })
        );
    }

    #[test]
    fn selects_a_word_or_a_paragraph() {
        let e = editor("first line\nstill first\n\nsecond", 300);
        assert_eq!(
            e.unit_range_at(2, Unit::Word),
            Some(Range { start: 0, end: 5 })
        );
        assert_eq!(e.unit_range_at(5, Unit::Word), None);
        assert_eq!(
            e.unit_range_at(13, Unit::Paragraph).map(|r| r.start),
            Some(0)
        );
        assert_eq!(e.offset_by_units(0, Unit::Paragraph, Edge::Start, 1), 24);
    }

    fn hebrew(text: &str) -> Editor {
        let inter =
            Font::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        let noto =
            Font::from_bytes(include_bytes!("../fonts/NotoSansHebrew-Regular.ttf").to_vec()).unwrap();
        Editor::new(text, Arc::new(inter), vec![Arc::new(noto)], 17 * PT, 24 * PT, 300 * PT)
    }

    /// Each isolate's text.
    fn isolated(e: &Editor) -> Vec<&str> {
        e.buffer.isolates().iter().map(|i| &e.flat[i.range.clone()]).collect()
    }

    /// Types `text` a character at a time, as a keyboard does.
    fn type_in(e: &mut Editor, text: &str) {
        for c in text.chars() {
            let at = e.selection();
            e.replace(at, c.encode_utf8(&mut [0; 4]));
        }
    }

    #[test]
    fn hebrew_in_english_text_is_isolated_as_it_comes() {
        // Loaded: the algorithm's stretches become isolates.
        let e = hebrew("abc אבג דהו def\nאבג abc\nplain");
        assert_eq!(isolated(&e), ["אבג דהו", "abc"]);
        // Typed: a phrase is one isolate from its first letter on.
        let mut e = hebrew("say ");
        e.set_selection(r(4, 4));
        type_in(&mut e, "אבג");
        assert_eq!(isolated(&e), ["אבג"]);
        let id = e.buffer.isolates()[0].id;
        // A space stays with the word it was typed after.
        type_in(&mut e, " ");
        assert_eq!(isolated(&e), ["אבג "]);
        type_in(&mut e, "דהו ");
        assert_eq!(isolated(&e), ["אבג דהו "]);
        // English leaves the phrase, and the space before it goes too.
        type_in(&mut e, "end");
        assert_eq!((e.text(), isolated(&e)), ("say אבג דהו end", vec!["אבג דהו"]));
        assert_eq!(e.buffer.isolates()[0].id, id);
    }

    #[test]
    fn typing_never_sends_the_cursor_across_the_line() {
        // An English paragraph. Hebrew is typed leftwards from where it
        // starts; a space after it carries on leftwards.
        let mut e = hebrew("say ");
        e.set_selection(r(4, 4));
        let x = |e: &Editor| e.caret_rect(e.caret()).x;
        let start = x(&e);
        type_in(&mut e, "א");
        // The first letter is drawn at the cursor, and the cursor is on
        // its left.
        let after_one = x(&e);
        assert_eq!(after_one, start);
        type_in(&mut e, "בג");
        assert_eq!(x(&e), start);
        // Its right edge moved out as it grew; the cursor stayed.
        assert!(e.caret_rect(Place::downstream(4)).x > start);
        let right = e.caret_rect(Place::downstream(4)).x;
        type_in(&mut e, " ");
        // A space is more of the phrase: it goes in at the cursor, on the
        // Hebrew's left, and the Hebrew moves over for it. The cursor
        // hasn't moved, and it isn't on top of anything.
        assert_eq!(x(&e), start);
        assert!(e.caret_rect(Place::downstream(4)).x > right);
        let side = e.caret_side();
        assert_eq!((side.direction, side.choice, side.held), (Direction::RightToLeft, true, false));
        // English: it shows on the phrase's right, where English goes
        // on, and the cursor is after it.
        type_in(&mut e, "e");
        assert_eq!(e.text(), "say אבג e");
        assert_eq!(e.caret_side().direction, Direction::LeftToRight);
        assert!(x(&e) > e.caret_rect(Place::downstream(4)).x);
    }

    #[test]
    fn the_writer_can_hold_a_side() {
        // At the end of a Hebrew phrase, English leaves it...
        let mut e = hebrew("say אבג");
        e.set_caret(Place::upstream(10));
        assert_eq!(e.caret_side().direction, Direction::RightToLeft);
        type_in(&mut e, " x");
        assert_eq!(isolated(&e), ["אבג"]);
        // ...unless the side's held: then it's part of the phrase, and
        // set in it. The cursor's at the phrase's end, on its left; a
        // flip takes it to the other side of that spot, the end of the
        // English before, and a second brings it back, held.
        let mut e = hebrew("say אבג");
        e.set_caret(Place::upstream(10));
        let x = e.caret_rect(e.caret()).x;
        assert!(e.flip_side());
        assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (Place::upstream(4), x));
        assert_eq!(e.caret_side().direction, Direction::LeftToRight);
        assert!(e.flip_side());
        assert_eq!((e.caret(), e.caret_side().held), (Place::upstream(10), true));
        assert_eq!(e.kept_in().map(|i| i.range), Some(4..10));
        type_in(&mut e, " abc");
        assert_eq!((e.text(), isolated(&e)), ("say אבג abc", vec!["אבג abc"]));
        // Moving the cursor lets go.
        e.set_caret(Place::downstream(4));
        assert!(!e.caret_side().held);
        // Held on the English side of that spot, Hebrew typed there is
        // before the phrase, and not in it.
        let mut e = hebrew("say אבג");
        e.set_caret(Place::upstream(10));
        assert!(e.flip_side());
        type_in(&mut e, "ד");
        assert_eq!(e.text(), "say דאבג");
        assert_eq!(isolated(&e), ["ד", "אבג"]);
        // At the phrase's right, the flip is between "before its first
        // letter" and "after everything", and the cursor doesn't move.
        let mut e = hebrew("say אבג");
        e.set_caret(Place::downstream(10));
        let x = e.caret_rect(e.caret()).x;
        assert!(e.flip_side());
        assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (Place::downstream(4), x));
        assert_eq!(e.caret_side().direction, Direction::RightToLeft);
        // Where there's one side, there's nothing to flip.
        e.set_caret(Place::downstream(1));
        assert!(!e.flip_side());
    }

    #[test]
    fn a_touch_takes_the_keyboards_side() {
        // At the right of Hebrew that ends an English line.
        let mut e = hebrew("say אבג");
        e.set_caret(Place::downstream(10));
        // English keyboard: it's after everything already.
        assert!(!e.settle(Direction::LeftToRight));
        // Hebrew keyboard: before the Hebrew's first letter, same spot.
        let x = e.caret_rect(e.caret()).x;
        assert!(e.settle(Direction::RightToLeft));
        assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (Place::downstream(4), x));
        assert!(!e.caret_side().held);
        // And back with the English one.
        assert!(e.settle(Direction::LeftToRight));
        assert_eq!(e.caret(), Place::downstream(10));
        // A held side isn't taken away, and the middle of text has one.
        e.flip_side();
        assert!(!e.settle(Direction::LeftToRight));
        e.set_caret(Place::downstream(6));
        assert!(!e.settle(Direction::LeftToRight));
    }

    #[test]
    fn a_cursor_that_stays_put() {
        let mut e = hebrew("say ");
        e.set_stays_put(true);
        e.set_selection(r(4, 4));
        let x = |e: &Editor| e.caret_rect(e.caret()).x;
        let start = x(&e);
        type_in(&mut e, "אבג ");
        // A change of keyboard doesn't move it.
        assert!(!e.face(Direction::LeftToRight));
        // English goes in at the cursor: in the phrase, at its left end,
        // where the cursor was. It runs rightwards from there, pushing
        // the Hebrew along; the cursor is after it, still left of the
        // Hebrew.
        assert_eq!(x(&e), start);
        type_in(&mut e, "ab");
        assert_eq!((e.text(), isolated(&e)), ("say אבג ab", vec!["אבג ab"]));
        assert_eq!(e.caret_rect(Place::downstream(11)).x, start);
        assert!(x(&e) > start && x(&e) < e.caret_rect(Place::downstream(4)).x);
        // While it's in the phrase, the phrase is what's shown as holding
        // it.
        assert_eq!(e.kept_in().map(|i| &e.flat[i.range]), Some("אבג ab"));
        // The writer steps out, to the line's end, and there it's
        // English's side.
        e.set_caret(Place::downstream(13));
        assert_eq!(e.kept_in(), None);
        type_in(&mut e, " end");
        assert_eq!((e.text(), isolated(&e)), ("say אבג ab end", vec!["אבג ab"]));
        // Turned off, it's as before.
        e.set_stays_put(false);
        let mut e = hebrew("say אבג");
        e.set_caret(Place::upstream(10));
        type_in(&mut e, " x");
        assert_eq!(isolated(&e), ["אבג"]);
    }

    #[test]
    fn typing_over_text_goes_where_the_text_was() {
        // The last Hebrew word, selected and typed over. דהו is 11..17.
        let text = "say אבג דהו end";
        let over = |e: &mut Editor, with: &str| {
            e.set_selection(r(11, 17));
            let selection = e.selection();
            e.replace(selection, with);
        };
        // With a space and a digit: neither says a direction, and they
        // stay in the phrase the word was in.
        let mut e = hebrew(text);
        over(&mut e, " 7");
        assert_eq!((e.text(), isolated(&e)), ("say אבג  7 end", vec!["אבג  7"]));
        // With Hebrew: in the phrase.
        let mut e = hebrew(text);
        over(&mut e, "זחט");
        assert_eq!(isolated(&e), ["אבג זחט"]);
        // With English: it leaves, as English typed there would.
        let mut e = hebrew(text);
        over(&mut e, "x");
        assert_eq!((e.text(), isolated(&e)), ("say אבג x end", vec!["אבג"]));
        // Unless the cursor stays put: then it's in the phrase too.
        let mut e = hebrew(text);
        e.set_stays_put(true);
        over(&mut e, "x");
        assert_eq!((e.text(), isolated(&e)), ("say אבג x end", vec!["אבג x"]));
        // A whole phrase typed over is gone, and what replaces it is
        // wherever the phrase was: here, in the English.
        let mut e = hebrew(text);
        e.set_selection(r(4, 17));
        e.replace(r(4, 17), "7");
        assert_eq!((e.text(), isolated(&e)), ("say 7 end", vec![]));
        // Pasted at the cursor, text goes to the cursor's side like
        // anything typed.
        let mut e = hebrew(text);
        e.set_caret(Place::upstream(17));
        e.replace(r(17, 17), ", 12");
        assert_eq!(isolated(&e), ["אבג דהו, 12"]);
    }

    fn reopened(e: &mut Editor, text: &str) -> Editor {
        let inter =
            Font::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        let noto =
            Font::from_bytes(include_bytes!("../fonts/NotoSansHebrew-Regular.ttf").to_vec()).unwrap();
        let history = e.history();
        Editor::open(&history, "me", text, Arc::new(inter), vec![Arc::new(noto)], 17 * PT, 24 * PT, 300 * PT)
    }

    #[test]
    fn a_history_keeps_what_the_characters_cant_say() {
        // English held in a Hebrew phrase: nothing in the characters
        // says it's in there.
        let mut e = hebrew("say אבג");
        e.set_stays_put(true);
        e.set_caret(Place::upstream(10));
        type_in(&mut e, " abc");
        assert_eq!(isolated(&e), ["אבג abc"]);
        let x = e.caret_rect(Place::downstream(11)).x;
        // Made again from the text alone, the English is outside.
        let plain = hebrew("say אבג abc");
        assert_eq!(isolated(&plain), ["אבג"]);
        assert_ne!(plain.caret_rect(Place::downstream(11)).x, x);
        // Made again from its history, it's as it was left.
        let text = e.text().to_string();
        let mut back = reopened(&mut e, &text);
        assert_eq!((back.text(), isolated(&back)), ("say אבג abc", vec!["אבג abc"]));
        assert_eq!(back.buffer.isolates(), e.buffer.isolates());
        assert_eq!(back.caret_rect(Place::downstream(11)).x, x);
        // And it can be typed in, and kept again.
        back.set_caret(Place::upstream(14));
        back.flip_side();
        back.flip_side();
        type_in(&mut back, "d");
        assert_eq!(isolated(&back), ["אבג abcd"]);
        let text = back.text().to_string();
        assert_eq!(isolated(&reopened(&mut back, &text)), ["אבג abcd"]);
    }

    #[test]
    fn a_history_follows_text_changed_behind_its_back() {
        let mut e = hebrew("say אבג");
        e.set_stays_put(true);
        e.set_caret(Place::upstream(10));
        type_in(&mut e, " abc");
        let id = e.buffer.isolates()[0].id;
        // The text was edited somewhere that didn't have the history:
        // a word in front, a letter in the phrase.
        let back = reopened(&mut e, "do say אבdג abc now");
        assert_eq!(back.text(), "do say אבdג abc now");
        assert_eq!(isolated(&back), ["אבdג abc"]);
        assert_eq!(back.buffer.isolates()[0].id, id);
        // With no history at all, it's a new editor for the text.
        let inter =
            Font::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        let fresh = Editor::open(b"", "me", "say אבג", Arc::new(inter), vec![], 17 * PT, 24 * PT, 300 * PT);
        assert_eq!((fresh.text(), isolated(&fresh)), ("say אבג", vec!["אבג"]));
    }

    #[test]
    fn a_broken_line_is_no_choice_of_side() {
        // Two places, one at the end of a line and one at the start of
        // the next: nothing to do with direction.
        let mut e = editor("aaaa-bbbb-cccc-dddd", 60);
        let b = e.lines()[1].start;
        e.set_caret(Place::upstream(b));
        assert_ne!(e.caret_rect(Place::upstream(b)), e.caret_rect(Place::downstream(b)));
        assert!(!e.caret_side().choice);
        assert!(!e.flip_side());
    }

    #[test]
    fn changing_keyboard_turns_the_cursor() {
        let mut e = hebrew("say אבג");
        // After the Hebrew, with it. A Latin keyboard comes up: the
        // cursor goes to where Latin will show.
        e.set_caret(Place::upstream(10));
        let x = e.caret_rect(e.caret()).x;
        assert!(e.face(Direction::LeftToRight));
        assert_eq!(e.caret(), Place::downstream(10));
        assert!(e.caret_rect(e.caret()).x > x);
        // Back to Hebrew, and back it goes.
        assert!(e.face(Direction::RightToLeft));
        assert_eq!(e.caret(), Place::upstream(10));
        // It's already facing that way: nothing to do. Nor if it's held.
        assert!(!e.face(Direction::RightToLeft));
        e.flip_side();
        assert!(!e.face(Direction::RightToLeft));
    }

    #[test]
    fn return_in_an_isolate_makes_two() {
        let mut e = hebrew("say אבג דהו end");
        assert_eq!(isolated(&e), ["אבג דהו"]);
        // Between the two Hebrew words, after the space.
        e.set_selection(r(11, 11));
        type_in(&mut e, "\n");
        assert_eq!(e.text(), "say אבג \nדהו end");
        // The first line keeps its Hebrew as an isolate; the second
        // starts with Hebrew, so it's a Hebrew paragraph, with "end" in
        // it.
        assert_eq!(isolated(&e), ["אבג ", "end"]);
        assert!(e.buffer.isolates().iter().all(|i| !e.flat[i.range.clone()].contains('\n')));
    }

    #[test]
    fn a_letter_typed_into_a_hebrew_word_doesnt_move_it() {
        // אבג is bytes 4..10; the cursor goes between ב and ג.
        let mut e = hebrew("abc אבג def");
        let left = e.caret_rect(Place::upstream(10)).x;
        let width = e.caret_rect(Place::downstream(4)).x - left;
        e.set_selection(r(8, 8));
        e.replace(r(8, 8), "d");
        assert_eq!((e.text(), isolated(&e)), ("abc אבdג def", vec!["אבdג"]));
        // On the page, from the left: ג, d, ב, א. The word's left end is
        // where it was, and it's wider by the d.
        let x = |p: Place| e.caret_rect(p).x;
        let (before_d, after_d) = (x(Place::downstream(8)), x(Place::upstream(9)));
        assert_eq!(x(Place::upstream(11)), left);
        assert!(left < before_d && before_d < after_d && after_d < x(Place::downstream(4)));
        assert_eq!(x(Place::downstream(4)) - left, width + (after_d - before_d));
        // ג is on the d's left, ב on its right.
        assert_eq!(x(Place::downstream(9)), before_d);
        assert_eq!(x(Place::upstream(8)), after_d);
        // The cursor is with the d: on its right, where the next Latin
        // letter will show.
        assert_eq!(e.caret(), Place::upstream(9));
        assert_eq!(e.caret_rect(e.caret()).x, after_d);
    }

    #[test]
    fn text_from_elsewhere_keeps_its_isolates() {
        let mut e = hebrew("abc אבג def");
        e.replace(r(8, 8), "d");
        let id = e.buffer.isolates()[0].id;
        // The block's text comes back from where it's saved, with more
        // in front. The word is still the isolate it was, Latin letter
        // and all, where the algorithm would have made two of it.
        e.set_text("so abc אבdג def");
        assert_eq!(isolated(&e), ["אבdג"]);
        assert_eq!(e.buffer.isolates()[0].id, id);
    }

    #[test]
    fn its_clusters_are_the_displays_stops() {
        // The editor finds boundaries in the whole text, the display a
        // paragraph at a time; a cluster never spans a line end, so they
        // agree.
        let e = editor("naïve e\u{301} 😀 office\n\u{301}x\n\nlast 👨‍👩‍👧", 80);
        let mut stops: Vec<usize> = e
            .lines()
            .iter()
            .flat_map(|l| l.stops.iter().map(|s| s.offset))
            .collect();
        // An offset with two places is two stops.
        stops.dedup();
        assert_eq!(stops, e.boundaries);
    }

    // Typesetting in place: a paragraph set in full only now and then.

    const LONG: &str = "Long ago, the students in Old Babylonian Nippur learned to write by copying lexical lists first and then model lines set by a teacher";

    fn brill(text: &str, retypeset: Retypeset) -> Editor {
        let mut e = document(text);
        e.set_preset(Preset::Brill);
        e.set_retypeset(retypeset);
        let end = e.len();
        e.set_selection(r(end, end));
        e
    }

    /// Each line as set: where it starts, and its glyphs' places.
    fn set_lines(e: &Editor) -> Vec<(usize, Vec<i64>)> {
        e.lines().iter().map(|l| (l.start, l.glyphs.iter().map(|g| g.x).collect())).collect()
    }

    #[test]
    fn lines_above_the_cursor_stay_while_a_word_is_typed() {
        let mut e = brill(&format!("\n{LONG} {LONG}"), Retypeset::Word);
        type_in(&mut e, " ");
        let before = set_lines(&e);
        assert!(before.len() >= 3, "{} lines", before.len());
        for c in ["s", "c", "r", "i", "b", "e", "s", "s", "s", "s", "s", "s", "s", "s"] {
            type_in(&mut e, c);
            let now = set_lines(&e);
            let caret_line = now.iter().rposition(|l| l.0 <= e.selection().start).unwrap();
            assert!(e.is_holding());
            assert_eq!(now[..caret_line], before[..caret_line], "after {c}");
        }
    }

    #[test]
    fn a_word_end_sets_the_paragraph_in_full() {
        let mut e = brill(&format!("\n{LONG} {LONG}"), Retypeset::Word);
        type_in(&mut e, " scribes and");
        assert!(e.is_holding());
        type_in(&mut e, " ");
        assert!(!e.is_holding());
        let fresh = brill(&e.text(), Retypeset::EveryKey);
        assert_eq!(set_lines(&e), set_lines(&fresh));
    }

    #[test]
    fn a_sentence_waits_for_its_end() {
        let mut e = brill(&format!("\n{LONG}"), Retypeset::Sentence);
        type_in(&mut e, " and so");
        assert!(e.is_holding());
        type_in(&mut e, " on. ");
        assert!(!e.is_holding());
        let fresh = brill(&e.text(), Retypeset::EveryKey);
        assert_eq!(set_lines(&e), set_lines(&fresh));
    }

    #[test]
    fn a_line_waits_for_the_text_to_go_on_to_the_next() {
        let mut e = brill("\nA short one", Retypeset::Line);
        type_in(&mut e, " and");
        assert!(e.is_holding());
        let lines = e.lines().len();
        let mut typed = 0;
        loop {
            type_in(&mut e, "w");
            typed += 1;
            if e.lines().len() > lines {
                break;
            }
            assert!(e.is_holding(), "after {typed}");
            if typed % 5 == 0 {
                type_in(&mut e, " ");
                if e.lines().len() > lines {
                    break;
                }
                assert!(e.is_holding(), "a space alone doesn't end a line");
            }
        }
        assert!(!e.is_holding(), "the text went on to a new line");
    }

    #[test]
    fn leaving_the_paragraph_sets_it_in_full() {
        let mut e = brill(&format!("\nFirst\n{LONG}"), Retypeset::Sentence);
        type_in(&mut e, " and");
        assert!(e.is_holding());
        e.set_selection(r(2, 2));
        assert!(!e.is_holding());
    }

    #[test]
    fn brill_indents_prose_after_prose_only() {
        let mut e = brill(&format!("\nHeading\n{LONG}\n{LONG}"), Retypeset::EveryKey);
        e.set_kind_at(1, Kind::Heading(1));
        let first_x = |p: usize| e.lines().iter().find(|l| l.paragraph == p).unwrap().glyphs[0].x;
        assert_eq!(first_x(2), 0, "after a heading");
        assert!(first_x(3) > 0, "after prose");
        // The heading's centred.
        assert!(first_x(1) > 0);
        // Indented lines are still justified to the edge.
        let width = e.width();
        let line = e.lines().iter().find(|l| l.paragraph == 3).unwrap();
        let last = line.glyphs.last().unwrap();
        assert!((last.x + last.advance - width).abs() < 2 * PT, "{} vs {width}", last.x + last.advance);
    }

    #[test]
    fn brill_sets_code_and_equations_in_and_apart() {
        let mut e = brill("\nBefore\nx = y\nz = w\nfn f()\nAfter", Retypeset::EveryKey);
        e.set_kind_at(8, Kind::Equation);
        e.set_kind_at(14, Kind::Equation);
        e.set_kind_at(20, Kind::Code);
        let line = |p: usize| e.lines().iter().find(|l| l.paragraph == p).unwrap().clone();
        let em = e.lines()[0].size;
        // In from the side, the same for both.
        assert_eq!(line(2).glyphs[0].x, em * 11 / 4);
        assert_eq!(line(4).glyphs[0].x, em * 11 / 4);
        // At least an em, to the point, above the run and below it; none
        // between its equations.
        let gap = |a: usize, b: usize| line(b).top - (line(a).top + line(a).height);
        assert!(gap(1, 2) >= em && gap(1, 2) % PT == 0, "above: {}", gap(1, 2));
        assert!(gap(3, 4) >= em && gap(3, 4) % PT == 0, "below: {}", gap(3, 4));
        assert!(gap(2, 3) < em, "within: {}", gap(2, 3));
        // Code too: room between the equations and the code, and after it.
        assert!(gap(3, 4) >= em, "equations to code: {}", gap(3, 4));
        assert!(gap(4, 5) >= em && gap(4, 5) % PT == 0, "after code: {}", gap(4, 5));
    }

    #[test]
    fn room_given_to_a_paragraph_pushes_the_next_down() {
        let mut e = document("\nOne\nTwo\nThree");
        let top = |e: &Editor, p: usize| e.lines().iter().find(|l| l.paragraph == p).unwrap().top;
        let before = top(&e, 3);
        let two = e.text().find("Two").unwrap();
        e.set_room(&[(two, 100 * PT)]);
        assert!(top(&e, 3) >= top(&e, 2) + 100 * PT, "{} vs {}", top(&e, 3), top(&e, 2));
        e.set_room(&[]);
        assert_eq!(top(&e, 3), before);
    }

    fn fields(id: &str, kind: &str) -> Vec<(String, String)> {
        vec![("id".into(), id.into()), ("kind".into(), kind.into())]
    }

    #[test]
    fn an_object_goes_in_as_a_paragraph_after_the_cursors_with_its_caption() {
        let mut e = document("\nOne\nTwo");
        e.set_selection(Range { start: 2, end: 2 }); // in "One"
        assert!(e.insert_embed("Figure 1. A tablet", &fields("fig1", "figure")));
        assert_eq!(e.text(), "\nOne\nFigure 1. A tablet\nTwo");
        let embeds = e.embeds();
        assert_eq!(embeds.len(), 1);
        assert_eq!(embeds[0].id, "fig1");
        assert_eq!(embeds[0].at, "\nOne".len());
        assert!(embeds[0].fields.contains(&("kind".into(), "figure".into())));
        assert_eq!(e.blocks().iter().filter(|b| b.kind == Kind::Embed).count(), 1);
        // Its block starts just after its break: how a host finds it.
        let block = e.blocks().into_iter().find(|b| b.kind == Kind::Embed).unwrap();
        assert_eq!(block.range.start, embeds[0].at + 1);
        // The cursor is at the end of the caption.
        assert_eq!(e.selection().end, "\nOne\nFigure 1. A tablet".len());
        // Not outside a document, nor without an id.
        assert!(!e.insert_embed("x", &[("kind".into(), "figure".into())]));
    }

    #[test]
    fn an_objects_room_is_above_its_caption_and_its_block_takes_it_in() {
        let mut e = document("\nOne\nTwo");
        e.set_selection(Range { start: 2, end: 2 });
        e.insert_embed("Caption", &fields("t", "table"));
        let cap = e.text().find("Caption").unwrap();
        let line = |e: &Editor, p: usize| e.lines().iter().find(|l| l.paragraph == p).unwrap().clone();
        let before = line(&e, 2).top;
        e.set_room(&[(cap, 120 * PT)]);
        let caption = line(&e, 2);
        assert!(caption.top >= before + 120 * PT, "the caption is below the room: {} vs {before}", caption.top);
        let block = e.blocks().into_iter().find(|b| b.kind == Kind::Embed).unwrap();
        assert_eq!(block.top, caption.top - 120 * PT, "the block starts at the room");
        assert_eq!(block.height, caption.height + 120 * PT);
        // The next paragraph comes after the caption, not after more room.
        assert!(line(&e, 3).top >= caption.top + caption.height);
        assert!(line(&e, 3).top < caption.top + caption.height + 120 * PT);
    }

    #[test]
    fn a_tables_rows_and_columns_are_edited_in_steps_that_undo() {
        let mut e = document("\nOne");
        e.set_selection(Range { start: 2, end: 2 });
        e.insert_embed("", &fields("t", "table"));
        assert!(e.embed_list_insert("t", "rows", 0, "r1"));
        assert!(e.embed_list_insert("t", "columns", 0, "c1"));
        assert!(e.embed_list_insert("t", "columns", 1, "c2"));
        assert!(e.set_embed_field("t", "header", "true"));
        let t = e.embeds().remove(0);
        let list = |t: &Embed, k: &str| t.lists.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap_or_default();
        assert_eq!(list(&t, "rows"), ["r1"]);
        assert_eq!(list(&t, "columns"), ["c1", "c2"]);
        assert!(t.fields.contains(&("header".into(), "true".into())));
        assert!(!e.set_embed_field("t", "id", "other"), "an object keeps its id");
        assert!(e.embed_list_move("t", "columns", 1, 0));
        assert_eq!(list(&e.embeds()[0], "columns"), ["c2", "c1"]);
        // Each is a step: undo takes them back one at a time.
        e.undo();
        assert_eq!(list(&e.embeds()[0], "columns"), ["c1", "c2"]);
        e.undo();
        assert!(!e.embeds()[0].fields.contains(&("header".into(), "true".into())));
        assert!(e.embed_list_remove("t", "columns", 1));
        assert_eq!(list(&e.embeds()[0], "columns"), ["c1"]);
    }

    #[test]
    fn deleting_an_objects_paragraph_hides_it_and_undo_brings_it_back() {
        let mut e = document("\nOne\nTwo");
        e.set_selection(Range { start: 2, end: 2 });
        e.insert_embed("Fig", &fields("f", "figure"));
        e.embed_list_insert("f", "rows", 0, "r1");
        let at = e.embeds()[0].at;
        e.replace(Range { start: at, end: at + "\nFig".len() }, "");
        assert_eq!(e.text(), "\nOne\nTwo");
        assert!(e.embeds().is_empty(), "hidden with its break");
        e.undo();
        assert_eq!(e.text(), "\nOne\nFig\nTwo");
        assert_eq!(e.embeds().len(), 1);
        assert_eq!(e.embeds()[0].lists[0].1, ["r1"], "back as itself");
    }

    #[test]
    fn an_object_keeps_its_place_through_a_history_saved_and_opened() {
        let mut e = document("\nOne");
        e.set_selection(Range { start: 2, end: 2 });
        e.insert_embed("Fig", &fields("f", "figure"));
        let history = e.history();
        let text = e.text().to_string();
        let inter = Font::from_bytes(include_bytes!("../fonts/Inter-Regular.ttf").to_vec()).unwrap();
        let mut back = Editor::open(&history, "me", &text, Arc::new(inter), vec![], 17 * PT, 24 * PT, 300 * PT);
        back.set_document(true);
        assert_eq!(back.embeds().len(), 1);
        assert_eq!(back.embeds()[0].id, "f");
        assert!(back.blocks().iter().any(|b| b.kind == Kind::Embed));
    }

    #[test]
    fn brill_centres_an_ornament_with_room_around_it() {
        let e = brill(&format!("\n{LONG}\n❦\n{LONG}"), Retypeset::EveryKey);
        let line = |p: usize| e.lines().iter().find(|l| l.paragraph == p).unwrap().clone();
        let em = e.lines()[0].size;
        let fleuron = line(2);
        let width = e.width();
        let mid = fleuron.glyphs[0].x + fleuron.glyphs[0].advance / 2;
        assert!((mid - width / 2).abs() < 2 * PT, "centred: {mid} of {width}");
        let last_before = e.lines().iter().filter(|l| l.paragraph == 1).last().unwrap().clone();
        assert!(fleuron.top - (last_before.top + last_before.height) >= em, "room above");
        let after = line(3);
        assert!(after.top - (fleuron.top + fleuron.height) >= em, "room below");
        // Not indented after it, as after a break.
        assert_eq!(after.glyphs[0].x, 0);
    }

    #[test]
    fn marks_toggled_while_typing() {
        use crate::inline::Mark as M;
        let go = |steps: &[(&str, Option<M>)]| {
            let mut e = editor("", 400);
            for (typed, mark) in steps {
                e.replace(e.selection(), typed);
                if let Some(mark) = mark {
                    e.toggle_mark(*mark);
                }
            }
            e.text().to_string()
        };
        assert_eq!(
            go(&[("Plain ", Some(M::Strong)), ("bold ", Some(M::Strong)), ("", Some(M::Emphasis)), ("italic", Some(M::Emphasis)), (" on", None)]),
            "Plain **bold** *italic* on"
        );
        // Changed your mind before typing.
        assert_eq!(go(&[("a ", Some(M::Strong)), ("", Some(M::Strong)), ("b", None)]), "a b");
        // Both at once, left one at a time.
        assert_eq!(
            go(&[("", Some(M::Strong)), ("", Some(M::Emphasis)), ("both ", Some(M::Strong)), ("one", Some(M::Emphasis)), (" none", None)]),
            "***both** one* none"
        );
        assert_eq!(
            go(&[("", Some(M::Strong)), ("", Some(M::Emphasis)), ("both ", Some(M::Strong)), ("one ", Some(M::Emphasis)), ("none", None)]),
            "***both** one* none"
        );
        // Stars that opened nothing aren't closed.
        assert_eq!(go(&[("2 * 3 ", Some(M::Emphasis)), ("x ", Some(M::Emphasis)), ("y", None)]), "2 * 3 *x* y");
        // From the middle of a word, and out of one inside the other.
        assert_eq!(go(&[("un", Some(M::Strong)), ("bold ", Some(M::Strong)), ("x", None)]), "un**bold** x");
        assert_eq!(
            go(&[("", Some(M::Strong)), ("a ", Some(M::Emphasis)), ("b ", Some(M::Emphasis)), ("c ", Some(M::Strong)), ("d", None)]),
            "**a *b* c** d"
        );
        // Italic inside bold isn't half of bold.
        assert_eq!(go(&[("", Some(M::Strong)), ("", Some(M::Emphasis)), ("x", None)]), "***x***");
    }

    #[test]
    fn a_narrow_page_is_ragged() {
        let page = |preset| {
            let mut e = document(&format!("\n{LONG}\n{LONG}"));
            e.set_preset(preset);
            e
        };
        // Glyph steps in the first paragraph's first line: ragged, they're
        // the text's own, as the plain page sets them.
        let first = |e: &Editor| e.lines().iter().find(|l| !l.glyphs.is_empty()).unwrap().glyphs.iter().map(|g| g.x).collect::<Vec<_>>();
        let (plain, wide, narrow) = (page(Preset::Plain), page(Preset::Brill), page(Preset::BrillNarrow));
        assert_ne!(first(&wide), first(&plain));
        assert_eq!(first(&narrow), first(&plain));
        // A chapter's heading starts at the edge, not centred.
        let heading = |preset| {
            let mut e = document("\nOne");
            e.set_kind_at(1, Kind::Heading(1));
            e.set_preset(preset);
            let at = first(&e)[0];
            at
        };
        assert!(heading(Preset::Brill) > heading(Preset::BrillNarrow));
        assert_eq!(heading(Preset::BrillNarrow), 0);
    }

    #[test]
    fn the_plain_preset_indents_nothing() {
        let e = document(&format!("\n{LONG}\n{LONG}"));
        assert!(e.lines().iter().all(|l| l.glyphs.first().is_none_or(|g| g.x == 0)));
    }


    #[test]
    fn finds_and_steps_between_matches() {
        let mut e = editor("Cafe, café and CAFÉ.", 300);
        e.set_selection(r(6, 6));
        // The first match from the cursor on is selected.
        assert_eq!(e.set_find("cafe"), Some(1));
        let found = e.found();
        let words: Vec<&str> = found.iter().map(|r| &e.text()[r.clone()]).collect();
        assert_eq!(words, ["Cafe", "café", "CAFÉ"]);
        assert_eq!(e.selection(), found[1]);
        assert_eq!(e.found_current(), Some(1));
        // The same term again stays put.
        assert_eq!(e.set_find("cafe"), Some(1));
        assert_eq!(e.find_step(true), Some(2));
        assert_eq!(e.find_step(true), Some(0));
        assert_eq!(e.find_step(false), Some(2));
        assert_eq!(e.find_step(false), Some(1));
        // From a bare cursor: the match there counts going forward.
        e.set_selection(r(0, 0));
        assert_eq!(e.found_current(), None);
        assert_eq!(e.find_step(true), Some(0));
        e.set_selection(r(0, 0));
        assert_eq!(e.find_step(false), Some(2));
        assert_eq!(e.set_find(" "), None);
        assert!(e.found().is_empty());
        assert_eq!(e.find_step(true), None);
    }

    #[test]
    fn found_keeps_up_with_the_text() {
        let mut e = document("one fish\ntwo fish");
        e.set_find("fish");
        assert_eq!(e.found().len(), 2);
        let end = e.len();
        e.replace(r(end, end), " red fish");
        assert_eq!(e.found().len(), 3);
        e.replace(r(1, 9), "");
        assert_eq!(e.found().len(), 2);
        assert_eq!(e.set_find("nothing"), None);
        assert_eq!(e.found_current(), None);
    }

    #[test]
    fn finds_hebrew_with_and_without_points() {
        let mut e = editor("בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים, ברא שָׁלוֹם", 300);
        e.set_find("ברא");
        let words: Vec<String> = e.found().iter().map(|r| e.text()[r.clone()].to_string()).collect();
        assert_eq!(words, ["בְּרֵא", "בָּרָ֣א", "ברא"]);
        // Typed with points: only that pointing.
        e.set_find("בָּרָא");
        let words: Vec<String> = e.found().iter().map(|r| e.text()[r.clone()].to_string()).collect();
        assert_eq!(words, ["בָּרָ֣א"]);
        // A final letter finds the plain one, and points fold away.
        e.set_find("שלום");
        assert_eq!(e.found().len(), 1);
        assert!(!e.selection_rects(e.selection()).is_empty());
    }
}

/// A stroke along words that were `width` wide on one line, laid along the
/// pieces they're set in now (each a line's part: x, y, width), in order:
/// the stroke's run from 0 to `width` stretched over the pieces' widths
/// end to end, and cut where one piece ends and the next begins. Points
/// before the start or past the end stay with the first or last piece.
fn split_along(points: &[ink::InkPoint], width: f64, pieces: &[[f64; 3]]) -> Vec<Vec<ink::InkPoint>> {
    let total: f64 = pieces.iter().map(|p| p[2]).sum();
    let k = total / width;
    let mut out = Vec::new();
    let mut from = 0.0;
    for (i, piece) in pieces.iter().enumerate() {
        let to = from + piece[2];
        let (first, last) = (i == 0, i + 1 == pieces.len());
        let place = |u: f64, p: &ink::InkPoint| ink::InkPoint { x: piece[0] + (u - from), y: piece[1] + p.y, ..*p };
        let mut line = Vec::new();
        for w in points.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let (ua, ub) = (a.x * k, b.x * k);
            let inside = |u: f64| (first || u >= from) && (last || u <= to);
            if line.is_empty() && inside(ua) {
                line.push(place(ua, a));
            }
            // Where the stroke crosses into or out of this piece.
            for edge in [from, to] {
                let crosses = (ua < edge) != (ub < edge) && ((edge == from && !first) || (edge == to && !last));
                if crosses {
                    let t = (edge - ua) / (ub - ua);
                    let y = a.y + (b.y - a.y) * t;
                    line.push(place(edge, &ink::InkPoint { y, ..*a }));
                }
            }
            if inside(ub) {
                line.push(place(ub, b));
            }
        }
        if points.len() == 1 && (first || last) {
            line.push(place(points[0].x * k, &points[0]));
        }
        if !line.is_empty() {
            out.push(line);
        }
        from = to;
    }
    out
}
