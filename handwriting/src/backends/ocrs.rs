//! ocrs: OCR in pure Rust, on the rten runtime.
//!
//! Finds words, groups them into lines, and reads each line. Its models are
//! trained mostly on printed Latin text, so handwriting reads poorly; what's
//! useful is the whole-page pipeline and especially the line detector, which
//! can sit in front of a line-only recognizer like TrOCR. Downloads two
//! small models (~12 MB together) on first use.

use image::GrayImage;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};

use super::fetch;
use crate::ink::Rect;
use crate::lines::LineFinder;
use crate::recognize::{Candidate, Error, Hints, ImageRecognizer, TextLine};

const MODELS: &str = "https://ocrs-models.s3-accelerate.amazonaws.com";

pub struct Ocrs {
    engine: OcrEngine,
}

impl Ocrs {
    /// Loads the standard models, downloading them if they aren't cached.
    pub fn new() -> Result<Ocrs, Error> {
        let detection = fetch::cached(
            &format!("{MODELS}/text-detection.onnx"),
            "ocrs/text-detection.onnx",
        )?;
        let recognition = fetch::cached(
            &format!("{MODELS}/text-recognition.onnx"),
            "ocrs/text-recognition.onnx",
        )?;
        let engine = OcrEngine::new(OcrEngineParams {
            detection_model: Some(rten::Model::load_file(detection).map_err(Error::setup)?),
            recognition_model: Some(rten::Model::load_file(recognition).map_err(Error::setup)?),
            ..Default::default()
        })
        .map_err(Error::setup)?;
        Ok(Ocrs { engine })
    }

    fn prepare(&self, image: &GrayImage) -> Result<ocrs::OcrInput, Error> {
        let source =
            ImageSource::from_bytes(image.as_raw(), image.dimensions()).map_err(Error::backend)?;
        self.engine.prepare_input(source).map_err(Error::backend)
    }
}

/// ocrs's text detector alone, to feed a line recognizer.
impl LineFinder for Ocrs {
    fn find_lines(&self, image: &GrayImage) -> Result<Vec<Rect>, Error> {
        let input = self.prepare(image)?;
        let words = self.engine.detect_words(&input).map_err(Error::backend)?;
        Ok(self
            .engine
            .find_text_lines(&input, &words)
            .iter()
            .filter_map(|line| {
                let corners: Vec<_> = line.iter().flat_map(|r| r.corners()).collect();
                let x0 = corners.iter().map(|p| p.x).fold(f32::MAX, f32::min);
                let y0 = corners.iter().map(|p| p.y).fold(f32::MAX, f32::min);
                let x1 = corners.iter().map(|p| p.x).fold(f32::MIN, f32::max);
                let y1 = corners.iter().map(|p| p.y).fold(f32::MIN, f32::max);
                (!corners.is_empty()).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
            })
            .collect())
    }
}

impl ImageRecognizer for Ocrs {
    fn recognize_image(&self, image: &GrayImage, _hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let input = self.prepare(image)?;
        let words = self.engine.detect_words(&input).map_err(Error::backend)?;
        let lines = self.engine.find_text_lines(&input, &words);
        let texts = self
            .engine
            .recognize_text(&input, &lines)
            .map_err(Error::backend)?;
        Ok(texts
            .into_iter()
            .flatten()
            .filter(|l| !l.to_string().trim().is_empty())
            .map(|l| {
                let r = l.bounding_rect();
                TextLine {
                    candidates: vec![Candidate::new(l.to_string())],
                    bounds: Some(Rect::new(
                        r.left() as f32,
                        r.top() as f32,
                        r.width() as f32,
                        r.height() as f32,
                    )),
                }
            })
            .collect())
    }
}
