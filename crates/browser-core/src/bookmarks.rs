// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use store::{Bookmark, Id, Store};

use crate::command::fuzzy_score;

pub const READING_LIST: &str = "Reading List";
pub const NEW_FOLDER: &str = "New Folder";
pub const RECENT: usize = 12;

pub use crate::text::title_or_host;

pub const BAR_SHOWN: usize = 50;
pub const OPEN_ASK: usize = 15;
pub const OPEN_MAX: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarItem {
    pub id: Id,
    pub title: String,
    pub url: Option<String>,
}

pub fn label(mark: &Bookmark) -> String {
    match &mark.url {
        Some(url) => title_or_host(&mark.title, url),
        None if mark.title.trim().is_empty() => NEW_FOLDER.to_owned(),
        None => crate::text::bounded_title(&mark.title),
    }
}

/// The top level in its saved order, up to `BAR_SHOWN`; `bar_hidden` counts the rest.
pub fn bar_items(marks: &[Bookmark]) -> Vec<BarItem> {
    marks.iter().filter(|m| m.parent_id.is_none()).take(BAR_SHOWN).map(|m| BarItem { id: m.id, title: label(m), url: m.url.clone() }).collect()
}

pub fn bar_hidden(marks: &[Bookmark]) -> usize {
    marks.iter().filter(|m| m.parent_id.is_none()).count().saturating_sub(BAR_SHOWN)
}

/// What to open of `pages`, and whether to ask first.
pub fn opening<T>(mut pages: Vec<T>) -> (Vec<T>, bool) {
    let ask = pages.len() > OPEN_ASK;
    pages.truncate(OPEN_MAX);
    (pages, ask)
}

/// The manager's rows: a folder's entries, or while searching every page that matches.
pub fn listed<'a>(bookmarks: &'a [Bookmark], folder: Option<Id>, query: &str) -> Vec<&'a Bookmark> {
    let query = query.trim().to_lowercase();
    bookmarks
        .iter()
        .filter(|b| match &b.url {
            _ if query.is_empty() => b.parent_id == folder,
            Some(url) => url.to_lowercase().contains(&query) || b.title.to_lowercase().contains(&query),
            None => false,
        })
        .collect()
}

/// The manager's folder pane: the root, then every folder under its parent, with its depth.
pub fn folder_rows(bookmarks: &[Bookmark]) -> Vec<(Option<&Bookmark>, usize)> {
    let mut under: HashMap<Option<Id>, Vec<&Bookmark>> = HashMap::new();
    for b in bookmarks.iter().filter(|b| b.url.is_none()) {
        under.entry(b.parent_id).or_default().push(b);
    }
    let mut rows = Vec::new();
    let mut stack = vec![(None, 0)];
    while let Some((folder, depth)) = stack.pop() {
        rows.push((folder, depth));
        let id = folder.map(|f: &Bookmark| f.id);
        stack.extend(under.remove(&id).into_iter().flatten().rev().map(|f| (Some(f), depth + 1)));
    }
    rows
}

/// An address as a list shows it: without a user name, the end of a long host kept.
pub fn shown_url(url: &str) -> String {
    let (host, rest) = crate::command::history_detail(url);
    if host.is_empty() { crate::text::bounded_url(url) } else { host + &rest }
}

/// An address the editor may save: a web page, or the one the bookmark already holds.
pub fn accepts_url(url: &str, old: Option<&str>) -> bool {
    old == Some(url) || url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// One bookmark as the user saw it. The store reuses ids, so the creation time tells a replacement apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Seen {
    id: Id,
    created_at: i64,
}

impl Seen {
    pub fn of(mark: &Bookmark) -> Self {
        Seen { id: mark.id, created_at: mark.created_at }
    }

    /// Its id, while that still names the same bookmark.
    pub fn id(&self, bookmarks: &[Bookmark]) -> Option<Id> {
        bookmarks.iter().any(|b| Seen::of(b) == *self).then_some(self.id)
    }
}

