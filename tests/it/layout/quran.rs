//! The Quran as it's printed: every letter vowelled, two and three marks
//! on a letter, the signs for pausing and prostration, each verse closed
//! by a sign that holds its number. Asked of Amiri Quran (aliftype's, made
//! for this) and Noto Naskh Arabic. Nastaliq's sloping words are here too,
//! being the other thing a plain naskh test doesn't reach.
//!
//! These say the glyphs are there and where they should be. They can't say
//! the page is right to a reader's eye.

use super::fetched;

use calamus::bidi;
use calamus::layout::{Align, Font, Glyph, PT, Run, Style, TextStyle, set_paragraph_bidi};

const FACES: [&str; 2] = ["AmiriQuran.ttf", "NotoNaskhArabic-Regular.ttf"];

/// The Opening, as the Madinah text spells it.
const FATIHA: &str = "بِسْمِ ٱللَّهِ ٱلرَّحْمَـٰنِ ٱلرَّحِيمِ ۝١ ٱلْحَمْدُ لِلَّهِ رَبِّ ٱلْعَـٰلَمِينَ ۝٢ ٱلرَّحْمَـٰنِ ٱلرَّحِيمِ ۝٣ مَـٰلِكِ يَوْمِ ٱلدِّينِ ۝٤ إِيَّاكَ نَعْبُدُ وَإِيَّاكَ نَسْتَعِينُ ۝٥ ٱهْدِنَا ٱلصِّرَٰطَ ٱلْمُسْتَقِيمَ ۝٦ صِرَٰطَ ٱلَّذِينَ أَنْعَمْتَ عَلَيْهِمْ غَيْرِ ٱلْمَغْضُوبِ عَلَيْهِمْ وَلَا ٱلضَّآلِّينَ ۝٧";

fn glyphs(name: &str, text: &str) -> Vec<Glyph> {
    let font: &'static Font = Box::leak(Box::new(fetched::font(name)));
    let style = TextStyle { font, fallback: &[], language: None, size: 12 * PT, line_height: 16 * PT };
    let levels = bidi::levels(text, &[]);
    let runs = [Run { len: text.len(), style }];
    let s = Style { strut: style, align: Align::Ragged };
    let p = set_paragraph_bidi(text, &runs, &s, &[1 << 40], bidi::base(text), &levels, false, false);
    let mut glyphs: Vec<_> = p.lines.iter().flat_map(|l| l.glyphs.iter().copied()).collect();
    glyphs.sort_by_key(|g| g.cluster);
    glyphs
}

fn width(glyphs: &[Glyph]) -> i64 {
    glyphs.iter().map(|g| g.advance).sum()
}

/// The marks the Quran's text uses. (U+0656 to U+065F are other languages'.)
fn is_mark(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{0655}' | '\u{0670}' | '\u{06D6}'..='\u{06DC}' | '\u{06DF}'..='\u{06E4}' | '\u{06E7}' | '\u{06E8}' | '\u{06EA}'..='\u{06ED}')
}

#[test]
fn the_opening_has_every_glyph() {
    for name in FACES {
        let all = glyphs(name, FATIHA);
        let missing: Vec<char> = all.iter().filter(|g| g.id == 0).map(|g| FATIHA[g.cluster..].chars().next().unwrap()).collect();
        assert!(missing.is_empty(), "{name}: no glyph for {missing:?}");
    }
}

/// The vowels, and the small signs written over and under the Quran's
/// text (U+06D6 to U+06ED), each on a letter: a glyph, no room taken.
#[test]
fn every_mark_sits_on_its_letter() {
    for name in FACES {
        let bare = glyphs(name, "ح");
        for mark in ('\u{064B}'..='\u{06ED}').filter(|&c| is_mark(c)) {
            let marked = glyphs(name, &format!("ح{mark}"));
            let what = format!("{name}: U+{:04X}", mark as u32);
            assert!(marked.iter().all(|g| g.id != 0), "{what} has no glyph");
            assert!(marked.len() > bare.len(), "{what} isn't drawn");
            assert!(marked.iter().all(|g| g.cluster == 0), "{what} isn't its letter's");
            assert_eq!(width(&marked), width(&bare), "{what} takes room");
        }
    }
}

/// A shadda and a vowel on one letter are never one drawn over the other; so are an open tanwin and the small meem
/// after it.
#[test]
fn two_marks_on_a_letter_dont_collide() {
    for name in FACES {
        for (text, marks) in [("حَّ", 2), ("حِّ", 2), ("حُّ", 2), ("حٌۢ", 2), ("حًّۭ", 3)] {
            let all = glyphs(name, text);
            let base = glyphs(name, "ح")[0].id;
            let set: Vec<&Glyph> = all.iter().filter(|g| g.id != base).collect();
            // A face may draw two of them as one glyph made for the pair.
            assert!((1..=marks).contains(&set.len()), "{name}: {text:?} {all:?}");
            assert!(set.iter().all(|g| g.id != 0 && g.advance == 0), "{name}: {text:?}");
            for (i, a) in set.iter().enumerate() {
                for b in &set[i + 1..] {
                    assert_ne!((a.x, a.y), (b.x, b.y), "{name}: {text:?} sets two marks in one place");
                }
            }
        }
    }
}

