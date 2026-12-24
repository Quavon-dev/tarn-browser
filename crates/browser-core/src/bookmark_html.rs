// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Netscape bookmark interchange. Read only headings, lists and HTTP(S) links.
use std::collections::{HashMap, HashSet};

use store::Id;

use crate::import::{Bookmark, Error, Parsed};

const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_ITEMS: usize = 50_000;
const MAX_URL: usize = 8 * 1024;
const MAX_LISTS: usize = 64;
/// Export wraps the user's folders in two lists, which the reader counts too.
const MAX_EXPORT_DEPTH: usize = MAX_LISTS - 2;

pub(crate) fn toolbar(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "barra de favoritos"
            | "barra dos favoritos"
            | "barra de marcadores"
            | "bookmarks bar"
            | "bookmarks toolbar"
            | "favorites bar"
            | "barra de ferramentas de favoritos"
            | "barra de herramientas de marcadores"
            | "barre de favoris"
            | "lesezeichenleiste"
            | "barra dei preferiti"
            | "bookmarksbar"
    )
}

fn decode(s: &str) -> String {
    let mut out = String::new();
    for (i, t) in s.split('&').enumerate() {
        if i == 0 {
            out.push_str(t);
            continue;
        }
        if let Some((name, tail)) = t.split_once(';') {
            let ch = match name {
                "amp" | "AMP" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name
                    .strip_prefix('#')
                    .and_then(|n| if let Some(h) = n.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok() } else { n.parse().ok() })
                    .and_then(char::from_u32),
            };
            if let Some(ch) = ch {
                out.push(ch);
                out.push_str(tail);
                continue;
            }
        }
        out.push('&');
        out.push_str(t);
    }
    out
}

fn attr<'a>(mut s: &'a str, key: &str) -> Option<&'a str> {
    while !s.trim().is_empty() {
        s = s.trim_start();
        let n = s.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(s.len());
        let name = &s[..n];
        s = s[n..].trim_start();
        let Some(v) = s.strip_prefix('=') else { continue };
        s = v.trim_start();
        let value;
        if let Some(q @ ('\'' | '"')) = s.chars().next() {
            s = &s[1..];
            let end = s.find(q)?;
            value = &s[..end];
            s = &s[end + 1..];
        } else {
            let end = s.find(char::is_whitespace).unwrap_or(s.len());
            value = &s[..end];
            s = &s[end..];
        }
        if name.eq_ignore_ascii_case(key) {
            return Some(value);
        }
    }
    None
}

/// The `>` that closes a tag, skipping those inside a quoted attribute value.
fn tag_end(s: &str) -> Option<usize> {
    let (mut quote, mut value) = (None, false);
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '>' => return Some(i),
                '"' | '\'' if value => (quote, value) = (Some(c), false),
                '=' => value = true,
                c if c.is_whitespace() => {}
                _ => value = false,
            },
        }
    }
    None
}

pub fn read(path: &std::path::Path) -> Result<Parsed<Bookmark>, Error> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path).map_err(|_| Error::NotFound)?.take(MAX_FILE as u64 + 1).read_to_string(&mut s).map_err(|_| Error::Format("HTML UTF-8"))?;
    parse(&s)
}

pub fn parse(mut s: &str) -> Result<Parsed<Bookmark>, Error> {
    let bad = Error::Format("bookmarks HTML");
    if s.len() > MAX_FILE {
        return Err(bad);
    }
    let mut stack = vec![(None, Vec::new())];
    let mut pending = None;
    let mut skipped = 0;
    let mut count = 0;
    let mut list = false;
    while let Some((_, rest)) = s.split_once('<') {
        if let Some(comment) = rest.strip_prefix("!--") {
            let Some((_, next)) = comment.split_once("-->") else { return Err(bad) };
            s = next;
            continue;
        }
        let Some(end) = tag_end(rest) else { return Err(bad) };
        s = &rest[end + 1..];
        let tag = rest[..end].trim();
        let n = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let args = &tag[n..];
        let text = || decode(s.split_once('<').map_or(s, |x| x.0).trim());
        let name = tag[..n].to_ascii_lowercase();
        if matches!(name.as_str(), "h3" | "a") {
            count += 1;
            if count > MAX_ITEMS {
                return Err(bad);
            }
        }
        match name.as_str() {
            "h3" => {
                let title = text();
                let bar = stack.len() <= 2 && (toolbar(&title) || attr(args, "personal_toolbar_folder").is_some_and(|v| v.eq_ignore_ascii_case("true")));
                pending = (!bar).then_some(title);
            }
            "dl" => {
                list = true;
                if stack.len() > MAX_LISTS {
                    return Err(bad);
                }
                stack.push((pending.take(), vec![]));
            }
            "/dl" if stack.len() > 1 => {
                let (name, children) = stack.pop().unwrap();
                let parent = &mut stack.last_mut().unwrap().1;
                if let Some(title) = name {
                    parent.push(Bookmark::Folder { title, children });
                } else {
                    parent.extend(children);
                }
            }
            "a" => {
                let Some(url) = attr(args, "href")
                    .map(decode)
                    .filter(|s| s.len() <= MAX_URL && url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()))
                else {
                    skipped += 1;
                    continue;
                };
                stack.last_mut().unwrap().1.push(Bookmark::Url { title: text(), url });
            }
            _ => {}
        }
    }
    if !list || stack.len() != 1 {
        return Err(bad);
    }
    Ok(Parsed { items: stack.pop().unwrap().1, skipped })
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

