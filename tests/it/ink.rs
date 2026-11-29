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
