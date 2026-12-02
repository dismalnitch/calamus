//! What Arabic-script text needs that shaping doesn't give it.
//!
//! Shaping is rustybuzz's: joining forms, lam-alef and the other ligatures,
//! marks on their letters, each language's forms. What's here is
//! **justifying by tatweel**: a line of Arabic is made wider by lengthening
//! the joins between letters as well as the spaces between words, and
//! only some joins can take it, some better than others.
//!
//! Which joins, and how good each is, is [raqim-kashida]'s (aliftype's
//! rules, a set per [`Hand`]). This crate turns those into bytes of the
//! text ([`points`]) and decides how far each is lengthened to fill a
//! line ([`fill`]), by tatweels (U+0640) one after another, by one tatweel
//! drawn wider, or not at all ([`Method`]). The tatweels are for the line as it's drawn,
//! never for the text: [`stretched`] gives a copy to shape, and the text
//! stays as it was typed.
//!
//! Lengths are whatever unit the caller's are, as long as it's one unit.
//!
//! [raqim-kashida]: https://docs.rs/raqim-kashida

#![forbid(unsafe_code)]

use icu_segmenter::GraphemeClusterSegmenter;
use kashida::{PatternSet, builtin_pattern_set, find_kashida_points};

/// The tatweel (kashida): a join, drawn long.
pub const TATWEEL: char = '\u{0640}';

/// The way of writing whose rules say where a tatweel goes. It follows the
/// typeface more than the language: Persian set in a naskh face stretches
/// as naskh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hand {
    /// Classical naskh, and faces like it whose letters change shape with
    /// their neighbours.
    Naskh,
    /// Nastaliq: the naskh rules, tailored.
    Nastaliq,
    /// Faces with only each letter's four basic forms, and kufic. The
    /// rules Word and the browsers use, from newspaper setting.
    Simple,
    /// Syriac.
    Syriac,
}

impl Hand {
    fn set(self) -> &'static PatternSet {
        let name = match self {
            Hand::Naskh => "arabic-naskh",
            Hand::Nastaliq => "arabic-nastaliq",
            Hand::Simple => "arabic-simple",
            Hand::Syriac => "syriac",
        };
        builtin_pattern_set(name).expect("a built-in set")
    }
}

/// A join that can be lengthened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    /// The byte of the text a tatweel goes in at: after a letter and all
    /// its marks, before the letter it joins.
    pub at: usize,
    /// How good a place it is, 0 to 9; higher is better.
    pub priority: u8,
}

/// Every join in `text` that may be lengthened, in the text's order. A
/// tatweel already typed is kept, and is itself the best place for more.
pub fn points(text: &str, hand: Hand) -> Vec<Point> {
    let (same, found) = find_kashida_points(text, hand.set(), false);
    debug_assert_eq!(same, text, "nothing was to be stripped");
    // A point is counted in grapheme clusters: after cluster `index`.
    let starts: Vec<usize> = GraphemeClusterSegmenter::new().segment_str(text).collect();
    found
        .into_iter()
        .map(|p| Point {
            at: starts[p.index as usize + 1],
            priority: p.priority,
        })
        .collect()
}

/// How a join is lengthened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// Not at all: the spaces take all a line's slack.
    None,
    /// By tatweels, one after another, each as wide as the font draws it.
    /// A join grows a whole tatweel at a time.
    Repeat,
    /// By one tatweel, drawn as wide as is wanted. A join grows by any
    /// amount, so a line fills exactly; whoever draws it has to be able to
    /// draw a glyph wider than it is. It suits a face whose joins are flat.
    Stretch,
}

/// Tatweels to draw at one place in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tatweels {
    /// As [`Point::at`].
    pub at: usize,
    /// How many to put in the text that's shaped: one, by [`Method::Stretch`].
    pub count: u32,
    /// How wide they are together, as drawn. By [`Method::Repeat`] that's
    /// `count` of the font's tatweel; by [`Method::Stretch`] it's whatever
    /// the one tatweel is to be drawn at.
    pub width: i64,
}

/// The one join each word of `text` lengthens at: its best (several long
/// joins in a word are a thing typographers avoid). Among equals,
/// the last in the text. Words are what whitespace separates.
fn best_of_each_word(text: &str, hand: Hand) -> Vec<Point> {
    let mut best: Vec<(usize, Point)> = Vec::new();
    let mut word = 0;
    let mut from = 0;
    for p in points(text, hand) {
        if text[from..p.at].contains(char::is_whitespace) {
            word += 1;
        }
        from = p.at;
        match best.last_mut() {
            Some((w, b)) if *w == word => {
                if p.priority >= b.priority {
                    *b = p;
                }
            }
            _ => best.push((word, p)),
        }
    }
    best.into_iter().map(|(_, p)| p).collect()
}

