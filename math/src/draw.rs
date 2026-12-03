//! What Typst set, as shapes a platform can draw with nothing but paths:
//! each glyph outlined from its font, each rule and line as itself. Points,
//! from the drawing's top-left, y down.

use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::text::TextItem;
use typst::visualize::{self, Curve, CurveItem, FixedStroke, Geometry};

/// An equation, set and ready to draw.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawing {
    pub width: f64,
    pub height: f64,
    /// How far down the first line's baseline is: where it lines up with
    /// text beside it.
    pub baseline: f64,
    pub shapes: Vec<Shape>,
}

/// One thing to draw: a path, filled, stroked, or both.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub path: Vec<Segment>,
    pub fill: Option<Paint>,
    pub stroke: Option<Stroke>,
}

/// A step along a path, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move { x: f64, y: f64 },
    Line { x: f64, y: f64 },
    Quad { x1: f64, y1: f64, x: f64, y: f64 },
    Cubic { x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64 },
    Close,
}

/// What a shape's drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// The colour of the text around the equation (Typst's default black).
    Text,
    /// A colour the equation chose itself, RGBA.
    Color([u8; 4]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub paint: Paint,
    /// In points.
    pub width: f64,
    /// Round ends, else flat.
    pub round: bool,
}

/// The drawing of a set page.
pub(crate) fn drawing(frame: &Frame) -> Drawing {
    let mut out = Drawing {
        width: frame.width().to_pt(),
        height: frame.height().to_pt(),
        baseline: baseline(frame, Abs::zero()).unwrap_or(frame.height()).to_pt(),
        shapes: Vec::new(),
    };
    walk(frame, Transform::identity(), &mut out.shapes);
    hold_strokes(&mut out);
    out
}

/// Grows a drawing to hold its strokes whole. Typst measures a CeTZ
/// canvas by its lines' middles, so a line along its edge (a ring's bond,
/// in a face whose letters don't reach as far) is half outside, and a
/// platform that clips to the drawing's size draws a sliver of it, or
/// nothing. A curve is measured by its control points too, which may be a
/// touch more than it needs.
fn hold_strokes(d: &mut Drawing) {
    let (mut left, mut top, mut right, mut bottom) = (0.0f64, 0.0f64, d.width, d.height);
    for shape in &d.shapes {
        let Some(stroke) = shape.stroke else { continue };
        let half = stroke.width / 2.0;
        let mut at = |x: f64, y: f64| {
            left = left.min(x - half);
            top = top.min(y - half);
            right = right.max(x + half);
            bottom = bottom.max(y + half);
        };
        for seg in &shape.path {
            match *seg {
                Segment::Move { x, y } | Segment::Line { x, y } => at(x, y),
                Segment::Quad { x1, y1, x, y } => {
                    at(x1, y1);
                    at(x, y);
                }
                Segment::Cubic { x1, y1, x2, y2, x, y } => {
                    at(x1, y1);
                    at(x2, y2);
                    at(x, y);
                }
                Segment::Close => {}
            }
        }
    }
    let (dx, dy) = (-left, -top);
    if dx > 0.0 || dy > 0.0 {
        for shape in &mut d.shapes {
            for seg in &mut shape.path {
                match seg {
                    Segment::Move { x, y } | Segment::Line { x, y } => {
                        *x += dx;
                        *y += dy;
                    }
                    Segment::Quad { x1, y1, x, y } => {
                        *x1 += dx;
                        *y1 += dy;
                        *x += dx;
                        *y += dy;
                    }
                    Segment::Cubic { x1, y1, x2, y2, x, y } => {
                        *x1 += dx;
                        *y1 += dy;
                        *x2 += dx;
                        *y2 += dy;
                        *x += dx;
                        *y += dy;
                    }
                    Segment::Close => {}
                }
            }
        }
        d.baseline += dy;
    }
    d.width = right - left;
    d.height = bottom - top;
}

/// The first baseline a frame or anything in it has, from its top.
fn baseline(frame: &Frame, top: Abs) -> Option<Abs> {
    if frame.has_baseline() {
        return Some(top + frame.baseline());
    }
    frame.items().find_map(|(pos, item)| match item {
        FrameItem::Group(g) if g.transform.is_identity() => baseline(&g.frame, top + pos.y),
        FrameItem::Text(_) => Some(top + pos.y),
        _ => None,
    })
}

