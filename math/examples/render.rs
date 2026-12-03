//! Draws equations to PNGs, as a platform would from a Drawing: paths only.
//!
//!     cargo run -p calamus-math --example render -- out.png 'a/b' [--tex] [--stix] [--size 24]
use calamus_math::{MathFont, Options, Segment, set, set_tex};
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Transform};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = &args[0];
    let math = &args[1];
    let tex = args.iter().any(|a| a == "--tex");
    let font = if args.iter().any(|a| a == "--stix") { MathFont::StixTwo } else { MathFont::NewComputerModern };
    let size = args.iter().position(|a| a == "--size").map(|i| args[i + 1].parse().unwrap()).unwrap_or(24.0);
    let options = Options { font, size, ..Options::default() };
    let d = if tex { set_tex(math, options) } else { set(math, options) }.unwrap_or_else(|e| panic!("{e:?}"));
    let pad = 8.0;
    let mut pixmap = Pixmap::new((d.width + 2.0 * pad).ceil() as u32, (d.height + 2.0 * pad).ceil() as u32).unwrap();
    pixmap.fill(Color::WHITE);
    let ts = Transform::from_translate(pad as f32, pad as f32);
    // The baseline, faintly.
    let mut base = Paint::default();
    base.set_color_rgba8(255, 0, 0, 60);
    pixmap.fill_rect(Rect::from_xywh(0.0, (pad + d.baseline) as f32, pixmap.width() as f32, 0.5).unwrap(), &base, Transform::identity(), None);
    for s in &d.shapes {
        let mut pb = PathBuilder::new();
        for seg in &s.path {
            match *seg {
                Segment::Move { x, y } => pb.move_to(x as f32, y as f32),
                Segment::Line { x, y } => pb.line_to(x as f32, y as f32),
                Segment::Quad { x1, y1, x, y } => pb.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
                Segment::Cubic { x1, y1, x2, y2, x, y } => pb.cubic_to(x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32),
                Segment::Close => pb.close(),
            }
        }
        let Some(path) = pb.finish() else { continue };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        let color = |p: calamus_math::Paint| match p {
            calamus_math::Paint::Text => [0, 0, 0, 255],
            calamus_math::Paint::Color(c) => c,
        };
        if let Some(f) = s.fill {
            let [r, g, b, a] = color(f);
            paint.set_color_rgba8(r, g, b, a);
            pixmap.fill_path(&path, &paint, FillRule::Winding, ts, None);
        }
        if let Some(st) = s.stroke {
            let [r, g, b, a] = color(st.paint);
            paint.set_color_rgba8(r, g, b, a);
            let stroke = tiny_skia::Stroke { width: st.width as f32, line_cap: if st.round { LineCap::Round } else { LineCap::Butt }, ..Default::default() };
            pixmap.stroke_path(&path, &paint, &stroke, ts, None);
        }
    }
    pixmap.save_png(out).unwrap();
}
