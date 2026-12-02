//! Chemistry (typsium) and units (unify): in every equation, from TeX's
//! mhchem and siunitx, and back.

use calamus_math::{Options, set, set_tex, tex};

#[test]
fn every_equation_has_chemistry_and_units() {
    let o = Options::default();
    for typst in [
        r#"ce("Fe2O3 + 3CO -> 2Fe + 3CO2")"#,
        r#"ce("SO4^2-")"#,
        r#"ce("H2O")"#,
        r#"qty("3.2+-0.1", "kilo gram")"#,
        r#"sigma_y = qty("250", "MPa")"#,
        r#"qty("9.81", "metre per second squared")"#,
        r#"unit("kilo joule per mole")"#,
        r#"num("6.022e23")"#,
        r#"qtyrange("10", "20", "kelvin")"#,
    ] {
        let d = set(typst, o).unwrap_or_else(|e| panic!("{typst}: {e:?}"));
        assert!(d.width > 5.0 && !d.shapes.is_empty(), "{typst}");
    }
}

#[test]
fn tex_chemistry_and_units_come_in() {
    for (tex, typst) in [
        (r"\ce{H2O}", r#"#ce("H2O");"#),
        (r"\ce{2H2 + O2 -> 2H2O}", r#"#ce("2H2 + O2 -> 2H2O");"#),
        (r"\qty{3.2}{\kilo\gram}", r#"#qty("3.2", "kilo gram");"#),
        (r"\SI{9.81}{\metre\per\second\squared}", r#"#qty("9.81", "metre per second squared");"#),
        (r"\qty{3.2 \pm 0.1}{kg}", r#"#qty("3.2+-0.1", "kg");"#),
        (r"\unit{\kilo\joule\per\mole}", r#"#unit("kilo joule per mole");"#),
        (r"\num{6.022e23}", r#"#num("6.022e23");"#),
    ] {
        let got = tex::to_typst(tex).unwrap();
        assert_eq!(got.trim(), typst, "{tex}");
        set_tex(tex, Options::default()).unwrap_or_else(|e| panic!("{tex}: {e:?}"));
    }
    // Among other math.
    let mixed = r"\Delta G = \qty{-237}{\kilo\joule\per\mole} \text{ for } \ce{H2 + 1/2 O2 -> H2O}";
    let d = set_tex(mixed, Options::default()).unwrap();
    assert!(d.width > 150.0, "{}", d.width);
}

#[test]
fn tex_chemistry_and_units_go_out() {
    for tex in [
        r"\ce{H2O}",
        r"\ce{2H2 + O2 -> 2H2O}",
        r"\qty{3.2}{\kilo\gram}",
        r"\unit{\kilo\joule\per\mole}",
        r"\num{6.022e23}",
        r"\qty{3.2 \pm 0.1}{\kilo\gram}",
    ] {
        let back = tex::to_tex(&tex::to_typst(tex).unwrap());
        let o = Options::default();
        let (a, b) = (set_tex(tex, o).unwrap(), set_tex(&back, o).unwrap());
        assert!((a.width - b.width).abs() < 0.01, "{tex} -> {back}");
    }
    // As people write them in Typst.
    assert_eq!(tex::to_tex(r#"ce("H2O")"#), r"\ce{H2O}");
    assert_eq!(tex::to_tex(r#"qty("250", "MPa")"#), r"\qty{250}{MPa}");
    assert_eq!(tex::to_tex(r#"qty("1", "kilo gram")"#), r"\qty{1}{\kilo\gram}");
}
