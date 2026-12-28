// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use store::{Bookmark, Download, HistoryEntry, Id, Store, Tab};

use crate::command::fuzzy_score;
use crate::space_share::plural;
use crate::text::bounded_title;

pub const HISTORY_LOAD: usize = 2000;
pub(crate) const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const SECTION_ROWS: usize = 8;
pub const LIST_ROWS: usize = 200;

/// How long the downloads' button says that the last one is saved.
pub const SAVED_FOR: Duration = Duration::from_millis(1300);

/// What the ring around the downloads' button shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ring {
    /// Downloads run, this much of them saved, from 0 to 1.
    Share(f32),
    /// At least one that runs has not said how large it is.
    Unknown,
    /// The last one was saved a moment ago.
    Saved,
}

/// The ring for the downloads that run, each with its saved and its whole size; `saved` is how long
/// ago the last one that finished did.
pub fn ring(running: impl IntoIterator<Item = (u64, Option<u64>)>, saved: Option<Duration>) -> Option<Ring> {
    let mut running = running.into_iter().peekable();
    if running.peek().is_none() {
        return saved.filter(|ago| *ago < SAVED_FOR).map(|_| Ring::Saved);
    }
    let sum = running.try_fold((0u64, 0u64), |sum, (done, total)| Some((sum.0.saturating_add(done), sum.1.saturating_add(total?))));
    Some(sum.filter(|(_, total)| *total > 0).map_or(Ring::Unknown, |(done, total)| Ring::Share((done as f64 / total as f64).min(1.0) as f32)))
}

pub fn matches(query: &str, title: &str, url: &str) -> bool {
    query.is_empty() || fuzzy_score(query, &format!("{title} {url}")).is_some()
}

pub fn unique_history(history: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut seen = HashSet::new();
    history.into_iter().filter(|h| seen.insert(h.url.clone())).collect()
}

pub fn open_tabs<'a>(tabs: &'a [Tab], query: &str) -> Vec<&'a Tab> {
    let mut found: Vec<&Tab> = tabs.iter().filter(|t| matches(query, &t.title, &t.url)).collect();
    found.sort_by_key(|t| Reverse(t.last_active));
    found
}

pub fn bookmarks<'a>(bookmarks: &'a [Bookmark], query: &'a str) -> impl Iterator<Item = &'a Bookmark> {
    bookmarks.iter().filter(move |b| b.url.as_deref().is_some_and(|u| matches(query, &b.title, u)))
}

pub fn history_hits(history: &[HistoryEntry], query: &str) -> Vec<usize> {
    history.iter().enumerate().filter(|(_, h)| matches(query, &h.title, &h.url)).map(|(ix, _)| ix).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistoryRange {
    LastHour,
    Today,
    All,
}

impl HistoryRange {
    pub const ALL: [HistoryRange; 3] = [HistoryRange::LastHour, HistoryRange::Today, HistoryRange::All];

    pub fn label(self) -> &'static str {
        match self {
            HistoryRange::LastHour => "Last Hour",
            HistoryRange::Today => "Today",
            HistoryRange::All => "Everything",
        }
    }
}

/// The Back and Forward lists kept for the profile's tabs tell no time, so any range drops them all.
pub fn clear_history(store: &Store, profile_id: Id, range: HistoryRange, now: i64) -> Result<(), store::Error> {
    store.clear_interaction_states(profile_id)?;
    match range {
        HistoryRange::LastHour => store.delete_history_since(profile_id, now - 3_600_000)?,
        HistoryRange::Today => store.delete_history_since(profile_id, store.local_day_start(now)?)?,
        HistoryRange::All => return store.clear_history(profile_id),
    }
    forget_unvisited_sites(store, profile_id)
}

/// Forgets the visits to one address, and the stored Back lists of the profile's tabs it is in.
pub fn remove_visit(store: &Store, profile_id: Id, url: &str) -> Result<(), store::Error> {
    store.delete_history_url(profile_id, url)?;
    for (tab, state) in store.interaction_states(profile_id)? {
        if crate::tabs::holds_address(&state, url) {
            store.set_interaction_state(tab, None)?;
        }
    }
    Ok(())
}

