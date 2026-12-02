//! Arabic, the part the shaper does: letters joined, lam-alef as one,
//! marks on their letters, each language's forms. What it doesn't do
//! (lengthening joins to justify a line) is `calamus-arabic`'s.

use super::fetched;

use std::sync::LazyLock;

use calamus::bidi;
use calamus::layout::{
    Align, Font, Glyph, PT, Paragraph, Run, Style, TextStyle, set_paragraph_bidi,
};

static ARABIC: LazyLock<Font> = LazyLock::new(|| fetched::font("NotoSansArabic-Regular.ttf"));

fn style(language: Option<&'static str>) -> TextStyle<'static> {
    TextStyle {
        font: &ARABIC,
        fallback: &[],
        language,
        size: 12 * PT,
        line_height: 16 * PT,
    }
}

const WIDE: i64 = 1 << 40;

fn set(text: &str, language: Option<&'static str>, width: i64, break_words: bool) -> Paragraph {
    let levels = bidi::levels(text, &[]);
    let runs = [Run {
        len: text.len(),
        style: style(language),
    }];
    let s = Style {
        strut: style(language),
        align: Align::Ragged,
    };
    set_paragraph_bidi(
        text,
        &runs,
        &s,
        &[width],
        bidi::base(text),
        &levels,
        false,
        break_words,
    )
}

/// The paragraph's glyphs in the order of the text.
fn glyphs(p: &Paragraph) -> Vec<Glyph> {
    let mut all: Vec<Glyph> = p
        .lines
        .iter()
        .flat_map(|l| l.glyphs.iter().copied())
        .collect();
    all.sort_by_key(|g| g.cluster);
    all
}

fn ids(text: &str) -> Vec<u16> {
    glyphs(&set(text, None, WIDE, false))
        .iter()
        .map(|g| g.id)
        .collect()
}

#[test]
fn a_letter_takes_the_form_of_its_place() {
    // Hah alone, then first, middle and last of three: four forms. (Hah,
    // since this font draws a beh's dot as a glyph of its own.)
    let alone = ids("ح");
    let joined = ids("ححح");
    assert_eq!((alone.len(), joined.len()), (1, 3));
    let mut forms = vec![alone[0], joined[0], joined[1], joined[2]];
    forms.sort_unstable();
    forms.dedup();
    assert_eq!(forms.len(), 4);
    // Dal joins only the letter before it, so the hah after it starts again.
    assert_eq!(ids("دح")[1], alone[0]);
    // A zero-width non-joiner parts two letters that would join.
    let parted = ids("ح\u{200C}ح");
    assert_eq!((parted[0], *parted.last().unwrap()), (alone[0], alone[0]));
}

#[test]
fn lam_and_alef_are_drawn_as_a_pair() {
    // A font may draw lam-alef as one glyph or, as this one does, as a lam
    // and an alef made for each other. Either way they aren't the lam
    // that starts لح or the alef that ends حا.
    let pair = ids("لا");
    assert!(pair.len() <= 2);
    assert_ne!(pair[0], ids("لح")[0]);
    assert_ne!(*pair.last().unwrap(), ids("حا")[1]);
    // In a word, too: the lam and alef of سلام aren't those of سلح and حا.
    let salam = ids("سلام");
    assert_ne!(salam[1], ids("سلح")[1]);
    assert_ne!(salam[2], ids("حا")[1]);
    // A tatweel between them makes them an ordinary lam and alef.
    let apart = ids("لـا");
    assert_eq!((apart[0], apart[2]), (ids("لح")[0], ids("حا")[1]));
}

#[test]
fn a_mark_sits_on_its_letter_and_takes_no_room() {
    let bare = glyphs(&set("ح", None, WIDE, false));
    let marked = glyphs(&set("حَ", None, WIDE, false));
    assert_eq!(marked.len(), 2);
    let mark = *marked.iter().find(|g| g.id != bare[0].id).expect("a mark");
    assert_eq!((mark.advance, mark.cluster), (0, 0));
    assert_eq!(marked[0].advance + marked[1].advance, bare[0].advance);
    // Marks don't come between joined letters.
    let word: Vec<u16> = ids("حَحَحَ").into_iter().filter(|&id| id != mark.id).collect();
    assert_eq!(word, ids("ححح"));
}

#[test]
fn a_word_broken_over_two_lines_stays_joined() {
    // A word wider than its line breaks inside, and its letters keep the
    // forms they have in the whole word: no final form at the line's end,
    // no initial form at the next line's start.
    let text = "ببببببببببببببببببببببببببببب";
    let whole = set(text, None, WIDE, true);
    assert_eq!(whole.lines.len(), 1);
    let broken = set(text, None, whole.lines[0].width / 3, true);
    assert!(broken.lines.len() >= 3, "{}", broken.lines.len());
    let (a, b) = (glyphs(&whole), glyphs(&broken));
    assert_eq!(
        a.iter().map(|g| g.id).collect::<Vec<_>>(),
        b.iter().map(|g| g.id).collect::<Vec<_>>()
    );
}

#[test]
fn a_language_gets_its_own_forms() {
    // ۴ ۵ ۶ (U+06F4 to U+06F6) are written differently in Persian and Urdu.
    let digits = |l| {
        glyphs(&set("۴۵۶", Some(l), WIDE, false))
            .iter()
            .map(|g| g.id)
            .collect::<Vec<_>>()
    };
    assert_ne!(digits("fa"), digits("ur"));
}
