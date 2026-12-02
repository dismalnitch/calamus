use super::*;

/// `text` with one tatweel at every point, to read where they are.
fn marked(text: &str, hand: Hand) -> String {
    let all: Vec<Tatweels> = points(text, hand)
        .iter()
        .map(|p| Tatweels { at: p.at, count: 1, width: 0 })
        .collect();
    stretched(text, &all)
}

fn priorities(text: &str, hand: Hand) -> Vec<u8> {
    points(text, hand).iter().map(|p| p.priority).collect()
}

#[test]
fn only_joins_are_points() {
    // د ر and و join only the letter before them: nothing after one.
    assert_eq!(points("درو", Hand::Simple), []);
    assert_eq!(points("", Hand::Simple), []);
    assert_eq!(points("word", Hand::Simple), []);
    // بيت: before the final teh.
    assert_eq!(marked("بيت", Hand::Simple), "بيـت");
}

#[test]
fn after_seen_is_better_than_before_a_final() {
    // سبب: after the seen (Word's rule 2), and before the final beh (rule 7).
    assert_eq!(marked("سبب", Hand::Simple), "سـبـب");
    let p = priorities("سبب", Hand::Simple);
    assert!(p[0] > p[1], "{p:?}");
}

#[test]
fn never_inside_lam_alef() {
    for hand in [Hand::Simple, Hand::Naskh, Hand::Nastaliq] {
        assert_eq!(points("لا", hand), [], "{hand:?}");
        assert!(!marked("السلام", hand).contains("لـا"), "{hand:?}");
    }
}

#[test]
fn a_point_is_after_the_letters_marks() {
    // بَيْت: the tatweel goes after the yeh's sukun, so the sukun stays on the yeh.
    let text = "بَيْت";
    let p = points(text, Hand::Simple);
    assert_eq!(p.len(), 1);
    assert_eq!(&text[..p[0].at], "بَيْ");
}

#[test]
fn a_typed_tatweel_stays_and_is_the_best_place() {
    let text = "بـيت";
    let p = points(text, Hand::Simple);
    let best = p.iter().max_by_key(|p| p.priority).unwrap();
    assert_eq!(best.priority, 9);
    assert_eq!(&text[..best.at], "بـ");
}

#[test]
fn syriac_has_points() {
    assert!(!points("ܫܠܡܐ", Hand::Syriac).is_empty());
}

const SIMPLE: Hand = Hand::Simple;

#[test]
fn a_join_is_never_as_stretchy_as_a_space() {
    for space in [0, 1, 7, 20, 1000] {
        for priority in 0..=9 {
            assert!(2 * stretch(priority, space) <= space);
            assert!(stretch(priority, space) >= stretch(priority.saturating_sub(1), space));
        }
    }
    assert_eq!((stretch(9, 200), stretch(0, 200)), (100, 10));
}

#[test]
fn each_word_gives_its_best_join() {
    // سبب: after its seen. بيت: before its final teh, a worse place.
    let text = "بيت سبب";
    let j = joins(text, SIMPLE, Method::Stretch, 200);
    assert_eq!(j.iter().map(|j| &text[..j.at]).collect::<Vec<_>>(), ["بي", "بيت س"]);
    assert!(j[1].stretch > j[0].stretch, "{j:?}");
    assert_eq!(joins(text, SIMPLE, Method::Repeat, 200), j);
    assert_eq!(joins(text, SIMPLE, Method::None, 200), []);
    // Words with nothing to lengthen give nothing.
    assert_eq!(joins("درو word", SIMPLE, Method::Stretch, 200), []);
}

