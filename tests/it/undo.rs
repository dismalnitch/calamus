//! Undo: one history for typing and ink (calamus#37), with strokes kept in
//! the document's log (calamus#35) and brought back with their text
//! (calamus#36).

use std::range::Range;
use std::sync::Arc;

use calamus::buffer::step;
use calamus::editor::Editor;
use calamus::ink::{InkPoint, Stroke};
use calamus::layout::{Font, PT};

fn font() -> Arc<Font> {
    Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap())
}

fn editor(text: &str) -> Editor {
    Editor::new(text, font(), Vec::new(), 17 * PT, 24 * PT, 300 * PT)
}

fn open(history: &[u8], writer: &str, text: &str) -> Editor {
    Editor::open(history, writer, text, font(), Vec::new(), 17 * PT, 24 * PT, 300 * PT)
}

fn stroke_on_line(e: &Editor, line: usize) -> Stroke {
    let l = &e.lines()[line];
    let y = (l.top + l.height / 2) as f64;
    Stroke {
        points: (0..5).map(|i| InkPoint { x: (10 * PT + i * PT) as f64, y, pressure: 0.5, time: i as f32 * 0.01 }).collect(),
        width: (2 * PT) as f64,
        color: 0x2244_88ff,
    }
}

fn r(start: usize, end: usize) -> Range<usize> {
    Range { start, end }
}

/// Types `text` a character at a time at the cursor, as a keyboard does.
fn type_in(e: &mut Editor, text: &str) {
    for c in text.chars() {
        let at = e.selection().end;
        e.replace(r(at, at), &c.to_string());
    }
}

#[test]
fn a_new_text_has_nothing_to_undo() {
    let mut e = editor("one\ntwo");
    assert!(!e.can_undo(), "setting the text up isn't the writer's to undo");
    assert!(!e.undo());
    assert_eq!(e.text(), "one\ntwo");
}

#[test]
fn a_run_of_typing_is_one_step() {
    let mut e = editor("one");
    e.set_selection(r(3, 3));
    type_in(&mut e, " two");
    assert_eq!(e.undo_code().as_deref(), Some(step::TYPE));
    assert!(e.undo());
    assert_eq!(e.text(), "one");
    assert_eq!(e.selection(), r(3, 3), "the cursor goes back to where the typing was");
    assert!(!e.can_undo());
    assert!(e.redo());
    assert_eq!(e.text(), "one two");
}

#[test]
fn moving_the_cursor_ends_a_run_of_typing() {
    let mut e = editor("one");
    e.set_selection(r(3, 3));
    type_in(&mut e, "!");
    e.set_selection(r(0, 0));
    type_in(&mut e, ">");
    assert!(e.undo());
    assert_eq!(e.text(), "one!");
    assert!(e.undo());
    assert_eq!(e.text(), "one");
}

#[test]
fn a_line_break_is_a_step_of_its_own() {
    let mut e = editor("one");
    e.set_selection(r(3, 3));
    type_in(&mut e, "ab\ncd");
    assert!(e.undo());
    assert_eq!(e.text(), "oneab\n");
    assert!(e.undo());
    assert_eq!(e.text(), "oneab");
    assert!(e.undo());
    assert_eq!(e.text(), "one");
}

#[test]
fn typing_and_strokes_undo_in_one_history() {
    // calamus#37: type, draw, type; undo three times takes them back in
    // reverse; redo brings them back.
    let mut e = editor("one\ntwo");
    e.set_selection(r(3, 3));
    type_in(&mut e, " a");
    let id = e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    e.set_selection(r(9, 9));
    type_in(&mut e, " b");
    assert_eq!(e.text(), "one a\ntwo b");

    assert!(e.undo());
    assert_eq!((e.text(), e.strokes().len()), ("one a\ntwo", 1));
    assert_eq!(e.undo_code().as_deref(), Some(step::STROKE));
    assert!(e.undo());
    assert_eq!((e.text(), e.strokes().len()), ("one a\ntwo", 0));
    assert!(e.undo());
    assert_eq!((e.text(), e.strokes().len()), ("one\ntwo", 0));
    assert!(!e.undo());

    assert!(e.redo());
    assert!(e.redo());
    assert_eq!(e.strokes().len(), 1);
    assert_eq!(e.strokes()[0].id, id, "the stroke comes back as itself");
    assert!(e.redo());
    assert_eq!(e.text(), "one a\ntwo b");
}

#[test]
fn an_erased_stroke_comes_back_as_itself() {
    let mut e = editor("one\ntwo");
    let id = e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    let before = e.strokes();
    assert!(e.remove_stroke(id));
    assert_eq!(e.undo_code().as_deref(), Some(step::ERASE));
    assert!(e.undo());
    assert_eq!(e.strokes(), before);
}

#[test]
fn a_held_step_is_one_undo() {
    // An eraser's pass, or Delete on several picked strokes.
    let mut e = editor("one\ntwo\nthree");
    let a = e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    let b = e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    e.begin_step(step::ERASE);
    assert!(e.remove_stroke(a));
    assert!(e.remove_stroke(b));
    e.end_step();
    assert!(e.strokes().is_empty());
    assert!(e.undo());
    assert_eq!(e.strokes().len(), 2);
}

