//! What a search term turns into, and why, one character at a time.
//!
//! Search matches text after folding it: `H₂O` finds `H2O`, `µm` (micro sign)
//! finds `μm` (Greek mu), `∑` finds `Σ`. Folding that the user can't see is
//! a trap: a search finds things it shouldn't, or misses things and nobody
//! knows why. So the folding here is explainable. [`Folding::explain`] splits
//! a term into graphemes and says, for each, every rule that changed it, and
//! [`Folding::fold`] is defined as the concatenation of those pieces, so what
//! a view shows is exactly what the index does.
//!
//! [`Romanizer`] is the other half: a way to read and type each character
//! ("μ" is "mu", "∫" is "integral", "ж" is "zh"), for a view to show next to
//! the character, or for an index to match typed spellings.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

/// Which rules run. Each is a [`Rule`] that [`Folding::explain`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Folding {
    /// Unicode compatibility (NFKC): `₂` → `2`, `ℓ` → `l`, `µ` → `μ`, `ﬁ` → `fi`.
    pub compatibility: bool,
    /// Characters that mean the same in notes: `∑` → `Σ`, `−` → `-`, `ς` → `σ`.
    pub equivalents: bool,
    /// Letters that a reader (or a recognizer) can't tell apart from a more
    /// common one: `ƒ` → `f`, `ɑ` → `a`, `ɸ` → `φ`.
    pub lookalikes: bool,
    /// Lowercase.
    pub case: bool,
    /// Accents off Latin, Greek and Cyrillic letters: `é` → `e`, `ά` → `α`.
    /// Never off kana (`が` stays `が`) or other scripts where the mark makes
    /// a different letter.
    pub marks: bool,
    /// Hebrew vowel points, dagesh, rafe and the shin and sin dots:
    /// `שָׁלוֹם` → `שלום`.
    pub points: bool,
    /// Hebrew cantillation accents and meteg.
    pub cantillation: bool,
    /// Drop whitespace, since handwriting's spacing is unreliable (`H2 O`).
    /// Off, every space folds to U+0020.
    pub drop_whitespace: bool,
}

impl Default for Folding {
    fn default() -> Folding {
        Folding {
            compatibility: true,
            equivalents: true,
            lookalikes: true,
            case: true,
            marks: true,
            points: true,
            cantillation: true,
            drop_whitespace: false,
        }
    }
}

/// One rule that changed a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    Compatibility,
    Equivalent,
    Lookalike,
    Case,
    Marks,
    /// Hebrew vowel points or accents ([`Folding::points`],
    /// [`Folding::cantillation`]).
    Points,
    Whitespace,
}

impl Rule {
    /// Whether a view should point this out unasked. Everyone expects search
    /// to ignore case and spacing, and a reader of Hebrew that it ignores
    /// vowel points; the other rules are what surprise people.
    pub fn is_surprising(self) -> bool {
        !matches!(self, Rule::Case | Rule::Points | Rule::Whitespace)
    }

    /// A few words for a view.
    pub fn describe(self) -> &'static str {
        match self {
            Rule::Compatibility => "same character, other form",
            Rule::Equivalent => "means the same",
            Rule::Lookalike => "looks the same",
            Rule::Case => "ignoring case",
            Rule::Marks => "ignoring accents",
            Rule::Points => "ignoring vowel points and accents",
            Rule::Whitespace => "ignoring spaces",
        }
    }
}

/// What one rule did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub rule: Rule,
    pub from: String,
    pub to: String,
}

/// One grapheme of the term and what it folds to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece<'a> {
    /// Byte range in the term.
    pub range: Range<usize>,
    pub text: &'a str,
    /// What the index sees. Empty when the piece folds away (a dropped space).
    pub folded: String,
    /// Every rule that changed it, in order. Empty when `folded == text`.
    pub steps: Vec<Step>,
}

impl Piece<'_> {
    pub fn changed(&self) -> bool {
        !self.steps.is_empty()
    }
}

impl Folding {
    /// The term as the index sees it.
    pub fn fold(&self, term: &str) -> String {
        self.explain(term).into_iter().map(|p| p.folded).collect()
    }

