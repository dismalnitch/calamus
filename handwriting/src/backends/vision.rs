//! Apple's Vision framework: `VNRecognizeTextRequest`, the recognizer behind
//! Live Text.
//!
//! On device, free, and good at handwriting in its "accurate" mode. Reads
//! pictures only: Apple has no public API that takes strokes (Scribble is
//! built into UIKit text input, not exposed), so for ink wrap it in
//! [`crate::Rasterized`]. macOS 10.15+ and iOS 13+; handwriting and CJK
//! need macOS 13 / iOS 16 or later.

use image::codecs::png::PngEncoder;
use image::{GrayImage, ImageEncoder};
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{
    VNImageOption, VNImageRequestHandler, VNRecognizeTextRequest, VNRequest,
    VNRequestTextRecognitionLevel,
};

use crate::ink::Rect;
use crate::recognize::{Candidate, Error, Hints, ImageRecognizer, TextLine};

pub struct AppleVision {
    /// The slower, better recognizer. The fast one doesn't read handwriting.
    pub accurate: bool,
    /// Let Vision's language model correct what it reads.
    pub language_correction: bool,
    /// Words to favor: names, jargon, the document's own vocabulary.
    pub custom_words: Vec<String>,
}

impl Default for AppleVision {
    fn default() -> AppleVision {
        AppleVision {
            accurate: true,
            language_correction: true,
            custom_words: Vec::new(),
        }
    }
}

impl AppleVision {
    /// The languages this machine's Vision can read, as BCP 47 tags.
    pub fn supported_languages(&self) -> Result<Vec<String>, Error> {
        autoreleasepool(|_| {
            let request = self.request(&Hints::default());
            let langs = unsafe { request.supportedRecognitionLanguagesAndReturnError() }
                .map_err(|e| Error::Backend(e.localizedDescription().to_string()))?;
            Ok(langs.iter().map(|s| s.to_string()).collect())
        })
    }

    fn request(&self, hints: &Hints) -> Retained<VNRecognizeTextRequest> {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(if self.accurate {
            VNRequestTextRecognitionLevel::Accurate
        } else {
            VNRequestTextRecognitionLevel::Fast
        });
        request.setUsesLanguageCorrection(self.language_correction);
        if hints.languages.is_empty() {
            request.setAutomaticallyDetectsLanguage(true);
        } else {
            request.setRecognitionLanguages(&ns_strings(&hints.languages));
        }
        if !self.custom_words.is_empty() {
            request.setCustomWords(&ns_strings(&self.custom_words));
        }
        request
    }
}

fn ns_strings(strings: &[String]) -> Retained<NSArray<NSString>> {
    let items: Vec<Retained<NSString>> = strings.iter().map(|s| NSString::from_str(s)).collect();
    NSArray::from_retained_slice(&items)
}

impl ImageRecognizer for AppleVision {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::L8,
            )
            .map_err(Error::backend)?;
        let (w, h) = (image.width() as f32, image.height() as f32);
        let max = if hints.max_candidates == 0 {
            5
        } else {
            hints.max_candidates.min(10)
        };

        autoreleasepool(|_| {
            let data = NSData::with_bytes(&png);
            let options = NSDictionary::<VNImageOption, AnyObject>::new();
            let handler = VNImageRequestHandler::initWithData_options(
                VNImageRequestHandler::alloc(),
                &data,
                &options,
            );
            let request = self.request(hints);
            let as_request: &VNRequest = &request;
            handler
                .performRequests_error(&NSArray::from_slice(&[as_request]))
                .map_err(|e| Error::Backend(e.localizedDescription().to_string()))?;

            let mut lines = Vec::new();
            for observation in request.results().iter().flat_map(|r| r.iter()) {
                let candidates: Vec<Candidate> = observation
                    .topCandidates(max)
                    .iter()
                    .map(|c| Candidate::with_confidence(c.string().to_string(), c.confidence()))
                    .collect();
                if candidates.is_empty() {
                    continue;
                }
                // Normalized, origin at the bottom left; we want pixels, y down.
                let bb = unsafe { observation.boundingBox() };
                let bounds = Rect::new(
                    bb.origin.x as f32 * w,
                    (1.0 - (bb.origin.y + bb.size.height) as f32) * h,
                    bb.size.width as f32 * w,
                    bb.size.height as f32 * h,
                );
                lines.push(TextLine {
                    candidates,
                    bounds: Some(bounds),
                });
            }
            lines.sort_by(|a, b| {
                a.bounds
                    .map(|r| r.y)
                    .unwrap_or(0.0)
                    .total_cmp(&b.bounds.map(|r| r.y).unwrap_or(0.0))
            });
            Ok(lines)
        })
    }
}