/// Drops the site icons and Shield site counts of hosts the profile's history no longer has.
fn forget_unvisited_sites(store: &Store, profile_id: Id) -> Result<(), store::Error> {
    let visited: HashSet<String> = store
        .history(profile_id, i64::MAX as usize)?
        .iter()
        .filter_map(|h| crate::command::page_host(&url::Url::parse(&h.url).ok()?))
        .map(|h| h.trim_end_matches('.').to_owned())
        .collect();
    let icons = store.favicons(profile_id)?.into_iter().map(|(host, _)| host);
    let sites = store.shield_sites(profile_id, usize::MAX >> 1)?.into_iter().map(|(host, _)| host);
    for host in icons.chain(sites).filter(|h| !visited.contains(h.trim_end_matches('.'))).collect::<HashSet<_>>() {
        store.forget_site_records(profile_id, &host)?;
    }
    Ok(())
}

/// "5 min ago", "3 h ago", "2 d ago", then the local date.
pub fn ago(store: &Store, ms: i64, now: i64) -> String {
    match (now - ms).max(0) / 60_000 {
        0 => "Just now".into(),
        min @ 1..60 => format!("{min} min ago"),
        min @ 60..1440 => format!("{} h ago", min / 60),
        min @ 1440..10_080 => format!("{} d ago", min / 1440),
        _ => store.local_date(ms).unwrap_or_else(|_| crate::shield_card::date(ms)),
    }
}

/// Where the local today and yesterday start, for `history_day`.
pub fn day_starts(store: &Store, now: i64) -> (i64, i64) {
    let today = store.local_day_start(now).unwrap_or(now);
    (today, store.local_day_start(today - 1).unwrap_or(today - 86_400_000))
}

pub fn history_day(visited_at: i64, (today, yesterday): (i64, i64)) -> &'static str {
    if visited_at >= today {
        "Today"
    } else if visited_at >= yesterday {
        "Yesterday"
    } else {
        "Earlier"
    }
}

/// When something under a `history_day` heading was: its local time today and yesterday, the weekday
/// within a week, else the date.
pub fn when(store: &Store, ms: i64, (today, yesterday): (i64, i64)) -> String {
    if ms >= yesterday {
        return store.local_clock(ms).unwrap_or_default();
    }
    let day = store.local_date(ms).unwrap_or_else(|_| crate::shield_card::date(ms));
    match crate::shield_card::weekday(&day) {
        Some(weekday) if today - ms < 6 * 86_400_000 => DAYS[weekday].into(),
        _ => crate::shield_card::long_date(&day),
    }
}

/// How long the `rest` of a download takes at the pace of the `moved` bytes that came in `over`;
/// nothing until the pace is worth a guess.
pub fn time_left(rest: u64, moved: u64, over: Duration) -> Option<String> {
    if moved == 0 || over < Duration::from_secs(3) {
        return None;
    }
    let minutes = rest as f64 * over.as_secs_f64() / moved as f64 / 60.;
    Some(match minutes {
        m if m < 0.75 => "less than a minute left".into(),
        m if m < 90. => format!("about {} left", plural(m.round() as usize, "minute")),
        m if m < 48. * 60. => format!("about {} left", plural((m / 60.).round() as usize, "hour")),
        _ => "more than two days left".into(),
    })
}

pub fn download_name(download: &Download) -> String {
    bounded_title(&Path::new(&download.path).file_name().map(|n| n.to_string_lossy()).unwrap_or_default())
}

/// The note of a finished download whose file was moved or deleted since.
pub const MISSING: &str = "Missing · moved or deleted";

/// Whether `download` finished but its file is gone, so it has nothing to reveal or open.
pub fn download_missing(download: &Download) -> bool {
    download.state.starts_with("finished") && !std::fs::metadata(&download.path).is_ok_and(|m| m.is_file())
}

/// The line under a saved download's name and whether it warns: how it ended, else its `size` (or
/// its type while the size is unknown) and the site it came from.
pub fn download_note(d: &Download, size: Option<u64>) -> (String, bool) {
    match d.state.as_str() {
        "failed" => ("Failed".into(), true),
        "cancelled" => ("Cancelled".into(), false),
        "finished-unquarantined" => ("Not marked as downloaded · open only if you trust it".into(), true),
        _ => {
            let kind = || Path::new(&d.path).extension().map_or_else(|| "File".into(), |e| bounded_title(&e.to_string_lossy().to_lowercase()));
            let what = size.map_or_else(kind, file_size);
            (crate::command::host_of(&d.url).into_iter().fold(what, |line, host| format!("{line} · {host}")), false)
        }
    }
}

