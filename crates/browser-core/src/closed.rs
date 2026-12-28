// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tabs a window closed, which "Reopen Closed Tab" brings back, and the archive of unused tabs.

use store::{Id, Store, Tab, TabKind, WebEngine};

use crate::bookmarks::top_folder;
use crate::tabs::{Model, SpaceRef, TabKey};
use crate::undo::Step;
use crate::{Core, WebsiteData};

const MAX_CLOSED_TABS: usize = 20;
pub const ARCHIVE_FOLDER: &str = "Archived Tabs";
/// The setting that holds Settings › Browsing › Tabs › "Close unused tabs after", by option name.
pub const ARCHIVE_AFTER_SETTING: &str = "archive_after";
const HOUR: i64 = 3_600_000;
/// The choices for how long an unused tab stays open, in milliseconds; `None` keeps tabs open.
pub const ARCHIVE_AFTER: [(&str, Option<i64>); 4] =
    [("Never", None), ("12 hours", Some(12 * HOUR)), ("1 day", Some(24 * HOUR)), ("7 days", Some(7 * 24 * HOUR))];
/// How often the shells archive unused tabs while running.
pub const ARCHIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(600);

/// The stored choice's place in `ARCHIVE_AFTER`; "Never" when unset or unknown.
pub fn archive_after_index(store: &Store) -> usize {
    let stored = store.setting(ARCHIVE_AFTER_SETTING).ok().flatten();
    ARCHIVE_AFTER.iter().position(|(name, _)| Some(*name) == stored.as_deref()).unwrap_or(0)
}

/// How long an unused tab stays open, in milliseconds; `None` keeps tabs open.
pub fn archive_after(store: &Store) -> Option<i64> {
    ARCHIVE_AFTER[archive_after_index(store)].1
}

#[derive(Debug)]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
    pub state: Option<Vec<u8>>,
    pub position: i64,
    /// The group's id and name; it goes back into the group only while both match.
    pub group: Option<(Id, String)>,
    pub web_engine: Option<WebEngine>,
    /// What its next load counts as; `None` where the shell did not keep that.
    pub link: Option<Opener>,
}

/// Who opened a tab, as `tabs::link_opener` tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opener {
    User,
    /// A link of the page at this address, where it is known, in a tab that has shown no page.
    Link(Option<url::Url>),
}

impl From<Option<Option<url::Url>>> for Opener {
    fn from(link: Option<Option<url::Url>>) -> Opener {
        link.map_or(Opener::User, Opener::Link)
    }
}

#[derive(Debug)]
pub struct ClosedGroup {
    pub name: String,
    pub color: String,
    pub icon: String,
}

/// Tabs closed together, such as a group or "Close All Tabs"; they reopen together.
#[derive(Debug)]
pub struct Closed {
    pub private: bool,
    pub profile_id: Id,
    pub space_id: Id,
    pub tabs: Vec<ClosedTab>,
    pub group: Option<ClosedGroup>,
}

impl Closed {
    pub fn space_ix(&self, spaces: &[SpaceRef]) -> Option<usize> {
        spaces.iter().position(|s| (s.private, s.space.profile_id, s.space.id) == (self.private, self.profile_id, self.space_id))
    }

    /// Recreates the tabs where they were in their space, a closed group as a new group holding
    /// them, and returns the last tab. A tab whose group still exists goes back into it; ids are
    /// reused, so the name must match too.
    pub fn restore<D: WebsiteData>(&self, core: &Core<D>) -> Option<Id> {
        let store = core.store(self.private);
        let group = self.group.as_ref().and_then(|g| {
            let group = store.create_group(self.space_id, &g.name).ok()?;
            store.set_group_color(group.id, &g.color).ok();
            crate::icon::set_group(store, group.id, &g.icon).ok();
            Some(group.id)
        });
        let groups = store.groups(self.space_id).unwrap_or_default();
        let open: Vec<i64> = store
            .tabs(self.space_id)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.kind == TabKind::Ephemeral && t.folder_id.is_none())
            .map(|t| t.position)
            .collect();
        let mut last = None;
        let mut restored = 0;
        let mut tabs: Vec<&ClosedTab> = self.tabs.iter().collect();
        tabs.sort_by_key(|t| t.position);
        for closed in tabs {
            let Ok(tab) = store.create_tab(self.space_id, TabKind::Ephemeral, None, &closed.url, &closed.title) else { continue };
            store.move_tab(tab.id, TabKind::Ephemeral, None, open.iter().filter(|p| **p < closed.position).count() + restored).ok();
            restored += 1;
            store.set_interaction_state(tab.id, closed.state.as_deref()).ok();
            if closed.web_engine.is_some() {
                store.set_tab_web_engine(tab.id, closed.web_engine).ok();
            }
            // Unmarked, the new row counts as a link's until it shows a page.
            if let Some(opener) = closed.link.clone() {
                let from = if let Opener::Link(from) = opener { Some(from) } else { None };
                crate::tabs::set_link_opener(core, TabKey { private: self.private, id: tab.id }, from);
            }
            let old = closed.group.as_ref().filter(|(id, name)| groups.iter().any(|g| g.id == *id && g.name == *name)).map(|(id, _)| *id);
            if let Some(group) = group.or(old) {
                store.set_tab_group(tab.id, Some(group)).ok();
            }
            last = Some(tab.id);
        }
        last
    }
}