#[test]
fn a_stroke_whose_paragraph_is_deleted_comes_back_with_it() {
    // calamus#36: hidden while its text is gone; an undo brings both back.
    let mut e = editor("one\ntwo\nthree");
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    let before = e.strokes();
    e.set_selection(r(4, 8));
    e.replace(r(4, 8), "");
    assert_eq!(e.text(), "one\nthree");
    assert!(e.strokes().is_empty(), "hidden with its text");
    assert!(e.undo());
    assert_eq!(e.text(), "one\ntwo\nthree");
    assert_eq!(e.strokes(), before);
}

#[test]
fn retyping_a_whole_paragraph_keeps_its_stroke() {
    let mut e = editor("one\ntwo\nthree");
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    e.replace(r(4, 7), "a new second line");
    assert_eq!(e.strokes().len(), 1);
}

#[test]
fn strokes_are_kept_in_the_history() {
    // calamus#35: saved, and opened by another writer (another replica),
    // with no bytes beside the history.
    let mut e = editor("one\ntwo\nthree");
    e.add_stroke(stroke_on_line(&e, 2)).unwrap();
    let drawn = e.strokes();
    let (history, text) = (e.history(), e.text().to_string());
    let again = open(&history, "another", &text);
    assert_eq!(again.strokes().len(), 1);
    assert_eq!(again.strokes()[0].stroke.points, drawn[0].stroke.points);
}

#[test]
fn a_reopened_text_has_nothing_to_undo() {
    let mut e = editor("one");
    e.set_selection(r(3, 3));
    type_in(&mut e, " two");
    e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    let mut again = open(&e.history(), "calamus", e.text());
    assert!(!again.can_undo());
    assert!(!again.undo());
    assert_eq!((again.text(), again.strokes().len()), ("one two", 1));
}

#[test]
fn ink_kept_beside_the_history_is_read_in_once_and_not_undone() {
    let mut e = editor("one\ntwo");
    e.add_stroke(stroke_on_line(&e, 1)).unwrap();
    let ink = e.ink();
    // An older history, with no strokes in it, and its ink beside it.
    let mut old = editor("one\ntwo");
    assert!(old.set_ink(&ink));
    assert_eq!(old.strokes().len(), 1);
    assert!(!old.can_undo(), "reading old ink in isn't the writer's to undo");
    // A history with strokes of its own keeps them.
    assert!(e.set_ink(&ink));
    assert_eq!(e.strokes().len(), 1);
}

#[test]
fn a_stroke_on_an_empty_text_stays_and_undoes() {
    let mut e = editor("");
    let id = e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    assert_eq!(e.strokes().len(), 1);
    type_in(&mut e, "hi");
    assert_eq!(e.strokes().len(), 1, "still there once there's text");
    assert!(e.undo());
    assert!(e.undo());
    assert!(e.strokes().is_empty());
    assert!(e.redo());
    assert_eq!(e.strokes()[0].id, id);
}

#[test]
fn a_moved_stroke_goes_back_on_undo() {
    // What dragging picked ink does: take it off and put it back moved,
    // as one step.
    let mut e = editor("one\ntwo\nthree");
    let id = e.add_stroke(stroke_on_line(&e, 0)).unwrap();
    let before = e.strokes();
    let mut moved = before[0].stroke.clone();
    for p in &mut moved.points {
        p.y += (2 * 24 * PT) as f64;
    }
    e.begin_step(step::MOVE);
    assert!(e.remove_stroke(id));
    let new = e.add_stroke(moved).unwrap();
    e.end_step();
    assert_eq!(e.strokes().len(), 1);
    assert_ne!(e.strokes()[0].stroke.points, before[0].stroke.points);
    assert_eq!(e.undo_code().as_deref(), Some(step::MOVE));
    assert!(e.undo());
    assert_eq!(e.strokes(), before, "back where it was, as itself");
    assert!(e.redo());
    assert_eq!(e.strokes()[0].id, new);
}

#[test]
fn a_stroke_put_down_below_the_text_stays_where_it_was_put() {
    // An underline-shaped stroke dropped below the last line is drawn
    // where it was dropped, not snapped to the line.
    let e0 = editor("one\ntwo");
    let mut e = e0;
    let last = e.lines().last().unwrap().clone();
    let y = (last.top + last.height) as f64 + (40 * PT) as f64;
    let s = Stroke {
        points: (0..20).map(|i| InkPoint { x: (10 * PT + i * 8 * PT) as f64, y, pressure: 0.5, time: 0.0 }).collect(),
        width: (2 * PT) as f64,
        color: 0x2244_88ff,
    };
    e.add_stroke(s).unwrap();
    let drawn = e.strokes()[0].stroke.points[0].y;
    assert!((drawn - y).abs() < 1.0, "drawn at {drawn}, put at {y}");
}
