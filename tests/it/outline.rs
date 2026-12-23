//! What paragraphs are, and the sections headings make: kinds stay with
//! their paragraphs, sections nest by level, and a moved section keeps its
//! id and takes its subsections, on every replica.

use std::range::Range;

use calamus::Buffer;
use calamus::buffer::BufferError;
use calamus::outline::Kind::{self, Code, Embed, Equation, Heading, Quote, Text as Plain};
use calamus::outline::SectionId;

fn text(s: &str) -> Buffer {
    let mut b = Buffer::with_writer("a");
    b.insert(0, s).unwrap();
    b.end();
    b
}

fn whole(b: &Buffer) -> String {
    b.read(0, b.len()).unwrap().text.to_string()
}

fn delete(b: &mut Buffer, start: usize, end: usize) {
    b.replace(Range { start, end }, "").unwrap();
    b.end();
}

fn sync(a: &mut Buffer, b: &mut Buffer) {
    a.end();
    b.end();
    let mut to_b = vec![a.hello()];
    let mut to_a = vec![b.hello()];
    while !to_a.is_empty() || !to_b.is_empty() {
        for m in std::mem::take(&mut to_b) {
            to_a.extend(b.receive(&m).unwrap().0);
        }
        for m in std::mem::take(&mut to_a) {
            to_b.extend(a.receive(&m).unwrap().0);
        }
    }
}

/// Each paragraph's kind and text.
fn shape(b: &Buffer) -> Vec<(Kind, String)> {
    let s = whole(b);
    b.paragraphs().into_iter().map(|p| (p.kind, s[p.range].to_string())).collect()
}

fn para(kind: Kind, s: &str) -> (Kind, String) {
    (kind, s.to_string())
}

// ---- Kinds ----

#[test]
fn every_kind_reads_back_from_its_mark() {
    for level in 0..=255 {
        assert_eq!(Kind::of(level).level(), level);
    }
    assert_eq!((Kind::of(Embed.level()), Kind::of(1), Kind::of(15)), (Embed, Heading(1), Heading(15)));
    // One past every known kind is from a newer version, kept as it is.
    assert_eq!(Kind::of(Embed.level() + 1), Kind::Other(Embed.level() + 1));
}

#[test]
fn a_kind_is_not_text_and_stays_with_its_paragraph() {
    let mut t = text("\nTitle\nbody");
    t.set_kind(3, Heading(1)).unwrap();
    assert_eq!(whole(&t), "\nTitle\nbody");
    assert_eq!(shape(&t), [para(Plain, ""), para(Heading(1), "Title"), para(Plain, "body")]);
    assert_eq!([1, 6, 7, 11].map(|at| t.kind_at(at)), [Heading(1), Heading(1), Plain, Plain]);

    // Typed into, at its start and before it: still the heading.
    t.insert(1, "The ").unwrap();
    t.insert(0, "x").unwrap();
    assert_eq!(shape(&t), [para(Plain, "x"), para(Heading(1), "The Title"), para(Plain, "body")]);

    // Set again: the last one stands. Text takes the mark away.
    t.set_kind(5, Quote).unwrap();
    assert_eq!(t.kind_at(5), Quote);
    t.set_kind(5, Plain).unwrap();
    assert_eq!(t.kind_at(5), Plain);
    assert!(t.paragraphs().iter().all(|p| p.id.is_none()));
}

#[test]
fn an_empty_paragraph_has_a_kind_before_anything_is_typed() {
    let mut t = text("\none\n");
    t.set_kind(5, Code).unwrap();
    assert_eq!(shape(&t), [para(Plain, ""), para(Plain, "one"), para(Code, "")]);
    t.insert(5, "let x;").unwrap();
    assert_eq!(shape(&t)[2], para(Code, "let x;"));
}

#[test]
fn text_before_the_first_break_takes_no_kind() {
    let mut t = text("opening\nnext");
    assert_eq!(t.set_kind(3, Quote), Err(BufferError::NoBreak));
    assert_eq!(t.kind_at(3), Plain);
    // The cursor before a break is in the paragraph that break ends.
    assert_eq!(t.set_kind(7, Quote), Err(BufferError::NoBreak));
    t.set_kind(8, Quote).unwrap();
    assert_eq!(shape(&t), [para(Plain, "opening"), para(Quote, "next")]);
}

