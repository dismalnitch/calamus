//! Tesseract, through the system library.
//!
//! The standard open-source OCR engine. Its LSTM models are trained on
//! printed text, so expect it to struggle with handwriting; it's here as the
//! baseline, and because it's very good at the typed pages people will also
//! photograph. Needs `brew install tesseract` (or the platform's package) and
//! a `<language>.traineddata` for each language.

use image::codecs::png::PngEncoder;
use image::{GrayImage, ImageEncoder};

use crate::ink::Rect;
use crate::recognize::{Candidate, Error, Hints, ImageRecognizer, TextLine};

pub struct Tesseract {
    /// Where the `.traineddata` files are; `None` for the library's default.
    pub datapath: Option<String>,
    /// Tesseract's language code(s), "eng" or "eng+deu", when the hints
    /// give none. Hints are BCP 47 and get mapped for the common cases.
    pub default_language: String,
}

impl Default for Tesseract {
    fn default() -> Tesseract {
        Tesseract {
            datapath: None,
            default_language: "eng".into(),
        }
    }
}

/// BCP 47 to Tesseract's ISO 639-2 names, for the languages we care about.
fn tesseract_language(tag: &str) -> &str {
    match tag.split('-').next().unwrap_or(tag) {
        "en" => "eng",
        "de" => "deu",
        "fr" => "fra",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "ja" => "jpn",
        "zh" => {
            if tag.contains("Hant") || tag.ends_with("TW") || tag.ends_with("HK") {
                "chi_tra"
            } else {
                "chi_sim"
            }
        }
        "ko" => "kor",
        other => other,
    }
}

impl ImageRecognizer for Tesseract {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let languages = if hints.languages.is_empty() {
            self.default_language.clone()
        } else {
            hints
                .languages
                .iter()
                .map(|l| tesseract_language(l))
                .collect::<Vec<_>>()
                .join("+")
        };
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::L8,
            )
            .map_err(Error::backend)?;
        let mut tess = ::tesseract::Tesseract::new(self.datapath.as_deref(), Some(&languages))
            .map_err(Error::setup)?
            .set_image_from_mem(&png)
            .map_err(Error::backend)?
            .recognize()
            .map_err(Error::backend)?;
        let tsv = tess.get_tsv_text(0).map_err(Error::backend)?;
        Ok(parse_tsv(&tsv))
    }
}

/// Groups Tesseract's word rows into lines. Columns: level, page, block,
/// paragraph, line, word, left, top, width, height, confidence, text.
fn parse_tsv(tsv: &str) -> Vec<TextLine> {
    struct Building {
        key: (u32, u32, u32),
        words: Vec<String>,
        bounds: Rect,
        confidence: f32,
    }
    let mut lines: Vec<Building> = Vec::new();
    for row in tsv.lines() {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" {
            continue;
        }
        let text = cols[11].trim();
        if text.is_empty() {
            continue;
        }
        let n = |i: usize| cols[i].parse::<f32>().unwrap_or(0.0);
        let key = (n(2) as u32, n(3) as u32, n(4) as u32);
        let bounds = Rect::new(n(6), n(7), n(8), n(9));
        let confidence = (n(10) / 100.0).clamp(0.0, 1.0);
        match lines.last_mut() {
            Some(l) if l.key == key => {
                l.words.push(text.into());
                l.bounds = l.bounds.union(&bounds);
                l.confidence = l.confidence.min(confidence);
            }
            _ => lines.push(Building {
                key,
                words: vec![text.into()],
                bounds,
                confidence,
            }),
        }
    }
    lines
        .into_iter()
        .map(|l| TextLine {
            candidates: vec![Candidate::with_confidence(l.words.join(" "), l.confidence)],
            bounds: Some(l.bounds),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_words_into_lines() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   4\t1\t1\t1\t1\t0\t10\t10\t100\t20\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t10\t10\t40\t20\t96.5\tHello\n\
                   5\t1\t1\t1\t1\t2\t60\t12\t50\t18\t90\tworld\n\
                   5\t1\t1\t1\t2\t1\t10\t40\t30\t20\t80\tagain\n";
        let lines = parse_tsv(tsv);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text(), "Hello world");
        assert_eq!(lines[0].bounds, Some(Rect::new(10.0, 10.0, 100.0, 20.0)));
        assert_eq!(lines[0].candidates[0].confidence, Some(0.9));
        assert_eq!(lines[1].text(), "again");
    }

    #[test]
    fn maps_languages() {
        assert_eq!(tesseract_language("en-US"), "eng");
        assert_eq!(tesseract_language("zh-Hant"), "chi_tra");
        assert_eq!(tesseract_language("ja"), "jpn");
    }
}
