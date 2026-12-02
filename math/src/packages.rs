//! The Typst packages we bundle, since nothing is downloaded: their files,
//! by package and path. A package not here can't be imported. Each lives
//! under `math/packages/<name>/` with its own licence; see the README
//! there for where each came from.

use typst::syntax::package::PackageSpec;

/// One bundled file: package namespace, name, version, path in the
/// package, contents.
type Entry = (&'static str, &'static str, &'static str, &'static str, &'static [u8]);

macro_rules! files {
    ($ns:literal, $name:literal, $version:literal, $dir:literal: $($path:literal),* $(,)?) => {
        [$(($ns, $name, $version, $path, include_bytes!(concat!("../packages/", $dir, "/", $path)) as &[u8])),*]
    };
}

static MITEX: [Entry; 4] = files!("calamus", "mitex", "0.2.7", "mitex":
    "typst.toml", "specs/mod.typ", "specs/prelude.typ", "specs/latex/standard.typ");

fn all() -> impl Iterator<Item = &'static Entry> {
    MITEX.iter()
}

/// A bundled package's file.
pub(crate) fn file(spec: &PackageSpec, path: &str) -> Option<&'static [u8]> {
    let version = spec.version.to_string();
    all()
        .find(|(ns, name, v, p, _)| *ns == spec.namespace && *name == spec.name && *v == version && *p == path)
        .map(|e| e.4)
}

/// The packages bundled, as `@namespace/name:version`.
pub fn bundled() -> Vec<String> {
    let mut out: Vec<String> = all().map(|(ns, name, v, _, _)| format!("@{ns}/{name}:{v}")).collect();
    out.dedup();
    out
}