/// Marks never come between joined letters: a vowelled word's letters are
/// as wide as the bare word's, and no letter falls back to standing alone.
#[test]
fn a_vowelled_word_is_as_wide_as_a_bare_one() {
    for name in FACES {
        for (vowelled, bare) in [("ٱلرَّحِيمِ", "ٱلرحيم"), ("نَسْتَعِينُ", "نستعين"), ("ٱلْمُسْتَقِيمَ", "ٱلمستقيم")] {
            let (v, b) = (glyphs(name, vowelled), glyphs(name, bare));
            assert!(v.len() > b.len(), "{name}: {vowelled}");
            assert_eq!(width(&v), width(&b), "{name}: {vowelled}");
        }
    }
}

/// The sign that ends a verse (U+06DD) is drawn around the number after
/// it: the digits take no room of their own and lie inside the sign.
#[test]
fn the_end_of_a_verse_holds_its_number() {
    for name in FACES {
        for number in ["١", "٧", "٢٨٦"] {
            let text = format!("قُلْ \u{06DD}{number}");
            let all = glyphs(name, &text);
            let at = text.find('\u{06DD}').unwrap();
            let sign = all.iter().find(|g| g.cluster == at).expect("the sign");
            let digits: Vec<&Glyph> = all.iter().filter(|g| g.cluster > at).collect();
            assert_eq!(digits.len(), number.chars().count(), "{name}: {number}");
            for d in &digits {
                assert!(d.id != 0 && d.advance == 0, "{name}: {number} {d:?}");
                assert!(d.x > sign.x && d.x < sign.x + sign.advance, "{name}: {number} is outside its sign");
            }
            // Read left to right, as numbers are, inside right-to-left text.
            assert!(digits.windows(2).all(|w| w[0].x < w[1].x), "{name}: {number}");
        }
        // Digits not after the sign are ordinary digits.
        assert!(glyphs(name, "١٢").iter().all(|g| g.advance > 0), "{name}");
    }
}

/// The signs for pausing sit over the end of a word; the prostration sign
/// and the quarter mark (rub el hizb) stand in the line like letters.
#[test]
fn the_signs_in_the_line() {
    for name in FACES {
        for sign in ['\u{06DE}', '\u{06E9}'] {
            let g = glyphs(name, &sign.to_string());
            assert!(g.len() == 1 && g[0].id != 0 && g[0].advance > 0, "{name}: U+{:04X} {g:?}", sign as u32);
        }
        // صلى over the end of a word, with a space before it or without:
        // one more glyph, and the line no wider.
        for word in ["صَلَوٰةً", "صَلَوٰةً "] {
            let (without, with) = (glyphs(name, &format!("{word} ح")), glyphs(name, &format!("{word}\u{06D6} ح")));
            assert_eq!(with.len(), without.len() + 1, "{name}: {word:?}");
            assert!(with.iter().all(|g| g.id != 0), "{name}: {word:?}");
            assert_eq!(width(&with), width(&without), "{name}: {word:?}");
        }
    }
}

/// Nastaliq writes each word sloping down to the baseline: a word's first
/// letter is set well above its last. (Naskh sets every letter on the
/// line.) The slope comes from the font joining each letter to the next
/// by its own points, and it's lost if the shaper doesn't follow them.
#[test]
fn a_nastaliq_word_slopes_down_to_the_line() {
    let name = "NotoNastaliqUrdu-Regular.ttf";
    for word in ["نستعلیق", "لکھی", "مشکل"] {
        let all = glyphs(name, word);
        assert!(all.iter().all(|g| g.id != 0), "{word}");
        let letters: Vec<&Glyph> = all.iter().filter(|g| g.advance > 0).collect();
        let (first, last) = (letters[0], letters[letters.len() - 1]);
        assert!(first.y < last.y - PT, "{word}: starts at {} and ends at {}", first.y, last.y);
        // Its last letter is the lowest: on the line.
        assert!(letters.iter().all(|g| g.y <= last.y), "{word}: {:?}", letters.iter().map(|g| g.y).collect::<Vec<_>>());
    }
    let naskh = glyphs("NotoNaskhArabic-Regular.ttf", "نستعليق");
    assert!(naskh.iter().filter(|g| g.advance > 0).all(|g| g.y == 0));
}
