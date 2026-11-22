//! The two ways in: ink (online) and pictures (offline).

use std::fmt;

use image::GrayImage;

use crate::ink::{Ink, RasterOptions, Rect};

/// One reading of some handwriting.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub text: String,
    /// Higher is better, 0..=1 where the backend says so. Backends that only
    /// rank (Google's endpoint) leave it `None`; the order is the ranking.
    pub confidence: Option<f32>,
}

impl Candidate {
    pub fn new(text: impl Into<String>) -> Candidate {
        Candidate {
            text: text.into(),
            confidence: None,
        }
    }

    pub fn with_confidence(text: impl Into<String>, confidence: f32) -> Candidate {
        Candidate {
            text: text.into(),
            confidence: Some(confidence),
        }
    }
}

/// What the caller knows that helps a recognizer guess.
#[derive(Debug, Clone, Default)]
pub struct Hints {
    /// BCP 47 tags in order of preference ("en-US", "ja"). Empty means the
    /// backend's default.
    pub languages: Vec<String>,
    /// Text just before where the writing will go, so "th" after "wi" reads
    /// as "with" and the recognizer knows whether to start with a space.
    pub pre_context: String,
    /// Text just after.
    pub post_context: String,
    /// Most candidates wanted. 0 means the backend's default.
    pub max_candidates: usize,
}

impl Hints {
    pub fn language(tag: impl Into<String>) -> Hints {
        Hints {
            languages: vec![tag.into()],
            ..Hints::default()
        }
    }

    #[allow(dead_code)] // Only some backends use it.
    pub(crate) fn primary_language(&self) -> Option<&str> {
        self.languages.first().map(String::as_str)
    }
}

/// A line of text found in an image.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Best first. Never empty.
    pub candidates: Vec<Candidate>,
    /// Where the line is, in the image's pixels, y down. `None` when the
    /// backend reads the whole image as one line and doesn't say.
    pub bounds: Option<Rect>,
}

impl TextLine {
    pub fn text(&self) -> &str {
        &self.candidates[0].text
    }
}

/// Reads ink as it's written: strokes with their order and timing.
///
/// This is what Scribble needs. Implementations block; run them off the UI
/// thread.
pub trait InkRecognizer {
    /// The readings of `ink`, best first. Empty if it reads as nothing.
    fn recognize_ink(&self, ink: &Ink, hints: &Hints) -> Result<Vec<Candidate>, Error>;
}

/// Reads text from a picture: a scan, a photo, a screenshot.
pub trait ImageRecognizer {
    /// The lines of text in `image`, top to bottom.
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error>;
}

impl<R: InkRecognizer + ?Sized> InkRecognizer for Box<R> {
    fn recognize_ink(&self, ink: &Ink, hints: &Hints) -> Result<Vec<Candidate>, Error> {
        (**self).recognize_ink(ink, hints)
    }
}

impl<R: ImageRecognizer + ?Sized> ImageRecognizer for Box<R> {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error> {
        (**self).recognize_image(image, hints)
    }
}

/// Any image recognizer as an ink recognizer: draw the ink, read the
/// picture.
///
/// Throws away stroke order and timing, which online recognizers lean on,
/// but it lets every image backend take part in Scribble, and it's the only
/// way onto Apple's recognizer from ink.
pub struct Rasterized<R> {
    pub recognizer: R,
    pub raster: RasterOptions,
}

impl<R> Rasterized<R> {
    pub fn new(recognizer: R) -> Rasterized<R> {
        Rasterized {
            recognizer,
            raster: RasterOptions::default(),
        }
    }
}

impl<R: ImageRecognizer> InkRecognizer for Rasterized<R> {
    fn recognize_ink(&self, ink: &Ink, hints: &Hints) -> Result<Vec<Candidate>, Error> {
        if ink.is_empty() {
            return Ok(Vec::new());
        }
        let image = ink.rasterize(self.raster);
        let lines = self.recognizer.recognize_image(&image, hints)?;
        Ok(join_lines(&lines))
    }
}

/// Lines read from one piece of ink, as candidates for the whole: the best
/// reading of every line joined by spaces, then each line's alternates in
/// place of its best.
fn join_lines(lines: &[TextLine]) -> Vec<Candidate> {
    if lines.is_empty() {
        return Vec::new();
    }
    let best: Vec<&str> = lines.iter().map(TextLine::text).collect();
    let confidence = lines
        .iter()
        .map(|l| l.candidates[0].confidence)
        .try_fold(1.0f32, |acc, c| c.map(|c| acc * c));
    let mut out = vec![Candidate {
        text: best.join(" "),
        confidence,
    }];
    for (i, line) in lines.iter().enumerate() {
        for alt in &line.candidates[1..] {
            let mut words = best.clone();
            words[i] = &alt.text;
            out.push(Candidate {
                text: words.join(" "),
                confidence: None,
            });
        }
    }
    out
}

/// What went wrong in a backend.
#[derive(Debug)]
pub enum Error {
    /// A model or library file couldn't be loaded or downloaded.
    Setup(String),
    /// The backend ran and failed.
    Backend(String),
    /// The backend can't do this here: wrong platform, missing feature,
    /// language it doesn't have.
    Unsupported(String),
}

impl Error {
    #[allow(dead_code)] // Only used by backends.
    pub(crate) fn backend(e: impl fmt::Display) -> Error {
        Error::Backend(e.to_string())
    }

    #[allow(dead_code)] // Only used by backends.
    pub(crate) fn setup(e: impl fmt::Display) -> Error {
        Error::Setup(e.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Setup(m) => write!(f, "setup failed: {m}"),
            Error::Backend(m) => write!(f, "recognizer failed: {m}"),
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(cands: &[(&str, Option<f32>)]) -> TextLine {
        TextLine {
            candidates: cands
                .iter()
                .map(|&(t, c)| Candidate {
                    text: t.into(),
                    confidence: c,
                })
                .collect(),
            bounds: None,
        }
    }

    #[test]
    fn join_lines_puts_the_best_first_then_alternates() {
        let lines = [
            line(&[("hello", Some(0.5)), ("hallo", None)]),
            line(&[("world", Some(0.5))]),
        ];
        let got = join_lines(&lines);
        assert_eq!(
            got[0],
            Candidate {
                text: "hello world".into(),
                confidence: Some(0.25)
            }
        );
        assert_eq!(got[1].text, "hallo world");
        assert_eq!(got.len(), 2);
    }
}
