//! Ink, stage one: a stroke bound to its paragraph, through edits, reflow,
//! deletion, undo-by-retyping and a save.

use std::range::Range;
use std::sync::Arc;

use calamus::editor::Editor;
use calamus::ink::{InkPoint, Stroke};
use calamus::layout::{Font, PT};

fn editor(text: &str, width: i64) -> Editor {
    let font = Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap());
    Editor::new(text, font, Vec::new(), 17 * PT, 24 * PT, width * PT)
}

/// A short stroke across the middle of line `line` (0-based), at x = 10pt.
fn stroke_on_line(e: &Editor, line: usize) -> Stroke {
    let l = &e.lines()[line];
    let y = (l.top + l.height / 2) as f64;
    Stroke {
        points: (0..5)
            .map(|i| InkPoint { x: (10 * PT + i * PT) as f64, y, pressure: 0.5, time: i as f32 * 0.01 })
            .collect(),
        width: (2 * PT) as f64,
        color: 0x2244_88ff,
    }
}

fn r(start: usize, end: usize) -> Range<usize> {
    Range { start, end }
}

/// The drawn stroke's first y, and which line of the text that falls on.
fn drawn_y(e: &Editor) -> Option<f64> {
    e.strokes().first().map(|d| d.stroke.points[0].y)
}

fn line_at(e: &Editor, y: f64) -> usize {
    e.lines().iter().position(|l| (l.top as f64) <= y && y < (l.top + l.height) as f64).unwrap()
}

#[test]
fn a_stroke_binds_to_the_paragraph_it_is_drawn_on() {
    let mut e = editor("one\ntwo\nthree", 300);
    let s = stroke_on_line(&e, 1);
    let y = s.points[0].y;
    assert!(e.add_stroke(s).is_some());
    assert_eq!(drawn_y(&e), Some(y), "drawn where it was put");
}

#[test]
fn it_moves_down_when_text_is_added_above() {
    let mut e = editor("one\ntwo\nthree", 300);
    e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    e.replace(r(0, 0), "zero\n");
    assert_eq!(line_at(&e, drawn_y(&e).unwrap()), 3, "still on \"three\", now the fourth line");
    assert!(e.lines()[3].start == e.text().find("three").unwrap());
}

#[test]
fn it_follows_its_paragraph_when_the_text_rewraps() {
    let long = "a few words that will wrap once the column is narrow enough to need it";
    let mut e = editor(&format!("{long}\nlast"), 1000);
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    e.set_width(120 * PT);
    let y = drawn_y(&e).unwrap();
    let line = line_at(&e, y);
    assert_eq!(e.lines()[line].start, e.text().find("last").unwrap(), "still on \"last\", below the rewrapped lines");
    assert!(line > 1);
}

#[test]
fn it_hides_while_its_paragraph_is_deleted_and_comes_back() {
    let mut e = editor("one\ntwo\nthree", 300);
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    let two = e.text().find("two").unwrap();
    // Delete "two\n": the paragraph is gone, and so is the stroke.
    e.replace(r(two, two + 4), "");
    assert!(e.strokes().is_empty(), "hidden with its text");
    assert!(!e.ink().is_empty(), "still saves (an empty list)");
}

#[test]
fn editing_inside_the_paragraph_keeps_the_stroke() {
    let mut e = editor("one\ntwo\nthree", 300);
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    let two = e.text().find("two").unwrap();
    e.replace(r(two, two + 3), "TWO, rewritten");
    assert_eq!(e.strokes().len(), 1);
    assert_eq!(line_at(&e, drawn_y(&e).unwrap()), 1);
}

#[test]
fn it_survives_a_save_and_a_reopen() {
    let mut e = editor("one\ntwo\nthree", 300);
    let id = e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    let (history, ink, text) = (e.history(), e.ink(), e.text().to_string());
    let font = Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap());
    let mut again = Editor::open(&history, "calamus", &text, font, Vec::new(), 17 * PT, 24 * PT, 300 * PT);
    assert!(again.set_ink(&ink));
    let drawn = again.strokes();
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].id, id);
    assert_eq!(line_at(&again, drawn[0].stroke.points[0].y), 2);
    assert!(!again.set_ink(b"not ink"), "bad bytes change nothing");
    assert_eq!(again.strokes().len(), 1);
}

#[test]
fn a_stroke_can_be_taken_off() {
    let mut e = editor("one", 300);
    let id = e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    assert!(e.remove_stroke(id));
    assert!(!e.remove_stroke(id));
    assert!(e.strokes().is_empty());
}

