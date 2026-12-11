//! TeX out: Typst math back to LaTeX. The corpus goes TeX -> Typst -> TeX
//! and sets as it did; Typst as people write it comes out as TeX would
//! write it.

use calamus_math::{Drawing, Options, set, set_tex, tex};

mod corpus {
    pub fn read(name: &str) -> Vec<String> {
        let path = format!("{}/tests/corpus/{name}.tex", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('%'))
            .map(str::to_string)
            .collect()
    }
}

/// Whether two drawings are the same size, to a hundredth of a point,
/// with as many shapes.
fn same(a: &Drawing, b: &Drawing) -> bool {
    (a.width - b.width).abs() < 0.01 && (a.height - b.height).abs() < 0.01 && a.shapes.len() == b.shapes.len()
}

fn round_trip(name: &str) {
    let o = Options::default();
    let mut failed = Vec::new();
    for original in corpus::read(name) {
        let typst = tex::to_typst(&original).unwrap();
        let back = tex::to_tex(&typst);
        let (a, b) = (set_tex(&original, o).unwrap(), set_tex(&back, o));
        match b {
            Ok(b) if same(&a, &b) => {}
            Ok(b) => failed.push(format!(
                "{original}\n   typst {typst}\n   back  {back}\n   {:.2}x{:.2} ({}) vs {:.2}x{:.2} ({})",
                a.width,
                a.height,
                a.shapes.len(),
                b.width,
                b.height,
                b.shapes.len()
            )),
            Err(e) => failed.push(format!("{original}\n   typst {typst}\n   back  {back}\n   {e:?}")),
        }
    }
    assert!(failed.is_empty(), "{} of {name} didn't round-trip:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn plain_math_round_trips() {
    round_trip("plain");
}

#[test]
fn matrices_round_trip() {
    round_trip("matrices");
}

#[test]
fn cases_round_trip() {
    round_trip("cases");
}

#[test]
fn alignment_round_trips() {
    round_trip("align");
}

#[test]
fn typst_as_people_write_it() {
    for (typst, want) in [
        ("a/b", r"\frac{a}{b}"),
        ("(a + b)/c", r"\frac{a + b}{c}"),
        ("x^2 + y_i", r"x^{2} + y_{i}"),
        ("sqrt(x)", r"\sqrt{x}"),
        ("root(3, x)", r"\sqrt[3]{x}"),
        ("alpha + beta", r"\alpha + \beta"),
        ("a dot.c b", r"a \cdot b"),
        ("a >= b", r"a \geq b"),
        ("x -> oo", r"x \to \infty"),
        ("integral_0^1 f(x) dif x", r"\int_{0}^{1} f\left( x \right) \mathrm{d} x"),
        ("upright(d)", r"\mathrm{d}"),
        ("bold(F) = m bold(a)", r"\boldsymbol{F} = m \boldsymbol{a}"),
        ("upright(bold(F))", r"\mathrm{\boldsymbol{F}}"),
        ("abs(x)", r"\left| x \right|"),
        ("\"if\" x", r"\text{if} x"),
        ("mat(a, b; c, d)", r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}"),
        ("vec(1, 2)", r"\begin{pmatrix} 1 \\ 2 \end{pmatrix}"),
        ("cases(1 & x > 0, 0 & x <= 0)", r"\begin{cases} 1 & x > 0 \\ 0 & x \leq 0 \end{cases}"),
        ("x &= 1 \\ y &= 2", r"x & = 1 \\ y & = 2"),
    ] {
        assert_eq!(tex::to_tex(typst), want, "{typst}");
    }
}

#[test]
fn typst_and_its_tex_set_alike() {
    let o = Options::default();
    for typst in [
        "a/b",
        "x^2 + y_i",
        "sqrt(x^2 + y^2)",
        "alpha beta gamma",
        "sum_(n=1)^oo 1/n^2 = pi^2/6",
        "mat(a, b; c, d)",
        // TeX's cases have a quad between columns; Typst's, only if asked.
        "cases(1 &quad x > 0, 0 &quad x <= 0)",
        "bold(F) = m bold(a)",
        "e^(i pi) + 1 = 0",
    ] {
        let a = set(typst, o).unwrap();
        let back = tex::to_tex(typst);
        let b = set_tex(&back, o).unwrap_or_else(|e| panic!("{typst} -> {back}: {e:?}"));
        assert!(
            (a.width - b.width).abs() < 0.5 && (a.height - b.height).abs() < 0.5,
            "{typst} -> {back}: {}x{} vs {}x{}",
            a.width,
            a.height,
            b.width,
            b.height
        );
    }
}

#[test]
fn structures_round_trip() {
    round_trip("structures");
}

#[test]
fn chemfig_comes_back_as_written() {
    for chemfig in [
        r"\chemfig{H_3C-CH_2-OH}",
        r"\chemfig{H_3C-[1]CH_2-[7]OH}",
        r"\chemfig{[:30]A-B-[::-60]C-D}",
        r"\chemfig{A-[,2]B-[,0.5,1,2]C}",
        r"\chemfig{C(<[2]H)(<:[6]H)(-[4]Br)-Cl}",
        r"\chemfig{**6(------)}",
        r"\chemfig{*6(-=-=(-COOH)-=)}",
        r"\chemfig{*6(-=*6(-=-=-)-=-=)}",
    ] {
        let typst = tex::to_typst(chemfig).unwrap();
        let back = tex::to_tex(&typst);
        assert_eq!(back.trim(), chemfig, "{chemfig}\n   typst {typst}");
    }
}

#[test]
fn chemfig_outside_the_common_part_says_so() {
    for (chemfig, says) in [
        (r"\chemfig{A?-B-C?}", "hooks"),
        (r"\chemfig{@{a}A-B}", "named bonds"),
        (r"\chemfig{A-\charge{90=+}{B}}", r"`\charge`"),
        (r"\chemfig{*6(---}", "isn't closed"),
        // These looped until memory ran out (a crash on an iPad).
        (r"\chemfig{A[:30]-B}", "after a bond"),
        (r"\chemfig{A-B[2]}", "after a bond"),
        (r"\chemfig{*6(-=(-*5(-A[1]-B-))-=-=)}", "after a bond"),
    ] {
        let e = tex::to_typst(chemfig).unwrap_err();
        assert!(e.contains(says), "{chemfig}: {e}");
    }
}

#[test]
fn styled_bonds_draw_unstyled() {
    let o = Options::default();
    assert!(set_tex(r"\chemfig{A-[,,,,red]B-[1,,,,draw=none]C}", o).is_ok());
}

/// A bond along a structure's edge is drawn whole: in STIX Two, aspirin's
/// ring reaches further right than its COOH, and Typst measures the
/// canvas by the bond's middle.
#[test]
fn strokes_along_the_edge_are_inside_the_drawing() {
    use calamus_math::{MathFont, Options, Segment, set_tex};
    let d = set_tex(
        r"\chemfig{*6((-O-[::-60]C(=[::-60]O)-CH_3)-(-COOH)=-=-=)}",
        Options { font: MathFont::StixTwo, size: 15.0, ..Default::default() },
    )
    .unwrap();
    for shape in d.shapes.iter().filter(|s| s.stroke.is_some()) {
        let half = shape.stroke.unwrap().width / 2.0;
        for seg in &shape.path {
            if let Segment::Move { x, y } | Segment::Line { x, y } = *seg {
                assert!(x - half >= -1e-6 && x + half <= d.width + 1e-6, "x {x} in {}", d.width);
                assert!(y - half >= -1e-6 && y + half <= d.height + 1e-6, "y {y} in {}", d.height);
            }
        }
    }
}
