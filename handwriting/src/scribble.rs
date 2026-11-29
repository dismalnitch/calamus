//! Scribble: write with the pen anywhere over the text, and it becomes text;
//! scratch over words to delete them, circle them to select.
//!
//! [`Scribble`] takes finished strokes, one at a time, and decides what each
//! one is:
//!
//! - **A gesture**, if it has a gesture's shape ([`crate::gesture`]), lands
//!   on existing text, and isn't part of the word being written (a vertical
//!   bar right next to fresh ink is an "l"). Gestures come out at once.
//! - **Writing** otherwise. Writing collects until the pen rests for
//!   [`ScribbleConfig::idle_commit_ms`], or the next stroke starts far
//!   enough away to be a new word; then the collected ink goes to the
//!   recognizer and comes out as [`ScribbleEvent::Write`].
//!
//! The session knows nothing about the document. It asks a [`Surface`] (the
//! text view) whether there's text under a stroke and what text surrounds a
//! point, and it reports geometry; the editor maps that to offsets with its
//! own hit-testing, so the same session serves horizontal, vertical and
//! right-to-left text.
//!
//! Recognizers block, some on the network: run the session off the UI
//! thread, and draw [`Scribble::pending`] as wet ink meanwhile.
//!
//! On iPad there's also Apple's own Scribble, which drives any text view
//! that adopts `UITextInput` or `UIIndirectScribbleInteraction`. This is
//! the version that works the same everywhere and that we can tune.

use crate::gesture::{Gesture, GestureClassifier, Heuristic};
use crate::ink::{Ink, Point, Rect, Stroke};
use crate::recognize::{Candidate, Error, Hints, InkRecognizer};

/// The text view, as Scribble sees it. Coordinates are the ones the strokes
/// are in.
pub trait Surface {
    /// Whether any laid-out text falls inside `rect`.
    fn has_text_in(&self, rect: Rect) -> bool;

    /// The text before and after the spot nearest `p`, for the recognizer's
    /// language model. A few words each way is plenty.
    fn context_at(&self, _p: Point) -> (String, String) {
        (String::new(), String::new())
    }
}

/// A surface with no text: every stroke is writing.
pub struct BlankSurface;

