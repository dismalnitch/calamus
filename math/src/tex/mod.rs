//! TeX in: LaTeX math to Typst's, by MiTeX (mitex-rs/mitex).
//!
//! MiTeX's Typst is plain Typst math, except where TeX has something
//! Typst spells differently; those it writes as calls into its own scope
//! (`mitexsqrt`, `pmatrix`, `aligned`, ...), which we bundle (the
//! `@calamus/mitex` package). So converted TeX is set in that scope.

use std::sync::LazyLock;

use mitex_spec::CommandSpec;

mod chemfig;
mod mitex;
mod out;

pub use out::to_tex;

/// The commands MiTeX knows and what each becomes: generated from the
/// scope we bundle, so they agree (see `mitex_spec_is_current`).
pub(crate) static SPEC_BYTES: &[u8] = include_bytes!("../../packages/calamus/mitex/0.2.7/spec.rkyv");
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
///
/// Chemistry and units go to the packages every equation has
/// ([`CHEMISTRY`](crate::CHEMISTRY), [`UNITS`](crate::UNITS)): mhchem's
/// `\ce{..}` to typsium's `ce`, siunitx's `\qty`/`\SI`, `\unit`/`\si` and
/// `\num` to unify's `qty`, `unit` and `num`. Their arguments are taken
/// as written, not as math. chemfig's `\chemfig{..}` goes to alchemist's
/// `skeletize` ([`STRUCTURES`](crate::STRUCTURES)); see [`chemfig`].
pub fn to_typst(tex: &str) -> Result<String, String> {
    let (tex, lifted) = lift(tex)?;
    let typst = mitex::convert_inner(&tex, mitex::LaTeXMode::Math, SPEC.clone(), mitex_parser::parse)?;
    let mut typst = quad_cases(&ordinary_bars(&typst));
    for (i, call) in lifted.iter().enumerate() {
        typst = typst.replace(placeholder(i), &format!(" {call} "));
    }
    Ok(typst)
}

/// Where a lifted call stands while MiTeX converts the rest: a character
/// from the Private Use Area, which MiTeX passes through.
fn placeholder(i: usize) -> char {
    char::from_u32(0xF0000 + i as u32).unwrap()
}

/// Takes chemistry and units out of `tex`, as the Typst calls they
/// become, leaving placeholders.
fn lift(tex: &str) -> Result<(String, Vec<String>), String> {
    let mut out = String::with_capacity(tex.len());
    let mut calls = Vec::new();
    let mut rest = tex;
    'scan: while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let after = &rest[1 + name.len()..];
        let arity = match name.as_str() {
            "ce" | "unit" | "si" | "num" | "chemfig" => 1,
            "qty" | "SI" => 2,
            _ => 0,
        };
        if arity > 0 {
            let mut args = Vec::new();
            let mut tail = after;
            for _ in 0..arity {
                match group(tail) {
                    Some((arg, next)) => {
                        args.push(arg);
                        tail = next;
                    }
                    None => {
                        // Not as written: leave it to MiTeX.
                        out.push_str(&rest[..1 + name.len()]);
                        rest = after;
                        continue 'scan;
                    }
                }
            }
            calls.push(match name.as_str() {
                "ce" => format!("#ce({});", literal(args[0].trim())),
                "unit" | "si" => format!("#unit({});", literal(&unit_words(args[0]))),
                "num" => format!("#num({});", literal(&number(args[0]))),
                "chemfig" => format!("#{};", chemfig::to_alchemist(args[0])?),
                _ => format!("#qty({}, {});", literal(&number(args[0])), literal(&unit_words(args[1]))),
            });
            out.push(placeholder(calls.len() - 1));
            rest = tail;
        } else {
            // Any other command, or an escaped character, as it is.
            let len = if name.is_empty() { 1 + rest[1..].chars().next().map_or(0, char::len_utf8) } else { 1 + name.len() };
            out.push_str(&rest[..len]);
            rest = &rest[len..];
        }
    }
    out.push_str(rest);
    Ok((out, calls))
}

/// A braced group at the start of `s` (after spaces): what's inside, and
/// what follows.
fn group(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[1..i], &s[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// siunitx's number as unify reads it: `\pm` as `+-`, no spaces.
fn number(n: &str) -> String {
    n.replace("\\pm", "+-").replace(['{', '}', ' '], "")
}

/// siunitx's unit as unify reads it: macros as words (`\kilo\gram\per
/// \second\squared` is `kilo gram per second squared`), literal units
/// as written, without braces.
fn unit_words(u: &str) -> String {
    let u = u.trim();
    if u.starts_with('\\') {
        u.split('\\').map(str::trim).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    } else {
        u.replace(['{', '}'], "").replace('.', " ")
    }
}

/// What the TeX scope gets when an equation draws a structure: alchemist's
/// calls (the prelude imports them, see [`crate::STRUCTURE_CALLS`]).
pub(crate) fn structure_scope() -> String {
    let calls: Vec<String> = crate::STRUCTURE_CALLS.iter().map(|c| format!("{c}: {c}")).collect();
    format!("#let scope = scope + ({})\n", calls.join(", "))
}

/// MiTeX's scope, and ours over it, as `scope`.
pub(crate) const SCOPE: &str = "#import \"@calamus/mitex:0.2.7\": mitex-scope\n\
    #let scope = mitex-scope + (ordvert: math.class(\"normal\", \"|\"), ordVert: math.class(\"normal\", \"‖\"), ce: ce, qty: qty, unit: unit, num: num, qtyrange: qtyrange, numrange: numrange)\n";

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
