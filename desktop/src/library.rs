// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bookmarks, history, downloads and the import from other browsers: what the shell does with the
//! core's rules for them. `view` draws them in the card in place of the page.

mod browsers;
pub mod downloads;
pub mod easel;
pub mod editor;
pub mod entries;
pub mod frame;
mod hands;
mod history;
mod import;
mod map;
pub mod marks;
mod memory;
mod notebook;
pub mod quick_links;
mod shots;
pub mod snippets;
pub mod view;
mod wall;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use browser_core::bookmarks::{self, Place};
use browser_core::history_days::{self, WeekDay};
use browser_core::library::{self as core_library, HistoryRange, Ring};
use browser_core::system_screenshots::Shot;
use browser_core::tabs::{TabKey, holds_address};
use rune::TextEdit;
use store::{Bookmark, Id};

use crate::state::{State, now};

pub use import::Import;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    History,
    Bookmarks,
    Downloads,
    Notes,
    Snippets,
    Easels,
    Snapshots,
    Memory,
    Import,
}

impl Shelf {
    pub const ALL: [Shelf; 9] =
        [Shelf::History, Shelf::Bookmarks, Shelf::Downloads, Shelf::Notes, Shelf::Snippets, Shelf::Easels, Shelf::Snapshots, Shelf::Memory, Shelf::Import];

    pub fn label(self) -> &'static str {
        match self {
            Shelf::History => "History",
            Shelf::Bookmarks => "Bookmarks",
            Shelf::Downloads => "Downloads",
            Shelf::Notes => "Notes",
            Shelf::Snippets => "Snippets",
            Shelf::Easels => "Easels",
            Shelf::Snapshots => "Snapshots",
            Shelf::Memory => "Memory",
            Shelf::Import => "Import",
        }
    }
}

/// A download saving or paused; one that ended is in the store's list.
pub struct Transfer {
    /// Tells it apart from another engine's or profile's download with the same `id`.
    pub serial: u64,
    /// The profile it belongs to, private or not.
    pub profile: (bool, Id),
    pub id: u64,
    /// Saved by Chromium's own profile rather than the WebKit store.
    pub chromium: bool,
    pub path: PathBuf,
    pub done: u64,
    pub total: Option<u64>,
    pub paused: bool,
    pub started: i64,
    /// When it last began or went on, and how much was saved then.
    pub since: (Instant, u64),
    /// Where it may be tried again from should it fail.
    pub retry: Option<url::Url>,
    /// The store of the space it came from, when that keeps its own (`Space::data_store_uuid`).
    pub store: Option<String>,
}

/// The store a failed download came from (`Transfer::store`) and its address, after its profile, file
/// and start.
type Failed = ((bool, Id), String, i64, Option<String>, String);

/// One line of a shelf, built when what it shows changes.
pub enum Row {
    Heading(&'static str),
    Folder {
        id: Id,
        title: String,
        /// The addresses of its first pages, and how many more things it holds.
        first: Vec<String>,
        more: usize,
        note: String,
    },
    Page {
        url: String,
        title: String,
        detail: String,
        mark: Id,
    },
    /// A day of the history and one of its parts, over their visits.
    Day {
        start: i64,
        name: &'static str,
        note: String,
    },
    Part(i64, &'static str),
    /// A page visited; without a note it is a further one of the site above it.
    Visit {
        url: String,
        title: String,
        clock: String,
        note: Option<String>,
    },
    Transfer(u64),
    Download {
        row: store::Download,
        name: String,
        note: String,
        warns: bool,
        missing: bool,
        when: String,
    },
    /// A screenshot the system saved, and when.
    Shot(Shot, String),
    Source(usize),
    /// A note, snippet, easel or snapshot.
    Entry {
        id: Id,
        title: String,
        detail: String,
        icon: &'static str,
    },
    /// An open tab and what its page costs.
    Tab {
        key: TabKey,
        url: String,
        title: String,
        detail: String,
    },
    Note(String),
}

type Stamp = (Shelf, Option<(bool, Id)>, Option<Id>, String, (i64, (i64, i64)), u64, (usize, usize));
/// The menu bar's bookmarks, and its recent pages by title and address.
type Marks = ((bool, Id), (i64, (i64, i64)), Rc<Vec<Bookmark>>);

#[derive(Default)]
pub struct Library {
    /// The shelf shown in place of the page.
    pub shelf: Option<Shelf>,
    pub query: TextEdit,
    pub folder: Option<Id>,
    /// The one day of the history shown, by its start; none shows them all.
    pub day: Option<i64>,
    /// The last seven days, as the history's page counts them.
    pub week: Vec<WeekDay>,
    pub renaming: Option<(Id, TextEdit)>,
    /// How wide the page was drawn last.
    pub room: Option<f32>,
    /// The shelf shown last, where Show Library goes back to.
    last: Option<Shelf>,
    pub rows: Vec<Row>,
    /// The row the arrow keys are on.
    pub picked: Option<usize>,
    stamp: Option<Stamp>,
    marks: RefCell<Option<Marks>>,
    pub transfers: Vec<Transfer>,
    /// Counts transfers started and ended; also the newest one's `serial`.
    transfers_changed: u64,
    /// Whose download was saved last, and when, until its check mark goes.
    saved: Option<((bool, Id), Instant)>,
    /// What this window's ring last showed.
    ring: Option<Ring>,
    pub import: Import,
    archived: Option<std::time::Instant>,
    /// The note, snippet or quick link being written.
    pub editing: Option<editor::Editor>,
    /// The note open last, which lies beside the list again.
    note: Option<Id>,
    /// Takes an edit that arrives after its field is gone.
    nowhere: TextEdit,
    easel: Option<easel::Canvas>,
    wall: wall::Wall,
    hands: hands::Hands,
    pub memory: memory::Memory,
    shots: shots::Shots,
    /// The bookmark being dragged in its list.
    pub drag: Option<marks::MarkDrag>,
    /// Failed downloads tried again, by profile, address and entry: each entry goes once its file
    /// is on its way.
    retried: Vec<((bool, Id), String, Id)>,
    /// The downloads that failed in this run.
    failed: Vec<Failed>,
    /// Chromium's downloads that failed with their store, which may still report.
    let_go: Vec<u64>,
    /// The downloads stopped with their profile or its store, and whether the profile was still there to reach them.
    #[cfg(test)]
    pub stopped: RefCell<Vec<(u64, bool)>>,
}

/// A field holding `text`, all of it selected, ready for typing.
fn selected(text: String) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_selection(0, edit.text.len());
    edit.focused = true;
    edit
}

impl Library {
    /// Keeps in place what every window shares (transfers, a running import)
    /// when the rest changes hands with `other`.
    pub fn share(&mut self, other: &mut Library) {
        use std::mem::swap;
        swap(&mut self.transfers, &mut other.transfers);
        swap(&mut self.transfers_changed, &mut other.transfers_changed);
        swap(&mut self.saved, &mut other.saved);
        swap(&mut self.import, &mut other.import);
        swap(&mut self.archived, &mut other.archived);
        swap(&mut self.retried, &mut other.retried);
        swap(&mut self.failed, &mut other.failed);
        #[cfg(test)]
        swap(&mut self.stopped, &mut other.stopped);
    }
}

impl State {
    /// The profile's bookmarks, read again only when they changed. In a private space they are
    /// the private store's, which nothing on disk ever sees.
    pub fn bookmarks(&self) -> Rc<Vec<Bookmark>> {
        let Some((private, id)) = self.model.profile() else { return Rc::default() };
        let store = self.core.store(private);
        let signature = store.bookmarks_signature(id).unwrap_or_default();
        let mut cached = self.library.marks.borrow_mut();
        if let Some((_, _, marks)) = cached.as_ref().filter(|(p, s, _)| (*p, *s) == ((private, id), signature)) {
            return marks.clone();
        }
        let marks = Rc::new(store.bookmarks(id).unwrap_or_default());
        *cached = Some(((private, id), signature, marks.clone()));
        marks
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        bookmarks::find(&self.bookmarks(), url).is_some()
    }

