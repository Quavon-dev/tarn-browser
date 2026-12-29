// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use store::{Bookmark, Id, Store};

use crate::command::fuzzy_score;
use crate::space_share::plural;

pub const READING_LIST: &str = "Reading List";
pub const NEW_FOLDER: &str = "New Folder";
pub const RECENT: usize = 12;

pub use crate::text::title_or_host;

pub fn find<'a>(bookmarks: &'a [Bookmark], url: &str) -> Option<&'a Bookmark> {
    bookmarks.iter().find(|b| b.url.as_deref() == Some(url))
}

pub fn subtree(bookmarks: &[Bookmark], id: Id) -> HashSet<Id> {
    let mut inside = HashSet::from([id]);
    loop {
        let more: Vec<Id> = bookmarks.iter().filter(|b| !inside.contains(&b.id) && b.parent_id.is_some_and(|p| inside.contains(&p))).map(|b| b.id).collect();
        if more.is_empty() {
            return inside;
        }
        inside.extend(more);
    }
}

pub fn move_targets(bookmarks: &[Bookmark], id: Id) -> Vec<&Bookmark> {
    let inside = subtree(bookmarks, id);
    bookmarks.iter().filter(|f| f.url.is_none() && !inside.contains(&f.id)).collect()
}

/// The top-level bookmark folder named `name`, such as Archived Tabs or the Reading List.
pub fn top_folder(bookmarks: &[Bookmark], name: &str) -> Option<Id> {
    bookmarks.iter().find(|b| b.url.is_none() && b.parent_id.is_none() && b.title == name).map(|b| b.id)
}

pub fn reading_list(bookmarks: &[Bookmark]) -> Option<Id> {
    top_folder(bookmarks, READING_LIST)
}

pub fn recent(bookmarks: &[Bookmark], limit: usize) -> Vec<&Bookmark> {
    let mut pages: Vec<&Bookmark> = bookmarks.iter().filter(|b| b.url.is_some()).collect();
    pages.sort_by_key(|b| std::cmp::Reverse(b.created_at));
    pages.truncate(limit);
    pages
}

/// What a folder's card shows of its contents.
#[derive(Debug, PartialEq, Eq)]
pub struct Inside<'a> {
    /// The addresses of its first pages.
    pub first: Vec<&'a str>,
    /// How many more things it holds.
    pub more: usize,
    pub note: String,
}

const FIRST: usize = 3;

pub fn inside(bookmarks: &[Bookmark], folder: Id) -> Inside<'_> {
    let held: Vec<&Bookmark> = bookmarks.iter().filter(|b| b.parent_id == Some(folder)).collect();
    let pages = held.iter().filter_map(|b| b.url.as_deref());
    let note = match (held.len(), pages.clone().count()) {
        (0, _) => "Empty".into(),
        (all, pages) => plural(all, if all == pages { "page" } else { "item" }),
    };
    let first: Vec<&str> = pages.take(FIRST).collect();
    Inside { more: held.len() - first.len(), first, note }
}

/// The line under the bookmarks' title, or under an open `folder`'s name.
pub fn summary(bookmarks: &[Bookmark], folder: Option<Id>) -> String {
    let Some(folder) = folder else {
        let pages = bookmarks.iter().filter(|b| b.url.is_some()).count();
        return match (pages, bookmarks.len() - pages) {
            (0, 0) => "Nothing saved yet".into(),
            (pages, 0) => plural(pages, "page"),
            (pages, folders) => {
                let filed = bookmarks.iter().any(|b| b.url.is_some() && b.parent_id.is_some());
                format!("{} {} {}", plural(pages, "page"), if filed { "in" } else { "and" }, plural(folders, "folder"))
            }
        };
    };
    let held = inside(bookmarks, folder);
    let all = held.first.len() + held.more;
    if all > 0 && top_folder(bookmarks, crate::closed::ARCHIVE_FOLDER) == Some(folder) && held.note == plural(all, "page") {
        return format!("{} you had not used for a while", plural(all, "tab"));
    }
    held.note
}

/// Opening more pages of a folder at once is asked about first, and no more than the most open.
const OPEN_ALL_ASKS: usize = 15;
const OPEN_ALL_MOST: usize = 100;

