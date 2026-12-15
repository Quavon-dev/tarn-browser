// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Netscape bookmark interchange. Read only headings, lists and HTTP(S) links.
use crate::import::{Bookmark, Error, Parsed};
use store::{Id, Store};

pub fn toolbar(s: &str) -> bool {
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
pub fn read(path: &std::path::Path) -> Result<Parsed<Bookmark>, Error> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path).map_err(|_| Error::NotFound)?.take(32 * 1024 * 1024 + 1).read_to_string(&mut s).map_err(|_| Error::Format("HTML UTF-8"))?;
    parse(&s)
}
fn parse(mut s: &str) -> Result<Parsed<Bookmark>, Error> {
    let bad = Error::Format("bookmarks HTML");
    if s.len() > 32 * 1024 * 1024 {
        return Err(bad);
    }
    let mut stack = vec![(None, Vec::new())];
    let mut pending = None;
    let mut skipped = 0;
    let mut count = 0;
    let mut list = false;
    while let Some((_, rest)) = s.split_once('<') {
        let Some((tag, next)) = rest.split_once('>') else { return Err(bad) };
        s = next;
        let tag = tag.trim();
        let n = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let args = &tag[n..];
        let text = || decode(s.split_once('<').map_or(s, |x| x.0).trim());
        match tag[..n].to_ascii_lowercase().as_str() {
            "h3" => {
                let title = text();
                let bar = stack.len() <= 2 && (toolbar(&title) || attr(args, "personal_toolbar_folder").is_some_and(|v| v.eq_ignore_ascii_case("true")));
                pending = (!bar).then_some(title);
            }
            "dl" => {
                list = true;
                if stack.len() > 64 {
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
                count += 1;
                if count > 50000 {
                    return Err(bad);
                }
                let Some(url) =
                    attr(args, "href").map(decode).filter(|s| url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()))
                else {
                    skipped += 1;
                    continue;
                };
                stack.last_mut().unwrap().1.push(Bookmark::Url { title: text(), url });
            }
            _ => {}
        }
    }
    if !list || count == 0 || stack.len() != 1 {
        return Err(bad);
    }
    Ok(Parsed { items: stack.pop().unwrap().1, skipped })
}
pub fn move_many(db: &Store, profile: Id, ids: &[Id], dest: Option<Id>) -> Result<(), store::Error> {
    db.batch(|db| {
        let marks = db.bookmarks(profile)?;
        let selected = ids.iter().copied().collect::<std::collections::HashSet<_>>();
        if selected.len() != ids.len() || marks.iter().filter(|m| selected.contains(&m.id)).count() != ids.len() {
            return Err(store::Error::Invalid("bookmark"));
        }
        for id in ids {
            db.move_bookmark(*id, dest)?;
        }
        Ok(())
    })
}
pub fn delete_many(db: &Store, profile: Id, ids: &[Id]) -> Result<usize, store::Error> {
    db.batch(|db| {
        let marks = db.bookmarks(profile)?;
        let valid = marks.iter().map(|m| m.id).collect::<std::collections::HashSet<_>>();
        let mut deleted = 0;
        for id in ids {
            if valid.contains(id) {
                db.delete_bookmark(*id)?;
                deleted += 1;
            }
        }
        Ok(deleted)
    })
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
fn write_nodes(marks: &[store::Bookmark], parent: Option<Id>, depth: usize, out: &mut String, seen: &mut std::collections::HashSet<Id>) {
    if depth > 64 {
        return;
    }
    let indent = "    ".repeat(depth);
    for m in marks.iter().filter(|m| m.parent_id == parent) {
        if !seen.insert(m.id) {
            continue;
        }
        if let Some(url) = &m.url {
            out.push_str(&format!("{indent}<DT><A HREF=\"{}\">{}</A>\n", escape(url), escape(&m.title)));
        } else {
            out.push_str(&format!("{indent}<DT><H3>{}</H3>\n{indent}<DL><p>\n", escape(&m.title)));
            write_nodes(marks, Some(m.id), depth + 1, out, seen);
            out.push_str(&format!("{indent}</DL><p>\n"));
        }
    }
}
pub fn export_html(marks: &[store::Bookmark]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n    <DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">Barra de favoritos</H3>\n    <DL><p>\n",
    );
    let mut seen = std::collections::HashSet::new();
    write_nodes(marks, None, 2, &mut out, &mut seen);
    out.push_str("    </DL><p>\n</DL><p>\n");
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_toolbar_and_moves_multiple() {
        let p=parse(r#"<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Minha barra</H3><DL><DT><A HREF="https://a.test/?x=1&amp;y=2">A &amp; B</A><dt><a href='https://b.test/'>B</a><dt><H3>Grupo</H3><DL><a href="https://c.test/">C</a></DL></DL><A HREF="javascript:x">X</A></DL>"#).unwrap();
        let db = Store::open_in_memory().unwrap();
        let id = db.create_profile("P", "uuid", false).unwrap().id;
        assert_eq!(crate::import::import_bar(&db, id, &p).unwrap().imported, 3);
        assert_eq!(crate::import::import_bar(&db, id, &p).unwrap().imported, 0);
        let m = db.bookmarks(id).unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!(m[0].title, "A & B");
        assert_eq!(m[0].url.as_deref(), Some("https://a.test/?x=1&y=2"));
        assert!(move_many(&db, id, &[m[0].id, m[2].id], Some(m[2].id)).is_err());
        assert_eq!(db.bookmarks(id).unwrap()[0].parent_id, None);
        move_many(&db, id, &[m[0].id, m[1].id], Some(m[2].id)).unwrap();
        assert_eq!(db.bookmarks(id).unwrap().iter().filter(|m| m.parent_id.is_none()).count(), 1);
        let html = export_html(&db.bookmarks(id).unwrap());
        let reparsed = parse(&html).unwrap();
        assert_eq!(reparsed.items.len(), 1);
        assert_eq!(delete_many(&db, id, &[m[0].id, m[1].id]).unwrap(), 2);
        assert_eq!(db.bookmarks(id).unwrap().len(), 2);
        assert!(parse("<DL><A HREF='https://a.test'>bad").is_err());
    }
}
