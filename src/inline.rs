//! Markdown's inline marks, read from a paragraph's text: `**strong**`,
//! `*emphasis*` (or `_emphasis_`), `***both***`, and `[links](url)`.
//!
//! The marks stay in the text as typed; nothing about them is stored
//! anywhere else. Reading them gives the stretches to set bold or italic,
//! the link text, and the marker characters themselves, which the host
//! draws faintly (and plainly while the caret is in their span), so the
//! text is set the same wherever the caret is.
//!
//! The rules are CommonMark's, cut down to what a paragraph of prose needs:
//!
//! - A run of `*` or `_` opens when it's followed by something other than
//!   a space (and, if that's punctuation, it comes after a space,
//!   punctuation or the start), and closes the other way round. `_` inside
//!   a word does neither, so `snake_case_name` stays as it is.
//! - A closer pairs with the nearest opener of the same character: two
//!   from each makes strong, one makes emphasis; `***` makes both.
//! - `` `code` `` is left alone, marks and all.
//! - `\*` is a star, not a mark.
//! - `[text](url)`: the url has no spaces and no line end. The text may
//!   have marks of its own; marks don't pair across a link's edge.
//! - `^super^` and `~sub~`, as Pandoc writes them: a script holds no
//!   spaces (`\ ` isn't one here) and isn't empty, and `~~` is neither.
use std::ops::Range;

/// What a stretch of a paragraph is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    Strong,
    Emphasis,
    Link,
    Superscript,
    Subscript,
}

/// Where a stretch sits against the line: on it, or set smaller above or
/// below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Script {
    #[default]
    Base,
    Super,
    Sub,
}

/// One marked stretch: its whole range, markers included, and the
/// markers' ranges. A link also has its url's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub mark: Mark,
    pub range: Range<usize>,
    pub markers: Vec<Range<usize>>,
    pub url: Option<Range<usize>>,
}

/// The face a stretch is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Face {
    #[default]
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

/// A stretch of a paragraph and how it's set: runs follow each other and
/// cover the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Styled {
    pub len: usize,
    pub face: Face,
    /// Marker characters (`**`, `[`, `](url)`): set faintly.
    pub marker: bool,
    /// Link text.
    pub link: bool,
    /// Superscript or subscript.
    pub script: Script,
}