#[test]
fn return_and_backspace_do_what_a_writer_expects() {
    let mut t = text("\nHeading\nbody");
    t.set_kind(1, Heading(2)).unwrap();

    // Return at the heading's end: a plain paragraph under it.
    t.insert(8, "\n").unwrap();
    assert_eq!(shape(&t), [para(Plain, ""), para(Heading(2), "Heading"), para(Plain, ""), para(Plain, "body")]);

    // Return in its middle: the first half is still the heading.
    t.insert(5, "\n").unwrap();
    assert_eq!(shape(&t)[1..3], [para(Heading(2), "Head"), para(Plain, "ing")]);

    // Backspace at the start of the second half: joined, a heading again.
    delete(&mut t, 5, 6);
    assert_eq!(shape(&t)[1], para(Heading(2), "Heading"));

    // Backspace at the start of the heading: it joins what's above, and
    // its kind goes with its break.
    t.insert(0, "above").unwrap();
    delete(&mut t, 5, 6);
    assert_eq!(shape(&t)[0], para(Plain, "aboveHeading"));
}

/// A heading deleted, break and all, leaves nothing behind: what comes
/// after isn't one, its text is the section before's, and an undo brings
/// it back.
#[test]
fn a_deleted_heading_leaves_the_next_paragraph_as_it_was() {
    let mut t = text("\nOne\nfirst\nTwo\nsecond\n");
    t.set_kind(1, Heading(1)).unwrap();
    t.set_kind(12, Heading(1)).unwrap();
    t.end();
    let ids: Vec<SectionId> = t.sections().iter().map(|s| s.id).collect();
    let before = (shape(&t), t.sections());
    delete(&mut t, 10, 14);
    assert_eq!(whole(&t), "\nOne\nfirst\nsecond\n");
    assert_eq!(shape(&t)[2..4], [para(Plain, "first"), para(Plain, "second")]);
    assert_eq!(t.kind_at(12), Plain);
    assert_eq!(t.section_range(ids[0]), Some(Range { start: 0, end: t.len() }));
    assert_eq!(t.section_range(ids[1]), None);
    assert_eq!(t.move_section(ids[1], 0), Err(BufferError::NoSuchSection));
    let _ = t.undo().unwrap();
    assert_eq!((shape(&t), t.sections()), before);
}

#[test]
fn two_writers_agree_and_a_file_keeps_kinds() {
    let mut a = text("\nfirst\nsecond");
    let mut b = Buffer::with_writer("b");
    sync(&mut a, &mut b);

    // Both set the same paragraph at once; one types in the other.
    a.set_kind(1, Heading(1)).unwrap();
    b.set_kind(1, Quote).unwrap();
    b.insert(13, "!").unwrap();
    a.set_kind(8, Code).unwrap();
    sync(&mut a, &mut b);
    assert_eq!(shape(&a), shape(&b));
    assert!(matches!(a.kind_at(1), Heading(1) | Quote));
    assert_eq!(shape(&a)[2], para(Code, "second!"));

    let back = Buffer::open("c", &a.history()).unwrap();
    assert_eq!(shape(&back), shape(&a));
}

// ---- Sections ----

/// Makes the paragraph `title` heads a heading at `level`.
fn heading(b: &mut Buffer, title: &str, level: u8) -> SectionId {
    let at = whole(b).find(title).expect("a title in the text");
    b.set_kind(at, Heading(level)).unwrap();
    b.end();
    b.paragraphs().into_iter().find(|p| p.range.start == at).unwrap().id.unwrap()
}

/// The outline as an editor shows it: each heading's id, depth under the
/// headings above it, and title.
fn outline(b: &Buffer) -> Vec<(SectionId, usize, String)> {
    let s = whole(b);
    let mut open: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    for h in b.sections().into_iter().filter(|h| Kind::of(h.level).is_heading()) {
        while open.last().is_some_and(|&l| l >= h.level) {
            open.pop();
        }
        let title = s[h.at..].trim_start_matches('\n').lines().next().unwrap_or("");
        out.push((h.id, open.len(), title.to_string()));
        open.push(h.level);
    }
    out
}

