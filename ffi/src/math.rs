//! Equations across the boundary: set by Typst (calamus-math), handed
//! over as paths in points that the shell draws with its own path
//! primitives. A shell needs no font for them: the glyphs come outlined.

use calamus_math::{Equation, MathFont, Options, Paint, Segment, Style};

/// The face an equation is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MathFace {
    /// New Computer Modern Math: Computer Modern, as TeX sets it.
    NewComputerModern,
    /// STIX Two Math: Times-like, as scientific publishers set it.
    StixTwo,
}

/// What an equation is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MathSyntax {
    Typst,
    Tex,
}

/// A step along a path, in points from the drawing's top-left, y down.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum MathSegment {
    Move { x: f64, y: f64 },
    Line { x: f64, y: f64 },
    Quad { x1: f64, y1: f64, x: f64, y: f64 },
    Cubic { x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64 },
    Close,
}

/// What a shape is drawn in: the text's colour, or the equation's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MathPaint {
    Text,
    Color { r: u8, g: u8, b: u8, a: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MathStroke {
    pub paint: MathPaint,
    pub width: f64,
    pub round: bool,
}

/// One path, filled, stroked or both.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MathShape {
    pub path: Vec<MathSegment>,
    pub fill: Option<MathPaint>,
    pub stroke: Option<MathStroke>,
}

/// Something wrong in an equation: Typst's (or MiTeX's) message, and the
/// stretch of the source it's about, in UTF-16, where it can say.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MathProblem {
    pub message: String,
    pub start: Option<u32>,
    pub end: Option<u32>,
}

/// An equation set: its size and first baseline, in points, and its
/// shapes; or, if it couldn't be set, why.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MathDrawing {
    pub width: f64,
    pub height: f64,
    pub baseline: f64,
    pub shapes: Vec<MathShape>,
    pub problems: Vec<MathProblem>,
}

fn paint(p: Paint) -> MathPaint {
    match p {
        Paint::Text => MathPaint::Text,
        Paint::Color([r, g, b, a]) => MathPaint::Color { r, g, b, a },
    }
}

fn utf16(s: &str, byte: usize) -> u32 {
    s[..byte.min(s.len())].encode_utf16().count() as u32
}

/// Sets an equation (what goes between the dollar signs) at `size`
/// points, displayed (on its own) or inline.
#[uniffi::export]
pub fn set_equation(source: String, syntax: MathSyntax, face: MathFace, size: f64, display: bool) -> MathDrawing {
    let options = Options {
        font: match face {
            MathFace::NewComputerModern => MathFont::NewComputerModern,
            MathFace::StixTwo => MathFont::StixTwo,
        },
        size,
        style: if display { Style::Display } else { Style::Inline },
    };
    let equation = match syntax {
        MathSyntax::Typst => Equation::Typst(&source),
        MathSyntax::Tex => Equation::Tex(&source),
    };
    match calamus_math::set_equation(equation, options) {
        Ok(d) => MathDrawing {
            width: d.width,
            height: d.height,
            baseline: d.baseline,
            shapes: d
                .shapes
                .into_iter()
                .map(|s| MathShape {
                    path: s
                        .path
                        .into_iter()
                        .map(|seg| match seg {
                            Segment::Move { x, y } => MathSegment::Move { x, y },
                            Segment::Line { x, y } => MathSegment::Line { x, y },
                            Segment::Quad { x1, y1, x, y } => MathSegment::Quad { x1, y1, x, y },
                            Segment::Cubic { x1, y1, x2, y2, x, y } => MathSegment::Cubic { x1, y1, x2, y2, x, y },
                            Segment::Close => MathSegment::Close,
                        })
                        .collect(),
                    fill: s.fill.map(paint),
                    stroke: s.stroke.map(|st| MathStroke { paint: paint(st.paint), width: st.width, round: st.round }),
                })
                .collect(),
            problems: Vec::new(),
        },
        Err(problems) => MathDrawing {
            width: 0.0,
            height: 0.0,
            baseline: 0.0,
            shapes: Vec::new(),
            problems: problems
                .into_iter()
                .map(|p| MathProblem {
                    start: p.range.as_ref().map(|r| utf16(&source, r.start)),
                    end: p.range.as_ref().map(|r| utf16(&source, r.end)),
                    message: p.message,
                })
                .collect(),
        },
    }
}

/// LaTeX math as Typst math (MiTeX's, set in its scope).
#[uniffi::export]
pub fn tex_to_typst(tex: String) -> crate::Result<String> {
    calamus_math::tex::to_typst(&tex).map_err(crate::CalamusError::Invalid)
}

/// Typst math as LaTeX math.
#[uniffi::export]
pub fn typst_to_tex(typst: String) -> String {
    calamus_math::tex::to_tex(&typst)
}

/// Uses the CeTZ package in `directory` in place of the bundled one, for
/// skeletal structures (CeTZ is LGPL-3.0-or-later, so whoever has the app
/// may use their own); `None` goes back to the bundled one. Only CeTZ is
/// swapped, the folder is read once and only as data, and it's run in
/// Typst's sandbox (see `calamus_math::replace_cetz`). Returns how many
/// files it read.
#[uniffi::export]
pub fn math_replace_cetz(directory: Option<String>) -> crate::Result<u32> {
    calamus_math::replace_cetz(directory.as_deref().map(std::path::Path::new))
        .map(|n| n as u32)
        .map_err(crate::CalamusError::Invalid)
}
