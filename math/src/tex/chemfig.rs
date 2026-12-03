//! Skeletal structures: chemfig's `\chemfig{..}` and alchemist's
//! `skeletize({..})`, each way.
//!
//! Alchemist was made after chemfig and draws the same way: atoms (alchemist's
//! fragments), bonds (its links) with chemfig's angles, branches and rings.
//! What differs is the default angle. A chemfig bond with no angle takes the
//! previous bond's; an alchemist link with none takes its branch's. So a
//! bond with no angle becomes `relative: 0deg` (the previous link's angle),
//! except where alchemist already picks chemfig's: a ring's own bonds, and
//! the first bond of a branch off a ring, which points out of the ring.
//!
//! The common part of chemfig is covered: atoms, the nine bonds (`-` `=` `~`
//! `>` `<` `>:` `<:` `>|` `<|`) with their angle, length and from/to atoms,
//! branches, rings (`*6(..)`, `**6(..)` with a circle) and a starting angle.
//! A bond's TikZ styling is left out of the drawing (the TeX keeps it).
//! Hooks (`?`), names (`@{..}`) and chemfig's own macros aren't covered yet,
//! and say so.

use typst_syntax::{SyntaxKind, SyntaxNode};

/// One piece of a structure, in order.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    /// An atom or group of atoms, as chemfig writes it (`H_3C`, `NH_3^+`).
    Atom(String),
    Bond(Bond),
    /// A branch off the atom before it; it starts with a bond.
    Branch(Vec<Item>),
    /// A ring of `faces` sides on the atom before it, with a circle inside
    /// if `arc`.
    Ring { faces: u32, arc: bool, body: Vec<Item> },
}