fn titles(b: &Buffer) -> Vec<(usize, String)> {
    outline(b).into_iter().map(|(_, d, t)| (d, t)).collect()
}

fn t(pairs: &[(usize, &str)]) -> Vec<(usize, String)> {
    pairs.iter().map(|&(d, s)| (d, s.to_string())).collect()
}

/// A book of three chapters, the second with two sections, the first of
/// those with one of its own.
fn book() -> (Buffer, Buffer, [SectionId; 6]) {
    let mut a = text(
        "\nOne\none's words\n\nTwo\ntwo's words\n\nTwo.1\nmore\n\nTwo.1.a\neven more\n\nTwo.2\nlast of two\n\nThree\nthe end\n",
    );
    let mut b = Buffer::with_writer("b");
    let ids = [("One", 1), ("Two\n", 1), ("Two.1\n", 2), ("Two.1.a", 3), ("Two.2", 2), ("Three", 1)]
        .map(|(title, level)| heading(&mut a, title, level));
    sync(&mut a, &mut b);
    (a, b, ids)
}

const BOOK: [(usize, &str); 6] = [(0, "One"), (0, "Two"), (1, "Two.1"), (2, "Two.1.a"), (1, "Two.2"), (0, "Three")];

#[test]
fn a_moved_chapter_takes_its_sections_and_keeps_its_ids() {
    let (mut a, mut b, ids) = book();
    assert_eq!(titles(&a), t(&BOOK));
    let mut before = outline(&a);
    before.sort();
    a.move_section(ids[1], a.len()).unwrap();
    sync(&mut a, &mut b);
    for r in [&a, &b] {
        assert_eq!(titles(r), t(&[(0, "One"), (0, "Three"), (0, "Two"), (1, "Two.1"), (2, "Two.1.a"), (1, "Two.2")]));
        let mut now = outline(r);
        now.sort();
        assert_eq!(now, before);
    }
    assert_eq!(a.section_range(ids[1]).map(|r| r.end), Some(a.len()));
}

#[test]
fn undo_and_redo_move_it_back_and_forth_everywhere() {
    let (mut a, mut b, ids) = book();
    let before = outline(&a);
    a.move_section(ids[2], 0).unwrap();
    let moved = outline(&a);
    assert_eq!(titles(&a), t(&[(0, "Two.1"), (1, "Two.1.a"), (0, "One"), (0, "Two"), (1, "Two.2"), (0, "Three")]));
    sync(&mut a, &mut b);
    assert_eq!(outline(&b), moved);
    let _ = a.undo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!((outline(&a), outline(&b)), (before.clone(), before));
    let _ = a.redo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!((outline(&a), outline(&b)), (moved.clone(), moved));
}

#[test]
fn typing_in_a_moved_section_after_the_move_stays_in_it() {
    let (mut a, mut b, ids) = book();
    a.move_section(ids[4], 0).unwrap();
    sync(&mut a, &mut b);
    b.insert(whole(&b).find("last of two").unwrap(), "still ").unwrap();
    sync(&mut a, &mut b);
    let range = a.section_range(ids[4]).unwrap();
    assert!(whole(&a)[range].contains("still last of two"));
    assert_eq!(whole(&a), whole(&b));
}

#[test]
fn a_section_moves_whole_with_the_kinds_in_it() {
    let mut b = text("\nOne\nplain\nquoted\nTwo\n2+2");
    let s = whole(&b);
    let at = |w: &str| s.find(w).unwrap();
    let one = heading(&mut b, "One", 1);
    b.set_kind(at("quoted"), Quote).unwrap();
    let two = heading(&mut b, "Two", 1);
    b.set_kind(at("2+2"), Equation).unwrap();

    // A section starts at its break and a quote in it doesn't end it.
    assert_eq!(b.section_range(one), Some(Range { start: at("One") - 1, end: at("Two") - 1 }));
    assert_eq!(b.section_range(two), Some(Range { start: at("Two") - 1, end: s.len() }));

    b.move_section(two, 0).unwrap();
    assert_eq!(whole(&b), "\nTwo\n2+2\nOne\nplain\nquoted");
    let want =
        [para(Plain, ""), para(Heading(1), "Two"), para(Equation, "2+2"), para(Heading(1), "One"), para(Plain, "plain"), para(Quote, "quoted")];
    assert_eq!(shape(&b), want);
}

