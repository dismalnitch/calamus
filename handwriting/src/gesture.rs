//! Editing gestures drawn with the pen: the strokes that aren't writing.
//!
//! A classifier only looks at the stroke's shape. Whether a shape *is* a
//! gesture depends on where it lands (a scribble over empty paper is a
//! drawing; over text it's a delete), and [`crate::scribble`] decides that.
//!
//! Two classifiers to try: [`Heuristic`], a handful of measurements with
//! hand-set thresholds, and [`DollarP`], the $P point-cloud recognizer
//! (Vatavu, Anthony and Wobbrock, 2012), which matches against example
//! strokes and so can learn new gestures from a few samples.

use crate::ink::{Point, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gesture {
    /// A zigzag back and forth: delete what's under it.
    ScratchOut,
    /// A loop around something: select it.
    Encircle,
    /// A straight up-and-down line: split a word there, or join across a
    /// space.
    VerticalBar,
    /// A straight line across: strike out (or select) what it crosses.
    Strikethrough,
}

pub trait GestureClassifier {
    /// The gesture `stroke` looks like, if any.
    fn classify(&self, stroke: &Stroke) -> Option<Gesture>;
}

/// Measurements of one stroke, after resampling to evenly spaced points.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    /// Path length over the longer side of the bounding box. A straight line
    /// is 1, a zigzag with three passes about 3.
    pub ink_per_extent: f32,
    /// Start-to-end distance over path length: 1 for a straight line.
    pub straightness: f32,
    /// Start-to-end distance over the bounding box's diagonal: near 0 for a
    /// closed loop.
    pub openness: f32,
    /// Total signed turning, in turns (one full loop ≈ ±1).
    pub winding: f32,
    /// How many times the pen reverses along its main axis.
    pub reversals: usize,
    /// Angle of the start-to-end line from horizontal, in degrees, 0..=90.
    pub slope_degrees: f32,
}

impl Shape {
    pub fn of(stroke: &Stroke) -> Option<Shape> {
        let b = stroke.bounds()?;
        let extent = b.width.max(b.height);
        let length = stroke.length();
        if length < 1e-3 || extent < 1e-3 {
            return None;
        }
        let pts = resample(&stroke.points, 48);
        let (start, end) = (pts[0], pts[pts.len() - 1]);
        let chord = start.distance(end);

        let mut winding = 0.0f32;
        for w in pts.windows(3) {
            let a = (w[1].y - w[0].y).atan2(w[1].x - w[0].x);
            let c = (w[2].y - w[1].y).atan2(w[2].x - w[1].x);
            let mut d = c - a;
            while d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            }
            while d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            winding += d;
        }

        // Reversals along whichever axis the stroke spans more of, ignoring
        // jitter smaller than a tenth of that span.
        let horizontal = b.width >= b.height;
        let along = |p: Point| if horizontal { p.x } else { p.y };
        let threshold = extent * 0.1;
        let mut reversals = 0;
        let mut direction = 0i8;
        let mut anchor = along(pts[0]);
        for &p in &pts[1..] {
            let d = along(p) - anchor;
            if d.abs() >= threshold {
                let dir = if d > 0.0 { 1 } else { -1 };
                if direction != 0 && dir != direction {
                    reversals += 1;
                }
                direction = dir;
                anchor = along(p);
            } else if (direction > 0 && d > 0.0) || (direction < 0 && d < 0.0) {
                anchor = along(p);
            }
        }

        let slope = (end.y - start.y)
            .abs()
            .atan2((end.x - start.x).abs())
            .to_degrees();
        Some(Shape {
            ink_per_extent: length / extent,
            straightness: chord / length,
            openness: chord / b.diagonal(),
            winding: winding / std::f32::consts::TAU,
            reversals,
            slope_degrees: slope,
        })
    }
}

/// Thresholds on [`Shape`].
#[derive(Debug, Clone, Copy)]
pub struct Heuristic {
    pub min_scratch_reversals: usize,
    pub min_scratch_ink: f32,
    pub max_loop_openness: f32,
    pub min_loop_winding: f32,
    pub min_line_straightness: f32,
    /// Degrees off vertical (or horizontal) a line may lean.
    pub line_tolerance_degrees: f32,
}

impl Default for Heuristic {
    fn default() -> Heuristic {
        Heuristic {
            min_scratch_reversals: 3,
            min_scratch_ink: 2.5,
            max_loop_openness: 0.3,
            min_loop_winding: 0.8,
            min_line_straightness: 0.93,
            line_tolerance_degrees: 20.0,
        }
    }
}