#[derive(Debug, Clone, PartialEq)]
struct Bond {
    kind: Kind,
    angle: Option<Angle>,
    /// Its length, in atom separations.
    length: Option<f64>,
    /// The atoms it leaves and reaches, counting from 1 in their groups.
    from: Option<u32>,
    to: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Angle {
    /// In steps of 45°, from the right.
    Step(f64),
    /// In degrees, from the right.
    Absolute(f64),
    /// In degrees, from the previous bond.
    Relative(f64),
}

/// The bonds: chemfig's sign, alchemist's link.
const KINDS: [(&str, &str); 9] = [
    (">:", "cram-dashed-right"),
    ("<:", "cram-dashed-left"),
    (">|", "cram-hollow-right"),
    ("<|", "cram-hollow-left"),
    ("-", "single"),
    ("=", "double"),
    ("~", "triple"),
    (">", "cram-filled-right"),
    ("<", "cram-filled-left"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Kind(usize);

impl Kind {
    fn sign(self) -> &'static str {
        KINDS[self.0].0
    }
    fn link(self) -> &'static str {
        KINDS[self.0].1
    }
}

/// chemfig's atom separation, alchemist's `atom-sep`: 3em in both.
const ATOM_SEP_EM: f64 = 3.0;

// chemfig in.

/// `\chemfig{..}`'s argument as alchemist's `skeletize({..})`.
pub(crate) fn to_alchemist(chemfig: &str) -> Result<String, String> {
    let mut p = Parser { s: chemfig.trim(), at: 0 };
    let start = if p.peek() == Some('[') { Some(p.angle_only()?) } else { None };
    let items = p.sequence()?;
    if p.at < p.s.len() {
        return Err(format!("chemfig: unexpected `{}`", &p.s[p.at..]));
    }
    let mut out = String::from("skeletize({");
    let mut first = start;
    emit(&items, Place::Top, &mut first, &mut out);
    out.push_str("})");
    Ok(out)
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.at..].chars().next()
    }

    fn rest(&self) -> &str {
        &self.s[self.at..]
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// Items up to a closing parenthesis or the end.
    fn sequence(&mut self) -> Result<Vec<Item>, String> {
        let mut items = Vec::new();
        loop {
            self.skip_space();
            let Some(c) = self.peek() else { break };
            match c {
                ')' => break,
                '(' => {
                    self.bump();
                    let body = self.sequence()?;
                    self.close()?;
                    items.push(Item::Branch(body));
                }
                '*' => {
                    self.bump();
                    let arc = self.peek() == Some('*');
                    if arc {
                        self.bump();
                    }
                    let digits: String = self.rest().chars().take_while(char::is_ascii_digit).collect();
                    self.at += digits.len();
                    let faces: u32 = digits.parse().map_err(|_| "chemfig: a ring needs its number of sides".to_string())?;
                    if faces < 3 {
                        return Err("chemfig: a ring needs at least 3 sides".into());
                    }
                    if self.peek() != Some('(') {
                        return Err("chemfig: partial rings (`*6/..`) aren't supported yet".into());
                    }
                    self.bump();
                    let body = self.sequence()?;
                    self.close()?;
                    items.push(Item::Ring { faces, arc, body });
                }
                '?' => return Err("chemfig: hooks (`?`) aren't supported yet".into()),
                '@' => return Err("chemfig: named bonds (`@{..}`) aren't supported yet".into()),
                _ => {
                    if let Some(i) = KINDS.iter().position(|(sign, _)| self.rest().starts_with(sign)) {
                        self.at += KINDS[i].0.len();
                        items.push(Item::Bond(self.bond(Kind(i))?));
                    } else {
                        items.push(Item::Atom(self.atom()?));
                    }
                }
            }
        }
        Ok(items)
    }

    fn close(&mut self) -> Result<(), String> {
        self.skip_space();
        if self.bump() == Some(')') {
            Ok(())
        } else {
            Err("chemfig: a `(` isn't closed".into())
        }
    }

    /// A bond's optional `[angle,length,from,to,style]`.
    fn bond(&mut self, kind: Kind) -> Result<Bond, String> {
        let mut bond = Bond { kind, angle: None, length: None, from: None, to: None };
        if self.peek() != Some('[') {
            return Ok(bond);
        }
        let fields = self.brackets()?;
        let field = |i: usize| fields.get(i).map(|f| f.trim()).filter(|f| !f.is_empty());
        bond.angle = field(0).map(angle).transpose()?;
        bond.length = field(1).map(|l| l.parse().map_err(|_| format!("chemfig: `{l}` isn't a bond length"))).transpose()?;
        let atom = |f: &str| f.parse::<u32>().map_err(|_| format!("chemfig: `{f}` isn't an atom number"));
        bond.from = field(2).map(atom).transpose()?;
        bond.to = field(3).map(atom).transpose()?;
        Ok(bond)
    }

    /// A starting `[angle]`.
    fn angle_only(&mut self) -> Result<Angle, String> {
        let fields = self.brackets()?;
        angle(fields.first().map_or("", |f| f.trim()))
    }

    /// `[a,b,..]`'s fields (commas inside braces don't split).
    fn brackets(&mut self) -> Result<Vec<String>, String> {
        self.bump();
        let mut fields = vec![String::new()];
        let mut depth = 0;
        loop {
            match self.bump() {
                None => return Err("chemfig: a `[` isn't closed".into()),
                Some(']') if depth == 0 => return Ok(fields),
                Some(',') if depth == 0 => fields.push(String::new()),
                Some(c) => {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    fields.last_mut().unwrap().push(c);
                }
            }
        }
    }

    /// An atom or group of atoms, as written, up to the next bond, branch
    /// or ring. A `^` or `_` takes the token after it, even a sign.
    fn atom(&mut self) -> Result<String, String> {
        let start = self.at;
        while let Some(c) = self.peek() {
            match c {
                '^' | '_' => {
                    self.bump();
                    self.token()?;
                }
                '{' => self.token()?,
                '\\' => {
                    let name: String = self.rest()[1..].chars().take_while(char::is_ascii_alphabetic).collect();
                    return Err(format!("chemfig: `\\{name}` in an atom isn't supported yet"));
                }
                '$' => return Err("chemfig: math in an atom isn't supported yet".into()),
                '(' | ')' | '*' | '?' | '@' | '[' => break,
                c if c.is_whitespace() => break,
                _ if KINDS.iter().any(|(sign, _)| self.rest().starts_with(sign)) => break,
                _ => {
                    self.bump();
                }
            }
        }
        Ok(self.s[start..self.at].to_string())
    }

    /// One character, or a braced group.
    fn token(&mut self) -> Result<(), String> {
        if self.peek() != Some('{') {
            return self.bump().map(|_| ()).ok_or_else(|| "chemfig: `^` or `_` at the end".to_string());
        }
        let mut depth = 0;
        while let Some(c) = self.bump() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err("chemfig: a `{` isn't closed".into())
    }
}

/// chemfig's angle: `2` (steps of 45°), `:30` (degrees), `::30` (degrees
/// from the previous bond).
fn angle(a: &str) -> Result<Angle, String> {
    let number = |n: &str| n.trim().parse::<f64>().map_err(|_| format!("chemfig: `{a}` isn't an angle"));
    Ok(if let Some(n) = a.strip_prefix("::") {
        Angle::Relative(number(n)?)
    } else if let Some(n) = a.strip_prefix(':') {
        Angle::Absolute(number(n)?)
    } else {
        Angle::Step(number(a)?)
    })
}

