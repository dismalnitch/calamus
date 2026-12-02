//! The Typst packages we bundle, since nothing is downloaded: their files,
//! by package and path. A package not here can't be imported. Each lives
//! under `math/packages/<namespace>/<name>/<version>/` with its own
//! licence; see the README for where each came from.

use typst::syntax::package::PackageSpec;

/// One bundled file: package namespace, name, version, path in the
/// package, contents.
type Entry = (&'static str, &'static str, &'static str, &'static str, &'static [u8]);

/// Every bundled file, from build.rs.
static FILES: &[Entry] = include!(concat!(env!("OUT_DIR"), "/packages.rs"));

fn all() -> impl Iterator<Item = &'static Entry> {
    FILES.iter()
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
