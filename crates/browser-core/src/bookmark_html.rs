// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bookmark files: the Netscape HTML every browser writes and reads. A file is untrusted (threat
//! model S27): only its folders, titles and web addresses are read, each within a limit.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::Path;

use import::{Bookmark, Error, MAX_BOOKMARKS_FILE, MAX_DEPTH, MAX_ITEMS, Outcome, Parsed, read_capped, title, web_url};
use store::Id;
use url::Url;

use crate::import::{Refused, import_bookmarks};
use crate::shield_card::{escape, thousands};
use crate::sync::fill_and_rename;
use crate::{Core, WebsiteData};

pub const EXTENSIONS: [&str; 2] = ["html", "htm"];
pub const EXPORT_NAME: &str = "Tarn Bookmarks.html";
pub const NONE_TO_EXPORT: &str = "There are no bookmarks to export";
const SOURCE: &str = "Bookmark File";
const TOO_LARGE: &str = "bookmark file too large";
/// Bytes kept of a title before its entities are decoded, more than the longest title needs.
const MAX_RAW_TITLE: usize = 16 * 1024;

/// Reads a bookmark file. Blocks on disk, so it runs off the main thread.
pub fn read(path: &Path) -> import::Result<Parsed<Bookmark>> {
    Ok(parse(&read_capped(path, MAX_BOOKMARKS_FILE, TOO_LARGE)?))
}

pub fn parse(data: &[u8]) -> Parsed<Bookmark> {
    let text = decoded(data);
    let mut tree = Tree { levels: vec![Level::default()], ..Tree::default() };
    let mut rest = &*text;
    while let Some((words, after)) = rest.split_once('<') {
        tree.words(words);
        rest = after;
        if rest.starts_with("!--") {
            // `<!-->` is a whole comment, so its end is looked for from its first dash.
            rest = rest[1..].split_once("-->").map_or("", |(_, after)| after);
        } else if rest.starts_with(['!', '?']) {
            rest = rest.split_once('>').map_or("", |(_, after)| after);
        } else if rest.starts_with(|c: char| c == '/' || c.is_ascii_alphabetic()) {
            let (name, href, len) = tag(rest);
            tree.tag(name, href);
            rest = &rest[len..];
        } else {
            tree.words("<");
        }
    }
    tree.words(rest);
    tree.finish()
}

fn decoded(data: &[u8]) -> Cow<'_, str> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().map(|b| unit(*b)).collect();
        Cow::Owned(String::from_utf16_lossy(&units))
    };
    match data {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest),
        _ => String::from_utf8_lossy(data),
    }
}

/// The tag `text` starts with, after its `<`: its name, its first `href` and its length.
fn tag(text: &str) -> (&str, Option<&str>, usize) {
    let bytes = text.as_bytes();
    let next = |from: usize, stops: fn(u8) -> bool| bytes[from..].iter().position(|b| stops(*b)).map_or(bytes.len(), |n| from + n);
    let word = |b: u8| !b.is_ascii_whitespace();
    let mut at = next(1, |b| b.is_ascii_whitespace() || b == b'>');
    let name = &text[..at];
    let mut href = None;
    loop {
        at = next(at, |b| !b.is_ascii_whitespace() && b != b'/');
        match bytes.get(at) {
            None => return (name, href, at),
            Some(b'>') => return (name, href, at + 1),
            Some(_) => {}
        }
        let from = at;
        at = next(at + 1, |b| b.is_ascii_whitespace() || matches!(b, b'=' | b'>' | b'/'));
        let key = &text[from..at];
        let equals = next(at, word);
        if bytes.get(equals) != Some(&b'=') {
            continue;
        }
        let from = next(equals + 1, word);
        let value = match bytes.get(from) {
            Some(quote @ (b'"' | b'\'')) => {
                let inside = &text[from + 1..];
                let len = inside.find(char::from(*quote)).unwrap_or(inside.len());
                at = (from + len + 2).min(text.len());
                &inside[..len]
            }
            _ => {
                at = next(from, |b| b.is_ascii_whitespace() || b == b'>');
                &text[from..at]
            }
        };
        if key.eq_ignore_ascii_case("href") {
            href = href.or(Some(value));
        }
    }
}