/// The warning under a finished download whose type can run code, which its toast gave as well.
pub fn code_note(d: &Download) -> Option<String> {
    (d.state == "finished" && engine::downloads::is_dangerous(&d.path)).then(|| {
        let site = crate::command::host_of(&d.url).unwrap_or_else(|| "the site it came from".into());
        format!("This file can run code. Open it only if you trust {site}.")
    })
}

/// How much of a running download is saved.
pub fn transfer_note(done: u64, total: Option<u64>, paused: bool) -> String {
    let size = match total {
        Some(total) => format!("{} of {}", file_size(done), file_size(total)),
        None => file_size(done),
    };
    if paused { format!("Paused · {size}") } else { size }
}

pub fn downloads<'a>(downloads: &'a [Download], query: &'a str) -> impl Iterator<Item = &'a Download> {
    downloads.iter().filter(move |d| query.is_empty() || fuzzy_score(query, &download_name(d)).is_some())
}

/// The Library's home sections, in sentence case.
pub const OPEN_TABS: &str = "Open tabs";
pub const LIBRARY: &str = "Library";

/// A page the Library's home lists, each pushed when opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    History,
    Bookmarks,
    ReadingList,
    Downloads,
    Snapshots,
    Memory,
    Import,
    Notes,
    Snippets,
    Easels,
}

/// Where a download Tarn knows of stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStage {
    Saving,
    Paused,
    /// Waiting for the user to keep or delete it; nothing is saved yet.
    Held,
    Ended,
}

impl DownloadStage {
    /// Still to finish: saving or paused, not held for an answer.
    pub fn in_progress(self) -> bool {
        matches!(self, DownloadStage::Saving | DownloadStage::Paused)
    }
}

/// What the Library's home says beside each page, quietly: how much it holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub bookmarks: usize,
    pub reading_list: usize,
    pub downloading: usize,
    pub snapshots: usize,
    /// What the open tabs use together, once it has been measured.
    pub memory: Option<u64>,
}

impl Counts {
    pub fn new(marks: &[Bookmark], downloads: impl IntoIterator<Item = DownloadStage>, snapshots: usize, memory: Option<u64>) -> Self {
        let folder = crate::bookmarks::reading_list(marks);
        let pages = || marks.iter().filter(|b| b.url.is_some());
        Counts {
            bookmarks: pages().count(),
            reading_list: folder.map_or(0, |f| pages().filter(|b| b.parent_id == Some(f)).count()),
            downloading: downloads.into_iter().filter(|d| d.in_progress()).count(),
            snapshots,
            memory,
        }
    }

    pub fn label(&self, shelf: Shelf) -> Option<String> {
        let tally = |n: usize| (n > 0).then(|| crate::shield_card::thousands(n as u64));
        match shelf {
            Shelf::Bookmarks => tally(self.bookmarks),
            Shelf::ReadingList => tally(self.reading_list),
            Shelf::Downloads => (self.downloading > 0).then(|| format!("{} in progress", crate::shield_card::thousands(self.downloading as u64))),
            Shelf::Snapshots => tally(self.snapshots),
            Shelf::Memory => self.memory.filter(|b| *b > 0).map(memory_size),
            Shelf::History | Shelf::Import | Shelf::Notes | Shelf::Snippets | Shelf::Easels => None,
        }
    }
}

/// "312 MB", "1.4 GB".
pub fn memory_size(bytes: u64) -> String {
    const MB: f64 = 1024. * 1024.;
    let mb = bytes as f64 / MB;
    if mb < 1000. { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1024.) }
}

