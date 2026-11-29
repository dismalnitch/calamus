//! Pages into lines, for recognizers that read one line at a time.

use image::GrayImage;
use image::imageops::crop_imm;

use crate::ink::Rect;
use crate::recognize::{Error, Hints, ImageRecognizer, TextLine};

/// Finds the text lines in a page.
pub trait LineFinder {
    /// Line boxes in the image's pixels, top to bottom.
    fn find_lines(&self, image: &GrayImage) -> Result<Vec<Rect>, Error>;
}

/// Splits the page at rows with no ink: a horizontal projection profile.
/// No model, instant, and good enough for a clean scan of lined or
/// well-spaced writing. Fails on skewed photos and touching lines; use a
/// detector ([`crate::backends::ocrs::Ocrs`]) for those.
#[derive(Debug, Clone, Copy)]
pub struct Projection {
    /// Pixels darker than this are ink.
    pub ink_below: u8,
    /// A row with fewer ink pixels than this fraction of the width is blank.
    pub blank_row: f32,
    /// Lines shorter than this many pixels are noise.
    pub min_height: u32,
}

impl Default for Projection {
    fn default() -> Projection {
        Projection {
            ink_below: 160,
            blank_row: 0.002,
            min_height: 6,
        }
    }
}

impl LineFinder for Projection {
    fn find_lines(&self, image: &GrayImage) -> Result<Vec<Rect>, Error> {
        let (w, h) = image.dimensions();
        let threshold = ((w as f32 * self.blank_row).ceil() as usize).max(1);
        let inked: Vec<bool> = (0..h)
            .map(|y| {
                (0..w)
                    .filter(|&x| image.get_pixel(x, y).0[0] < self.ink_below)
                    .count()
                    >= threshold
            })
            .collect();
        let mut lines = Vec::new();
        let mut y = 0;
        while y < h {
            if !inked[y as usize] {
                y += 1;
                continue;
            }
            let top = y;
            while y < h && inked[y as usize] {
                y += 1;
            }
            if y - top < self.min_height {
                continue;
            }
            let cols: Vec<u32> = (0..w)
                .filter(|&x| (top..y).any(|yy| image.get_pixel(x, yy).0[0] < self.ink_below))
                .collect();
            if let (Some(&x0), Some(&x1)) = (cols.first(), cols.last()) {
                lines.push(Rect::new(
                    x0 as f32,
                    top as f32,
                    (x1 - x0 + 1) as f32,
                    (y - top) as f32,
                ));
            }
        }
        Ok(lines)
    }
}

/// A line recognizer reading a page: find the lines, crop each (with a
/// margin), read it.
pub struct LineByLine<F, R> {
    pub finder: F,
    pub reader: R,
    /// Margin added around each line box, as a fraction of its height.
    pub margin: f32,
}

impl<F, R> LineByLine<F, R> {
    pub fn new(finder: F, reader: R) -> LineByLine<F, R> {
        LineByLine {
            finder,
            reader,
            margin: 0.25,
        }
    }
}

impl<F: LineFinder, R: ImageRecognizer> ImageRecognizer for LineByLine<F, R> {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let (w, h) = image.dimensions();
        let mut out = Vec::new();
        for line in self.finder.find_lines(image)? {
            let r = line.inflate(line.height * self.margin);
            let x0 = r.x.max(0.0) as u32;
            let y0 = r.y.max(0.0) as u32;
            let x1 = (r.right().ceil() as u32).min(w);
            let y1 = (r.bottom().ceil() as u32).min(h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let crop = crop_imm(image, x0, y0, x1 - x0, y1 - y0).to_image();
            for mut read in self.reader.recognize_image(&crop, hints)? {
                read.bounds = Some(match read.bounds {
                    Some(b) => Rect::new(b.x + x0 as f32, b.y + y0 as f32, b.width, b.height),
                    None => line,
                });
                out.push(read);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::{Ink, Point, RasterOptions, Stroke};

    #[test]
    fn projection_finds_two_lines() {
        let line = |y: f32| Stroke::new(vec![Point::new(0.0, y), Point::new(100.0, y + 10.0)]);
        let ink = Ink::new(vec![line(0.0), line(60.0)]);
        let img = ink.rasterize(RasterOptions {
            ink_height: 70,
            padding: 10,
            pen_width: 3.0,
        });
        let lines = Projection::default().find_lines(&img).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].bottom() < lines[1].y);
    }
}
