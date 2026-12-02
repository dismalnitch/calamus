//! TeX in: every equation in the corpus converts (MiTeX) and sets (Typst).

use calamus_math::{MathFont, Options, set, set_tex, tex};

pub fn corpus(name: &str) -> Vec<String> {
    let path = format!("{}/tests/corpus/{name}.tex", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('%'))
        .map(str::to_string)
        .collect()
}

const CORPORA: [&str; 4] = ["plain", "matrices", "cases", "align"];

#[test]
fn the_corpus_converts_and_sets() {
    let mut failed = Vec::new();
    for name in CORPORA {
        for tex in corpus(name) {
            for font in [MathFont::NewComputerModern, MathFont::StixTwo] {
                match set_tex(&tex, Options { font, ..Options::default() }) {
                    Ok(d) if d.width > 0.0 && !d.shapes.is_empty() => {}
                    Ok(_) => failed.push(format!("{name}: {tex}: drew nothing")),
                    Err(e) => failed.push(format!("{name}: {tex}: {e:?} (from {:?})", tex::to_typst(&tex))),
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

fn width(d: Result<calamus_math::Drawing, Vec<calamus_math::Problem>>) -> f64 {
    d.unwrap().width
}

#[test]
fn bars_are_tight_as_in_latex() {
    let o = Options::default();
    let tex = width(set_tex("|x|", o));
    let typst = width(set("abs(x)", o));
    assert!((tex - typst).abs() < 0.5, "|x| is {tex}pt, abs(x) {typst}pt");
    // A \left| ... \right| pair is still a pair: its bars grow.
    assert_eq!(tex::to_typst(r"\left| x \right|").unwrap().matches("ordvert").count(), 0);
    let pair = set_tex(r"\left| \frac{a}{b} \right|", o).unwrap();
    let bare = set_tex(r"| \frac{a}{b} |", o).unwrap();
    assert!(pair.height > bare.height, "{} {}", pair.height, bare.height);
}

#[test]
fn cases_keep_a_quad_between_columns() {
    let o = Options::default();
    let tex = width(set_tex(r"\begin{cases} x & x \geq 0 \\ -x & x < 0 \end{cases}", o));
    let tight = width(set("cases(x & x >= 0, -x & x < 0)", o));
    // A quad is an em: 12pt.
    assert!(tex > tight + 10.0, "{tex} vs {tight}");
}

#[test]
fn bad_tex_says_so() {
    // Not a panic, and not silently nothing.
    let r = set_tex(r"\frac{a}{", Options::default());
    if let Ok(d) = r {
        assert!(d.width > 0.0);
    }
}