impl GestureClassifier for Heuristic {
    fn classify(&self, stroke: &Stroke) -> Option<Gesture> {
        let s = Shape::of(stroke)?;
        if s.reversals >= self.min_scratch_reversals && s.ink_per_extent >= self.min_scratch_ink {
            return Some(Gesture::ScratchOut);
        }
        if s.openness <= self.max_loop_openness && s.winding.abs() >= self.min_loop_winding {
            return Some(Gesture::Encircle);
        }
        if s.straightness >= self.min_line_straightness {
            if s.slope_degrees >= 90.0 - self.line_tolerance_degrees {
                return Some(Gesture::VerticalBar);
            }
            if s.slope_degrees <= self.line_tolerance_degrees {
                return Some(Gesture::Strikethrough);
            }
        }
        None
    }
}

/// The $P recognizer: each template is a cloud of points, normalized for
/// position and size; a stroke is the template whose cloud it lies closest
/// to. Ignores stroke direction and order, keeps orientation.
#[derive(Debug, Clone)]
pub struct DollarP {
    templates: Vec<(Gesture, Vec<Point>)>,
    /// Matches farther than this are no gesture. In normalized units: the
    /// cloud fits a unit box, and the distance is summed over
    /// [`DollarP::POINTS`] points.
    pub max_distance: f32,
}

impl DollarP {
    pub const POINTS: usize = 32;

    pub fn empty() -> DollarP {
        DollarP {
            templates: Vec::new(),
            max_distance: 6.0,
        }
    }