/// A file's size: "1 byte", "7 bytes", "12 KB", "1.5 MB", "3.00 GB".
pub fn file_size(bytes: u64) -> String {
    match bytes {
        1 => "1 byte".to_owned(),
        0..1_000 => format!("{bytes} bytes"),
        1_000..999_500 => format!("{:.0} KB", bytes as f64 / 1e3),
        999_500..999_950_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

/// The address Try Again loads a failed download from, where it kept one (`engine::downloads::retry_url`).
pub fn retry(download: &Download) -> Option<url::Url> {
    (download.state == "failed").then(|| engine::downloads::retry_url("GET", url::Url::parse(&download.url).ok().as_ref())).flatten()
}

/// The space store whose sign-ins a failed download may be tried again with, none for the profile's
/// own, or why it may not: never those of another space. `from` is the store it came from as far as
/// this run knows, and `spaces` are the stores the profile's spaces keep now.
pub fn retry_store(from: Option<&Option<String>>, spaces: &[String]) -> Result<Option<String>, &'static str> {
    match from {
        Some(Some(store)) if !spaces.contains(store) => {
            Err("This download cannot be tried again: the sign-ins of the space it came from were deleted. Start it from its page.")
        }
        Some(store) => Ok(store.clone()),
        None if spaces.is_empty() => Ok(None),
        None => Err("Tarn does not know any more which space's sign-ins this download used, so it was not tried again. Start it from its page."),
    }
}

/// Whether a download's row can be dragged out as a file: it finished with its quarantine mark
/// (so the file is as safe to hand on as to open) and `size`, the file's size as last checked,
/// says the file is still there.
pub fn draggable(state: &str, size: Option<u64>) -> bool {
    state == "finished" && size.is_some()
}

/// What the processes use together, each counted once, once one of them has been measured.
pub fn memory_used(pids: impl IntoIterator<Item = i32>, footprint: impl Fn(i32) -> Option<u64>) -> Option<u64> {
    pids.into_iter().collect::<HashSet<_>>().into_iter().filter_map(footprint).reduce(|a, b| a + b)
}

/// What a Library row holds, as far as its keys go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Bookmark,
    Snapshot,
    Visit,
    /// A tab, a page link, a download, an import source or an action.
    Other,
}

/// Whether the remove key removes a row of `row`'s kind: bookmarks, snapshots and visits, and
/// only while the search is empty, so the key edits the search otherwise.
pub fn removes(row: Option<RowKind>, query: &str) -> bool {
    query.is_empty() && row.is_some_and(|r| r != RowKind::Other)
}