/// The marked stretches of `text` (one paragraph: no line ends), in the
/// order they start.
pub fn spans(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    // Code: left alone.
    let code = code_spans(bytes);
    let in_code = |i: usize| code.iter().any(|r| r.contains(&i));
    // Escaped characters.
    let mut escaped = vec![false; bytes.len()];
    for i in escapes_in(bytes, &code) {
        escaped[i + 1] = true;
    }
    let plain = |i: usize| !escaped[i] && !in_code(i);

    let mut out = Vec::new();
    // Links first: their brackets and urls are no one else's.
    let mut links: Vec<(Range<usize>, Range<usize>, Range<usize>)> = Vec::new(); // whole, text, url
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' && plain(i)
            && let Some(link) = link_at(bytes, i, &plain)
        {
            i = link.0.end;
            links.push(link);
            continue;
        }
        i += 1;
    }
    for (whole, inner, url) in &links {
        out.push(Span {
            mark: Mark::Link,
            range: whole.clone(),
            markers: vec![whole.start..inner.start, inner.end..whole.end],
            url: Some(url.clone()),
        });
    }
    // Which link's text a byte is in (marks pair only within one), and
    // whether it's a link's own syntax.
    let container = |i: usize| links.iter().position(|(_, t, _)| t.contains(&i)).map_or(0, |k| k + 1);
    let syntax = |i: usize| links.iter().any(|(w, t, _)| w.contains(&i) && !t.contains(&i));

    // Superscripts and subscripts: a `^` or `~` to the next of the same,
    // with no space between (a no-break space, U+00A0, is no space: as in
    // Pandoc, it is how a citation writes `^1,\u{a0}p.\u{a0}24^`), inside one
    // link's text or none.
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let lone = |k: usize| {
            (k == 0 || bytes[k - 1] != c || !plain(k - 1)) && (k + 1 >= bytes.len() || bytes[k + 1] != c)
        };
        if (c == b'^' || c == b'~') && plain(i) && !syntax(i) && lone(i) {
            let mut j = i + 1;
            while j < bytes.len() && !(bytes[j] == c && plain(j)) && !bytes[j].is_ascii_whitespace()
                && container(j) == container(i) && !syntax(j)
            {
                j += 1;
            }
            if j < bytes.len() && j > i + 1 && bytes[j] == c && plain(j) && lone(j) && container(j) == container(i)
                && !text[i + 1..j].chars().any(|c| c.is_whitespace() && c != '\u{a0}')
            {
                out.push(Span {
                    mark: if c == b'^' { Mark::Superscript } else { Mark::Subscript },
                    range: i..j + 1,
                    markers: vec![i..i + 1, j..j + 1],
                    url: None,
                });
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }

    // Runs of * and _.
    struct Run {
        ch: u8,
        /// What's left of it at each end, as pairs take from it.
        left: Range<usize>,
        open: bool,
        close: bool,
        container: usize,
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if (c == b'*' || c == b'_') && plain(i) && !syntax(i) {
            let mut j = i;
            while j < bytes.len() && bytes[j] == c && plain(j) {
                j += 1;
            }
            let before = text[..i].chars().next_back();
            let after = text[j..].chars().next();
            let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let punct = |c: Option<char>| c.is_some_and(|c| c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_whitespace()));
            let left_flanking = !space(after) && (!punct(after) || space(before) || punct(before));
            let right_flanking = !space(before) && (!punct(before) || space(after) || punct(after));
            let (open, close) = if c == b'*' {
                (left_flanking, right_flanking)
            } else {
                (
                    left_flanking && (!right_flanking || punct(before)),
                    right_flanking && (!left_flanking || punct(after)),
                )
            };
            runs.push(Run { ch: c, left: i..j, open, close, container: container(i) });
            i = j;
        } else {
            i += 1;
        }
    }
    // Pair closers with openers, nearest first.
    let mut stack: Vec<usize> = Vec::new();
    for k in 0..runs.len() {
        if runs[k].close {
            while !runs[k].left.is_empty() {
                let Some(pos) = stack.iter().rposition(|&o| {
                    runs[o].ch == runs[k].ch && runs[o].container == runs[k].container && !runs[o].left.is_empty()
                }) else {
                    break;
                };
                let o = stack[pos];
                let n = if runs[o].left.len() >= 2 && runs[k].left.len() >= 2 { 2 } else { 1 };
                let open_end = runs[o].left.end;
                let close_start = runs[k].left.start;
                out.push(Span {
                    mark: if n == 2 { Mark::Strong } else { Mark::Emphasis },
                    range: open_end - n..close_start + n,
                    markers: vec![open_end - n..open_end, close_start..close_start + n],
                    url: None,
                });
                runs[o].left.end -= n;
                runs[k].left.start += n;
                // Openers inside this pair can't pair any more.
                stack.truncate(pos + 1);
                if runs[o].left.is_empty() {
                    stack.pop();
                }
            }
        }
        if runs[k].open && !runs[k].left.is_empty() {
            stack.push(k);
        }
    }
    out.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
    out
}

/// Where `text`'s escaping backslashes are: each a `\\` before ASCII
/// punctuation, outside code, whose character is then taken as it is.
pub fn escapes(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    escapes_in(bytes, &code_spans(bytes))
}

