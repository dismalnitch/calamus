//! ink
//!
//! Marks on the text: strokes drawn over a block, bound to the text they
//! mark, following it through edits and reflow, and hidden while it's
//! gone. The design is `docs/ink.md`.
//!
//! A stroke binds to the most specific thing that still explains it
//! ([`read`]): a circle to the words inside it, an underline or a line
//! through letters to the words it runs along, a bar beside lines to those
//! lines, and anything else to its paragraph, which is never badly wrong.
//! Each binding keeps how sure it was. Strokes are steadied as they're
//! drawn ([`stabilise`]), so a wobbly underline still reads as one.
//!
//! A stroke's points are kept relative to its paragraph: x from the left of
//! the text, y from the top of the paragraph's first line. Wherever layout
//! puts the paragraph, the stroke is drawn there. The paragraph is held by
//! two of currens's anchors, at its start and its end, so it's followed
//! through every edit, move, merge and undo; when its text is all deleted
//! the two meet and the stroke is hidden, and undo brings both back.
//!
//! A stroke is kept in the document's log (currens#6): pinned to its text,
//! with what's here as its fields ([`fields`]), so it's undone in the same
//! history as typing (calamus#37), saved with the history and synced with
//! it. [`save`] and [`load`] are the format strokes were kept in beside the
//! history before that: still written, for a build that reads it, and read
//! once into the log when a history has no strokes of its own.

use currens::text::Value;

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
    pub binding: Binding,
    pub shape: Shape,
    /// How sure the binding was, 0 to 1.
    pub confidence: f32,
}

/// What a stroke is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// Its paragraph: the floor, for anything that fits nothing smaller.
    Paragraph,
    /// A run of words (one or more): circled, underlined or struck through.
    Words,
    /// Whole lines, from a bar beside them.
    Lines,
}

/// What a stroke looks like, read from its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Free,
    Circle,
    Underline,
    Strike,
    Bar,
}

// ---------- reading a stroke ----------

/// A word as set, for reading strokes against: its bytes and its box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordBox {
    pub start: usize,
    pub end: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A line as set: where it is, its baseline, and its words.
#[derive(Debug, Clone, PartialEq)]
pub struct LineBox {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub height: f64,
    pub baseline: f64,
    /// The type size it's set in.
    pub size: f64,
    pub words: Vec<WordBox>,
}

/// What a stroke was read as: its shape, what it binds to (a byte range,
/// for words and lines), and how sure the reading is (0 to 1).
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub shape: Shape,
    pub binding: Binding,
    pub range: Option<(usize, usize)>,
    pub confidence: f32,
}

/// Below this, a specific reading gives way to the paragraph.
pub const SURE_ENOUGH: f32 = 0.4;