/// What the keys do on the selected Library row, said once under the list: Return opens it, and
/// `remove_key` removes it where it can (`removes`).
pub fn footer_hints<'a>(remove_key: &'a str, row: Option<RowKind>, query: &str) -> Vec<(&'a str, &'static str)> {
    std::iter::once(("\u{21a9}", "Open")).chain(removes(row, query).then_some((remove_key, "Remove"))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_tried_again_only_with_the_sign_ins_it_came_with() {
        let (own, spaces) = (Some("a".to_owned()), ["a".to_owned(), "b".to_owned()]);
        assert_eq!(retry_store(Some(&own), &spaces), Ok(own.clone()));
        assert_eq!(retry_store(Some(&None), &spaces), Ok(None));
        assert_eq!(retry_store(None, &[]), Ok(None), "only one store it can have come from");
        assert!(retry_store(None, &spaces).is_err(), "it failed in an earlier run");
        assert!(retry_store(Some(&own), &spaces[1..]).is_err() && retry_store(Some(&own), &[]).is_err(), "its sign-ins are gone");
    }

    #[test]
    fn the_ring_shows_a_share_only_when_every_size_is_known() {
        let just = Some(Duration::from_millis(200));
        assert_eq!(ring([], None), None);
        assert_eq!(ring([], just), Some(Ring::Saved));
        assert_eq!(ring([], Some(SAVED_FOR)), None);
        assert_eq!(ring([(1, Some(4))], just), Some(Ring::Share(0.25)), "a running one comes first");
        assert_eq!(ring([(25, Some(100)), (75, Some(100))], None), Some(Ring::Share(0.5)));
        assert_eq!(ring([(25, Some(100)), (75, None)], None), Some(Ring::Unknown));
        assert_eq!(ring([(0, Some(0))], None), Some(Ring::Unknown));
        assert_eq!(ring([(9, Some(4))], None), Some(Ring::Share(1.0)), "more than the server said");
        assert_eq!(ring([(u64::MAX, Some(u64::MAX)), (1, Some(1))], None), Some(Ring::Share(1.0)));
    }

    #[test]
    fn a_finished_file_that_can_run_code_says_so_and_names_its_site() {
        let of = |name: &str, state: &str, url: &str| {
            let (path, state, url) = (format!("/tmp/{name}"), state.into(), url.into());
            code_note(&Download { id: 1, url, path, state, started_at: 0 })
        };
        let site = "https://files.test/x";
        assert_eq!(of("tool.dmg", "finished", site).as_deref(), Some("This file can run code. Open it only if you trust files.test."));
        assert!(of("photo.jpg.app", "finished", "").is_some_and(|n| n.ends_with("trust the site it came from.")));
        assert_eq!(of("photo.jpg", "finished", site), None);
        for state in ["failed", "cancelled", "finished-unquarantined"] {
            assert_eq!(of("tool.dmg", state, site), None, "{state} has a line of its own");
        }
    }

    #[test]
    fn only_a_finished_download_with_its_file_is_dragged_out() {
        assert!(draggable("finished", Some(0)));
        assert!(!draggable("finished", None), "moved or deleted");
        for state in ["finished-unquarantined", "failed", "cancelled", "saving", ""] {
            assert!(!draggable(state, Some(1)), "{state}");
        }
    }

    fn tab(id: i64, url: &str, title: &str, last_active: i64) -> Tab {
        Tab {
            id,
            space_id: 1,
            folder_id: None,
            kind: store::TabKind::Ephemeral,
            url: url.into(),
            title: title.into(),
            position: id,
            last_active,
            group_id: None,
            pinned_url: None,
            custom_title: String::new(),
            web_engine: None,
        }
    }

    fn visit(url: &str, title: &str) -> HistoryEntry {
        HistoryEntry { url: url.into(), title: title.into(), visited_at: 0, visits: 1, typed: 0 }
    }

    fn download(id: i64, path: &str) -> Download {
        Download { id, url: format!("https://files.test/{id}"), path: path.into(), state: "finished".into(), started_at: 0 }
    }

    #[test]
    fn open_tabs_match_title_or_address_most_recent_first() {
        let tabs = [tab(1, "https://rust-lang.org/", "Rust", 5), tab(2, "https://docs.rs/", "Docs", 9), tab(3, "https://example.test/", "Rusty", 7)];
        let ids = |q| open_tabs(&tabs, q).iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(""), [2, 3, 1]);
        assert_eq!(ids("rust"), [3, 1]);
        assert_eq!(ids("docs.rs"), [2]);
        assert!(ids("zzz").is_empty());
    }

    #[test]
    fn bookmark_search_skips_folders() {
        let bm = |id, url: Option<&str>, title: &str| Bookmark {
            id,
            profile_id: 1,
            parent_id: None,
            url: url.map(Into::into),
            title: title.into(),
            position: id,
            created_at: 0,
        };
        let all = [bm(1, None, "News"), bm(2, Some("https://news.test/"), "Daily"), bm(3, Some("https://cook.test/"), "Recipes")];
        assert_eq!(bookmarks(&all, "news").map(|b| b.id).collect::<Vec<_>>(), [2]);
        assert_eq!(bookmarks(&all, "").count(), 2);
    }

    #[test]
    fn history_keeps_the_newest_visit_of_each_address_and_searches_it() {
        let history = unique_history(vec![visit("https://a.test/", "Alpha"), visit("https://b.test/", "Beta"), visit("https://a.test/", "Old Alpha")]);
        assert_eq!(history.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta"]);
        assert_eq!(history_hits(&history, "beta"), [1]);
        assert_eq!(history_hits(&history, ""), [0, 1]);
    }

    #[test]
    fn clearing_history_forgets_what_tabs_of_the_profile_keep_of_theirs() {
        let store = Store::open_in_memory().unwrap();
        let tab = |name: &str| {
            let profile = store.create_profile(name, &format!("6f1d2c3b-4a5e-4f60-8a7b-9c0d1e2f3a{}", name), false).unwrap();
            let space = store.create_space(profile.id, "Home", "").unwrap();
            let tab = store.create_tab(space.id, store::TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
            store.set_interaction_state(tab.id, Some(b"state")).unwrap();
            (profile.id, tab.id)
        };
        for range in HistoryRange::ALL {
            let n = 10 + range as usize * 2;
            let ((profile, own), (_, other)) = (tab(&n.to_string()), tab(&(n + 1).to_string()));
            clear_history(&store, profile, range, 0).unwrap();
            assert_eq!(store.interaction_state(own).unwrap(), None, "{range:?}");
            assert!(store.interaction_state(other).unwrap().is_some(), "another profile's");
        }
    }

    #[test]
    fn a_removed_address_leaves_no_stored_back_list_behind() {
        let store = Store::open_in_memory().unwrap();
        let tab = |name: &str| {
            let profile = store.create_profile(name, name, false).unwrap().id;
            let space = store.create_space(profile, "S", "").unwrap().id;
            (profile, space)
        };
        let ((p, space), (_, elsewhere)) = (tab("P"), tab("Q"));
        let held = |space, state: &[u8]| {
            let id = store.create_tab(space, store::TabKind::Ephemeral, None, "https://now.test/", "").unwrap().id;
            store.set_interaction_state(id, Some(state)).unwrap();
            id
        };
        let state = b"bplist00\x5f\x10\x1ahttps://gone.test/page?q=%7Cx\x08";
        let (with, without, other) = (held(space, state), held(space, b"bplist00 https://kept.test/"), held(elsewhere, state));
        for url in ["https://gone.test/page?q=|x", "https://kept.test/b"] {
            store.add_history(p, url, "", 1, false).unwrap();
        }
        remove_visit(&store, p, "https://gone.test/page?q=|x").unwrap();
        assert_eq!(store.history(p, 10).unwrap().into_iter().map(|h| h.url).collect::<Vec<_>>(), ["https://kept.test/b"]);
        let kept = |id| store.interaction_state(id).unwrap().is_some();
        assert_eq!((kept(with), kept(without), kept(other)), (false, true, true), "another profile's stays");
    }

    #[test]
    fn clear_history_removes_the_chosen_range_only() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "u", false).unwrap().id;
        let now = store.local_day_start(10 * 86_400_000).unwrap() + 12 * 3_600_000;
        for (url, ago) in [("https://old.test/", 3 * 86_400_000), ("https://hour.test/", 1_800_000), ("https://earlier.test/", 7_200_000)] {
            store.add_history(p, url, "", now - ago, false).unwrap();
        }
        let urls = || store.history(p, 10).unwrap().into_iter().map(|h| h.url).collect::<Vec<_>>();
        for host in ["hour.test", "old.test"] {
            store.set_favicon(p, host, b"png").unwrap();
            store.count(p, store::Counter::HttpsUpgrades, 1, Some(host)).unwrap();
        }
        clear_history(&store, p, HistoryRange::LastHour, now).unwrap();
        assert_eq!(urls(), ["https://earlier.test/", "https://old.test/"]);
        assert_eq!(store.favicons(p).unwrap().into_iter().map(|f| f.0).collect::<Vec<_>>(), ["old.test"], "an icon goes with the host's last visit");
        assert_eq!(store.shield_sites(p, 10).unwrap().into_iter().map(|s| s.0).collect::<Vec<_>>(), ["old.test"]);
        clear_history(&store, p, HistoryRange::Today, now).unwrap();
        assert_eq!(urls(), ["https://old.test/"]);
        clear_history(&store, p, HistoryRange::All, now).unwrap();
        assert!(urls().is_empty());
    }

    #[test]
    fn ages_turn_into_local_dates_after_a_week() {
        let (store, min) = (Store::open_in_memory().unwrap(), 60_000);
        assert_eq!(ago(&store, 0, 59_999), "Just now");
        assert_eq!(ago(&store, 0, 5 * min), "5 min ago");
        assert_eq!(ago(&store, 0, 2 * 1440 * min), "2 d ago");
        assert_eq!(ago(&store, 10 * min, 0), "Just now");
        let midnight = store.local_day_start(30 * 1440 * min).unwrap();
        assert_eq!(ago(&store, midnight, midnight + 8 * 1440 * min), store.local_date(midnight + 12 * 60 * min).unwrap());
        assert_ne!(ago(&store, midnight, midnight + 8 * 1440 * min), ago(&store, midnight - 1, midnight + 8 * 1440 * min));
    }

    #[test]
    fn day_starts_are_local_midnights_a_day_apart() {
        let store = Store::open_in_memory().unwrap();
        let today = store.local_day_start(20 * 86_400_000).unwrap();
        let (start, yesterday) = day_starts(&store, today + 3_600_000);
        assert_eq!(start, today);
        assert_eq!(yesterday, store.local_day_start(today - 1).unwrap());
        assert!(today - yesterday >= 23 * 3_600_000 && today - yesterday <= 25 * 3_600_000);
    }

    #[test]
    fn visits_group_into_today_yesterday_and_earlier() {
        let starts = (200, 100);
        assert_eq!(
            [history_day(250, starts), history_day(200, starts), history_day(150, starts), history_day(99, starts)],
            ["Today", "Today", "Yesterday", "Earlier"]
        );
    }

    #[test]
    fn only_a_failed_download_that_kept_its_address_can_be_tried_again() {
        let failed = Download { state: "failed".into(), ..download(1, "/d/a.zip") };
        assert_eq!(retry(&failed).map(String::from).as_deref(), Some("https://files.test/1"));
        assert_eq!(retry(&Download { url: String::new(), ..failed.clone() }), None);
        assert_eq!(retry(&Download { url: "a.zip".into(), ..failed.clone() }), None, "a client that lists the name there");
        assert_eq!(retry(&Download { state: "cancelled".into(), ..failed }), None);
        assert_eq!(retry(&download(2, "/d/b.zip")), None);
    }

    #[test]
    fn a_download_says_when_it_was_and_how_long_it_still_takes() {
        let store = Store::open_in_memory().unwrap();
        let noon = 1_766_664_000_000;
        let days = day_starts(&store, noon);
        assert_eq!(when(&store, noon, days), store.local_clock(noon).unwrap());
        assert_eq!(when(&store, days.1, days), "00:00");
        assert_eq!(when(&store, days.1 - 1, days), "Tuesday", "two days before Thursday, 25 December 2025");
        assert_eq!(when(&store, days.0 - 8 * 86_400_000, days), crate::shield_card::long_date("2025-12-17"));
        let over = Duration::from_secs(10);
        assert_eq!(time_left(600, 100, over).as_deref(), Some("about 1 minute left"));
        assert_eq!(time_left(100, 100, over).as_deref(), Some("less than a minute left"));
        assert_eq!(time_left(72_000, 100, over).as_deref(), Some("about 2 hours left"));
        assert_eq!(time_left(u64::MAX, 1, over).as_deref(), Some("more than two days left"));
        assert_eq!((time_left(600, 0, over), time_left(600, 100, Duration::from_secs(1))), (None, None));
    }

    #[test]
    fn downloads_match_their_file_name_only() {
        let all = [download(1, "/home/me/Downloads/report.pdf"), download(2, "/home/me/report/photo.jpg")];
        assert_eq!(download_name(&all[0]), "report.pdf");
        assert_eq!(downloads(&all, "report").map(|d| d.id).collect::<Vec<_>>(), [1]);
        assert_eq!(downloads(&all, "").count(), 2);
    }

    #[test]
    fn a_finished_download_without_its_file_is_missing() {
        let dir = std::env::temp_dir().join(format!("tarn-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("kept.zip");
        std::fs::write(&kept, b"x").unwrap();
        let gone = dir.join("gone.zip").to_string_lossy().into_owned();
        assert!(!download_missing(&download(1, &kept.to_string_lossy())));
        assert!(download_missing(&download(2, &gone)));
        assert!(!download_missing(&Download { state: "failed".into(), ..download(3, &gone) }));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_home_counts_pages_reading_list_downloads_snapshots_and_memory() {
        let bm = |id, parent: Option<Id>, url: Option<&str>, title: &str| Bookmark {
            id,
            profile_id: 1,
            parent_id: parent,
            url: url.map(Into::into),
            title: title.into(),
            position: id,
            created_at: 0,
        };
        let marks = [
            bm(1, None, None, crate::bookmarks::READING_LIST),
            bm(2, Some(1), Some("https://read.test/"), "Later"),
            bm(3, None, Some("https://a.test/"), "A"),
            bm(4, None, None, "Folder"),
            bm(5, Some(4), Some("https://b.test/"), "B"),
        ];
        let downloads = [DownloadStage::Saving, DownloadStage::Held, DownloadStage::Ended];
        let counts = Counts::new(&marks, downloads, 2, Some(1_503_238_553));
        assert_eq!(counts, Counts { bookmarks: 3, reading_list: 1, downloading: 1, snapshots: 2, memory: Some(1_503_238_553) });
        let label = |s| counts.label(s);
        assert_eq!(
            [Shelf::Bookmarks, Shelf::ReadingList, Shelf::Downloads, Shelf::Snapshots, Shelf::Memory].map(label),
            [Some("3".into()), Some("1".into()), Some("1 in progress".into()), Some("2".into()), Some("1.4 GB".into())]
        );
        assert_eq!([Shelf::History, Shelf::Import, Shelf::Notes, Shelf::Snippets, Shelf::Easels].map(label), [None, None, None, None, None]);
    }

    #[test]
    fn an_empty_or_unmeasured_page_says_nothing() {
        let counts = Counts::new(&[], [], 0, None);
        for shelf in [Shelf::Bookmarks, Shelf::ReadingList, Shelf::Downloads, Shelf::Snapshots, Shelf::Memory] {
            assert_eq!(counts.label(shelf), None, "{shelf:?}");
        }
        assert_eq!(Counts { bookmarks: 1234, ..counts }.label(Shelf::Bookmarks).as_deref(), Some(crate::shield_card::thousands(1234).as_str()));
        assert_eq!(Counts { memory: Some(0), ..counts }.label(Shelf::Memory), None);
    }

    #[test]
    fn memory_reads_in_megabytes_then_gigabytes() {
        assert_eq!(memory_size(312 * 1024 * 1024), "312 MB");
        assert_eq!(memory_size(1_503_238_553), "1.4 GB");
    }

    #[test]
    fn a_small_file_reads_in_bytes_not_as_zero_megabytes() {
        assert_eq!(file_size(7), "7 bytes");
        assert_eq!(file_size(12_400), "12 KB");
        assert_eq!(file_size(1_500_000), "1.5 MB");
        assert_eq!(file_size(3_000_000_000), "3.00 GB");
    }

    #[test]
    fn a_size_that_rounds_up_to_the_next_unit_reads_in_that_unit() {
        assert_eq!(file_size(1), "1 byte");
        assert_eq!(file_size(2), "2 bytes");
        assert_eq!(file_size(999_499), "999 KB");
        assert_eq!(file_size(999_500), "1.0 MB");
        assert_eq!(file_size(999_949_999), "999.9 MB");
        assert_eq!(file_size(999_950_000), "1.00 GB");
    }

    #[test]
    fn saving_and_paused_downloads_are_in_progress_and_held_ones_are_not() {
        use DownloadStage::*;
        assert_eq!([Saving, Paused, Held, Ended].map(DownloadStage::in_progress), [true, true, false, false]);
        assert_eq!(Counts::new(&[], [Paused, Saving, Held, Ended, Saving], 0, None).downloading, 3);
    }

    #[test]
    fn memory_used_counts_each_measured_process_once() {
        let footprint = |pid| [(1, 100), (2, 50)].into_iter().find(|(p, _)| *p == pid).map(|(_, b)| b);
        assert_eq!(memory_used([3], footprint), None, "nothing measured yet");
        assert_eq!(memory_used([], footprint), None);
        assert_eq!(memory_used([1, 1, 2, 3], footprint), Some(150));
    }

    #[test]
    fn the_footer_says_return_opens_and_the_platform_key_removes() {
        let open = ("\u{21a9}", "Open");
        assert_eq!(footer_hints("\u{2318}\u{232b}", Some(RowKind::Bookmark), ""), [open, ("\u{2318}\u{232b}", "Remove")]);
        assert_eq!(footer_hints("Delete", Some(RowKind::Visit), "")[1], ("Delete", "Remove"));
        assert_eq!(footer_hints("Delete", Some(RowKind::Snapshot), "")[1], ("Delete", "Remove"));
    }

    #[test]
    fn the_footer_names_remove_only_where_the_key_removes() {
        let open = vec![("\u{21a9}", "Open")];
        assert_eq!(footer_hints("Delete", Some(RowKind::Other), ""), open, "tabs, page links, downloads and actions");
        assert_eq!(footer_hints("Delete", None, ""), open, "no row selected");
        assert_eq!(footer_hints("Delete", Some(RowKind::Bookmark), "news"), open, "the key edits the search");
        assert!(!removes(Some(RowKind::Other), "") && removes(Some(RowKind::Visit), ""));
    }
}