    /// Bookmarks the tab's page, or takes its bookmark away.
    pub fn toggle_bookmark(&mut self, key: TabKey) {
        let (Some(profile), Some(t)) = (self.profile_of(key), self.model.tab(key)) else { return };
        let (url, title) = (t.url.clone(), t.title.clone());
        self.flip_bookmark(profile, &url, &title);
    }

    /// Bookmarks a page of the shown profile, or takes its bookmark away.
    pub fn flip_bookmark(&mut self, (private, profile): (bool, Id), url: &str, title: &str) {
        if url.is_empty() {
            return;
        }
        let marks = self.bookmarks();
        let store = self.core.store(private);
        if let Some(found) = bookmarks::find(&marks, url) {
            return self.delete_bookmark(found.id);
        }
        if let Some(id) = bookmarks::bookmark(store, profile, &marks, url, title, now()) {
            self.offer("Bookmarked", "Edit", move |s, _| {
                s.library.folder = None;
                s.show_shelf(Shelf::Bookmarks);
                s.rename_mark(id);
            });
        }
    }

    /// Bookmarks the tab's page and leaves one it has alone.
    pub fn keep_bookmark(&mut self, key: TabKey) {
        let (Some((private, profile)), Some(t)) = (self.profile_of(key), self.model.tab(key)) else { return };
        let marks = self.bookmarks();
        if bookmarks::find(&marks, &t.url).is_some() {
            return self.show_toast("Already in your bookmarks");
        }
        match bookmarks::bookmark(self.core.store(private), profile, &marks, &t.url, &t.title, now()) {
            Some(id) => self.offer("Bookmarked", "Undo", move |s, _| drop(s.core.store(private).delete_bookmark(id))),
            None => self.warn("The page could not be bookmarked"),
        }
    }

    pub fn save_for_later(&mut self, key: TabKey) {
        let (Some((private, profile)), Some(t)) = (self.profile_of(key), self.model.tab(key)) else { return };
        let saved = !t.url.is_empty() && bookmarks::save_for_later(self.core.store(private), profile, &self.bookmarks(), &t.url, &t.title, now());
        let (tone, text) = browser_core::toast::reading_list(saved);
        self.tell(tone, text);
    }

    /// Bookmarks every tab of the space in a new folder.
    pub fn bookmark_all(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        let pages: Vec<(String, String)> = self.model.tabs.iter().filter(|t| !t.url.is_empty()).map(|t| (t.title.clone(), t.url.clone())).collect();
        if pages.is_empty() {
            return self.show_toast("No tabs to bookmark");
        }
        let store = self.core.store(private);
        if let Some(folder) = bookmarks::bookmark_all(store, profile, pages.iter().map(|(t, u)| (t.as_str(), u.as_str())), now()) {
            self.offer(format!("{} bookmarked", browser_core::space_share::plural(pages.len(), "tab")), "Show", move |s, _| {
                s.show_shelf(Shelf::Bookmarks);
                s.open_folder(Some(folder));
            });
        }
    }

    pub fn new_mark_folder(&mut self) {
        if !self.library.query.text.trim().is_empty() {
            self.open_folder(self.library.folder);
        }
        let Some((private, profile)) = self.model.profile() else { return };
        if let Some(id) = bookmarks::new_folder(self.core.store(private), profile, self.library.folder, now()) {
            self.rename_mark(id);
        }
    }

    /// Shows the folder `id` is in on the Bookmarks page, unless its row is there already: names are
    /// typed in it.
    pub fn show_mark(&mut self, id: Id) {
        let row = |r: &Row| matches!(r, Row::Folder { id: mark, .. } | Row::Page { mark, .. } if *mark == id);
        if self.library.shelf != Some(Shelf::Bookmarks) || !self.library.rows.iter().any(row) {
            let parent = self.bookmarks().iter().find(|b| b.id == id).and_then(|b| b.parent_id);
            self.show_shelf(Shelf::Bookmarks);
            self.open_folder(parent);
        }
    }

    pub fn rename_mark(&mut self, id: Id) {
        let Some(title) = self.bookmarks().iter().find(|b| b.id == id).map(|b| b.title.clone()) else { return };
        self.library.query.focused = false;
        self.library.renaming = Some((id, selected(title)));
    }

    pub fn end_mark_rename(&mut self) {
        let Some((id, edit)) = self.library.renaming.take() else { return };
        let title = browser_core::text::clean_title(&edit.text);
        if !title.is_empty() && !self.rename_entry(id, &title) {
            self.core.store(self.model.private()).rename_bookmark(id, &title).ok();
        }
    }

    /// The same for Return or Escape in the name: the keyboard stays on what was named, wherever its
    /// new name or date sorts it.
    pub(super) fn leave_mark_rename(&mut self, save: bool, tx: &mut rune::Tx) {
        let Some(id) = self.library.renaming.as_ref().map(|(id, _)| *id) else { return };
        if save {
            self.end_mark_rename();
        }
        self.library.renaming = None;
        self.refresh_library();
        let kind = if self.library.shelf.is_some_and(Shelf::holds_entries) { "entry" } else { "mark" };
        tx.focus(format!("{kind}-{id}-row"), true);
    }

    /// Deletes a bookmark or an empty folder at once, with Undo; a folder with something in it is
    /// asked about first (`menus::more::delete_folder`).
    pub fn delete_bookmark(&mut self, id: Id) {
        let marks = self.bookmarks();
        let Some(mark) = marks.iter().find(|b| b.id == id).cloned() else { return };
        let private = self.model.private();
        let store = self.core.store(private);
        if store.delete_bookmark(id).is_err() {
            return;
        }
        if mark.url.is_none() {
            return;
        }
        let after = marks.iter().filter(|b| b.parent_id == mark.parent_id).skip_while(|b| b.id != id).nth(1).map(|b| b.id);
        self.offer("Bookmark removed", "Undo", move |s, _| {
            let store = s.core.store(private);
            if let Ok(back) = store.add_bookmark(mark.profile_id, mark.parent_id, mark.url.as_deref(), &mark.title, mark.created_at) {
                store.place_bookmark(back.id, mark.parent_id, after).ok();
            }
        });
    }

    pub fn move_mark(&mut self, id: Id, parent: Option<Id>) {
        self.core.store(self.model.private()).move_bookmark(id, parent).ok();
    }

    pub fn step_mark(&mut self, id: Id, up: bool, step: crate::menus::more::Step) {
        let marks = self.bookmarks();
        if let Some((target, place)) = step(&marks, id, up) {
            self.place_mark(&marks, id, target, place);
        }
    }