/// The ids that name the same bookmark in both lists.
pub fn unchanged(before: &[Bookmark], after: &[Bookmark]) -> HashSet<Id> {
    let after: HashSet<Seen> = after.iter().map(Seen::of).collect();
    before.iter().filter(|b| after.contains(&Seen::of(b))).map(|b| b.id).collect()
}

/// A copied or cut bookmark.
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub profile: (bool, Id),
    pub cut: bool,
    seen: Seen,
}

impl Clip {
    pub fn new(profile: (bool, Id), mark: &Bookmark, cut: bool) -> Self {
        Clip { profile, cut, seen: Seen::of(mark) }
    }

    pub fn source(&self, bookmarks: &[Bookmark]) -> Option<Id> {
        self.seen.id(bookmarks)
    }

    pub fn can_paste(&self, profile: (bool, Id), bookmarks: &[Bookmark], dest: Option<Id>) -> bool {
        self.profile == profile && self.source(bookmarks).is_some_and(|source| !dest.is_some_and(|d| subtree(bookmarks, source).contains(&d)))
    }

    pub fn paste(&self, store: &Store, profile: (bool, Id), dest: Option<Id>, at: i64) -> bool {
        let Ok(bookmarks) = store.bookmarks(profile.1) else { return false };
        match self.source(&bookmarks).filter(|_| self.can_paste(profile, &bookmarks, dest)) {
            Some(source) if self.cut => store.move_bookmark(source, dest).is_ok(),
            Some(source) => store.copy_bookmark_tree(profile.1, source, dest, at).is_ok(),
            None => false,
        }
    }
}

/// Writes what an editor holds, unless its bookmark or folder is no longer the one it opened on.
pub fn save(store: &Store, profile_id: Id, target: Option<Seen>, parent: Option<Seen>, title: &str, url: Option<&str>, at: i64) -> Result<(), store::Error> {
    store.batch(|db| {
        let marks = db.bookmarks(profile_id)?;
        let current = |seen: Seen| seen.id(&marks).ok_or(store::Error::Invalid("bookmark"));
        let parent = parent.map(current).transpose()?;
        match target.map(current).transpose()? {
            Some(id) => db.edit_bookmark(profile_id, id, title, url),
            None => db.add_bookmark(profile_id, parent, url, title, at).map(drop),
        }
    })
}

/// What a delete question was about: the chosen rows and everything that goes with them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doomed {
    chosen: HashSet<Id>,
    seen: HashSet<Seen>,
}

impl Doomed {
    pub fn new(bookmarks: &[Bookmark], ids: &HashSet<Id>) -> Self {
        let chosen: HashSet<Id> = bookmarks.iter().filter(|b| ids.contains(&b.id)).map(|b| b.id).collect();
        let inside = grow(bookmarks, chosen.clone());
        Doomed { chosen, seen: bookmarks.iter().filter(|b| inside.contains(&b.id)).map(Seen::of).collect() }
    }

    /// How many bookmarks and folders the delete removes.
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    /// The chosen rows that are still the ones asked about, to ask again with.
    pub fn chosen(&self, bookmarks: &[Bookmark]) -> HashSet<Id> {
        self.seen.iter().filter(|s| self.chosen.contains(&s.id)).filter_map(|s| s.id(bookmarks)).collect()
    }

    /// Deletes nothing and returns false when what would go differs from what was asked about.
    pub fn delete(&self, store: &Store, profile_id: Id) -> Result<bool, store::Error> {
        store.batch(|db| {
            let marks = db.bookmarks(profile_id)?;
            if Doomed::new(&marks, &self.chosen) != *self {
                return Ok(false);
            }
            for id in ordered(&marks, &self.chosen) {
                db.delete_bookmark(id)?;
            }
            Ok(true)
        })
    }
}

pub fn find<'a>(bookmarks: &'a [Bookmark], url: &str) -> Option<&'a Bookmark> {
    bookmarks.iter().find(|b| b.url.as_deref() == Some(url))
}

