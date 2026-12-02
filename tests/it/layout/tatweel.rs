//! Justifying Arabic by lengthening its joins: a font told to
//! ([`Font::lengthening`]) gives each word's best join a share of a
//! justified line's stretch, drawn as tatweels shaped into the word.

use super::fetched;

use std::sync::LazyLock;

use calamus::bidi;
use calamus::layout::{Align, Font, Glyph, Hand, Line, Method, PT, Paragraph, Run, Style, TextStyle, set_paragraph_bidi};

const TEXT: &str = "قال أفلاطون الخط عقال العقل وقال إقليدس الخط هندسة روحانية ظهرت بآلة جسمانية وقال غيره الخط لسان اليد وبهجة الضمير وسفير العقول ووصي الفكر وسلاح المعرفة وأنس الإخوان عند الفرقة ومحادثتهم على بعد المسافة ومستودع السر وديوان الأمور";

const MOST: u32 = 3;

static PLAIN: LazyLock<Font> = LazyLock::new(|| fetched::font("NotoNaskhArabic-Regular.ttf"));
static LONG: LazyLock<Font> =
    LazyLock::new(|| fetched::font("NotoNaskhArabic-Regular.ttf").lengthening(Hand::Naskh, Method::Repeat, MOST));
static AMIRI: LazyLock<Font> =
    LazyLock::new(|| fetched::font("Amiri-Regular.ttf").lengthening(Hand::Naskh, Method::Repeat, MOST));
static SANS: LazyLock<Font> =
    LazyLock::new(|| fetched::font("NotoSansArabic-Regular.ttf").lengthening(Hand::Simple, Method::Repeat, MOST));

const WIDTH: i64 = 260 * PT;

fn set(font: &'static Font, text: &str, align: Align, width: i64) -> Paragraph {
    let style = TextStyle { font, fallback: &[], language: None, size: 12 * PT, line_height: 20 * PT };
    let levels = bidi::levels(text, &[]);
    let runs = [Run { len: text.len(), style }];
    let s = Style { strut: style, align };
    set_paragraph_bidi(text, &runs, &s, &[width], bidi::base(text), &levels, false, false)
}

/// The font's tatweel, as it's drawn between two letters.
fn tatweel(font: &'static Font) -> u16 {
    let p = set(font, "بـب", Align::Ragged, WIDTH);
    let g = p.lines[0].glyphs.iter().find(|g| g.cluster == "ب".len() && g.advance > 0).expect("a tatweel");
    g.id
}

fn tatweels<'a>(font: &'static Font, line: &'a Line) -> Vec<&'a Glyph> {
    let id = tatweel(font);
    line.glyphs.iter().filter(|g| g.id == id).collect()
}

/// Where the line's glyphs end, from where they start.
fn drawn(line: &Line) -> i64 {
    let left = line.glyphs.iter().map(|g| g.x).min().unwrap();
    line.width - left.min(0)
}

#[test]
fn a_font_not_told_to_has_no_tatweels() {
    let p = set(&PLAIN, TEXT, Align::Justified, WIDTH);
    assert!(p.lines.len() >= 4);
    assert!(p.lines.iter().all(|l| tatweels(&PLAIN, l).is_empty()));
    // And told not to is the same as not told.
    let none: &'static Font = Box::leak(Box::new(fetched::font("NotoNaskhArabic-Regular.ttf").lengthening(Hand::Naskh, Method::None, 3)));
    assert_eq!(set(none, TEXT, Align::Justified, WIDTH), p);
    let zero: &'static Font = Box::leak(Box::new(fetched::font("NotoNaskhArabic-Regular.ttf").lengthening(Hand::Naskh, Method::Repeat, 0)));
    assert_eq!(set(zero, TEXT, Align::Justified, WIDTH), p);
}

#[test]
fn justified_lines_lengthen_their_joins_and_still_fill() {
    for font in [&*LONG, &*AMIRI, &*SANS] {
        let font: &'static Font = font;
        let p = set(font, TEXT, Align::Justified, WIDTH);
        assert!(p.lines.len() >= 4, "{}", p.lines.len());
        let (last, full) = p.lines.split_last().unwrap();
        let mut any = 0;
        for line in full {
            assert_eq!(line.width, WIDTH, "a justified line is the line's width");
            assert_eq!(drawn(line), WIDTH);
            any += tatweels(font, line).len();
        }
        assert!(any > 0, "no join lengthened");
        // The last line is set at its natural width: nothing to fill.
        assert!(tatweels(font, last).is_empty());
        assert!(last.width < WIDTH);
    }
}

#[test]
fn only_justified_text_lengthens() {
    for align in [Align::Ragged, Align::Center, Align::End] {
        let p = set(&LONG, TEXT, align, WIDTH);
        assert!(p.lines.iter().all(|l| tatweels(&LONG, l).is_empty()), "{align:?}");
        assert_eq!(p, set(&PLAIN, TEXT, align, WIDTH), "{align:?}");
    }
}

