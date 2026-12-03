//! The Typst packages we bundle, since nothing is downloaded: their files,
//! by package and path. A package not here can't be imported. Each lives
//! under `math/packages/<namespace>/<name>/<version>/` with its own
//! licence; see the README for where each came from.

use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

use typst::foundations::Bytes;
use typst::syntax::package::PackageSpec;

/// One bundled file: package namespace, name, version, path in the
/// package, contents.
type Entry = (&'static str, &'static str, &'static str, &'static str, &'static [u8]);

/// Every bundled file, from build.rs.
static FILES: &[Entry] = include!(concat!(env!("OUT_DIR"), "/packages.rs"));

fn all() -> impl Iterator<Item = &'static Entry> {
    FILES.iter()
}

/// A package's file: the bundled one, or the replacement CeTZ's.
pub(crate) fn file(spec: &PackageSpec, path: &str) -> Option<Bytes> {
    let version = spec.version.to_string();
    if (spec.namespace.as_str(), spec.name.as_str(), version.as_str()) == REPLACEABLE {
        if let Some(files) = REPLACEMENT.read().unwrap().as_ref() {
            return files.get(path).cloned();
        }
    }
    all()
        .find(|(ns, name, v, p, _)| *ns == spec.namespace && *name == spec.name && *v == version && *p == path)
        .map(|e| Bytes::new(e.4))
}

/// The one package someone can swap for their own: CeTZ, which is
/// LGPL-3.0-or-later, and the LGPL lets whoever has the app use a modified
/// version of it. Only CeTZ, at the version alchemist imports, is swapped;
/// every other import still gets what's bundled.
pub const REPLACEABLE: (&str, &str, &str) = ("preview", "cetz", "0.5.2");

/// The swapped-in CeTZ's files, by path in the package.
static REPLACEMENT: RwLock<Option<HashMap<String, Bytes>>> = RwLock::new(None);

/// The most a replacement may hold, all told.
const REPLACEMENT_LIMIT: u64 = 64 << 20;

/// Uses the CeTZ in `dir` (a package: `typst.toml` at its top, as
/// typst/packages has it) in place of the bundled one, from the next
/// equation set; `None` goes back to the bundled one. Returns how many files
/// it read.
///
/// What's in `dir` is read once, here, and only as data: links aren't
/// followed, nothing outside `dir` is read, and it's served only to imports
/// of `@preview/cetz:0.5.2`. Typst gives a package no files, network or
/// clock of its own, and runs CeTZ's WebAssembly (`cetz-core`) in an
/// interpreter, wasmi, with nothing but bytes in and out. So the worst a
/// broken or hostile CeTZ can do is draw structures wrongly, or slowly.
pub fn replace_cetz(dir: Option<&Path>) -> Result<usize, String> {
    let Some(dir) = dir else {
        *REPLACEMENT.write().unwrap() = None;
        crate::world::forget_sources();
        return Ok(0);
    };
    let mut files = HashMap::new();
    let mut total = 0;
    read_dir(dir, dir, &mut files, &mut total)?;
    if !files.contains_key("typst.toml") {
        return Err(format!("{} isn't a package: it has no typst.toml at its top", dir.display()));
    }
    let count = files.len();
    *REPLACEMENT.write().unwrap() = Some(files);
    crate::world::forget_sources();
    Ok(count)
}

fn read_dir(root: &Path, dir: &Path, files: &mut HashMap<String, Bytes>, total: &mut u64) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        // Not followed: a link could point anywhere.
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let path = entry.path();
        if kind.is_dir() {
            read_dir(root, &path, files, total)?;
        } else if kind.is_file() {
            *total += entry.metadata().map_err(|e| e.to_string())?.len();
            if *total > REPLACEMENT_LIMIT {
                return Err(format!("{} holds more than {} MB", root.display(), REPLACEMENT_LIMIT >> 20));
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
            let key = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            files.insert(key, Bytes::new(bytes));
        }
    }
    Ok(())
}

/// The packages bundled, as `@namespace/name:version`.
pub fn bundled() -> Vec<String> {
    let mut out: Vec<String> = all().map(|(ns, name, v, _, _)| format!("@{ns}/{name}:{v}")).collect();
    out.dedup();
    out
}