/// What Open All in a folder does.
#[derive(Debug, PartialEq, Eq)]
pub struct OpenAll {
    pub urls: Vec<String>,
    /// What is asked first and what it means, where that many pages need a yes.
    pub asks: Option<(String, String)>,
}

/// Opens the pages right in `folder`, not those of the folders in it.
pub fn open_all(bookmarks: &[Bookmark], folder: Id) -> OpenAll {
    let pages = || bookmarks.iter().filter(|b| b.parent_id == Some(folder)).filter_map(|b| b.url.clone());
    let (all, urls) = (pages().count(), pages().take(OPEN_ALL_MOST).collect::<Vec<_>>());
    let asks = (all > OPEN_ALL_ASKS).then(|| {
        let means =
            if all > urls.len() { format!("The folder has {all} pages; the first {} open.", urls.len()) } else { "Each opens in a tab of its own.".into() };
        (format!("Open {} pages?", urls.len()), means)
    });
    OpenAll { urls, asks }
}

pub const SIDEBAR_SHOWN: usize = 50;
const SIDEBAR_DEPTH: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarRow {
    Mark { bookmark: Bookmark, depth: usize, open: bool },
    More { folder: Option<Id>, depth: usize, hidden: usize },
}

#[derive(Debug, Default)]
pub struct SidebarFolders {
    profile: Option<(bool, Id)>,
    open: HashSet<Id>,
}

impl SidebarFolders {
    pub fn shown(&mut self, profile: Option<(bool, Id)>) -> &HashSet<Id> {
        if self.profile != profile {
            *self = Self { profile, open: HashSet::new() };
        }
        &self.open
    }

    pub fn open(&self) -> &HashSet<Id> {
        &self.open
    }

    pub fn toggle(&mut self, id: Id) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
    }
}

pub fn sidebar_rows(bookmarks: &[Bookmark], open: &HashSet<Id>) -> Vec<SidebarRow> {
    let mut rows = Vec::new();
    sidebar_level(bookmarks, open, None, 0, &mut rows);
    rows
}

fn sidebar_level(bookmarks: &[Bookmark], open: &HashSet<Id>, folder: Option<Id>, depth: usize, rows: &mut Vec<SidebarRow>) {
    let inside: Vec<&Bookmark> = bookmarks.iter().filter(|b| b.parent_id == folder).collect();
    for bookmark in inside.iter().take(SIDEBAR_SHOWN) {
        let expand = bookmark.url.is_none() && open.contains(&bookmark.id);
        rows.push(SidebarRow::Mark { bookmark: (*bookmark).clone(), depth, open: expand });
        match (expand, depth < SIDEBAR_DEPTH) {
            (true, true) => sidebar_level(bookmarks, open, Some(bookmark.id), depth + 1, rows),
            (true, false) => match bookmarks.iter().filter(|b| b.parent_id == Some(bookmark.id)).count() {
                0 => {}
                hidden => rows.push(SidebarRow::More { folder: Some(bookmark.id), depth: depth + 1, hidden }),
            },
            (false, _) => {}
        }
    }
    if inside.len() > SIDEBAR_SHOWN {
        rows.push(SidebarRow::More { folder, depth, hidden: inside.len() - SIDEBAR_SHOWN });
    }
}

pub fn children_below(rows: &[SidebarRow]) -> Vec<bool> {
    let depth = |row: Option<&SidebarRow>| match row {
        Some(SidebarRow::Mark { depth, .. }) => Some(*depth),
        _ => None,
    };
    (0..rows.len()).map(|ix| matches!((depth(rows.get(ix)), depth(rows.get(ix + 1))), (Some(at), Some(below)) if below > at)).collect()
}

pub fn search<'a>(bookmarks: &'a [Bookmark], query: &str, limit: usize) -> Vec<&'a Bookmark> {
    let hit = |b: &Bookmark| b.url.as_deref().is_some_and(|u| query.is_empty() || fuzzy_score(query, &format!("{} {u}", b.title)).is_some());
    bookmarks.iter().filter(|b| hit(b)).take(limit).collect()
}