    /// The term, grapheme by grapheme, with what each folds to and why.
    pub fn explain<'a>(&self, term: &'a str) -> Vec<Piece<'a>> {
        term.grapheme_indices(true)
            .map(|(at, g)| {
                let mut steps = Vec::new();
                let folded = self.fold_grapheme(g, &mut steps);
                Piece {
                    range: at..at + g.len(),
                    text: g,
                    folded,
                    steps,
                }
            })
            .collect()
    }

    fn fold_grapheme(&self, g: &str, steps: &mut Vec<Step>) -> String {
        let mut s = g.to_string();
        if s.chars().all(char::is_whitespace) {
            let to = if self.drop_whitespace { "" } else { " " };
            apply(steps, Rule::Whitespace, &mut s, to.into());
            return s;
        }
        // One pass can make work for an earlier rule (lowercasing Ɑ gives
        // the lookalike ɑ), so repeat until nothing changes. That makes
        // folding idempotent, which the index relies on.
        for _ in 0..4 {
            let before = steps.len();
            if self.compatibility {
                let to = s.nfkc().collect();
                apply(steps, Rule::Compatibility, &mut s, to);
            }
            if self.equivalents {
                let to = s.chars().map(|c| EQUIVALENTS.get(c).unwrap_or(c)).collect();
                apply(steps, Rule::Equivalent, &mut s, to);
            }
            if self.lookalikes {
                let to = s.chars().map(|c| LOOKALIKES.get(c).unwrap_or(c)).collect();
                apply(steps, Rule::Lookalike, &mut s, to);
            }
            if self.case {
                let to = s.to_lowercase();
                apply(steps, Rule::Case, &mut s, to);
            }
            if self.marks {
                let to = strip_marks(&s);
                apply(steps, Rule::Marks, &mut s, to);
            }
            if self.points || self.cantillation {
                let to = s
                    .chars()
                    .filter(|&c| !(self.points && is_point(c) || self.cantillation && is_accent(c)))
                    .collect();
                apply(steps, Rule::Points, &mut s, to);
            }
            if steps.len() == before {
                break;
            }
        }
        s
    }
}

/// Moves `s` to `to`, noting the step if it changed anything.
fn apply(steps: &mut Vec<Step>, rule: Rule, s: &mut String, to: String) {
    if to != *s {
        steps.push(Step {
            rule,
            from: std::mem::replace(s, to.clone()),
            to,
        });
    }
}

/// Accents off letters of the scripts where an accent is a decoration on
/// the same letter, for search: Latin, Greek, Cyrillic.
fn strip_marks(s: &str) -> String {
    let base = s.nfd().next();
    if !base.is_some_and(accents_are_decoration) {
        return s.to_string();
    }
    s.nfd().filter(|&c| !is_combining_mark(c)).nfc().collect()
}

fn accents_are_decoration(c: char) -> bool {
    matches!(c as u32,
        0x0041..=0x024F   // Latin, Latin-1, Latin Extended-A and B
        | 0x0370..=0x052F // Greek, Cyrillic, Cyrillic Supplement
        | 0x1E00..=0x1FFF // Latin Extended Additional, Greek Extended
    )
}

/// A Hebrew vowel point, dagesh, rafe, or shin or sin dot.
pub fn is_point(c: char) -> bool {
    matches!(c, '\u{05B0}'..='\u{05BC}' | '\u{05BF}' | '\u{05C1}' | '\u{05C2}' | '\u{05C7}')
}

/// A Hebrew cantillation accent, meteg, or the upper or lower dot.
pub fn is_accent(c: char) -> bool {
    matches!(c, '\u{0591}'..='\u{05AF}' | '\u{05BD}' | '\u{05C4}' | '\u{05C5}')
}

