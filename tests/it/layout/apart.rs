//! The scripts that run right to left with letters standing apart: the
//! Aramaic family, old Arabia's, Iran's, and the rest. Each needs only its
//! direction and a glyph for every letter; the three that put marks on
//! letters or stack them (Thaana, Samaritan, Kharoshthi) are asked for
//! that too.

use super::fetched;
use super::joining::script;

use std::ops::RangeInclusive;

use calamus::bidi;
use calamus::layout::{Align, Font, Glyph, PT, Run, Style, TextStyle, set_paragraph_bidi};

/// Every letter has a glyph and runs right to left.
fn apart(name: &str, letters: RangeInclusive<u32>) {
    script(name, letters, 0);
}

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

/// `mark` set on `letter` has a glyph, takes no room, and belongs to the
/// letter.
fn a_mark_takes_no_room(name: &str, letter: char, mark: char) {
    let bare = glyphs(name, &letter.to_string());
    let marked = glyphs(name, &format!("{letter}{mark}"));
    let what = format!("{name}: U+{:04X} on U+{:04X}", mark as u32, letter as u32);
    assert!(marked.len() > bare.len(), "{what}: no glyph of its own");
    assert!(marked.iter().all(|g| g.id != 0 && g.cluster == 0), "{what}");
    let width = |g: &[Glyph]| g.iter().map(|g| g.advance).sum::<i64>();
    assert_eq!(width(&marked), width(&bare), "{what}");
}

#[test]
fn the_aramaic_family() {
    apart("NotoSansPhoenician-Regular.ttf", 0x10900..=0x10915);
    apart("NotoSansImperialAramaic-Regular.ttf", 0x10840..=0x10855);
    apart("NotoSansNabataean-Regular.ttf", 0x10880..=0x1089E);
    apart("NotoSansPalmyrene-Regular.ttf", 0x10860..=0x10876);
    apart("NotoSansHatran-Regular.ttf", 0x108E0..=0x108F5);
    apart("NotoSansElymaic-Regular.ttf", 0x10FE0..=0x10FF5);
}

#[test]
fn old_arabia() {
    apart("NotoSansOldSouthArabian-Regular.ttf", 0x10A60..=0x10A7C);
    apart("NotoSansOldNorthArabian-Regular.ttf", 0x10A80..=0x10A9C);
}

#[test]
fn iran() {
    apart("NotoSansAvestan-Regular.ttf", 0x10B00..=0x10B35);
    apart("NotoSansInscriptionalPahlavi-Regular.ttf", 0x10B60..=0x10B72);
    apart("NotoSansInscriptionalParthian-Regular.ttf", 0x10B40..=0x10B55);
}

#[test]
fn old_turkic_and_old_hungarian() {
    apart("NotoSansOldTurkic-Regular.ttf", 0x10C00..=0x10C48);
    apart("NotoSansOldHungarian-Regular.ttf", 0x10C80..=0x10CB2);
    apart("NotoSansOldHungarian-Regular.ttf", 0x10CC0..=0x10CF2);
}

#[test]
fn the_mediterranean_and_the_nile() {
    apart("NotoSansLydian-Regular.ttf", 0x10920..=0x10939);
    apart("NotoSansCypriot-Regular.ttf", 0x10800..=0x1083F);
    // Meroitic's hieroglyphs, then its cursive.
    apart("NotoSansMeroitic-Regular.ttf", 0x10980..=0x1099F);
    apart("NotoSansMeroitic-Regular.ttf", 0x109A0..=0x109B7);
}

#[test]
fn yezidi_and_mende_kikakui() {
    apart("NotoSerifYezidi-Regular.ttf", 0x10E80..=0x10EA9);
    apart("NotoSansMendeKikakui-Regular.ttf", 0x1E800..=0x1E8C4);
}

#[test]
fn thaana() {
    let name = "NotoSansThaana-Regular.ttf";
    apart(name, 0x0780..=0x07A5);
    // Its vowels, abafili to sukun, each on a letter.
    for mark in (0x07A6..=0x07B0).filter_map(char::from_u32) {
        a_mark_takes_no_room(name, '\u{078B}', mark);
    }
}

#[test]
fn samaritan() {
    let name = "NotoSansSamaritan-Regular.ttf";
    apart(name, 0x0800..=0x0815);
    for mark in (0x0816..=0x082D).filter_map(char::from_u32) {
        // Three of these are letters that take room, not marks.
        if matches!(mark, '\u{081A}' | '\u{0824}' | '\u{0828}') {
            continue;
        }
        a_mark_takes_no_room(name, '\u{0801}', mark);
    }
}

#[test]
fn kharoshthi() {
    let name = "NotoSansKharoshthi-Regular.ttf";
    apart(name, 0x10A10..=0x10A35);
    // Its vowels and the marks beside them, each on a ka.
    for mark in [0x10A01, 0x10A02, 0x10A03, 0x10A05, 0x10A06, 0x10A0C, 0x10A0D, 0x10A0E, 0x10A0F] {
        a_mark_takes_no_room(name, '\u{10A10}', char::from_u32(mark).unwrap());
    }
}

/// A consonant, a virama and a consonant are drawn as one stack, not as
/// the two letters side by side with a virama between.
#[test]
fn kharoshthi_stacks_its_consonants() {
    let name = "NotoSansKharoshthi-Regular.ttf";
    let ids = |text: &str| glyphs(name, text).iter().map(|g| g.id).collect::<Vec<_>>();
    // sa + ta, and va + ra.
    for (a, b) in [('\u{10A2F}', '\u{10A1F}'), ('\u{10A2C}', '\u{10A2A}')] {
        let apart = ids(&format!("{a}{b}"));
        let stacked = glyphs(name, &format!("{a}\u{10A3F}{b}"));
        let what = format!("U+{:04X} on U+{:04X}", b as u32, a as u32);
        assert!(stacked.iter().all(|g| g.id != 0 && g.cluster == 0), "{what}: {stacked:?}");
        assert_ne!(stacked.iter().map(|g| g.id).collect::<Vec<_>>(), apart, "{what}");
        let width: i64 = stacked.iter().map(|g| g.advance).sum();
        let side_by_side: i64 = glyphs(name, &format!("{a}{b}")).iter().map(|g| g.advance).sum();
        assert!(width < side_by_side, "{what}: as wide as the two apart");
    }
}