    fn place_mark(&self, marks: &[Bookmark], id: Id, target: Id, place: Place) {
        bookmarks::drop_bookmark(self.core.store(self.model.private()), marks, id, target, place);
    }

    pub fn open_folder(&mut self, folder: Option<Id>) {
        self.library.folder = folder;
        self.library.query = TextEdit::new("");
        self.library.query.focused = true;
        self.library.picked = None;
        self.refresh_library();
    }

    /// Shows a shelf in place of the page, its search field ready for typing.
    pub fn show_shelf(&mut self, shelf: Shelf) {
        self.close_overlays();
        self.start.focused = false;
        self.leave_editor();
        self.library.easel = None;
        (self.library.shelf, self.library.last) = (Some(shelf), Some(shelf));
        self.library.renaming = None;
        match shelf {
            Shelf::Import => {
                self.library.import.find();
                self.library.import.draw_icons(self.engine.waker.clone());
            }
            Shelf::Memory => self.library.memory.open(),
            Shelf::Downloads | Shelf::Snapshots => self.read_shots(),
            _ => {}
        }
        self.library.day = None;
        self.open_folder(None);
        self.keep_note_open();
    }

    /// The library where it was left, or away again.
    pub fn toggle_library(&mut self) {
        let last = self.library.last.unwrap_or(Shelf::History);
        self.toggle_shelf(self.library.shelf.unwrap_or(last));
    }

    pub fn show_reading_list(&mut self) {
        let Some(folder) = bookmarks::reading_list(&self.bookmarks()) else { return self.show_toast("The reading list is empty") };
        self.show_shelf(Shelf::Bookmarks);
        self.open_folder(Some(folder));
    }

    /// The shortcut of the shelf already shown puts the page back.
    pub fn toggle_shelf(&mut self, shelf: Shelf) {
        if self.library.shelf == Some(shelf) {
            self.close_shelf();
        } else {
            self.show_shelf(shelf);
        }
    }

    /// Puts the page back; whether a shelf was open.
    pub fn close_shelf(&mut self) -> bool {
        let editing = self.leave_editor();
        self.library.easel = None;
        self.library.drag = None;
        self.library.renaming = None;
        self.library.stamp = None;
        self.library.rows.clear();
        self.library.shelf.take().is_some() || editing
    }

    /// The newest pages of the profile's history, for the History menu: title and address.
    pub fn recent_pages(&self) -> Vec<(String, String)> {
        let Some((private, profile)) = self.model.profile() else { return Vec::new() };
        let pages = self.core.store(private).history(profile, bookmarks::RECENT).unwrap_or_default();
        pages.into_iter().map(|h| (bookmarks::title_or_host(&h.title, &h.url), h.url)).collect()
    }

    pub fn remove_visit(&mut self, url: &str) {
        let Some((private, profile)) = self.model.profile() else { return };
        core_library::remove_visit(self.core.store(private), profile, url).ok();
        self.each_window(|s| {
            s.model.closed_tabs.forget_address(private, profile, url);
            for (key, page) in &s.pages {
                if s.profile_of(*key) == Some((private, profile)) && page.interaction_state().is_some_and(|state| holds_address(&state, url)) {
                    page.cleared.set(true);
                }
            }
        });
    }

    pub fn clear_history(&mut self, range: HistoryRange) {
        let Some((private, profile)) = self.model.profile() else { return };
        let open = self.read_open_icons((private, profile));
        if core_library::clear_history(self.core.store(private), profile, range, now()).is_err() {
            return self.show_toast("The history could not be cleared");
        }
        self.each_window(|s| {
            let of = |key: &TabKey| s.profile_of(*key) == Some((private, profile));
            s.pages.iter().filter(|(key, _)| of(key)).for_each(|(_, page)| page.cleared.set(true));
            // Closed tabs carry no time, so a shorter range forgets them too rather than keep a page
            // the user meant to clear.
            s.model.closed_tabs.clear_profile(private, profile);
        });
        self.keep_icons((private, profile), open);
        self.save_recent();
        self.show_toast("History cleared");
    }

    /// The downloads of the shown space's profile still running.
    pub fn transfers(&self) -> impl Iterator<Item = &Transfer> {
        let profile = self.model.profile();
        self.library.transfers.iter().filter(move |t| Some(t.profile) == profile)
    }

    /// The ring around the downloads' button, for the shown profile's downloads.
    pub fn download_ring(&self) -> Option<Ring> {
        let saved = self.library.saved.filter(|(profile, _)| Some(*profile) == self.model.profile()).map(|(_, at)| at.elapsed());
        core_library::ring(self.transfers().filter(|t| !t.paused).map(|t| (t.done, t.total)), saved)
    }

    /// Follows the downloads with the ring, and takes the check mark away once it was seen; true when
    /// the ring changed.
    pub fn poll_ring(&mut self, tx: &mut rune::Tx) -> bool {
        if let Some((_, at)) = self.library.saved {
            match core_library::SAVED_FOR.checked_sub(at.elapsed()).filter(|left| !left.is_zero()) {
                Some(left) => tx.wake_after(left),
                None => self.library.saved = None,
            }
        }
        let ring = self.download_ring();
        let changed = std::mem::replace(&mut self.library.ring, ring) != ring;
        if changed && !self.still() {
            tx.animated();
        }
        changed
    }

    /// Whether a download of the profile's WebKit store is saving or paused.
    pub fn saves_in(&self, profile: (bool, Id)) -> bool {
        self.library.transfers.iter().any(|t| t.profile == profile && !t.chromium)
    }

    /// Ends the list of running downloads of the profiles `of` names. Private ones are stopped, as
    /// nothing reaches them once their profile's runtime is gone, and so are Chromium's; the others run on unseen.
    pub fn forget_transfers(&mut self, of: impl Fn((bool, Id)) -> bool) {
        crate::web::settle_downloads(self, &of);
        self.engine.end_downloads(&of);
        for t in self.library.transfers.iter().filter(|t| (t.profile.0 || t.chromium) && of(t.profile)) {
            self.steer(t.serial, engine::osr::cancel_download, crate::native::DataStore::cancel_download);
            #[cfg(test)]
            {
                let there = self.model.agent_profile == Some(t.profile.1) || self.core.store(t.profile.0).spaces(t.profile.1).is_ok_and(|s| !s.is_empty());
                self.library.stopped.borrow_mut().push((t.id, there));
            }
        }
        let l = &mut self.library;
        l.transfers.retain(|t| !of(t.profile));
        l.retried.retain(|(profile, ..)| !of(*profile));
        l.failed.retain(|(profile, ..)| !of(*profile));
        l.saved.take_if(|(profile, _)| of(*profile));
        l.transfers_changed += 1;
    }

    /// The shown profile's list, with the addresses only this run knows.
    pub fn saved_downloads(&self) -> Vec<store::Download> {
        let mut rows = self.stored_downloads();
        for d in rows.iter_mut().filter(|d| d.state == "failed" && d.url.is_empty()) {
            d.url = self.failed_here(d).map(|(.., url)| url.clone()).unwrap_or_default();
        }
        rows
    }

    fn stored_downloads(&self) -> Vec<store::Download> {
        self.model.profile().and_then(|(private, id)| self.core.store(private).downloads(id).ok()).unwrap_or_default()
    }