/// Recently closed tabs, newest last; a tab only ever returns to the space it was closed in.
#[derive(Default)]
pub struct ClosedTabs {
    entries: Vec<(u64, Closed)>,
    serial: u64,
    memory_only_through: u64,
}

const RECENT: &str = "desktop.recently_closed";

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedClose {
    profile_id: Id,
    space_id: Id,
    store_uuid: String,
    tabs: Vec<SavedTab>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedTab {
    url: String,
    title: String,
    position: i64,
    engine: Option<String>,
    #[serde(default = "unknown_link")]
    link: bool,
}

/// An entry saved without the mark may have been a link that never showed a page.
fn unknown_link() -> bool {
    true
}

fn may_keep(disk: &Store, profile: &store::Profile, raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else { return false };
    let Some(host) = crate::site::site_host(&url) else { return false };
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Ok(site) = disk.site_override(profile.id, host) else { return false };
    shield::ShieldLevel::effective(profile.shield_level, site).policy().save_interaction_state
}

impl Model {
    /// Only web addresses and display metadata survive a restart, never page state or private tabs.
    pub fn save_recent(&mut self, disk: &Store, enabled: bool) {
        if !enabled {
            self.closed_tabs.memory_only_through = self.closed_tabs.serial;
            if disk.setting(RECENT).ok().flatten().is_some() {
                disk.delete_setting(RECENT).ok();
            }
            return;
        }
        let entries: Vec<_> = self
            .closed_tabs
            .entries
            .iter()
            .filter(|(serial, c)| !c.private && *serial > self.closed_tabs.memory_only_through)
            .filter_map(|(_, c)| {
                c.space_ix(&self.spaces)?;
                let profile = disk.profile(c.profile_id).ok()?;
                let tabs: Vec<_> = c
                    .tabs
                    .iter()
                    .filter(|t| may_keep(disk, &profile, &t.url))
                    .map(|t| SavedTab {
                        url: t.url.clone(),
                        title: crate::text::bounded_title(&t.title),
                        position: t.position,
                        engine: t.web_engine.map(|e| e.as_str().to_owned()),
                        link: t.link != Some(Opener::User),
                    })
                    .collect();
                (!tabs.is_empty()).then_some(SavedClose { profile_id: c.profile_id, space_id: c.space_id, store_uuid: profile.data_store_uuid, tabs })
            })
            .collect();
        if let Ok(value) = serde_json::to_string(&entries) {
            disk.set_setting(RECENT, &value).ok();
        }
    }

    pub fn load_recent(&mut self, disk: &Store) {
        let Ok(Some(value)) = disk.setting(RECENT) else { return };
        let Ok(entries) = serde_json::from_str::<Vec<SavedClose>>(&value) else { return };
        for entry in entries.into_iter().take(MAX_CLOSED_TABS) {
            let Ok(profile) = disk.profile(entry.profile_id) else { continue };
            if profile.data_store_uuid != entry.store_uuid {
                continue;
            }
            let tabs: Vec<_> = entry
                .tabs
                .into_iter()
                .filter(|t| may_keep(disk, &profile, &t.url))
                .map(|t| ClosedTab {
                    url: t.url,
                    title: t.title,
                    position: t.position,
                    web_engine: t.engine.as_deref().and_then(WebEngine::parse),
                    group: None,
                    state: None,
                    link: Some(if t.link { Opener::Link(None) } else { Opener::User }),
                })
                .collect();
            let closed = Closed { private: false, profile_id: entry.profile_id, space_id: entry.space_id, tabs, group: None };
            if !closed.tabs.is_empty() && closed.space_ix(&self.spaces).is_some() {
                self.push_closed(closed);
            }
        }
    }
}

impl ClosedTabs {
    /// A deleted group's id goes to the next new group, often under the same name, so tabs closed
    /// from it no longer go back into a group.
    pub fn forget_group(&mut self, private: bool, id: Id) {
        for (_, closed) in self.entries.iter_mut().filter(|(_, c)| c.private == private) {
            for tab in closed.tabs.iter_mut().filter(|t| t.group.as_ref().is_some_and(|(g, _)| *g == id)) {
                tab.group = None;
            }
        }
    }

    pub fn push(&mut self, closed: Closed) -> u64 {
        if self.entries.len() == MAX_CLOSED_TABS {
            self.entries.remove(0);
        }
        self.serial += 1;
        self.entries.push((self.serial, closed));
        self.serial
    }

    /// The newest entry whose space still exists, with that space's index; entries of gone spaces are dropped.
    pub fn pop(&mut self, spaces: &[SpaceRef]) -> Option<(usize, Closed)> {
        while let Some((_, closed)) = self.entries.pop() {
            if let Some(ix) = closed.space_ix(spaces) {
                return Some((ix, closed));
            }
        }
        None
    }

    pub fn take(&mut self, serial: u64, spaces: &[SpaceRef]) -> Option<(usize, Closed)> {
        let at = self.entries.iter().position(|(s, _)| *s == serial)?;
        let (_, closed) = self.entries.remove(at);
        Some((closed.space_ix(spaces)?, closed))
    }

    /// The profile's entries, newest first: serial, a title and the first tab's URL.
    pub fn recent(&self, private: bool, profile_id: Id) -> Vec<(u64, String, String)> {
        let entries = self.entries.iter().rev().filter(|(_, c)| (c.private, c.profile_id) == (private, profile_id));
        entries
            .filter_map(|(serial, c)| {
                let first = c.tabs.first()?;
                let title = match (&c.group, c.tabs.len()) {
                    (Some(group), 1) => format!("{} (1 Tab)", group.name),
                    (Some(group), n) => format!("{} ({n} Tabs)", group.name),
                    (None, 1) if !first.title.is_empty() => first.title.clone(),
                    (None, 1) => first.url.clone(),
                    (None, n) => format!("{n} Tabs"),
                };
                Some((*serial, title, first.url.clone()))
            })
            .collect()
    }

    pub fn newest(&self) -> Option<u64> {
        self.entries.last().map(|(serial, _)| *serial)
    }

    /// Whether entry `serial` is still kept and its space still exists.
    pub fn reopenable(&self, serial: u64, spaces: &[SpaceRef]) -> bool {
        self.entries.iter().any(|(s, closed)| *s == serial && closed.space_ix(spaces).is_some())
    }

    /// Drops the tabs of deleted spaces, so a space that later reuses the id never receives them.
    pub fn retain(&mut self, spaces: &[SpaceRef]) {
        self.entries.retain(|(_, c)| c.space_ix(spaces).is_some());
    }

    pub fn forget_space(&mut self, private: bool, id: Id) {
        self.entries.retain(|(_, c)| (c.private, c.space_id) != (private, id));
    }

    pub fn clear_profile(&mut self, private: bool, profile_id: Id) {
        self.entries.retain(|(_, c)| (c.private, c.profile_id) != (private, profile_id));
    }

    /// Drops the page states of closed tabs whose Back list `url` is in.
    pub fn forget_address(&mut self, private: bool, profile_id: Id, url: &str) {
        let of_profile = self.entries.iter_mut().filter(|(_, c)| (c.private, c.profile_id) == (private, profile_id));
        for tab in of_profile.flat_map(|(_, c)| &mut c.tabs) {
            tab.state.take_if(|state| crate::tabs::holds_address(state, url));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Changes whenever the profile's entries change: their newest serial and count.
    pub fn signature(&self, private: bool, profile_id: Id) -> (Option<u64>, usize) {
        let mut entries = self.entries.iter().filter(|(_, c)| (c.private, c.profile_id) == (private, profile_id));
        let count = entries.clone().count();
        (entries.next_back().map(|(serial, _)| *serial), count)
    }
}

/// Groups no tab is in.
pub fn empty_groups(groups: &[store::Group], tabs: &[Tab]) -> Vec<Id> {
    groups.iter().filter(|g| !tabs.iter().any(|t| t.group_id == Some(g.id))).map(|g| g.id).collect()
}

/// Unpinned tabs other than the active one, last used before `now - max_age`; tabs never used are kept.
pub fn unused_tabs(tabs: &[Tab], active: Option<Id>, now: i64, max_age: i64) -> impl Iterator<Item = &Tab> {
    tabs.iter().filter(move |t| t.kind == TabKind::Ephemeral && Some(t.id) != active && t.last_active > 0 && t.last_active < now - max_age)
}

/// One space's unused tabs on their way into its profile's "Archived Tabs" folder.
#[derive(Debug)]
pub struct Archive {
    private: bool,
    profile_id: Id,
    space_id: Id,
    folder: Id,
    stale: Vec<Tab>,
}

impl Archive {
    pub fn private(&self) -> bool {
        self.private
    }

    pub fn stale(&self) -> &[Tab] {
        &self.stale
    }

    /// Bookmarks each stale tab's page, `urls` in the order of `stale`, once in the folder; a tab
    /// whose bookmark failed stays. `discard` drops a tab's live state just before its row goes,
    /// and groups the archive left empty go last; returns those groups. Archives nothing unless
    /// `urls` has one entry per stale tab.
    pub fn run<D: WebsiteData>(self, core: &Core<D>, now: i64, urls: Vec<String>, mut discard: impl FnMut(TabKey)) -> Vec<Id> {
        if urls.len() != self.stale.len() {
            return Vec::new();
        }
        let store = core.store(self.private);
        let mut kept: Vec<String> =
            store.bookmarks(self.profile_id).unwrap_or_default().into_iter().filter(|b| b.parent_id == Some(self.folder)).filter_map(|b| b.url).collect();
        for (tab, url) in self.stale.iter().zip(urls) {
            let title = if tab.title.is_empty() { url.clone() } else { tab.title.clone() };
            if !kept.contains(&url) && store.add_bookmark(self.profile_id, Some(self.folder), Some(&url), &title, now).is_err() {
                continue;
            }
            kept.push(url);
            discard(TabKey { private: self.private, id: tab.id });
            store.delete_tab(tab.id).ok();
        }
        let left = store.tabs(self.space_id).unwrap_or_default();
        let mut emptied = Vec::new();
        for group in empty_groups(&store.groups(self.space_id).unwrap_or_default(), &left) {
            if self.stale.iter().any(|t| t.group_id == Some(group)) && store.delete_group(group).is_ok() {
                emptied.push(group);
            }
        }
        emptied
    }
}

impl Model {
    /// Puts tabs closed together on the reopen stack and, outside a private space, on the undo
    /// stack; the entry's serial.
    pub fn push_closed(&mut self, closed: Closed) -> u64 {
        let private = closed.private;
        let serial = self.closed_tabs.push(closed);
        self.undo.push(Step::Closed(serial), private);
        serial
    }

    /// The newest step Undo can still take back; a step whose closed tabs were reopened since, or
    /// whose space or moved tab is gone, is skipped.
    pub fn pop_undo<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<Step> {
        let (closed, spaces) = (&self.closed_tabs, &self.spaces);
        self.undo.pop(|step| undoable(closed, spaces, core, step))
    }

    /// Whether Undo would take back a Clean Up, so the shell can let its rows move back.
    pub fn next_undo_is_sort<D: WebsiteData>(&self, core: &Core<D>) -> bool {
        matches!(self.undo.next(|step| undoable(&self.closed_tabs, &self.spaces, core, step)), Some(Step::CleanUp(_)))
    }

    /// The spaces with unpinned tabs unused for `max_age`, so they outlive a restart as bookmarks;
    /// the shell runs each in turn. The active tab is stamped first, so a tab in use never counts
    /// as unused once left.
    pub fn archive_unused<D: WebsiteData>(&self, core: &Core<D>, max_age: i64, now: i64) -> Vec<Archive> {
        if let Some(key) = self.active {
            core.store(key.private).touch_tab(key.id, now).ok();
        }
        let mut archives = Vec::new();
        for space in &self.spaces {
            let (private, profile_id, space_id) = (space.private, space.space.profile_id, space.space.id);
            let store = core.store(private);
            let tabs = store.tabs(space_id).unwrap_or_default();
            let active = self.active.filter(|k| k.private == private).map(|k| k.id);
            let stale: Vec<Tab> = unused_tabs(&tabs, active, now, max_age).cloned().collect();
            let Some(folder) = stale.first().and_then(|_| archive_folder(store, profile_id, now)) else { continue };
            archives.push(Archive { private, profile_id, space_id, folder, stale });
        }
        archives
    }
}

fn archive_folder(store: &Store, profile_id: Id, now: i64) -> Option<Id> {
    let marks = store.bookmarks(profile_id).ok()?;
    top_folder(&marks, ARCHIVE_FOLDER).or_else(|| store.add_bookmark(profile_id, None, None, ARCHIVE_FOLDER, now).ok().map(|b| b.id))
}

fn undoable<D: WebsiteData>(closed: &ClosedTabs, spaces: &[SpaceRef], core: &Core<D>, step: &Step) -> bool {
    match step {
        Step::Closed(serial) => closed.reopenable(*serial, spaces),
        Step::CleanUp(undo) => spaces.iter().any(|s| !s.private && s.space.id == undo.space_id()),
        Step::Moved(from) => core.store(from.key.private).tab(from.key.id).is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCore;
    use store::Space;

    fn space(private: bool, profile_id: Id, id: Id) -> SpaceRef {
        SpaceRef {
            private,
            space: Space {
                id,
                profile_id,
                name: String::new(),
                icon: String::new(),
                position: 0,
                color: String::new(),
                schedule: Default::default(),
                hidden: false,
                theme_id: None,
                data_store_uuid: None,
            },
        }
    }

    #[test]
    fn tabs_closed_with_other_sign_ins_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let other = core.disk.create_space(profile, "Other", "").unwrap().id;
        let mut model = crate::tabs::Model::new(4);
        model.reload_spaces(&core);
        for on in [true, false] {
            let marked = model.spaces.iter().find(|s| s.space.id != other).unwrap().clone();
            let kept = model.closed_tabs.push(closed(false, profile, other, "https://b.test/"));
            model.closed_tabs.push(closed(false, profile, marked.space.id, "https://a.test/"));
            core.set_space_isolated(&marked, on).unwrap();
            model.reload_spaces(&core);
            assert_eq!(model.closed_tabs.newest(), Some(kept), "only the other space's tab may return");
        }
    }

    #[test]
    fn archiving_is_off_by_default_and_follows_the_stored_choice() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(archive_after(&store), None);
        store.set_setting(ARCHIVE_AFTER_SETTING, "1 day").unwrap();
        assert_eq!((archive_after_index(&store), archive_after(&store)), (2, Some(24 * HOUR)));
        store.set_setting(ARCHIVE_AFTER_SETTING, "forever").unwrap();
        assert_eq!(archive_after(&store), None, "an unknown choice keeps tabs open");
    }

    fn tab(url: &str) -> ClosedTab {
        ClosedTab { url: url.into(), title: String::new(), state: None, position: 0, group: None, web_engine: None, link: None }
    }

    fn closed(private: bool, profile_id: Id, space_id: Id, url: &str) -> Closed {
        Closed { private, profile_id, space_id, tabs: vec![tab(url)], group: None }
    }

    fn url(closed: &Closed) -> &str {
        &closed.tabs[0].url
    }

    #[test]
    fn persisted_closes_exclude_private_and_lockdown_pages_and_can_be_erased() {
        let disk = Store::open_in_memory().unwrap();
        let profile = disk.create_profile("Main", "uuid", false).unwrap();
        let id = disk.create_space(profile.id, "Home", "").unwrap().id;
        disk.set_site_override(profile.id, "locked.test", Some(shield::ShieldLevel::Lockdown)).unwrap();
        let mut model = Model::new(4);
        model.spaces = vec![space(false, profile.id, id), space(true, profile.id, id)];
        for (private, url) in [(false, "https://kept.test/"), (true, "https://private.test/"), (false, "https://locked.test/"), (false, "file:///tmp/test")] {
            model.push_closed(closed(private, profile.id, id, url));
        }
        model.save_recent(&disk, true);
        let value = disk.setting(RECENT).unwrap().unwrap();
        assert!(value.contains("kept.test"));
        assert!(!value.contains("private.test") && !value.contains("locked.test") && !value.contains("file:"));
        model.closed_tabs = ClosedTabs::default();
        model.load_recent(&disk);
        assert_eq!(model.closed_tabs.recent(false, profile.id).len(), 1);
        model.save_recent(&disk, false);
        assert_eq!(disk.setting(RECENT).unwrap(), None);
        model.push_closed(closed(false, profile.id, id, "https://after.test/"));
        model.save_recent(&disk, true);
        let value = disk.setting(RECENT).unwrap().unwrap();
        assert!(value.contains("after.test") && !value.contains("kept.test"));
    }

    #[test]
    fn a_link_closed_before_it_loaded_is_still_a_link_after_a_restart() {
        let saved = r#"{"url":"https://a.test/","title":"","position":0,"engine":null"#;
        let link = |json: String| serde_json::from_str::<SavedTab>(&json).unwrap().link;
        assert!(link(format!("{saved}}}")), "saved before links were marked, so not known");
        assert!(!link(format!("{saved},\"link\":false}}")));

        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap().remove(0);
        let id = core.disk.spaces(profile.id).unwrap()[0].id;
        let mut model = Model::new(4);
        model.spaces = vec![space(false, profile.id, id)];
        let from = url::Url::parse("https://secret.test/").ok();
        model.push_closed(Closed {
            tabs: vec![ClosedTab { link: Some(Opener::Link(from.clone())), ..tab("https://a.test/") }],
            ..closed(false, profile.id, id, "")
        });
        model.save_recent(&core.disk, true);
        assert!(!core.disk.setting(RECENT).unwrap().unwrap().contains("secret.test"), "only that it was a link is kept");
        let (_, now) = model.closed_tabs.pop(&model.spaces).unwrap();
        model.load_recent(&core.disk);
        let (_, later) = model.closed_tabs.pop(&model.spaces).unwrap();
        for (entry, link) in [(now, Some(from)), (later, Some(None))] {
            let key = TabKey { private: false, id: entry.restore(&core).unwrap() };
            assert_eq!(crate::tabs::link_opener(&core, key), link);
        }
    }

    #[test]
    fn a_reopened_tab_is_the_users_own_only_where_the_shell_said_so() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap().remove(0);
        let id = core.disk.spaces(profile.id).unwrap()[0].id;
        let mut model = Model::new(4);
        model.spaces = vec![space(false, profile.id, id)];
        for (link, expected) in [(None, Some(None)), (Some(Opener::User), None)] {
            model.push_closed(Closed { tabs: vec![ClosedTab { link, ..tab("https://a.test/") }], ..closed(false, profile.id, id, "") });
            model.save_recent(&core.disk, true);
            let (_, now) = model.closed_tabs.pop(&model.spaces).unwrap();
            model.load_recent(&core.disk);
            let (_, later) = model.closed_tabs.pop(&model.spaces).unwrap();
            for entry in [now, later] {
                let key = TabKey { private: false, id: entry.restore(&core).unwrap() };
                assert_eq!(crate::tabs::link_opener(&core, key), expected);
            }
        }
        let key = TabKey { private: false, id: closed(false, profile.id, id, "https://a.test/").restore(&core).unwrap() };
        core.disk.mark_tab_page_seen(key.id).unwrap();
        assert_eq!(crate::tabs::link_opener(&core, key), None, "a page it showed in a shell that keeps no mark is its own");
    }

    #[test]
    fn the_stack_keeps_the_newest_tabs() {
        let spaces = [space(false, 1, 1)];
        let mut stack = ClosedTabs::default();
        for n in 0..=MAX_CLOSED_TABS {
            stack.push(closed(false, 1, 1, &n.to_string()));
        }
        let mut urls = Vec::new();
        while let Some((ix, tab)) = stack.pop(&spaces) {
            assert_eq!(ix, 0);
            urls.push(url(&tab).to_owned());
        }
        assert_eq!(urls.len(), MAX_CLOSED_TABS);
        assert_eq!((urls[0].as_str(), urls[MAX_CLOSED_TABS - 1].as_str()), ("20", "1"));
    }

    #[test]
    fn the_signature_follows_only_the_profiles_entries() {
        let spaces = [space(false, 1, 1)];
        let mut stack = ClosedTabs::default();
        assert_eq!(stack.signature(false, 1), (None, 0));
        let first = stack.push(closed(false, 1, 1, "a"));
        let middle = stack.push(closed(false, 1, 1, "b"));
        stack.push(closed(false, 1, 1, "c"));
        let before = stack.signature(false, 1);
        stack.push(closed(false, 2, 2, "other"));
        assert_eq!(stack.signature(false, 1), before, "another profile's tab leaves it alone");
        stack.take(middle, &spaces);
        let taken = stack.signature(false, 1);
        assert_ne!(taken, before, "restoring a middle entry changes it");
        for n in 0..MAX_CLOSED_TABS {
            stack.push(closed(false, 2, 2, &n.to_string()));
        }
        assert_ne!(stack.signature(false, 1), taken, "eviction changes it");
        assert!(stack.signature(false, 1).0.is_none_or(|s| s > first));
    }

    #[test]
    fn tabs_return_only_to_their_own_space() {
        let mut stack = ClosedTabs::default();
        stack.push(closed(false, 1, 7, "home"));
        stack.push(closed(true, 3, 7, "private"));
        stack.push(closed(false, 1, 9, "deleted"));
        let spaces = [space(false, 1, 7), space(false, 2, 9), space(true, 4, 7)];
        let (ix, tab) = stack.pop(&spaces).unwrap();
        assert_eq!((ix, url(&tab)), (0, "home"));
        assert!(stack.is_empty());
    }

    #[test]
    fn deleted_spaces_are_pruned() {
        let mut stack = ClosedTabs::default();
        stack.push(closed(false, 1, 1, "kept"));
        stack.push(closed(false, 1, 2, "gone"));
        stack.retain(&[space(false, 1, 1)]);
        let reused = [space(false, 1, 1), space(false, 1, 2)];
        assert_eq!(stack.pop(&reused).map(|(ix, t)| (ix, url(&t).to_owned())), Some((0, "kept".into())));
        assert!(stack.pop(&reused).is_none());
    }

    #[test]
    fn serials_name_the_newest_entry() {
        let mut stack = ClosedTabs::default();
        let first = stack.push(closed(false, 1, 1, "a"));
        let second = stack.push(closed(false, 1, 1, "b"));
        assert!(second > first);
        assert_eq!(stack.newest(), Some(second));
        stack.pop(&[space(false, 1, 1)]);
        assert_eq!(stack.newest(), Some(first));
    }

    #[test]
    fn entries_are_listed_per_profile_and_taken_by_serial() {
        let mut stack = ClosedTabs::default();
        let first = stack.push(closed(false, 1, 1, "https://a.test/"));
        stack.push(closed(false, 2, 2, "https://other.test/"));
        let mut two = closed(false, 1, 1, "https://b.test/");
        two.tabs.push(tab("https://c.test/"));
        let second = stack.push(two);
        let listed = stack.recent(false, 1);
        assert_eq!(listed, [(second, "2 Tabs".into(), "https://b.test/".into()), (first, "https://a.test/".into(), "https://a.test/".into())]);
        let spaces = [space(false, 1, 1)];
        assert_eq!(stack.take(first, &spaces).map(|(ix, c)| (ix, url(&c).to_owned())), Some((0, "https://a.test/".into())));
        assert!(stack.take(first, &spaces).is_none());
        assert_eq!(stack.recent(false, 1).len(), 1);
    }

    #[test]
    fn a_deleted_group_is_forgotten_in_its_own_store() {
        let mut stack = ClosedTabs::default();
        let closed = |private| Closed {
            private,
            profile_id: 1,
            space_id: 1,
            tabs: vec![ClosedTab { group: Some((5, "Group 2".into())), ..tab("https://a.test/") }],
            group: None,
        };
        stack.push(closed(true));
        stack.push(closed(false));
        stack.forget_group(false, 5);
        let group = |stack: &mut ClosedTabs| stack.entries.pop().map(|(_, c)| c.tabs[0].group.clone());
        assert_eq!(group(&mut stack), Some(None), "a new group with the old id and name is not the old one");
        assert_eq!(group(&mut stack), Some(Some((5, "Group 2".into()))), "the other store's ids are its own");
    }

    #[test]
    fn a_closed_group_comes_back_with_its_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let store = &core.disk;
        let profile = store.create_profile("P", "u", false).unwrap().id;
        let space_id = store.create_space(profile, "Home", "").unwrap().id;
        let kept = store.create_group(space_id, "Kept").unwrap().id;
        let mut loose = tab("https://c.test/");
        loose.group = Some((kept, "Kept".into()));
        let group = Some(ClosedGroup { name: "Work".into(), color: "green".into(), icon: "🧰".into() });
        let closed = Closed { private: false, profile_id: profile, space_id, tabs: vec![tab("https://a.test/"), tab("https://b.test/")], group };
        let last = closed.restore(&core).unwrap();
        let groups = store.groups(space_id).unwrap();
        let work = groups.iter().find(|g| g.name == "Work").unwrap();
        assert_eq!((work.color.as_str(), work.icon.as_str()), ("green", "🧰"));
        let tabs = store.tabs(space_id).unwrap();
        let urls: Vec<&str> = tabs.iter().filter(|t| t.group_id == Some(work.id)).map(|t| t.url.as_str()).collect();
        assert_eq!(urls, ["https://a.test/", "https://b.test/"]);
        assert_eq!(tabs.last().unwrap().id, last);

        let mut renamed = tab("https://d.test/");
        renamed.group = Some((kept, "Old name".into()));
        let single = Closed { private: false, profile_id: profile, space_id, tabs: vec![loose, renamed], group: None };
        single.restore(&core).unwrap();
        let tabs = store.tabs(space_id).unwrap();
        let group_of = |url: &str| tabs.iter().find(|t| t.url == url).unwrap().group_id;
        assert_eq!((group_of("https://c.test/"), group_of("https://d.test/")), (Some(kept), None));
    }

    #[test]
    fn a_reopened_tab_returns_to_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.create_profile("P", "u", false).unwrap().id;
        let space_id = core.disk.create_space(profile, "Home", "").unwrap().id;
        let made: Vec<_> =
            ["a", "b", "c", "d"].map(|n| core.disk.create_tab(space_id, TabKind::Ephemeral, None, &format!("https://{n}.test/"), "").unwrap()).into();
        core.disk.delete_tab(made[0].id).unwrap();
        let c = core.disk.tab(made[2].id).unwrap();
        core.disk.delete_tab(c.id).unwrap();
        let mut closed = closed(false, profile, space_id, &c.url);
        closed.tabs[0].position = c.position;
        closed.restore(&core).unwrap();
        let urls: Vec<_> = core.disk.tabs(space_id).unwrap().into_iter().map(|t| t.url).collect();
        assert_eq!(urls, ["https://b.test/", "https://c.test/", "https://d.test/"], "a gap left by an earlier close does not shift it");
    }

    #[test]
    fn reopened_tabs_return_to_their_places_in_any_order() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.create_profile("P", "u", false).unwrap().id;
        let space_id = core.disk.create_space(profile, "Home", "").unwrap().id;
        let made: Vec<_> =
            ["a", "b", "c", "d"].map(|n| core.disk.create_tab(space_id, TabKind::Ephemeral, None, &format!("https://{n}.test/"), "").unwrap()).into();
        let gone: Vec<_> = [3, 1].map(|ix| core.disk.tab(made[ix].id).unwrap()).into();
        let mut closed = closed(false, profile, space_id, &gone[0].url);
        closed.tabs[0].position = gone[0].position;
        let second =
            ClosedTab { url: gone[1].url.clone(), title: String::new(), state: None, position: gone[1].position, group: None, web_engine: None, link: None };
        closed.tabs.push(second);
        gone.iter().for_each(|t| core.disk.delete_tab(t.id).unwrap());
        closed.restore(&core).unwrap();
        let urls: Vec<_> = core.disk.tabs(space_id).unwrap().into_iter().map(|t| t.url).collect();
        assert_eq!(urls, ["https://a.test/", "https://b.test/", "https://c.test/", "https://d.test/"]);
    }

    #[test]
    fn a_reopened_tab_keeps_its_engine() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let store = core.store(true);
        let profile = store.create_profile("P", "u", true).unwrap().id;
        let space_id = store.create_space(profile, "Home", "").unwrap().id;
        let mut chromium = tab("https://a.test/");
        chromium.web_engine = Some(WebEngine::Chromium);
        let closed = Closed { private: true, profile_id: profile, space_id, tabs: vec![chromium, tab("https://b.test/")], group: None };
        closed.restore(&core).unwrap();
        assert!(core.disk.tabs(space_id).unwrap().is_empty(), "a private tab comes back in the private store");
        let engines: Vec<_> = store.tabs(space_id).unwrap().into_iter().map(|t| (t.url, t.web_engine)).collect();
        assert_eq!(engines, [("https://a.test/".into(), Some(WebEngine::Chromium)), ("https://b.test/".into(), None)]);
    }

    #[test]
    fn only_unused_unpinned_inactive_tabs_are_archived() {
        let tab = |id: Id, kind: TabKind, last_active: i64| Tab {
            id,
            space_id: 1,
            folder_id: None,
            kind,
            url: String::new(),
            title: String::new(),
            position: 0,
            last_active,
            group_id: (id == 6).then_some(9),
            pinned_url: None,
            custom_title: String::new(),
            web_engine: None,
        };
        let tabs = [
            tab(1, TabKind::Ephemeral, 100),
            tab(2, TabKind::Ephemeral, 950),
            tab(3, TabKind::Pinned, 100),
            tab(4, TabKind::Tile, 100),
            tab(5, TabKind::Ephemeral, 100),
            tab(6, TabKind::Ephemeral, 100),
            tab(7, TabKind::Ephemeral, 0),
        ];
        let ids: Vec<Id> = unused_tabs(&tabs, Some(5), 1000, 500).map(|t| t.id).collect();
        assert_eq!(ids, [1, 6]);
        let group = |id| store::Group { id, space_id: 1, name: String::new(), position: 0, collapsed: false, color: String::new(), icon: String::new() };
        assert_eq!(empty_groups(&[group(9), group(11)], &tabs), [11]);
    }

    #[test]
    fn unused_tabs_move_into_the_archive_folder_once() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let mut model = Model::new(4);
        model.reload_spaces(&core);
        model.switch_space(&core, 0).unwrap();
        let (profile, space) = (model.spaces[0].space.profile_id, model.spaces[0].space.id);
        let work = core.disk.create_space(profile, "Work", "").unwrap().id;
        model.reload_spaces(&core);
        let tab = |space, url: &str, title: &str, at| {
            let t = core.disk.create_tab(space, TabKind::Ephemeral, None, url, title).unwrap();
            core.disk.touch_tab(t.id, at).unwrap();
            t
        };
        let (old, twin, fresh, active) = (
            tab(space, "https://a.test/", "", 10),
            tab(space, "https://a.test/", "A", 10),
            tab(space, "https://b.test/", "", 990),
            tab(space, "https://c.test/", "", 10),
        );
        let elsewhere = tab(work, "https://a.test/", "", 10);
        let group = core.disk.create_group(space, "G").unwrap().id;
        core.disk.set_tab_group(old.id, Some(group)).unwrap();
        let waiting = core.disk.create_group(space, "Empty").unwrap().id;
        model.active = Some(TabKey { private: false, id: active.id });
        let mut discarded = Vec::new();
        let archives = model.archive_unused(&core, 500, 1000);
        assert_eq!(archives.len(), 2);
        let mut emptied = Vec::new();
        for archive in archives {
            let urls = archive.stale().iter().map(|t| t.url.clone()).collect();
            emptied.extend(archive.run(&core, 1000, urls, |k| {
                assert!(core.disk.tab(k.id).is_ok(), "the shell drops a tab's live state while its row exists");
                discarded.push(k.id);
            }));
        }
        assert_eq!(emptied, [group]);
        assert_eq!(discarded, [old.id, twin.id, elsewhere.id]);
        let left: Vec<Id> = core.disk.tabs(space).unwrap().into_iter().map(|t| t.id).collect();
        assert_eq!(left, [fresh.id, active.id]);
        assert!(core.disk.tabs(work).unwrap().is_empty());
        let groups: Vec<Id> = core.disk.groups(space).unwrap().into_iter().map(|g| g.id).collect();
        assert_eq!(groups, [waiting], "a group the archive emptied goes, one already empty stays");
        let marks = core.disk.bookmarks(profile).unwrap();
        let folder = marks.iter().find(|b| b.title == ARCHIVE_FOLDER).unwrap().id;
        let archived: Vec<(&str, &str)> = marks.iter().filter(|b| b.parent_id == Some(folder)).map(|b| (b.url.as_deref().unwrap(), b.title.as_str())).collect();
        assert_eq!(archived, [("https://a.test/", "https://a.test/")], "one bookmark per page across the profile's spaces, titled by its URL when untitled");
        assert_eq!(core.disk.tab(active.id).unwrap().last_active, 1000, "the active tab is stamped");
        assert!(model.archive_unused(&core, 500, 1000).is_empty(), "nothing is unused");
    }
}
