//! Handwriting recognition for calamus.
//!
//! Two jobs, one vocabulary:
//!
//! - **Scribble** ([`scribble`]): pen strokes written over a text view turn
//!   into text, and editing gestures (scratch out, circle, split) into
//!   edits. Built on an [`InkRecognizer`], which reads strokes as they were
//!   drawn ("online" recognition).
//! - **Text from pictures**: an [`ImageRecognizer`] reads the lines in a
//!   scan or photo ("offline" recognition).
//!
//! Recognizers are swappable backends, each behind a cargo feature, so we
//! can try them against each other; see [`backends`] and the README for how
//! they compare. [`Rasterized`] turns any image recognizer into an ink one
//! by drawing the ink first.

pub mod backends;
pub mod gesture;
pub mod ink;
pub mod lines;
pub mod recognize;
pub mod scribble;

pub use gesture::{Gesture, GestureClassifier};
pub use ink::{Ink, Point, RasterOptions, Rect, Stroke};
pub use lines::{LineByLine, LineFinder, Projection};
pub use recognize::{
    Candidate, Error, Hints, ImageRecognizer, InkRecognizer, Rasterized, TextLine,
};
pub use scribble::{Scribble, ScribbleConfig, ScribbleEvent, Surface};