    fn failed_here(&self, d: &store::Download) -> Option<&Failed> {
        let profile = self.model.profile()?;
        self.library.failed.iter().rev().find(|(p, path, started, ..)| (*p, path, *started) == (profile, &d.path, d.started_at))
    }

    fn steer(&self, serial: u64, chromium: fn(u64), webkit: fn(&crate::native::DataStore, u64)) {
        let Some(t) = self.library.transfers.iter().find(|t| t.serial == serial) else { return };
        if t.chromium {
            chromium(t.id);
        } else {
            if let Some(rt) = self.core.profiles.borrow().get(&t.profile) {
                rt.stores().for_each(|data| webkit(data, t.id));
            }
            self.core.retired_stores.borrow().iter().for_each(|data| webkit(data, t.id));
        }
    }

    pub fn pause_or_resume(&mut self, serial: u64) {
        if self.library.transfers.iter().any(|t| t.serial == serial && t.paused) {
            self.steer(serial, engine::osr::resume_download, crate::native::DataStore::resume_download);
        } else {
            self.steer(serial, engine::osr::pause_download, crate::native::DataStore::pause_download);
        }
    }

    pub fn cancel_transfer(&mut self, serial: u64) {
        self.steer(serial, engine::osr::cancel_download, crate::native::DataStore::cancel_download);
    }

    pub fn remove_download(&mut self, id: Id) {
        if let Some((private, profile)) = self.model.profile() {
            self.core.store(private).delete_download(profile, id).ok();
        }
    }

    /// The page of this window a download the profile asks for goes through, the one in front first,
    /// of those `fits` takes.
    pub fn saving_page(&self, profile: (bool, Id), fits: impl Fn(&crate::web::Page) -> bool) -> Option<&crate::web::Page> {
        let tabs = self.model.active.into_iter().chain(self.pages.keys().copied());
        tabs.filter(|k| self.profile_of(*k) == Some(profile) && self.agent_gate(*k).is_none()).filter_map(|k| self.pages.get(&k)).find(|page| fits(page))
    }

    /// Downloads a failed entry's file again through the download checks of a tab with the sign-ins
    /// it was first asked for with, in any window.
    pub fn retry_download(&mut self, failed: &store::Download) {
        let (Some(url), Some(profile)) = (core_library::retry(failed), self.model.profile()) else { return };
        let spaces = self.core.store(profile.0).space_stores(profile.1).unwrap_or_default();
        let store = match core_library::retry_store(self.failed_here(failed).map(|(.., store, _)| store), &spaces) {
            Ok(store) => store,
            Err(why) => return self.hold_warning(why),
        };
        let mut saved = None;
        self.in_window(
            |s| s.saving_page(profile, |page| page.store == store).is_some(),
            |s| saved = s.saving_page(profile, |page| page.store == store).map(|page| page.save(&url)),
        );
        match saved {
            Some(Ok(())) => self.library.retried.push((profile, url.into(), failed.id)),
            Some(Err(why)) => {
                self.show_toast(format!("Download failed: {why}"));
                self.hold_toast();
            }
            None => {
                self.show_toast(if spaces.is_empty() {
                    "Open a page in this profile to try the download again."
                } else {
                    "Open a page in the space this download came from to try it again."
                });
                self.hold_toast();
            }
        }
    }

    /// Takes the failed entry `url` was tried again from off the list.
    fn settle_retry(&mut self, profile: (bool, Id), url: &str) {
        // HTTPS may have replaced HTTP on the way.
        let place = |url: &str| url.split_once("://").map(|(_, rest)| rest.to_owned());
        let tried = self.library.retried.iter().position(|(p, tried, _)| *p == profile && place(tried) == place(url));
        if let Some((_, _, id)) = tried.map(|i| self.library.retried.swap_remove(i)) {
            self.core.store(profile.0).delete_download(profile.1, id).ok();
        }
    }

    /// Empties the list, never the folder; Undo puts the rows back.
    pub fn clear_downloads(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        let rows = self.stored_downloads();
        if rows.is_empty() || self.core.store(private).clear_downloads(profile).is_err() {
            return;
        }
        self.offer("Downloads list cleared", "Undo", move |s, _| s.core.restore_downloads(private, profile, &rows));
    }

    fn record_download(&mut self, (private, profile): (bool, Id), url: &str, path: &Path, state: &str, started: i64) {
        if self.core.keeps_record_since(private, profile, started) {
            self.core.store(private).add_download(profile, url, &path.to_string_lossy(), state, started).ok();
        }
    }

    fn list_failed(&mut self, t: Transfer) {
        let url = t.retry.map(String::from).unwrap_or_default();
        // No later run knows which space's sign-ins it needs, so none gets its address.
        let kept = if t.store.is_some() { "" } else { &url };
        self.record_download(t.profile, kept, &t.path, "failed", t.started);
        self.library.failed.push((t.profile, t.path.to_string_lossy().into_owned(), t.started, t.store, url));
    }

    /// Stops the profile's Chromium downloads and lists them as failed: their store is about to end, or the profile leaves it.
    /// With `shared` those in a store of their space's own go on.
    pub fn fail_transfers(&mut self, profile: (bool, Id), shared: bool) {
        let goes = |t: &mut Transfer| t.profile == profile && t.chromium && !(shared && t.store.is_some());
        let stopped: Vec<Transfer> = self.library.transfers.extract_if(.., goes).collect();
        if stopped.is_empty() {
            return;
        }
        // Chromium still reports them until they have ended; pages opened from here on report anew.
        let muted = !crate::native::WEBKIT && !shared;
        if muted {
            self.engine.end_downloads(|p| p == profile);
        }
        self.library.transfers_changed += 1;
        for t in stopped {
            engine::osr::cancel_download(t.id);
            if !muted {
                self.library.let_go.push(t.id);
            }
            #[cfg(test)]
            self.library.stopped.borrow_mut().push((t.id, true));
            self.list_failed(t);
        }
        self.show_toast("A download was stopped. Start it again from its page.");
        self.hold_toast();
    }

    /// Lists what still runs as failed: Tarn quits, and no later start goes on with it.
    pub fn fail_rest(&mut self) {
        crate::web::settle_downloads(self, |_| true);
        self.engine.end_downloads(|_| true);
        std::mem::take(&mut self.library.transfers).into_iter().for_each(|t| self.list_failed(t));
    }

