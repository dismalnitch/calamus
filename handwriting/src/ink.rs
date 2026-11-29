//! Ink: what a pen leaves behind, as strokes of timed points.
//!
//! Coordinates are in whatever space the caller draws in (usually the text
//! view's, in points, y down). Recognizers only care about shape and order,
//! so nothing here assumes a unit; [`Ink::rasterize`] picks its own scale.

use image::{GrayImage, Luma};
use serde::{Deserialize, Serialize};

/// One sample of the pen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    /// Milliseconds, from any fixed origin. Online recognizers use timing to
    /// tell a dot from a dash; leave it 0 if there's none.
    #[serde(default)]
    pub t: f64,
    /// 0..=1, if the device reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f32>,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Point {
        Point {
            x,
            y,
            t: 0.0,
            pressure: None,
        }
    }

    pub fn at(x: f32, y: f32, t: f64) -> Point {
        Point {
            x,
            y,
            t,
            pressure: None,
        }
    }

    pub fn distance(self, other: Point) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// An axis-aligned rectangle, y down.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn diagonal(&self) -> f32 {
        self.width.hypot(self.height)
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    pub fn inflate(&self, by: f32) -> Rect {
        Rect::new(
            self.x - by,
            self.y - by,
            self.width + 2.0 * by,
            self.height + 2.0 * by,
        )
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x <= other.right()
            && other.x <= self.right()
            && self.y <= other.bottom()
            && other.y <= self.bottom()
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    fn of_points(points: impl IntoIterator<Item = Point>) -> Option<Rect> {
        let mut it = points.into_iter();
        let first = it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for p in it {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

/// One pen-down to pen-up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub points: Vec<Point>,
}

impl Stroke {
    pub fn new(points: Vec<Point>) -> Stroke {
        Stroke { points }
    }

    pub fn bounds(&self) -> Option<Rect> {
        Rect::of_points(self.points.iter().copied())
    }

    /// Length along the path.
    pub fn length(&self) -> f32 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    pub fn start(&self) -> Option<Point> {
        self.points.first().copied()
    }

    pub fn end(&self) -> Option<Point> {
        self.points.last().copied()
    }
}

/// Strokes in the order they were drawn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ink {
    pub strokes: Vec<Stroke>,
}

/// How to turn ink into a picture for an image recognizer.
#[derive(Debug, Clone, Copy)]
pub struct RasterOptions {
    /// Height of the ink's bounding box in the image, in pixels. Line
    /// recognizers want roughly a text line's x-height times three or so.
    pub ink_height: u32,
    /// White margin on every side, in pixels.
    pub padding: u32,
    /// Pen width, in pixels.
    pub pen_width: f32,
}

impl Default for RasterOptions {
    fn default() -> RasterOptions {
        RasterOptions {
            ink_height: 64,
            padding: 16,
            pen_width: 3.0,
        }
    }
}

impl Ink {
    pub fn new(strokes: Vec<Stroke>) -> Ink {
        Ink { strokes }
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.iter().all(|s| s.points.is_empty())
    }

    pub fn push(&mut self, stroke: Stroke) {
        self.strokes.push(stroke);
    }

    pub fn bounds(&self) -> Option<Rect> {
        Rect::of_points(self.points())
    }

    pub fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.strokes.iter().flat_map(|s| s.points.iter().copied())
    }

    /// The ink moved by (dx, dy).
    pub fn translated(&self, dx: f32, dy: f32) -> Ink {
        let strokes = self
            .strokes
            .iter()
            .map(|s| {
                Stroke::new(
                    s.points
                        .iter()
                        .map(|p| Point {
                            x: p.x + dx,
                            y: p.y + dy,
                            ..*p
                        })
                        .collect(),
                )
            })
            .collect();
        Ink { strokes }
    }

    /// Draws the ink black on white, scaled so its bounding box is
    /// `ink_height` pixels tall (keeping its aspect ratio).
    pub fn rasterize(&self, opts: RasterOptions) -> GrayImage {
        let pad = opts.padding as f32;
        let Some(b) = self.bounds() else {
            return GrayImage::from_pixel(opts.padding * 2 + 1, opts.padding * 2 + 1, Luma([255]));
        };
        // A lone dot or a flat dash has no height to scale by; use its width,
        // or failing that, draw it at 1:1.
        let span = if b.height > 1.0 {
            b.height
        } else if b.width > 1.0 {
            b.width
        } else {
            opts.ink_height as f32
        };
        let scale = opts.ink_height as f32 / span;
        let width = (b.width * scale + 2.0 * pad).ceil().max(1.0) as u32;
        let height = (b.height * scale + 2.0 * pad).ceil().max(1.0) as u32;
        let mut img = GrayImage::from_pixel(width, height, Luma([255]));
        let map = |p: Point| ((p.x - b.x) * scale + pad, (p.y - b.y) * scale + pad);
        let r = opts.pen_width / 2.0;
        for s in &self.strokes {
            match s.points.as_slice() {
                [] => {}
                [p] => draw_segment(&mut img, map(*p), map(*p), r),
                ps => {
                    for w in ps.windows(2) {
                        draw_segment(&mut img, map(w[0]), map(w[1]), r);
                    }
                }
            }
        }
        img
    }
}

/// A capsule of radius `r` from `a` to `b`, antialiased by distance.
fn draw_segment(img: &mut GrayImage, a: (f32, f32), b: (f32, f32), r: f32) {
    let (w, h) = img.dimensions();
    let x0 = (a.0.min(b.0) - r - 1.0).floor().max(0.0) as u32;
    let y0 = (a.1.min(b.1) - r - 1.0).floor().max(0.0) as u32;
    let x1 = ((a.0.max(b.0) + r + 1.0).ceil() as u32).min(w);
    let y1 = ((a.1.max(b.1) + r + 1.0).ceil() as u32).min(h);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = if len2 > 0.0 {
                (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = (px - (a.0 + t * dx)).hypot(py - (a.1 + t * dy));
            let coverage = (r + 0.5 - d).clamp(0.0, 1.0);
            if coverage > 0.0 {
                let v = (255.0 * (1.0 - coverage)) as u8;
                let px = img.get_pixel_mut(x, y);
                px.0[0] = px.0[0].min(v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterize_scales_to_ink_height() {
        let ink = Ink::new(vec![Stroke::new(vec![
            Point::new(10.0, 10.0),
            Point::new(10.0, 30.0),
        ])]);
        let img = ink.rasterize(RasterOptions {
            ink_height: 40,
            padding: 5,
            pen_width: 2.0,
        });
        assert_eq!(img.height(), 50);
        // The middle of the line is ink, a corner is paper.
        assert!(img.get_pixel(5, 25).0[0] < 64);
        assert_eq!(img.get_pixel(0, 0).0[0], 255);
    }

    #[test]
    fn empty_ink_is_blank() {
        let img = Ink::default().rasterize(RasterOptions::default());
        assert!(img.pixels().all(|p| p.0[0] == 255));
    }
}
