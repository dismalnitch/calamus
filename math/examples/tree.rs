//! Prints Typst's syntax tree for math given as arguments.
use typst_syntax::SyntaxNode;
fn show(n: &SyntaxNode, depth: usize) {
    if n.children().len() == 0 {
        println!("{}{:?} {:?}", "  ".repeat(depth), n.kind(), n.leaf_text());
    } else {
        println!("{}{:?}", "  ".repeat(depth), n.kind());
        for c in n.children() { show(c, depth + 1) }
    }
}
fn main() {
    for a in std::env::args().skip(1) { println!("== {a}"); show(&typst_syntax::parse_math(&a), 0) }
}