/// Reads a stroke against the lines and words around it: the most specific
/// binding that explains it well, or the paragraph. Lengths are scaled
/// points, as the points are.
pub fn read(points: &[InkPoint], lines: &[LineBox]) -> Reading {
    let free = Reading { shape: Shape::Free, binding: Binding::Paragraph, range: None, confidence: 1.0 };
    if points.len() < 2 || lines.is_empty() {
        return free;
    }
    let (x0, x1, y0, y1) = points
        .iter()
        .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(a, b, c, d), p| (a.min(p.x), b.max(p.x), c.min(p.y), d.max(p.y)));
    let (w, h) = (x1 - x0, y1 - y0);
    let line_h = lines.iter().map(|l| l.height).sum::<f64>() / lines.len() as f64;
    let length: f64 = points.windows(2).map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y)).sum();
    let (first, last) = (points[0], points[points.len() - 1]);
    let gap = (last.x - first.x).hypot(last.y - first.y);
    let mean_y = points.iter().map(|p| p.y).sum::<f64>() / points.len() as f64;

    // A bar beside lines: tall, thin.
    if h > 1.3 * line_h && w < 0.35 * h && w < line_h {
        let covered: Vec<&LineBox> = lines.iter().filter(|l| l.top + l.height * 0.5 >= y0 && l.top + l.height * 0.5 <= y1).collect();
        if let (Some(a), Some(b)) = (covered.first(), covered.last()) {
            let span = b.top + b.height - a.top;
            let confidence = (h / span).min(span / h).clamp(0.0, 1.0) as f32;
            return sure(Reading { shape: Shape::Bar, binding: Binding::Lines, range: Some((a.start, b.end)), confidence }, free);
        }
        return free;
    }

    // A loop round something: its ends meet, it goes most of the way
    // round its middle, and it encloses words.
    if gap < 0.25 * length && w > 0.3 * line_h && h > 0.3 * line_h && turns(points, (x0 + x1) / 2.0, (y0 + y1) / 2.0) > 0.75 {
        let inside: Vec<&WordBox> = lines
            .iter()
            .flat_map(|l| l.words.iter())
            .filter(|wd| {
                let (cx, cy) = (wd.x + wd.width / 2.0, wd.y + wd.height / 2.0);
                cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1
            })
            .collect();
        if !inside.is_empty() {
        let (ux0, ux1) = inside.iter().fold((f64::MAX, f64::MIN), |(a, b), wd| (a.min(wd.x), b.max(wd.x + wd.width)));
        let (uy0, uy1) = inside.iter().fold((f64::MAX, f64::MIN), |(a, b), wd| (a.min(wd.y), b.max(wd.y + wd.height)));
        let inter = overlap(x0, x1, ux0, ux1) * overlap(y0, y1, uy0, uy1);
        let union = w * h + (ux1 - ux0) * (uy1 - uy0) - inter;
        // A loop drawn round a word is bigger than it: judge the fit with room to spare.
        let confidence = ((inter / union.max(1.0)) * 1.6).min(1.0) as f32;
        let (start, end) = (inside.iter().map(|w| w.start).min().unwrap(), inside.iter().map(|w| w.end).max().unwrap());
        return sure(Reading { shape: Shape::Circle, binding: Binding::Words, range: Some((start, end)), confidence }, free);
        }
    }
    // A line along the text: flat and long. Under the baseline, it's an
    // underline; through the letters, a strike.
    if h < 0.6 * line_h && w > 1.5 * h.max(1.0) {
        let Some(line) = nearest(lines, mean_y) else { return free };
        // Through the letters is above the baseline by more than a little:
        // the middle of a small letter is a quarter of the size up.
        let shape = if mean_y >= line.baseline - 0.1 * line.size { Shape::Underline } else { Shape::Strike };
        // The words it runs along: those it covers at least half of.
        let words: Vec<&WordBox> = line
            .words
            .iter()
            .filter(|wd| overlap(x0, x1, wd.x, wd.x + wd.width) >= 0.5 * wd.width.max(1.0))
            .collect();
        let (Some(a), Some(b)) = (words.first(), words.last()) else { return free };
        let (wx0, wx1) = (a.x.min(b.x), (a.x + a.width).max(b.x + b.width));
        let confidence = (overlap(x0, x1, wx0, wx1) / (x1.max(wx1) - x0.min(wx0)).max(1.0)) as f32;
        let (start, end) = (words.iter().map(|w| w.start).min().unwrap(), words.iter().map(|w| w.end).max().unwrap());
        return sure(Reading { shape, binding: Binding::Words, range: Some((start, end)), confidence }, free);
    }

    free
}

fn sure(r: Reading, free: Reading) -> Reading {
    if r.confidence >= SURE_ENOUGH { r } else { Reading { shape: r.shape, ..free } }
}

/// How many times the points go round `(cx, cy)`, either way.
fn turns(points: &[InkPoint], cx: f64, cy: f64) -> f64 {
    let angle = |p: &InkPoint| (p.y - cy).atan2(p.x - cx);
    let mut total = 0.0;
    for w in points.windows(2) {
        let mut d = angle(&w[1]) - angle(&w[0]);
        if d > std::f64::consts::PI {
            d -= std::f64::consts::TAU;
        } else if d < -std::f64::consts::PI {
            d += std::f64::consts::TAU;
        }
        total += d;
    }
    total.abs() / std::f64::consts::TAU
}

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

