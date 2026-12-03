//! The editor across the boundary: offsets in UTF-16, lengths in points.
//! Calamus's own tests cover the editing; these cover the conversions.

use std::sync::Arc;

use calamus_ffi::*;

/// An editor with a Hebrew font to fall back to.
fn hebrew(text: &str, width: f64) -> Arc<CalamusEditor> {
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let noto = include_bytes!("../../fonts/NotoSansHebrew-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    let fallback = EditorFont::new(noto.to_vec()).unwrap();
    CalamusEditor::new(text.into(), font, vec![fallback], 17.0, 24.0, width)
}

fn editor(text: &str, width: f64) -> Arc<CalamusEditor> {
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    CalamusEditor::new(text.into(), font, vec![], 17.0, 24.0, width)
}

fn r(start: u32, end: u32) -> EditRange {
    EditRange { start, end }
}

#[test]
fn a_bad_font_is_an_error() {
    assert!(EditorFont::new(b"not a font".to_vec()).is_err());
}

#[test]
fn typing_counts_in_utf16() {
    let e = editor("", 300.0);
    // e + accent: 2 units; the emoji: 2; the family: 8.
    e.replace(r(0, 0), "e\u{301}😀👨‍👩‍👧".into());
    assert_eq!((e.length(), e.selection()), (12, r(12, 12)));
    e.delete_backward(); // the family, all of it
    assert_eq!(e.text(), "e\u{301}😀");
    assert_eq!(e.selection(), r(4, 4));
}

#[test]
fn a_selection_inside_a_cluster_widens() {
    // UIKit's backspace: select one UTF-16 unit back, then delete it.
    let e = editor("a👨‍👩‍👧b", 300.0);
    e.set_selection(r(8, 9));
    assert_eq!(e.selection(), r(1, 9));
    assert_eq!(e.text_in(r(1, 9)), "👨‍👩‍👧");
    e.delete_backward();
    assert_eq!(e.text(), "ab");
}

#[test]
fn hebrew_counts_and_steps_by_cluster() {
    // Each pointed letter is one cluster of several units.
    let e = editor("בְּרֵאשִׁית", 300.0);
    assert_eq!(e.length(), 11);
    assert_eq!(e.offset_by_clusters(0, 1), 3); // bet, dagesh, sheva
    assert_eq!(e.offset_by_clusters(11, -1), 10);
}

#[test]
fn words_in_utf16() {
    // The emoji is 2 units, so everything after it is one further along
    // than its characters.
    let e = editor("one 😀 two, three", 300.0);
    assert_eq!(e.unit_range_at(1, EditUnit::Word), Some(r(0, 3)));
    assert_eq!(e.unit_range_at(3, EditUnit::Word), None); // the space
    assert_eq!(e.unit_range_at(5, EditUnit::Word), None); // the emoji is no word
    assert_eq!(e.unit_range_at(8, EditUnit::Word), Some(r(7, 10))); // "two", not its comma
    assert_eq!(e.unit_range_at(10, EditUnit::Word), None); // the comma
    assert_eq!(e.unit_range_at(e.length(), EditUnit::Word), None);
    assert_eq!(e.offset_by_units(0, EditUnit::Word, EditEdge::End, 2), 10);
    assert_eq!(e.offset_by_units(17, EditUnit::Word, EditEdge::Start, -2), 7);
    assert_eq!(e.offset_by_units(0, EditUnit::Word, EditEdge::End, 9), 17);
    assert_eq!(e.offset_by_units(17, EditUnit::Word, EditEdge::Start, -9), 0);
}

#[test]
fn hebrew_words_keep_their_points() {
    let e = editor("בְּרֵאשִׁית בָּרָא,", 300.0);
    assert_eq!(e.unit_range_at(4, EditUnit::Word), Some(r(0, 11)));
    assert_eq!(e.offset_by_units(0, EditUnit::Word, EditEdge::End, 1), 11);
    assert_eq!(e.offset_by_units(11, EditUnit::Word, EditEdge::Start, 1), 12);
    assert_eq!(e.unit_range_at(12, EditUnit::Word), Some(r(12, 18)));
    assert_eq!(e.unit_range_at(18, EditUnit::Word), None); // the comma
}

#[test]
fn a_word_keeps_its_apostrophes_and_hyphens() {
    let e = editor("in she'ol, 'so' dub-sar", 300.0);
    assert_eq!(e.unit_range_at(5, EditUnit::Word), Some(r(3, 9))); // she'ol, not its comma
    assert_eq!(e.unit_range_at(11, EditUnit::Word), None); // a quote mark
    assert_eq!(e.unit_range_at(12, EditUnit::Word), Some(r(12, 14))); // so
    assert_eq!(e.unit_range_at(20, EditUnit::Word), Some(r(16, 23))); // dub-sar
    assert_eq!(e.offset_by_units(3, EditUnit::Word, EditEdge::End, 1), 9);
    // A maqaf separates two words; a typed gershayim joins one.
    let e = editor("אֶת־הַשָּׁמַיִם צה\"ל", 300.0);
    assert_eq!(e.unit_range_at(0, EditUnit::Word), Some(r(0, 3)));
    assert_eq!(e.unit_range_at(17, EditUnit::Word), Some(r(16, 20)));
    // Numbers keep their points and commas.
    let e = editor("about 1,000.5, or so", 300.0);
    assert_eq!(e.unit_range_at(8, EditUnit::Word), Some(r(6, 13)));
}

#[test]
fn sentences_and_paragraphs() {
    let e = editor("Take up. And read.\nStill here.\n\nNext.", 300.0);
    assert_eq!(e.unit_range_at(2, EditUnit::Sentence), Some(r(0, 8)));
    assert_eq!(e.unit_range_at(10, EditUnit::Sentence), Some(r(9, 18)));
    assert_eq!(e.unit_range_at(2, EditUnit::Paragraph).map(|p| p.start), Some(0));
    assert_eq!(e.unit_range_at(33, EditUnit::Paragraph).map(|p| p.start), Some(32));
}

fn down(offset: u32) -> EditPlace {
    EditPlace { offset, affinity: EditAffinity::Downstream }
}

fn up(offset: u32) -> EditPlace {
    EditPlace { offset, affinity: EditAffinity::Upstream }
}

#[test]
fn the_cursor_and_a_touch_agree() {
    let e = editor("Take up and read, take up and read.\nTolle lege.", 120.0);
    assert!(e.lines().len() > 2);
    let mut o = 0;
    loop {
        let c = e.caret_rect(down(o));
        assert_eq!(c.width, 2.0);
        assert_eq!(e.closest_place(c.x + 1.0, c.y + c.height / 2.0), down(o), "offset {o}");
        let next = e.offset_by_clusters(o, 1);
        if next == o {
            break;
        }
        o = next;
    }
    assert_eq!(o, e.length());
}

#[test]
fn a_line_broken_after_a_hyphen_ends_in_a_place() {
    // The emoji is 2 units; the only breaks are after the hyphens.
    let e = editor("😀aaa-bbbb-cccc", 60.0);
    let lines = e.lines();
    assert!(lines.len() > 1);
    // The offset after the first hyphen: the end of the first line, and
    // the start of the second.
    let (before, after) = (e.caret_rect(up(6)), e.caret_rect(down(6)));
    assert_eq!((before.y, after.y), (lines[0].top, lines[1].top));
    assert!(before.x > e.caret_rect(down(5)).x);
    assert_eq!(after.x, -1.0);
    // A touch past the first line's end is its end.
    assert_eq!(e.closest_place(59.0, 1.0), up(6));
    assert_eq!(e.closest_place(0.0, lines[1].top + 1.0), down(6));
    // The cursor remembers which.
    e.set_caret(up(6));
    assert_eq!((e.caret(), e.selection()), (up(6), r(6, 6)));
    assert_eq!(e.place_by_lines(up(6), 1, None).map(|p| e.caret_rect(p).y), Some(lines[1].top));
    // After typing it's with what was typed.
    e.replace(r(6, 6), "x".into());
    assert_eq!(e.caret(), up(7));
    // Anywhere else, there's one place.
    assert_eq!(e.caret_rect(up(3)), e.caret_rect(down(3)));
}

#[test]
fn marked_text_selects_within_itself() {
    let e = editor("ab", 300.0);
    e.set_selection(r(1, 1));
    e.set_marked_text("漢字".into(), r(2, 2));
    assert_eq!((e.text().as_str(), e.marked(), e.selection()), ("a漢字b", Some(r(1, 3)), r(3, 3)));
    e.unmark_text();
    assert_eq!(e.marked(), None);
}

#[test]
fn text_from_elsewhere_replaces_everything() {
    let e = editor("hello world", 300.0);
    e.set_selection(r(11, 11));
    e.set_text("hi".into());
    assert_eq!((e.text().as_str(), e.selection()), ("hi", r(2, 2)));
}

#[test]
fn narrower_is_taller() {
    let e = editor("Take up and read, take up and read.", 300.0);
    let wide = e.height();
    e.set_width(80.0);
    assert!(e.height() > wide);
    assert_eq!(e.lines().len() as f64 * 24.0, e.height());
}

#[test]
fn hebrew_runs_from_the_right() {
    // אבג is UTF-16 units 4, 5 and 6; the text after it starts at 7.
    let e = hebrew("abc אבג def", 300.0);
    let x = |p: EditPlace| e.caret_rect(p).x;
    // Its letters are drawn last first: each further left than the one
    // before it in the text.
    assert!(x(down(4)) > x(down(5)) && x(down(5)) > x(down(6)) && x(down(6)) > x(up(7)));
    // Either end of it is two places: its own edge, and the English
    // beside it.
    assert!(x(up(4)) < x(down(4)) && x(up(7)) < x(down(7)));
    assert_eq!((x(up(4)), x(down(4))), (x(up(7)), x(down(7))));
    // The right arrow goes right: into the Hebrew at its left edge, back
    // through its letters, out at its right.
    let mut at = down(3);
    let mut seen = vec![at];
    while let Some(next) = e.place_beside(at, true) {
        at = next;
        seen.push(at);
        if at == down(8) {
            break;
        }
    }
    assert_eq!(seen, [down(3), up(4), up(7), down(6), down(5), down(4), down(7), down(8)]);
    assert_eq!(e.place_beside(up(7), false), Some(up(4)));
    // A touch on the Hebrew finds the letter under it.
    let middle = (x(down(5)) + x(down(6))) / 2.0;
    let found = e.closest_place(middle + 1.5, 5.0);
    assert!(found == down(5) || found == down(6));
    // And the glyphs come out in the order they're drawn.
    let line = &e.lines()[0];
    assert!(line.glyph_x.windows(2).all(|w| w[0] <= w[1]));
    assert!(line.glyph_fonts.contains(&1));
}

#[test]
fn typing_in_a_hebrew_word_keeps_it_together() {
    let e = hebrew("abc אבג def", 300.0);
    let left = e.caret_rect(up(7)).x;
    // A Latin letter between ב and ג.
    e.replace(r(6, 6), "d".into());
    assert_eq!(e.text(), "abc אבdג def");
    // The word's left end hasn't moved, and the cursor is on the d's
    // right, between it and ב.
    assert_eq!(e.caret_rect(up(8)).x, left);
    assert_eq!(e.caret(), up(7));
    assert!(e.caret_rect(e.caret()).x > e.caret_rect(down(6)).x);
    assert!(e.caret_rect(e.caret()).x < e.caret_rect(down(4)).x);
    // A selection of "c " and א is two rectangles: they're apart on the
    // page.
    assert_eq!(e.selection_rects(r(2, 5)).len(), 2);
}

#[test]
fn a_space_after_hebrew_stays_with_it() {
    let e = hebrew("say ", 300.0);
    e.set_caret(down(4));
    let start = e.caret_rect(e.caret()).x;
    for c in ["א", "ב", "ג"] {
        e.replace(e.selection(), c.into());
        assert_eq!(e.caret_rect(e.caret()).x, start, "the Hebrew grows away from the cursor");
    }
    // The space goes in at the cursor too: the cursor doesn't move, and
    // the Hebrew moves over for it.
    let right = e.caret_rect(down(4)).x;
    e.replace(e.selection(), " ".into());
    assert_eq!(e.caret_rect(e.caret()).x, start);
    assert!(e.caret_rect(down(4)).x > right);
    let side = e.caret_side();
    assert!(side.right_to_left && side.choice && !side.held);
    // The keyboard changes to English: the cursor goes to where English
    // will show, and back.
    assert!(e.face(false));
    assert!(e.caret_rect(e.caret()).x > start);
    assert!(!e.caret_side().right_to_left);
    assert!(e.face(true));
    // English typed from inside leaves the phrase, with the space.
    e.replace(e.selection(), "x".into());
    assert_eq!(e.text(), "say אבג x");
    assert!(!e.caret_side().right_to_left);
}

#[test]
fn a_flip_stays_where_it_is() {
    // אבג is units 4..7, at the end of an English line.
    let e = hebrew("say אבג", 300.0);
    // At its right: after everything, or before its first letter.
    e.set_caret(down(7));
    let x = e.caret_rect(e.caret()).x;
    assert!(e.caret_side().choice && !e.caret_side().right_to_left);
    assert!(e.flip_side());
    assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (down(4), x));
    assert!(e.caret_side().held && e.caret_side().right_to_left);
    // At its left: its own end, or the end of the English before it.
    e.set_caret(up(7));
    let x = e.caret_rect(e.caret()).x;
    assert!(e.flip_side());
    assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (up(4), x));
    // Back again, held: English typed here is in the phrase, on its
    // left.
    assert!(e.flip_side());
    assert_eq!(e.caret(), up(7));
    e.replace(e.selection(), " ".into());
    e.replace(e.selection(), "x".into());
    assert_eq!(e.text(), "say אבג x");
    assert!(e.caret_rect(e.caret()).x < e.caret_rect(down(4)).x);
    // Where there's one side, nothing flips.
    e.set_caret(down(1));
    assert!(!e.flip_side());
}