#[test]
fn slack_is_shared_by_stretch() {
    // One space stretching 200, a join at 90 (after a seen) and one at 40
    // (before a final): 330 of stretch in all.
    let text = "بيت سبب";
    let j = joins(text, SIMPLE, Method::Stretch, 200);
    assert_eq!(j.iter().map(|j| j.stretch).collect::<Vec<_>>(), [40, 90]);
    let filled = fill(&j, Method::Stretch, 330, 200, 100, 3);
    assert_eq!(filled.iter().map(|t| (t.count, t.width)).collect::<Vec<_>>(), [(1, 40), (1, 90)]);
    assert_eq!(stretched(text, &filled), "بيـت سـبب");
    // Twice the slack, twice each; the space's share doubles with them.
    let filled = fill(&j, Method::Stretch, 660, 200, 100, 3);
    assert_eq!(filled.iter().map(|t| t.width).collect::<Vec<_>>(), [80, 180]);
    // No join grows past `most` tatweels; the spaces get the rest.
    let filled = fill(&j, Method::Stretch, 6600, 200, 100, 3);
    assert_eq!(filled.iter().map(|t| t.width).collect::<Vec<_>>(), [300, 300]);
    // A line with no spaces is all joins'.
    let filled = fill(&j, Method::Stretch, 130, 0, 100, 3);
    assert_eq!(filled.iter().map(|t| t.width).collect::<Vec<_>>(), [40, 90]);
}

#[test]
fn repeat_hands_out_whole_tatweels_best_join_first() {
    let text = "بيت سبب";
    let j = joins(text, SIMPLE, Method::Repeat, 200);
    // Joins at 40 and 90 beside a space at 200, in tatweels of 100. Their
    // shares of 660 are 80 and 180, neither a whole number of tatweels:
    // together 260, which is nearer three tatweels than two. The better
    // join gets the first and the third.
    let filled = fill(&j, Method::Repeat, 660, 200, 100, 3);
    assert_eq!(filled.iter().map(|t| (t.count, t.width)).collect::<Vec<_>>(), [(1, 100), (2, 200)]);
    assert_eq!(stretched(text, &filled), "بيـت ســبب");
    // Less slack, fewer: one tatweel, to the better join.
    let filled = fill(&j, Method::Repeat, 330, 200, 100, 3);
    assert_eq!(filled.iter().map(|t| (t.count, t.width)).collect::<Vec<_>>(), [(1, 100)]);
    assert_eq!(stretched(text, &filled), "بيت سـبب");
    // Too little for the joins' share to round to one: none.
    assert_eq!(fill(&j, Method::Repeat, 120, 200, 100, 3), []);
    // However much slack, no join past `most`.
    let filled = fill(&j, Method::Repeat, 66000, 200, 100, 2);
    assert_eq!(filled.iter().map(|t| t.count).collect::<Vec<_>>(), [2, 2]);
    // With no spaces the joins may take all the slack, in whole tatweels.
    let filled = fill(&j, Method::Repeat, 250, 0, 100, 3);
    assert_eq!(filled.iter().map(|t| t.count).collect::<Vec<_>>(), [1, 1]);
}

#[test]
fn joins_take_less_than_the_spaces_and_never_overfill() {
    let text = "قال أفلاطون الخط عقال العقل";
    let space = 40;
    let spaces = 4 * space;
    for method in [Method::Stretch, Method::Repeat] {
        let j = joins(text, Hand::Naskh, method, space);
        for slack in 0..400 {
            let used: i64 = fill(&j, method, slack, spaces, 7, 3).iter().map(|t| t.width).sum();
            assert!(used <= slack && 2 * used <= slack + 1, "{used} of {slack}");
        }
    }
}

#[test]
fn nothing_to_fill_is_empty() {
    let j = joins("بيت", SIMPLE, Method::Stretch, 200);
    assert_eq!(j.len(), 1);
    assert_eq!(fill(&j, Method::Stretch, 100, 200, 0, 2), []);
    assert_eq!(fill(&j, Method::Stretch, 100, 200, 10, 0), []);
    assert_eq!(fill(&j, Method::Stretch, 0, 200, 10, 2), []);
    assert_eq!(fill(&j, Method::Stretch, -5, 200, 10, 2), []);
    assert_eq!(fill(&j, Method::None, 100, 200, 10, 2), []);
    assert_eq!(fill(&[], Method::Stretch, 100, 0, 10, 2), []);
    assert_eq!(stretched("بيت", &[]), "بيت");
}
