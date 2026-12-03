//! calamus-math
//!
//! Equations for Calamus. Typst sets them (upstream Typst, unmodified,
//! embedded: see Ganderworks/postillae#108 for its size and speed), in a
//! world of our own that holds only our math fonts and the packages we
//! bundle, with no files and no downloads. What Typst sets comes back as a
//! [`Drawing`]: filled and stroked paths in points, glyphs already outlined,
//! so a platform draws it with its own path primitives and nothing else,
//! the same on every platform.
//!
//! An equation is written in Typst's math syntax ([`set`]); TeX comes in
//! through [`tex::to_typst`] and goes back out by [`tex::to_tex`].

mod draw;
mod packages;
pub mod tex;
mod world;

pub use draw::{Drawing, Paint, Segment, Shape, Stroke};
pub use packages::{REPLACEABLE, bundled, replace_cetz};
pub use world::MathFont;

use typst::diag::SourceDiagnostic;
use typst_layout::PagedDocument;

/// How an equation is set: on its own (displayed, as a block), or in a
/// line of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Display,
    Inline,
}

/// What to set an equation with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub font: MathFont,
    /// The text size, in points.
    pub size: f64,
    pub style: Style,
}

impl Default for Options {
    fn default() -> Self {
        Options { font: MathFont::default(), size: 12.0, style: Style::default() }
    }
}

/// Why an equation couldn't be set: Typst's message, and the stretch of
/// the equation it's about (byte offsets into the equation), where it
/// can say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub range: Option<std::ops::Range<usize>>,
}

/// An equation's source: Typst's math syntax, or LaTeX's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Equation<'a> {
    Typst(&'a str),
    Tex(&'a str),
}

/// Sets `math`, an equation in Typst's math syntax (what goes between the
/// dollar signs).
pub fn set(math: &str, options: Options) -> Result<Drawing, Vec<Problem>> {
    set_equation(Equation::Typst(math), options)
}

/// Sets `tex`, LaTeX math (what goes between the dollar signs), by way of
/// Typst ([`tex::to_typst`]).
pub fn set_tex(tex: &str, options: Options) -> Result<Drawing, Vec<Problem>> {
    set_equation(Equation::Tex(tex), options)
}

/// Sets an equation. Problems' ranges are into Typst source only; TeX's
/// problems come back without one.
pub fn set_equation(equation: Equation, options: Options) -> Result<Drawing, Vec<Problem>> {
    let (open, close) = match options.style {
        // The newline before the closing dollar ends a line comment the
        // equation might end with.
        Style::Display => ("$ ", "\n $"),
        Style::Inline => ("$", "\n$"),
    };
    let (text, start, len) = match equation {
        Equation::Typst(math) => {
            let prelude = prelude(options, math.contains("skeletize"));
            (format!("{prelude}{open}{math}{close}"), prelude.len() + open.len(), math.len())
        }
        Equation::Tex(tex) => {
            let math = tex::to_typst(tex).map_err(|message| vec![Problem { message, range: None }])?;
            let structures = math.contains("#skeletize(");
            let text = format!(
                "{}{}{}{open}#eval({}, mode: \"math\", scope: scope){close}",
                prelude(options, structures),
                tex::SCOPE,
                if structures { tex::structure_scope() } else { String::new() },
                tex::literal(&math)
            );
            (text, usize::MAX, 0)
        }
    };
    within_time_limit(move || {
        let world = world::MathWorld::new(text);
        let document = typst::compile::<PagedDocument>(&world)
            .output
            .map_err(|errors| problems(&world, &errors, start, len))?;
        let page = document
            .pages()
            .first()
            .ok_or_else(|| vec![Problem { message: "nothing was set".into(), range: None }])?;
        Ok(draw::drawing(&page.frame))
    })
}

/// How long an equation may take to set. Debug builds set a first
/// structure in about 0.2 s, and later ones in 0.04 s, so 2 s means
/// something has run away: a loop in Typst typed into an equation, or a
/// swapped-in CeTZ ([`replace_cetz`]) that never finishes.
pub const TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How many equations that ran past [`TIME_LIMIT`] may still be running
/// before others are refused outright.
pub const RUNAWAYS_ALLOWED: usize = 2;

/// Equations past their time limit that haven't finished yet.
static RUNAWAYS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Sets an equation on a thread of its own, waiting at most [`TIME_LIMIT`].
/// Typst can't be stopped part way (nor can the WebAssembly it runs for
/// CeTZ), so one that runs past it is left to finish on its own, its
/// result unused, and we answer that it took too long. Each keystroke in
/// a runaway equation would start another, so only [`RUNAWAYS_ALLOWED`]
/// may be running at once; while they are, nothing new is set. A Typst
/// panic comes back as a problem, too, not a crash.
fn within_time_limit(
    set: impl FnOnce() -> Result<Drawing, Vec<Problem>> + Send + 'static,
) -> Result<Drawing, Vec<Problem>> {
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    let problem = |message: String| vec![Problem { message, range: None }];
    if RUNAWAYS.load(Ordering::SeqCst) >= RUNAWAYS_ALLOWED {
        return Err(problem(
            "still finishing equations that took too long to set; try again in a moment".into(),
        ));
    }
    let (send, receive) = mpsc::channel();
    // Whether we stopped waiting: the thread, finishing, takes itself off
    // the runaways if so. Behind a lock, so it can't finish between our
    // giving up and our counting it.
    let abandoned = Arc::new(Mutex::new(false));
    let theirs = abandoned.clone();
    let spawned = std::thread::Builder::new()
        .name("calamus-math".into())
        // Typst recurses deeply through layout; the default 2 MB isn't
        // always enough.
        .stack_size(16 << 20)
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(set))
                .unwrap_or_else(|_| Err(vec![Problem { message: "Typst failed while setting this".into(), range: None }]));
            let abandoned = theirs.lock().unwrap_or_else(|e| e.into_inner());
            if *abandoned {
                RUNAWAYS.fetch_sub(1, Ordering::SeqCst);
            } else {
                let _ = send.send(result);
            }
        });
    if let Err(e) = spawned {
        return Err(problem(format!("couldn't start setting the equation: {e}")));
    }
    match receive.recv_timeout(TIME_LIMIT) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(problem("Typst failed while setting this".into())),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let mut gave_up = abandoned.lock().unwrap_or_else(|e| e.into_inner());
            // It may have finished just now.
            if let Ok(result) = receive.try_recv() {
                return result;
            }
            *gave_up = true;
            RUNAWAYS.fetch_add(1, Ordering::SeqCst);
            Err(problem(format!(
                "took too long to set (over {} s); is something in it running away?",
                TIME_LIMIT.as_secs()
            )))
        }
    }
}

