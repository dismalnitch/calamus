//! TeX out: Typst math back to LaTeX.
//!
//! Reads both MiTeX's Typst (what [`to_typst`](super::to_typst) writes)
//! and Typst as people write it. Names come from MiTeX's own spec, read
//! backwards (`dot.c` is `\cdot` because MiTeX writes `\cdot` as `dot.c`);
//! structure (scripts, fractions, roots, calls, matrices, cases,
//! alignment) from Typst's syntax tree.

use std::collections::HashMap;
use std::sync::LazyLock;

use mitex_spec::CommandSpecItem;
use typst_syntax::{SyntaxKind, SyntaxNode};

use super::SPEC;

/// Typst math as LaTeX math.
pub fn to_tex(typst: &str) -> String {
    let root = typst_syntax::parse_math(typst);
    let mut out = Out::default();
    out.node(&root);
    out.finish()
}

/// What each Typst name is in TeX: MiTeX's spec backwards. Where several
/// commands are one name, the one called that, else the shortest.
struct Names {
    commands: HashMap<String, String>,
    environments: HashMap<String, String>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    fn better(name: &str, alias: &str, old: Option<&String>) -> bool {
        match old {
            None => true,
            Some(old) => {
                let rank = |n: &str| (n != alias, n.len(), n.to_string());
                rank(name) < rank(old)
            }
        }
    }
    let mut commands: HashMap<String, String> = HashMap::new();
    let mut environments: HashMap<String, String> = HashMap::new();
    // Where TeX has two spellings, the usual one.
    for (alias, name) in [("chevron.l", "langle"), ("chevron.r", "rangle"), ("lt.eq", "leq"), ("gt.eq", "geq"), ("eq.not", "neq"), ("arrow.r", "to"), ("dots.h", "ldots"), ("planck", "hbar"), ("epsilon", "varepsilon"), ("phi", "varphi"), ("nothing", "emptyset"), ("dots.h.c", "cdots")] {
        commands.insert(alias.into(), name.into());
    }
    let fixed: Vec<String> = commands.keys().cloned().collect();
    for (name, item) in SPEC.items() {
        // Starred and @ commands are never the plain spelling.
        if name.contains(['*', '@']) {
            continue;
        }
        match item {
            CommandSpecItem::Cmd(shape) => {
                let alias = shape.alias.clone().unwrap_or_else(|| name.to_string());
                if !fixed.contains(&alias) && better(name, &alias, commands.get(&alias)) {
                    commands.insert(alias, name.to_string());
                }
            }
            CommandSpecItem::Env(shape) => {
                let alias = shape.alias.clone().unwrap_or_else(|| name.to_string());
                if better(name, &alias, environments.get(&alias)) {
                    environments.insert(alias, name.to_string());
                }
            }
        }
    }
    Names { commands, environments }
});

/// Typst's own functions, as TeX writes them.
fn native(name: &str) -> Option<&'static str> {
    Some(match name {
        "upright" => "mathrm",
        // Typst's bold keeps letters italic: TeX's boldsymbol, not mathbf.
        "bold" => "boldsymbol",
        "italic" => "mathit",
        "cal" => "mathcal",
        "bb" => "mathbb",
        "frak" => "mathfrak",
        "sans" => "mathsf",
        "mono" => "mathtt",
        "sqrt" | "mitexsqrt" => "sqrt",
        "arrow" => "vec",
        "accent" => "hat",
        "overline" => "overline",
        "underline" => "underline",
        "overbrace" => "overbrace",
        "underbrace" => "underbrace",
        "binom" => "binom",
        "frac" => "frac",
        _ => return None,
    })
}

/// Shorthands, as TeX writes them.
fn shorthand(s: &str) -> &str {
    match s {
        ">=" => r"\geq",
        "<=" => r"\leq",
        "!=" => r"\neq",
        "->" => r"\to",
        "<-" => r"\leftarrow",
        "=>" => r"\Rightarrow",
        "<=>" => r"\Leftrightarrow",
        "<->" => r"\leftrightarrow",
        "|->" => r"\mapsto",
        "..." => r"\ldots",
        "<<" => r"\ll",
        ">>" => r"\gg",
        "~" => r"\sim",
        "*" => "*",
        "-" => "-",
        "'" => "'",
        ":=" => ":=",
        "[|" => r"[\![",
        "|]" => r"]\!]",
        "||" => r"\|",
        s => s,
    }
}

