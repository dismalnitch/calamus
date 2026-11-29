//! ink
//!
//! Marks on the text: strokes drawn over a block, bound to the text they
//! mark, following it through edits and reflow, and hidden while it's
//! gone. The design is `docs/ink.md`; this is its first stage, where every
//! stroke binds to its paragraph (calamus#35–#38).
//!
//! A stroke's points are kept relative to its paragraph: x from the left of
//! the text, y from the top of the paragraph's first line. Wherever layout
//! puts the paragraph, the stroke is drawn there. The paragraph is held by
//! two of mamre's anchors, at its start and its end, so it's followed
//! through every edit, move, merge and undo; when its text is all deleted
//! the two meet and the stroke is hidden, and undo brings both back.
//!
//! What's interim, until mamre stores strokes as events in the document's
//! log (mamre#6): strokes live in the editor, and [`save`] writes them for
//! the host to keep beside the history, each with where its paragraph
//! starts, to anchor again when it's opened ([`load`]). A stroke drawn on
//! one device doesn't merge with another's yet, and undo doesn't reach it
//! (calamus#37).

/// One point of a stroke: where (in scaled points), how hard, and when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkPoint {
    pub x: f64,
    pub y: f64,
    /// 0 to 1; 1 for a mouse.
    pub pressure: f32,
    /// Seconds since the stroke began.
    pub time: f32,
}

/// A stroke as drawn: its points, how wide the pen was (scaled points)
/// and its colour (RGBA).
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<InkPoint>,
    pub width: f64,
    pub color: u32,
}

/// A stroke, wherever its paragraph is now: its points down and right
/// from the top-left of the text.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnStroke {
    pub id: u64,
    pub stroke: Stroke,
}

/// What a stroke is bound to. Stage one has one level: the paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Paragraph,
}

/// A stroke kept for a save: its points relative to its paragraph, and
/// where the paragraph started (bytes) when it was saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub id: u64,
    pub start: usize,
    pub stroke: Stroke,
}

const FORMAT: u8 = 1;

/// Strokes as bytes, for the host to keep beside the history.
pub fn save(strokes: &[Saved]) -> Vec<u8> {
    let mut out = vec![FORMAT];
    put(&mut out, strokes.len() as u64);
    for s in strokes {
        put(&mut out, s.id);
        put(&mut out, s.start as u64);
        out.extend_from_slice(&s.stroke.width.to_le_bytes());
        out.extend_from_slice(&s.stroke.color.to_le_bytes());
        put(&mut out, s.stroke.points.len() as u64);
        for p in &s.stroke.points {
            out.extend_from_slice(&p.x.to_le_bytes());
            out.extend_from_slice(&p.y.to_le_bytes());
            out.extend_from_slice(&p.pressure.to_le_bytes());
            out.extend_from_slice(&p.time.to_le_bytes());
        }
    }
    out
}

/// Strokes from [`save`]'s bytes; `None` if they aren't.
pub fn load(bytes: &[u8]) -> Option<Vec<Saved>> {
    let mut r = Reader { bytes, at: 0 };
    if r.byte()? != FORMAT {
        return None;
    }
    let n = r.varint()?;
    let mut out = Vec::new();
    for _ in 0..n {
        let id = r.varint()?;
        let start = r.varint()? as usize;
        let width = f64::from_le_bytes(r.take()?);
        let color = u32::from_le_bytes(r.take()?);
        let count = r.varint()?;
        let mut points = Vec::new();
        for _ in 0..count {
            points.push(InkPoint {
                x: f64::from_le_bytes(r.take()?),
                y: f64::from_le_bytes(r.take()?),
                pressure: f32::from_le_bytes(r.take()?),
                time: f32::from_le_bytes(r.take()?),
            });
        }
        out.push(Saved { id, start, stroke: Stroke { points, width, color } });
    }
    (r.at == bytes.len()).then_some(out)
}

fn put(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let slice = self.bytes.get(self.at..self.at + N)?;
        self.at += N;
        slice.try_into().ok()
    }
}
