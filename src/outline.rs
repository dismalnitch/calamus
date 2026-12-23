//! outline
//!
//! What a paragraph is (a heading, a quotation, code, or plain text), and
//! the sections headings make. currens knows neither: it keeps marks, each
//! a number on a character, and this says what the numbers mean.
//!
//! A paragraph's kind is a mark on the line break that starts it, not
//! anything in the text. So:
//!
//! - an empty paragraph has a kind: its break is there to mark;
//! - a break typed at the end of a heading starts a plain paragraph;
//! - deleting a paragraph's break joins it to the one before, whose kind
//!   it takes;
//! - a section runs from its heading's break, so a moved section brings
//!   its own break and lands whole between two paragraphs.
//!
//! Text before the first break is a paragraph with no break to mark: it's
//! always plain. A document whose first paragraph needs a kind starts
//! with a break, which its editor doesn't show.
//!
//! A section runs from its mark to the next one at its level or above.
//! Delete its heading and its text is part of the section before; undo
//! that, and it's a section again.
use std::collections::HashMap;
use std::range::Range;

pub use currens::text::{Mark as Section, MarkId as SectionId};

use crate::buffer::{Buffer, BufferError};

/// Levels from here up are kinds that aren't headings. They nest inside
/// every heading's section, since a section ends only at a mark at its
/// level or above.
const KINDS: u8 = 16;

/// What a paragraph is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Plain: no mark.
    Text,
    /// A heading at a level, 1 the outermost. It starts a section.
    Heading(u8),
    Quote,
    Code,
    Equation,
    /// An object set as a block of its own: a figure, a table, an image.
    /// What it is lives in a container pinned to the paragraph's break;
    /// the paragraph's own text is its caption.
    Embed,
    /// A kind from a newer version, kept as it is.
    Other(u8),
}

impl Kind {
    /// The mark that says it.
    pub fn level(self) -> u8 {
        match self {
            Kind::Text => 0,
            Kind::Heading(l) => l.clamp(1, KINDS - 1),
            Kind::Quote => KINDS,
            Kind::Code => KINDS + 1,
            Kind::Equation => KINDS + 2,
            Kind::Embed => KINDS + 3,
            Kind::Other(l) => l,
        }
    }

    /// The kind a mark says.
    pub fn of(level: u8) -> Kind {
        match level {
            0 => Kind::Text,
            l if l < KINDS => Kind::Heading(l),
            l if l == KINDS => Kind::Quote,
            l if l == KINDS + 1 => Kind::Code,
            l if l == KINDS + 2 => Kind::Equation,
            l if l == KINDS + 3 => Kind::Embed,
            l => Kind::Other(l),
        }
    }

    pub fn is_heading(self) -> bool {
        matches!(self, Kind::Heading(_))
    }
}

/// A paragraph, as the text shows it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    /// The byte offset of the break that starts it; `None` for text
    /// before the first break.
    pub starts: Option<usize>,
    /// Its text, in bytes: after its break, up to the next.
    pub range: std::ops::Range<usize>,
    pub kind: Kind,
    /// Its mark's id, if it has one: for a heading, its section's.
    pub id: Option<SectionId>,
}

impl Buffer {
    /// Every paragraph, in order, with what it is. They cover the text but
    /// for the breaks between them; before anything's written there's
    /// still one to write in.
    pub fn paragraphs(&self) -> Vec<Paragraph> {
        let marks: HashMap<usize, Section> = self.sections().into_iter().map(|s| (s.at, s)).collect();
        let paragraph = |starts: Option<usize>, end: usize| {
            let mark = starts.and_then(|b| marks.get(&b));
            Paragraph {
                starts,
                range: starts.map_or(0, |b| b + 1)..end,
                kind: mark.map_or(Kind::Text, |s| Kind::of(s.level)),
                id: mark.map(|s| s.id),
            }
        };
        let mut out = Vec::new();
        let mut starts = None;
        let mut base = 0;
        for chunk in self.rope().chunks() {
            for (i, _) in chunk.match_indices('\n') {
                out.push(paragraph(starts, base + i));
                starts = Some(base + i);
            }
            base += chunk.len();
        }
        out.push(paragraph(starts, base));
        out
    }

    /// What the paragraph a cursor at byte `at` is in is.
    pub fn kind_at(&self, at: usize) -> Kind {
        let Some(starts) = self.break_before(at) else {
            return Kind::Text;
        };
        self.sections().iter().find(|s| s.at == starts).map_or(Kind::Text, |s| Kind::of(s.level))
    }

    /// Makes the paragraph a cursor at byte `at` is in a `kind`. When two
    /// writers set one paragraph's kind at once, one wins everywhere. Text
    /// before the first break can't have one: [`BufferError::NoBreak`].
    pub fn set_kind(&mut self, at: usize, kind: Kind) -> Result<(), BufferError> {
        self.check_offset(at)?;
        let starts = self.break_before(at).ok_or(BufferError::NoBreak)?;
        self.mark_section(starts, kind.level()).map(|_| ())
    }