#[test]
fn a_touch_takes_the_keyboards_side() {
    let e = hebrew("say אבג", 300.0);
    // A touch past the line's end lands after everything.
    let line = &e.lines()[0];
    let touched = e.closest_place(290.0, line.top + 5.0);
    e.set_caret(touched);
    let x = e.caret_rect(e.caret()).x;
    // With a Hebrew keyboard up, it's before the Hebrew's first letter,
    // at the same spot; with an English one, after everything.
    e.settle(true);
    assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (down(4), x));
    assert!(e.settle(false));
    assert_eq!((e.caret(), e.caret_rect(e.caret()).x), (down(7), x));
}

#[test]
fn a_word_stops_where_the_direction_changes() {
    // English and Hebrew with no space: one word to Unicode. abc is
    // units 0..3, the Hebrew 3..7.
    let e = hebrew("abcאבגד more", 300.0);
    assert_eq!(e.unit_range_at(1, EditUnit::Word), Some(r(0, 3)));
    assert_eq!(e.unit_range_at(3, EditUnit::Word), Some(r(3, 7)));
    assert_eq!(e.unit_range_at(5, EditUnit::Word), Some(r(3, 7)));
    assert_eq!(e.unit_range_at(9, EditUnit::Word), Some(r(8, 12)));
}

