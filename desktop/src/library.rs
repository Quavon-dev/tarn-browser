//! Bookmarks, history, downloads and the import from other browsers: what the shell does with the
//! core's rules for them. `view` draws them in the card in place of the page.

mod easel;
pub mod editor;
pub mod entries;
mod import;
mod memory;
pub mod quick_links;
pub mod snippets;
pub mod view;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use browser_core::bookmarks::{self, Place};
use browser_core::library::{self as core_library, HistoryRange};
use browser_core::tabs::TabKey;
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
}

/// One line of a shelf, built when what it shows changes.
pub enum Row {
    Heading(&'static str),
    Folder {
        id: Id,
        title: String,
        count: usize,
    },
    Page {
        url: String,
        title: String,
        detail: String,
        mark: Option<Id>,
    },
    Transfer(u64),
    Download {
        row: store::Download,
        name: String,
        note: String,
        warns: bool,
        missing: bool,
    },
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
type Listed = (Rc<Vec<Bookmark>>, Vec<(String, String)>);
type Marks = ((bool, Id), (i64, (i64, i64)), Rc<Vec<Bookmark>>);

#[derive(Default)]
pub struct Library {
    /// The shelf shown in place of the page.
    pub shelf: Option<Shelf>,
    pub query: TextEdit,
    pub folder: Option<Id>,
    pub renaming: Option<(Id, TextEdit)>,
    pub rows: Vec<Row>,
    /// The row the arrow keys are on.
    pub picked: Option<usize>,
    stamp: Option<Stamp>,
    marks: RefCell<Option<Marks>>,
    pub transfers: Vec<Transfer>,
    /// Counts transfers started and ended; also the newest one's `serial`.
    transfers_changed: u64,
    pub import: Import,
    /// What the menu bar's bookmarks and recent pages were last built from, and when that was
    /// last compared.
    menu: Option<Listed>,
    menu_checked: Option<std::time::Instant>,
    archived: Option<std::time::Instant>,
    /// The note, snippet or quick link being written.
    pub editing: Option<editor::Editor>,
    /// Takes an edit that arrives after its field is gone.
    nowhere: TextEdit,
    easel: Option<easel::Canvas>,
    pub memory: memory::Memory,
    /// The bookmark being dragged in its list.
    pub drag: Option<MarkDrag>,
}

/// A bookmark pressed in the list, and once it moved past the slop, the drag it became.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkDrag {
    id: Id,
    /// Its row when the press began, that row's height and how far the pointer went.
    index: usize,
    height: f32,
    dy: f32,
    lifted: bool,
    target: Option<(usize, Place)>,
}

/// A field holding `text`, all of it selected, ready for typing.
fn selected(text: String) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_selection(0, edit.text.len());
    edit.focused = true;
    edit
}

impl Library {
    /// Keeps in place what every window shares (transfers, a running import, the menu bar's lists)
    /// when the rest changes hands with `other`.
    pub fn share(&mut self, other: &mut Library) {
        use std::mem::swap;
        swap(&mut self.transfers, &mut other.transfers);
        swap(&mut self.transfers_changed, &mut other.transfers_changed);
        swap(&mut self.import, &mut other.import);
        swap(&mut self.menu, &mut other.menu);
        swap(&mut self.menu_checked, &mut other.menu_checked);
        swap(&mut self.archived, &mut other.archived);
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
        let (Some((private, profile)), Some(t)) = (self.profile_of(key), self.model.tab(key)) else { return };
        if t.url.is_empty() {
            return;
        }
        let (url, title, marks) = (t.url.clone(), t.title.clone(), self.bookmarks());
        let store = self.core.store(private);
        if let Some(found) = bookmarks::find(&marks, &url) {
            return self.delete_bookmark(found.id);
        }
        if let Some(id) = bookmarks::bookmark(store, profile, &marks, &url, &title, now()) {
            self.offer("Bookmarked", "Edit", move |s, _| {
                s.library.folder = None;
                s.show_shelf(Shelf::Bookmarks);
                s.rename_mark(id);
            });
        }
    }