/// `text` with its entities decoded; an unknown one, or one without its semicolon as raw addresses
/// hold them, stays as it is.
fn unescape(text: &str) -> String {
    const LONGEST: usize = 10;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let end = after.bytes().take(LONGEST).position(|b| b == b';');
        match end.and_then(|end| Some((entity(&after[..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let hex = code.strip_prefix(['x', 'X']);
        return hex.map_or_else(|| code.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok()).and_then(char::from_u32);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => return None,
    })
}

#[derive(Default)]
struct Level {
    /// The folder's title; none for the file itself and for a list without a heading.
    title: Option<String>,
    items: Vec<Bookmark>,
}

enum Named {
    Link(Option<String>),
    Folder,
}

#[derive(Default)]
struct Tree {
    levels: Vec<Level>,
    /// Lists nested too deep to be levels of their own.
    deeper: usize,
    /// The link or folder whose title is being read.
    open: Option<(Named, String)>,
    /// A folder read whose list has not begun.
    waiting: Option<String>,
    read: usize,
    skipped: usize,
}

impl Tree {
    fn words(&mut self, words: &str) {
        if let Some((_, title)) = &mut self.open {
            let room = MAX_RAW_TITLE.saturating_sub(title.len()).min(words.len());
            title.push_str(&words[..words.floor_char_boundary(room)]);
        }
    }

    fn tag(&mut self, name: &str, href: Option<&str>) {
        let is = |names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
        if !is(&["a", "/a", "h3", "/h3", "dt", "/dt", "dd", "dl", "/dl"]) {
            return;
        }
        self.close_title();
        if is(&["a"]) {
            self.open = Some((Named::Link(href.map(str::to_owned)), String::new()));
        } else if is(&["h3"]) {
            self.open = Some((Named::Folder, String::new()));
        } else if is(&["dl"]) {
            let title = self.waiting.take();
            let fits = title.is_none() || self.has_room_below();
            // The file, its outer list and `MAX_DEPTH` folders.
            if self.deeper == 0 && fits && self.levels.len() < MAX_DEPTH + 2 {
                self.levels.push(Level { title, items: Vec::new() });
            } else {
                self.skipped += usize::from(title.is_some());
                self.deeper += 1;
            }
        } else if is(&["/dl"]) {
            self.close_waiting();
            if self.deeper > 0 {
                self.deeper -= 1;
            } else if self.levels.len() > 1 {
                self.close_level();
            }
        }
    }

    fn close_title(&mut self) {
        let Some((named, raw)) = self.open.take() else { return };
        self.close_waiting();
        let title = title(unescape(&raw));
        let url = match named {
            Named::Link(href) => match href.map(|href| unescape(href.trim())).filter(|url| opens(url)) {
                Some(url) => Some(url),
                None => return self.skipped += 1,
            },
            Named::Folder => None,
        };
        if self.read == MAX_ITEMS {
            return self.skipped += 1;
        }
        self.read += 1;
        match url {
            Some(url) => self.push(Bookmark::Url { title, url }),
            None => self.waiting = Some(title),
        }
    }

    /// A folder whose list never came is an empty one.
    fn close_waiting(&mut self) {
        let Some(title) = self.waiting.take() else { return };
        if self.has_room_below() {
            self.push(Bookmark::Folder { title, children: Vec::new() });
        } else {
            self.skipped += 1;
        }
    }

    fn has_room_below(&self) -> bool {
        self.levels.iter().filter(|level| level.title.is_some()).count() < MAX_DEPTH
    }

    fn close_level(&mut self) {
        let Some(Level { title, mut items }) = self.levels.pop() else { return };
        match (title, self.levels.last_mut()) {
            (Some(title), Some(up)) => up.items.push(Bookmark::Folder { title, children: items }),
            (None, Some(up)) => up.items.append(&mut items),
            (_, None) => {}
        }
    }

    fn push(&mut self, item: Bookmark) {
        if let Some(level) = self.levels.last_mut() {
            level.items.push(item);
        }
    }

    fn finish(mut self) -> Parsed<Bookmark> {
        self.close_title();
        self.close_waiting();
        while self.levels.len() > 1 {
            self.close_level();
        }
        Parsed { items: self.levels.pop().unwrap_or_default().items, skipped: self.skipped }
    }
}

fn opens(url: &str) -> bool {
    web_url(url) && !url.contains(char::is_control) && Url::parse(url).is_ok()
}

fn holds_page(items: &[Bookmark]) -> bool {
    items.iter().any(|item| match item {
        Bookmark::Url { .. } => true,
        Bookmark::Folder { children, .. } => holds_page(children),
    })
}

/// What a finished import says.
pub fn summary(result: &import::Result<Outcome>) -> String {
    let count = |n: usize| if n == 1 { "1 bookmark".to_owned() } else { format!("{} bookmarks", thousands(n as u64)) };
    match result {
        Ok(Outcome { imported: 0, skipped: 0, .. }) => "There are no bookmarks in this file".into(),
        Ok(o) if o.skipped == 0 => format!("{} imported", count(o.imported)),
        Ok(o) => format!("{} imported, {} skipped", count(o.imported), thousands(o.skipped as u64)),
        Err(Error::Format(TOO_LARGE)) => format!("Tarn reads bookmark files of up to {} MB; this one is larger", MAX_BOOKMARKS_FILE >> 20),
        Err(Error::DiskAccess) => "Tarn is not allowed to read this file".into(),
        Err(e) => format!("The bookmark file could not be imported: {e}"),
    }
}

impl<D: WebsiteData> Core<D> {
    /// Adds what a bookmark file holds to the persistent profile `profile_id`, in one folder.
    pub fn import_bookmark_file(&self, profile_id: Id, parsed: &Parsed<Bookmark>) -> Result<import::Result<Outcome>, Refused> {
        self.import_target(false, profile_id)?;
        if !holds_page(&parsed.items) {
            return Ok(Ok(Outcome { skipped: parsed.skipped, ..Outcome::default() }));
        }
        Ok(import_bookmarks(&self.disk, profile_id, SOURCE, parsed))
    }
}

/// All `bookmarks` as a bookmark file, in their folders and order.
pub fn html(bookmarks: &[store::Bookmark]) -> String {
    let mut inside: HashMap<Option<Id>, Vec<&store::Bookmark>> = HashMap::new();
    for b in bookmarks.iter().rev() {
        inside.entry(b.parent_id).or_default().push(b);
    }
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    let mut open = vec![inside.remove(&None).unwrap_or_default()];
    while let Some(level) = open.last_mut() {
        let next = level.pop();
        let indent = "    ".repeat(open.len());
        let Some(b) = next else {
            open.pop();
            out.push_str(&format!("{}</DL><p>\n", &indent[4..]));
            continue;
        };
        let (title, added) = (escape(&b.title), b.created_at / 1000);
        match &b.url {
            Some(url) => out.push_str(&format!("{indent}<DT><A HREF=\"{}\" ADD_DATE=\"{added}\">{title}</A>\n", escape(url))),
            None => {
                out.push_str(&format!("{indent}<DT><H3 ADD_DATE=\"{added}\">{title}</H3>\n{indent}<DL><p>\n"));
                open.push(inside.remove(&Some(b.id)).unwrap_or_default());
            }
        }
    }
    out
}

/// Writes a bookmark file whole, or leaves the one there as it was.
pub fn write(path: &Path, html: &str) -> io::Result<()> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let Some(dir) = path.parent() else { return Err(io::ErrorKind::InvalidInput.into()) };
    let mut names = (0..100).map(|n| dir.join(format!(".tarn-export-{n}.tmp"))).filter(|tmp| *tmp != path);
    let beside = names.find_map(|tmp| match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
        file => Some(file.map(|file| (file, tmp))),
    });
    let beside = beside.unwrap_or_else(|| Err(io::ErrorKind::AlreadyExists.into()));
    match beside.and_then(|(file, tmp)| fill_and_rename(file, &tmp, &path, html.as_bytes())) {
        // macOS may let Tarn write only the file picked, not one beside it.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied && !path.exists() => {
            let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?.write_all(html.as_bytes());
            if written.is_err() {
                std::fs::remove_file(&path).ok();
            }
            written
        }
        written => written,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmarks::READING_LIST;
    use crate::closed::ARCHIVE_FOLDER;
    use store::Store;

    fn link(title: &str, url: &str) -> Bookmark {
        Bookmark::Url { title: title.into(), url: url.into() }
    }

    fn folder(title: &str, children: Vec<Bookmark>) -> Bookmark {
        Bookmark::Folder { title: title.into(), children }
    }

    fn read_in(text: &str) -> (Vec<Bookmark>, usize) {
        let parsed = parse(text.as_bytes());
        (parsed.items, parsed.skipped)
    }

    fn store() -> (Store, Id) {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        (store, p)
    }

    fn under(marks: &[store::Bookmark], parent: Option<Id>) -> Vec<Bookmark> {
        let inside = marks.iter().filter(|b| b.parent_id == parent);
        inside
            .map(|b| match &b.url {
                Some(url) => link(&b.title, url),
                None => folder(&b.title, under(marks, Some(b.id))),
            })
            .collect()
    }

    #[test]
    fn a_browsers_file_keeps_its_folders_order_and_titles() {
        let file = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<!-- This is an automatically generated file. <DT><A HREF="https://comment.test/">No</A> -->
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A ICON="data:image/png;base64,AA>==" HREF="https://a.test/?x=1&amp;y=2" ADD_DATE="1">A &lt;b&gt; &amp; &#39;c&#x27; &bogus;</A>
        <DT><H3>Empty</H3>
        <DL><p>
        </DL><p>
        <HR>
        <DT><a href='HTTP://b.test/?a=1&copy=2'>B</a><DD>About B
    </DL><p>
    <DT><A HREF="javascript:alert(1)">Script</A>
    <DT><A HREF="file:///etc/passwd">File</A>
    <DT><A HREF=https://c.test/>C <b>bold</b><!-- note --></A>
</DL><p>
"#;
        let bar = vec![link("A <b> & 'c' &bogus;", "https://a.test/?x=1&y=2"), folder("Empty", vec![]), link("B", "HTTP://b.test/?a=1&copy=2")];
        assert_eq!(read_in(file), (vec![folder("Bookmarks bar", bar), link("C bold", "https://c.test/")], 2));
    }

    #[test]
    fn missing_ends_and_stray_ones_lose_nothing() {
        let file = "</DL><DL><DT><H3>F<DL><DT><A HREF=\"https://a.test/\">A<DT><A HREF=\"https://b.test/\">B<DT><H3>G";
        assert_eq!(read_in(file), (vec![folder("F", vec![link("A", "https://a.test/"), link("B", "https://b.test/"), folder("G", vec![])])], 0));
        assert_eq!(read_in("<DT><H3>Lone</H3><DT><A HREF=\"https://a.test/\">A</A>"), (vec![folder("Lone", vec![]), link("A", "https://a.test/")], 0));
        assert_eq!(read_in("<!--> <A HREF=https://a.test/>1 < 2</A>"), (vec![link("1 < 2", "https://a.test/")], 0));
        for cut in
            ["", "<", "<a", "<a href", "<a href=", "<a href=\"", "<a href=\"https://a.test/", "<!--", "<!", "</", "&", "<a>&#", "<h3>&#xffffffffff;", "<é"]
        {
            assert!(read_in(cut).0.len() <= 1, "{cut}");
        }
    }

    #[test]
    fn other_encodings_are_read() {
        let file = "<A HREF=\"https://a.test/\">Zürich 🏔</A>";
        let expected = vec![link("Zürich 🏔", "https://a.test/")];
        let wide = |mark: [u8; 2], unit: fn(u16) -> [u8; 2]| mark.into_iter().chain(file.encode_utf16().flat_map(unit)).collect::<Vec<u8>>();
        for data in [[b"\xef\xbb\xbf", file.as_bytes()].concat(), wide([0xff, 0xfe], u16::to_le_bytes), wide([0xfe, 0xff], u16::to_be_bytes)] {
            assert_eq!(parse(&data).items, expected);
        }
        assert_eq!(parse(b"<A HREF=\"https://a.test/\">Z\xfcrich</A>").items, [link("Z\u{fffd}rich", "https://a.test/")]);
        assert_eq!(parse(b"\xff\xfe<").items, []);
    }

    #[test]
    fn a_crafted_file_stays_within_the_limits() {
        let depth = |items: &[Bookmark]| {
            let (mut deep, mut at) = (0, items);
            while let Some(children) = at.iter().find_map(|i| if let Bookmark::Folder { children, .. } = i { Some(children) } else { None }) {
                (deep, at) = (deep + 1, children);
            }
            (deep, at.to_vec())
        };
        let nested = format!(
            "<DL>{}<A HREF=https://a.test/>A</A>{}<A HREF=https://b.test/>B</A>",
            "<H3>F</H3><DL>".repeat(MAX_DEPTH + 9),
            "</DL>".repeat(MAX_DEPTH + 9)
        );
        let parsed = parse(nested.as_bytes());
        assert_eq!(depth(&parsed.items), (MAX_DEPTH, vec![link("A", "https://a.test/")]), "what lay deeper is kept in the last folder");
        assert_eq!((parsed.skipped, parsed.items.last()), (9, Some(&link("B", "https://b.test/"))));

        for outer in ["", "<DL>"] {
            let empty = parse(format!("{outer}{}<H3>Empty</H3>", "<H3>F</H3><DL>".repeat(MAX_DEPTH)).as_bytes());
            assert_eq!((depth(&empty.items).0, empty.skipped), (MAX_DEPTH, 1), "an empty folder counts as one, {outer:?}");
            let one_more = parse(format!("{outer}{}<A HREF=https://a.test/>A</A>", "<H3>F</H3><DL>".repeat(MAX_DEPTH + 1)).as_bytes());
            assert_eq!((depth(&one_more.items), one_more.skipped), ((MAX_DEPTH, vec![link("A", "https://a.test/")]), 1), "{outer:?}");
        }

        let many = "<DT><A HREF=https://a.test/>A</A><DT><H3>F</H3>".repeat(MAX_ITEMS / 2 + 2);
        let parsed = parse(many.as_bytes());
        assert_eq!((parsed.items.len(), parsed.skipped), (MAX_ITEMS, 4), "folders count as links do");

        let long = format!("<A HREF=https://a.test/>{}</A><A HREF=https://a.test/{}>B</A>", "&#128512;".repeat(9000), "x".repeat(9000));
        let (items, skipped) = read_in(&long);
        assert!(matches!(&items[..], [Bookmark::Url { title, .. }] if title.chars().count() == 1024));
        assert_eq!(skipped, 1);
        assert!(parse("<DL>".repeat(1_000_000).as_bytes()).items.is_empty());
    }

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.html");
        std::fs::File::create(&path).unwrap().set_len(MAX_BOOKMARKS_FILE + 1).unwrap();
        assert_eq!(summary(&read(&path).map(|_| Outcome::default())), "Tarn reads bookmark files of up to 64 MB; this one is larger");
        assert_eq!(read(&dir.path().join("gone.html")).unwrap_err(), Error::NotFound);
    }

    #[test]
    fn an_exported_profile_comes_back_as_the_same_tree() {
        let (from, p) = store();
        let add = |parent, url: Option<&str>, title: &str| from.add_bookmark(p, parent, url, title, 1_700_000_000_999).unwrap().id;
        add(None, Some("https://a.test/?q=\"x\"&lt;=1&b=<c>"), "Tom & \"Jerry\" <3 'n' &amp;");
        let outer = add(None, None, "Outer & <Co>");
        let later = add(None, None, READING_LIST);
        add(Some(outer), Some("https://b.test/"), "");
        let inner = add(Some(outer), None, "Inner");
        add(Some(outer), None, "Empty");
        add(Some(outer), Some("https://b.test/"), "Twice");
        add(Some(inner), Some("https://c.test/ü"), "Zürich 🏔 \u{202e}x");
        add(Some(later), Some("https://d.test/"), "Later");
        let archive = add(None, None, ARCHIVE_FOLDER);
        add(Some(archive), Some("https://e.test/"), "Old");
        from.place_bookmark(archive, None, Some(outer)).unwrap();
        let marks = from.bookmarks(p).unwrap();
        let file = html(&marks);
        assert_eq!(file.matches("ADD_DATE=\"1700000000\"").count(), marks.len(), "seconds, as every browser reads them");

        let (to, q) = store();
        let kept = to.add_bookmark(q, None, Some("https://mine.test/"), "Mine", 1).unwrap().id;
        let parsed = parse(file.as_bytes());
        assert_eq!(import_bookmarks(&to, q, SOURCE, &parsed).unwrap(), Outcome { imported: 6, skipped: 0, failed: 0 });
        let marks_there = to.bookmarks(q).unwrap();
        let root = marks_there.iter().find(|b| b.title == "Imported from Bookmark File").unwrap();
        let mut expected = under(&marks, None);
        if let Bookmark::Folder { children, .. } = &mut expected[2]
            && let Bookmark::Folder { children, .. } = &mut children[1]
        {
            children[0] = link("Zürich 🏔 x", "https://c.test/ü");
        }
        assert_eq!(under(&marks_there, Some(root.id)), expected);
        assert!(marks_there.iter().any(|b| b.id == kept && b.parent_id.is_none()));
        assert_eq!(import_bookmarks(&to, q, SOURCE, &parsed).unwrap(), Outcome { imported: 0, skipped: 6, failed: 0 }, "a second time adds nothing");
        assert_eq!(to.bookmarks(q).unwrap().len(), marks_there.len());
    }

    #[test]
    fn only_a_profile_that_keeps_data_takes_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let empty = parse(b"<DL><DT><H3>F</H3><DL></DL></DL>");
        assert_eq!(core.import_bookmark_file(profile, &empty), Ok(Ok(Outcome::default())));
        assert!(core.disk.bookmarks(profile).unwrap().is_empty(), "folders without a page are not worth a folder of their own");
        let parsed = parse(b"<A HREF=https://a.test/>A</A>");
        assert_eq!(core.import_bookmark_file(profile, &parsed), Ok(Ok(Outcome { imported: 1, skipped: 0, failed: 0 })));
        core.disk.set_profile_shield_level(profile, shield::ShieldLevel::Lockdown).unwrap();
        let before = core.disk.bookmarks(profile).unwrap().len();
        assert_eq!(core.import_bookmark_file(profile, &parsed), Err(Refused::NotPersistent));
        assert_eq!(core.import_bookmark_file(profile + 100, &parsed), Err(Refused::NotOpen));
        assert_eq!(core.disk.bookmarks(profile).unwrap().len(), before);
    }

    #[test]
    fn an_export_replaces_the_file_whole_or_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(EXPORT_NAME);
        write(&path, "one").unwrap();
        write(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing is left beside it");
        let theirs = [format!(".{EXPORT_NAME}.tmp"), ".tarn-export-0.tmp".into()].map(|name| dir.path().join(name));
        theirs.iter().for_each(|path| std::fs::write(path, "theirs").unwrap());
        write(&path, "two").unwrap();
        assert!(theirs.iter().all(|path| std::fs::read_to_string(path).unwrap() == "theirs"), "a file beside it is not Tarn's to remove");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let link = dir.path().join("link.html");
            symlink(&path, &link).unwrap();
            write(&link, "three").unwrap();
            assert!(link.is_symlink() && std::fs::read_to_string(&path).unwrap() == "three", "through a link, which stays");
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
            assert!(write(&path, "four").is_err());
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "three");
        }
        assert!(write(&dir.path().join("gone/b.html"), "x").is_err());
    }

    #[test]
    fn the_summary_counts_what_came_in_and_what_did_not() {
        let says = |imported, skipped| summary(&Ok(Outcome { imported, skipped, failed: 0 }));
        assert_eq!(says(0, 0), "There are no bookmarks in this file");
        assert_eq!(says(1, 0), "1 bookmark imported");
        assert_eq!(says(1234, 5), "1,234 bookmarks imported, 5 skipped");
        assert_eq!(summary(&Err(Error::DiskAccess)), "Tarn is not allowed to read this file");
        assert_eq!(summary(&Err(Error::NotFound)), "The bookmark file could not be imported: not found");
    }
}