fn walk(frame: &Frame, ts: Transform, out: &mut Vec<Shape>) {
    for (pos, item) in frame.items() {
        let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
        match item {
            FrameItem::Group(g) => walk(&g.frame, ts.pre_concat(g.transform), out),
            FrameItem::Text(text) => glyphs(text, ts, out),
            FrameItem::Shape(shape, _) => out.extend(geometry(shape, ts)),
            FrameItem::Image(..) | FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
}

fn paint(p: &visualize::Paint) -> Paint {
    match p {
        visualize::Paint::Solid(c) => {
            let rgba = c.to_vec4_u8();
            if rgba == [0, 0, 0, 255] { Paint::Text } else { Paint::Color(rgba) }
        }
        // Gradients and tilings: the text's colour, for now.
        _ => Paint::Text,
    }
}

fn stroke(s: &FixedStroke) -> Stroke {
    Stroke { paint: paint(&s.paint), width: s.thickness.to_pt(), round: !matches!(s.cap, visualize::LineCap::Butt) }
}

fn apply(ts: Transform, x: f64, y: f64) -> (f64, f64) {
    let p = Point::new(Abs::pt(x), Abs::pt(y)).transform(ts);
    (p.x.to_pt(), p.y.to_pt())
}

fn geometry(shape: &visualize::Shape, ts: Transform) -> Option<Shape> {
    let mut path = Vec::new();
    let mut seg = |s: Segment| path.push(s);
    let mv = |x: f64, y: f64| {
        let (x, y) = apply(ts, x, y);
        Segment::Move { x, y }
    };
    let ln = |x: f64, y: f64| {
        let (x, y) = apply(ts, x, y);
        Segment::Line { x, y }
    };
    match &shape.geometry {
        Geometry::Line(to) => {
            seg(mv(0.0, 0.0));
            seg(ln(to.x.to_pt(), to.y.to_pt()));
        }
        Geometry::Rect(size) => {
            let (w, h) = (size.x.to_pt(), size.y.to_pt());
            seg(mv(0.0, 0.0));
            seg(ln(w, 0.0));
            seg(ln(w, h));
            seg(ln(0.0, h));
            seg(Segment::Close);
        }
        Geometry::Curve(Curve(items)) => {
            for item in items {
                seg(match item {
                    CurveItem::Move(p) => mv(p.x.to_pt(), p.y.to_pt()),
                    CurveItem::Line(p) => ln(p.x.to_pt(), p.y.to_pt()),
                    CurveItem::Cubic(a, b, c) => {
                        let (x1, y1) = apply(ts, a.x.to_pt(), a.y.to_pt());
                        let (x2, y2) = apply(ts, b.x.to_pt(), b.y.to_pt());
                        let (x, y) = apply(ts, c.x.to_pt(), c.y.to_pt());
                        Segment::Cubic { x1, y1, x2, y2, x, y }
                    }
                    CurveItem::Close => Segment::Close,
                });
            }
        }
    }
    let fill = shape.fill.as_ref().map(paint);
    let stroke = shape.stroke.as_ref().map(stroke);
    (fill.is_some() || stroke.is_some()).then_some(Shape { path, fill, stroke })
}

/// A run of glyphs, each outlined from its font at its place on the
/// baseline (the run's origin).
fn glyphs(text: &TextItem, ts: Transform, out: &mut Vec<Shape>) {
    let font = &text.font;
    let face = font.ttf();
    let size = text.size;
    let scale = size.to_pt() / font.units_per_em();
    let fill = paint(&text.fill);
    let mut x = Abs::zero();
    let mut y = Abs::zero();
    for glyph in &text.glyphs {
        let ox = (x + glyph.x_offset.at(size)).to_pt();
        // Offsets and advances go up the page; the drawing's y goes down.
        let oy = -(y + glyph.y_offset.at(size)).to_pt();
        let mut b = Outline { ts, scale, ox, oy, path: Vec::new() };
        if face.outline_glyph(ttf_parser::GlyphId(glyph.id), &mut b).is_some() && !b.path.is_empty() {
            out.push(Shape { path: b.path, fill: Some(fill), stroke: text.stroke.as_ref().map(stroke) });
        }
        x += glyph.x_advance.at(size);
        y += glyph.y_advance.at(size);
    }
}

/// A glyph's outline, from font units (y up) to the drawing (y down).
struct Outline {
    ts: Transform,
    scale: f64,
    ox: f64,
    oy: f64,
    path: Vec<Segment>,
}

impl Outline {
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        apply(self.ts, self.ox + x as f64 * self.scale, self.oy - y as f64 * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.push(Segment::Move { x, y });
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.push(Segment::Line { x, y });
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x, y) = self.at(x, y);
        self.path.push(Segment::Quad { x1, y1, x, y });
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x2, y2) = self.at(x2, y2);
        let (x, y) = self.at(x, y);
        self.path.push(Segment::Cubic { x1, y1, x2, y2, x, y });
    }
    fn close(&mut self) {
        self.path.push(Segment::Close);
    }
}