    /// Follows one download from start to end; whatever ends it goes to the profile's list.
    pub fn download_event(&mut self, profile: (bool, Id), chromium: bool, e: engine::Event) {
        use engine::Event as E;
        let ended = |s: &mut State, id: u64| {
            crate::native::close_retired(&s.core);
            let at = s.library.transfers.iter().position(|t| (t.profile, t.chromium, t.id) == (profile, chromium, id))?;
            s.library.transfers_changed += 1;
            Some(s.library.transfers.remove(at))
        };
        self.tell_download(profile, &e);
        match e {
            E::DownloadProgress { id, retry, path, done, total, paused } => {
                let known = self.library.transfers.iter_mut().find(|t| (t.profile, t.chromium, t.id) == (profile, chromium, id));
                match known {
                    Some(t) => {
                        if t.paused && !paused {
                            t.since = (Instant::now(), done);
                        }
                        (t.path, t.done, t.total, t.paused) = (path, done, total, paused);
                    }
                    None if chromium && self.library.let_go.contains(&id) => {}
                    None => {
                        self.library.transfers_changed += 1;
                        let serial = self.library.transfers_changed;
                        self.library.saved = None;
                        if let Some(url) = &retry {
                            self.settle_retry(profile, url.as_str());
                        }
                        // On the Mac a space with sign-ins of its own has no Chromium pages.
                        let store = if chromium && crate::native::WEBKIT {
                            None
                        } else {
                            self.core.profiles.borrow().get(&profile).and_then(|rt| rt.download_store(id))
                        };
                        self.library.transfers.insert(
                            0,
                            Transfer { serial, profile, id, chromium, path, done, total, paused, started: now(), since: (Instant::now(), done), retry, store },
                        );
                    }
                }
            }
            E::DownloadFinished { id, url, path, started, quarantined } => {
                ended(self, id);
                let url = url
                    .map(|mut u| {
                        let _ = u.set_username("");
                        let _ = u.set_password(None);
                        String::from(u)
                    })
                    .unwrap_or_default();
                self.settle_retry(profile, &url);
                let started = started.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                self.record_download(profile, &url, &path, if quarantined { "finished" } else { "finished-unquarantined" }, started);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let mark = if cfg!(target_os = "macos") { "macOS quarantine" } else { "the mark of the web" };
                let (tone, text) = browser_core::toast::finished(&name, quarantined, mark);
                self.offer(text, "Show", move |_, _| crate::native::reveal_in_finder(&path));
                self.tint_toast(tone);
                if tone == browser_core::toast::Tone::Warning {
                    self.hold_toast();
                } else if !self.library.transfers.iter().any(|t| t.profile == profile && !t.paused) {
                    self.library.saved = Some((profile, Instant::now()));
                }
            }
            E::DownloadFailed { id, message } => {
                if let Some(t) = id.and_then(|id| ended(self, id)) {
                    self.list_failed(t);
                }
                self.show_toast(format!("Download failed: {message}"));
                self.hold_toast();
            }
            E::DownloadCancelled(id) => {
                if let Some(t) = ended(self, id) {
                    self.record_download(profile, "", &t.path, "cancelled", t.started);
                }
            }
            _ => {}
        }
    }

    /// Moves tabs unused for longer than the setting allows into the Archived Tabs folder; how many.
    pub fn archive_unused(&mut self) -> usize {
        let Some(max_age) = browser_core::closed::archive_after(&self.core.disk) else { return 0 };
        let core = self.core.clone();
        let archives = self.model.archive_unused(&core, max_age, now());
        let mut archived = 0;
        for archive in archives {
            archived += archive.stale().len();
            let private = archive.private();
            let urls = archive.stale().iter().map(|t| t.url.clone()).collect();
            for group in archive.run(&core, now(), urls, |key| self.forget_tab(key)) {
                self.model.closed_tabs.forget_group(private, group);
            }
        }
        if archived > 0 {
            self.model.reload_space(&core);
            self.sync();
        }
        archived
    }

    /// Every frame: rebuilds the shown shelf when what it lists changed, keeps the menu bar's
    /// lists and an import going. True when something on screen changed.
    pub fn poll_library(&mut self) -> bool {
        let due = |at: Option<std::time::Instant>| at.is_none_or(|t| t.elapsed() >= browser_core::closed::ARCHIVE_INTERVAL);
        if due(self.library.archived) {
            self.library.archived = Some(std::time::Instant::now());
            self.archive_unused();
        }
        self.read_memory();
        self.library.shots.poll();
        import::poll(self)
            | self.library.import.poll_icons()
            | self.refresh_library()
            | self.poll_wall()
            | self.poll_hands()
            | self.keep_note_open()
            | self.poll_map()
    }

    /// Builds the shown shelf's rows again when it, its search or its data changed.
    pub fn refresh_library(&mut self) -> bool {
        let Some(shelf) = self.library.shelf else { return false };
        let profile = self.model.profile();
        let store = self.core.store(profile.is_some_and(|p| p.0));
        let id = profile.map_or(0, |p| p.1);
        let stamp = (
            shelf,
            profile,
            if shelf == Shelf::History { self.library.day } else { self.library.folder },
            self.library.query.text.trim().to_owned(),
            store.bookmarks_signature(id).unwrap_or_default(),
            self.library.transfers_changed,
            (
                self.library.import.sources.len(),
                match shelf {
                    Shelf::Memory => self.library.memory.readings,
                    Shelf::Downloads | Shelf::Snapshots => self.library.shots.readings,
                    _ => 0,
                },
            ),
        );
        if self.library.stamp.as_ref() == Some(&stamp) {
            return false;
        }
        if shelf == Shelf::History {
            let week = history_days::week(self.core.store(self.model.private()), &self.history(), now());
            self.library.week = week;
        }
        let tab = |row: Option<&Row>| if let Some(Row::Tab { key, .. }) = row { Some(*key) } else { None };
        let picked = self.library.picked.and_then(|i| tab(self.library.rows.get(i)));
        self.library.rows = self.shelf_rows(shelf, &stamp.3);
        self.library.stamp = Some(stamp);
        if picked.is_some() {
            self.library.picked = self.library.rows.iter().position(|row| tab(Some(row)) == picked);
        }
        self.library.picked = self.library.picked.filter(|i| self.library.rows.get(*i).is_some_and(Row::opens));
        true
    }

