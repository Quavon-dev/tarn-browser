// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The colours of a page's source: which parts of a line are tags, attributes, values and comments.
//! It follows the text only as far as that needs, and never fails on broken markup.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Text,
    Tag,
    Attribute,
    Value,
    Comment,
}

/// What the text between a tag and its closing one is, where that is no markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raw {
    Script,
    Style,
}

/// Where a line begins, which the lines before it decide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place(At);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum At {
    #[default]
    Text,
    Comment,
    Declaration,
    Raw(Raw),
    Tag(Option<Raw>),
    Equals(Option<Raw>),
    Quoted(Option<Raw>, char),
}

/// The parts of `line`, which begins at `place`, in order and without a gap; `place` is then where
/// the next line begins.
pub fn parts(line: &str, place: &mut Place) -> Vec<(Range<usize>, Part)> {
    let mut out: Vec<(Range<usize>, Part)> = Vec::new();
    let mut at = 0;
    while at < line.len() {
        let (len, part) = step(&line[at..], &mut place.0);
        match out.last_mut() {
            Some((range, last)) if *last == part => range.end += len,
            _ => out.push((at..at + len, part)),
        }
        at += len;
    }
    out
}

/// How far `rest`, which is not empty, goes on as one part.
fn step(rest: &str, at: &mut At) -> (usize, Part) {
    let first = rest.chars().next().map_or(1, char::len_utf8);
    let until = |end: &str| rest.find(end).map(|i| i + end.len());
    let run = |stop: fn(char) -> bool| rest.find(stop).unwrap_or(rest.len()).max(first);
    match *at {
        At::Text => text(rest, first, at),
        At::Comment => match until("-->") {
            Some(end) => {
                *at = At::Text;
                (end, Part::Comment)
            }
            None => (rest.len(), Part::Comment),
        },
        At::Declaration => match until(">") {
            Some(end) => {
                *at = At::Text;
                (end, Part::Tag)
            }
            None => (rest.len(), Part::Tag),
        },
        At::Raw(raw) => match closing(rest, raw) {
            Some(0) => text(rest, first, at),
            Some(end) => (end, Part::Text),
            None => (rest.len(), Part::Text),
        },
        At::Tag(raw) => match rest.as_bytes()[0] {
            b'>' => {
                *at = raw.map_or(At::Text, At::Raw);
                (1, Part::Tag)
            }
            b'/' => (1, Part::Tag),
            b'=' => {
                *at = At::Equals(raw);
                (1, Part::Text)
            }
            b if b.is_ascii_whitespace() => (run(|c| !c.is_ascii_whitespace()), Part::Text),
            _ => (run(|c| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/')), Part::Attribute),
        },
        At::Equals(raw) => match rest.as_bytes()[0] {
            b if b.is_ascii_whitespace() => (run(|c| !c.is_ascii_whitespace()), Part::Text),
            quote @ (b'"' | b'\'') => {
                *at = At::Quoted(raw, char::from(quote));
                (1, Part::Value)
            }
            b'>' => {
                *at = At::Tag(raw);
                step(rest, at)
            }
            _ => {
                *at = At::Tag(raw);
                (run(|c| c.is_ascii_whitespace() || c == '>'), Part::Value)
            }
        },
        At::Quoted(raw, quote) => match rest.find(quote) {
            Some(end) => {
                *at = At::Tag(raw);
                (end + 1, Part::Value)
            }
            None => (rest.len(), Part::Value),
        },
    }
}

fn text(rest: &str, first: usize, at: &mut At) -> (usize, Part) {
    if rest.starts_with("<!--") {
        *at = At::Comment;
        return (4, Part::Comment);
    }
    if rest.starts_with("<!") || rest.starts_with("<?") {
        *at = At::Declaration;
        return (2, Part::Tag);
    }
    let closes = rest.starts_with("</");
    let name = &rest[(if closes { 2 } else { first }).min(rest.len())..];
    if rest.starts_with('<') && name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let len = name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/')).unwrap_or(name.len());
        let raw = match &name[..len] {
            _ if closes => None,
            n if n.eq_ignore_ascii_case("script") => Some(Raw::Script),
            n if n.eq_ignore_ascii_case("style") => Some(Raw::Style),
            _ => None,
        };
        *at = At::Tag(raw);
        return (rest.len() - name.len() + len, Part::Tag);
    }
    (rest[first..].find('<').map_or(rest.len(), |i| i + first), Part::Text)
}

/// Where the tag that ends `raw` begins.
fn closing(rest: &str, raw: Raw) -> Option<usize> {
    let end: &[u8] = match raw {
        Raw::Script => b"</script",
        Raw::Style => b"</style",
    };
    rest.as_bytes().windows(end.len()).position(|w| w.eq_ignore_ascii_case(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each part with its letter, over several lines.
    fn shown(lines: &[&str]) -> Vec<String> {
        let mut place = Place::default();
        let letter = |part: Part| match part {
            Part::Text => 'x',
            Part::Tag => 't',
            Part::Attribute => 'a',
            Part::Value => 'v',
            Part::Comment => 'c',
        };
        lines.iter().map(|line| parts(line, &mut place).into_iter().map(|(r, part)| format!("{}[{}]", letter(part), &line[r])).collect()).collect()
    }

    #[test]
    fn tags_attributes_and_values_have_a_part_each() {
        assert_eq!(shown(&["<!doctype html>"]), ["t[<!doctype html>]"]);
        assert_eq!(shown(&[r#"<a href="/x" hidden>Go</a>"#]), [r#"t[<a]x[ ]a[href]x[=]v["/x"]x[ ]a[hidden]t[>]x[Go]t[</a>]"#]);
        assert_eq!(shown(&["<img src=a.png alt = 'it''>"]), ["t[<img]x[ ]a[src]x[=]v[a.png]x[ ]a[alt]x[ = ]v['it']a[']t[>]"]);
        assert_eq!(shown(&["<br/>1 < 2 & <3"]), ["t[<br/>]x[1 < 2 & <3]"]);
        assert_eq!(shown(&["<a b=>é<"]), ["t[<a]x[ ]a[b]x[=]t[>]x[é<]"]);
    }

    #[test]
    fn a_comment_a_value_and_a_tag_go_on_over_lines() {
        assert_eq!(shown(&["a<!-- <b>", "", "--><p"]), ["x[a]c[<!-- <b>]", "", "c[-->]t[<p]"]);
        assert_eq!(shown(&["<p", "class='a", "b'>c"]), ["t[<p]", "a[class]x[=]v['a]", "v[b']t[>]x[c]"]);
    }

    #[test]
    fn a_script_is_no_markup_until_it_ends() {
        assert_eq!(shown(&["<Script>if (a<b) '<p>'", "</SCRIPT><b>"]), ["t[<Script>]x[if (a<b) '<p>']", "t[</SCRIPT><b>]"]);
        assert_eq!(shown(&["<style>a>b{}</style>"]), ["t[<style>]x[a>b{}]t[</style>]"]);
    }

    #[test]
    fn the_parts_of_any_line_leave_no_gap() {
        for line in ["<", "</", "<!", "<a =", "<é>", "<a é=é>é", "'\"<a '\"=\"", "<a/ /b//>", "\u{FFFD}<x\u{FFFD}=\u{FFFD}>"] {
            for from in [At::Text, At::Comment, At::Declaration, At::Raw(Raw::Style), At::Tag(None), At::Equals(None), At::Quoted(None, '"')] {
                let mut at = 0;
                for (range, _) in parts(line, &mut Place(from)) {
                    assert!(range.start == at && range.end > at && line.is_char_boundary(range.end), "{line} {from:?}");
                    at = range.end;
                }
                assert_eq!(at, line.len(), "{line} {from:?}");
            }
        }
    }
}
