//! A text kept by appending to its file, and edited on two replicas at
//! once: another replica's edits come into the open editor as they are,
//! carry the cursor along, and are never the writer's to undo.

use std::range::Range;
use std::sync::Arc;

use calamus::buffer::Buffer;
use calamus::editor::Editor;
use calamus::layout::{Font, PT};

fn font() -> Arc<Font> {
    Arc::new(Font::from_bytes(include_bytes!("../../fonts/Inter-Regular.ttf").to_vec()).unwrap())
}

fn over(buffer: Buffer) -> Editor {
    Editor::over_buffer(buffer, font(), Vec::new(), 17 * PT, 24 * PT, 300 * PT)
}

fn r(start: usize, end: usize) -> Range<usize> {
    Range { start, end }
}

fn type_in(e: &mut Editor, text: &str) {
    for c in text.chars() {
        let at = e.selection().end;
        e.replace(r(at, at), &c.to_string());
    }
}

/// Each side's hello, answered, until neither has anything to send.
fn sync(a: &mut Editor, b: &mut Editor) {
    let mut to_b = vec![a.hello()];
    let mut to_a = vec![b.hello()];
    while !to_a.is_empty() || !to_b.is_empty() {
        for m in std::mem::take(&mut to_b) {
            to_a.extend(b.receive(&m).unwrap());
        }
        for m in std::mem::take(&mut to_a) {
            to_b.extend(a.receive(&m).unwrap());
        }
    }
}

/// Two replicas of one text, from a file `a` started.
fn two(text: &str) -> (Editor, Editor) {
    let mut a = over(Buffer::with_writer("ana@1"));
    type_in(&mut a, text);
    let file = a.append(true);
    let (b, _) = Buffer::open_to_append("bo@1", &file).unwrap();
    (a, over(b))
}

#[test]
fn their_typing_shows_at_once_and_carries_the_cursor() {
    let (mut a, mut b) = two("one two");
    // b's cursor after "two".
    b.set_selection(r(7, 7));
    a.set_selection(r(0, 0));
    type_in(&mut a, "zero ");
    sync(&mut a, &mut b);
    assert_eq!(b.text(), "zero one two");
    assert_eq!(b.selection(), r(12, 12), "pushed on by what came before it");
    // Typing at b's cursor still goes where b was.
    type_in(&mut b, "!");
    sync(&mut a, &mut b);
    assert_eq!(a.text(), "zero one two!");
}

#[test]
fn their_typing_after_the_cursor_leaves_it() {
    let (mut a, mut b) = two("one two");
    b.set_selection(r(3, 3));
    a.set_selection(r(7, 7));
    type_in(&mut a, " three");
    sync(&mut a, &mut b);
    assert_eq!(b.text(), "one two three");
    assert_eq!(b.selection(), r(3, 3));
}

#[test]
fn their_deleting_the_selection_leaves_the_cursor_where_it_was() {
    let (mut a, mut b) = two("one two three");
    b.set_selection(r(4, 7));
    a.replace(r(4, 8), "");
    sync(&mut a, &mut b);
    assert_eq!(b.text(), "one three");
    assert_eq!(b.selection(), r(4, 4));
}

#[test]
fn undo_takes_back_only_the_writers_own() {
    let (mut a, mut b) = two("one");
    b.set_selection(r(3, 3));
    type_in(&mut b, " two");
    a.set_selection(r(0, 0));
    type_in(&mut a, "zero ");
    sync(&mut a, &mut b);
    assert_eq!(b.text(), "zero one two");
    assert!(b.undo());
    assert_eq!(b.text(), "zero one", "b's typing went; a's stayed");
    assert!(!b.undo(), "a's typing isn't b's to undo, nor is setting up");
    sync(&mut a, &mut b);
    assert_eq!(a.text(), "zero one");
}

#[test]
fn their_edit_in_the_middle_of_typing_starts_a_new_step() {
    let (mut a, mut b) = two("one");
    b.set_selection(r(3, 3));
    type_in(&mut b, " two");
    a.set_selection(r(0, 0));
    type_in(&mut a, ">");
    sync(&mut a, &mut b);
    type_in(&mut b, " three");
    assert!(b.undo());
    assert_eq!(b.text(), ">one two", "the typing after their edit is a step of its own");
    assert!(b.undo());
    assert_eq!(b.text(), ">one");
}

#[test]
fn an_editor_over_an_appended_file_keeps_appending() {
    let mut a = over(Buffer::with_writer("ana@1"));
    type_in(&mut a, "one");
    let mut file = a.append(false);
    type_in(&mut a, " two");
    file.extend(a.append(false));
    let (buffer, good) = Buffer::open_to_append("ana@2", &file).unwrap();
    assert_eq!(good, file.len());
    let mut again = over(buffer);
    assert_eq!(again.text(), "one two");
    let end = again.text().len();
    again.set_selection(r(end, end));
    type_in(&mut again, " three");
    file.extend(again.append(true));
    let (back, _) = Buffer::open_to_append("ana@3", &file).unwrap();
    assert_eq!(over(back).text(), "one two three");
    // And taking the buffer back from the editor keeps its place in the file.
    let mut buffer = again.into_buffer();
    // Taking it ended the typing's step, which is kept too; then there's
    // nothing new.
    file.extend(buffer.append(false));
    assert!(buffer.append(false).is_empty(), "nothing new since the last append");
    let (back, good) = Buffer::open_to_append("ana@4", &file).unwrap();
    assert_eq!((over(back).text(), good), ("one two three", file.len()));
}

#[test]
fn bytes_that_arent_a_message_are_refused() {
    let (_, mut b) = two("one");
    assert!(b.receive(b"nonsense").is_err());
    assert_eq!(b.text(), "one");
}