    fn shelf_rows(&self, shelf: Shelf, query: &str) -> Vec<Row> {
        let store = self.core.store(self.model.private());
        let mut rows = Vec::new();
        match shelf {
            Shelf::History => {
                let visits = self.history();
                let mut days = history_days::days(store, &visits, core_library::history_hits(&visits, query), now());
                days.retain(|d| self.library.day.is_none_or(|day| day == d.start));
                rows = history::rows(days, |ix| (visits[ix].url.clone(), bookmarks::title_or_host(&visits[ix].title, &visits[ix].url)));
            }
            Shelf::Bookmarks => {
                let marks = self.bookmarks();
                let listed: Vec<&Bookmark> = if query.is_empty() {
                    marks.iter().filter(|b| b.parent_id == self.library.folder).collect()
                } else {
                    core_library::bookmarks(&marks, query).collect()
                };
                let (folders, pages): (Vec<_>, Vec<_>) = listed.into_iter().partition(|b| b.url.is_none());
                rows.extend(folders.into_iter().chain(pages).map(|b| match &b.url {
                    Some(url) => Row::Page {
                        url: url.clone(),
                        title: bookmarks::title_or_host(&b.title, url),
                        detail: browser_core::command::history_detail(url).0,
                        mark: b.id,
                    },
                    None => {
                        let bookmarks::Inside { first, more, note } = bookmarks::inside(&marks, b.id);
                        Row::Folder { id: b.id, title: b.title.clone(), first: first.into_iter().map(str::to_owned).collect(), more, note }
                    }
                }));
            }
            Shelf::Downloads => {
                rows.extend(self.transfers().filter(|_| query.is_empty()).map(|t| Row::Transfer(t.serial)));
                let (saved, starts) = (self.saved_downloads(), core_library::day_starts(store, now()));
                let mut shown = "";
                for d in core_library::downloads(&saved, query) {
                    let day = core_library::history_day(d.started_at, starts);
                    if std::mem::replace(&mut shown, day) != day {
                        rows.push(Row::Heading(day));
                    }
                    rows.push(download_row(d, core_library::when(store, d.started_at, starts)));
                }
                rows.extend(self.shot_rows(query));
            }
            Shelf::Notes | Shelf::Snippets | Shelf::Easels => rows = self.entry_rows(shelf, query),
            Shelf::Snapshots => {
                rows = self.entry_rows(shelf, query);
                rows.extend(self.shot_rows(query));
            }
            Shelf::Memory => rows = self.memory_rows(query),
            Shelf::Import => rows.extend((0..self.library.import.sources.len()).map(Row::Source)),
        }
        if rows.is_empty() {
            rows.push(Row::Note(match shelf {
                // The words above the list say where they are kept instead.
                shelf if shelf.holds_entries() && self.model.private() => "Nothing is kept from a private space".into(),
                _ if !query.is_empty() => format!("Nothing found for “{}”", browser_core::text::bounded_title(query)),
                Shelf::History if self.library.day.is_some() => "Nothing visited on this day".into(),
                Shelf::History => "No history yet. Pages you visit are listed here by day.".into(),
                Shelf::Bookmarks if self.library.folder.is_some() => match marks::icon(self) {
                    "book-open" => "This folder is empty. Save a page for later from its menu.",
                    "archive" => "No archived tabs yet. Tabs you have not used for a while move here.",
                    _ => "This folder is empty",
                }
                .into(),
                Shelf::Bookmarks => "No bookmarks yet. Bookmark a page from its menu.".into(),
                Shelf::Downloads => "No downloads yet. Files you save from pages are listed here.".into(),
                Shelf::Notes => browser_core::notes::EMPTY.into(),
                Shelf::Snippets => "No snippets yet. Save text you type often and insert it by its short name.".into(),
                Shelf::Easels => browser_core::easel::EMPTY.into(),
                Shelf::Snapshots => "No snapshots yet".into(),
                Shelf::Memory => "No open tabs".into(),
                Shelf::Import => "No supported browser found on this device".into(),
            }));
        }
        rows
    }

    /// Moves the arrow keys' row past headings and notes.
    pub fn step_row(&mut self, down: bool) {
        let open: Vec<usize> = self.library.rows.iter().enumerate().filter(|(_, r)| r.opens()).map(|(i, _)| i).collect();
        let at = self.library.picked.and_then(|p| open.iter().position(|i| *i == p));
        let next = match at {
            None => 0,
            Some(i) if down => (i + 1).min(open.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
        };
        self.library.picked = open.get(next).copied();
    }

    /// Opens a row: a page in a new tab, a folder in place, a download in the file manager.
    pub fn open_row(&mut self, ix: usize) {
        match self.library.rows.get(ix) {
            Some(Row::Page { url, .. } | Row::Visit { url, .. }) => {
                let url = url.clone();
                self.new_tab(&url);
            }
            Some(Row::Folder { id, .. }) => {
                let id = *id;
                self.open_folder(Some(id));
            }
            Some(Row::Entry { id, .. }) => {
                let id = *id;
                self.open_entry(id);
            }
            Some(Row::Tab { key, .. }) => {
                let key = *key;
                self.select_key(key);
            }
            Some(Row::Download { row, missing: false, .. }) => crate::native::reveal_in_finder(Path::new(&row.path)),
            Some(Row::Shot(shot, _)) => crate::native::reveal_in_finder(&shot.path),
            _ => {}
        }
    }
}

impl Row {
    fn opens(&self) -> bool {
        matches!(
            self,
            Row::Page { .. }
                | Row::Visit { .. }
                | Row::Folder { .. }
                | Row::Entry { .. }
                | Row::Tab { .. }
                | Row::Shot(..)
                | Row::Download { missing: false, .. }
        )
    }

    /// The bookmark or folder it shows.
    fn mark(&self) -> Option<Id> {
        match self {
            Row::Folder { id, .. } | Row::Page { mark: id, .. } => Some(*id),
            _ => None,
        }
    }
}

pub fn download_row(d: &store::Download, when: String) -> Row {
    let size = std::fs::metadata(&d.path).ok().filter(|m| m.is_file()).map(|m| m.len());
    let missing = core_library::download_missing(d);
    let (note, warns) = if missing { (core_library::MISSING.to_owned(), false) } else { core_library::download_note(d, size) };
    Row::Download { name: core_library::download_name(d), note, warns, missing: missing || size.is_none(), when, row: d.clone() }
}

impl State {
    /// Bookmarks, visits and downloads for the headless `--snap` scenes.
    pub fn demo_library(&mut self) {
        self.demo_tabs();
        let Some((private, profile)) = self.model.profile() else { return };
        let (store, at) = (self.core.store(private), now());
        let folder = bookmarks::new_folder(store, profile, None, at);
        if let Some(folder) = folder {
            store.rename_bookmark(folder, "Trips").ok();
        }
        let pages = [
            ("https://www.rust-lang.org/", "Rust Programming Language"),
            ("https://en.wikipedia.org/wiki/Tarn_(lake)", "Tarn (lake) - Wikipedia"),
            ("https://docs.rs/", "Docs.rs"),
        ];
        for (i, (url, title)) in pages.into_iter().enumerate() {
            store.add_bookmark(profile, if i == 1 { folder } else { None }, Some(url), title, at).ok();
            store.add_history(profile, url, title, at - 40 * 3_600_000 * i as i64, false).ok();
        }
        for (name, state) in [("report.pdf", "finished"), ("tool.dmg", "finished-unquarantined"), ("talk.mp4", "failed")] {
            store.add_download(profile, "https://files.example/x", &format!("/tmp/{name}"), state, at).ok();
        }
        self.library.transfers = [(0, false), (1, true)]
            .map(|(n, paused)| Transfer {
                serial: n + 1,
                profile: (private, profile),
                id: n,
                chromium: true,
                path: PathBuf::from(format!("/tmp/archive-{n}.zip")),
                done: 340 << 20,
                total: Some(900 << 20),
                paused,
                started: at,
                since: (Instant::now(), 0),
                retry: None,
                store: None,
            })
            .into();
    }
}

impl State {
    /// One of everything the entry shelves hold, for the headless `--snap` scenes.
    pub fn demo_entries(&mut self, shelf: Shelf) {
        self.demo_library();
        let Some(profile) = self.saved_profile() else { return };
        let (disk, at) = (&self.core.disk, now());
        for (title, body) in [("Packing list", "Tent\nStove\nMap of the tarns"), ("", "Ask the hut about beds in March"), ("Reading", "The Living Mountain")] {
            disk.save_note(profile, None, title, body).ok();
        }
        for (name, body) in [("sig", "Best,\nAda"), ("addr", "1 Reef Road, 1010 Vienna")] {
            disk.save_snippet(profile, name, body).ok();
        }
        for (title, note) in [("Kitchen", "Oak shelf, 90 cm"), ("Record sleeves", "The one with the orange sun")] {
            if let Ok(easel) = disk.save_easel(profile, None, title) {
                browser_core::easel::add_note(disk, profile, easel.id, note).ok();
            }
        }
        if let Ok(easel) = disk.save_easel(profile, None, "Trip ideas") {
            let picture: Vec<u8> = (0..160 * 100).flat_map(|i| [90, 140 + (i / 160) as u8, 170, 255]).collect();
            if let Ok(png) = rune::image::encode_png_rgba8(160, 100, &picture) {
                browser_core::easel::add_clip(disk, profile, png, "https://en.wikipedia.org/wiki/Tarn").ok();
            }
            browser_core::easel::add_note(disk, profile, easel.id, "Walk in from the north side, the path is drier.").ok();
        }
        if let Some(space) = self.model.current_space() {
            browser_core::snapshot::save(disk, space, "Morning", at);
        }
        self.show_shelf(shelf);
    }