impl Surface for BlankSurface {
    fn has_text_in(&self, _rect: Rect) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
pub struct ScribbleConfig {
    /// How long the pen must rest before collected writing is recognized.
    pub idle_commit_ms: f64,
    /// A stroke that starts farther than this many times the collected
    /// ink's height from it begins a new word.
    pub word_gap: f32,
    /// Strokes smaller than this (on their longer side) are never gestures:
    /// dots, accents, crossbars.
    pub min_gesture_extent: f32,
    /// Languages and candidate count for the recognizer. The context is
    /// filled in from the surface.
    pub hints: Hints,
}

impl Default for ScribbleConfig {
    fn default() -> ScribbleConfig {
        ScribbleConfig {
            idle_commit_ms: 600.0,
            word_gap: 1.5,
            min_gesture_extent: 12.0,
            hints: Hints::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScribbleEvent {
    /// Handwriting, read. Insert `candidates[0]` at the text position
    /// nearest the leading edge of `bounds` (the left for left-to-right
    /// text; `first_point` is where the pen started, for other directions),
    /// and offer the rest as alternatives.
    Write {
        bounds: Rect,
        first_point: Point,
        ink: Ink,
        candidates: Vec<Candidate>,
    },
    /// An editing gesture over text.
    Gesture {
        gesture: Gesture,
        bounds: Rect,
        stroke: Stroke,
    },
}

/// A Scribble session over one text view.
pub struct Scribble<R, G = Heuristic> {
    recognizer: R,
    gestures: G,
    pub config: ScribbleConfig,
    pending: Ink,
    pending_bounds: Option<Rect>,
    last_pen_up: f64,
}

impl<R: InkRecognizer> Scribble<R, Heuristic> {
    pub fn new(recognizer: R) -> Scribble<R, Heuristic> {
        Scribble::with_gestures(recognizer, Heuristic::default())
    }
}

impl<R: InkRecognizer, G: GestureClassifier> Scribble<R, G> {
    pub fn with_gestures(recognizer: R, gestures: G) -> Scribble<R, G> {
        Scribble {
            recognizer,
            gestures,
            config: ScribbleConfig::default(),
            pending: Ink::default(),
            pending_bounds: None,
            last_pen_up: 0.0,
        }
    }

    /// Writing collected but not yet recognized, to draw as wet ink.
    pub fn pending(&self) -> &Ink {
        &self.pending
    }

    /// Drop the collected writing without reading it.
    pub fn cancel(&mut self) {
        self.pending = Ink::default();
        self.pending_bounds = None;
    }

    /// A finished stroke (pen up). Returns what it settled: writing it
    /// pushed out (a new word started elsewhere), and/or the gesture it is.
    pub fn stroke(
        &mut self,
        stroke: Stroke,
        surface: &dyn Surface,
    ) -> Result<Vec<ScribbleEvent>, Error> {
        let Some(b) = stroke.bounds() else {
            return Ok(Vec::new());
        };
        let mut events = Vec::new();
        if let Some(end) = stroke.end() {
            self.last_pen_up = end.t;
        }

        if self.continues_pending(&b) {
            self.add_pending(stroke, b);
            return Ok(events);
        }

        if b.width.max(b.height) >= self.config.min_gesture_extent
            && let Some(gesture) = self.gestures.classify(&stroke)
            && surface.has_text_in(b)
        {
            events.extend(self.flush(surface)?);
            events.push(ScribbleEvent::Gesture {
                gesture,
                bounds: b,
                stroke,
            });
            return Ok(events);
        }

        // Writing, but not near what's collected: that word is done.
        events.extend(self.flush(surface)?);
        self.add_pending(stroke, b);
        Ok(events)
    }

    /// Call as time passes (each frame, or on a timer) with the same clock
    /// as the points' `t`. Recognizes the collected writing once the pen has
    /// rested long enough.
    pub fn tick(
        &mut self,
        now: f64,
        surface: &dyn Surface,
    ) -> Result<Option<ScribbleEvent>, Error> {
        if !self.pending.is_empty() && now - self.last_pen_up >= self.config.idle_commit_ms {
            return self.flush(surface);
        }
        Ok(None)
    }

    /// Recognize the collected writing now.
    pub fn flush(&mut self, surface: &dyn Surface) -> Result<Option<ScribbleEvent>, Error> {
        let Some(bounds) = self.pending_bounds.take() else {
            return Ok(None);
        };
        let ink = std::mem::take(&mut self.pending);
        let first_point = ink.points().next().unwrap_or(bounds.center());
        let leading = Point::new(bounds.x, bounds.center().y);
        let (pre, post) = surface.context_at(leading);
        let hints = Hints {
            pre_context: pre,
            post_context: post,
            ..self.config.hints.clone()
        };
        let candidates = self.recognizer.recognize_ink(&ink, &hints)?;
        if candidates.is_empty() {
            return Ok(None);
        }
        Ok(Some(ScribbleEvent::Write {
            bounds,
            first_point,
            ink,
            candidates,
        }))
    }

    fn continues_pending(&self, b: &Rect) -> bool {
        let Some(p) = self.pending_bounds else {
            return false;
        };
        let gap = (p.height.max(self.config.min_gesture_extent)) * self.config.word_gap;
        p.inflate(gap).intersects(b)
    }

    fn add_pending(&mut self, stroke: Stroke, b: Rect) {
        self.pending_bounds = Some(self.pending_bounds.map_or(b, |p| p.union(&b)));
        self.pending.push(stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::tests::{ellipse, line, zigzag};
    use std::cell::Cell;

    /// Reads any ink as the number of strokes in it.
    struct CountStrokes(Cell<usize>);

    impl InkRecognizer for CountStrokes {
        fn recognize_ink(&self, ink: &Ink, _hints: &Hints) -> Result<Vec<Candidate>, Error> {
            self.0.set(self.0.get() + 1);
            Ok(vec![Candidate::new(ink.strokes.len().to_string())])
        }
    }

    /// Text everywhere above y = 100.
    struct TopHalf;

    impl Surface for TopHalf {
        fn has_text_in(&self, rect: Rect) -> bool {
            rect.y < 100.0
        }
    }

    fn timed(mut s: Stroke, t: f64) -> Stroke {
        for p in &mut s.points {
            p.t = t;
        }
        s
    }

    #[test]
    fn writing_waits_for_the_pen_to_rest() {
        let mut s = Scribble::new(CountStrokes(Cell::new(0)));
        assert!(
            s.stroke(timed(line(200.0, 200.0, 205.0, 220.0), 0.0), &TopHalf)
                .unwrap()
                .is_empty()
        );
        assert!(
            s.stroke(timed(line(206.0, 200.0, 210.0, 220.0), 100.0), &TopHalf)
                .unwrap()
                .is_empty()
        );
        assert_eq!(s.tick(300.0, &TopHalf).unwrap(), None);
        let Some(ScribbleEvent::Write { candidates, .. }) = s.tick(800.0, &TopHalf).unwrap() else {
            panic!()
        };
        assert_eq!(candidates[0].text, "2");
        assert!(s.pending().is_empty());
    }

    #[test]
    fn a_far_stroke_starts_a_new_word() {
        let mut s = Scribble::new(CountStrokes(Cell::new(0)));
        s.stroke(line(200.0, 200.0, 205.0, 220.0), &TopHalf)
            .unwrap();
        let events = s
            .stroke(line(400.0, 200.0, 405.0, 220.0), &TopHalf)
            .unwrap();
        assert!(matches!(events.as_slice(), [ScribbleEvent::Write { .. }]));
        assert_eq!(s.pending().strokes.len(), 1);
    }

    #[test]
    fn gestures_need_text_under_them() {
        let mut s = Scribble::new(CountStrokes(Cell::new(0)));
        let events = s
            .stroke(zigzag(10.0, 10.0, 100.0, 20.0, 4), &TopHalf)
            .unwrap();
        assert!(matches!(
            events.as_slice(),
            [ScribbleEvent::Gesture {
                gesture: Gesture::ScratchOut,
                ..
            }]
        ));
        // The same scribble below the text is writing.
        assert!(
            s.stroke(zigzag(10.0, 200.0, 100.0, 20.0, 4), &TopHalf)
                .unwrap()
                .is_empty()
        );
        assert_eq!(s.pending().strokes.len(), 1);
    }

    #[test]
    fn a_gesture_shape_inside_fresh_writing_is_a_letter() {
        let mut s = Scribble::new(CountStrokes(Cell::new(0)));
        // Writing over the text (a diagonal, no gesture's shape), then an "l"
        // (a vertical bar) right after it.
        s.stroke(line(20.0, 40.0, 35.0, 60.0), &TopHalf).unwrap();
        assert!(
            s.stroke(line(45.0, 35.0, 45.0, 62.0), &TopHalf)
                .unwrap()
                .is_empty()
        );
        assert_eq!(s.pending().strokes.len(), 2);
    }

    #[test]
    fn a_gesture_flushes_writing_first() {
        let recognizer = CountStrokes(Cell::new(0));
        let mut s = Scribble::new(recognizer);
        s.stroke(line(300.0, 200.0, 305.0, 220.0), &TopHalf)
            .unwrap();
        let events = s.stroke(ellipse(50.0, 50.0, 40.0, 15.0), &TopHalf).unwrap();
        assert!(matches!(
            events.as_slice(),
            [
                ScribbleEvent::Write { .. },
                ScribbleEvent::Gesture {
                    gesture: Gesture::Encircle,
                    ..
                }
            ]
        ));
    }
}