/// A sorted char → char table.
struct Table(&'static [(char, char)]);

impl Table {
    fn get(&self, c: char) -> Option<char> {
        self.0
            .binary_search_by_key(&c, |&(k, _)| k)
            .ok()
            .map(|i| self.0[i].1)
    }
}

static EQUIVALENTS: Table = Table(&[
    ('ς', 'σ'), // final sigma
    ('ϲ', 'σ'), // lunate sigma
    ('־', ' '), // maqaf, which joins two Hebrew words
    ('ך', 'כ'), // Hebrew final letters
    ('ם', 'מ'),
    ('ן', 'נ'),
    ('ף', 'פ'),
    ('ץ', 'צ'),
    ('‐', '-'), // hyphen
    ('‑', '-'), // non-breaking hyphen
    ('‒', '-'), // figure dash
    ('–', '-'), // en dash
    ('‘', '\''),
    ('’', '\''),
    ('“', '"'),
    ('”', '"'),
    ('∆', 'Δ'), // increment
    ('∏', 'Π'), // n-ary product
    ('∑', 'Σ'), // n-ary summation
    ('−', '-'), // minus sign
    ('∕', '/'), // division slash
    ('∗', '*'), // asterisk operator
]);

static LOOKALIKES: Table = Table(&[
    ('ƒ', 'f'), // f with hook (florin)
    ('ɑ', 'a'), // Latin alpha
    ('ɛ', 'ε'), // Latin open e
    ('ɣ', 'γ'), // Latin gamma
    ('ɩ', 'ι'), // Latin iota
    ('ɸ', 'φ'), // Latin phi
    ('ʋ', 'υ'), // v with hook
    ('ꞵ', 'β'), // Latin beta
]);

/// How to read and type a character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Romanization {
    /// Latin letters: `alpha`, `integral`, `zh`, `han`.
    pub text: String,
    pub how: How,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// The character's name: Greek letters, math and science symbols.
    Name,
    /// Letters for its sound, by the named scheme. `deunicode` doesn't know
    /// the language, so a kanji gets its Mandarin reading.
    Transliteration(&'static str),
}

/// Spells characters in Latin letters, one grapheme at a time.
///
/// Romanization depends on language (漢 is "han" in Mandarin, "kan" in
/// Japanese), so callers pass what they know; a language-aware romanizer
/// (ICU4X transliterators, a pinyin or kana table) fits behind this.
pub trait Romanizer {
    /// `None` for a grapheme that is already plain ASCII, or that this
    /// romanizer can't spell.
    fn romanize(&self, grapheme: &str, languages: &[&str]) -> Option<Romanization>;
}

/// Greek letters and symbols by name, everything else by `deunicode`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Builtin;

impl Romanizer for Builtin {
    fn romanize(&self, grapheme: &str, _languages: &[&str]) -> Option<Romanization> {
        if grapheme.is_ascii() {
            return None;
        }
        let mut chars = grapheme.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && let Some(name) = symbol_name(c)
        {
            return Some(Romanization {
                text: name.into(),
                how: How::Name,
            });
        }
        // Accented Latin and the like: name the base letter if it's one of ours.
        if let Some(base) = grapheme.nfd().next()
            && base != grapheme.chars().next().unwrap_or(base)
            && let Some(name) = symbol_name(base)
        {
            return Some(Romanization {
                text: name.into(),
                how: How::Name,
            });
        }
        let text = deunicode::deunicode(grapheme).trim().to_lowercase();
        (!text.is_empty() && text != "[?]").then_some(Romanization {
            text,
            how: How::Transliteration("deunicode"),
        })
    }
}

/// Unicode's name for every character in `grapheme`, joined with " + ".
pub fn unicode_name(grapheme: &str) -> String {
    grapheme
        .chars()
        .map(|c| match unicode_names2::name(c) {
            Some(n) => n.to_string(),
            None => format!("U+{:04X}", c as u32),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

const GREEK: [&str; 25] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
    "lambda", "mu", "nu", "xi", "omicron", "pi", "rho", "sigma", "sigma", "tau", "upsilon", "phi",
    "chi", "psi", "omega",
];
const GREEK_CAPITALS: [&str; 25] = [
    "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa",
    "Lambda", "Mu", "Nu", "Xi", "Omicron", "Pi", "Rho", "Sigma", "Sigma", "Tau", "Upsilon", "Phi",
    "Chi", "Psi", "Omega",
];

fn symbol_name(c: char) -> Option<&'static str> {
    Some(match c {
        // α..ω includes final sigma ς at U+03C2; Α..Ω has a hole there.
        'Α'..='Ω' if c != '\u{3A2}' => GREEK_CAPITALS[(c as u32 - 0x391) as usize],
        'α'..='ω' => GREEK[(c as u32 - 0x3B1) as usize],
        'ϐ' => "beta",
        'ϑ' => "theta",
        'ϒ' => "Upsilon",
        'ϕ' => "phi",
        'ϖ' => "pi",
        'ϰ' => "kappa",
        'ϱ' => "rho",
        'ϲ' => "sigma",
        'ϵ' => "epsilon",
        'µ' => "micro",
        '°' => "degrees",
        '±' => "plus-minus",
        '×' => "times",
        '÷' => "divided by",
        '·' => "dot",
        '′' => "prime",
        '″' => "double prime",
        'ℏ' => "h-bar",
        'ℓ' => "ell",
        'ℵ' => "aleph",
        '←' => "left arrow",
        '→' => "right arrow",
        '↔' => "left-right arrow",
        '⇌' => "equilibrium",
        '⇒' => "implies",
        '⇔' => "if and only if",
        '∀' => "for all",
        '∂' => "partial",
        '∃' => "there exists",
        '∅' => "empty set",
        '∆' => "increment",
        '∇' => "nabla",
        '∈' => "in",
        '∉' => "not in",
        '∏' => "product",
        '∑' => "sum",
        '−' => "minus",
        '∓' => "minus-plus",
        '√' => "square root",
        '∝' => "proportional to",
        '∞' => "infinity",
        '∠' => "angle",
        '∧' => "and",
        '∨' => "or",
        '∩' => "intersection",
        '∪' => "union",
        '∫' => "integral",
        '∮' => "contour integral",
        '∴' => "therefore",
        '∼' => "tilde",
        '≈' => "approximately",
        '≡' => "identical to",
        '≠' => "not equal",
        '≤' => "less or equal",
        '≥' => "greater or equal",
        '≪' => "much less than",
        '≫' => "much greater than",
        '⊂' => "subset",
        '⊆' => "subset or equal",
        '⊥' => "perpendicular",
        '⊗' => "tensor",
        '⊕' => "direct sum",
        '⟨' => "left angle",
        '⟩' => "right angle",
        _ => return None,
    })
}

mod find;

#[cfg(test)]
mod tests;
