//! Finding a term in a text the way search matches it: both folded, and
//! each match mapped back to the text as written.

use std::ops::Range;

use crate::{Folding, is_accent, is_point};

/// A text folded, with where each piece of the result came from.
struct Mapped {
    text: String,
    /// For each grapheme of the original, in order: where its folded form
    /// starts in `text`, and its byte range in the original.
    pieces: Vec<(usize, Range<usize>)>,
}

impl Mapped {
    /// `text` folded, every run of whitespace one space.
    fn new(folding: &Folding, text: &str) -> Mapped {
        let mut out = String::with_capacity(text.len());
        let mut pieces = Vec::new();
        for p in folding.explain(text) {
            pieces.push((out.len(), p.range.clone()));
            if p.folded == " " && out.ends_with(' ') {
                continue;
            }
            out.push_str(&p.folded);
        }
        Mapped { text: out, pieces }
    }

    /// The original's byte range behind `range` of the folded text, widened
    /// to whole graphemes.
    fn original(&self, range: Range<usize>) -> Range<usize> {
        let first = self
            .pieces
            .partition_point(|(at, _)| *at <= range.start)
            .saturating_sub(1);
        let last = self
            .pieces
            .partition_point(|(at, _)| *at < range.end)
            .saturating_sub(1);
        self.pieces[first].1.start..self.pieces[last.max(first)].1.end
    }
}

/// `s` with every run of whitespace one space, and none at either end.
fn spaced(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Folding {
    /// Where `term` is in `text`: byte ranges of `text`, in order, whole
    /// graphemes, not overlapping. Both are folded first, so what matches
    /// is what search matches: `cafe` finds `Café`, `µm` finds `μm`. Runs
    /// of whitespace match any run of whitespace.
    ///
    /// A Hebrew word typed with vowel points or accents is held to them:
    /// `שָׁלוֹם` finds only `שלום` pointed that way, while `שלום` typed bare
    /// finds it however it's pointed. (The kinds a word was typed with are
    /// the ones it's held to: a word typed with points but no accents
    /// matches whatever accents the text has.)
    pub fn find(&self, text: &str, term: &str) -> Vec<Range<usize>> {
        let words: Vec<&str> = term.split_whitespace().collect();
        let joiner = if self.drop_whitespace { "" } else { " " };
        let needle = words
            .iter()
            .map(|w| spaced(&self.fold(w)))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(joiner);
        if needle.is_empty() {
            return Vec::new();
        }
        let mapped = Mapped::new(self, text);
        let mut found: Vec<Range<usize>> = mapped
            .text
            .match_indices(&needle)
            .map(|(at, m)| mapped.original(at..at + m.len()))
            .collect();
        // Words held to the marks they were typed with.
        let held = self.held(&words);
        if !held.is_empty() {
            found.retain(|r| {
                held.iter().all(|h| {
                    let tokens = h.folding.tokens(&text[r.clone()]);
                    tokens.get(h.at..h.at + h.tokens.len()) == Some(&h.tokens[..])
                })
            });
        }
        // Widening to whole graphemes can make two matches meet.
        let mut out: Vec<Range<usize>> = Vec::with_capacity(found.len());
        for r in found {
            match out.last_mut() {
                Some(last) if r.start < last.end => last.end = last.end.max(r.end),
                _ => out.push(r),
            }
        }
        out
    }

    /// A text folded and split into words; with whitespace dropped, one.
    fn tokens(&self, s: &str) -> Vec<String> {
        let folded = self.fold(s);
        if self.drop_whitespace {
            return vec![folded];
        }
        folded.split_whitespace().map(str::to_string).collect()
    }

    /// The words of a term that keep some of their marks, each with the
    /// folding that keeps them and where its folded words are among the
    /// term's.
    fn held(&self, words: &[&str]) -> Vec<Held> {
        if self.drop_whitespace {
            // One token: the term's marks, all together.
            let term = words.join(" ");
            let folding = self.keeping(&term);
            return if folding == *self {
                Vec::new()
            } else {
                vec![Held { tokens: folding.tokens(&term), folding, at: 0 }]
            };
        }
        let mut held = Vec::new();
        let mut at = 0;
        for w in words {
            let folding = self.keeping(w);
            let tokens = folding.tokens(w);
            let count = tokens.len();
            if folding != *self {
                held.push(Held { folding, tokens, at });
            }
            at += count;
        }
        held
    }

    /// This folding, but keeping the kinds of Hebrew marks `word` has.
    fn keeping(&self, word: &str) -> Folding {
        Folding {
            points: self.points && !word.chars().any(is_point),
            cantillation: self.cantillation && !word.chars().any(is_accent),
            ..*self
        }
    }
}

/// A word of a term that keeps some of its marks.
struct Held {
    folding: Folding,
    /// The word, folded that way, as words (a maqaf makes two).
    tokens: Vec<String>,
    /// Where the first of them is among the term's words.
    at: usize,
}