    pub fn demo_quick_links(&mut self) {
        let profile = self.model.profile();
        for (title, url) in [("Wikipedia", "https://en.wikipedia.org/"), ("Docs.rs", "https://docs.rs/"), ("Rust", "https://www.rust-lang.org/")] {
            self.core.edit_quick_links(profile, browser_core::quick_links::Edit::Add { title: title.into(), url: url.into() }).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::in_new_folder as fresh;

    fn titles(s: &State) -> Vec<&str> {
        s.library
            .rows
            .iter()
            .filter_map(|r| if let Row::Page { title, .. } | Row::Visit { title, .. } | Row::Folder { title, .. } = r { Some(title.as_str()) } else { None })
            .collect()
    }

    #[test]
    fn a_page_is_bookmarked_once_and_leaves_with_its_bookmark() {
        let mut s = fresh();
        s.new_tab("https://one.test/");
        let key = s.model.active.unwrap();
        s.toggle_bookmark(key);
        assert!(s.is_bookmarked("https://one.test/"));
        assert!(s.results("one").iter().any(|p| matches!(p, crate::state::Pick::Tab(_))));
        s.toggle_bookmark(key);
        assert!(s.bookmarks().is_empty());
        s.new_tab("https://two.test/");
        s.bookmark_all();
        assert_eq!(s.bookmarks().iter().filter(|b| b.url.is_some()).count(), 2);
    }

    #[test]
    fn a_shelf_lists_folders_searches_inside_them_and_any_tab_closes_it() {
        let mut s = fresh();
        s.demo_library();
        s.show_shelf(Shelf::Bookmarks);
        assert_eq!(titles(&s), ["Trips", "Rust Programming Language", "Docs.rs"]);
        s.step_row(true);
        s.open_row(s.library.picked.unwrap());
        s.refresh_library();
        assert_eq!(titles(&s), ["Tarn (lake) - Wikipedia"]);
        s.open_folder(None);
        s.library.query = TextEdit::new("wikipedia");
        s.refresh_library();
        assert_eq!(titles(&s), ["Tarn (lake) - Wikipedia"]);
        s.select_key(s.model.active.unwrap());
        assert!(s.library.shelf.is_none());
    }

    #[test]
    fn history_forgets_one_page_or_the_range_asked_for() {
        let mut s = fresh();
        s.demo_library();
        s.show_shelf(Shelf::History);
        assert_eq!(titles(&s).len(), 3);
        s.remove_visit("https://docs.rs/");
        s.refresh_library();
        assert_eq!(titles(&s).len(), 2);
        s.clear_history(HistoryRange::LastHour);
        s.refresh_library();
        assert_eq!(titles(&s), ["Tarn (lake) - Wikipedia"]);
    }

    #[test]
    fn a_failed_download_keeps_its_address_until_it_is_tried_again() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let retry = url::Url::parse("http://files.test/report.pdf").ok();
        let path = PathBuf::from("/tmp/report.pdf");
        let progress = |id, retry| engine::Event::DownloadProgress { id, retry, path: path.clone(), done: 1, total: Some(4), paused: false };
        s.download_event(profile, false, progress(1, retry.clone()));
        s.download_event(profile, false, engine::Event::DownloadFailed { id: Some(1), message: "The connection timed out.".into() });
        let failed = s.saved_downloads()[0].clone();
        assert_eq!(core_library::retry(&failed), retry);
        s.library.retried.push((profile, failed.url.clone(), failed.id));
        s.download_event(profile, false, progress(2, url::Url::parse("https://other.test/report.pdf").ok()));
        assert_eq!(s.saved_downloads().len(), 1, "another download");
        s.download_event(profile, false, progress(3, url::Url::parse("https://files.test/report.pdf").ok()));
        assert!(s.saved_downloads().is_empty(), "its file is on its way again");
        s.retry_download(&failed);
        assert!(s.library.retried.is_empty(), "no page of the profile is open to check it");
        assert!(s.toast.is_some() && s.expire_toast().is_none(), "the reason stays until dismissed");
    }

    #[test]
    fn a_download_of_a_space_is_never_tried_again_with_other_sign_ins() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        s.engine.open_profile(&s.core, false, profile.1);
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.core.disk.create_space(profile.1, "Bank", "").unwrap();
        s.model.reload_spaces(&s.core.clone());
        s.set_separate(&s.model.spaces[1].clone(), true);
        let own = s.model.spaces[1].space.data_store_uuid.clone().unwrap();
        s.switch_space(1);
        s.new_tab("https://bank.test/");
        let bank = s.model.active.unwrap();
        s.switch_space(0);

        let sink = |s: &State, chromium| s.engine.download_sink(profile, if chromium { crate::web::Msg::ChromiumDownload } else { crate::web::Msg::Download });
        let mut tell = sink(&s, !crate::native::WEBKIT);
        if let Some(rt) = s.core.profiles.borrow().get(&profile) {
            tell = rt.downloads_of(&own, tell);
        }
        let progress = |id| engine::Event::DownloadProgress {
            id,
            retry: url::Url::parse("https://bank.test/statement.pdf").ok(),
            path: format!("/tmp/{id}.pdf").into(),
            done: 1,
            total: None,
            paused: false,
        };
        let fail = |id| engine::Event::DownloadFailed { id: Some(id), message: "The connection timed out.".into() };
        tell(progress(1));
        crate::web::settle_downloads(&mut s, |_| true);
        if cfg!(target_os = "macos") {
            // No store opens off the main thread there, so none tells where the download came from.
            s.library.transfers[0].store = Some(own.clone());
        }
        assert_eq!(s.library.transfers[0].store.as_ref(), Some(&own));
        tell(fail(1));
        crate::web::settle_downloads(&mut s, |_| true);
        let failed = s.saved_downloads()[0].clone();
        let said = |s: &mut State, failed: &store::Download| {
            s.toast = None;
            s.retry_download(failed);
            s.toast.take().unwrap().text
        };
        const TRIED: &str = "Download failed: The tab is not ready to download.";
        assert_eq!(said(&mut s, &failed), "Open a page in the space this download came from to try it again.", "a tab of another space is in front");
        let mut page = crate::web::tests_page();
        page.store = Some(own.clone());
        s.pages.insert(bank, page);
        assert_eq!(said(&mut s, &failed), TRIED, "through the tab of its own space");
        s.pages.remove(&key);
        for event in [progress(2), fail(2)] {
            sink(&s, true)(event);
        }
        crate::web::settle_downloads(&mut s, |_| true);
        let of_profile = s.saved_downloads().into_iter().find(|d| d.id != failed.id).unwrap();
        assert!(said(&mut s, &of_profile).starts_with("Open a page"), "nor the profile's with a space's");
        let earlier = std::mem::take(&mut s.library.failed);
        assert!(said(&mut s, &failed).contains("does not know"), "it failed in an earlier run");
        s.library.failed = earlier;
        s.set_separate(&s.model.spaces[1].clone(), false);
        assert!(said(&mut s, &failed).contains("were deleted"));
        let row = |s: &State| s.saved_downloads().into_iter().find(|d| d.path == failed.path).unwrap();
        assert_eq!(row(&s).url, failed.url);
        let cleared = s.stored_downloads();
        s.clear_downloads();
        s.core.restore_downloads(profile.0, profile.1, &cleared);
        assert_eq!(row(&s).url, failed.url, "Undo brings it back whole");
        s.library.failed.clear();
        assert_eq!((row(&s).state.as_str(), core_library::retry(&row(&s))), ("failed", None), "nothing offers it after a restart");
    }