/// A join that a line may lengthen, as glue: it has no width of its own,
/// a line can't break at it, and it takes its share of a line's slack by
/// its stretch, as the spaces do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Join {
    /// As [`Point::at`].
    pub at: usize,
    /// How readily it lengthens, measured as a space's stretch is.
    pub stretch: i64,
}

/// How readily a join of this priority lengthens, beside a space that
/// stretches by `space`: the best join half as readily as the space, the
/// worst a twentieth. A join is never as ready as a space, so on a line
/// with spaces the spaces always take most of the slack and words stay
/// apart.
pub fn stretch(priority: u8, space: i64) -> i64 {
    space * (i64::from(priority.min(9)) + 1) / 20
}

/// The joins of `text` that lengthen, in the text's order: each word's
/// best, with its stretch beside a space that stretches by `space`. Give
/// these to a line breaker as glue. None by [`Method::None`].
pub fn joins(text: &str, hand: Hand, method: Method, space: i64) -> Vec<Join> {
    if method == Method::None {
        return Vec::new();
    }
    let joins = best_of_each_word(text, hand).into_iter();
    joins.map(|p| Join { at: p.at, stretch: stretch(p.priority, space) }).filter(|j| j.stretch > 0).collect()
}

/// Lengthen a line's `joins` to take their share of its `slack`. The line's
/// spaces stretch by `spaces` in all, and every stretch on the line, space
/// or join, takes slack in proportion (TeX's one ratio for a line): the
/// joins get `slack` times their stretch over all the stretch there is.
///
/// By [`Method::Stretch`] each join grows by exactly its own share. By
/// [`Method::Repeat`] a join grows a whole tatweel at a time, and one
/// join's share is seldom a whole tatweel, so the joins' shares are put
/// together, rounded to the nearest whole number of tatweels, and handed
/// out one at a time, the stretchiest join first, round after round. On a
/// line with spaces the joins never take more than half the slack that
/// way, so the spaces still take most.
///
/// No join grows past `most` tatweels' width, the font's tatweel being
/// `tatweel` wide. What the joins don't take of the slack is the spaces'.
/// What comes back is in the text's order.
///
/// Nothing comes back when the line is to shrink, or when `tatweel` isn't
/// above zero: the font has none.
pub fn fill(joins: &[Join], method: Method, slack: i64, spaces: i64, tatweel: i64, most: u32) -> Vec<Tatweels> {
    if method == Method::None || slack <= 0 || tatweel <= 0 || most == 0 {
        return Vec::new();
    }
    let spaces = spaces.max(0);
    let theirs: i128 = joins.iter().map(|j| i128::from(j.stretch.max(0))).sum();
    let all = i128::from(spaces) + theirs;
    if theirs == 0 {
        return Vec::new();
    }
    let share = |stretch: i128| i64::try_from(i128::from(slack) * stretch / all).expect("no more than the slack");
    let mut counts = vec![0u32; joins.len()];
    let mut widths = vec![0i64; joins.len()];
    match method {
        Method::Repeat => {
            let room = if spaces > 0 { slack / 2 } else { slack };
            let mut left = ((share(theirs) + tatweel / 2) / tatweel).min(room / tatweel);
            // The stretchiest first; among equals, the first in the text.
            let mut order: Vec<usize> = (0..joins.len()).filter(|&i| joins[i].stretch > 0).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(joins[i].stretch));
            'rounds: for _ in 0..most {
                for &i in &order {
                    if left == 0 {
                        break 'rounds;
                    }
                    counts[i] += 1;
                    widths[i] += tatweel;
                    left -= 1;
                }
            }
        }
        _ => {
            let widest = i64::from(most) * tatweel;
            for (i, j) in joins.iter().enumerate().filter(|(_, j)| j.stretch > 0) {
                widths[i] = share(i128::from(j.stretch)).min(widest);
                counts[i] = 1;
            }
        }
    }
    let filled = joins.iter().zip(counts).zip(widths);
    filled.filter(|&(_, width)| width > 0).map(|((j, count), width)| Tatweels { at: j.at, count, width }).collect()
}

/// `text` with the tatweels in, to shape and draw. `tatweels` is in the
/// text's order, as [`fill`] gives it.
///
/// # Panics
///
/// If the tatweels aren't in order, or one isn't between two characters.
pub fn stretched(text: &str, tatweels: &[Tatweels]) -> String {
    let extra: usize = tatweels
        .iter()
        .map(|t| t.count as usize * TATWEEL.len_utf8())
        .sum();
    let mut out = String::with_capacity(text.len() + extra);
    let mut from = 0;
    for t in tatweels {
        out.push_str(&text[from..t.at]);
        out.extend(std::iter::repeat_n(TATWEEL, t.count as usize));
        from = t.at;
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests;
