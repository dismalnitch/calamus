//! Prints MiTeX's Typst for each line of TeX on stdin.
fn main() {
    for line in std::io::stdin().lines() {
        let line = line.unwrap();
        if line.trim().is_empty() || line.starts_with('%') { continue }
        match calamus_math::tex::to_typst(&line) {
            Ok(t) => println!("{line}\n  => {t}"),
            Err(e) => println!("{line}\n  !! {e}"),
        }
    }
}