    #[test]
    fn a_visits_menu_bookmarks_it_and_takes_it_out_of_history() {
        let mut s = fresh();
        let (private, profile) = s.model.profile().unwrap();
        s.core.store(private).add_history(profile, "https://a.test/", "A", now(), false).unwrap();
        s.show_shelf(Shelf::History);
        let pick = |s: &mut State, id: &str| {
            crate::menus::more::page(s, "https://a.test/", "A", None, "row".into(), &mut rune::Tx::default());
            crate::menus::pick(s, id, &mut rune::Tx::default());
        };
        pick(&mut s, "bookmark");
        assert!(s.is_bookmarked("https://a.test/"));
        pick(&mut s, "bookmark");
        assert!(!s.is_bookmarked("https://a.test/"));
        pick(&mut s, "remove");
        assert!(s.core.store(private).history(profile, 10).unwrap().is_empty());
        pick(&mut s, "new-tab");
        assert_eq!(s.model.active_tab().unwrap().url, "https://a.test/");
    }

    #[test]
    fn a_download_runs_then_joins_its_own_profiles_list_and_a_warning_stays() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap();
        let path = PathBuf::from("/tmp/report.pdf");
        let progress = |paused| engine::Event::DownloadProgress { id: 7, retry: None, path: path.clone(), done: 1, total: Some(4), paused };
        s.download_event(profile, false, progress(false));
        s.download_event((true, 99), false, progress(false));
        assert_eq!((s.transfers().count(), s.download_ring()), (1, Some(Ring::Share(0.25))));
        s.download_event(profile, false, progress(true));
        assert!(s.transfers().all(|t| t.paused) && s.download_ring().is_none());
        let url = url::Url::parse("https://me:secret@files.test/report.pdf").ok();
        let done = engine::Event::DownloadFinished { id: 7, url, path: path.clone(), started: std::time::SystemTime::now(), quarantined: false };
        s.download_event(profile, false, done);
        let saved = s.saved_downloads();
        assert_eq!((s.transfers().count(), saved.len(), saved[0].state.as_str()), (0, 1, "finished-unquarantined"));
        assert_eq!(saved[0].url, "https://files.test/report.pdf", "no password is kept");
        assert!(s.download_ring().is_none(), "no check mark beside a warning");
        assert!(s.expire_toast().is_none(), "the warning waits for the user");
        s.clear_downloads();
        assert!(s.saved_downloads().is_empty());
    }

    #[test]
    fn a_private_spaces_bookmarks_never_reach_the_profile_on_disk() {
        let mut s = fresh();
        s.private_space();
        s.new_tab("https://secret.test/");
        s.toggle_bookmark(s.model.active.unwrap());
        assert!(s.is_bookmarked("https://secret.test/"));
        assert!(s.core.disk.profiles().unwrap().iter().all(|p| s.core.disk.bookmarks(p.id).unwrap().is_empty()));
        assert!(s.import_refused().is_some());
    }

    #[test]
    fn a_note_is_saved_when_its_editor_is_left_and_cancel_keeps_the_old_text() {
        let mut s = fresh();
        s.new_entry(Shelf::Notes);
        s.library.editing.as_mut().unwrap().type_in("Trip", "Day 1");
        s.close_shelf();
        s.show_shelf(Shelf::Notes);
        s.open_row(0);
        s.library.editing.as_mut().unwrap().type_in("Trip", "Day 2");
        s.leave_editor();
        let profile = s.saved_profile().unwrap();
        let notes = s.core.disk.notes(profile).unwrap();
        assert_eq!(notes.iter().map(|n| (n.title.as_str(), n.body.as_str())).collect::<Vec<_>>(), [("Trip", "Day 2")]);
        s.delete_entry(notes[0].id);
        assert!(s.core.disk.notes(profile).unwrap().is_empty());
        s.new_entry(Shelf::Notes);
        s.leave_editor();
        assert!(s.core.disk.notes(profile).unwrap().is_empty(), "an empty note is not kept");
    }

    #[test]
    fn a_snapshot_opens_as_a_space_of_its_own_and_a_snippet_expands_in_the_command_bar() {
        let mut s = fresh();
        s.new_tab("https://one.test/");
        s.new_entry(Shelf::Snapshots);
        assert!(s.library.renaming.is_some(), "it is named in its row");
        s.end_mark_rename();
        s.refresh_library();
        s.open_row(0);
        assert_eq!((s.spaces.len(), s.current().tabs.len()), (2, 1));
        let profile = s.saved_profile().unwrap();
        s.core.disk.save_snippet(profile, "gh", "github.com/tarn").unwrap();
        s.core.snippets_changed();
        s.open_command();
        s.command = Some(TextEdit::new(";gh"));
        s.command.as_mut().unwrap().set_selection(3, 3);
        s.expand_snippet(|s| s.command.as_mut());
        assert_eq!(&*s.command.as_ref().unwrap().text, "github.com/tarn");
    }

    #[test]
    fn a_bookmark_named_from_the_bar_is_in_sight_wherever_the_bookmarks_page_was() {
        let mut s = fresh();
        let profile = s.saved_profile().unwrap();
        let add = |parent, url| s.core.disk.add_bookmark(profile, parent, url, "A", 0).unwrap().id;
        let folder = add(None, None);
        let (page, inside) = (add(None, Some("https://a.test/")), add(Some(folder), Some("https://b.test/")));
        let named = |s: &State, id| s.library.rows.iter().any(|r| matches!(r, Row::Page { mark, .. } if *mark == id));
        s.show_shelf(Shelf::Bookmarks);
        s.open_folder(Some(folder));
        s.show_mark(inside);
        assert!(s.library.folder == Some(folder) && named(&s, inside), "it stays where the row is");
        s.show_mark(page);
        assert!(s.library.folder.is_none() && named(&s, page));
        s.library.query = TextEdit::new("A");
        s.new_mark_folder();
        s.refresh_library();
        let (made, _) = s.library.renaming.as_ref().unwrap();
        assert!(s.library.rows.iter().any(|r| matches!(r, Row::Folder { id, .. } if id == made)), "a new folder leaves the search");
    }

    #[test]
    fn a_private_space_keeps_no_notes_easels_or_quick_links() {
        let mut s = fresh();
        s.private_space();
        for shelf in [Shelf::Notes, Shelf::Snippets, Shelf::Easels, Shelf::Snapshots] {
            s.new_entry(shelf);
            assert!(s.library.editing.is_none() && s.library.shelf.is_none());
        }
        s.add_quick_link();
        assert!(s.library.editing.is_none());
    }
}