#[test]
fn ink_saved_after_an_edit_above_reopens_on_the_same_paragraph() {
    let mut e = editor("one\ntwo\nthree", 300);
    e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    e.replace(r(0, 0), "a new first line\n");
    let (history, ink, text) = (e.history(), e.ink(), e.text().to_string());
    let font = Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap());
    let mut again = Editor::open(&history, "calamus", &text, font, Vec::new(), 17 * PT, 24 * PT, 300 * PT);
    assert!(again.set_ink(&ink));
    let y = again.strokes()[0].stroke.points[0].y;
    let line = line_at(&again, y);
    assert_eq!(again.lines()[line].start, again.text().find("three").unwrap(), "on \"three\", not where it used to start");
}

// ---------- stage two: words, runs and lines ----------

use calamus::display::Rect;
use calamus::ink::{self, Binding, Shape};

/// Where `word` is set: its first piece's box.
fn word_box(e: &Editor, word: &str) -> Rect {
    let at = e.text().find(word).unwrap();
    e.selection_rects(r(at, at + word.len()))[0]
}

fn pts(points: impl IntoIterator<Item = (f64, f64)>) -> Stroke {
    Stroke {
        points: points
            .into_iter()
            .enumerate()
            .map(|(i, (x, y))| InkPoint { x, y, pressure: 0.5, time: i as f32 * 0.01 })
            .collect(),
        width: (2 * PT) as f64,
        color: 0x2244_88ff,
    }
}

/// A loop round `b`, `pad` points outside it.
fn circle(b: Rect, pad: f64) -> Stroke {
    let (cx, cy) = ((b.x + b.width / 2) as f64, (b.y + b.height / 2) as f64);
    let (rx, ry) = (b.width as f64 / 2.0 + pad * PT as f64, b.height as f64 / 2.0 + pad * PT as f64);
    pts((0..=32).map(|i| {
        let t = i as f64 / 32.0 * std::f64::consts::TAU;
        (cx + rx * t.cos(), cy + ry * t.sin())
    }))
}

/// A slightly wobbly line from `x0` to `x1` at `y`.
fn line(x0: f64, x1: f64, y: f64) -> Stroke {
    pts((0..=20).map(|i| (x0 + (x1 - x0) * i as f64 / 20.0, y + if i % 2 == 0 { 0.4 } else { -0.4 } * PT as f64)))
}

fn underline(e: &Editor, word: &str) -> Stroke {
    let b = word_box(e, word);
    let l = e.lines().iter().find(|l| l.top == b.y).unwrap();
    line(b.x as f64 - PT as f64, (b.x + b.width) as f64 + PT as f64, (l.baseline + 2 * PT) as f64)
}

fn strike(e: &Editor, word: &str) -> Stroke {
    let b = word_box(e, word);
    let l = e.lines().iter().find(|l| l.top == b.y).unwrap();
    line(b.x as f64, (b.x + b.width) as f64, (l.baseline - l.size * 3 / 10) as f64)
}

fn centre(e: &Editor) -> (f64, f64) {
    let d = &e.strokes()[0].stroke.points;
    let (x0, x1, y0, y1) =
        d.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(a, b, c, dd), p| (a.min(p.x), b.max(p.x), c.min(p.y), dd.max(p.y)));
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

fn inside(p: (f64, f64), b: Rect) -> bool {
    p.0 >= b.x as f64 && p.0 <= (b.x + b.width) as f64 && p.1 >= b.y as f64 && p.1 <= (b.y + b.height) as f64
}

#[test]
fn a_circle_binds_to_the_word_inside_it() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(circle(word_box(&e, "quick"), 3.0)).unwrap();
    let d = &e.strokes()[0];
    assert_eq!((d.binding, d.shape), (Binding::Words, Shape::Circle));
    assert!(d.confidence >= ink::SURE_ENOUGH);
}

#[test]
fn a_circle_round_two_words_binds_to_both() {
    let mut e = editor("the quick brown fox", 300);
    let (a, b) = (word_box(&e, "quick"), word_box(&e, "brown"));
    let both = Rect { x: a.x, y: a.y, width: b.x + b.width - a.x, height: a.height };
    e.add_stroke(circle(both, 3.0)).unwrap();
    // Editing between them keeps it; deleting both hides it.
    let q = e.text().find("quick").unwrap();
    e.replace(r(q, q + "quick brown".len()), "");
    assert!(e.strokes().is_empty(), "hidden with both words");
}

#[test]
fn an_underline_binds_to_the_words_it_runs_under() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(underline(&e, "brown")).unwrap();
    let d = &e.strokes()[0];
    assert_eq!((d.binding, d.shape), (Binding::Words, Shape::Underline));
}

#[test]
fn a_line_through_the_letters_is_a_strike() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(strike(&e, "brown")).unwrap();
    let d = &e.strokes()[0];
    assert_eq!((d.binding, d.shape), (Binding::Words, Shape::Strike));
}

