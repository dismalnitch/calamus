//! An open text (`CalamusText`) with editors attached: what's typed is in
//! the text the host saves, another replica's edits show in the editor at
//! once, and the text keeps everything when the editor lets go.

use std::sync::Arc;

use calamus_ffi::*;

fn attach(text: &Arc<CalamusText>) -> Arc<CalamusEditor> {
    let inter = include_bytes!("../../fonts/Inter-Regular.ttf");
    let font = EditorFont::new(inter.to_vec()).unwrap();
    CalamusEditor::attach(text.clone(), font, vec![], 17.0, 24.0, 300.0)
}

fn r(start: u32, end: u32) -> EditRange {
    EditRange { start, end }
}

/// Each side's hello, answered, until neither has anything to send.
fn sync(a: &CalamusText, b: &CalamusText) {
    let mut to_b = vec![a.hello()];
    let mut to_a = vec![b.hello()];
    while !to_a.is_empty() || !to_b.is_empty() {
        for m in std::mem::take(&mut to_b) {
            to_a.extend(b.receive(m).unwrap());
        }
        for m in std::mem::take(&mut to_a) {
            to_b.extend(a.receive(m).unwrap());
        }
    }
}

#[test]
fn an_attached_editor_edits_the_text_itself() {
    let text = CalamusText::new("ana@1".into(), String::new());
    let e = attach(&text);
    e.replace(r(0, 0), "one".into());
    assert_eq!(text.text(), "one", "no copy between the editor and the text");
    let mut file = text.append(false);
    e.replace(r(3, 3), " two".into());
    file.extend(text.append(true));
    drop(e);
    assert_eq!(text.text(), "one two", "the text keeps what was typed");
    let again = CalamusText::open(file, "ana@2".into()).unwrap();
    assert_eq!(again.text(), "one two");
}

#[test]
fn another_replicas_edits_show_in_the_open_editor() {
    let a = CalamusText::new("ana@1".into(), String::new());
    let ea = attach(&a);
    ea.replace(r(0, 0), "one".into());
    let b = CalamusText::open(a.append(true), "bo@1".into()).unwrap();
    let eb = attach(&b);
    eb.set_selection(r(3, 3));
    ea.replace(r(0, 0), "zero ".into());
    sync(&a, &b);
    assert_eq!(eb.text(), "zero one");
    assert_eq!(eb.selection(), r(8, 8), "b's cursor went on with its text");
    // b's own undo has nothing of a's to take back.
    assert!(!eb.undo());
}

#[test]
fn two_editors_on_one_text_share_it() {
    let text = CalamusText::new("ana@1".into(), String::new());
    let first = attach(&text);
    let second = attach(&text);
    first.replace(r(0, 0), "one".into());
    assert_eq!(second.text(), "one");
    drop(first);
    second.replace(r(3, 3), " two".into());
    drop(second);
    assert_eq!(text.text(), "one two");
}

#[test]
fn a_file_cut_off_says_where_it_was_good() {
    let text = CalamusText::new("ana@1".into(), String::new());
    let e = attach(&text);
    e.replace(r(0, 0), "one".into());
    let mut file = text.append(true);
    let good = file.len();
    e.replace(r(3, 3), " two".into());
    let more = text.append(false);
    file.extend_from_slice(&more[..more.len() / 2]);
    let back = CalamusText::open(file, "ana@2".into()).unwrap();
    assert_eq!(back.good_bytes(), good as u64);
    assert_eq!(back.text(), "one");
    assert!(CalamusText::open(b"nonsense".to_vec(), "x".into()).is_err());
}

#[test]
fn a_new_text_can_start_with_words_that_arent_undone() {
    let text = CalamusText::new("ana@1".into(), "\nkept elsewhere".into());
    let e = attach(&text);
    assert_eq!(e.text(), "\nkept elsewhere");
    assert!(!e.undo(), "setting the words up isn't the writer's to undo");
    let back = CalamusText::open(text.append(false), "ana@2".into()).unwrap();
    assert_eq!(back.text(), "\nkept elsewhere");
}