    pub fn save_for_later(&mut self, key: TabKey) {
        let (Some((private, profile)), Some(t)) = (self.profile_of(key), self.model.tab(key)) else { return };
        let saved = !t.url.is_empty() && bookmarks::save_for_later(self.core.store(private), profile, &self.bookmarks(), &t.url, &t.title, now());
        self.show_toast(browser_core::toast::reading_list(saved).1);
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
            self.offer(format!("{} tabs bookmarked", pages.len()), "Show", move |s, _| {
                s.show_shelf(Shelf::Bookmarks);
                s.open_folder(Some(folder));
            });
        }
    }

    pub fn new_mark_folder(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        if let Some(id) = bookmarks::new_folder(self.core.store(private), profile, self.library.folder, now()) {
            self.rename_mark(id);
        }
    }

    pub fn rename_mark(&mut self, id: Id) {
        let Some(title) = self.bookmarks().iter().find(|b| b.id == id).map(|b| b.title.clone()) else { return };
        self.library.renaming = Some((id, selected(title)));
    }

    pub fn end_mark_rename(&mut self) {
        let Some((id, edit)) = self.library.renaming.take() else { return };
        let title = browser_core::text::clean_title(&edit.text);
        if !title.is_empty() && !self.rename_entry(id, &title) {
            self.core.store(self.model.private()).rename_bookmark(id, &title).ok();
        }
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

    pub fn step_mark(&mut self, id: Id, up: bool) {
        let marks = self.bookmarks();
        if let Some((target, place)) = bookmarks::step(&marks, id, up) {
            self.place_mark(&marks, id, target, place);
        }
    }

    fn place_mark(&self, marks: &[Bookmark], id: Id, target: Id, place: Place) {
        bookmarks::drop_bookmark(self.core.store(self.model.private()), marks, id, target, place);
    }

    /// A press on a bookmark's row: let go in place it opens, dragged it moves in the list or into
    /// the folder it is let go on. A searched list has no order to change.
    pub fn drag_mark(&mut self, id: Id, d: &rune::Drag) -> bool {
        const SLOP: f32 = 4.0;
        let row_of = |s: &State, id: Id| s.library.rows.iter().position(|r| r.mark() == Some(id));
        match d.phase {
            rune::Phase::Down => {
                self.library.drag = row_of(self, id).map(|index| MarkDrag { id, index, height: d.h, dy: 0.0, lifted: false, target: None });
            }
            rune::Phase::Move => {
                let ordered = self.library.query.text.trim().is_empty();
                let last = self.library.rows.len().saturating_sub(1);
                let Some(m) = self.library.drag.as_mut().filter(|m| m.id == id && ordered) else { return false };
                m.dy = d.dy;
                m.lifted |= d.dy.abs() > SLOP;
                // Where the dragged row's middle is, in rows from the top of the list.
                let at = (m.index as f32 + 0.5 + d.dy / m.height.max(1.0)).clamp(0.0, last as f32 + 0.999);
                let over = at as usize;
                let folder = matches!(self.library.rows.get(over), Some(Row::Folder { .. }));
                m.target = (m.lifted && over != m.index).then(|| (over, bookmarks::drop_place(folder, false, at.fract())));
            }
            rune::Phase::Up => {
                let Some(m) = self.library.drag.take().filter(|m| m.id == id) else { return false };
                if !m.lifted {
                    if let Some(ix) = row_of(self, id).filter(|_| !d.cancelled()) {
                        self.open_row(ix);
                    }
                    return false;
                }
                let target = m.target.and_then(|(over, place)| Some((self.library.rows.get(over)?.mark()?, place)));
                if let Some((target, place)) = target.filter(|_| !d.cancelled()) {
                    let marks = self.bookmarks();
                    self.place_mark(&marks, id, target, place);
                    self.refresh_library();
                }
            }
        }
        true
    }

    pub fn open_folder(&mut self, folder: Option<Id>) {
        self.library.folder = folder;
        self.library.query = TextEdit::new("");
        self.library.query.focused = true;
        self.library.picked = None;
    }

    /// Shows a shelf in place of the page, its search field ready for typing.
    pub fn show_shelf(&mut self, shelf: Shelf) {
        self.close_overlays();
        self.start.focused = false;
        self.leave_editor();
        self.library.easel = None;
        self.library.shelf = Some(shelf);
        self.library.renaming = None;
        if shelf == Shelf::Import {
            self.library.import.find();
        }
        self.open_folder(None);
        self.refresh_library();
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
        let mut pages: Vec<(String, String)> = Vec::new();
        for h in self.history().iter() {
            if !pages.iter().any(|(_, url)| *url == h.url) {
                pages.push((bookmarks::title_or_host(&h.title, &h.url), h.url.clone()));
            }
            if pages.len() == bookmarks::RECENT {
                break;
            }
        }
        pages
    }

    pub fn remove_visit(&mut self, url: &str) {
        if let Some((private, profile)) = self.model.profile() {
            self.core.store(private).delete_history_url(profile, url).ok();
        }
    }

    pub fn clear_history(&mut self, range: HistoryRange) {
        let Some((private, profile)) = self.model.profile() else { return };
        if core_library::clear_history(self.core.store(private), profile, range, now()).is_err() {
            return self.show_toast("The history could not be cleared");
        }
        // Closed tabs carry no time, so a shorter range forgets them too rather than keep a page
        // the user meant to clear.
        self.model.closed_tabs.clear_profile(private, profile);
        self.save_recent();
        self.show_toast("History cleared");
    }

    /// The downloads of the shown space's profile still running.
    pub fn transfers(&self) -> impl Iterator<Item = &Transfer> {
        let profile = self.model.profile();
        self.library.transfers.iter().filter(move |t| Some(t.profile) == profile)
    }

    /// The saved share of the transfers with a known size.
    pub fn saved_share(&self) -> Option<f32> {
        let (done, total) = self.transfers().filter(|t| !t.paused).filter_map(|t| Some((t.done, t.total?))).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        (total > 0).then(|| (done as f64 / total as f64) as f32)
    }

    pub fn saved_downloads(&self) -> Vec<store::Download> {
        self.model.profile().and_then(|(private, id)| self.core.store(private).downloads(id).ok()).unwrap_or_default()
    }

    fn steer(&self, serial: u64, chromium: fn(u64), webkit: fn(&engine::DataStore, u64)) {
        let Some(t) = self.library.transfers.iter().find(|t| t.serial == serial) else { return };
        if t.chromium {
            chromium(t.id);
        } else if let Some(rt) = self.core.profiles.borrow().get(&t.profile) {
            webkit(&rt.data, t.id);
        }
    }

    pub fn pause_or_resume(&mut self, serial: u64) {
        if self.library.transfers.iter().any(|t| t.serial == serial && t.paused) {
            self.steer(serial, engine::osr::resume_download, engine::DataStore::resume_download);
        } else {
            self.steer(serial, engine::osr::pause_download, engine::DataStore::pause_download);
        }
    }

    pub fn cancel_transfer(&mut self, serial: u64) {
        self.steer(serial, engine::osr::cancel_download, engine::DataStore::cancel_download);
    }

    pub fn remove_download(&mut self, id: Id) {
        if let Some((private, profile)) = self.model.profile() {
            self.core.store(private).delete_download(profile, id).ok();
        }
    }

    /// Empties the list, never the folder; Undo puts the rows back.
    pub fn clear_downloads(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        let rows = self.saved_downloads();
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

    /// Follows one download from start to end; whatever ends it goes to the profile's list.
    pub fn download_event(&mut self, profile: (bool, Id), chromium: bool, e: engine::Event) {
        use engine::Event as E;
        let ended = |s: &mut State, id: u64| {
            let at = s.library.transfers.iter().position(|t| (t.profile, t.chromium, t.id) == (profile, chromium, id))?;
            s.library.transfers_changed += 1;
            Some(s.library.transfers.remove(at))
        };
        match e {
            E::DownloadProgress { id, path, done, total, paused } => {
                let known = self.library.transfers.iter_mut().find(|t| (t.profile, t.chromium, t.id) == (profile, chromium, id));
                match known {
                    Some(t) => (t.path, t.done, t.total, t.paused) = (path, done, total, paused),
                    None => {
                        self.library.transfers_changed += 1;
                        let serial = self.library.transfers_changed;
                        self.library.transfers.insert(0, Transfer { serial, profile, id, chromium, path, done, total, paused, started: now() });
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
                let started = started.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                self.record_download(profile, &url, &path, if quarantined { "finished" } else { "finished-unquarantined" }, started);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let mark = if cfg!(windows) { "the mark of the web" } else { "macOS quarantine" };
                let (tone, text) = browser_core::toast::finished(&name, quarantined, mark);
                self.offer(text, "Show", move |_, _| engine::reveal_in_finder(&path));
                if tone == browser_core::toast::Tone::Warning {
                    self.hold_toast();
                }
            }
            E::DownloadFailed { id, message } => {
                if let Some(t) = id.and_then(|id| ended(self, id)) {
                    self.record_download(profile, "", &t.path, "failed", t.started);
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
        if self.library.menu_checked.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1)) {
            self.library.menu_checked = Some(std::time::Instant::now());
            let menu = (self.bookmarks(), self.recent_pages());
            if self.library.menu.as_ref() != Some(&menu) {
                self.library.menu = Some(menu);
                crate::refresh_menu(self);
            }
        }
        self.read_memory();
        import::poll(self) | self.refresh_library()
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
            self.library.folder,
            self.library.query.text.trim().to_owned(),
            store.bookmarks_signature(id).unwrap_or_default(),
            self.library.transfers_changed,
            (self.library.import.sources.len(), if shelf == Shelf::Memory { self.library.memory.readings } else { 0 }),
        );
        if self.library.stamp.as_ref() == Some(&stamp) {
            return false;
        }
        self.library.rows = self.shelf_rows(shelf, &stamp.3);
        self.library.stamp = Some(stamp);
        self.library.picked = self.library.picked.filter(|i| self.library.rows.get(*i).is_some_and(Row::opens));
        true
    }

    fn shelf_rows(&self, shelf: Shelf, query: &str) -> Vec<Row> {
        let store = self.core.store(self.model.private());
        let mut rows = Vec::new();
        match shelf {
            Shelf::History => {
                let (time, visits) = (now(), core_library::unique_history(self.history().clone()));
                let starts = core_library::day_starts(store, time);
                for ix in core_library::history_hits(&visits, query) {
                    let h = &visits[ix];
                    let day = core_library::history_day(h.visited_at, starts);
                    if !rows.iter().rev().any(|r| matches!(r, Row::Heading(d) if *d == day)) {
                        rows.push(Row::Heading(day));
                    }
                    let title = bookmarks::title_or_host(&h.title, &h.url);
                    rows.push(Row::Page { url: h.url.clone(), title, detail: core_library::ago(store, h.visited_at, time), mark: None });
                }
            }
            Shelf::Bookmarks => {
                let marks = self.bookmarks();
                let listed: Vec<&Bookmark> = if query.is_empty() {
                    marks.iter().filter(|b| b.parent_id == self.library.folder).collect()
                } else {
                    core_library::bookmarks(&marks, query).collect()
                };
                rows.extend(listed.into_iter().map(|b| match &b.url {
                    Some(url) => Row::Page {
                        url: url.clone(),
                        title: bookmarks::title_or_host(&b.title, url),
                        detail: browser_core::command::history_detail(url).0,
                        mark: Some(b.id),
                    },
                    None => Row::Folder { id: b.id, title: b.title.clone(), count: marks.iter().filter(|c| c.parent_id == Some(b.id)).count() },
                }));
            }
            Shelf::Downloads => {
                rows.extend(self.transfers().filter(|_| query.is_empty()).map(|t| Row::Transfer(t.serial)));
                rows.extend(core_library::downloads(&self.saved_downloads(), query).map(download_row));
            }
            Shelf::Notes | Shelf::Snippets | Shelf::Easels | Shelf::Snapshots => rows = self.entry_rows(shelf, query),
            Shelf::Memory => rows = self.memory_rows(query),
            Shelf::Import => rows.extend((0..self.library.import.sources.len()).map(Row::Source)),
        }
        if rows.is_empty() {
            rows.push(Row::Note(match shelf {
                // The words above the list say where they are kept instead.
                shelf if shelf.holds_entries() && self.model.private() => "Nothing is kept from a private space".into(),
                _ if !query.is_empty() => format!("Nothing found for “{}”", browser_core::text::bounded_title(query)),
                Shelf::History => "No history yet".into(),
                Shelf::Bookmarks if self.library.folder.is_some() => "This folder is empty".into(),
                Shelf::Bookmarks => "No bookmarks yet. Bookmark a page from its menu.".into(),
                Shelf::Downloads => "No downloads yet".into(),
                Shelf::Notes => browser_core::notes::EMPTY.into(),
                Shelf::Snippets => "No snippets yet".into(),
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
            Some(Row::Page { url, .. }) => {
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
            Some(Row::Download { row, missing: false, .. }) => engine::reveal_in_finder(Path::new(&row.path)),
            _ => {}
        }
    }
}

impl Row {
    fn opens(&self) -> bool {
        matches!(self, Row::Page { .. } | Row::Folder { .. } | Row::Entry { .. } | Row::Tab { .. } | Row::Download { missing: false, .. })
    }

    /// The bookmark or folder it shows.
    fn mark(&self) -> Option<Id> {
        match self {
            Row::Folder { id, .. } | Row::Page { mark: Some(id), .. } => Some(*id),
            _ => None,
        }
    }
}

pub fn download_row(d: &store::Download) -> Row {
    let size = std::fs::metadata(&d.path).ok().filter(|m| m.is_file()).map(|m| m.len());
    let missing = core_library::download_missing(d);
    let (note, warns) = if missing { (core_library::MISSING.to_owned(), false) } else { core_library::download_note(d, size) };
    Row::Download { name: core_library::download_name(d), note, warns, missing: missing || size.is_none(), row: d.clone() }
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

    fn fresh(name: &str) -> State {
        let dir = std::env::temp_dir().join(format!("tarn-library-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        State::open(&dir)
    }

    fn titles(s: &State) -> Vec<&str> {
        s.library.rows.iter().filter_map(|r| if let Row::Page { title, .. } | Row::Folder { title, .. } = r { Some(title.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_page_is_bookmarked_once_and_leaves_with_its_bookmark() {
        let mut s = fresh("marks");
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
        let mut s = fresh("shelf");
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
        let mut s = fresh("visits");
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
    fn a_download_runs_then_joins_its_own_profiles_list_and_a_warning_stays() {
        let mut s = fresh("downloads");
        let profile = s.model.profile().unwrap();
        let path = PathBuf::from("/tmp/report.pdf");
        let progress = |paused| engine::Event::DownloadProgress { id: 7, path: path.clone(), done: 1, total: Some(4), paused };
        s.download_event(profile, false, progress(false));
        s.download_event((true, 99), false, progress(false));
        assert_eq!((s.transfers().count(), s.saved_share()), (1, Some(0.25)));
        s.download_event(profile, false, progress(true));
        assert!(s.transfers().all(|t| t.paused));
        let url = url::Url::parse("https://me:secret@files.test/report.pdf").ok();
        let done = engine::Event::DownloadFinished { id: 7, url, path: path.clone(), started: std::time::SystemTime::now(), quarantined: false };
        s.download_event(profile, false, done);
        let saved = s.saved_downloads();
        assert_eq!((s.transfers().count(), saved.len(), saved[0].state.as_str()), (0, 1, "finished-unquarantined"));
        assert_eq!(saved[0].url, "https://files.test/report.pdf", "no password is kept");
        assert!(s.expire_toast().is_none(), "the warning waits for the user");
        s.clear_downloads();
        assert!(s.saved_downloads().is_empty());
    }

    #[test]
    fn a_private_spaces_bookmarks_never_reach_the_profile_on_disk() {
        let mut s = fresh("private");
        s.private_space();
        s.new_tab("https://secret.test/");
        s.toggle_bookmark(s.model.active.unwrap());
        assert!(s.is_bookmarked("https://secret.test/"));
        assert!(s.core.disk.profiles().unwrap().iter().all(|p| s.core.disk.bookmarks(p.id).unwrap().is_empty()));
        assert!(s.import_refused().is_some());
    }

    #[test]
    fn a_note_is_saved_when_its_editor_is_left_and_cancel_keeps_the_old_text() {
        let mut s = fresh("notes");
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
        let mut s = fresh("snapshots");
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
    fn a_private_space_keeps_no_notes_easels_or_quick_links() {
        let mut s = fresh("private-entries");
        s.private_space();
        for shelf in [Shelf::Notes, Shelf::Snippets, Shelf::Easels, Shelf::Snapshots] {
            s.new_entry(shelf);
            assert!(s.library.editing.is_none() && s.library.shelf.is_none());
        }
        s.add_quick_link();
        assert!(s.library.editing.is_none());
    }
}