/// A delimiter, as TeX writes it after `\left` or `\right`.
fn delimiter(s: &str) -> &str {
    // Typst escapes them in `lr(..)`.
    let s = match s {
        "\\{" | "\\}" => s,
        _ if s.starts_with('\\') && s.chars().count() == 2 => &s[1..],
        _ => s,
    };
    match s {
        "\\{" => r"\{",
        "\\}" => r"\}",
        "{" => r"\{",
        "}" => r"\}",
        "‖" | "||" => r"\|",
        "⟨" => r"\langle",
        "⟩" => r"\rangle",
        "⌊" => r"\lfloor",
        "⌋" => r"\rfloor",
        "⌈" => r"\lceil",
        "⌉" => r"\rceil",
        s => s,
    }
}

#[derive(Default)]
struct Out {
    s: String,
}

impl Out {
    fn finish(self) -> String {
        // One space where several were.
        let mut out = String::with_capacity(self.s.len());
        for c in self.s.trim().chars() {
            if c == ' ' && out.ends_with(' ') {
                continue;
            }
            out.push(c);
        }
        out
    }

    fn push(&mut self, s: &str) {
        // A command's name ends at the next letter's start only if
        // something comes between.
        if self.ends_in_command() && s.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.s.push(' ');
        }
        self.s.push_str(s);
    }

    fn ends_in_command(&self) -> bool {
        let t = self.s.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        t.len() < self.s.len() && t.ends_with('\\') && !t.ends_with("\\\\")
    }

    fn command(&mut self, name: &str) {
        self.push("\\");
        self.s.push_str(name);
    }

    fn group(&mut self, node: &SyntaxNode) {
        self.s.push('{');
        self.node(&strip_parens(node));
        self.s.push('}');
    }

    fn node(&mut self, n: &SyntaxNode) {
        use SyntaxKind as K;
        match n.kind() {
            K::Math | K::Markup => {
                let children: Vec<&SyntaxNode> = n.children().collect();
                let mut i = 0;
                while i < children.len() {
                    let c = children[i];
                    if c.kind() == K::Hash {
                        // Embedded code: what MiTeX's Typst embeds.
                        i += 1;
                        if let Some(code) = children.get(i) {
                            self.code(code);
                        }
                        // A semicolon ends it.
                        if children.get(i + 1).is_some_and(|s| s.kind() == K::Semicolon) {
                            i += 1;
                        }
                    } else {
                        self.node(c);
                    }
                    i += 1;
                }
            }
            K::Space => self.s.push(' '),
            K::MathText | K::Text => self.text(n.leaf_text()),
            K::Str => {
                let t = n.leaf_text();
                self.command("text");
                self.s.push('{');
                self.text(t.trim_matches('"'));
                self.s.push('}');
            }
            K::MathIdent | K::MathFieldAccess => self.ident(&n.full_text()),
            K::MathShorthand | K::Shorthand => self.push(shorthand(n.leaf_text())),
            K::MathAlignPoint => self.s.push_str(" & "),
            K::Linebreak => self.s.push_str(" \\\\ "),
            K::Escape => {
                let c = n.leaf_text().trim_start_matches('\\');
                match c {
                    "#" | "$" | "%" | "&" | "_" | "{" | "}" => {
                        self.s.push('\\');
                        self.s.push_str(c);
                    }
                    c => self.push(c),
                }
            }
            K::MathPrimes => self.s.push_str(&"'".repeat(n.len())),
            K::MathAttach => {
                let base: Vec<SyntaxNode> =
                    n.children().take_while(|c| !matches!(c.kind(), K::Hat | K::Underscore | K::MathPrimes)).cloned().collect();
                let skip = base.len();
                self.node(&SyntaxNode::inner(K::Math, base));
                for c in n.children().skip(skip) {
                    match c.kind() {
                        K::Hat => self.s.push('^'),
                        K::Underscore => self.s.push('_'),
                        K::MathPrimes => self.node(c),
                        _ if self.s.ends_with(['^', '_']) => self.group(c),
                        _ => self.node(c),
                    }
                }
            }
            K::MathFrac => {
                let parts: Vec<&SyntaxNode> = n.children().filter(|c| !matches!(c.kind(), K::Slash | K::Space)).collect();
                self.command("frac");
                for p in parts {
                    self.group(p);
                }
            }
            K::MathRoot => {
                let index = n.leaf_text_of_first();
                let arg = n.children().last().unwrap();
                self.command("sqrt");
                match index {
                    "∛" => self.s.push_str("[3]"),
                    "∜" => self.s.push_str("[4]"),
                    _ => {}
                }
                self.group(arg);
            }
            K::MathDelimited => {
                let children: Vec<&SyntaxNode> = n.children().collect();
                let (open, close) = (children.first().unwrap(), children.last().unwrap());
                self.command("left");
                self.s.push_str(delimiter(&open.full_text()));
                self.s.push(' ');
                for c in &children[1..children.len() - 1] {
                    self.node(c);
                }
                self.s.push(' ');
                self.command("right");
                self.s.push_str(delimiter(&close.full_text()));
                self.s.push(' ');
            }
            K::MathCall => self.call(n),
            K::LeftParen | K::RightParen => self.push(n.leaf_text()),
            _ if n.children().len() == 0 => self.push(n.leaf_text()),
            _ => {
                for c in n.children() {
                    self.node(c);
                }
            }
        }
    }

    /// Text, with TeX's specials escaped.
    fn text(&mut self, t: &str) {
        let mut escaped = String::with_capacity(t.len());
        for c in t.chars() {
            match c {
                '#' | '$' | '%' | '&' | '_' | '{' | '}' => {
                    escaped.push('\\');
                    escaped.push(c);
                }
                c => escaped.push(c),
            }
        }
        self.push(&escaped);
    }

    fn ident(&mut self, name: &str) {
        match name {
            // MiTeX's fillers.
            "zws" => {}
            "dif" => self.command("mathrm{d}"),
            "Dif" => self.command("mathrm{D}"),
            _ if name.chars().count() == 1 => self.push(name),
            _ => match NAMES.commands.get(name) {
                Some(cmd) => self.command(&cmd.clone()),
                None => {
                    self.command("operatorname");
                    self.s.push('{');
                    self.s.push_str(name);
                    self.s.push('}');
                }
            },
        }
    }

    /// `#..;` in math: MiTeX's bars and text.
    fn code(&mut self, code: &SyntaxNode) {
        match code.kind() {
            SyntaxKind::Ident => match code.leaf_text().as_str() {
                // Spaced, so MiTeX sees them standing alone.
                "ordvert" => self.push(" | "),
                "ordVert" => self.push(r" \| "),
                other => self.ident(other),
            },
            SyntaxKind::FuncCall => {
                let name = code.children().next().map(|c| c.full_text()).unwrap_or_default();
                let body = code.children().last().and_then(|args| {
                    args.children().find(|c| c.kind() == SyntaxKind::ContentBlock)
                });
                if let Some(tex) = package_call(&name, code) {
                    self.push(&tex);
                    return;
                }
                match (name.as_str(), body) {
                    ("textmath", Some(body)) => {
                        self.command("text");
                        self.s.push('{');
                        for c in body.children() {
                            if c.kind() == SyntaxKind::Markup {
                                for t in c.children() {
                                    match t.kind() {
                                        SyntaxKind::Space => self.s.push(' '),
                                        _ => self.text(&t.full_text()),
                                    }
                                }
                            }
                        }
                        self.s.push('}');
                    }
                    _ => self.text(&code.full_text()),
                }
            }
            _ => self.text(&code.full_text()),
        }
    }

    fn call(&mut self, n: &SyntaxNode) {
        let callee = n.children().next().unwrap().full_text();
        if let Some(tex) = package_call(&callee, n) {
            self.push(&tex);
            return;
        }
        let args = n.children().find(|c| c.kind() == SyntaxKind::MathArgs);
        let (rows, cells) = args.map(arguments).unwrap_or_default();
        let name = callee.as_str();
        // What it is in TeX.
        let environment = match name {
            "mat" | "vec" => Some("pmatrix".to_string()),
            _ => NAMES.environments.get(name).cloned(),
        };
        if let Some(env) = environment {
            let matrix = env.ends_with("matrix");
            self.command("begin");
            self.s.push('{');
            self.s.push_str(&env);
            self.s.push_str("} ");
            // A matrix's rows are by `;`, its cells by `,`; a vector's and
            // cases' rows are by `,`; anything else is its one argument.
            let rows: Vec<Vec<SyntaxNode>> = if matrix && name != "vec" {
                rows
            } else {
                cells.into_iter().map(|c| vec![c]).collect()
            };
            for (r, row) in rows.iter().enumerate() {
                if r > 0 {
                    self.s.push_str(" \\\\ ");
                }
                for (c, cell) in row.iter().enumerate() {
                    if c > 0 {
                        self.s.push_str(" & ");
                    }
                    if env == "cases" {
                        self.cases_row(cell);
                    } else {
                        self.node(cell);
                    }
                }
            }
            self.s.push(' ');
            self.command("end");
            self.s.push('{');
            self.s.push_str(&env);
            self.s.push('}');
            return;
        }
        match name {
            "abs" | "norm" | "floor" | "ceil" => {
                let (l, r) = match name {
                    "abs" => ("|", "|"),
                    "norm" => (r"\|", r"\|"),
                    "floor" => (r"\lfloor", r"\rfloor"),
                    _ => (r"\lceil", r"\rceil"),
                };
                self.command("left");
                self.s.push_str(l);
                self.s.push(' ');
                for c in &cells {
                    self.node(c);
                }
                self.s.push(' ');
                self.command("right");
                self.s.push_str(r);
                self.s.push(' ');
            }
            "lr" => {
                // Its one argument is delimited already.
                for c in &cells {
                    let inner = c.children().filter(|k| k.kind() != SyntaxKind::Space).collect::<Vec<_>>();
                    match (inner.first(), inner.last()) {
                        (Some(o), Some(cl)) if inner.len() >= 2 => {
                            self.command("left");
                            self.s.push_str(delimiter(&o.full_text()));
                            self.s.push(' ');
                            for k in &inner[1..inner.len() - 1] {
                                self.node(k);
                            }
                            self.s.push(' ');
                            self.command("right");
                            self.s.push_str(delimiter(&cl.full_text()));
                            self.s.push(' ');
                        }
                        _ => self.node(c),
                    }
                }
            }
            "root" if cells.len() == 2 => {
                self.command("sqrt");
                self.s.push('[');
                self.node(&cells[0]);
                self.s.push(']');
                self.group(&cells[1]);
            }
            // MiTeX's `\sqrt[n]{x}`: its index in escaped brackets.
            "mitexsqrt" if cells.len() == 2 => {
                self.command("sqrt");
                self.s.push('[');
                let index = cells[0].full_text();
                let index = index.trim().trim_start_matches("\\[").trim_end_matches("\\]").trim();
                self.node(&typst_syntax::parse_math(index));
                self.s.push(']');
                self.group(&cells[1]);
            }
            "display" | "inline" | "script" | "sscript" => {
                for c in &cells {
                    self.node(c);
                }
            }
            _ => {
                let cmd = native(name).map(str::to_string).or_else(|| NAMES.commands.get(name).cloned());
                match cmd {
                    Some(cmd) => {
                        self.command(&cmd);
                        for c in &cells {
                            self.group(c);
                        }
                    }
                    None => {
                        // Not a function TeX has: the name, then its arguments.
                        self.ident(name);
                        self.s.push_str(r"\left(");
                        for (i, c) in cells.iter().enumerate() {
                            if i > 0 {
                                self.s.push_str(", ");
                            }
                            self.node(c);
                        }
                        self.s.push_str(r"\right)");
                    }
                }
            }
        }
    }

    /// A row of cases, without the quad TeX in put after its `&`.
    fn cases_row(&mut self, cell: &SyntaxNode) {
        let mut kept = Vec::new();
        let mut after_point = false;
        for c in cell.children() {
            match c.kind() {
                SyntaxKind::MathAlignPoint => after_point = true,
                SyntaxKind::Space => {}
                SyntaxKind::MathIdent if after_point && c.leaf_text() == "quad" => {
                    after_point = false;
                    continue;
                }
                _ => after_point = false,
            }
            kept.push(c.clone());
        }
        if kept.is_empty() {
            return self.node(cell);
        }
        self.node(&SyntaxNode::inner(SyntaxKind::Math, kept));
    }
}