#[test]
fn a_section_moved_up_a_level_takes_its_own_along() {
    let (mut a, mut b, ids) = book();
    // Two.1 becomes a chapter of its own, after Three; Two.1.a goes with
    // it, one level up too.
    a.move_section_at_level(ids[2], a.len(), 1).unwrap();
    sync(&mut a, &mut b);
    for r in [&a, &b] {
        assert_eq!(titles(r), t(&[(0, "One"), (0, "Two"), (1, "Two.2"), (0, "Three"), (0, "Two.1"), (1, "Two.1.a")]));
        assert_eq!(r.kind_at(whole(r).find("Two.1.a").unwrap()), Heading(2));
        assert_eq!(r.kind_at(whole(r).find("Two.1\n").unwrap()), Heading(1));
    }
    // One step: one undo puts back both where it was and its levels.
    let _ = a.undo().unwrap();
    assert_eq!(titles(&a), t(&BOOK));
    assert_eq!(a.kind_at(whole(&a).find("Two.1.a").unwrap()), Heading(3));
}

#[test]
fn a_section_moved_down_a_level_keeps_its_depth_below() {
    let (mut a, _, ids) = book();
    // Chapter Two goes under One, its sections a level down with it: a
    // move to where it is.
    let to = a.section_range(ids[0]).unwrap().end;
    assert_eq!(to, a.section_range(ids[1]).unwrap().start);
    a.move_section_at_level(ids[1], to, 2).unwrap();
    assert_eq!(titles(&a), t(&[(0, "One"), (1, "Two"), (2, "Two.1"), (3, "Two.1.a"), (2, "Two.2"), (0, "Three")]));
    assert_eq!((outline(&a)[1].0, outline(&a)[3].0), (ids[1], ids[3]));
}

#[test]
fn levels_stop_at_the_deepest_heading_and_others_are_refused() {
    let (mut a, _, ids) = book();
    let before = whole(&a);
    for level in [0, 16] {
        assert_eq!(a.move_section_at_level(ids[1], 0, level), Err(BufferError::NotAHeadingLevel(level)));
    }
    assert_eq!(whole(&a), before);
    a.move_section_at_level(ids[1], 0, 14).unwrap();
    let kinds = ["Two\n", "Two.1\n", "Two.1.a", "Two.2"].map(|s| a.kind_at(whole(&a).find(s).unwrap()));
    assert_eq!(kinds, [Heading(14), Heading(15), Heading(15), Heading(15)]);
}

/// Marks on a line's first letter: the final newline is implied
/// (currens#7), so moving the last section of a text that doesn't end with
/// one never runs two lines together.
#[test]
fn a_last_line_without_a_newline_moves_whole() {
    let mut a = text("Title\nbody\nEnd");
    let end = a.mark_section(11, 1).unwrap();
    let title = a.mark_section(0, 1).unwrap();
    a.end();
    a.move_section(end, 0).unwrap();
    assert_eq!(whole(&a), "End\nTitle\nbody");
    let _ = a.undo().unwrap();
    assert_eq!(whole(&a), "Title\nbody\nEnd");
    // And the first section to the end.
    a.move_section(title, a.len()).unwrap();
    assert_eq!(whole(&a), "End\nTitle\nbody");
    assert_eq!(a.section_range(title), Some(Range { start: 4, end: 14 }));
}

/// Sections by paragraph kind start with their break: moved before a first
/// paragraph that has none, a section doesn't run into it.
#[test]
fn a_section_moved_to_the_start_stays_a_paragraph_of_its_own() {
    let mut a = text("Intro\nbody\nLater\nmore");
    let later = heading(&mut a, "Later", 1);
    a.move_section(later, 0).unwrap();
    assert_eq!(whole(&a), "\nLater\nmore\nIntro\nbody");
    assert_eq!(titles(&a), t(&[(0, "Later")]));
    // The break it gave goes with one undo, with the move.
    let _ = a.undo().unwrap();
    assert_eq!(whole(&a), "Intro\nbody\nLater\nmore");
    assert_eq!(titles(&a), t(&[(0, "Later")]));
}