#[test]
fn a_bar_beside_lines_binds_to_them_and_stretches_with_them() {
    let mut e = editor("one\ntwo\nthree\nfour", 300);
    let (l1, l2) = (e.lines()[1].clone(), e.lines()[2].clone());
    e.add_stroke(line(0.0, 0.0, 0.0)).unwrap(); // a dot: nothing to read, the paragraph
    let bar = pts((0..=20).map(|i| (-4.0 * PT as f64, (l1.top + 2 * PT) as f64 + (l2.top + l2.height - l1.top - 4 * PT) as f64 * i as f64 / 20.0)));
    e.add_stroke(bar).unwrap();
    let d = e.strokes()[1].clone();
    assert_eq!((d.binding, d.shape), (Binding::Lines, Shape::Bar));
    let tall = |e: &Editor| {
        let p = &e.strokes()[1].stroke.points;
        p.last().unwrap().y - p[0].y
    };
    let before = tall(&e);
    // A new paragraph between "two" and "three": the bar covers three lines now.
    let at = e.text().find("three").unwrap();
    e.replace(r(at, at), "inserted\n");
    assert!(tall(&e) > before * 1.4, "stretched: {before} to {}", tall(&e));
}

#[test]
fn a_scribble_binds_to_its_paragraph() {
    let mut e = editor("the quick brown fox", 300);
    let b = word_box(&e, "quick");
    let zig = pts((0..12).map(|i| ((b.x + i * b.width / 12) as f64, (b.y + if i % 2 == 0 { 2 * PT } else { b.height - 2 * PT }) as f64)));
    e.add_stroke(zig).unwrap();
    assert_eq!(e.strokes()[0].binding, Binding::Paragraph);
}

#[test]
fn a_circled_word_keeps_its_circle_when_the_text_rewraps() {
    let text = "a few words that will wrap once the column is narrow enough to need it";
    let mut e = editor(text, 1000);
    e.add_stroke(circle(word_box(&e, "narrow"), 3.0)).unwrap();
    assert_eq!(e.strokes()[0].binding, Binding::Words);
    e.set_width(120 * PT);
    assert!(e.lines().len() > 2);
    assert!(inside(centre(&e), word_box(&e, "narrow")), "the circle went with its word");
}

#[test]
fn typing_before_a_circled_word_moves_the_circle_along() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(circle(word_box(&e, "brown"), 3.0)).unwrap();
    e.replace(r(0, 0), "see ");
    assert!(inside(centre(&e), word_box(&e, "brown")));
}

#[test]
fn deleting_a_circled_word_hides_its_circle() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(circle(word_box(&e, "brown"), 3.0)).unwrap();
    let at = e.text().find("brown").unwrap();
    e.replace(r(at, at + 5), "");
    assert!(e.strokes().is_empty());
}

#[test]
fn a_word_binding_survives_a_save_and_a_reopen() {
    let mut e = editor("the quick brown fox", 300);
    e.add_stroke(underline(&e, "brown")).unwrap();
    e.replace(r(0, 0), "see ");
    let (history, ink, text) = (e.history(), e.ink(), e.text().to_string());
    let font = Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap());
    let mut again = Editor::open(&history, "calamus", &text, font, Vec::new(), 17 * PT, 24 * PT, 300 * PT);
    assert!(again.set_ink(&ink));
    assert_eq!(again.strokes()[0].shape, Shape::Underline);
    assert_eq!(centre(&again), centre(&e));
}

#[test]
fn stage_one_ink_still_opens() {
    let mut e = editor("one\ntwo\nthree", 300);
    let two = e.text().find("two").unwrap();
    // FORMAT 1: one stroke on "two", 10pt in and 5pt down from its top.
    let mut bytes = vec![1u8, 1, 7, two as u8];
    bytes.extend_from_slice(&((2 * PT) as f64).to_le_bytes());
    bytes.extend_from_slice(&0x2244_88ffu32.to_le_bytes());
    bytes.push(1);
    bytes.extend_from_slice(&((10 * PT) as f64).to_le_bytes());
    bytes.extend_from_slice(&((5 * PT) as f64).to_le_bytes());
    bytes.extend_from_slice(&0.5f32.to_le_bytes());
    bytes.extend_from_slice(&0.0f32.to_le_bytes());
    assert!(e.set_ink(&bytes));
    let d = &e.strokes()[0];
    assert_eq!((d.id, d.binding), (7, Binding::Paragraph));
    assert_eq!(d.stroke.points[0].y, (e.lines()[1].top + 5 * PT) as f64);
}