/// What every equation can call beyond Typst's own: chemistry (typsium's
/// `ce`) and units (unify's `qty`, `unit`, `num`, `qtyrange`, `numrange`).
pub const CHEMISTRY: &str = "@preview/typsium:0.3.2";
pub const UNITS: &str = "@preview/unify:0.8.1";

/// Skeletal structures: alchemist's `skeletize` and what goes inside it,
/// drawn by CeTZ (LGPL-3.0-or-later; see the README). Imported only into
/// an equation that draws one, since CeTZ is slow to load the first time.
pub const STRUCTURES: &str = "@preview/alchemist:0.2.0";
pub(crate) const STRUCTURE_CALLS: [&str; 14] = [
    "skeletize", "fragment", "branch", "cycle", "single", "double", "triple",
    "cram-filled-right", "cram-filled-left", "cram-dashed-right", "cram-dashed-left",
    "cram-hollow-right", "cram-hollow-left", "plus-link",
];

/// What comes before an equation: a page exactly its size, in our font,
/// with chemistry and units to hand, and structures if it draws one.
fn prelude(options: Options, structures: bool) -> String {
    let family = options.font.family();
    let size = options.size;
    format!(
        "#set page(width: auto, height: auto, margin: 0pt, fill: none)\n\
         #set text(font: \"{family}\", size: {size}pt, top-edge: \"bounds\", bottom-edge: \"bounds\", fallback: false)\n\
         #show math.equation: set text(font: \"{family}\")\n\
         #import \"{CHEMISTRY}\": ce\n\
         #import \"{UNITS}\": qty, unit, num, qtyrange, numrange\n{}",
        if structures { structures_prelude() } else { String::new() }
    )
}

/// alchemist's calls, with `skeletize` drawing its lines as chemfig does:
/// 0.4pt at 10pt (TikZ's line width), so 0.04em at any size. CeTZ's own
/// default (1pt whatever the size) is heavier than chemfig's at text sizes.
fn structures_prelude() -> String {
    let calls: Vec<&str> = STRUCTURE_CALLS.iter().copied().filter(|c| *c != "skeletize").collect();
    format!(
        "#import \"{STRUCTURES}\": {}\n\
         #import \"{STRUCTURES}\" as alchemist\n\
         #let skeletize(config: (:), body) = {{\n\
           let line = black + 0.04em\n\
           let lines = (single: (stroke: line), double: (stroke: line), triple: (stroke: line))\n\
           alchemist.cetz.canvas({{\n\
             alchemist.cetz.draw.set-style(stroke: line)\n\
             alchemist.draw-skeleton-config(lines)(config: config, body)\n\
           }})\n\
         }}\n",
        calls.join(", ")
    )
}

fn problems(world: &world::MathWorld, errors: &[SourceDiagnostic], start: usize, len: usize) -> Vec<Problem> {
    use typst::WorldExt;
    errors
        .iter()
        .map(|e| {
            let range = world
                .range(e.span)
                .filter(|r| start != usize::MAX && r.start >= start && r.start <= start + len)
                .map(|r| r.start - start..(r.end.saturating_sub(start)).min(len));
            Problem { message: e.message.to_string(), range }
        })
        .collect()
}

#[cfg(test)]
mod tests;
