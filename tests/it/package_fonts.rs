//! CalamusKit ships Calamus's own fonts in its Swift package
//! (`apple/Sources/CalamusKit/Fonts`), so a host bundles none. They're
//! copies of `fonts/`, which these tests and the core shape with: the two
//! must be the same bytes, or the views draw one font and the core shapes
//! another.

use std::fs;
use std::path::Path;

#[test]
fn calamuskit_ships_the_same_fonts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for file in ["Inter-Regular.ttf", "Inter-OFL.txt", "NotoSansHebrew-Regular.ttf", "NotoSansHebrew-OFL.txt"] {
        let ours = fs::read(root.join("fonts").join(file)).unwrap();
        let kits = fs::read(root.join("apple/Sources/CalamusKit/Fonts").join(file))
            .unwrap_or_else(|_| panic!("CalamusKit's Fonts/ has no {file}"));
        assert!(ours == kits, "{file} in CalamusKit's Fonts/ differs from fonts/: copy it again");
    }
}