pub fn subtree(bookmarks: &[Bookmark], id: Id) -> HashSet<Id> {
    grow(bookmarks, HashSet::from([id]))
}

fn grow(bookmarks: &[Bookmark], mut inside: HashSet<Id>) -> HashSet<Id> {
    loop {
        let more: Vec<Id> = bookmarks.iter().filter(|b| !inside.contains(&b.id) && b.parent_id.is_some_and(|p| inside.contains(&p))).map(|b| b.id).collect();
        if more.is_empty() {
            return inside;
        }
        inside.extend(more);
    }
}

/// `ids` in their saved order.
pub fn ordered(bookmarks: &[Bookmark], ids: &HashSet<Id>) -> Vec<Id> {
    bookmarks.iter().filter(|b| ids.contains(&b.id)).map(|b| b.id).collect()
}

/// All of `ids`, in that order, at the end of `dest`; nothing moves when one of them cannot.
pub fn move_many(store: &Store, profile_id: Id, ids: &[Id], dest: Option<Id>) -> Result<(), store::Error> {
    store.batch(|db| {
        let marks = db.bookmarks(profile_id)?;
        let selected: HashSet<Id> = ids.iter().copied().collect();
        if selected.len() != ids.len() || ordered(&marks, &selected).len() != ids.len() {
            return Err(store::Error::Invalid("bookmark"));
        }
        for id in ids {
            db.move_bookmark(*id, dest)?;
        }
        Ok(())
    })
}

/// A dragged selection dropped on `target`; returns the folder it landed in.
pub fn drop_many(store: &Store, profile_id: Id, bookmarks: &[Bookmark], ids: &HashSet<Id>, target: Id, place: Place) -> Option<Option<Id>> {
    let row = bookmarks.iter().find(|b| b.id == target && !ids.contains(&target))?;
    let dest = match place {
        Place::Before | Place::After => row.parent_id,
        Place::Into | Place::First => Some(target),
    };
    let mut moved = ordered(bookmarks, ids);
    let siblings = bookmarks.iter().filter(|b| b.parent_id == dest && !ids.contains(&b.id)).map(|b| b.id);
    match place {
        Place::Into => {}
        Place::First => moved.extend(siblings),
        Place::Before | Place::After => moved.extend(siblings.skip_while(|id| *id != target).skip(usize::from(place == Place::After))),
    }
    move_many(store, profile_id, &moved, dest).ok().map(|()| dest)
}

/// Folders first, then by name.
pub fn sort_folder(store: &Store, profile_id: Id, bookmarks: &[Bookmark], folder: Option<Id>) -> bool {
    let mut items: Vec<&Bookmark> = bookmarks.iter().filter(|b| b.parent_id == folder).collect();
    items.sort_by_cached_key(|b| (b.url.is_some(), label(b).to_lowercase()));
    let ids: Vec<Id> = items.iter().map(|b| b.id).collect();
    ids.len() > 1 && move_many(store, profile_id, &ids, folder).is_ok()
}

/// Another browser's toolbar folder, left at the top level or inside an import's folder.
pub fn imported_toolbars(bookmarks: &[Bookmark]) -> Vec<Id> {
    let imports: HashSet<Id> = bookmarks.iter().filter(|r| r.parent_id.is_none() && r.title.starts_with("Imported from ")).map(|r| r.id).collect();
    bookmarks
        .iter()
        .filter(|m| m.url.is_none() && crate::bookmark_html::toolbar(&m.title) && m.parent_id.is_none_or(|p| imports.contains(&p)))
        .map(|m| m.id)
        .collect()
}