/// The words unify spells units with (`kilo gram per second squared`):
/// siunitx's macros, without their backslashes.
static UNIT_WORDS: LazyLock<std::collections::HashSet<String>> = LazyLock::new(|| {
    let mut words: std::collections::HashSet<String> = ["per".to_string()].into();
    for file in ["units-en.csv", "prefixes-en.csv", "postfixes.csv"] {
        let spec = typst_syntax::package::PackageSpec {
            namespace: "preview".into(),
            name: "unify".into(),
            version: crate::UNITS.rsplit(':').next().unwrap().parse().unwrap(),
        };
        let text = crate::packages::file(&spec, file).map(|b| String::from_utf8_lossy(b.as_slice()).into_owned()).unwrap_or_default();
        words.extend(text.lines().filter_map(|l| l.split(',').next()).map(str::to_string));
    }
    words
});

/// Chemistry and units (`ce`, `qty`, `unit`, `num` with string
/// arguments) as mhchem and siunitx write them.
fn package_call(name: &str, call: &SyntaxNode) -> Option<String> {
    if name == "skeletize" {
        return super::chemfig::from_alchemist(call);
    }
    let args = call.children().find(|c| matches!(c.kind(), SyntaxKind::Args | SyntaxKind::MathArgs))?;
    let mut strings = Vec::new();
    fn find(n: &SyntaxNode, out: &mut Vec<String>) {
        if n.kind() == SyntaxKind::Str {
            let t = n.leaf_text();
            out.push(t[1..t.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\"));
        }
        for c in n.children() {
            find(c, out);
        }
    }
    find(args, &mut strings);
    let unit = |u: &str| {
        let words: Vec<&str> = u.split_whitespace().collect();
        if words.iter().all(|w| UNIT_WORDS.contains(*w)) {
            words.iter().map(|w| format!("\\{w}")).collect::<String>()
        } else {
            u.to_string()
        }
    };
    let number = |n: &str| n.replace("+-", " \\pm ");
    Some(match (name, strings.as_slice()) {
        ("ce", [formula]) => format!("\\ce{{{formula}}}"),
        ("unit", [u]) => format!("\\unit{{{}}}", unit(u)),
        ("num", [n]) => format!("\\num{{{}}}", number(n)),
        ("qty", [n, u]) => format!("\\qty{{{}}}{{{}}}", number(n), unit(u)),
        _ => return None,
    })
}

/// A call's arguments: by row (split at `;`) and cell (split at `,`), and
/// all its cells in order. A semicolon ending embedded code (`#x;`) is the
/// code's.
fn arguments(args: &SyntaxNode) -> (Vec<Vec<SyntaxNode>>, Vec<SyntaxNode>) {
    let mut rows: Vec<Vec<SyntaxNode>> = vec![Vec::new()];
    let mut cell: Vec<SyntaxNode> = Vec::new();
    fn end(cell: &mut Vec<SyntaxNode>, rows: &mut [Vec<SyntaxNode>]) {
        cell.retain(|c| c.kind() != SyntaxKind::Space);
        if !cell.is_empty() {
            let node = match cell.as_slice() {
                [one] => one.clone(),
                _ => SyntaxNode::inner(SyntaxKind::Math, std::mem::take(cell)),
            };
            rows.last_mut().unwrap().push(node);
        }
        cell.clear();
    }
    let children: Vec<&SyntaxNode> = args.children().collect();
    let mut i = 0;
    while i < children.len() {
        let c = children[i];
        match c.kind() {
            SyntaxKind::LeftParen | SyntaxKind::RightParen if i == 0 || i == children.len() - 1 => {}
            SyntaxKind::Comma => end(&mut cell, &mut rows),
            SyntaxKind::Semicolon => {
                end(&mut cell, &mut rows);
                rows.push(Vec::new());
            }
            SyntaxKind::Hash => {
                cell.push(c.clone());
                if let Some(code) = children.get(i + 1) {
                    cell.push((*code).clone());
                    i += 1;
                }
                if children.get(i + 1).is_some_and(|s| s.kind() == SyntaxKind::Semicolon) {
                    cell.push(children[i + 1].clone());
                    i += 1;
                }
            }
            _ => cell.push(c.clone()),
        }
        i += 1;
    }
    end(&mut cell, &mut rows);
    rows.retain(|r| !r.is_empty());
    let cells = rows.iter().flatten().cloned().collect();
    (rows, cells)
}

/// A group's parentheses, which Typst doesn't draw: `x^(a + b)`,
/// `(a + b)/c`.
fn strip_parens(n: &SyntaxNode) -> SyntaxNode {
    let children: Vec<&SyntaxNode> = n.children().filter(|c| c.kind() != SyntaxKind::Space).collect();
    let parens = |a: &SyntaxNode, b: &SyntaxNode| {
        a.kind() == SyntaxKind::LeftParen && b.kind() == SyntaxKind::RightParen
            || a.leaf_text() == "(" && b.leaf_text() == ")"
    };
    if matches!(n.kind(), SyntaxKind::Math | SyntaxKind::MathDelimited)
        && children.len() >= 2
        && parens(children[0], children[children.len() - 1])
    {
        let inner: Vec<SyntaxNode> = n
            .children()
            .skip_while(|c| c.kind() == SyntaxKind::Space)
            .skip(1)
            .cloned()
            .collect();
        let mut inner = inner;
        while inner.last().is_some_and(|c| c.kind() == SyntaxKind::Space) {
            inner.pop();
        }
        inner.pop();
        return SyntaxNode::inner(SyntaxKind::Math, inner);
    }
    n.clone()
}

trait FirstLeaf {
    fn leaf_text_of_first(&self) -> &str;
}

impl FirstLeaf for SyntaxNode {
    fn leaf_text_of_first(&self) -> &str {
        self.children().next().map(|c| c.leaf_text().as_str()).unwrap_or("")
    }
}
