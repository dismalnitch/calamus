use super::*;

fn drawn(math: &str) -> Drawing {
    set(math, Options::default()).unwrap_or_else(|e| panic!("{math}: {e:?}"))
}

#[test]
fn sets_a_fraction() {
    let d = drawn("a/b");
    assert!(d.width > 3.0 && d.height > 10.0, "{d:?}");
    assert!(d.baseline > 0.0 && d.baseline < d.height);
    // a, b, and the fraction bar.
    assert!(d.shapes.len() >= 3);
    assert!(d.shapes.iter().all(|s| s.path.iter().all(|seg| match *seg {
        Segment::Move { x, y } | Segment::Line { x, y } => x > -1.0 && x <= d.width + 1.0 && y > -1.0 && y <= d.height + 1.0,
        _ => true,
    })));
}

#[test]
fn sets_a_radical_with_its_line() {
    let d = drawn("sqrt(x^2 + y^2)");
    assert!(d.shapes.len() >= 6, "{}", d.shapes.len());
}

#[test]
fn both_fonts_set() {
    for font in [MathFont::NewComputerModern, MathFont::StixTwo] {
        let d = set("integral_0^oo e^(-x^2) dif x = sqrt(pi)/2", Options { font, ..Options::default() }).unwrap();
        assert!(d.width > 40.0, "{font:?} {}", d.width);
    }
}

#[test]
fn reports_problems_in_the_equation() {
    let e = set("frac(a", Options::default()).unwrap_err();
    assert!(!e.is_empty());
}

#[test]
fn a_bigger_size_is_bigger() {
    let small = set("x", Options { size: 10.0, ..Options::default() }).unwrap();
    let big = set("x", Options { size: 20.0, ..Options::default() }).unwrap();
    assert!(big.height > small.height * 1.8);
}

#[test]
fn imports_go_nowhere() {
    assert!(set("#import \"/x.typ\": *", Options::default()).is_err());
    assert!(set("#import \"@preview/unify:0.7.1\": *", Options::default()).is_err());
}

/// MiTeX's command spec, from the scope we bundle: what `typst query
/// specs/mod.typ "<mitex-packages>"` gives MiTeX's own build, done with
/// our Typst. Fails if `packages/mitex/spec.rkyv` is stale; run with
/// `CALAMUS_WRITE_SPEC=1` to write it.
#[test]
fn mitex_spec_is_current() {
    use typst::foundations::Label;
    use typst::introspection::{Introspector, MetadataElem};
    use typst::utils::PicoStr;

    let world = world::MathWorld::new(
        "#import \"@calamus/mitex:0.2.7\": packages\n#metadata(packages) <mitex-packages>".into(),
    );
    let document = typst::compile::<PagedDocument>(&world).output.expect("the specs compile");
    let label = Label::new(PicoStr::intern("mitex-packages")).unwrap();
    let content = document.introspector().query_label(label).expect("the specs say what they are");
    let value = &content.to_packed::<MetadataElem>().unwrap().value;
    let json = serde_json::to_string(value).unwrap();
    let packages: mitex_spec::query::PackagesVec = serde_json::from_str(&json).expect("MiTeX reads the specs");
    let mut spec = mitex_spec::JsonCommandSpec::default();
    for package in packages.0 {
        spec.commands.extend(package.spec.commands);
    }
    let bytes = mitex_spec::CommandSpec::from(spec).to_bytes();
    if std::env::var_os("CALAMUS_WRITE_SPEC").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/packages/calamus/mitex/0.2.7/spec.rkyv"), &bytes).unwrap();
    } else {
        assert!(bytes.as_slice() == tex::SPEC_BYTES, "packages/calamus/mitex/0.2.7/spec.rkyv is stale: run with CALAMUS_WRITE_SPEC=1");
    }
}
