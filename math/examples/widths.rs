//! Prints each equation's width: `widths 'a b' 'ab' ...` (Typst), or with --tex.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tex = args.iter().any(|a| a == "--tex");
    for a in args.iter().filter(|a| *a != "--tex") {
        let o = calamus_math::Options::default();
        let d = if tex { calamus_math::set_tex(a, o) } else { calamus_math::set(a, o) };
        println!("{a:30} {:?}", d.map(|d| (d.width, d.height, d.baseline)));
    }
}