/// The line whose letters are nearest `y`: from a capital's height above
/// the baseline to a descender's below it. Not the line's box: an
/// underline drawn low sits in the gap past the bottom of its line's box,
/// still much nearer its own letters than the next line's.
fn nearest(lines: &[LineBox], y: f64) -> Option<&LineBox> {
    lines.iter().min_by(|a, b| {
        let d = |l: &LineBox| {
            let (top, bottom) = (l.baseline - 0.75 * l.size, l.baseline + 0.25 * l.size);
            if y < top { top - y } else if y > bottom { y - bottom } else { 0.0 }
        };
        d(a).partial_cmp(&d(b)).unwrap()
    })
}

// ---------- steadying a stroke ----------

/// Steadies a stroke as it's drawn, as drawing apps do: the pen drags a
/// point behind it on a string `radius` long (scaled points), and the
/// stroke is where that point goes. Small wobbles never pull the string
/// tight, so lines come out straighter and loops rounder; the stroke ends
/// where the pen lifted. A radius of 0 leaves the stroke as drawn.
pub fn stabilise(points: &[InkPoint], radius: f64) -> Vec<InkPoint> {
    if radius <= 0.0 || points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len());
    let mut at = points[0];
    out.push(at);
    for p in &points[1..] {
        let (dx, dy) = (p.x - at.x, p.y - at.y);
        let d = dx.hypot(dy);
        if d > radius {
            let k = (d - radius) / d;
            at = InkPoint { x: at.x + dx * k, y: at.y + dy * k, ..*p };
            out.push(at);
        }
    }
    let end = points[points.len() - 1];
    if out.last().map(|q| (q.x, q.y)) != Some((end.x, end.y)) {
        out.push(end);
    }
    out
}

/// A stroke kept for a save: its points relative to what it's bound to,
/// what that is and where it was (bytes) when it was saved, and the box it
/// was drawn relative to.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub id: u64,
    pub start: usize,
    pub stroke: Stroke,
    pub binding: Binding,
    pub shape: Shape,
    pub end: usize,
    pub confidence: f32,
    /// The box the points are relative to, when bound: x, y, width, height.
    pub reference: [f64; 4],
}

const FORMAT: u8 = 2;

/// The version of a stroke's fields in the log.
const FIELDS: i64 = 1;

/// A stroke as its fields in the log: its points (x, y as f64; pressure,
/// time as f32; little-endian), width, colour, and how it was read.
pub fn fields(
    stroke: &Stroke,
    binding: Binding,
    shape: Shape,
    confidence: f32,
    reference: [f64; 4],
) -> Vec<(&'static str, Value)> {
    let mut points = Vec::with_capacity(stroke.points.len() * 24);
    for p in &stroke.points {
        points.extend_from_slice(&p.x.to_le_bytes());
        points.extend_from_slice(&p.y.to_le_bytes());
        points.extend_from_slice(&p.pressure.to_le_bytes());
        points.extend_from_slice(&p.time.to_le_bytes());
    }
    let mut boxed = Vec::with_capacity(32);
    for v in reference {
        boxed.extend_from_slice(&v.to_le_bytes());
    }
    vec![
        ("v", Value::Int(FIELDS)),
        ("points", Value::Bytes(points)),
        ("width", Value::Float(stroke.width)),
        ("color", Value::Int(i64::from(stroke.color))),
        ("binding", Value::Int(i64::from(binding_code(binding)))),
        ("shape", Value::Int(i64::from(shape_code(shape)))),
        ("confidence", Value::Float(f64::from(confidence))),
        ("reference", Value::Bytes(boxed)),
    ]
}

/// A stroke read from its fields ([`fields`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FromLog {
    pub stroke: Stroke,
    pub binding: Binding,
    pub shape: Shape,
    pub confidence: f32,
    pub reference: [f64; 4],
}

