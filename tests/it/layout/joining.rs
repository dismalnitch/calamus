//! The other scripts whose letters join as Arabic's do: Syriac in its
//! three hands, Mandaic, N'Ko, Adlam, Hanifi Rohingya, and the ones only
//! historians read. Nothing here knows the scripts; it asks of each only
//! what any of them must do: every letter has a glyph, the text runs right
//! to left, and some letter changes form between its neighbours.

use super::fetched;

use std::ops::RangeInclusive;

use calamus::bidi;
use calamus::layout::{Align, Font, PT, Run, Style, TextStyle, set_paragraph_bidi};

/// The glyph ids of `text`, in the order of the text.
fn ids(font: &'static Font, text: &str) -> Vec<u16> {
    let style = TextStyle { font, fallback: &[], language: None, size: 12 * PT, line_height: 16 * PT };
    let levels = bidi::levels(text, &[]);
    let runs = [Run { len: text.len(), style }];
    let s = Style { strut: style, align: Align::Ragged };
    let p = set_paragraph_bidi(text, &runs, &s, &[1 << 40], bidi::base(text), &levels, false, false);
    let mut glyphs: Vec<_> = p.lines.iter().flat_map(|l| l.glyphs.iter().copied()).collect();
    glyphs.sort_by_key(|g| g.cluster);
    glyphs.iter().map(|g| g.id).collect()
}

/// Every letter has a glyph and runs right to left, and at least `joining`
/// of them change form between neighbours.
fn joins(name: &str, letters: RangeInclusive<u32>) {
    script(name, letters, 5);
}

pub(super) fn script(name: &str, letters: RangeInclusive<u32>, at_least: usize) {
    // Leaked: a test's font lives as long as the test binary.
    let font: &'static Font = Box::leak(Box::new(fetched::font(name)));
    let letters: Vec<char> = letters.filter_map(char::from_u32).filter(|&c| font.has_char(c)).collect();
    assert!(letters.len() >= 10, "{name} has {} of the script's letters", letters.len());
    let mut joining = 0;
    for &c in &letters {
        let (one, three) = (c.to_string(), c.to_string().repeat(3));
        assert_eq!(bidi::base(&one), 1, "{name}: U+{:04X} doesn't run right to left", c as u32);
        let alone = ids(font, &one);
        let together = ids(font, &three);
        assert!(!alone.contains(&0) && !together.contains(&0), "{name}: U+{:04X} has no glyph", c as u32);
        if together != alone.repeat(3) {
            joining += 1;
        }
    }
    assert!(joining >= at_least, "{name}: only {joining} of {} letters change form between neighbours", letters.len());
}

#[test]
fn syriac() {
    joins("NotoSansSyriac-Regular.ttf", 0x0712..=0x072F);
    joins("NotoSansSyriacEastern-Regular.ttf", 0x0712..=0x072F);
    joins("NotoSansSyriacWestern-Regular.ttf", 0x0712..=0x072F);
}

#[test]
fn mandaic() {
    joins("NotoSansMandaic-Regular.ttf", 0x0840..=0x0858);
}

#[test]
fn nko() {
    joins("NotoSansNKo-Regular.ttf", 0x07CA..=0x07EA);
}

#[test]
fn adlam() {
    joins("NotoSansAdlam-Regular.ttf", 0x1E900..=0x1E943);
}

#[test]
fn hanifi_rohingya() {
    joins("NotoSansHanifiRohingya-Regular.ttf", 0x10D00..=0x10D23);
}

#[test]
fn manichaean() {
    joins("NotoSansManichaean-Regular.ttf", 0x10AC0..=0x10AE4);
}

#[test]
fn psalter_pahlavi() {
    joins("NotoSansPsalterPahlavi-Regular.ttf", 0x10B80..=0x10B91);
}

#[test]
fn sogdian() {
    joins("NotoSansSogdian-Regular.ttf", 0x10F30..=0x10F45);
}

/// Old Sogdian's letters stand apart: this font has one form of each.
#[test]
fn old_sogdian_is_set_unjoined() {
    script("NotoSansOldSogdian-Regular.ttf", 0x10F00..=0x10F27, 0);
}

/// The font has first, middle and last forms, and the shaper (rustybuzz
/// 0.20.1) doesn't choose them: every letter comes out in its one form.
/// Its letters do get glyphs, right to left.
#[test]
#[ignore = "rustybuzz doesn't join Old Uyghur"]
fn old_uyghur() {
    joins("NotoSerifOldUyghur-Regular.ttf", 0x10F70..=0x10F81);
}

#[test]
fn old_uyghur_is_set_unjoined_for_now() {
    script("NotoSerifOldUyghur-Regular.ttf", 0x10F70..=0x10F81, 0);
}

#[test]
fn chorasmian() {
    joins("NotoSansChorasmian-Regular.ttf", 0x10FB0..=0x10FCB);
}