/// The text is as it was typed: the lines cover it, and every glyph,
/// tatweels too, belongs to a character of it. A tatweel is its letter's.
#[test]
fn the_text_is_not_changed() {
    for font in [&*LONG, &*AMIRI, &*SANS] {
        let font: &'static Font = font;
        let p = set(font, TEXT, Align::Justified, WIDTH);
        let mut at = 0;
        for line in &p.lines {
            assert_eq!(line.text.start, at);
            at = line.text.end;
            for g in &line.glyphs {
                assert!(line.text.contains(&g.cluster) && TEXT.is_char_boundary(g.cluster), "{g:?}");
                assert_ne!(g.id, 0);
            }
            for t in tatweels(font, line) {
                let c = TEXT[t.cluster..].chars().next().unwrap();
                assert!(c.is_alphabetic() && c != '\u{0640}', "a tatweel on {c:?}");
                // The letter itself is still drawn, in the same cluster.
                assert!(line.glyphs.iter().any(|g| g.cluster == t.cluster && g.id != t.id));
            }
        }
        assert_eq!(at, TEXT.len());
    }
}

/// One join a word, and no more than `most` tatweels at it.
#[test]
fn a_word_lengthens_at_one_join_and_no_further() {
    for font in [&*LONG, &*AMIRI, &*SANS] {
        let font: &'static Font = font;
        let p = set(font, TEXT, Align::Justified, WIDTH);
        let mut most = 0;
        for line in &p.lines {
            let all = tatweels(font, line);
            for word in TEXT[line.text.clone()].split(' ') {
                let from = word.as_ptr() as usize - TEXT.as_ptr() as usize;
                let here: Vec<_> = all.iter().filter(|t| (from..from + word.len()).contains(&t.cluster)).collect();
                assert!(here.len() <= MOST as usize, "{word}: {}", here.len());
                assert!(here.windows(2).all(|w| w[0].cluster == w[1].cluster), "{word} lengthens at two joins");
                most = most.max(here.len());
            }
        }
        assert!(most >= 1);
    }
}

/// Words stay apart: on a line with lengthened joins the spaces stretch
/// too, by at least as much as the joins took.
#[test]
fn the_spaces_still_take_most_of_the_slack() {
    for font in [&*LONG, &*SANS] {
        let font: &'static Font = font;
        let id = tatweel(font);
        let p = set(font, TEXT, Align::Justified, WIDTH);
        let (_, full) = p.lines.split_last().unwrap();
        let (mut joins, mut spaces) = (0, 0);
        for line in full {
            let glyphs: i64 = line.glyphs.iter().map(|g| g.advance).sum();
            let natural: i64 = line.glyphs.iter().filter(|g| g.id != id).map(|g| g.advance).sum();
            if glyphs == natural {
                continue;
            }
            // What the glyphs don't cover is what the spaces stretched by.
            let stretched = line.width - glyphs;
            assert!(stretched >= glyphs - natural, "joins took {}, spaces {stretched}", glyphs - natural);
            joins += glyphs - natural;
            spaces += stretched;
        }
        assert!(joins > 0 && spaces > joins, "joins took {joins}, spaces {spaces}");
    }
}

/// A lengthened word's letters are the ones it had: a tatweel in a join
/// doesn't unjoin it. (In a face with only the four basic forms; a richer
/// one may well draw the letters either side of a long join differently.)
#[test]
fn a_lengthened_word_keeps_its_letters() {
    let id = tatweel(&SANS);
    let long = set(&SANS, TEXT, Align::Justified, WIDTH);
    let ids = |p: &Paragraph| {
        // (Not the spaces: one a line breaks at isn't drawn.)
        let drawn = p.lines.iter().flat_map(|l| l.glyphs.iter().copied());
        let mut all: Vec<Glyph> = drawn.filter(|g| g.id != id && !TEXT[g.cluster..].starts_with(' ')).collect();
        all.sort_by_key(|g| g.cluster);
        all.iter().map(|g| (g.cluster, g.id)).collect::<Vec<_>>()
    };
    let plain: &'static Font = Box::leak(Box::new(fetched::font("NotoSansArabic-Regular.ttf")));
    assert_eq!(ids(&long), ids(&set(plain, TEXT, Align::Ragged, 1 << 40)));
}

/// Text with no joins is set as it always was, whatever its font is told.
#[test]
fn latin_is_left_alone() {
    let latin = "The quick brown fox jumps over the lazy dog and then does it again and again until the line is full";
    assert_eq!(set(&LONG, latin, Align::Justified, 150 * PT), set(&PLAIN, latin, Align::Justified, 150 * PT));
}

/// A line of one word has no spaces to stretch: its join takes what it
/// may, and the line is short by the rest rather than overfull.
#[test]
fn a_line_of_one_word_never_overfills() {
    let text = "مستودع\nمستودع";
    for width in [40 * PT, 60 * PT, 100 * PT] {
        let p = set(&LONG, text, Align::Justified, width);
        for line in &p.lines {
            assert!(line.width <= width.max(set(&PLAIN, "مستودع", Align::Ragged, 1 << 40).lines[0].width));
        }
    }
}
