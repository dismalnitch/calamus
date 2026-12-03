//! Swapping in someone's own CeTZ (it's LGPL): only CeTZ is swapped, only
//! what's in its folder is read, and going back works. One test, since the
//! swap is for the whole process.

use calamus_math::{Options, replace_cetz, set_tex};
use std::path::PathBuf;

const BENZENE: &str = r"\chemfig{**6(------)}";

fn bundled_cetz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("packages/preview/cetz/0.5.2")
}

#[test]
fn a_swapped_cetz_draws_and_stays_in_its_folder() {
    let o = Options::default();
    let before = set_tex(BENZENE, o).unwrap();
    let scratch = std::env::temp_dir().join(format!("calamus-cetz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);

    // The bundled CeTZ, as someone's own copy, draws the same.
    let copy = scratch.join("cetz");
    copy_dir(&bundled_cetz(), &copy);
    assert!(replace_cetz(Some(&copy)).unwrap() > 10);
    let same = set_tex(BENZENE, o).unwrap();
    assert_eq!((same.width, same.height, same.shapes.len()), (before.width, before.height, before.shapes.len()));

    // A CeTZ that's been changed is the one used.
    let lib = copy.join("src/lib.typ");
    std::fs::write(&lib, "#panic(\"a changed cetz\")\n").unwrap();
    replace_cetz(Some(&copy)).unwrap();
    let e = set_tex(BENZENE, o).unwrap_err();
    assert!(e.iter().any(|p| p.message.contains("a changed cetz")), "{e:?}");

    // A link out of the folder isn't followed.
    let outside = scratch.join("outside.typ");
    std::fs::write(&outside, "#let secret = 1\n").unwrap();
    std::fs::remove_file(&lib).unwrap();
    std::os::unix::fs::symlink(&outside, &lib).unwrap();
    replace_cetz(Some(&copy)).unwrap();
    let e = set_tex(BENZENE, o).unwrap_err();
    assert!(e.iter().any(|p| p.message.contains("not found") || p.message.contains("lib.typ")), "{e:?}");

    // Only CeTZ is swapped: the rest of chemistry is as bundled.
    assert!(set_tex(r"\ce{H2O}", o).is_ok());

    // Not a package.
    assert!(replace_cetz(Some(&scratch.join("cetz/src"))).unwrap_err().contains("typst.toml"));

    // And back.
    replace_cetz(None).unwrap();
    let again = set_tex(BENZENE, o).unwrap();
    assert_eq!(again.shapes.len(), before.shapes.len());
    let _ = std::fs::remove_dir_all(&scratch);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}