type Children<'a> = HashMap<Option<Id>, Vec<&'a store::Bookmark>>;

fn write_nodes(children: &Children, parent: Option<Id>, depth: usize, out: &mut String, seen: &mut HashSet<Id>) -> Option<()> {
    let indent = "    ".repeat(depth + 2);
    for m in children.get(&parent).into_iter().flatten() {
        if !seen.insert(m.id) {
            continue;
        }
        if let Some(url) = &m.url {
            out.push_str(&format!("{indent}<DT><A HREF=\"{}\">{}</A>\n", escape(url), escape(&m.title)));
        } else {
            if depth >= MAX_EXPORT_DEPTH {
                return None;
            }
            out.push_str(&format!("{indent}<DT><H3>{}</H3>\n{indent}<DL><p>\n", escape(&m.title)));
            write_nodes(children, Some(m.id), depth + 1, out, seen)?;
            out.push_str(&format!("{indent}</DL><p>\n"));
        }
    }
    Some(())
}

/// `None` when a folder is nested deeper than the reader accepts, so no file is ever cut short.
pub fn export_html(marks: &[store::Bookmark]) -> Option<String> {
    let mut children = Children::new();
    for m in marks {
        children.entry(m.parent_id).or_default().push(m);
    }
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n    <DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">Bookmarks bar</H3>\n    <DL><p>\n",
    );
    write_nodes(&children, None, 0, &mut out, &mut HashSet::new())?;
    out.push_str("    </DL><p>\n</DL><p>\n");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::Store;

    fn urls(parsed: &Parsed<Bookmark>) -> Vec<&str> {
        parsed.items.iter().filter_map(|i| if let Bookmark::Url { url, .. } = i { Some(url.as_str()) } else { None }).collect()
    }

    #[test]
    fn imports_toolbar_and_exports_what_it_reads() {
        let p=parse(r#"<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Minha barra</H3><DL><DT><A HREF="https://a.test/?x=1&amp;y=2">A &amp; B</A><dt><a href='https://b.test/'>B</a><dt><H3>Grupo</H3><DL><a href="https://c.test/">C</a></DL></DL><A HREF="javascript:x">X</A></DL>"#).unwrap();
        let db = Store::open_in_memory().unwrap();
        let id = db.create_profile("P", "uuid", false).unwrap().id;
        assert_eq!(crate::import::import_bar(&db, id, &p).unwrap().imported, 3);
        assert_eq!(crate::import::import_bar(&db, id, &p).unwrap().imported, 0);
        let m = db.bookmarks(id).unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!(m[0].title, "A & B");
        assert_eq!(m[0].url.as_deref(), Some("https://a.test/?x=1&y=2"));
        let reparsed = parse(&export_html(&m).unwrap()).unwrap();
        assert_eq!(reparsed.items.len(), 3);
        assert!(parse("<DL><A HREF='https://a.test'>bad").is_err());
    }

    #[test]
    fn comments_are_skipped_and_quoted_brackets_kept() {
        let p = parse(
            r#"<DL><!-- a > <A HREF="https://hidden.test/">H</A> </DL> --><A HREF="https://a.test/?x=>">A</A><A TITLE=it's HREF=https://b.test/>B</A></DL>"#,
        )
        .unwrap();
        assert_eq!(urls(&p), ["https://a.test/?x=>", "https://b.test/"]);
        assert!(parse("<DL><!-- never closed </DL>").is_err());
    }

    #[test]
    fn folders_alone_import_and_limits_hold() {
        let p = parse("<DL><DT><H3>Empty</H3><DL></DL></DL>").unwrap();
        assert_eq!(p.items, [Bookmark::Folder { title: "Empty".into(), children: vec![] }]);
        assert!(parse("<H1>not a list</H1>").is_err());
        let long = format!("<DL><A HREF=\"https://a.test/{}\">A</A></DL>", "x".repeat(MAX_URL));
        assert_eq!(parse(&long).unwrap().skipped, 1);
        assert!(parse(&format!("<DL>{}</DL>", "<H3>f</H3>".repeat(MAX_ITEMS + 1))).is_err());
    }

    #[test]
    fn export_refuses_what_it_could_not_read_back() {
        let db = Store::open_in_memory().unwrap();
        let p = db.create_profile("P", "uuid", false).unwrap().id;
        let mut parent = None;
        for _ in 0..MAX_EXPORT_DEPTH {
            parent = Some(db.add_bookmark(p, parent, None, "F", 0).unwrap().id);
        }
        db.add_bookmark(p, parent, Some("https://deep.test/"), "D", 0).unwrap();
        let html = export_html(&db.bookmarks(p).unwrap()).unwrap();
        assert!(html.contains("https://deep.test/"));
        assert!(parse(&html).is_ok());
        db.add_bookmark(p, parent, None, "F", 0).unwrap();
        assert_eq!(export_html(&db.bookmarks(p).unwrap()), None);
    }
}