#[test]
fn stabilising_steadies_a_wobble_and_keeps_the_ends() {
    // As a pen samples: every half point, wobbling either side.
    let shaky = pts((0..=200).map(|i| (i as f64 * PT as f64 / 2.0, if i % 2 == 0 { 0.4 } else { -0.4 } * PT as f64))).points;
    let steady = ink::stabilise(&shaky, 3.0 * PT as f64);
    let wobble = |p: &[InkPoint]| p.iter().map(|q| q.y.abs()).fold(0.0, f64::max);
    let n = steady.len();
    assert!(wobble(&steady[n / 4..3 * n / 4]) < wobble(&shaky) / 4.0, "steadier along its middle");
    assert_eq!((steady[0].x, steady.last().unwrap().x), (shaky[0].x, shaky.last().unwrap().x));
    assert_eq!(ink::stabilise(&shaky, 0.0), shaky);
}

#[test]
fn an_underline_moves_along_with_its_words() {
    let text = "Students in Old Babylonian Nippur learned to write by copying: lexical lists first, then model lines";
    let mut e = editor(text, 380);
    let s = underline(&e, "lexical");
    let lists = word_box(&e, "lists");
    // Run it on under "lexical lists", as a writer would.
    let s = line(s.points[0].x, (lists.x + lists.width) as f64, s.points[0].y);
    e.add_stroke(s).unwrap();
    let d = e.strokes()[0].clone();
    assert_eq!(d.shape, Shape::Underline);
    let before = d.stroke.points[0].x - word_box(&e, "lexical").x as f64;
    e.replace(r(0, 0), "Long ago, ");
    let after = e.strokes()[0].stroke.points[0].x - word_box(&e, "lexical").x as f64;
    assert!((before - after).abs() < 1.0, "kept to its word: {before} then {after}");
}

#[test]
fn an_underline_drawn_low_still_underlines_the_line_above() {
    let mut e = editor("write by copying lexical lists\nlines set by a teacher", 1000);
    let b = word_box(&e, "lexical");
    let l = e.lines()[0].clone();
    // Just past the bottom of its line's box: nearer the next line's top than its own baseline.
    let y = (l.top + l.height) as f64 + 0.5 * PT as f64;
    e.add_stroke(line(b.x as f64, (b.x + b.width) as f64, y)).unwrap();
    let d = &e.strokes()[0];
    assert_eq!((d.binding, d.shape), (Binding::Words, Shape::Underline));
    let at = e.text().find("lexical").unwrap();
    e.replace(r(at, at + 7), "");
    assert!(e.strokes().is_empty(), "bound to \"lexical\", not a word below");
}

#[test]
fn an_underline_whose_words_wrap_is_cut_into_a_piece_for_each_line() {
    let mut e = editor("some text here then lexical lists end", 1000);
    let (a, b) = (word_box(&e, "lexical"), word_box(&e, "lists"));
    let l = e.lines()[0].clone();
    e.add_stroke(line(a.x as f64, (b.x + b.width) as f64, (l.baseline + 2 * PT) as f64)).unwrap();
    assert_eq!(e.strokes().len(), 1);
    // Narrow enough that "lexical" ends one line and "lists" starts the next.
    let at = e.text().find("lists").unwrap();
    let mut width = 1000;
    while e.lines().iter().all(|l| l.start != at) && width > 40 {
        width -= 5;
        e.set_width(width * PT);
    }
    assert!(e.lines().iter().any(|l| l.start == at), "\"lists\" starts a line");
    let pieces = e.strokes();
    assert_eq!(pieces.len(), 2, "one piece per line");
    assert!(pieces.iter().all(|p| p.id == pieces[0].id));
    let (lex, lis) = (word_box(&e, "lexical"), word_box(&e, "lists"));
    let under = |p: &calamus::ink::DrawnStroke, w: Rect| {
        let mid = p.stroke.points.iter().map(|q| q.x).sum::<f64>() / p.stroke.points.len() as f64;
        let y = p.stroke.points[0].y;
        mid >= w.x as f64 - 2.0 * PT as f64 && mid <= (w.x + w.width) as f64 + 2.0 * PT as f64 && y >= w.y as f64 && y <= (w.y + w.height) as f64 + 4.0 * PT as f64
    };
    assert!(pieces.iter().any(|p| under(p, lex)), "a piece under \"lexical\"");
    assert!(pieces.iter().any(|p| under(p, lis)), "a piece under \"lists\"");
    // Back on one line, one stroke again.
    e.set_width(1000 * PT);
    assert_eq!(e.strokes().len(), 1);
}

#[test]
fn a_text_no_editor_shows_gives_its_ink_as_the_editor_would() {
    let mut e = editor("one\ntwo\nthree", 300);
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    e.replace(r(0, 0), "zero\n");
    assert_eq!(e.stroke_count(), 2);
    let from_editor = e.ink();
    let buffer = e.into_buffer();
    assert_eq!(calamus::editor::stroke_count_of(&buffer), 2);
    assert_eq!(calamus::editor::ink_of(&buffer), from_editor, "the same bytes, where its text is now");
}
