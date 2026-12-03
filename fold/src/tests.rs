use super::*;

fn fold(s: &str) -> String {
    Folding::default().fold(s)
}

#[test]
fn folds_what_notes_and_recognizers_disagree_on() {
    for (written, read) in [
        ("H₂O", "H2O"),
        ("5 µm", "5 μm"),
        ("∑ n", "Σ n"),
        ("Δ = b² − 4ac", "Δ = b2 - 4ac"),
        ("ϑ", "θ"),
        ("ℰ = mc²", "E = mc2"),
        ("2ℋ₂", "2H2"),
        ("∂ƒ/∂x", "∂f/∂x"),
        ("ɑ ≠ b", "a ≠ b"),
        ("café", "cafe"),
        ("άλφα", "αλφα"),
        ("ΟΔΟΣ", "οδοσ"),
        ("οδός", "οδοσ"),
        ("ﬁle", "file"),
    ] {
        assert_eq!(fold(written), fold(read), "{written} vs {read}");
    }
}

#[test]
fn keeps_what_makes_a_different_letter() {
    assert_ne!(fold("が"), fold("か"));
    assert_ne!(fold("μ"), fold("u"));
    assert_ne!(fold("l"), fold("1"));
    assert_ne!(fold("a"), fold("α"));
}

#[test]
fn explains_each_rule_in_order() {
    let pieces = Folding::default().explain("µℋ₂ x");
    let steps: Vec<Vec<(Rule, &str, &str)>> = pieces
        .iter()
        .map(|p| {
            p.steps
                .iter()
                .map(|s| (s.rule, s.from.as_str(), s.to.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(
        steps,
        [
            vec![(Rule::Compatibility, "µ", "μ")],
            vec![(Rule::Compatibility, "ℋ", "H"), (Rule::Case, "H", "h")],
            vec![(Rule::Compatibility, "₂", "2")],
            vec![],
            vec![],
        ]
    );
    assert_eq!(pieces[1].range, 2..5);
    assert!(!pieces[3].changed());
}

#[test]
fn drops_whitespace_only_when_asked() {
    let drop = Folding {
        drop_whitespace: true,
        ..Folding::default()
    };
    assert_eq!(drop.fold("H2 O"), "h2o");
    assert_eq!(fold("a\u{00A0}b"), "a b");
    assert_eq!(drop.explain("a b")[1].steps[0].rule, Rule::Whitespace);
}

#[test]
fn folding_is_idempotent_on_every_bmp_character() {
    let f = Folding::default();
    for c in (0..=0xFFFFu32).filter_map(char::from_u32) {
        let once = f.fold(&c.to_string());
        assert_eq!(f.fold(&once), once, "U+{:04X} {c}", c as u32);
    }
}

#[test]
fn tables_are_sorted() {
    for t in [&EQUIVALENTS, &LOOKALIKES] {
        assert!(t.0.windows(2).all(|w| w[0].0 < w[1].0));
    }
}

#[test]
fn romanizes_by_name_then_by_sound() {
    let r = |g: &str| Builtin.romanize(g, &[]).map(|r| (r.text, r.how));
    assert_eq!(r("μ"), Some(("mu".into(), How::Name)));
    assert_eq!(r("µ"), Some(("micro".into(), How::Name)));
    assert_eq!(r("Σ"), Some(("Sigma".into(), How::Name)));
    assert_eq!(r("ς"), Some(("sigma".into(), How::Name)));
    assert_eq!(r("ω"), Some(("omega".into(), How::Name)));
    assert_eq!(r("ά"), Some(("alpha".into(), How::Name)));
    assert_eq!(r("∫"), Some(("integral".into(), How::Name)));
    assert_eq!(
        r("ж"),
        Some(("zh".into(), How::Transliteration("deunicode")))
    );
    assert_eq!(r("a"), None);
}

#[test]
fn names_characters() {
    assert_eq!(unicode_name("µ"), "MICRO SIGN");
    assert_eq!(
        unicode_name("e\u{301}"),
        "LATIN SMALL LETTER E + COMBINING ACUTE ACCENT"
    );
}

fn find<'a>(text: &'a str, term: &str) -> Vec<&'a str> {
    Folding::default()
        .find(text, term)
        .into_iter()
        .map(|r| &text[r])
        .collect()
}

#[test]
fn finds_folded_and_maps_back() {
    assert_eq!(find("Café, cafe, CAFÉ.", "cafe"), ["Café", "cafe", "CAFÉ"]);
    assert_eq!(find("5 µm and 5 μm", "5 μm"), ["5 µm", "5 μm"]);
    assert_eq!(find("a  quick\nfox, a quick fox", "quick fox"), ["quick\nfox", "quick fox"]);
    assert_eq!(find("ﬁle", "i"), ["ﬁ"]);
    assert!(find("anything", "   ").is_empty());
    assert!(find("", "a").is_empty());
}

#[test]
fn byte_ranges_are_the_texts() {
    let text = "αβγ Café";
    let found = Folding::default().find(text, "CAFE");
    assert_eq!(found, [7..12]);
}

#[test]
fn hebrew_ignores_points_and_accents() {
    // Bereshit 1:1, pointed and with its accents.
    let pointed = "בְּרֵאשִׁ֖ית בָּרָ֣א אֱלֹהִ֑ים";
    assert_eq!(find(pointed, "בראשית"), ["בְּרֵאשִׁ֖ית"]);
    assert_eq!(find(pointed, "ברא אלהים"), ["בָּרָ֣א אֱלֹהִ֑ים"]);
    // Inside a word: ברא is in בראשית too.
    assert_eq!(find(pointed, "ברא"), ["בְּרֵא", "בָּרָ֣א"]);
    assert_eq!(find("בראשית ברא", "ברא"), ["ברא", "ברא"]);
}

#[test]
fn hebrew_final_letters_and_maqaf() {
    assert_eq!(find("שָׁלוֹם", "שלום"), ["שָׁלוֹם"]);
    // A final letter typed mid-search still finds the word going on.
    assert_eq!(find("שלומי", "שלום"), ["שלומ"]);
    assert_eq!(find("כָּל־הָעָם", "כל העם"), ["כָּל־הָעָם"]);
}

#[test]
fn hebrew_typed_with_points_is_held_to_them() {
    let text = "שָׁלוֹם and שלום and שְׁלוֹם";
    // Bare finds every pointing.
    assert_eq!(find(text, "שלום"), ["שָׁלוֹם", "שלום", "שְׁלוֹם"]);
    // Pointed finds only that pointing.
    assert_eq!(find(text, "שָׁלוֹם"), ["שָׁלוֹם"]);
    assert_eq!(find(text, "שְׁלוֹם"), ["שְׁלוֹם"]);
    // Points typed, accents not: the text's accents don't matter.
    assert_eq!(find("בָּרָ֣א", "בָּרָא"), ["בָּרָ֣א"]);
    // A phrase: only the pointed word is held.
    assert_eq!(find("אֱלֹהִים בָּרָא, אלהים ברא", "אלהים בָּרָא"), ["אֱלֹהִים בָּרָא"]);
}

#[test]
fn explains_hebrew() {
    let pieces = Folding::default().explain("שָׁם");
    assert_eq!(pieces[0].steps[0].rule, Rule::Points);
    assert_eq!(pieces[1].steps[0].rule, Rule::Equivalent);
    assert_eq!(Folding::default().fold("שָׁם"), "שמ");
}