/// Where a sequence of items is, which decides a bond's default angle.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Top,
    /// A ring's own body: its bonds are placed by the ring.
    Ring,
    /// A branch off a ring's atom: its first bond points out of the ring.
    RingBranch,
    Branch,
}

/// Alchemist's calls for `items`, `; ` apart. `start` is the starting angle,
/// for the first bond that has none of its own.
fn emit(items: &[Item], place: Place, start: &mut Option<Angle>, out: &mut String) {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str("; ");
        }
        match item {
            Item::Atom(atom) => {
                out.push_str("fragment(");
                out.push_str(&super::literal(&alchemist_atom(atom)));
                out.push(')');
            }
            Item::Bond(bond) => {
                let mut args = Vec::new();
                let angle = match place {
                    Place::Ring => None,
                    Place::RingBranch if i == 0 => bond.angle,
                    _ => Some(bond.angle.or_else(|| start.take()).unwrap_or(Angle::Relative(0.0))),
                };
                if bond.angle.is_some() {
                    start.take();
                }
                match angle {
                    Some(Angle::Step(n)) => args.push(format!("angle: {}", number(n))),
                    Some(Angle::Absolute(d)) => args.push(format!("absolute: {}deg", number(d))),
                    Some(Angle::Relative(d)) => args.push(format!("relative: {}deg", number(d))),
                    None => {}
                }
                if let Some(l) = bond.length {
                    args.push(format!("atom-sep: {}em", number(l * ATOM_SEP_EM)));
                }
                if let Some(f) = bond.from {
                    args.push(format!("from: {}", f.saturating_sub(1)));
                }
                if let Some(t) = bond.to {
                    args.push(format!("to: {}", t.saturating_sub(1)));
                }
                out.push_str(bond.kind.link());
                out.push('(');
                out.push_str(&args.join(", "));
                out.push(')');
            }
            Item::Branch(body) => {
                out.push_str("branch({");
                let inner = if place == Place::Ring { Place::RingBranch } else { Place::Branch };
                emit(body, inner, &mut None, out);
                out.push_str("})");
            }
            Item::Ring { faces, arc, body } => {
                out.push_str(&format!("cycle({faces}, {{"));
                emit(body, Place::Ring, &mut None, out);
                out.push_str(if *arc { "}, arc: (:))" } else { "})" });
            }
        }
    }
}

/// An atom as alchemist's fragment reads it: braces around a sub- or
/// superscript taken off (`H_{3}` is `H_3`), since it reads one token.
fn alchemist_atom(atom: &str) -> String {
    let mut out = String::with_capacity(atom.len());
    let mut rest = atom;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        out.push(c);
        if (c == '^' || c == '_') && rest.starts_with('{') {
            if let Some(end) = rest.find('}') {
                out.push_str(&rest[1..end]);
                rest = &rest[end + 1..];
            }
        }
    }
    out
}