#[test]
fn a_cursor_that_stays_put_keeps_english_in_the_hebrew() {
    let e = hebrew("say אבג", 300.0);
    assert!(!e.stays_put());
    e.set_stays_put(true);
    e.set_caret(up(7));
    assert!(!e.face(false));
    e.replace(e.selection(), "x".into());
    assert_eq!(e.text(), "say אבגx");
    // In the phrase: left of the Hebrew, where the cursor was.
    assert!(e.caret_rect(e.caret()).x < e.caret_rect(down(4)).x);
    assert!(e.caret_side().right_to_left);
    // And the phrase is what's shown as holding it: one box, from the x
    // to the phrase's right end.
    let boxes = e.kept_in_rects();
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].x, e.caret_rect(down(7)).x + 1.0);
    assert_eq!(boxes[0].x + boxes[0].width, e.caret_rect(down(4)).x + 1.0);
    // Typing as other editors do, there's nothing to show.
    e.set_stays_put(false);
    assert!(e.kept_in_rects().is_empty());
}

fn reopen(e: &CalamusEditor, text: &str) -> Arc<CalamusEditor> {
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let noto = include_bytes!("../../fonts/NotoSansHebrew-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    let fallback = EditorFont::new(noto.to_vec()).unwrap();
    CalamusEditor::open(e.history(), "me".into(), text.into(), font, vec![fallback], 17.0, 24.0, 300.0)
}

#[test]
fn a_kept_history_brings_a_block_back_as_it_was() {
    // English kept in a Hebrew phrase: the characters don't say so.
    let e = hebrew("say אבג", 300.0);
    e.set_stays_put(true);
    e.set_caret(up(7));
    e.replace(e.selection(), " x".into());
    let x = e.caret_rect(down(8)).x;
    assert!(x < e.caret_rect(down(4)).x);
    // From the text alone, the x is outside the phrase, on its right.
    let plain = hebrew("say אבג x", 300.0);
    assert!(plain.caret_rect(down(8)).x > plain.caret_rect(down(4)).x);
    // From the history, it's where it was left.
    let back = reopen(&e, &e.text());
    assert_eq!(back.text(), "say אבג x");
    assert_eq!(back.caret_rect(down(8)).x, x);
    // The workspace's text wins where they differ, and what's the same
    // keeps its place.
    let moved = reopen(&e, "so say אבג x");
    assert_eq!(moved.text(), "so say אבג x");
    assert!(moved.caret_rect(down(11)).x < moved.caret_rect(down(7)).x);
    // No history: a new editor.
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    let fresh = CalamusEditor::open(vec![], "me".into(), "hello".into(), font, vec![], 17.0, 24.0, 300.0);
    assert_eq!(fresh.text(), "hello");
}

#[test]
fn a_document_is_one_text_of_paragraphs_with_kinds() {
    let e = editor("Title\nfirst\nsecond", 300.0);
    e.set_document(true);
    assert_eq!(e.text(), "\nTitle\nfirst\nsecond");
    e.set_kind_at(2, EditKind::Heading { level: 1 });
    e.set_kind_at(9, EditKind::Quote);
    let kinds = |e: &CalamusEditor| e.blocks().into_iter().map(|b| (b.kind, e.text_in(b.range))).collect::<Vec<_>>();
    assert_eq!(
        kinds(&e),
        [
            (EditKind::Heading { level: 1 }, "Title".to_string()),
            (EditKind::Quote, "first".to_string()),
            (EditKind::Text, "second".to_string()),
        ]
    );
    // A heading's line is set larger, and blocks stack down the page.
    let (lines, blocks) = (e.lines(), e.blocks());
    assert!(lines[0].size > lines[1].size);
    assert!(blocks[0].top < blocks[1].top && blocks[1].top < blocks[2].top);

    // The last paragraph goes above the quotation, kind and all.
    e.move_blocks(blocks[2].range, Some(blocks[1].range.start));
    assert_eq!(e.text(), "\nTitle\nsecond\nfirst");
    assert_eq!(kinds(&e)[1..], [(EditKind::Text, "second".to_string()), (EditKind::Quote, "first".to_string())]);

    // And a history keeps the kinds.
    let history = e.history();
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    let back = CalamusEditor::open(history, "b".into(), e.text(), font, vec![], 17.0, 24.0, 300.0);
    back.set_document(true);
    assert_eq!(kinds(&back), kinds(&e));
}

#[test]
fn a_stroke_crosses_the_bridge_and_follows_its_paragraph() {
    let e = editor("one\ntwo", 300.0);
    let y = e.lines()[1].top + 10.0;
    let pts: Vec<InkPoint> = (0..4).map(|i| InkPoint { x: 10.0 + i as f64, y, pressure: 0.5, time: 0.0 }).collect();
    let id = e.add_stroke(pts, 2.0, 0x112233ff).unwrap();
    e.replace(r(0, 0), "zero\n".into());
    let s = e.strokes();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].id, id);
    assert!((s[0].points[0].y - (e.lines()[2].top + 10.0)).abs() < 0.01, "moved down a line with \"two\"");
    assert!((s[0].width - 2.0).abs() < 1e-9);
    let saved = e.ink();
    assert!(e.remove_stroke(id));
    assert!(e.set_ink(saved));
    assert_eq!(e.strokes().len(), 1);
}

#[test]
fn found_in_utf16() {
    // 😀 is 2 units, 4 bytes: the matches after it count in units.
    let e = hebrew("😀 Café שָׁלוֹם cafe שלום", 600.0);
    assert_eq!(e.set_find("cafe".into()), Some(0));
    assert_eq!(e.found(), [r(3, 7), r(16, 20)]);
    assert_eq!(e.selection(), r(3, 7));
    assert_eq!(e.find_step(true), Some(1));
    assert_eq!(e.found_current(), Some(1));
    // Hebrew bare finds both; pointed, only the pointed one.
    e.set_find("שלום".into());
    let found = e.found();
    assert_eq!(found.len(), 2);
    assert_eq!(e.text_in(found[0]), "שָׁלוֹם");
    e.set_find("שָׁלוֹם".into());
    assert_eq!(e.found().len(), 1);
    assert_eq!(e.set_find("".into()), None);
    assert!(e.found().is_empty());
}
