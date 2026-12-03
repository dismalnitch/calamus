//! The bundled Typst packages (packages/<namespace>/<name>/<version>/),
//! as a table of their files for the world to read.

use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, out);
        } else if !path.extension().is_some_and(|e| e == "rkyv") {
            out.push(path);
        }
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("packages");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut table = String::from("&[\n");
    let mut dirs = Vec::new();
    for ns in std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()) {
        for name in std::fs::read_dir(&ns).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()) {
            for version in std::fs::read_dir(&name).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()) {
                dirs.push((ns.clone(), name.clone(), version));
            }
        }
    }
    dirs.sort();
    for (ns, name, version) in dirs {
        let mut all = Vec::new();
        files(&version, &mut all);
        for file in all {
            println!("cargo:rerun-if-changed={}", file.display());
            let rel = file.strip_prefix(&version).unwrap().to_string_lossy().replace('\\', "/");
            table.push_str(&format!(
                "    ({:?}, {:?}, {:?}, {:?}, include_bytes!({:?}) as &[u8]),\n",
                ns.file_name().unwrap().to_string_lossy(),
                name.file_name().unwrap().to_string_lossy(),
                version.file_name().unwrap().to_string_lossy(),
                rel,
                file.display().to_string(),
            ));
        }
    }
    table.push(']');
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("packages.rs"), table).unwrap();
}
