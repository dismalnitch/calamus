//! Try the recognizers side by side.
//!
//! ```text
//! hw image <picture> [backend…]      text from a picture
//! hw ink <ink.json> [backend…]       text from ink
//! hw scribble <ink.json> [backend]   ink through a Scribble session: events
//! hw synth "<text>" <ink.json>       fake handwriting ink, from a Hershey script font
//! hw render <ink.json> <out.png>     draw ink as the image backends see it
//! hw backends                        what this build has
//! ```
//!
//! Backends: google, vision, tesseract, ocrs, trocr, and line-split pairs
//! like `lines+trocr` (projection profile) or `ocrs+trocr` (ocrs's
//! detector). For ink, image backends read a rasterized copy. With no
//! backend named, runs every one built in.
//!
//! `--lang <bcp47>` (repeatable) sets the language hints.
//!
//! ```text
//! cargo run -p calamus-handwriting --example hw --features google,vision,tesseract,ocrs,trocr -- image page.png
//! ```

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use calamus_handwriting::scribble::BlankSurface;
use calamus_handwriting::{
    Hints, ImageRecognizer, Ink, InkRecognizer, LineByLine, Point, Projection, RasterOptions,
    Rasterized, Scribble, ScribbleEvent, Stroke,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut hints = Hints::default();
    while let Some(i) = args.iter().position(|a| a == "--lang") {
        args.remove(i);
        if i < args.len() {
            hints.languages.push(args.remove(i));
        }
    }
    let usage = "usage: hw image|page|ink|scribble|synth|render|backends …";
    let (command, rest) = args.split_first().ok_or(usage)?;
    match command.as_str() {
        "backends" => {
            println!("ink:   {}", ink_backends().join(" "));
            println!("image: {}", image_backends().join(" "));
        }
        #[cfg(feature = "claude")]
        "page" => {
            // A whole page in color, read by Claude as Markdown.
            let (path, tiers) = rest
                .split_first()
                .ok_or("hw page <png> [--notes] [haiku|sonnet|opus…]")?;
            let png = std::fs::read(path)?;
            let notes_only = tiers.iter().any(|t| t == "--notes");
            let tiers: Vec<String> = tiers.iter().filter(|t| *t != "--notes").cloned().collect();
            let tiers = or_all(&tiers, vec!["sonnet".into()]);
            use calamus_handwriting::backends::claude::{NOTES_PROMPT, PAGE_PROMPT};
            let prompt = if notes_only { NOTES_PROMPT } else { PAGE_PROMPT };
            for tier in tiers {
                report(&format!("claude-{tier}"), || {
                    let claude = calamus_handwriting::backends::claude::Claude::from_env(
                        format!("claude-{tier}-5-5"),
                    )?;
                    Ok(claude.read_page(&png, prompt)?)
                });
            }
        }
        "image" => {
            let (path, names) = rest.split_first().ok_or("hw image <picture> [backend…]")?;
            let image = image::open(path)?.into_luma8();
            for name in or_all(names, image_backends()) {
                report(&name, || {
                    let r = image_backend(&name)?;
                    let lines = r.recognize_image(&image, &hints)?;
                    Ok(lines
                        .iter()
                        .map(|l| l.text().to_string())
                        .collect::<Vec<_>>()
                        .join("\n"))
                });
            }
        }
        "ink" => {
            let (path, names) = rest.split_first().ok_or("hw ink <ink.json> [backend…]")?;
            let ink = load_ink(path)?;
            for name in or_all(names, ink_backends()) {
                report(&name, || {
                    let r = ink_backend(&name)?;
                    let cands = r.recognize_ink(&ink, &hints)?;
                    Ok(cands
                        .iter()
                        .take(5)
                        .map(|c| c.text.clone())
                        .collect::<Vec<_>>()
                        .join(" | "))
                });
            }
        }
        "scribble" => {
            let (path, names) = rest
                .split_first()
                .ok_or("hw scribble <ink.json> [backend]")?;
            let ink = load_ink(path)?;
            let name = names
                .first()
                .cloned()
                .unwrap_or_else(|| ink_backends()[0].clone());
            let mut session = Scribble::new(ink_backend(&name)?);
            session.config.hints = hints;
            let mut last = 0.0;
            for stroke in ink.strokes {
                last = stroke.end().map_or(last, |p| p.t);
                for e in session.stroke(stroke, &BlankSurface)? {
                    show(&e);
                }
                if let Some(e) = session.tick(last, &BlankSurface)? {
                    show(&e);
                }
            }
            if let Some(e) = session.tick(last + 10_000.0, &BlankSurface)? {
                show(&e);
            }
        }
        "synth" => {
            let [text, out] = rest else {
                return Err("hw synth \"<text>\" <ink.json>".into());
            };
            let ink = hershey_ink(text)?;
            std::fs::write(out, serde_json::to_string(&ink)?)?;
            eprintln!("{} strokes", ink.strokes.len());
        }
        "render" => {
            let [path, out] = rest else {
                return Err("hw render <ink.json> <out.png>".into());
            };
            load_ink(path)?
                .rasterize(RasterOptions::default())
                .save(out)?;
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}

fn show(e: &ScribbleEvent) {
    match e {
        ScribbleEvent::Write {
            bounds, candidates, ..
        } => {
            let texts: Vec<&str> = candidates.iter().take(5).map(|c| c.text.as_str()).collect();
            println!(
                "write at ({:.0}, {:.0}): {}",
                bounds.x,
                bounds.y,
                texts.join(" | ")
            );
        }
        ScribbleEvent::Gesture {
            gesture, bounds, ..
        } => {
            println!(
                "{gesture:?} over ({:.0}, {:.0}) {:.0}×{:.0}",
                bounds.x, bounds.y, bounds.width, bounds.height
            );
        }
    }
}

fn or_all(names: &[String], all: Vec<String>) -> Vec<String> {
    if names.is_empty() {
        all
    } else {
        names.to_vec()
    }
}

fn report(name: &str, f: impl FnOnce() -> Result<String>) {
    let start = Instant::now();
    let result = f();
    let ms = start.elapsed().as_millis();
    match result {
        Ok(text) => println!("── {name} ({ms} ms)\n{text}"),
        Err(e) => println!("── {name} ({ms} ms)\n  ✗ {e}"),
    }
}

fn load_ink(path: impl AsRef<Path>) -> Result<Ink> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

#[allow(unused_mut, clippy::vec_init_then_push)] // Pushes depend on features.
fn image_backends() -> Vec<String> {
    let mut v: Vec<&str> = Vec::new();
    #[cfg(all(feature = "vision", target_vendor = "apple"))]
    v.push("vision");
    #[cfg(feature = "trocr")]
    v.push("lines+trocr");
    #[cfg(all(feature = "trocr", feature = "ocrs"))]
    v.push("ocrs+trocr");
    #[cfg(feature = "claude")]
    v.extend(["claude-haiku", "claude-sonnet", "claude-opus"]);
    #[cfg(feature = "ocrs")]
    v.push("ocrs");
    #[cfg(feature = "tesseract")]
    v.push("tesseract");
    v.into_iter().map(String::from).collect()
}

fn ink_backends() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    #[cfg(feature = "google")]
    v.push("google".into());
    v.extend(image_backends().into_iter().map(|n| {
        if n == "lines+trocr" {
            "trocr".into()
        } else {
            n
        }
    }));
    v
}

#[allow(unreachable_code)] // Without backend features, every name is an error.
fn image_backend(name: &str) -> Result<Box<dyn ImageRecognizer>> {
    if let Some((finder, reader)) = name.split_once('+') {
        let reader = image_backend(reader)?;
        return Ok(match finder {
            "lines" => Box::new(LineByLine::new(Projection::default(), reader)),
            #[cfg(feature = "ocrs")]
            "ocrs" => Box::new(LineByLine::new(
                calamus_handwriting::backends::ocrs::Ocrs::new()?,
                reader,
            )),
            _ => return Err(format!("no line finder {finder:?} (lines, ocrs)").into()),
        });
    }
    Ok(match name {
        #[cfg(all(feature = "vision", target_vendor = "apple"))]
        "vision" => Box::new(calamus_handwriting::backends::vision::AppleVision::default()),
        #[cfg(feature = "claude")]
        claude if claude.starts_with("claude-") => {
            let tier = claude.trim_start_matches("claude-");
            Box::new(calamus_handwriting::backends::claude::Claude::from_env(
                format!("claude-{tier}-5-5"),
            )?)
        }
        #[cfg(feature = "tesseract")]
        "tesseract" => Box::new(calamus_handwriting::backends::tesseract::Tesseract::default()),
        #[cfg(feature = "ocrs")]
        "ocrs" => Box::new(calamus_handwriting::backends::ocrs::Ocrs::new()?),
        #[cfg(feature = "trocr")]
        "trocr" => Box::new(calamus_handwriting::backends::trocr::TrOcr::new()?),
        _ => {
            return Err(
                format!("no image backend {name:?} in this build (try `hw backends`)").into(),
            );
        }
    })
}

fn ink_backend(name: &str) -> Result<Box<dyn InkRecognizer>> {
    #[cfg(feature = "google")]
    if name == "google" {
        return Ok(Box::new(
            calamus_handwriting::backends::google::GoogleInputTools::default(),
        ));
    }
    let mut r = Rasterized::new(image_backend(name)?);
    // TrOCR was trained on scanned lines: thinner pen, more margin.
    r.raster = RasterOptions {
        ink_height: 64,
        padding: 24,
        pen_width: 2.5,
    };
    Ok(Box::new(r))
}

/// Writes `text` in Hershey Script Simplex, one stroke per pen-down, with
/// made-up but plausible timing (10 ms a point, 120 ms between strokes).
///
/// `{font:chars}` writes `chars` in another Hershey font from
/// `fixtures/fetched/<font>.jhf` (`greek`, `mathlow`, `mathupp`: each maps
/// ASCII to its own glyphs), and `{sub:chars}` / `{sup:chars}` write small
/// and low or high, for H₂O and x².
fn hershey_ink(text: &str) -> Result<Ink> {
    let scale = 2.0;
    let (mut pen_x, mut pen_y, mut t) = (0.0f32, 0.0f32, 0.0f64);
    let mut ink = Ink::default();
    for (font, size, rise, run) in spans(text) {
        let glyphs = load_font(font)?;
        let s = scale * size;
        for c in run.chars() {
            if c == '\n' {
                pen_x = 0.0;
                pen_y += 40.0 * scale;
                continue;
            }
            let Some(g) = (c as usize).checked_sub(32).and_then(|i| glyphs.get(i)) else {
                continue;
            };
            for stroke in &g.strokes {
                let points = stroke
                    .iter()
                    .map(|&(x, y)| {
                        t += 10.0;
                        Point::at(pen_x + (x - g.left) * s, pen_y + rise * scale + y * s, t)
                    })
                    .collect();
                ink.push(Stroke::new(points));
                t += 120.0;
            }
            pen_x += (g.right - g.left) * s;
        }
    }
    Ok(ink)
}

/// Splits `{font:chars}` markup into (font, size, baseline shift, text).
fn spans(text: &str) -> Vec<(&str, f32, f32, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push(("scripts", 1.0, 0.0, &rest[..open]));
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let inner = &rest[open + 1..open + close];
        let (name, chars) = inner.split_once(':').unwrap_or(("scripts", inner));
        out.push(match name {
            "sub" => ("scripts", 0.6, 6.0, chars),
            "sup" => ("scripts", 0.6, -9.0, chars),
            font => (font, 1.0, 0.0, chars),
        });
        rest = &rest[open + close + 1..];
    }
    out.push(("scripts", 1.0, 0.0, rest));
    out
}