fn escapes_in(bytes: &[u8], code: &[Range<usize>]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && !code.iter().any(|r| r.contains(&i)) && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_punctuation()
        {
            out.push(i);
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// `text` as runs set in one way each, from its `spans`.
pub fn styled(text: &str, spans: &[Span]) -> Vec<Styled> {
    styled_with(text, spans, &[])
}

/// As `styled`, with the escaping backslashes taken as markers too: for
/// print, where markers aren't set, so `\\[?\\]` prints `[?]`.
pub fn styled_escapes_hidden(text: &str, spans: &[Span]) -> Vec<Styled> {
    styled_with(text, spans, &escapes(text))
}

fn styled_with(text: &str, spans: &[Span], escapes: &[usize]) -> Vec<Styled> {
    let n = text.len();
    let mut bold = vec![false; n];
    let mut italic = vec![false; n];
    let mut marker = vec![false; n];
    for &i in escapes {
        marker[i] = true;
    }
    let mut link = vec![false; n];
    let mut script = vec![Script::Base; n];
    for s in spans {
        let inner = s.markers.first().map_or(s.range.start, |m| m.end)..s.markers.last().map_or(s.range.end, |m| m.start);
        for i in inner.clone() {
            match s.mark {
                Mark::Strong => bold[i] = true,
                Mark::Emphasis => italic[i] = true,
                Mark::Link => link[i] = true,
                Mark::Superscript => script[i] = Script::Super,
                Mark::Subscript => script[i] = Script::Sub,
            }
        }
        for m in &s.markers {
            for flag in &mut marker[m.clone()] {
                *flag = true;
            }
        }
    }
    let mut out: Vec<Styled> = Vec::new();
    for i in 0..n {
        let face = match (bold[i] && !marker[i], italic[i] && !marker[i]) {
            (true, true) => Face::BoldItalic,
            (true, false) => Face::Bold,
            (false, true) => Face::Italic,
            _ => Face::Regular,
        };
        let here = Styled {
            len: 1,
            face,
            marker: marker[i],
            link: link[i] && !marker[i],
            script: if marker[i] { Script::Base } else { script[i] },
        };
        match out.last_mut() {
            Some(last) if (last.face, last.marker, last.link, last.script) == (here.face, here.marker, here.link, here.script) => {
                last.len += 1
            }
            _ => out.push(here),
        }
    }
    if out.is_empty() {
        out.push(Styled { len: 0, face: Face::Regular, marker: false, link: false, script: Script::Base });
    }
    out
}

/// Code spans: a run of backticks to the next run of the same length.
fn code_spans(bytes: &[u8]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b'`' {
                j += 1;
            }
            let n = j - i;
            let mut k = j;
            let mut found = None;
            while k < bytes.len() {
                if bytes[k] == b'`' {
                    let mut m = k;
                    while m < bytes.len() && bytes[m] == b'`' {
                        m += 1;
                    }
                    if m - k == n {
                        found = Some(m);
                        break;
                    }
                    k = m;
                } else {
                    k += 1;
                }
            }
            match found {
                Some(end) => {
                    out.push(i..end);
                    i = end;
                }
                None => i = j,
            }
        } else {
            i += 1;
        }
    }
    out
}