    /// One synthetic template for each [`Gesture`].
    pub fn with_builtin_templates() -> DollarP {
        let mut p = DollarP::empty();
        let zigzag = (0..=6)
            .map(|i| Point::new(if i % 2 == 0 { 0.0 } else { 100.0 }, i as f32 * 4.0))
            .collect();
        p.add(Gesture::ScratchOut, &[Stroke::new(zigzag)]);
        let circle = (0..=40)
            .map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU;
                Point::new(50.0 + 60.0 * a.cos(), 50.0 + 30.0 * a.sin())
            })
            .collect();
        p.add(Gesture::Encircle, &[Stroke::new(circle)]);
        p.add(
            Gesture::VerticalBar,
            &[Stroke::new(vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 100.0),
            ])],
        );
        p.add(
            Gesture::Strikethrough,
            &[Stroke::new(vec![
                Point::new(0.0, 0.0),
                Point::new(100.0, 2.0),
            ])],
        );
        p
    }

    /// Teach it another example of `gesture`. Several examples per gesture
    /// help; strokes drawn by the user help most.
    pub fn add(&mut self, gesture: Gesture, strokes: &[Stroke]) {
        let points: Vec<Point> = strokes
            .iter()
            .flat_map(|s| s.points.iter().copied())
            .collect();
        if let Some(cloud) = normalize(&points) {
            self.templates.push((gesture, cloud));
        }
    }

    /// The nearest template and its distance.
    pub fn nearest(&self, stroke: &Stroke) -> Option<(Gesture, f32)> {
        let cloud = normalize(&stroke.points)?;
        self.templates
            .iter()
            .map(|(g, t)| (*g, cloud_distance(&cloud, t).min(cloud_distance(t, &cloud))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

impl GestureClassifier for DollarP {
    fn classify(&self, stroke: &Stroke) -> Option<Gesture> {
        let (g, d) = self.nearest(stroke)?;
        (d <= self.max_distance).then_some(g)
    }
}

/// `n` points evenly spaced along the path.
fn resample(points: &[Point], n: usize) -> Vec<Point> {
    let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    if points.len() < 2 || length == 0.0 {
        return vec![points.first().copied().unwrap_or(Point::new(0.0, 0.0)); n];
    }
    let step = length / (n - 1) as f32;
    let mut out = vec![points[0]];
    let mut acc = 0.0;
    let mut prev = points[0];
    let mut i = 1;
    while i < points.len() {
        let cur = points[i];
        let d = prev.distance(cur);
        if acc + d >= step && d > 0.0 {
            let t = (step - acc) / d;
            let q = Point::new(prev.x + t * (cur.x - prev.x), prev.y + t * (cur.y - prev.y));
            out.push(q);
            prev = q;
            acc = 0.0;
        } else {
            acc += d;
            prev = cur;
            i += 1;
        }
    }
    out.truncate(n);
    while out.len() < n {
        out.push(points[points.len() - 1]);
    }
    out
}

/// Resampled, scaled into a unit box, centered on the origin.
fn normalize(points: &[Point]) -> Option<Vec<Point>> {
    if points.is_empty() {
        return None;
    }
    let pts = resample(points, DollarP::POINTS);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let size = (x1 - x0).max(y1 - y0);
    if size <= 0.0 {
        return None;
    }
    let n = pts.len() as f32;
    let cx = pts.iter().map(|p| p.x).sum::<f32>() / n;
    let cy = pts.iter().map(|p| p.y).sum::<f32>() / n;
    Some(
        pts.iter()
            .map(|p| Point::new((p.x - cx) / size, (p.y - cy) / size))
            .collect(),
    )
}

/// $P's greedy cloud match, tried from several starting points, with
/// earlier matches weighted more.
fn cloud_distance(a: &[Point], b: &[Point]) -> f32 {
    let n = a.len();
    let step = (n as f32).sqrt().floor().max(1.0) as usize;
    let mut best = f32::MAX;
    for start in (0..n).step_by(step) {
        let mut matched = vec![false; n];
        let mut sum = 0.0;
        for k in 0..n {
            let i = (start + k) % n;
            let (j, d) = b
                .iter()
                .enumerate()
                .filter(|(j, _)| !matched[*j])
                .map(|(j, q)| (j, a[i].distance(*q)))
                .min_by(|x, y| x.1.total_cmp(&y.1))
                .expect("clouds are the same size");
            matched[j] = true;
            sum += (1.0 - k as f32 / n as f32) * d;
        }
        best = best.min(sum);
    }
    best
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn zigzag(x: f32, y: f32, width: f32, height: f32, passes: usize) -> Stroke {
        let pts = (0..=passes * 8)
            .map(|i| {
                let t = i as f32 / 8.0;
                let phase = t.fract();
                let forward = (t as usize).is_multiple_of(2);
                let fx = if forward { phase } else { 1.0 - phase };
                Point::new(x + fx * width, y + height * t / passes as f32)
            })
            .collect();
        Stroke::new(pts)
    }

    pub(crate) fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Stroke {
        Stroke::new(
            (0..=60)
                .map(|i| {
                    let a = i as f32 / 60.0 * std::f32::consts::TAU;
                    Point::new(cx + rx * a.cos(), cy + ry * a.sin())
                })
                .collect(),
        )
    }

    pub(crate) fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Stroke {
        Stroke::new(
            (0..=10)
                .map(|i| i as f32 / 10.0)
                .map(|t| Point::new(x0 + t * (x1 - x0), y0 + t * (y1 - y0)))
                .collect(),
        )
    }

    /// Roughly a cursive "e": a small loop that runs on.
    fn letter_e() -> Stroke {
        Stroke::new(
            (0..=30)
                .map(|i| {
                    let a = i as f32 / 30.0 * 1.6 * std::f32::consts::PI;
                    Point::new(10.0 + 8.0 * a.cos() + i as f32 * 0.6, 10.0 - 8.0 * a.sin())
                })
                .collect(),
        )
    }

    fn check(c: &dyn GestureClassifier) {
        assert_eq!(
            c.classify(&zigzag(0.0, 0.0, 120.0, 20.0, 4)),
            Some(Gesture::ScratchOut)
        );
        assert_eq!(
            c.classify(&ellipse(50.0, 20.0, 60.0, 18.0)),
            Some(Gesture::Encircle)
        );
        assert_eq!(
            c.classify(&line(10.0, 0.0, 12.0, 40.0)),
            Some(Gesture::VerticalBar)
        );
        assert_eq!(
            c.classify(&line(0.0, 10.0, 150.0, 14.0)),
            Some(Gesture::Strikethrough)
        );
    }

    #[test]
    fn heuristic_tells_the_gestures_apart() {
        check(&Heuristic::default());
        assert_eq!(Heuristic::default().classify(&letter_e()), None);
    }

    #[test]
    fn dollar_p_tells_the_gestures_apart() {
        check(&DollarP::with_builtin_templates());
    }

    #[test]
    fn resample_gives_n_points() {
        let pts = resample(&line(0.0, 0.0, 10.0, 0.0).points, 7);
        assert_eq!(pts.len(), 7);
        assert!((pts[3].x - 5.0).abs() < 1e-3);
    }
}