pub fn bookmark(store: &Store, profile_id: Id, bookmarks: &[Bookmark], url: &str, title: &str, at: i64) -> Option<Id> {
    if let Some(existing) = find(bookmarks, url) {
        return Some(existing.id);
    }
    store.add_bookmark(profile_id, None, Some(url), &crate::text::stored_title_or_host(title, url), at).ok().map(|b| b.id)
}

pub fn unbookmark(store: &Store, bookmarks: &[Bookmark], url: &str) {
    for b in bookmarks.iter().filter(|b| b.url.as_deref() == Some(url)) {
        store.delete_bookmark(b.id).ok();
    }
}

pub fn bookmark_all<'a>(store: &Store, profile_id: Id, pages: impl IntoIterator<Item = (&'a str, &'a str)>, at: i64) -> Option<Id> {
    let folder = store.add_bookmark(profile_id, None, None, &format!("Tabs {}", crate::shield_card::date(at)), at).ok()?.id;
    for (title, url) in pages.into_iter().filter(|(_, url)| !url.is_empty()) {
        store.add_bookmark(profile_id, Some(folder), Some(url), &crate::text::stored_title_or_host(title, url), at).ok();
    }
    Some(folder)
}

pub fn new_folder(store: &Store, profile_id: Id, parent: Option<Id>, at: i64) -> Option<Id> {
    store.add_bookmark(profile_id, parent, None, NEW_FOLDER, at).ok().map(|b| b.id)
}

pub fn save_for_later(store: &Store, profile_id: Id, bookmarks: &[Bookmark], url: &str, title: &str, at: i64) -> bool {
    let folder = match reading_list(bookmarks) {
        Some(id) => id,
        None => match store.add_bookmark(profile_id, None, None, READING_LIST, at) {
            Ok(folder) => folder.id,
            Err(_) => return false,
        },
    };
    let title = crate::text::clean_title(title);
    bookmarks.iter().any(|b| b.parent_id == Some(folder) && b.url.as_deref() == Some(url))
        || store.add_bookmark(profile_id, Some(folder), Some(url), if title.is_empty() { url } else { &title }, at).is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Before,
    Into,
    First,
    After,
}

/// Below a folder's row whose children are listed under it, a drop lands as its first child.
pub fn drop_place(folder: bool, children_below: bool, share: f32) -> Place {
    match (folder, children_below) {
        (true, true) if share >= 0.25 => Place::First,
        (true, false) if crate::split::drops_into(share) => Place::Into,
        _ if crate::tabs::drops_below(share) => Place::After,
        _ => Place::Before,
    }
}

pub fn drop_bookmark(store: &Store, bookmarks: &[Bookmark], id: Id, target: Id, place: Place) -> bool {
    let Some(on) = bookmarks.iter().find(|b| b.id == target).filter(|_| id != target && bookmarks.iter().any(|b| b.id == id)) else { return false };
    let first = |parent| bookmarks.iter().find(|b| b.parent_id == parent && b.id != id).map(|b| b.id);
    let mut siblings = bookmarks.iter().filter(|b| b.parent_id == on.parent_id && b.id != id).map(|b| b.id).skip_while(|b| *b != target);
    let (parent, before) = match place {
        Place::Into => (Some(target), None),
        Place::First => (Some(target), first(Some(target))),
        Place::Before => (on.parent_id, Some(target)),
        Place::After => (on.parent_id, siblings.nth(1)),
    };
    store.place_bookmark(id, parent, before).is_ok()
}

pub fn to_top(store: &Store, bookmarks: &[Bookmark], id: Id) -> bool {
    bookmarks.iter().find(|b| b.parent_id.is_none() && b.id != id).is_some_and(|top| drop_bookmark(store, bookmarks, id, top.id, Place::Before))
}

pub fn step(bookmarks: &[Bookmark], id: Id, up: bool) -> Option<(Id, Place)> {
    step_past(bookmarks, id, up, |_, _| true)
}

/// `step` where folders and pages are shown apart: past the next one of the same kind.
pub fn step_among_alike(bookmarks: &[Bookmark], id: Id, up: bool) -> Option<(Id, Place)> {
    step_past(bookmarks, id, up, |a, b| a.url.is_some() == b.url.is_some())
}