fn load_font(name: &str) -> Result<Vec<Glyph>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/fetched/{name}.jhf"));
    let font = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "{}: {e} (run handwriting/fixtures/fetch.sh)",
            path.display()
        )
    })?;
    Ok(parse_jhf(&font))
}

struct Glyph {
    left: f32,
    right: f32,
    strokes: Vec<Vec<(f32, f32)>>,
}

/// Hershey's .jhf: per glyph a 5-character number, a 3-character count of
/// coordinate pairs, then the pairs as characters offset from 'R'; the
/// first pair is the left and right side bearings, " R" lifts the pen.
fn parse_jhf(src: &str) -> Vec<Glyph> {
    let chars: Vec<char> = src.chars().filter(|&c| c != '\n' && c != '\r').collect();
    let mut glyphs = Vec::new();
    let mut i = 0;
    let v = |c: char| c as i32 as f32 - 'R' as i32 as f32;
    while i + 8 <= chars.len() {
        let count: usize = chars[i + 5..i + 8]
            .iter()
            .collect::<String>()
            .trim()
            .parse()
            .unwrap_or(0);
        let body = &chars[i + 8..(i + 8 + 2 * count).min(chars.len())];
        i += 8 + 2 * count;
        if body.len() < 2 {
            continue;
        }
        let mut strokes = vec![Vec::new()];
        for pair in body[2..].chunks(2) {
            if pair == [' ', 'R'] {
                strokes.push(Vec::new());
            } else if let [x, y] = pair {
                strokes
                    .last_mut()
                    .expect("never empty")
                    .push((v(*x), v(*y)));
            }
        }
        strokes.retain(|s| !s.is_empty());
        glyphs.push(Glyph {
            left: v(body[0]),
            right: v(body[1]),
            strokes,
        });
    }
    glyphs
}