fn number(n: f64) -> String {
    let s = format!("{:.4}", n);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

// chemfig out.

/// Alchemist's `skeletize({..})` call as `\chemfig{..}`; `None` where it
/// uses what chemfig hasn't (or what isn't covered).
pub(crate) fn from_alchemist(call: &SyntaxNode) -> Option<String> {
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let body = positional(args).into_iter().next()?;
    let items = read_block(&body)?;
    let mut out = String::from("\\chemfig{");
    write(&items, Place::Top, &mut out);
    out.push('}');
    Some(out)
}

/// A call's positional arguments.
fn positional(args: &SyntaxNode) -> Vec<SyntaxNode> {
    args.children()
        .filter(|c| !matches!(c.kind(), SyntaxKind::Named | SyntaxKind::LeftParen | SyntaxKind::RightParen | SyntaxKind::Comma | SyntaxKind::Space))
        .cloned()
        .collect()
}

/// A call's named arguments: name and value.
fn named(args: &SyntaxNode) -> Vec<(String, SyntaxNode)> {
    args.children()
        .filter(|c| c.kind() == SyntaxKind::Named)
        .filter_map(|n| {
            let mut parts = n.children().filter(|c| !matches!(c.kind(), SyntaxKind::Colon | SyntaxKind::Space));
            let name = parts.next()?.leaf_text().to_string();
            Some((name, parts.next()?.clone()))
        })
        .collect()
}

/// A `{ .. }` code block's calls as items.
fn read_block(block: &SyntaxNode) -> Option<Vec<Item>> {
    if block.kind() != SyntaxKind::CodeBlock {
        return None;
    }
    let code = block.children().find(|c| c.kind() == SyntaxKind::Code)?;
    let mut items = Vec::new();
    for expr in code.children() {
        match expr.kind() {
            SyntaxKind::Space | SyntaxKind::Semicolon | SyntaxKind::LineComment | SyntaxKind::BlockComment => {}
            SyntaxKind::FuncCall => items.push(read_call(expr)?),
            _ => return None,
        }
    }
    Some(items)
}

fn read_call(call: &SyntaxNode) -> Option<Item> {
    let name = call.children().next()?.full_text().to_string();
    let args = call.children().find(|c| c.kind() == SyntaxKind::Args)?;
    let pos = positional(args);
    let named = named(args);
    match name.as_str() {
        "fragment" => {
            if !named.is_empty() || pos.len() != 1 || pos[0].kind() != SyntaxKind::Str {
                return None;
            }
            let t = pos[0].leaf_text();
            Some(Item::Atom(t[1..t.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")))
        }
        "branch" if named.is_empty() && pos.len() == 1 => Some(Item::Branch(read_block(&pos[0])?)),
        "cycle" => {
            if pos.len() != 2 || pos[0].kind() != SyntaxKind::Int {
                return None;
            }
            let mut arc = false;
            for (name, value) in &named {
                match (name.as_str(), value.full_text().as_str()) {
                    ("arc", "(:)") => arc = true,
                    _ => return None,
                }
            }
            Some(Item::Ring { faces: pos[0].leaf_text().parse().ok()?, arc, body: read_block(&pos[1])? })
        }
        link => {
            let kind = Kind(KINDS.iter().position(|(_, l)| *l == link)?);
            if !pos.is_empty() {
                return None;
            }
            let mut bond = Bond { kind, angle: None, length: None, from: None, to: None };
            for (name, value) in &named {
                let text = value.full_text().to_string();
                let deg = || text.strip_suffix("deg")?.parse::<f64>().ok();
                match name.as_str() {
                    "angle" => bond.angle = Some(Angle::Step(text.parse().ok()?)),
                    "absolute" => bond.angle = Some(Angle::Absolute(deg()?)),
                    "relative" => bond.angle = Some(Angle::Relative(deg()?)),
                    "atom-sep" => bond.length = Some(text.strip_suffix("em")?.parse::<f64>().ok()? / ATOM_SEP_EM),
                    "from" => bond.from = Some(text.parse::<u32>().ok()? + 1),
                    "to" => bond.to = Some(text.parse::<u32>().ok()? + 1),
                    _ => return None,
                }
            }
            Some(Item::Bond(bond))
        }
    }
}

/// Items as chemfig. A link at the previous one's angle (`relative: 0deg`)
/// is chemfig's default, so it's written without one.
fn write(items: &[Item], place: Place, out: &mut String) {
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Atom(atom) => out.push_str(atom),
            Item::Bond(bond) => {
                out.push_str(bond.kind.sign());
                let ring_default = place == Place::Ring || (place == Place::RingBranch && i == 0);
                let angle = match bond.angle {
                    Some(Angle::Relative(d)) if d == 0.0 && !ring_default => String::new(),
                    Some(Angle::Step(n)) => number(n),
                    Some(Angle::Absolute(d)) => format!(":{}", number(d)),
                    Some(Angle::Relative(d)) => format!("::{}", number(d)),
                    None => String::new(),
                };
                let mut fields = vec![
                    angle,
                    bond.length.map(number).unwrap_or_default(),
                    bond.from.map(|f| f.to_string()).unwrap_or_default(),
                    bond.to.map(|t| t.to_string()).unwrap_or_default(),
                ];
                while fields.last().is_some_and(String::is_empty) {
                    fields.pop();
                }
                if !fields.is_empty() {
                    out.push('[');
                    out.push_str(&fields.join(","));
                    out.push(']');
                }
            }
            Item::Branch(body) => {
                out.push('(');
                write(body, if place == Place::Ring { Place::RingBranch } else { Place::Branch }, out);
                out.push(')');
            }
            Item::Ring { faces, arc, body } => {
                out.push_str(if *arc { "**" } else { "*" });
                out.push_str(&faces.to_string());
                out.push('(');
                write(body, Place::Ring, out);
                out.push(')');
            }
        }
    }
}