    /// The break that starts the paragraph a cursor at byte `at` is in:
    /// the last one before `at`.
    fn break_before(&self, at: usize) -> Option<usize> {
        let mut found = None;
        let mut base = 0;
        for chunk in self.rope().chunks() {
            if base >= at {
                break;
            }
            let upto = (at - base).min(chunk.len());
            if let Some(i) = chunk.as_bytes()[..upto].iter().rposition(|&b| b == b'\n') {
                found = Some(base + i);
            }
            base += chunk.len();
        }
        found
    }

    /// The sections the text shows, in order: each a mark on the
    /// character that starts it, with a level (1 the outermost).
    pub fn sections(&self) -> Vec<Section> {
        self.content().map_or_else(Vec::new, |c| c.marks())
    }

    /// Makes the character at byte `at` start a section at `level` (0: no
    /// section). Its id is the same through every edit, move and merge.
    pub fn mark_section(&mut self, at: usize, level: u8) -> Result<SectionId, BufferError> {
        self.mark(at, level)
    }

    /// Where section `id` runs: from its first character to the next
    /// section at its level or above, or the end.
    pub fn section_range(&self, id: SectionId) -> Option<Range<usize>> {
        let sections = self.sections();
        let n = sections.iter().position(|s| s.id == id)?;
        let next = sections[n + 1..].iter().find(|s| s.level <= sections[n].level);
        Some(Range { start: sections[n].at, end: next.map_or(self.len(), |s| s.at) })
    }

    /// Moves section `id`, subsections and all, to byte `to` (an offset
    /// before the move). To inside itself, or where it is, does nothing.
    ///
    /// Whole lines move, so lines never run together (currens#7):
    ///
    /// - Marked on a line's first letter, a section in a text that
    ///   doesn't end with a newline still ends with one, implied, as in
    ///   Vim. The last section moved earlier takes the newline before it
    ///   along to end it; a section moved to the end puts its newline
    ///   before itself.
    /// - By paragraph kind, a section starts with its break. Moved to the
    ///   very start, before a first paragraph with no break of its own,
    ///   it gives that paragraph one, a plain one.
    pub fn move_section(&mut self, id: SectionId, to: usize) -> Result<(), BufferError> {
        let range = self.section_range(id).ok_or(BufferError::NoSuchSection)?;
        let (len, n) = (self.len(), range.end - range.start);
        let ends_open = len > 0 && !self.is_break(len - 1);
        let by_break = self.is_break(range.start);
        self.move_text(range, to)?;
        if to >= range.start && to <= range.end {
            return Ok(());
        }
        let last = Range { start: len.saturating_sub(1), end: len };
        if by_break {
            // Its break leads: before a first paragraph with none, that
            // paragraph needs one.
            if to == 0 && !self.is_break(n) {
                self.insert(n, "\n")?;
            }
        } else if ends_open && self.is_break(len - 1) {
            if range.end == len {
                // The last line, its newline implied: the one before it,
                // now the text's last byte, goes to end it.
                self.move_text(last, to + n)?;
            } else if to == len {
                // To the end of a text with its last newline implied: its
                // own newline, now the text's last byte, goes before it.
                self.move_text(last, len - n)?;
            }
        }
        Ok(())
    }

    /// Moves section `id`, subsections and all, to byte `to`, as a heading
    /// at `level` (1 to 15): its subsections keep their depth under it,
    /// going as many levels up or down, though none deeper than 15. For an
    /// outline that re-levels what it moves (currens#7);
    /// [`Buffer::move_section`] keeps levels as they are. A move to where
    /// it is only re-levels it.
    pub fn move_section_at_level(&mut self, id: SectionId, to: usize, level: u8) -> Result<(), BufferError> {
        if !Kind::of(level).is_heading() {
            return Err(BufferError::NotAHeadingLevel(level));
        }
        let is_heading = |s: &Section| Kind::of(s.level).is_heading();
        let was = self.sections().into_iter().find(|s| s.id == id).filter(is_heading).ok_or(BufferError::NoSuchSection)?.level;
        self.move_section(id, to)?;
        let moved = self.section_range(id).expect("a section moves whole");
        for s in self.sections().into_iter().filter(|s| moved.contains(&s.at)).filter(is_heading) {
            let now = (i16::from(s.level) + i16::from(level) - i16::from(was)).clamp(1, 15) as u8;
            if now != s.level {
                self.mark(s.at, now)?;
            }
        }
        Ok(())
    }

    /// Whether the byte at `at` is a line break.
    fn is_break(&self, at: usize) -> bool {
        // A break is one byte, and no other character holds one like it.
        self.rope().chunks().try_fold(at, |at, c| if at < c.len() { Err(c.as_bytes()[at] == b'\n') } else { Ok(at - c.len()) }) == Err(true)
    }
}