/// A link opening at `at` (a `[`): its whole range, its text's, its url's.
fn link_at(bytes: &[u8], at: usize, plain: &dyn Fn(usize) -> bool) -> Option<(Range<usize>, Range<usize>, Range<usize>)> {
    let mut depth = 0;
    let mut close = None;
    for (i, &b) in bytes.iter().enumerate().skip(at) {
        if !plain(i) {
            continue;
        }
        match b {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let url_start = close + 2;
    let mut end = url_start;
    while end < bytes.len() && bytes[end] != b')' {
        if bytes[end].is_ascii_whitespace() {
            return None;
        }
        end += 1;
    }
    if end >= bytes.len() || end == url_start {
        return None;
    }
    Some((at..end + 1, at + 1..close, url_start..end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each span as its mark and the text it covers, markers and all.
    fn read(text: &str) -> Vec<(Mark, &str)> {
        spans(text).into_iter().map(|s| (s.mark, &text[s.range])).collect()
    }

    #[test]
    fn strong_emphasis_and_both() {
        assert_eq!(read("a **bold** b"), vec![(Mark::Strong, "**bold**")]);
        assert_eq!(read("a *it* b _too_"), vec![(Mark::Emphasis, "*it*"), (Mark::Emphasis, "_too_")]);
        let both = read("***both***");
        assert!(both.contains(&(Mark::Strong, "**both**")) && both.contains(&(Mark::Emphasis, "***both***")), "{both:?}");
        assert_eq!(read("**bold *and it* too**"), vec![(Mark::Strong, "**bold *and it* too**"), (Mark::Emphasis, "*and it*")]);
    }

    #[test]
    fn what_isnt_a_mark() {
        assert!(read("snake_case_name").is_empty(), "underscores inside a word");
        assert!(read("2 * 3 * 4").is_empty(), "stars with spaces both sides");
        assert!(read("a ** b").is_empty());
        assert!(read(r"\*not\*").is_empty(), "escaped");
        assert!(read("`*code*`").is_empty(), "in code");
        assert!(read("**unclosed").is_empty());
        assert_eq!(read("x*y*z"), vec![(Mark::Emphasis, "*y*")], "stars inside a word do pair");
    }

    #[test]
    fn links() {
        let text = "see [the *paper*](https://ex.org/a_b) now";
        let s = spans(text);
        let link = s.iter().find(|s| s.mark == Mark::Link).unwrap();
        assert_eq!(&text[link.range.clone()], "[the *paper*](https://ex.org/a_b)");
        assert_eq!(&text[link.url.clone().unwrap()], "https://ex.org/a_b");
        assert_eq!(link.markers.iter().map(|m| &text[m.clone()]).collect::<Vec<_>>(), vec!["[", "](https://ex.org/a_b)"]);
        assert!(s.iter().any(|s| s.mark == Mark::Emphasis && &text[s.range.clone()] == "*paper*"));
        assert!(read("[no url]").is_empty());
        assert!(read("[spaced](a b)").is_empty());
        // Marks don't pair across a link's edge.
        assert!(!read("*a [b* c](u)").iter().any(|s| s.0 == Mark::Emphasis));
    }

    #[test]
    fn runs_cover_the_text() {
        let text = "a **b** [c](u) *d*";
        let runs = styled(text, &spans(text));
        assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), text.len());
        let at = |i: usize| {
            let mut n = 0;
            runs.iter().find(|r| { n += r.len; i < n }).copied().unwrap()
        };
        assert_eq!((at(2).marker, at(4).face), (true, Face::Bold), "the stars are markers, b is bold");
        assert!(at(9).link && !at(8).marker == false, "c is link text after its [");
        assert_eq!(at(16).face, Face::Italic);
        assert_eq!(at(0).face, Face::Regular);
        assert_eq!(styled("", &[]).len(), 1, "an empty paragraph has one empty run");
    }

    #[test]
    fn escaping_backslashes_are_markers_for_print() {
        let t = r"a \[?\] and `\*` and \\";
        assert_eq!(escapes(t), vec![2, 5, 21]);
        let st = styled_escapes_hidden(t, &spans(t));
        let mut at = 0;
        let mut hidden = Vec::new();
        for r in &st {
            if r.marker {
                hidden.extend(at..at + r.len);
            }
            at += r.len;
        }
        assert_eq!(hidden, vec![2, 5, 21], "the escapes, not code's backslash nor the escaped one");
        assert!(styled(t, &spans(t)).iter().all(|r| !r.marker), "the editor's runs are as they were");
    }

    #[test]
    fn superscripts_and_subscripts() {
        let marks = |t: &str| spans(t).into_iter().map(|s| (s.mark, t[s.range].to_string())).collect::<Vec<_>>();
        assert_eq!(marks("x^2^ and H~2~O"), vec![
            (Mark::Superscript, "^2^".to_string()),
            (Mark::Subscript, "~2~".to_string()),
        ]);
        // A citation's numbers, marked inside.
        assert_eq!(marks("as shown^*1,3*^."), vec![
            (Mark::Superscript, "^*1,3*^".to_string()),
            (Mark::Emphasis, "*1,3*".to_string()),
        ]);
        // A locator, its spaces no-break ones.
        assert_eq!(marks("as shown^1,\u{a0}p.\u{a0}24^."), vec![
            (Mark::Superscript, "^1,\u{a0}p.\u{a0}24^".to_string()),
        ]);
        // Spaces, empty scripts, strikethrough's ~~, escapes and code are none.
        for t in ["a^b c^", "a^^", "~~struck~~", "a\\^b^", "`x^2^`", "2 ^ 3 ^ 4"] {
            assert!(marks(t).iter().all(|(m, _)| *m != Mark::Superscript && *m != Mark::Subscript), "{t}");
        }
        let st = styled("x^2^", &spans("x^2^"));
        assert_eq!(st.iter().map(|r| (r.len, r.marker, r.script)).collect::<Vec<_>>(),
            vec![(1, false, Script::Base), (1, true, Script::Base), (1, false, Script::Super), (1, true, Script::Base)]);
    }
}