/// Brings what imported toolbar folders hold to the top level and removes the folders left empty.
pub fn restore_toolbar(store: &Store, profile_id: Id) -> Result<(), store::Error> {
    store.batch(|db| {
        let all = db.bookmarks(profile_id)?;
        let bars: HashSet<Id> = imported_toolbars(&all).into_iter().collect();
        for child in all.iter().filter(|m| m.parent_id.is_some_and(|p| bars.contains(&p))) {
            db.move_bookmark(child.id, None)?;
        }
        let kept: HashSet<Id> = all.iter().filter(|m| !bars.contains(&m.id)).filter_map(|m| m.parent_id).collect();
        let imports: HashSet<Id> = all.iter().filter(|m| bars.contains(&m.id)).filter_map(|m| m.parent_id).collect();
        bars.iter().chain(imports.difference(&kept)).try_for_each(|id| db.delete_bookmark(*id))
    })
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

    pub fn retain(&mut self, ids: &HashSet<Id>) {
        self.open.retain(|id| ids.contains(id));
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
    let parent = bookmarks.iter().find(|b| b.id == id)?.parent_id;
    let siblings: Vec<Id> = bookmarks.iter().filter(|b| b.parent_id == parent).map(|b| b.id).collect();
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

    fn page(db: &Store, p: Id, parent: Option<Id>, name: &str) -> Id {
        db.add_bookmark(p, parent, Some(&format!("https://{name}.test/")), name, 0).unwrap().id
    }

    fn titles(db: &Store, p: Id, folder: Option<Id>) -> Vec<String> {
        listed(&db.bookmarks(p).unwrap(), folder, "").iter().map(|b| b.title.clone()).collect()
    }

    #[test]
    fn the_bar_is_capped_and_opening_many_asks() {
        let marks: Vec<_> = (1..=BAR_SHOWN as Id + 3).map(|id| mark(id, None, None)).collect();
        assert_eq!(bar_items(&marks).len(), BAR_SHOWN);
        assert_eq!(bar_hidden(&marks), 3);
        assert_eq!(opening(vec![0; OPEN_ASK]), (vec![0; OPEN_ASK], false));
        assert_eq!(opening(vec![0; OPEN_ASK + 1]), (vec![0; OPEN_ASK + 1], true));
        assert_eq!(opening(vec![0; 2000]), (vec![0; OPEN_MAX], true));
    }

    #[test]
    fn many_move_sort_and_delete_together() {
        let (db, p) = store();
        let c = page(&db, p, None, "c");
        let a = page(&db, p, None, "a");
        let f = db.add_bookmark(p, None, None, "F", 0).unwrap().id;
        let b = page(&db, p, None, "b");
        let marks = db.bookmarks(p).unwrap();
        assert!(sort_folder(&db, p, &marks, None));
        assert_eq!(titles(&db, p, None), ["F", "a", "b", "c"]);
        let marks = db.bookmarks(p).unwrap();
        assert_eq!(drop_many(&db, p, &marks, &HashSet::from([a, c]), f, Place::Before), Some(None));
        assert_eq!(titles(&db, p, None), ["a", "c", "F", "b"]);
        assert!(move_many(&db, p, &[a, f], Some(f)).is_err());
        assert_eq!(titles(&db, p, Some(f)), Vec::<String>::new());
        move_many(&db, p, &[a, b], Some(f)).unwrap();
        let marks = db.bookmarks(p).unwrap();
        let doomed = Doomed::new(&marks, &HashSet::from([f, a, 999]));
        assert_eq!(doomed.len(), 3);
        assert!(doomed.delete(&db, p).unwrap());
        assert_eq!(titles(&db, p, None), ["c"]);
    }

    #[test]
    fn imported_toolbars_come_to_the_top() {
        let (db, p) = store();
        let root = db.add_bookmark(p, None, None, "Imported from Arc", 0).unwrap().id;
        let bar = db.add_bookmark(p, Some(root), None, "Bookmarks Bar", 0).unwrap().id;
        page(&db, p, Some(bar), "a");
        let mixed = db.add_bookmark(p, None, None, "Imported from Chrome", 0).unwrap().id;
        page(&db, p, Some(mixed), "beside");
        let second = db.add_bookmark(p, Some(mixed), None, "Bookmarks Bar", 0).unwrap().id;
        page(&db, p, Some(second), "b");
        let own = db.add_bookmark(p, None, None, "Mine", 0).unwrap().id;
        db.add_bookmark(p, Some(own), None, "Bookmarks Bar", 0).unwrap();
        restore_toolbar(&db, p).unwrap();
        assert_eq!(titles(&db, p, None), ["Imported from Chrome", "Mine", "a", "b"]);
        assert_eq!((titles(&db, p, Some(mixed)), titles(&db, p, Some(own))), (vec!["beside".to_owned()], vec!["Bookmarks Bar".to_owned()]));
    }

    #[test]
    fn a_reused_id_is_not_what_was_cut() {
        let (db, p) = store();
        let old = db.add_bookmark(p, None, Some("https://a.test/"), "A", 1).unwrap();
        let folder = db.add_bookmark(p, None, None, "F", 1).unwrap().id;
        let cut = Clip::new((false, p), &old, true);
        db.delete_bookmark(folder).unwrap();
        db.delete_bookmark(old.id).unwrap();
        let new = db.add_bookmark(p, None, Some("https://b.test/"), "B", 2).unwrap();
        assert_eq!(new.id, old.id);
        assert!(!cut.paste(&db, (false, p), None, 3));
        let copy = Clip::new((false, p), &new, false);
        assert!(!copy.paste(&db, (false, p + 1), None, 3));
        assert!(copy.paste(&db, (false, p), None, 3));
        assert_eq!(titles(&db, p, None), ["B", "B"]);
    }

    #[test]
    fn edits_stay_in_their_profile_and_take_only_web_addresses() {
        let (db, p) = store();
        let other = db.create_profile("Other", "other", false).unwrap().id;
        let a = page(&db, p, None, "a");
        assert!(db.edit_bookmark(other, a, "X", Some("https://x.test/")).is_err());
        assert!(db.edit_bookmark(p, a, "X", None).is_err());
        db.edit_bookmark(p, a, "X", Some("https://x.test/")).unwrap();
        assert_eq!(titles(&db, p, None), ["X"]);
        assert!(accepts_url("https://a.test/", None));
        assert!(!accepts_url("file:///etc/passwd", None));
        assert!(!accepts_url("javascript:1", Some("https://a.test/")));
        assert!(accepts_url("file:///x", Some("file:///x")));
    }

    #[test]
    fn bar_keeps_root_order_and_leaves_children_inside_folders() {
        let marks = [mark(4, None, None), mark(2, Some(4), None), mark(3, Some(2), Some("https://nested.test")), mark(1, None, Some("https://example.org/"))];
        let items = bar_items(&marks);
        assert_eq!(items.iter().map(|m| m.id).collect::<Vec<_>>(), [4, 1]);
        assert_eq!(items[0].title, NEW_FOLDER);
        assert_eq!(items[1].title, "example.org");
        assert_eq!(items[1].url, marks[3].url);
        assert!(bar_items(&[]).is_empty());
    }

    #[test]
    fn bar_drag_copy_and_edit_preserve_nested_order() {
        let (db, p) = store();
        let a = db.add_bookmark(p, None, None, "A", 0).unwrap().id;
        let b = db.add_bookmark(p, Some(a), None, "B", 0).unwrap().id;
        let c = db.add_bookmark(p, Some(b), Some("https://a.test"), "C", 0).unwrap().id;
        assert!(db.copy_bookmark_tree(p, a, Some(b), 0).is_err());
        assert_eq!(db.bookmarks(p).unwrap().len(), 3);
        db.copy_bookmark_tree(p, b, None, 0).unwrap();
        db.edit_bookmark(p, c, "D", Some("https://d.test")).unwrap();
        assert!(drop_bookmark(&db, &db.bookmarks(p).unwrap(), b, a, Place::Before));
        let marks = db.bookmarks(p).unwrap();
        assert_eq!(bar_items(&marks).iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), ["B", "A", "B"]);
        assert_eq!(marks.iter().find(|m| m.id == c).unwrap().parent_id, Some(b));
        assert_eq!(marks.iter().find(|m| m.title == "C").unwrap().url.as_deref(), Some("https://a.test"));
        for _ in 0..30 {
            db.add_bookmark(p, None, None, "X", 0).unwrap();
        }
        assert_eq!(bar_items(&db.bookmarks(p).unwrap()).len(), 33);
    }

    #[test]
    fn a_replaced_bookmark_is_neither_saved_over_nor_deleted() {
        let (db, p) = store();
        let old = db.add_bookmark(p, None, Some("https://a.test/"), "A", 1).unwrap();
        let seen = Seen::of(&old);
        let doomed = Doomed::new(&db.bookmarks(p).unwrap(), &HashSet::from([old.id]));
        db.delete_bookmark(old.id).unwrap();
        let new = db.add_bookmark(p, None, Some("https://b.test/"), "B", 2).unwrap();
        assert_eq!(new.id, old.id);
        assert!(save(&db, p, Some(seen), None, "X", Some("https://x.test/"), 3).is_err());
        assert!(!doomed.delete(&db, p).unwrap());
        assert!(doomed.chosen(&db.bookmarks(p).unwrap()).is_empty());
        assert_eq!(titles(&db, p, None), ["B"]);
        save(&db, p, Some(Seen::of(&new)), None, "C", Some("https://c.test/"), 3).unwrap();
        assert_eq!(titles(&db, p, None), ["C"]);
    }

    #[test]
    fn a_folder_that_changed_since_the_question_is_asked_about_again() {
        let (db, p) = store();
        let folder = db.add_bookmark(p, None, None, "F", 1).unwrap().id;
        let child = page(&db, p, Some(folder), "a");
        let ask = || Doomed::new(&db.bookmarks(p).unwrap(), &HashSet::from([folder]));
        let before = ask();
        page(&db, p, Some(folder), "b");
        assert!(!before.delete(&db, p).unwrap());
        assert_eq!(ask().len(), 3);
        let before = ask();
        db.move_bookmark(child, None).unwrap();
        assert!(!before.delete(&db, p).unwrap());
        assert_eq!(db.bookmarks(p).unwrap().len(), 3);
        assert!(ask().delete(&db, p).unwrap());
        assert_eq!(titles(&db, p, None), ["a"]);
    }

    #[test]
    fn the_folder_pane_nests_and_shows_addresses_without_their_user() {
        let marks = [mark(1, None, None), mark(4, None, None), mark(2, Some(1), None), mark(3, Some(1), Some("https://a.test/"))];
        assert_eq!(
            folder_rows(&marks).iter().map(|(f, depth)| (f.map(|f| f.id), *depth)).collect::<Vec<_>>(),
            [(None, 0), (Some(1), 1), (Some(2), 2), (Some(4), 1)]
        );
        assert_eq!(shown_url("https://bank.com@evil.test/x\u{202e}y"), "evil.test/x%E2%80%AEy");
        assert_eq!(shown_url("javascript:1"), "javascript:1");
    }

    fn mark(id: Id, parent_id: Option<Id>, url: Option<&str>) -> Bookmark {
        Bookmark { id, profile_id: 1, parent_id, url: url.map(String::from), title: String::new(), position: 0, created_at: id }
    }

    #[test]
    fn a_reused_id_is_not_the_same_bookmark() {
        let (db, p) = store();
        let kept = page(&db, p, None, "kept");
        let old = page(&db, p, None, "old");
        let before = db.bookmarks(p).unwrap();
        db.delete_bookmark(old).unwrap();
        assert_eq!(db.add_bookmark(p, None, Some("https://new.test/"), "new", 1).unwrap().id, old);
        let mut selected = HashSet::from([kept, old]);
        let same = unchanged(&before, &db.bookmarks(p).unwrap());
        selected.retain(|id| same.contains(id));
        assert_eq!(selected, HashSet::from([kept]));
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