fn step_past(bookmarks: &[Bookmark], id: Id, up: bool, counts: impl Fn(&Bookmark, &Bookmark) -> bool) -> Option<(Id, Place)> {
    let moved = bookmarks.iter().find(|b| b.id == id)?;
    let siblings: Vec<Id> = bookmarks.iter().filter(|b| b.parent_id == moved.parent_id && counts(b, moved)).map(|b| b.id).collect();
    let at = siblings.iter().position(|s| *s == id)?;
    let next = if up { at.checked_sub(1)? } else { at + 1 };
    siblings.get(next).map(|n| (*n, if up { Place::Before } else { Place::After }))
}

pub fn reading_list_pages(bookmarks: Vec<Bookmark>) -> Vec<Bookmark> {
    let Some(folder) = reading_list(&bookmarks) else { return Vec::new() };
    bookmarks.into_iter().filter(|b| b.parent_id == Some(folder) && b.url.is_some()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(id: Id, parent_id: Option<Id>, url: Option<&str>) -> Bookmark {
        Bookmark { id, profile_id: 1, parent_id, url: url.map(String::from), title: String::new(), position: 0, created_at: id }
    }

    fn store() -> (Store, Id) {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        (store, p)
    }

    #[test]
    fn an_already_bookmarked_url_is_found_instead_of_added_again() {
        let marks = [mark(1, None, None), mark(2, Some(1), Some("https://a.test/")), mark(3, None, Some("https://b.test/"))];
        assert_eq!(find(&marks, "https://a.test/").map(|b| b.id), Some(2));
        assert!(find(&marks, "https://c.test/").is_none());
    }

    #[test]
    fn a_folder_cannot_move_into_itself_or_its_children() {
        let marks = [mark(1, None, None), mark(2, Some(1), None), mark(3, Some(2), Some("https://a.test/")), mark(4, None, None)];
        assert_eq!(subtree(&marks, 1), HashSet::from([1, 2, 3]));
        assert_eq!(subtree(&marks, 4), HashSet::from([4]));
        assert_eq!(move_targets(&marks, 1).iter().map(|b| b.id).collect::<Vec<_>>(), [4]);
        assert_eq!(move_targets(&marks, 3).iter().map(|b| b.id).collect::<Vec<_>>(), [1, 2, 4]);
    }

    #[test]
    fn opening_a_whole_folder_asks_above_fifteen_pages_and_stops_at_a_hundred() {
        let folder = |pages: Id| {
            let mut marks =
                vec![mark(1, None, None), mark(2, Some(1), None), mark(3, Some(2), Some("https://deeper.test/")), mark(4, None, Some("https://b.test/"))];
            marks.extend((0..pages).map(|n| mark(10 + n, Some(1), Some("https://a.test/"))));
            open_all(&marks, 1)
        };
        assert_eq!(folder(0), OpenAll { urls: vec![], asks: None });
        let few = folder(15);
        assert_eq!((few.urls.len(), few.asks), (15, None));
        assert!(!few.urls.iter().any(|url| url.contains("deeper")), "a folder in it keeps its pages");
        let many = folder(16);
        assert_eq!((many.urls.len(), many.asks.unwrap().0.as_str()), (16, "Open 16 pages?"));
        let most = folder(240);
        assert_eq!(most.urls.len(), 100);
        assert_eq!(most.asks.unwrap(), ("Open 100 pages?".into(), "The folder has 240 pages; the first 100 open.".into()));
    }

    #[test]
    fn a_folders_card_shows_its_first_pages_and_counts_the_rest() {
        let mut marks = vec![mark(1, None, None), mark(2, None, None), mark(3, Some(1), None)];
        marks.extend((4..9).map(|id| mark(id, Some(1), Some("https://a.test/"))));
        let held = inside(&marks, 1);
        assert_eq!((held.first.len(), held.more, held.note.as_str()), (3, 3, "6 items"), "a folder in it counts too");
        assert_eq!(inside(&marks, 2), Inside { first: vec![], more: 0, note: "Empty".into() });
        marks.remove(2);
        assert_eq!(inside(&marks, 1).note, "5 pages");
        assert_eq!(summary(&marks, None), "5 pages in 2 folders");
        assert_eq!(summary(&marks, Some(1)), "5 pages");
        marks[0].title = crate::closed::ARCHIVE_FOLDER.into();
        assert_eq!(summary(&marks, Some(1)), "5 tabs you had not used for a while");
        assert_eq!(summary(&marks[..2], Some(1)), "Empty");
        assert_eq!(summary(&[], None), "Nothing saved yet");
        assert_eq!(summary(&marks[2..3], None), "1 page");
        assert_eq!(summary(&[mark(1, None, None), mark(2, None, Some("https://a.test/"))], None), "1 page and 1 folder", "none is in the folder");
    }

    #[test]
    fn a_step_among_alike_passes_over_the_other_kind() {
        let page = Some("https://a.test/");
        let marks = [mark(1, None, page), mark(2, None, None), mark(3, None, page), mark(4, None, None)];
        assert_eq!(step(&marks, 3, true), Some((2, Place::Before)));
        assert_eq!(step_among_alike(&marks, 3, true), Some((1, Place::Before)));
        assert_eq!(step_among_alike(&marks, 2, false), Some((4, Place::After)));
        assert_eq!(step_among_alike(&marks, 1, true), None);
        assert_eq!(step_among_alike(&marks, 3, false), None);
    }

    #[test]
    fn recent_lists_the_newest_pages_and_search_matches_title_or_url() {
        let mut marks = vec![mark(1, None, None), mark(2, Some(1), Some("https://a.test/")), mark(3, None, Some("https://news.test/"))];
        marks[1].title = "Rust Book".into();
        assert_eq!(recent(&marks, 5).iter().map(|b| b.id).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(recent(&marks, 1).len(), 1);
        assert_eq!(search(&marks, "rust", 10).iter().map(|b| b.id).collect::<Vec<_>>(), [2]);
        assert_eq!(search(&marks, "news", 10).iter().map(|b| b.id).collect::<Vec<_>>(), [3]);
        assert!(search(&marks, "zzz", 10).is_empty());
        assert_eq!(search(&marks, "", 1).len(), 1, "an empty query lists pages, never folders");
    }

    #[test]
    fn bookmarking_a_page_twice_keeps_one_and_unbookmark_removes_it() {
        let (store, p) = store();
        let id = bookmark(&store, p, &[], "https://a.test/", "", 1).unwrap();
        let marks = store.bookmarks(p).unwrap();
        assert_eq!(marks[0].title, "a.test", "an untitled page is named by its host");
        assert_eq!(bookmark(&store, p, &marks, "https://a.test/", "A", 2), Some(id));
        assert_eq!(store.bookmarks(p).unwrap().len(), 1);
        unbookmark(&store, &marks, "https://a.test/");
        assert!(store.bookmarks(p).unwrap().is_empty());
    }

    #[test]
    fn a_long_title_is_stored_whole() {
        let (store, p) = store();
        let title = "Long ".repeat(50) + "end";
        bookmark(&store, p, &[], "https://a.test/", &title, 1).unwrap();
        assert_eq!(store.bookmarks(p).unwrap()[0].title, title);
    }

    #[test]
    fn bookmark_all_files_every_page_into_a_dated_folder() {
        let (store, p) = store();
        let folder = bookmark_all(&store, p, [("A", "https://a.test/"), ("", ""), ("", "https://b.test/")], 0).unwrap();
        let marks = store.bookmarks(p).unwrap();
        let named = |id| marks.iter().find(|b| b.id == id).map(|b| b.title.clone());
        assert_eq!(named(folder).as_deref(), Some("Tabs 1970-01-01"));
        let inside: Vec<_> = marks.iter().filter(|b| b.parent_id == Some(folder)).map(|b| b.title.as_str()).collect();
        assert_eq!(inside, ["A", "b.test"]);
        let sub = new_folder(&store, p, Some(folder), 1).unwrap();
        assert_eq!(store.bookmarks(p).unwrap().iter().find(|b| b.id == sub).map(|b| (b.parent_id, b.title.clone())), Some((Some(folder), NEW_FOLDER.into())));
    }

    #[test]
    fn a_dragged_bookmark_lands_before_after_or_into_the_row_it_is_dropped_on() {
        assert_eq!([0.1, 0.5, 0.9].map(|share| drop_place(true, false, share)), [Place::Before, Place::Into, Place::After]);
        assert_eq!(
            [0.1, 0.5, 0.9].map(|share| drop_place(true, true, share)),
            [Place::Before, Place::First, Place::First],
            "an open folder's children follow it"
        );
        assert_eq!([0.1, 0.5, 0.9].map(|share| drop_place(false, false, share)), [Place::Before, Place::After, Place::After]);
        let (store, p) = store();
        let add = |parent, url: Option<&str>| store.add_bookmark(p, parent, url, "", 1).unwrap().id;
        let (a, folder, b) = (add(None, Some("https://a.test/")), add(None, None), add(None, Some("https://b.test/")));
        let inner = add(Some(folder), Some("https://c.test/"));
        let order = |parent: Option<Id>| store.bookmarks(p).unwrap().into_iter().filter(|m| m.parent_id == parent).map(|m| m.id).collect::<Vec<_>>();
        let drop = |id, target, place| drop_bookmark(&store, &store.bookmarks(p).unwrap(), id, target, place);
        assert!(drop(b, a, Place::Before));
        assert_eq!(order(None), [b, a, folder]);
        assert!(drop(b, a, Place::After));
        assert_eq!(order(None), [a, b, folder]);
        assert!(drop(a, folder, Place::Into));
        assert_eq!((order(None), order(Some(folder))), (vec![b, folder], vec![inner, a]));
        assert!(drop(folder, b, Place::Before));
        assert_eq!(order(None), [folder, b]);
        assert!(drop(b, inner, Place::After));
        assert_eq!((order(None), order(Some(folder))), (vec![folder], vec![inner, b, a]));
        assert!(!drop(folder, inner, Place::Before), "a folder never moves inside itself");
        assert!(!drop(b, b, Place::After));
        let elsewhere = store.create_profile("Q", "uuid-q", false).unwrap().id;
        let theirs = store.add_bookmark(elsewhere, None, Some("https://e.test/"), "", 1).unwrap().id;
        assert!(!drop(theirs, folder, Place::Before), "a bookmark from another profile's list never moves here");
        assert_eq!((order(None), order(Some(folder))), (vec![folder], vec![inner, b, a]));
        let last = add(None, Some("https://d.test/"));
        assert!(to_top(&store, &store.bookmarks(p).unwrap(), last) && to_top(&store, &store.bookmarks(p).unwrap(), a));
        assert_eq!(order(None), [a, last, folder]);
        let marks = store.bookmarks(p).unwrap();
        assert_eq!((step(&marks, a, true), step(&marks, a, false)), (None, Some((last, Place::After))));
        assert_eq!(step(&marks, folder, false), None);
        let (target, place) = step(&marks, folder, true).unwrap();
        assert!(drop(folder, target, place));
        assert_eq!(order(None), [a, folder, last]);
        assert!(drop(last, folder, Place::First));
        assert_eq!((order(None), order(Some(folder))), (vec![a, folder], vec![last, inner, b]));
    }

    #[test]
    fn only_a_folder_with_its_children_listed_under_it_has_children_below() {
        let mut marks = vec![mark(1, None, None), mark(2, Some(1), Some("https://a.test/")), mark(3, None, None)];
        let open = HashSet::from([1, 3]);
        assert_eq!(children_below(&sidebar_rows(&marks, &open)), [true, false, false], "an open empty folder lists nothing under it");
        for id in 10..=10 + SIDEBAR_DEPTH as Id {
            marks.push(mark(id, Some(if id == 10 { 3 } else { id - 1 }), None));
        }
        let open: HashSet<Id> = marks.iter().map(|m| m.id).collect();
        let rows = sidebar_rows(&marks, &open);
        assert!(matches!(rows.last(), Some(SidebarRow::More { .. })));
        assert!(!children_below(&rows)[rows.len() - 2], "children behind a More row are not listed");
    }

    #[test]
    fn sidebar_folders_toggle_open_and_closed_and_close_all_with_another_profile() {
        let mut folders = SidebarFolders::default();
        assert!(folders.shown(Some((false, 1))).is_empty());
        folders.toggle(7);
        folders.toggle(8);
        folders.toggle(8);
        assert_eq!(folders.shown(Some((false, 1))), &HashSet::from([7]));
        assert!(folders.shown(Some((true, 1))).is_empty(), "the private store's profile 1 is another profile");
        folders.toggle(7);
        assert!(folders.shown(Some((false, 1))).is_empty());
    }

    #[test]
    fn the_sidebar_lists_the_top_level_and_opens_only_the_folders_asked_for() {
        let mut marks = vec![mark(1, None, None), mark(2, Some(1), None), mark(3, Some(2), Some("https://c.test/")), mark(4, None, Some("https://d.test/"))];
        let rows = |marks: &[Bookmark], open: &[Id]| {
            sidebar_rows(marks, &open.iter().copied().collect())
                .into_iter()
                .map(|r| match r {
                    SidebarRow::Mark { bookmark, depth, open } => (bookmark.id, depth, open),
                    SidebarRow::More { hidden, depth, .. } => (-(hidden as Id), depth, false),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&marks, &[]), [(1, 0, false), (4, 0, false)]);
        assert_eq!(rows(&marks, &[2]), [(1, 0, false), (4, 0, false)], "a folder inside a closed one stays hidden");
        assert_eq!(rows(&marks, &[1, 2]), [(1, 0, true), (2, 1, true), (3, 2, false), (4, 0, false)]);
        assert_eq!(rows(&marks, &[4]), [(1, 0, false), (4, 0, false)], "a page never opens");
        marks.extend((10..10 + SIDEBAR_SHOWN as Id + 2).map(|id| mark(id, Some(1), Some("https://e.test/"))));
        let open = rows(&marks, &[1]);
        assert_eq!(open.len(), 1 + SIDEBAR_SHOWN + 1 + 1);
        assert_eq!(open[SIDEBAR_SHOWN + 1], (-3, 1, false), "the rest of a long folder is counted, not listed");
    }

    #[test]
    fn the_sidebar_stops_opening_folders_at_its_depth_even_in_a_cycle() {
        let marks = [mark(1, Some(2), None), mark(2, Some(1), None), mark(3, None, None)];
        let open: HashSet<Id> = [1, 2, 3].into();
        assert_eq!(sidebar_rows(&marks, &open).len(), 1);
        let deep: Vec<Bookmark> = (1..=20).map(|id| mark(id, (id > 1).then(|| id - 1), None)).collect();
        let rows = sidebar_rows(&deep, &(1..=20).collect());
        assert_eq!(rows.len(), SIDEBAR_DEPTH + 2);
        assert_eq!(
            rows.last(),
            Some(&SidebarRow::More { folder: Some(SIDEBAR_DEPTH as Id + 1), depth: SIDEBAR_DEPTH + 1, hidden: 1 }),
            "an open folder past the depth points to the Library"
        );
    }

    #[test]
    fn save_for_later_makes_the_folder_once_and_skips_a_saved_page() {
        let (store, p) = store();
        assert!(save_for_later(&store, p, &[], "https://a.test/", "", 1));
        let marks = store.bookmarks(p).unwrap();
        assert!(save_for_later(&store, p, &marks, "https://a.test/", "A", 2));
        assert!(save_for_later(&store, p, &marks, "https://b.test/", "B", 3));
        let pages = reading_list_pages(store.bookmarks(p).unwrap());
        assert_eq!(pages.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["https://a.test/", "B"]);
        assert_eq!(store.bookmarks(p).unwrap().iter().filter(|b| b.url.is_none()).count(), 1);
    }

    #[test]
    fn save_for_later_keeps_the_full_clean_title() {
        let (store, p) = store();
        let title = "Long ".repeat(50) + "end";
        assert!(save_for_later(&store, p, &[], "https://a.test/", &format!("\u{202E}{title}\n"), 1));
        assert!(save_for_later(&store, p, &store.bookmarks(p).unwrap(), "https://b.test/", "\u{202E} \n", 2));
        let titles: Vec<String> = reading_list_pages(store.bookmarks(p).unwrap()).into_iter().map(|b| b.title).collect();
        assert_eq!(titles, [title, "https://b.test/".to_owned()]);
    }
}
