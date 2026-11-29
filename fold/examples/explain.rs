//! `explain <term>…`: each term as search sees it, character by character.

use calamus_fold::{Builtin, Folding, Romanizer, unicode_name};

fn main() {
    let folding = Folding::default();
    for term in std::env::args().skip(1) {
        println!("{term}  →  {}", folding.fold(&term));
        for piece in folding.explain(&term) {
            if piece.text.trim().is_empty() {
                continue;
            }
            let roman = Builtin
                .romanize(piece.text, &[])
                .map(|r| r.text)
                .unwrap_or_default();
            let why: Vec<String> = piece
                .steps
                .iter()
                .map(|s| format!("{} → {} ({})", s.from, s.to, s.rule.describe()))
                .collect();
            println!(
                "  {:<3} {:<14} {:<40} {}",
                piece.text,
                roman,
                unicode_name(piece.text),
                why.join(", ")
            );
        }
    }
}
