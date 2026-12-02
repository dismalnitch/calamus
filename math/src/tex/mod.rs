//! TeX in: LaTeX math to Typst's, by MiTeX (mitex-rs/mitex).
//!
//! MiTeX's Typst is plain Typst math, except where TeX has something
//! Typst spells differently; those it writes as calls into its own scope
//! (`mitexsqrt`, `pmatrix`, `aligned`, ...), which we bundle (the
//! `@calamus/mitex` package). So converted TeX is set in that scope.

use std::sync::LazyLock;

use mitex_spec::CommandSpec;

mod mitex;
mod out;

pub use out::to_tex;

/// The commands MiTeX knows and what each becomes: generated from the
/// scope we bundle, so they agree (see `mitex_spec_is_current`).
pub(crate) static SPEC_BYTES: &[u8] = include_bytes!("../../packages/mitex/spec.rkyv");
pub(crate) static SPEC: LazyLock<CommandSpec> = LazyLock::new(|| CommandSpec::from_bytes(SPEC_BYTES));

/// LaTeX math (what goes between the dollar signs, or in an equation
/// environment) as Typst math, for MiTeX's scope ([`SCOPE`]).
///
/// Two things MiTeX's Typst sets differently from LaTeX are put right:
/// - A bare `|` or `\|` is an ordinary symbol in LaTeX (`|x|` is tight);
///   Typst spaces a lone bar as a fence. They become `#ordvert;` and
///   `#ordVert;`, ordinary bars.
/// - LaTeX's `cases` puts a quad between its columns; Typst's aligns them
///   with no gap. A quad goes after each `&` in a `cases(..)`.
pub fn to_typst(tex: &str) -> Result<String, String> {
    let typst = mitex::convert_inner(tex, mitex::LaTeXMode::Math, SPEC.clone(), mitex_parser::parse)?;
    Ok(quad_cases(&ordinary_bars(&typst)))
}

/// MiTeX's scope, and ours over it, as `scope`.
pub(crate) const SCOPE: &str = "#import \"@calamus/mitex:0.2.7\": mitex-scope\n\
    #let scope = mitex-scope + (ordvert: math.class(\"normal\", \"|\"), ordVert: math.class(\"normal\", \"‖\"))\n";

/// Bars standing alone (MiTeX spaces every token) as ordinary symbols,
/// with no space either side: Typst keeps the space around a bar.
fn ordinary_bars(typst: &str) -> String {
    let mut out = String::with_capacity(typst.len());
    let mut rest = typst;
    while !rest.is_empty() {
        let space = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
        let gap = &rest[..space];
        rest = &rest[space..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        // A bar closing a `\right|` stays a fence.
        let closes = rest[end..].trim_start().starts_with(')');
        let bar = match &rest[..end] {
            "|" if !closes => Some("#ordvert;"),
            "||" if !closes => Some("#ordVert;"),
            _ => None,
        };
        match bar {
            Some(bar) => {
                out.truncate(out.trim_end().len());
                out.push_str(bar);
                rest = rest[end..].trim_start();
            }
            None => {
                out.push_str(gap);
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
    out
}

/// A quad after each alignment point directly inside a `cases(..)`.
fn quad_cases(typst: &str) -> String {
    let mut out = String::with_capacity(typst.len());
    // For each open parenthesis, whether it opened a `cases(`.
    let mut open: Vec<bool> = Vec::new();
    let mut chars = typst.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        out.push(c);
        match c {
            '\\' => {
                // An escaped character is itself.
                if let Some((_, next)) = chars.next() {
                    out.push(next);
                }
            }
            '(' => open.push(typst[..i].ends_with("cases") && !typst[..i].ends_with("mitexcases")),
            ')' => {
                open.pop();
            }
            '&' if open.last() == Some(&true) => out.push_str("quad "),
            _ => {}
        }
    }
    out
}

/// Typst math as a Typst string literal.
pub(crate) fn literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