/// Reads a stroke's fields (`get` finds one); `None` if they aren't one.
pub fn from_fields(get: impl Fn(&str) -> Option<Value>) -> Option<FromLog> {
    let Some(Value::Bytes(raw)) = get("points") else { return None };
    if raw.len() % 24 != 0 {
        return None;
    }
    let points = raw
        .as_chunks::<24>()
        .0
        .iter()
        .map(|c| InkPoint {
            x: f64::from_le_bytes(c[0..8].try_into().unwrap()),
            y: f64::from_le_bytes(c[8..16].try_into().unwrap()),
            pressure: f32::from_le_bytes(c[16..20].try_into().unwrap()),
            time: f32::from_le_bytes(c[20..24].try_into().unwrap()),
        })
        .collect();
    let float = |k| match get(k) {
        Some(Value::Float(f)) => Some(f),
        Some(Value::Int(i)) => Some(i as f64),
        _ => None,
    };
    let int = |k| match get(k) {
        Some(Value::Int(i)) => Some(i),
        _ => None,
    };
    let binding = match int("binding")? { 0 => Binding::Paragraph, 1 => Binding::Words, 2 => Binding::Lines, _ => return None };
    let shape = match int("shape")? {
        0 => Shape::Free, 1 => Shape::Circle, 2 => Shape::Underline, 3 => Shape::Strike, 4 => Shape::Bar, _ => return None,
    };
    let mut reference = [0.0; 4];
    if let Some(Value::Bytes(b)) = get("reference")
        && b.len() == 32
    {
        for (i, v) in reference.iter_mut().enumerate() {
            *v = f64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
        }
    }
    Some(FromLog {
        stroke: Stroke { points, width: float("width")?, color: int("color")? as u32 },
        binding,
        shape,
        confidence: float("confidence").unwrap_or(1.0) as f32,
        reference,
    })
}

fn binding_code(b: Binding) -> u8 {
    match b {
        Binding::Paragraph => 0,
        Binding::Words => 1,
        Binding::Lines => 2,
    }
}

fn shape_code(s: Shape) -> u8 {
    match s {
        Shape::Free => 0,
        Shape::Circle => 1,
        Shape::Underline => 2,
        Shape::Strike => 3,
        Shape::Bar => 4,
    }
}

/// Strokes as bytes, for the host to keep beside the history.
pub fn save(strokes: &[Saved]) -> Vec<u8> {
    let mut out = vec![FORMAT];
    put(&mut out, strokes.len() as u64);
    for s in strokes {
        put(&mut out, s.id);
        put(&mut out, s.start as u64);
        out.push(binding_code(s.binding));
        out.push(shape_code(s.shape));
        put(&mut out, s.end as u64);
        out.extend_from_slice(&s.confidence.to_le_bytes());
        for v in s.reference {
            out.extend_from_slice(&v.to_le_bytes());
        }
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
    // Version 1 (stage one) kept paragraph strokes only.
    let version = r.byte()?;
    if version != 1 && version != FORMAT {
        return None;
    }
    let n = r.varint()?;
    let mut out = Vec::new();
    for _ in 0..n {
        let id = r.varint()?;
        let start = r.varint()? as usize;
        let (mut binding, mut shape, mut end, mut confidence, mut reference) =
            (Binding::Paragraph, Shape::Free, start, 1.0f32, [0.0f64; 4]);
        if version == FORMAT {
            binding = match r.byte()? { 0 => Binding::Paragraph, 1 => Binding::Words, 2 => Binding::Lines, _ => return None };
            shape = match r.byte()? {
                0 => Shape::Free, 1 => Shape::Circle, 2 => Shape::Underline, 3 => Shape::Strike, 4 => Shape::Bar, _ => return None,
            };
            end = r.varint()? as usize;
            confidence = f32::from_le_bytes(r.take()?);
            for v in &mut reference {
                *v = f64::from_le_bytes(r.take()?);
            }
        }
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
        out.push(Saved { id, start, stroke: Stroke { points, width, color }, binding, shape, end, confidence, reference });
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
