// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One window's spaces and tabs: which space it shows, that space's tabs, folders and groups,
//! the active tab, the live tabs' lifecycle and the tabs it closed. The shell keeps the views.

use std::collections::{HashMap, HashSet};

use engine::lifecycle::Lifecycle;
use shield::ShieldLevel;
use store::{Folder, Group, Id, SavedWindow, Space, Tab, TabKind, WebEngine};
use url::Url;

use crate::assistant::{Origin, ProfileKind};
use crate::closed::ClosedTabs;
use crate::layout::TabPlacement;
use crate::split::Splits;
use crate::{Core, WebsiteData};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TabKey {
    pub private: bool,
    pub id: Id,
}

/// A tab the assistant's tab picker lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabChoice {
    pub key: TabKey,
    pub title: String,
    pub url: String,
    /// Its page is loaded and can be read; a sleeping tab shows as unavailable.
    pub awake: bool,
}

pub const TEAR_OFF_EDGE: f32 = 12.;

pub fn near_edge(x: f32, y: f32, width: f32, height: f32) -> bool {
    x < TEAR_OFF_EDGE || y < TEAR_OFF_EDGE || x > width - TEAR_OFF_EDGE || y > height - TEAR_OFF_EDGE
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Torn {
    pub key: TabKey,
    pub from: Id,
    pub confined: Option<(bool, Id)>,
}

impl Torn {
    pub fn place<D: WebsiteData>(&self, core: &Core<D>) -> (Option<Id>, Option<Id>) {
        let space = self.confined.map(|(_, id)| id).or_else(|| core.store(self.key.private).tab(self.key.id).ok().map(|t| t.space_id));
        crate::windows::saved_place(self.key.private, space, Some(self.key.id))
    }

    /// Puts a tab whose new window could not open back in the space it came from.
    pub fn undo<D: WebsiteData>(&self, core: &Core<D>) {
        if let Some((private, id)) = self.confined {
            let store = core.store(private);
            if store.move_tab_to_space(self.key.id, self.from).is_ok() && store.tab(self.key.id).is_ok_and(|t| t.space_id == self.from) {
                store.delete_space(id).ok();
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpaceRef {
    pub private: bool,
    pub space: Space,
}

/// A space's tabs, folders and groups as stored.
pub type Lists = (Vec<Tab>, Vec<Folder>, Vec<Group>);

pub struct Model {
    pub spaces: Vec<SpaceRef>,
    pub space_ix: usize,
    pub tabs: Vec<Tab>,
    pub folders: Vec<Folder>,
    pub groups: Vec<Group>,
    /// The open folders of the current space's store.
    pub expanded: HashSet<Id>,
    /// The other store's open folders; private and on-disk folders number their ids apart.
    other_expanded: HashSet<Id>,
    /// Whether `expanded` holds the private store's folders.
    expanded_private: bool,
    pub active: Option<TabKey>,
    pub lifecycle: Lifecycle<TabKey>,
    pub closed_tabs: ClosedTabs,
    /// What Undo takes back: closes, Clean Ups and sidebar moves of this window.
    pub undo: crate::undo::Stack,
    /// The saved active tab, picked once the window's space is shown.
    pub(crate) restore_tab: Option<Id>,
    /// The private-store space of this window's burner tab; other windows' burners stay hidden.
    pub burner: Option<Id>,
    burner_profile: Option<Id>,
    /// The profile of an AI agent's window (S31), whose one space the window is kept to.
    pub agent_profile: Option<Id>,
    agent_throwaway: bool,
    pub confined: Option<(bool, Id)>,
    /// Each tab a link opened, with the tab it opened from, in memory only.
    openers: HashMap<TabKey, TabKey>,
    /// Tabs whose page retitled itself in the background since they were last shown, in memory only.
    unread: HashSet<TabKey>,
    /// The current space's live folder items the user has not opened yet (`live_folder`).
    live_unread: HashSet<Id>,
    pull_request_group: bool,
    /// Loose tabs come before the groups, as the sidebar with the toolbar in it shows them.
    pub loose_first: bool,
    /// The spaces on disk this window left, the last one first; in memory only.
    left_on_disk: Vec<Id>,
}

/// A new profile of the private store at Strict with one space, which keeps nothing.
fn throwaway<D: WebsiteData>(core: &Core<D>, name: &str, temporary: bool) -> Option<(store::Profile, Space)> {
    let store = core.store(true);
    let profile = store.create_profile(name, &uuid::Uuid::new_v4().to_string(), true).ok()?;
    let space = store
        .set_profile_shield_level(profile.id, ShieldLevel::Strict)
        .and_then(|_| if temporary { store.create_temporary_space(profile.id, name, None) } else { store.create_space(profile.id, name, "") });
    let Ok(space) = space else {
        store.delete_profile(profile.id).ok();
        return None;
    };
    core.burners.borrow_mut().insert(profile.id);
    Some((profile, space))
}

/// How a new tab was opened, which decides where `Model::insert_index` puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Typed, a new tab, or opened from outside a page.
    Typed,
    /// A link or a pop-up of this tab.
    Link(TabKey),
}

impl Model {
    /// `live_tabs` is how many tabs keep a live view before the least recent one sleeps.
    pub fn new(live_tabs: usize) -> Self {
        Model {
            spaces: Vec::new(),
            space_ix: 0,
            tabs: Vec::new(),
            folders: Vec::new(),
            groups: Vec::new(),
            expanded: HashSet::new(),
            other_expanded: HashSet::new(),
            expanded_private: false,
            active: None,
            lifecycle: Lifecycle::new(live_tabs),
            closed_tabs: ClosedTabs::default(),
            undo: crate::undo::Stack::default(),
            restore_tab: None,
            burner: None,
            burner_profile: None,
            agent_profile: None,
            agent_throwaway: false,
            confined: None,
            openers: HashMap::new(),
            unread: HashSet::new(),
            live_unread: HashSet::new(),
            pull_request_group: false,
            loose_first: false,
            left_on_disk: Vec::new(),
        }
    }

    /// Marks `key` unread when its loaded page changes a title it already had while another tab is shown.
    pub fn note_title(&mut self, key: TabKey, old: &str, new: &str, loading: bool) {
        if self.active != Some(key) && !loading && !old.is_empty() && old != new {
            self.unread.insert(key);
        }
    }

    /// Clears the shown tab's mark.
    pub fn seen(&mut self) {
        if let Some(key) = self.active {
            self.unread.remove(&key);
        }
    }

    /// Whether `key` changed since it was last shown.
    pub fn unread(&self, key: TabKey) -> bool {
        self.active != Some(key) && (self.unread.contains(&key) || !key.private && self.live_unread.contains(&key.id))
    }

    /// Forgets that the live item `key` is unread; true when it was.
    pub(crate) fn take_live_unread(&mut self, key: TabKey) -> bool {
        !key.private && self.live_unread.remove(&key.id)
    }

    pub fn burner_shown(&self) -> bool {
        self.burner.is_some() && self.current_space().is_some_and(|s| s.private && Some(s.space.id) == self.burner)
    }

    /// The index of a new burner space: its own private-store profile at Strict, so its website
    /// data lives in a store of its own that goes with it.
    pub fn open_burner<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<usize> {
        if self.confined.is_some() {
            return None;
        }
        let (profile, space) = throwaway(core, "Burner", false)?;
        self.burner = Some(space.id);
        self.burner_profile = Some(profile.id);
        self.reload_spaces(core);
        self.spaces.iter().position(|s| s.private && s.space.id == space.id)
    }

    /// A window for an AI agent: kept to the one space of a new throwaway profile at Strict,
    /// hidden from other windows and keeping nothing, as a burner, but holding several tabs.
    pub fn open_agent<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<usize> {
        let (profile, space) = throwaway(core, "Agent", true)?;
        self.agent_profile = Some(profile.id);
        self.agent_throwaway = true;
        Some(self.confine(core, true, space.id))
    }

    pub fn open_agent_in<D: WebsiteData>(&mut self, core: &Core<D>, profile: Id) -> Option<usize> {
        let space = core.store(false).create_temporary_space(profile, store::AGENT_SPACE, None).ok()?;
        self.agent_profile = Some(profile);
        self.agent_throwaway = false;
        Some(self.confine(core, false, space.id))
    }

    /// Whether the agent's window runs in a throwaway profile that `burn_agent` deletes.
    pub fn agent_throwaway(&self) -> bool {
        self.agent_throwaway
    }

    /// The agent's profile keeps Strict for its whole life (S31).
    pub fn shield_fixed(&self, private: bool, profile: Id) -> bool {
        private && self.agent_profile == Some(profile)
    }

    /// Deletes everything of the agent's profile and drops its runtime with the data store, as `burn`.
    pub fn burn_agent<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<Id> {
        let profile = self.agent_profile.take()?;
        if !std::mem::take(&mut self.agent_throwaway) {
            return None;
        }
        self.confined = None;
        self.empty_private(core, profile);
        Some(profile)
    }

    /// The burner's profile. What still runs in it has to stop before `burn`, after which nothing reaches it.
    pub fn burner_profile(&self) -> Option<(bool, Id)> {
        self.burner_profile.map(|id| (true, id))
    }

    pub fn burner_tabs<D: WebsiteData>(&self, core: &Core<D>) -> Vec<TabKey> {
        let tabs = self.burner.map(|space| core.store(true).tabs(space).unwrap_or_default()).unwrap_or_default();
        tabs.into_iter().map(|t| TabKey { private: true, id: t.id }).collect()
    }

    /// Deletes every row of the burner's profile but the profile itself, drops its runtime with
    /// the data store, and returns the profile. The emptied profile row and its `Core::burners` entry stay until the
    /// last window closes, so its id is never reused by a profile that keeps records while a late
    /// download of the burner still reports it. Nothing of it was ever on disk.
    pub fn burn<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<Id> {
        self.burner = None;
        let profile = self.burner_profile.take()?;
        self.empty_private(core, profile);
        Some(profile)
    }

    /// The index of the space Close Private Space closes: the shown one if it is private, else the first private one.
    pub fn private_to_close(&self) -> Option<usize> {
        let closes = |ix: &usize| self.spaces[*ix].private && self.confined.is_none();
        Some(self.space_ix).filter(|ix| *ix < self.spaces.len()).filter(closes).or_else(|| (0..self.spaces.len()).find(closes))
    }

    /// Closes the private space's profile with all its spaces, as `burn`: the next private space starts anew.
    pub fn close_private<D: WebsiteData>(&mut self, core: &Core<D>, profile: Id) {
        core.burners.borrow_mut().insert(profile);
        self.empty_private(core, profile);
        self.closed_tabs.clear_profile(true, profile);
    }

    fn empty_private<D: WebsiteData>(&mut self, core: &Core<D>, profile: Id) {
        core.store(true).empty_profile(profile).ok();
        core.profiles.borrow_mut().remove(&(true, profile));
        self.reload_spaces(core);
    }

    pub fn current_space(&self) -> Option<&SpaceRef> {
        self.spaces.get(self.space_ix)
    }

    pub fn tabs_showing<D: WebsiteData>(&self, core: &Core<D>, url: &Url) -> Vec<(TabKey, Tab, Option<String>)> {
        let Some(current) = self.current_space() else { return Vec::new() };
        let (private, profile_id) = (current.private, current.space.profile_id);
        let key = |t: &Tab| TabKey { private, id: t.id };
        let mut out: Vec<_> = self.tabs.iter().filter(|t| self.active != Some(key(t)) && same_page(url, &t.url)).map(|t| (key(t), t.clone(), None)).collect();
        for (ix, space) in self.spaces.iter().enumerate() {
            if ix == self.space_ix || space.private != private || space.space.profile_id != profile_id {
                continue;
            }
            let tabs = core.store(private).tabs(space.space.id).unwrap_or_default();
            out.extend(tabs.into_iter().filter(|t| same_page(url, &t.url)).map(|t| (key(&t), t, Some(space.space.name.clone()))));
        }
        out
    }

    pub fn private(&self) -> bool {
        self.current_space().is_some_and(|s| s.private)
    }

    pub fn profile(&self) -> Option<(bool, Id)> {
        self.current_space().map(|s| (s.private, s.space.profile_id))
    }

    pub fn key(&self, tab: &Tab) -> TabKey {
        TabKey { private: self.private(), id: tab.id }
    }

    pub fn tab(&self, key: TabKey) -> Option<&Tab> {
        (key.private == self.private()).then(|| self.tabs.iter().find(|t| t.id == key.id))?
    }

    pub fn tab_mut(&mut self, key: TabKey) -> Option<&mut Tab> {
        (key.private == self.private()).then(|| self.tabs.iter_mut().find(|t| t.id == key.id))?
    }

    /// The tab whichever space it is in.
    pub fn stored_tab<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Option<Tab> {
        self.tab(key).cloned().or_else(|| core.store(key.private).tab(key.id).ok())
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|k| self.tab(k))
    }

    /// The tab New Tab keeps, focusing its address field, instead of opening a second blank one:
    /// the current tab while it shows no page, unless it is pinned or in Split View. `committed` is
    /// the page its view last committed and `pending` the load under way; a load of a real address,
    /// or one stored for the tab, counts as a page while the view still shows `about:blank`.
    pub fn new_tab_reuses(&self, committed: &str, pending: Option<&str>, splits: &crate::split::Splits<TabKey>) -> Option<TabKey> {
        let tab = self.active_tab()?;
        let key = self.key(tab);
        let blank = |url: &str| url.is_empty() || url == "about:blank";
        (blank(committed) && pending.is_none_or(blank) && blank(&tab.url) && tab.kind != TabKind::Pinned && !splits.contains(key)).then_some(key)
    }

    /// Reads every space of both stores; the current space stays current, or the index points past
    /// the end when it is gone, so nothing reads or slides from a stale entry.
    pub fn reload_spaces<D: WebsiteData>(&mut self, core: &Core<D>) {
        let mut spaces = Vec::new();
        if let Some((private, id)) = self.confined {
            match core.store(private).temporary_space(id) {
                Ok(space) => spaces.push(SpaceRef { private, space }),
                Err(_) => self.confined = None,
            }
        }
        for private in [false, true].into_iter().filter(|_| self.confined.is_none()) {
            let store = core.store(private);
            for profile in store.profiles().unwrap_or_default() {
                let burner = private && core.burners.borrow().contains(&profile.id);
                let spaces_of = store.spaces(profile.id).unwrap_or_default().into_iter().filter(|s| !burner || Some(s.id) == self.burner);
                spaces.extend(spaces_of.map(|space| SpaceRef { private, space }));
            }
        }
        let current = self.current_space().map(|s| (s.private, s.space.id));
        for old in std::mem::replace(&mut self.spaces, spaces) {
            let now = self.spaces.iter().find(|s| (s.private, s.space.id) == (old.private, old.space.id));
            if now.is_some_and(|s| s.space.data_store_uuid != old.space.data_store_uuid) {
                self.closed_tabs.forget_space(old.private, old.space.id);
            }
        }
        self.space_ix = current.and_then(|c| self.spaces.iter().position(|s| (s.private, s.space.id) == c)).unwrap_or(self.spaces.len());
    }

    pub fn space_lists<D: WebsiteData>(&self, core: &Core<D>, ix: usize) -> Lists {
        let Some(space) = self.spaces.get(ix) else { return Default::default() };
        let store = core.store(space.private);
        let id = space.space.id;
        (store.tabs(id).unwrap_or_default(), store.folders(id).unwrap_or_default(), store.groups(id).unwrap_or_default())
    }

    /// Replaces the current space's lists and returns the old tabs.
    pub fn reload_space<D: WebsiteData>(&mut self, core: &Core<D>) -> Vec<Tab> {
        let (tabs, folders, groups) = self.space_lists(core, self.space_ix);
        self.live_unread = match self.spaces.get(self.space_ix) {
            Some(s) if !s.private => core.store(false).unread_live_items(s.space.id).unwrap_or_default(),
            _ => HashSet::new(),
        };
        self.pull_request_group = crate::prefs::PULL_REQUEST_GROUP.on(&core.disk);
        let mut tabs = tabs;
        if let Some(s) = self.spaces.get(self.space_ix).filter(|s| !s.private && self.confined.is_none() && crate::prefs::FAVORITES_EVERYWHERE.on(&core.disk)) {
            let mut seen: HashSet<String> = tabs.iter().filter(|t| t.kind == TabKind::Tile).map(|t| t.url.clone()).collect();
            let same = |o: &store::Space| (o.profile_id, &o.data_store_uuid) == (s.space.profile_id, &s.space.data_store_uuid);
            let others = self.spaces.iter().filter(|o| !o.private && same(&o.space) && o.space.id != s.space.id);
            for other in others {
                let tiles = core.disk.tabs(other.space.id).unwrap_or_default().into_iter().filter(|t| t.kind == TabKind::Tile);
                // One on screen stays when a link in it leads to the address of another.
                let shown = |k: TabKey| self.active == Some(k) || self.tab(k).is_some() && self.lifecycle.live().any(|l| l == k);
                tabs.extend(tiles.filter(|t| seen.insert(t.url.clone()) || shown(TabKey { private: false, id: t.id })));
            }
        }
        self.folders = folders;
        self.groups = groups;
        std::mem::replace(&mut self.tabs, tabs)
    }

    /// Shows the space at `ix`, with no active tab yet, and returns the lists it showed before.
    pub fn switch_space<D: WebsiteData>(&mut self, core: &Core<D>, ix: usize) -> Option<(usize, Lists)> {
        if ix >= self.spaces.len() {
            return None;
        }
        if let Some(left) = self.current_space().filter(|s| !s.private) {
            let id = left.space.id;
            self.left_on_disk.retain(|other| *other != id);
            self.left_on_disk.insert(0, id);
        }
        self.active = None;
        let from = std::mem::replace(&mut self.space_ix, ix);
        if self.private() != self.expanded_private {
            std::mem::swap(&mut self.expanded, &mut self.other_expanded);
            self.expanded_private = self.private();
        }
        let old = (std::mem::take(&mut self.tabs), std::mem::take(&mut self.folders), std::mem::take(&mut self.groups));
        self.reload_space(core);
        Some((from, old))
    }

    /// The space a window opens on: its saved one, else the space whose tab was used last.
    pub fn launch_space<D: WebsiteData>(&mut self, core: &Core<D>, saved: &SavedWindow) -> usize {
        if let Some(id) = saved.space_id.filter(|id| core.disk.temporary_space(*id).is_ok()) {
            self.restore_tab = saved.active_tab_id;
            return self.confine(core, false, id);
        }
        let (space, tab) = crate::windows::restore(saved, &core.disk);
        self.restore_tab = tab;
        space.and_then(|id| self.spaces.iter().position(|s| !s.private && s.space.id == id)).unwrap_or_else(|| {
            self.spaces
                .iter()
                .enumerate()
                .filter_map(|(ix, s)| core.disk.tabs(s.space.id).ok()?.into_iter().max_by_key(|t| t.last_active).map(|t| (ix, t.last_active)))
                .max_by_key(|(_, at)| *at)
                .map_or(0, |(ix, _)| ix)
        })
    }

    pub fn confine<D: WebsiteData>(&mut self, core: &Core<D>, private: bool, id: Id) -> usize {
        self.confined = Some((private, id));
        self.reload_spaces(core);
        0
    }

    pub fn release_confined<D: WebsiteData>(&mut self, core: &Core<D>) {
        if let Some((private, id)) = self.confined.take().filter(|(private, id)| core.store(*private).temporary_space(*id).is_ok()) {
            core.store(private).delete_space(id).ok();
        }
    }

    pub fn tear_off<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, url: &str, temporary: bool) -> Option<Torn> {
        let tab = self.tab(key).filter(|_| core.store(key.private).tab(key.id).is_ok())?;
        let from = tab.space_id;
        if !self.tears_into_temporary(key, temporary)? {
            return Some(Torn { key, from, confined: None });
        }
        let store = core.store(key.private);
        let home = self.space_of(core, key)?.space.clone();
        let space = store.create_temporary_space(home.profile_id, "Temporary", home.data_store_uuid.as_deref()).ok()?;
        store.update_tab_page(key.id, url, &tab.title).ok();
        let moved = store.move_tab_to_space(key.id, space.id).is_ok() && store.tab(key.id).is_ok_and(|t| t.space_id == space.id);
        if !moved {
            if store.tabs(space.id).is_ok_and(|tabs| tabs.is_empty()) {
                store.delete_space(space.id).ok();
            }
            return None;
        }
        Some(Torn { key, from, confined: Some((key.private, space.id)) })
    }

    pub fn tears_into_temporary(&self, key: TabKey, temporary: bool) -> Option<bool> {
        let tab = self.tab(key).filter(|_| !self.burner_shown() && self.agent_profile.is_none() && (self.confined.is_none() || self.tabs.len() > 1))?;
        Some(self.confined.is_some() || temporary && tab.kind == TabKind::Ephemeral)
    }

    pub fn tear_off_label(&self, key: TabKey, temporary: bool) -> Option<&'static str> {
        self.tears_into_temporary(key, temporary).map(|t| if t { "Opens in a temporary window" } else { "Opens in a new window" })
    }

    pub fn launch_torn<D: WebsiteData>(&mut self, core: &Core<D>, torn: Torn) -> Option<usize> {
        let ix = match torn.confined {
            Some((private, id)) => self.confine(core, private, id),
            None => {
                let space = core.store(torn.key.private).tab(torn.key.id).ok()?.space_id;
                self.spaces.iter().position(|s| s.private == torn.key.private && s.space.id == space)?
            }
        };
        self.restore_tab = Some(torn.key.id);
        Some(ix)
    }

    /// The space a window goes back to on leaving a burner or private space: `from` while it is still
    /// listed and is not the burner, else the first space on disk.
    pub fn way_back(&self, from: Option<(bool, Id)>) -> usize {
        let ix = self.spaces.iter().position(|s| Some((s.private, s.space.id)) == from && !(s.private && Some(s.space.id) == self.burner));
        ix.or_else(|| self.spaces.iter().position(|s| !s.private)).unwrap_or(0)
    }

    /// The space closing the private space goes back to: the last one on disk this window left.
    pub fn way_back_from_private(&self) -> usize {
        self.way_back(self.left_on_disk.first().map(|id| (false, *id)))
    }

    /// The index of the private space, creating it and its profile, at the current profile's Shield
    /// level, when there is none.
    pub fn private_space<D: WebsiteData>(&mut self, core: &Core<D>) -> Option<usize> {
        self.private_space_from(core, self.profile())
    }

    /// Brings the private space at `ix` up to the Shield level of `from`, the profile it is opened
    /// from, unless the user set its level; its profile when that raised it.
    pub fn raise_private<D: WebsiteData>(&self, core: &Core<D>, ix: usize, from: Option<(bool, Id)>) -> Option<Id> {
        let id = self.spaces.get(ix).filter(|s| s.private)?.space.profile_id;
        let level = from.and_then(|(private, id)| core.store(private).profile(id).ok())?.shield_level;
        core.store(true).raise_private_level(id, level).ok().filter(|raised| *raised)?;
        if let Some(rt) = core.profiles.borrow_mut().get_mut(&(true, id)) {
            rt.profile.shield_level = level;
        }
        Some(id)
    }

    /// As `private_space`, for a window opened from one that shows the profile `from`.
    pub fn private_space_from<D: WebsiteData>(&mut self, core: &Core<D>, from: Option<(bool, Id)>) -> Option<usize> {
        if self.confined.is_some() {
            return None;
        }
        if let Some(ix) = self.spaces.iter().position(|s| s.private && Some(s.space.id) != self.burner) {
            return Some(ix);
        }
        let uuid = uuid::Uuid::new_v4().to_string();
        let profile = core.store(true).create_profile("Private", &uuid, true).ok()?;
        core.store(true).create_space(profile.id, "Private", "").ok()?;
        self.reload_spaces(core);
        let ix = self.spaces.iter().position(|s| s.private && Some(s.space.id) != self.burner).unwrap_or(0);
        self.raise_private(core, ix, from);
        Some(ix)
    }

    /// The current space's tabs in the order the sidebar lists them.
    pub fn visible_tab_order(&self) -> Vec<TabKey> {
        let private = self.private();
        let active = self.active.filter(|k| k.private == private).map(|k| k.id);
        visible_order(&self.tabs, &self.folders, &self.groups, &self.expanded, active, self.loose_first, self.top_group())
            .into_iter()
            .map(|id| TabKey { private, id })
            .collect()
    }

    /// The current space's tabs but tiles in the sidebar's order, as if every folder and group
    /// were open: the order of a list of every tab.
    pub fn open_tab_order(&self) -> Vec<TabKey> {
        let private = self.private();
        let tabs: Vec<Tab> = self.tabs.iter().filter(|t| t.kind != TabKind::Tile).cloned().collect();
        let groups: Vec<Group> = self.groups.iter().map(|g| Group { collapsed: false, ..g.clone() }).collect();
        let expanded = self.folders.iter().map(|f| f.id).collect();
        visible_order(&tabs, &self.folders, &groups, &expanded, None, self.loose_first, self.top_group()).into_iter().map(|id| TabKey { private, id }).collect()
    }

    /// The `n`th visible tab, counted from 1; 9 is the last, as in other browsers.
    pub fn slot(&self, n: usize) -> Option<TabKey> {
        let order = self.visible_tab_order();
        tab_slot(order.len(), n).map(|ix| order[ix])
    }

    pub fn cycled(&self, forward: bool) -> Option<TabKey> {
        let order = self.visible_tab_order();
        let current = order.iter().position(|k| Some(*k) == self.active);
        cycle_index(order.len(), current, forward).map(|ix| order[ix])
    }

    pub fn zone_len(&self, kind: TabKind, folder: Option<Id>) -> usize {
        let space = self.current_space().map(|s| s.space.id);
        self.tabs.iter().filter(|t| t.kind == kind && t.folder_id == folder && Some(t.space_id) == space).count()
    }

    /// `tab`'s index in its zone, the index `Store::move_tab` takes; stored positions keep gaps
    /// after a close, so they are not indexes.
    pub fn zone_index(&self, tab: &Tab) -> usize {
        self.tabs.iter().filter(|t| t.kind == tab.kind && t.folder_id == tab.folder_id && t.space_id == tab.space_id && t.position < tab.position).count()
    }

    /// The index `Store::move_tab` takes to put `dragged` just before `target`, or just after it
    /// when `below`: one less when it comes from above in the same zone, since the store takes it
    /// out of the list first.
    pub fn drop_index(&self, dragged: TabKey, target: &Tab, below: bool) -> usize {
        let from_above = self.tab(dragged).is_some_and(|t| t.kind == target.kind && t.folder_id == target.folder_id && t.position < target.position);
        self.zone_index(target) + usize::from(below) - usize::from(from_above)
    }

    /// Whether `key` is a tile another space of the profile shows here (Favorites in every
    /// space); it is changed only from its own space.
    pub fn foreign(&self, key: TabKey) -> bool {
        self.tab(key).is_some_and(|t| Some(t.space_id) != self.current_space().map(|s| s.space.id))
    }

    /// Where adding `key` to the tiles or taking it out moves it: to the end of the tiles, or back
    /// to the end of the unpinned tabs.
    pub fn tile_toggle(&self, key: TabKey) -> Option<(TabKind, usize)> {
        let kind = if self.tab(key).filter(|_| !self.foreign(key))?.kind == TabKind::Tile { TabKind::Ephemeral } else { TabKind::Tile };
        Some((kind, self.zone_len(kind, None)))
    }

    /// Where pinning or unpinning `key` moves it: the other kind, at the end of its loose tabs.
    pub fn pin_toggle(&self, key: TabKey) -> Option<(TabKind, usize)> {
        let kind = if self.tab(key).filter(|_| !self.foreign(key))?.kind == TabKind::Ephemeral { TabKind::Pinned } else { TabKind::Ephemeral };
        Some((kind, self.zone_len(kind, None)))
    }

    pub fn ephemeral_keys(&self) -> Vec<TabKey> {
        self.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral).map(|t| self.key(t)).collect()
    }

    /// The current space's other tabs.
    pub fn other_tabs(&self, key: TabKey) -> Vec<TabKey> {
        self.tabs.iter().map(|t| self.key(t)).filter(|k| *k != key).collect()
    }

    /// The unpinned tabs listed below `key` in the sidebar; tabs hidden in a collapsed group are not.
    pub fn tabs_below(&self, key: TabKey) -> Vec<TabKey> {
        let unpinned = |k: &TabKey| self.tab(*k).is_some_and(|t| t.kind == TabKind::Ephemeral);
        self.visible_tab_order().into_iter().skip_while(|k| *k != key).skip(1).filter(unpinned).collect()
    }

    /// The tab nearest `key` in the sidebar that is not in `closing`, the previous one first when
    /// `previous_first`; an unpinned tab's neighbours are unpinned tabs only.
    pub fn close_neighbour(&self, key: TabKey, closing: &[TabKey], previous_first: bool) -> Option<TabKey> {
        let loose = self.tab(key).is_some_and(|t| t.kind == TabKind::Ephemeral);
        let order: Vec<Id> = self
            .visible_tab_order()
            .into_iter()
            .filter(|k| *k == key || !closing.contains(k))
            .filter(|k| *k == key || !loose || self.tab(*k).is_some_and(|t| t.kind == TabKind::Ephemeral))
            .map(|k| k.id)
            .collect();
        neighbour(&order, key.id, previous_first).map(|id| TabKey { private: key.private, id })
    }

    /// The tab to show when none is active: a live one of this space, else the saved one, else the
    /// most recently used; a tab live in another window stays there until the user picks it here.
    pub fn pick(&mut self, mut live_elsewhere: impl FnMut(TabKey) -> bool) -> Option<TabKey> {
        let private = self.private();
        let live = self.lifecycle.live().find(|k| k.private == private && self.tab(*k).is_some());
        let mut recent: Vec<&Tab> = self.tabs.iter().filter(|t| t.last_active > 0).collect();
        recent.sort_by_key(|t| std::cmp::Reverse(t.last_active));
        let saved = self.restore_tab.take().map(|id| TabKey { private, id }).filter(|k| self.tab(*k).is_some());
        let candidates: Vec<TabKey> = saved.into_iter().chain(recent.into_iter().map(|t| self.key(t))).collect();
        live.or_else(|| candidates.into_iter().find(|k| !live_elsewhere(*k)))
    }

    /// A new unpinned tab, typed: placed by `insert_index`.
    pub fn new_tab<D: WebsiteData>(&mut self, core: &Core<D>, url: &str, web_engine: Option<WebEngine>, placement: TabPlacement) -> Option<TabKey> {
        self.open_tab(core, url, web_engine, Opened::Typed, placement)
    }

    /// A new unpinned tab placed by `insert_index`; a link's tab joins its opener's group.
    pub fn open_tab<D: WebsiteData>(
        &mut self,
        core: &Core<D>,
        url: &str,
        web_engine: Option<WebEngine>,
        opened: Opened,
        placement: TabPlacement,
    ) -> Option<TabKey> {
        // Before the new row, whose id SQLite may take from a closed unread tab.
        self.unread.retain(|k| core.store(k.private).tab(k.id).is_ok());
        self.openers.retain(|k, from| [k, from].iter().all(|k| core.store(k.private).tab(k.id).is_ok()));
        core.link_openers.borrow_mut().retain(|k, _| core.store(k.private).tab(k.id).is_ok());
        let space = self.current_space()?;
        let (private, store) = (space.private, core.store(space.private));
        let tab = store.create_tab(space.space.id, TabKind::Ephemeral, None, url, "").ok()?;
        if let Some(engine) = web_engine {
            store.set_tab_web_engine(tab.id, Some(engine)).ok();
        }
        let key = TabKey { private, id: tab.id };
        let group = match opened {
            Opened::Link(opener) => self.tab(opener).filter(|t| t.kind == TabKind::Ephemeral && t.folder_id.is_none()).and_then(|t| t.group_id),
            Opened::Typed => None,
        };
        store.move_tab_to(tab.id, TabKind::Ephemeral, None, self.insert_index(opened, placement), group.map(Some)).ok();
        if let Opened::Link(opener) = opened {
            self.note_opener(key, opener);
        }
        Some(key)
    }

    /// The tab whose page opened `key`, while this space's tabs know it.
    pub fn opener(&self, key: TabKey) -> Option<TabKey> {
        self.openers.get(&key).copied()
    }

    /// Records that a page in `opener` opened the new tab `key`; `open_tab` does it for a link's tab.
    pub fn note_opener(&mut self, key: TabKey, opener: TabKey) {
        self.openers.retain(|k, from| *k != key && *from != key);
        self.openers.insert(key, opener);
    }

    /// The tab whose page opened `key`, where this space has it.
    pub fn opener_here(&self, key: TabKey) -> Option<TabKey> {
        self.opener(key).filter(|opener| self.tab(*opener).is_some())
    }

    /// For an unpinned tab a page opened that has nothing left to show, because its page closed
    /// itself or its first load became a download: the tab to show next, its opener where this space
    /// has it. `None` for any other tab, which no page may close without the user's Undo.
    pub fn after_popup<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, previous_first: bool) -> Option<Option<TabKey>> {
        self.openers.get(&key)?;
        core.store(key.private).tab(key.id).ok().filter(|t| t.kind == TabKind::Ephemeral)?;
        Some(self.opener_here(key).or_else(|| self.close_neighbour(key, &[key], previous_first)))
    }

    /// Where a new tab goes among the loose unpinned tabs of the current space. With tabs at the
    /// side every new tab goes on top. With tabs on top or behind the gestures bar, where the strip
    /// and the deck read left to right, a tab a link in a loose unpinned tab opened goes after its
    /// opener and the tabs opened from it, or from those, in opening order, and any other new tab
    /// (typed, or a link from a pinned tab, a tile, a folder or another space) at the end.
    fn insert_index(&self, opened: Opened, placement: TabPlacement) -> usize {
        if placement == TabPlacement::Side {
            return 0;
        }
        let Opened::Link(opener) = opened else { return usize::MAX };
        let mut zone: Vec<&Tab> = self.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral && t.folder_id.is_none()).collect();
        zone.sort_by_key(|t| t.position);
        let Some(at) = zone.iter().position(|t| self.key(t) == opener) else { return usize::MAX };
        let opened_from = |t: &&&Tab| {
            let mut key = self.key(t);
            for _ in 0..self.openers.len() {
                match self.openers.get(&key) {
                    Some(from) if *from == opener => return true,
                    Some(from) => key = *from,
                    None => return false,
                }
            }
            false
        };
        let stacked = zone[at + 1..].iter().take_while(opened_from).count();
        at + 1 + stacked
    }

    /// Moves `copy`, a new unpinned tab, just below the unpinned tab `of` and into its group.
    pub fn place_copy<D: WebsiteData>(&self, core: &Core<D>, copy: TabKey, of: TabKey) {
        let Some(of) = self.tab(of).filter(|t| t.kind == TabKind::Ephemeral && t.id != copy.id) else { return };
        let store = core.store(copy.private);
        if store.move_tab(copy.id, TabKind::Ephemeral, None, self.drop_index(copy, of, true)).is_ok() && of.group_id.is_some() {
            store.set_tab_group(copy.id, of.group_id).ok();
        }
    }

    pub fn touch<D: WebsiteData>(&mut self, core: &Core<D>, key: TabKey, now: i64) {
        crate::live_folder::opened(self, core, key);
        core.store(key.private).touch_tab(key.id, now).ok();
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == key.id) {
            t.last_active = now;
        }
    }

    /// Forgets that `ids` of the `private` store are open, as when its folders are deleted.
    pub fn forget_folders(&mut self, private: bool, ids: &[Id]) {
        let set = if private == self.expanded_private { &mut self.expanded } else { &mut self.other_expanded };
        set.retain(|id| !ids.contains(id));
    }

    pub fn toggle_folder(&mut self, id: Id) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
    }

    /// Creates a folder named after the count, opened along with its parent.
    pub fn new_folder<D: WebsiteData>(&mut self, core: &Core<D>, parent: Option<Id>) -> Option<Folder> {
        let space = self.current_space()?;
        let folder = core.store(space.private).create_folder(space.space.id, parent, &format!("Folder {}", self.folders.len() + 1)).ok()?;
        self.expanded.extend(parent.into_iter().chain([folder.id]));
        Some(folder)
    }

    pub fn move_folder<D: WebsiteData>(&mut self, core: &Core<D>, id: Id, parent: Option<Id>) -> bool {
        let moved = core.store(self.private()).move_folder(id, parent).is_ok();
        if moved {
            self.expanded.extend(parent);
        }
        moved
    }

    pub fn pinned_drift(&self, key: TabKey, current: &str) -> Option<Url> {
        let pinned = self.tab(key).filter(|t| t.kind != TabKind::Ephemeral)?.pinned_url.as_deref()?;
        drifted(pinned, current).then(|| Url::parse(pinned).ok()).flatten()
    }

    pub fn return_url(&self, key: TabKey, current: &str) -> Option<Url> {
        use engine::nav_policy::{Decision, Source, decide};
        self.pinned_drift(key, current).filter(|u| decide(u, Source::Sync) == Decision::Allow)
    }

    pub fn top_group(&self) -> Option<Id> {
        self.groups.iter().find(|g| self.pull_request_group && g.name == PULL_REQUESTS).map(|g| g.id)
    }

    pub fn note_pending<D: WebsiteData>(&mut self, core: &Core<D>, key: TabKey, url: &str, shown: Option<&str>) {
        let web = |url: &str| Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
        let store = core.store(key.private);
        if web(url)
            && !shown.is_some_and(web)
            && store.tab(key.id).is_ok_and(|t| t.url != url)
            && store.update_tab_page(key.id, url, "").is_ok()
            && key.private == self.private()
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == key.id)
        {
            t.url = url.to_owned();
            t.title.clear();
        }
    }

    pub fn note_page<D: WebsiteData>(&mut self, core: &Core<D>, key: TabKey, url: &str) -> bool {
        let store = core.store(key.private);
        if Url::parse(url).ok().and_then(|u| crate::agent::web_site(&u)).is_none() || !store.mark_tab_page_seen(key.id).unwrap_or(false) {
            return false;
        }
        if !crate::prefs::PULL_REQUEST_GROUP.on(&core.disk) {
            return false;
        }
        let Some(tab) = store.tab(key.id).ok().filter(|t| t.kind == TabKind::Ephemeral && t.group_id.is_none() && pull_request(url)) else { return false };
        let group = match store.groups(tab.space_id).unwrap_or_default().into_iter().find(|g| g.name == PULL_REQUESTS) {
            Some(g) => g.id,
            None => match store.create_group(tab.space_id, PULL_REQUESTS) {
                Ok(g) => g.id,
                Err(_) => return false,
            },
        };
        store.set_tab_group(tab.id, Some(group)).is_ok()
    }

    /// The tabs inside folder `id` and its subfolders, and the folders themselves.
    pub fn folder_contents(&self, id: Id) -> (Vec<TabKey>, HashSet<Id>) {
        let tree = folder_tree(&self.folders, id);
        let keys = self.tabs.iter().filter(|t| t.folder_id.is_some_and(|f| tree.contains(&f))).map(|t| self.key(t)).collect();
        (keys, tree)
    }

    /// Creates a group named after the count, holding `tab` when it is unpinned.
    pub fn new_group<D: WebsiteData>(&self, core: &Core<D>, tab: Option<TabKey>) -> Option<Group> {
        let space = self.current_space()?;
        let store = core.store(space.private);
        let group = store.create_group(space.space.id, &format!("Group {}", self.groups.len() + 1)).ok()?;
        if let Some(tab) = tab.and_then(|k| self.tab(k)).filter(|t| t.kind == TabKind::Ephemeral) {
            store.set_tab_group(tab.id, Some(group.id)).ok();
        }
        Some(group)
    }

    /// Collapses or expands a group; true when it changed.
    pub fn toggle_group<D: WebsiteData>(&mut self, core: &Core<D>, id: Id) -> bool {
        let store = core.store(self.private());
        let Some(group) = self.groups.iter_mut().find(|g| g.id == id) else { return false };
        let changed = store.update_group(id, &group.name, !group.collapsed).is_ok();
        if changed {
            group.collapsed = !group.collapsed;
        }
        changed
    }

    /// The Shield level that applies to `url` in the tab's own profile; Standard when unknown.
    pub fn level_for<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, url: &str) -> shield::ShieldLevel {
        let url = Url::parse(url).ok();
        self.profile_of(core, key).and_then(|p| core.level(key.private, p, url.as_ref())).unwrap_or_default()
    }

    /// The profile of the space holding `key`, which need not be the current one.
    pub fn profile_of<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Option<Id> {
        self.space_of(core, key).map(|s| s.space.profile_id)
    }

    /// The space holding `key`, which need not be the current one.
    pub fn space_of<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Option<&SpaceRef> {
        let space_id = match self.tab(key) {
            Some(t) => t.space_id,
            None => core.store(key.private).tab(key.id).ok()?.space_id,
        };
        self.spaces.iter().find(|s| s.private == key.private && s.space.id == space_id)
    }

    /// As `space_of`, but where the tab is stored now: sync or another window may have moved it since
    /// this window read its lists. None for a space this window does not list, whose tab is on its way
    /// to another window.
    pub fn stored_space<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Option<&SpaceRef> {
        let space_id = core.store(key.private).tab(key.id).ok()?.space_id;
        self.spaces.iter().find(|s| s.private == key.private && s.space.id == space_id)
    }

    /// Whether the tab's space no longer uses `store`, the one `key`'s page was made in.
    pub fn left_store<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, store: Option<&str>) -> bool {
        self.stored_space(core, key).is_some_and(|s| s.space.data_store_uuid.as_deref() != store)
    }

    /// Whether the window has to pick another tab: it shows none, or one the current space does not
    /// list any more. A tab on its way to another window is picked for by `tear_off`'s caller.
    pub fn lost_active<D: WebsiteData>(&self, core: &Core<D>) -> bool {
        self.active.is_none_or(|key| self.moved_away(core, key))
    }

    fn moved_away<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> bool {
        self.tab(key).is_none() && self.stored_space(core, key).is_some()
    }

    /// Takes the panes the current space does not list any more out of `shown`'s split; true when
    /// one left.
    pub fn leave_moved_panes<D: WebsiteData>(&self, core: &Core<D>, splits: &mut Splits<TabKey>, shown: Option<TabKey>) -> bool {
        let mut moved = shown.and_then(|key| splits.of(key)).map(|s| s.panes().to_vec()).unwrap_or_default();
        moved.retain(|pane| self.moved_away(core, *pane));
        splits.retain(|pane| !moved.contains(&pane));
        !moved.is_empty()
    }

    /// Whether the current space uses the website data store of the space holding `key`, so a page
    /// `key`'s page opens may become a tab here.
    pub fn same_store<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> bool {
        let store = |s: &SpaceRef| (s.private, s.space.profile_id, s.space.data_store_uuid.clone());
        self.space_of(core, key).map(store) == self.current_space().map(store)
    }

    /// Whether the menu of text selected in `key`'s page offers to search for it: not at Lockdown,
    /// nor in a burner, whose one tab the search would replace.
    pub fn searches_selection<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> bool {
        let url = self.stored_tab(core, key).and_then(|t| Url::parse(&t.url).ok());
        !self.burner_tabs(core).contains(&key)
            && self.profile_of(core, key).is_some_and(|id| core.level(key.private, id, url.as_ref()) != Some(ShieldLevel::Lockdown))
    }

    pub fn active_profile<D: WebsiteData>(&self, core: &Core<D>) -> Option<(bool, Id)> {
        let key = self.active?;
        Some((key.private, self.profile_of(core, key)?))
    }

    /// The assistant's `Origin` for `page` in the current space: its profile, whether it is private
    /// or a burner and the page's effective Shield level, per-site setting included; none while
    /// the profile is not open.
    pub fn assistant_origin<D: WebsiteData>(&self, core: &Core<D>, page: Option<&str>) -> Option<Origin> {
        let (private, profile) = self.profile()?;
        let kind = match (self.burner_shown(), private) {
            (true, _) => ProfileKind::Burner,
            (false, true) => ProfileKind::Private,
            (false, false) => ProfileKind::Normal,
        };
        let url = page.and_then(|u| Url::parse(u).ok());
        Some(Origin { profile, kind, level: core.level(private, profile, url.as_ref())? })
    }

    /// Whether the palette offers Ask: the assistant is allowed for `page` and its profile has AI on.
    pub fn assistant_offered<D: WebsiteData>(&self, core: &Core<D>, page: Option<&str>) -> bool {
        self.assistant_origin(core, page).is_some_and(|o| crate::assistant::allowed(o) && core.disk.profile(o.profile).is_ok_and(|p| p.ai_enabled))
    }

    /// The command names a page's selection menu offers after Ask Assistant about Selection; none
    /// where the assistant is not offered for `page`, so the menu shows no assistant entry.
    pub fn assistant_menu<D: WebsiteData>(&self, core: &Core<D>, page: &str) -> Option<Vec<String>> {
        self.assistant_menu_for(core, self.assistant_commands(core).as_ref(), page)
    }

    /// What every page's selection menu in the current profile may offer, read from the store once
    /// per profile change; none where its kind or AI switch keeps the assistant off.
    pub fn assistant_commands<D: WebsiteData>(&self, core: &Core<D>) -> Option<Vec<String>> {
        let profile = self.assistant_origin(core, None).filter(|o| o.kind == ProfileKind::Normal)?.profile;
        core.disk.profile(profile).is_ok_and(|p| p.ai_enabled).then(|| crate::assistant::commands::names(&core.disk.ai_commands(profile).unwrap_or_default()))
    }

    /// `assistant_menu` from `commands` (`assistant_commands`), deciding only `page`'s level.
    pub fn assistant_menu_for<D: WebsiteData>(&self, core: &Core<D>, commands: Option<&Vec<String>>, page: &str) -> Option<Vec<String>> {
        commands.filter(|_| self.assistant_origin(core, Some(page)).is_some_and(crate::assistant::allowed)).cloned()
    }

    /// The chat's tab picker: the current space's other web tabs the assistant may read, with
    /// their page's address from `url_of`. A sleeping tab is listed but not `awake`; it is never
    /// woken to be read.
    pub fn assistant_tabs<D: WebsiteData>(&self, core: &Core<D>, url_of: impl Fn(TabKey, &Tab) -> String) -> Vec<TabChoice> {
        let Some(private) = self.current_space().map(|s| s.private).filter(|_| self.assistant_offered(core, None)) else { return Vec::new() };
        self.tabs
            .iter()
            .map(|t| (TabKey { private, id: t.id }, t))
            .filter(|(key, _)| self.active != Some(*key))
            .filter_map(|(key, t)| {
                let url = url_of(key, t);
                let web = Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
                let allowed = web && self.assistant_offered(core, Some(&url));
                allowed.then(|| TabChoice { key, title: crate::text::title_or_host(&t.title, &url), url, awake: self.lifecycle.live().any(|k| k == key) })
            })
            .collect()
    }

    /// Whether the space at `ix` belongs to the profile, and the side, of the tab.
    pub fn same_profile<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, ix: usize) -> bool {
        self.spaces.get(ix).is_some_and(|s| holds(s, key, self.profile_of(core, key)))
    }

    /// The other spaces the tab can move to; none for a favorite shown from another space.
    pub fn move_targets<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Vec<usize> {
        if self.foreign(key) {
            return Vec::new();
        }
        let profile = self.profile_of(core, key);
        self.spaces.iter().enumerate().filter(|(ix, s)| *ix != self.space_ix && holds(s, key, profile)).map(|(ix, _)| ix).collect()
    }

    /// The space used last before this one that the tab can move to: the one this window left last,
    /// else the one whose tab was used last. None for a private tab, and never a hidden space.
    pub fn last_target<D: WebsiteData>(&self, core: &Core<D>, key: TabKey) -> Option<usize> {
        let mut targets = if key.private { Vec::new() } else { self.move_targets(core, key) };
        targets.retain(|ix| self.space_shown(*ix));
        let id = |ix: &usize| self.spaces[*ix].space.id;
        let left = self.left_on_disk.iter().find_map(|left| targets.iter().copied().find(|ix| id(ix) == *left));
        let used = |ix: &usize| core.disk.tabs(id(ix)).unwrap_or_default().iter().map(|t| t.last_active).max();
        left.or_else(|| targets.into_iter().max_by_key(|ix| (used(ix), std::cmp::Reverse(*ix))))
    }

    /// Whether the space bar shows the space at `ix`: every space but a hidden one, and the space
    /// in use even when hidden, so the window never shows a space it does not list.
    pub fn space_shown(&self, ix: usize) -> bool {
        self.spaces.get(ix).is_some_and(|s| !s.space.hidden || ix == self.space_ix)
    }

    /// Whether the space at `ix` may be hidden: a saved space, while another saved one stays in
    /// the bar, so hiding never leaves only the private space to switch to.
    pub fn can_hide_space(&self, ix: usize) -> bool {
        self.spaces
            .get(ix)
            .filter(|s| !s.private && !s.space.hidden && self.confined.is_none())
            .is_some_and(|space| self.spaces.iter().any(|o| !o.private && !o.space.hidden && o.space.id != space.space.id))
    }

    /// Hides the space at `ix` from the space bar, or shows it again; the command bar and the
    /// Spaces menu still list it, so it stays reachable. Hiding the space in use returns the shown
    /// saved space next to it, which the window should switch to.
    pub fn set_space_hidden<D: WebsiteData>(&mut self, core: &Core<D>, ix: usize, hidden: bool) -> Option<Option<usize>> {
        let space = self.spaces.get(ix).filter(|_| !hidden || self.can_hide_space(ix))?;
        let (private, id) = (space.private, space.space.id);
        core.store(private).set_space_hidden(id, hidden).ok()?;
        self.reload_spaces(core);
        let in_use = self.current_space().is_some_and(|s| (s.private, s.space.id) == (private, id));
        let saved = |s: &SpaceRef| !s.private;
        let next = crate::sidebar::neighbour_space(self, crate::sidebar::Step::Previous, saved)
            .or_else(|| crate::sidebar::neighbour_space(self, crate::sidebar::Step::Next, saved));
        Some(next.filter(|_| hidden && in_use))
    }

    /// Deletes a space and its tabs, unless deleting it takes its profile (`profile_deleted_with`),
    /// and returns the tabs it removed for the client to forget and the index to show when the
    /// space in use is gone.
    pub fn delete_space<D: WebsiteData>(&mut self, core: &Core<D>, private: bool, id: Id) -> Option<(Vec<TabKey>, Option<usize>)> {
        let (ix, keys) = self.space_to_delete(core, private, id)?;
        core.store(private).delete_space(id).ok()?;
        self.reload_spaces(core);
        self.closed_tabs.retain(&self.spaces);
        Some((keys, self.current_space().is_none().then(|| ix.saturating_sub(1))))
    }

    /// Any space but the burner tab's may be deleted, and the last one of the last profile, so a
    /// window always has one; deleting a profile's last space deletes the profile too
    /// (`profile_deleted_with`).
    pub fn can_delete_space(&self, ix: usize) -> bool {
        self.spaces
            .get(ix)
            .filter(|_| self.confined.is_none())
            .filter(|s| !(s.private && Some(s.space.id) == self.burner))
            .is_some_and(|s| s.private || self.spaces.iter().any(|o| !o.private && o.space.id != s.space.id))
    }

    /// The profile that goes with the space at `ix`, when it is that profile's last space.
    pub fn profile_deleted_with(&self, ix: usize) -> Option<Id> {
        let space = self.spaces.get(ix).filter(|s| !s.private && self.can_delete_space(ix))?;
        let others = self.spaces.iter().any(|o| !o.private && o.space.id != space.space.id && o.space.profile_id == space.space.profile_id);
        (!others).then_some(space.space.profile_id)
    }

    /// What deleting the space at `ix` takes with it, for the question before it to name; none while
    /// it may not be deleted.
    pub fn deletion(&self, ix: usize) -> Option<Deletion> {
        let space = self.spaces.get(ix).filter(|_| self.can_delete_space(ix))?;
        Some(Deletion { private: space.private, space: space.space.id, profile: self.profile_deleted_with(ix), store: space.space.data_store_uuid.clone() })
    }

    /// Whether deleting the space still takes only what `asked` named: another window may have added
    /// a space to its profile or given it another store since.
    pub fn still_deletes(&self, asked: &Deletion) -> bool {
        let ix = self.spaces.iter().position(|s| (s.private, s.space.id) == (asked.private, asked.space));
        ix.and_then(|ix| self.deletion(ix)).as_ref() == Some(asked)
    }

    /// Moves the tab's row to the space at `ix` with the page it shows; false when that space
    /// belongs to another profile or the tab is a favorite shown from another space.
    pub fn move_to_space<D: WebsiteData>(&self, core: &Core<D>, key: TabKey, ix: usize, url: &str) -> bool {
        let Some(tab) = self.tab(key).filter(|_| !self.foreign(key) && self.same_profile(core, key, ix)) else { return false };
        let store = core.store(key.private);
        store.update_tab_page(key.id, url, &tab.title).ok();
        store.move_tab_to_space(key.id, self.spaces[ix].space.id).is_ok()
    }

    /// The index of a space that may be deleted and the tabs deleting it removes.
    pub fn space_to_delete<D: WebsiteData>(&self, core: &Core<D>, private: bool, id: Id) -> Option<(usize, Vec<TabKey>)> {
        let ix = self
            .spaces
            .iter()
            .position(|s| s.private == private && s.space.id == id)
            .filter(|ix| self.can_delete_space(*ix) && self.profile_deleted_with(*ix).is_none())?;
        Some((ix, core.store(private).tabs(id).unwrap_or_default().into_iter().map(|t| TabKey { private, id: t.id }).collect()))
    }
}

/// What `Model::deletion` found: the profile that goes with its last space, and the store the space
/// keeps for itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deletion {
    pub private: bool,
    pub space: Id,
    pub profile: Option<Id>,
    pub store: Option<String>,
}

fn holds(space: &SpaceRef, key: TabKey, profile: Option<Id>) -> bool {
    space.private == key.private && Some(space.space.profile_id) == profile
}

/// Set while a tab a page's link opened has shown no page: its first load is that page's (S10),
/// whose address this is where it is known. Every window reads it, and the tab's row keeps the mark
/// until `set_link_opener` clears it, so a tab restored or moved is judged the same. A tab that
/// showed no page and has no mark counts as a link's of no known page.
pub fn link_opener<D: WebsiteData>(core: &Core<D>, key: TabKey) -> Option<Option<Url>> {
    let known = core.link_openers.borrow().get(&key).cloned();
    known.or_else(|| core.store(key.private).opened_by_link(key.id).unwrap_or(true).then_some(None))
}

/// `None` for a load of the user's own, and once the tab shows a page.
pub fn set_link_opener<D: WebsiteData>(core: &Core<D>, key: TabKey, from: Option<Option<Url>>) {
    core.store(key.private).set_opened_by_link(key.id, from.is_some()).ok();
    let mut openers = core.link_openers.borrow_mut();
    match from {
        Some(from) => openers.insert(key, from),
        None => openers.remove(&key),
    };
}

/// Marks the tab's next load as a localhost link of another app that `incoming::app_link` lets
/// through: a link of no known page that may go to this computer, until `set_link_opener`.
pub fn set_app_link<D: WebsiteData>(core: &Core<D>, key: TabKey) {
    set_link_opener(core, key, Some(None));
    core.store(key.private).set_opened_by_app(key.id).ok();
}

/// Whether `set_app_link` marked the tab and the setting still allows it.
pub fn app_link<D: WebsiteData>(core: &Core<D>, key: TabKey) -> bool {
    core.store(key.private).opened_by_app(key.id).unwrap_or(false) && crate::prefs::LOCALHOST_FROM_APPS.on(&core.disk)
}

/// Moves a tab to `engine`, or with `None` lets it follow the default; the saved page state
/// belongs to the old engine, so it goes.
pub fn set_web_engine<D: WebsiteData>(core: &Core<D>, key: TabKey, engine: Option<WebEngine>) -> Result<(), store::Error> {
    let store = core.store(key.private);
    store.set_tab_web_engine(key.id, engine)?;
    store.set_interaction_state(key.id, None)
}

/// The largest page state kept, in bytes; a page can grow it with what it hands `pushState`.
const MAX_PAGE_STATE: usize = 2 << 20;

/// Keeps what the page tells of its history and place, so the tab goes on from there after a sleep,
/// a close or a restart. `level` is that of the page shown; where it keeps no such state, or the
/// engine has none or too much, what was kept goes. It also goes once the tab has another address.
pub fn keep_page_state<D: WebsiteData>(core: &Core<D>, key: TabKey, level: ShieldLevel, state: impl FnOnce() -> Option<Vec<u8>>) {
    let state = level.policy().save_interaction_state.then(state).flatten().filter(|s| s.len() <= MAX_PAGE_STATE);
    core.store(key.private).set_interaction_state(key.id, state.as_deref()).ok();
}

/// Whether a page state may hold `url`. The engine's format is its own, so this looks for the part of
/// the address every engine writes alike, up to its first query or escaped character.
pub fn holds_address(state: &[u8], url: &str) -> bool {
    let end = url.find(|c: char| !c.is_ascii_alphanumeric() && !":/.-_~[]".contains(c)).unwrap_or(url.len());
    state.windows(end.max(1)).any(|part| part == &url.as_bytes()[..end])
}

/// What `keep_page_state` kept, where `level` still allows it.
pub fn kept_page_state<D: WebsiteData>(core: &Core<D>, key: TabKey, level: ShieldLevel) -> Option<Vec<u8>> {
    level.policy().save_interaction_state.then(|| core.store(key.private).interaction_state(key.id).ok().flatten()).flatten()
}

/// The engine a tab without a live view opens in: its own or the default, but WebKit for a
/// private tab or a page at `level` Lockdown. `level` is asked only for a tab bound for another
/// engine, since finding it parses the URL and every sleeping tab row asks each frame.
pub fn sleeping_engine(tab: &Tab, private: bool, level: impl FnOnce() -> ShieldLevel, default: WebEngine) -> WebEngine {
    match tab.web_engine.unwrap_or(default) {
        WebEngine::WebKit => WebEngine::WebKit,
        _ if private || level() == ShieldLevel::Lockdown => WebEngine::WebKit,
        engine => engine,
    }
}

/// Typed `typed` names the page an open tab shows: same host (ignoring `www.`), port and path.
pub fn same_page(typed: &Url, open: &str) -> bool {
    let Ok(open) = Url::parse(open) else { return false };
    let key = |u: &Url| u.host_str().map(|h| (h.trim_start_matches("www.").to_ascii_lowercase(), u.port(), u.path().trim_end_matches('/').to_owned()));
    key(typed).is_some() && key(typed) == key(&open)
}

/// Whether `typed` has a query of its own that `open` does not show, so it asks for another page
/// even where `same_page` holds.
pub fn other_query(typed: &Url, open: &str) -> bool {
    let typed = typed.query().filter(|q| !q.is_empty());
    typed.is_some() && Url::parse(open).is_ok_and(|open| open.query() != typed)
}

pub fn switch_detail(space: Option<&str>) -> String {
    space.map_or_else(|| "Switch to Tab".to_owned(), |name| format!("Switch to Tab · {}", crate::text::bounded_title(name)))
}

pub const PULL_REQUESTS: &str = "Pull Requests";

pub fn pull_request(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    let parts: Vec<&str> = url.path_segments().into_iter().flatten().filter(|p| !p.is_empty()).collect();
    let numbered = |i: usize| parts.get(i).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty());
    let forge = parts.get(2).is_some_and(|p| matches!(*p, "pull" | "pulls" | "pull-requests")) && numbered(3);
    forge || (3..parts.len()).any(|i| parts[i] == "merge_requests" && parts[i - 1] == "-" && numbered(i + 1))
}

/// A pinned page has drifted once the tab shows another host or path; query and fragment do not count.
pub fn drifted(pinned: &str, current: &str) -> bool {
    Url::parse(pinned).is_ok_and(|pinned| !same_page(&pinned, current))
}

/// A group's colour from the client's `palette` of named colours: its pick, or one fixed by its id.
pub fn group_color(group: &Group, palette: &[(&str, u32)]) -> u32 {
    palette.iter().find(|(n, _)| *n == group.color).unwrap_or(&palette[group.id.unsigned_abs() as usize % palette.len()]).1
}

pub fn custom_title(typed: &str, page_title: &str) -> String {
    if typed == crate::text::bounded_title(page_title) { String::new() } else { typed.to_owned() }
}

/// Unpinned tabs showing a page another tab of `tabs` shows too, the fragment ignored. Per page the
/// most recently used tab stays, a pinned tab or tile and then the active tab before any other;
/// pinned tabs and tiles are never picked. `url` is a tab's current page.
pub fn duplicates(tabs: &[Tab], active: Option<Id>, url: impl Fn(&Tab) -> String) -> Vec<Id> {
    let mut order: Vec<&Tab> = tabs.iter().collect();
    order.sort_by_key(|t| std::cmp::Reverse((t.kind != TabKind::Ephemeral, Some(t.id) == active, t.last_active)));
    let mut seen = HashSet::new();
    order
        .into_iter()
        .filter(|t| {
            let url = url(t);
            let page = Url::parse(&url).map_or(url, |mut u| {
                u.set_fragment(None);
                u.into()
            });
            !page.is_empty() && !seen.insert(page)
        })
        .filter(|t| t.kind == TabKind::Ephemeral)
        .map(|t| t.id)
        .collect()
}

/// The narrowest a tile gets before the tile grid starts another row.
pub const TILE_MIN_WIDTH: f32 = 46.;

pub fn tile_grid(width: f32, gap: f32) -> (usize, f32) {
    tile_row(width, gap, usize::MAX)
}

/// Columns and tile width for `count` tiles: fewer tiles than fit a row share its whole width.
pub fn tile_row(width: f32, gap: f32, count: usize) -> (usize, f32) {
    tile_row_sized(width, gap, count, TILE_MIN_WIDTH)
}

/// The narrowest small tile, for the sidebar's compact row of pinned sites.
pub const SMALL_TILE_MIN_WIDTH: f32 = 30.;

/// `tile_row` with tiles at least `min` wide.
pub fn tile_row_sized(width: f32, gap: f32, count: usize, min: f32) -> (usize, f32) {
    let columns = (((width + gap) / (min + gap)).floor() as usize).min(count).max(1);
    (columns, ((width - (columns - 1) as f32 * gap) / columns as f32).floor().max(0.))
}

/// Whether a tab dropped on a row at `share` of its height (0 at the top) lands below that row.
pub fn drops_below(share: f32) -> bool {
    share >= 0.5
}

/// The tab next to `closed` in `order`, the previous one first when `previous_first` is set.
fn neighbour(order: &[Id], closed: Id, previous_first: bool) -> Option<Id> {
    let ix = order.iter().position(|id| *id == closed)?;
    let (next, previous) = (order.get(ix + 1), ix.checked_sub(1).and_then(|i| order.get(i)));
    if previous_first { previous.or(next) } else { next.or(previous) }.copied()
}

fn tab_slot(len: usize, n: usize) -> Option<usize> {
    if n == 9 { len.checked_sub(1) } else { n.checked_sub(1).filter(|ix| *ix < len) }
}

fn cycle_index(len: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match (current, forward) {
        (None, true) => 0,
        (None, false) => last,
        (Some(ix), true) => {
            if ix >= last {
                0
            } else {
                ix + 1
            }
        }
        (Some(ix), false) => ix.checked_sub(1).unwrap_or(last),
    })
}

/// A folder and every folder inside it.
pub fn folder_tree(folders: &[Folder], root: Id) -> HashSet<Id> {
    let mut tree = HashSet::from([root]);
    loop {
        let inside: Vec<Id> = folders.iter().filter(|f| !tree.contains(&f.id) && f.parent_id.is_some_and(|p| tree.contains(&p))).map(|f| f.id).collect();
        if inside.is_empty() {
            return tree;
        }
        tree.extend(inside);
    }
}

/// Tiles, loose pinned tabs, folders (each folder's tabs before its subfolders), groups, then
/// ungrouped tabs; a closed folder or a collapsed group contributes only its active tab, as the
/// sidebar shows it.
fn visible_order(
    tabs: &[Tab],
    folders: &[Folder],
    groups: &[Group],
    expanded: &HashSet<Id>,
    active: Option<Id>,
    loose_first: bool,
    top: Option<Id>,
) -> Vec<Id> {
    let pick = |keep: &dyn Fn(&Tab) -> bool| tabs.iter().filter(|t| keep(t)).map(|t| t.id).collect::<Vec<_>>();
    let mut order = pick(&|t| t.kind == TabKind::Tile);
    order.extend(pick(&|t| t.kind == TabKind::Pinned && t.folder_id.is_none()));
    let mut stack: Vec<&Folder> = folders.iter().filter(|f| f.parent_id.is_none()).rev().collect();
    while let Some(f) = stack.pop() {
        if expanded.contains(&f.id) {
            order.extend(pick(&|t| t.folder_id == Some(f.id)));
            stack.extend(folders.iter().filter(|c| c.parent_id == Some(f.id)).rev());
        } else {
            let tree = folder_tree(folders, f.id);
            order.extend(pick(&|t| Some(t.id) == active && t.folder_id.is_some_and(|id| tree.contains(&id))));
        }
    }
    let grouped = |g: &Group| pick(&|t| t.kind == TabKind::Ephemeral && t.group_id == Some(g.id) && (!g.collapsed || Some(t.id) == active));
    order.extend(groups.iter().filter(|g| Some(g.id) == top).flat_map(grouped));
    let loose = pick(&|t| t.kind == TabKind::Ephemeral && t.group_id.is_none());
    if loose_first {
        order.extend(&loose);
    }
    for g in groups.iter().filter(|g| Some(g.id) != top) {
        order.extend(grouped(g));
    }
    if !loose_first {
        order.extend(loose);
    }
    order
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_retitled_in_the_background_is_unread_until_shown() {
        let mut model = super::Model::new(4);
        let (a, b) = (super::TabKey { private: false, id: 1 }, super::TabKey { private: false, id: 2 });
        model.active = Some(a);
        model.note_title(b, "", "Inbox", false);
        model.note_title(b, "Inbox", "Inbox", false);
        model.note_title(b, "Inbox", "Next page", true);
        model.note_title(a, "Inbox", "(1) Inbox", false);
        assert!(!model.unread(b) && !model.unread(a), "first titles, loads and the shown tab stay read");
        model.note_title(b, "Inbox", "(1) Inbox", false);
        assert!(model.unread(b));
        model.active = Some(b);
        assert!(!model.unread(b));
        model.seen();
        model.active = Some(a);
        assert!(!model.unread(b), "shown once, it stays read");
    }

    use super::*;
    use crate::TestCore;
    use store::Store;

    #[test]
    fn visible_order_matches_the_sidebar() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        let s = store.create_space(p.id, "S", "").unwrap().id;
        let tab = |kind, folder| store.create_tab(s, kind, folder, "https://a.test/", "").unwrap().id;
        let loose = tab(TabKind::Ephemeral, None);
        let open = store.create_folder(s, None, "Open").unwrap().id;
        let shut = store.create_folder(s, None, "Shut").unwrap().id;
        let in_open = tab(TabKind::Pinned, Some(open));
        let sub = store.create_folder(s, Some(open), "Sub").unwrap().id;
        let in_sub = tab(TabKind::Pinned, Some(sub));
        let deep = store.create_folder(s, Some(shut), "Deep").unwrap().id;
        let active_in_deep = tab(TabKind::Pinned, Some(deep));
        let (in_shut, active_in_shut) = (tab(TabKind::Pinned, Some(shut)), tab(TabKind::Pinned, Some(shut)));
        let pinned = tab(TabKind::Pinned, None);
        let tile = tab(TabKind::Tile, None);
        let collapsed = store.create_group(s, "Collapsed").unwrap().id;
        let open_group = store.create_group(s, "Open").unwrap().id;
        store.update_group(collapsed, "Collapsed", true).unwrap();
        let (hidden, grouped) = (tab(TabKind::Ephemeral, None), tab(TabKind::Ephemeral, None));
        store.set_tab_group(hidden, Some(collapsed)).unwrap();
        store.set_tab_group(grouped, Some(open_group)).unwrap();
        let expanded = HashSet::from([open, sub, deep]);
        let order = |active| visible_order(&store.tabs(s).unwrap(), &store.folders(s).unwrap(), &store.groups(s).unwrap(), &expanded, active, false, None);
        assert_eq!(order(Some(active_in_shut)), [tile, pinned, in_open, in_sub, active_in_shut, grouped, loose]);
        assert_eq!(order(Some(hidden)), [tile, pinned, in_open, in_sub, hidden, grouped, loose]);
        assert_eq!(order(Some(active_in_deep)), [tile, pinned, in_open, in_sub, active_in_deep, grouped, loose]);
        assert!(!order(None).contains(&in_shut));
        let loose_first = visible_order(&store.tabs(s).unwrap(), &store.folders(s).unwrap(), &store.groups(s).unwrap(), &expanded, None, true, None);
        assert_eq!(loose_first[loose_first.len() - 2..], [loose, grouped], "with tabs in the sidebar loose tabs come first");
        let top = visible_order(&store.tabs(s).unwrap(), &store.folders(s).unwrap(), &store.groups(s).unwrap(), &expanded, None, true, Some(open_group));
        assert_eq!(top[top.len() - 2..], [grouped, loose], "the pull request group sits above the loose tabs");
        let mut model = Model::new(4);
        (model.tabs, model.folders, model.groups) = (store.tabs(s).unwrap(), store.folders(s).unwrap(), store.groups(s).unwrap());
        let listed: Vec<Id> = model.open_tab_order().into_iter().map(|k| k.id).collect();
        assert_eq!(
            listed,
            [pinned, in_open, in_sub, in_shut, active_in_shut, active_in_deep, hidden, grouped, loose],
            "every tab but tiles, folders and groups open"
        );
    }

    #[test]
    fn number_keys_pick_a_slot_and_nine_the_last() {
        assert_eq!(tab_slot(3, 1), Some(0));
        assert_eq!(tab_slot(3, 3), Some(2));
        assert_eq!(tab_slot(3, 4), None);
        assert_eq!(tab_slot(12, 9), Some(11));
        assert_eq!(tab_slot(2, 9), Some(1));
        assert_eq!(tab_slot(0, 9), None);
        assert_eq!(tab_slot(0, 1), None);
    }

    #[test]
    fn cycling_wraps_around() {
        assert_eq!(cycle_index(3, Some(2), true), Some(0));
        assert_eq!(cycle_index(3, Some(0), false), Some(2));
        assert_eq!(cycle_index(3, Some(1), true), Some(2));
        assert_eq!(cycle_index(3, None, true), Some(0));
        assert_eq!(cycle_index(3, None, false), Some(2));
        assert_eq!(cycle_index(1, Some(0), true), Some(0));
        assert_eq!(cycle_index(0, None, true), None);
    }

    #[test]
    fn closing_selects_the_configured_neighbour() {
        assert_eq!(neighbour(&[1, 2, 3], 2, false), Some(3));
        assert_eq!(neighbour(&[1, 2, 3], 2, true), Some(1));
        assert_eq!(neighbour(&[1, 2, 3], 3, false), Some(2));
        assert_eq!(neighbour(&[1, 2, 3], 1, true), Some(2));
        assert_eq!(neighbour(&[1], 1, true), None);
        assert_eq!(neighbour(&[1, 2], 9, false), None);
    }

    fn opened() -> (tempfile::TempDir, TestCore, Model) {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let mut model = Model::new(4);
        model.reload_spaces(&core);
        model.switch_space(&core, 0).unwrap();
        (dir, core, model)
    }

    #[test]
    fn a_tab_without_a_page_keeps_the_address_it_is_opening() {
        let (_dir, core, mut model) = opened();
        let key = model.new_tab(&core, "", None, TabPlacement::default()).unwrap();
        model.reload_space(&core);
        model.note_pending(&core, key, "tarn://start", None);
        assert_eq!(core.disk.tab(key.id).unwrap().url, "", "only web addresses");
        model.note_pending(&core, key, "https://a.test/", Some("about:blank"));
        assert_eq!(core.disk.tab(key.id).unwrap().url, "https://a.test/");
        assert_eq!(model.tab(key).unwrap().url, "https://a.test/");
        model.note_pending(&core, key, "https://b.test/", Some("tarn://start"));
        assert_eq!(core.disk.tab(key.id).unwrap().url, "https://b.test/", "the latest address while none commits");
        model.note_pending(&core, key, "https://c.test/", Some("https://b.test/"));
        assert_eq!(core.disk.tab(key.id).unwrap().url, "https://b.test/", "a shown page keeps its address until the next commits");
    }

    #[test]
    fn the_tab_picker_lists_other_web_tabs_the_assistant_may_read_and_wakes_none() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = |url: &str| core.disk.create_tab(s, TabKind::Ephemeral, None, url, "").unwrap().id;
        let (active, awake, asleep, locked, local) =
            (tab("https://a.test/"), tab("https://b.test/"), tab("https://c.test/"), tab("https://bank.test/"), tab("file:///x"));
        model.reload_space(&core);
        let profile = model.profile().unwrap().1;
        core.disk.set_site_override(profile, "bank.test", Some(ShieldLevel::Lockdown)).unwrap();
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let key = |id| TabKey { private: false, id };
        model.active = Some(key(active));
        model.lifecycle.activate(key(awake));
        model.lifecycle.activate(key(active));
        let picked = |model: &Model| model.assistant_tabs(&core, |_, t| t.url.clone()).into_iter().map(|c| (c.key.id, c.awake)).collect::<Vec<_>>();
        assert!(picked(&model).is_empty(), "nothing is listed with AI off");
        assert_eq!(model.assistant_menu(&core, "https://a.test/"), None);
        core.disk.set_profile_ai(profile, true).unwrap();
        assert_eq!(picked(&model), [(awake, true), (asleep, false)], "not the active tab, a Lockdown site or a local file");
        assert!(![locked, local].iter().any(|id| picked(&model).iter().any(|(p, _)| p == id)));
        assert!(model.lifecycle.live().all(|k| k != key(asleep)), "listing wakes no tab");
        assert_eq!(model.assistant_tabs(&core, |_, t| t.url.clone())[0].title, "b.test");
        assert_eq!(model.assistant_menu(&core, "https://a.test/").map(|m| m.len()), Some(5));
        assert_eq!(model.assistant_menu(&core, "https://bank.test/"), None, "a Lockdown page offers no assistant entry");
        let commands = model.assistant_commands(&core);
        assert_eq!(model.assistant_menu_for(&core, commands.as_ref(), "https://a.test/"), model.assistant_menu(&core, "https://a.test/"));
        assert_eq!(model.assistant_menu_for(&core, commands.as_ref(), "https://bank.test/"), None);
        core.disk.set_profile_ai(profile, false).unwrap();
        assert_eq!(model.assistant_commands(&core), None, "AI off offers no command");
        core.disk.set_profile_ai(profile, true).unwrap();
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        core.open_profile(true, model.profile().unwrap().1, || std::rc::Rc::new(|_| {}));
        assert!(picked(&model).is_empty(), "a burner lists nothing");
    }

    #[test]
    fn the_assistant_origin_carries_the_kind_and_the_sites_own_level() {
        let (_dir, core, mut model) = opened();
        let profile = model.profile().unwrap().1;
        assert_eq!(model.assistant_origin(&core, Some("https://a.test/")), None, "an unopened profile has no origin");
        core.disk.set_site_override(profile, "bank.test", Some(ShieldLevel::Lockdown)).unwrap();
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let origin = |model: &Model, page| model.assistant_origin(&core, page).map(|o| (o.kind, o.level));
        assert_eq!(origin(&model, Some("https://a.test/")), Some((ProfileKind::Normal, ShieldLevel::Standard)));
        assert_eq!(origin(&model, Some("https://bank.test/x")), Some((ProfileKind::Normal, ShieldLevel::Lockdown)));
        assert!(!model.assistant_offered(&core, Some("https://a.test/")), "AI is off by default");
        core.disk.set_profile_ai(profile, true).unwrap();
        assert!(model.assistant_offered(&core, Some("https://a.test/")) && model.assistant_offered(&core, None));
        assert!(!model.assistant_offered(&core, Some("https://bank.test/")));
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        let burner = model.profile().unwrap().1;
        core.open_profile(true, burner, || std::rc::Rc::new(|_| {}));
        assert_eq!(origin(&model, None).map(|(kind, _)| kind), Some(ProfileKind::Burner));
        assert!(!model.assistant_offered(&core, None));
    }

    #[test]
    fn selected_text_is_not_searched_at_lockdown_or_from_a_burner() {
        let (_dir, core, mut model) = opened();
        let profile = model.profile().unwrap().1;
        core.disk.set_site_override(profile, "bank.test", Some(ShieldLevel::Lockdown)).unwrap();
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let open = |model: &mut Model, url| model.open_tab(&core, url, None, Opened::Typed, TabPlacement::Top).unwrap();
        let (tea, bank) = (open(&mut model, "https://tea.test/"), open(&mut model, "https://bank.test/x"));
        assert!(model.searches_selection(&core, tea) && !model.searches_selection(&core, bank));
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        let burner = open(&mut model, "https://tea.test/");
        assert!(!model.searches_selection(&core, burner) && model.searches_selection(&core, tea));
    }

    #[test]
    fn the_sidebar_lists_chats_only_while_the_profiles_ai_is_on_and_reads_them_again_when_they_change() {
        let (_dir, core, mut model) = opened();
        let profile = model.profile().unwrap().1;
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let mut list = crate::sidebar::ChatList::default();
        assert!(list.rows(&model, &core, crate::now()).is_none(), "AI is off by default");
        core.disk.set_profile_ai(profile, true).unwrap();
        assert_eq!(list.rows(&model, &core, crate::now()).map(<[_]>::len), Some(0));
        let turns = [store::ChatTurn { you: true, text: "hi".into(), by: None, interrupted: false, command: false }];
        core.disk.save_chat(profile, None, Some("Trip"), &turns, &[]).unwrap();
        assert_eq!(list.rows(&model, &core, crate::now()).map(|r| r[0].title.clone()), Some("Trip".to_owned()));
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        core.open_profile(true, model.profile().unwrap().1, || std::rc::Rc::new(|_| {}));
        assert!(list.rows(&model, &core, crate::now()).is_none(), "a burner lists none");
    }

    #[test]
    fn a_tab_dragged_out_moves_to_a_space_only_its_window_lists() {
        let (_dir, core, mut model) = opened();
        let space = model.current_space().unwrap().space.id;
        let tab = |kind| core.disk.create_tab(space, kind, None, "https://a.test/", "A").unwrap();
        let (loose, other, pinned) = (tab(TabKind::Ephemeral), tab(TabKind::Ephemeral), tab(TabKind::Pinned));
        let key = |t: &Tab| TabKey { private: false, id: t.id };
        model.reload_space(&core);
        let full = |t: &Tab| Some(Torn { key: key(t), from: space, confined: None });
        assert_eq!(model.tear_off_label(key(&pinned), true), Some("Opens in a new window"));
        assert_eq!(model.tear_off_label(key(&loose), true), Some("Opens in a temporary window"));
        assert_eq!(model.tear_off_label(key(&loose), false), Some("Opens in a new window"));
        assert!(near_edge(4., 300., 800., 600.) && near_edge(400., 592., 800., 600.) && !near_edge(20., 300., 800., 600.));
        assert_eq!(model.tear_off(&core, key(&pinned), "https://a.test/", true), full(&pinned), "a pinned tab opens a full window");
        let in_full = model.tear_off(&core, key(&loose), "https://a.test/", false).unwrap();
        assert_eq!((Some(in_full), in_full.place(&core)), (full(&loose), (Some(space), Some(loose.id))));
        let mut beside = Model::new(4);
        beside.reload_spaces(&core);
        assert_eq!(beside.launch_torn(&core, in_full), Some(0));
        beside.switch_space(&core, 0).unwrap();
        assert_eq!(beside.pick(|k| k != key(&loose)), Some(key(&loose)), "the torn tab is picked first");

        core.set_space_isolated(&model.spaces[0], true).unwrap();
        model.reload_spaces(&core);
        let torn = model.tear_off(&core, key(&loose), "https://b.test/", true).unwrap();
        let Some((false, temporary)) = torn.confined else { panic!("no temporary space") };
        let store = core.disk.temporary_space(temporary).unwrap().data_store_uuid;
        assert!(store.is_some() && store == model.spaces[0].space.data_store_uuid, "it keeps the sign-ins of the space it left");
        assert_eq!(torn.place(&core), (Some(temporary), Some(loose.id)));
        let moved = core.disk.tab(loose.id).unwrap();
        assert_eq!((moved.space_id, moved.url.as_str()), (temporary, "https://b.test/"));
        model.reload_spaces(&core);
        assert_eq!(model.spaces.len(), 1, "other windows do not list it");
        model.reload_space(&core);
        assert!(!model.left_store(&core, key(&loose), store.as_deref()), "a torn tab's page moves to its window as it is");
        assert!(!model.left_store(&core, key(&other), store.as_deref()) && model.left_store(&core, key(&other), None));
        let elsewhere = core.disk.create_space(model.spaces[0].space.profile_id, "Elsewhere", "").unwrap().id;
        model.reload_spaces(&core);
        core.disk.move_tab_to_space(other.id, elsewhere).unwrap();
        assert!(model.left_store(&core, key(&other), store.as_deref()), "before this window reads its tabs again");
        let id = |space: Option<&SpaceRef>| space.map(|s| s.space.id);
        assert_eq!((id(model.space_of(&core, key(&other))), id(model.stored_space(&core, key(&other)))), (Some(space), Some(elsewhere)));
        model.active = Some(key(&other));
        assert!(!model.lost_active(&core), "still on the list this window read");
        model.reload_space(&core);
        assert!(model.lost_active(&core), "it shows in the other space now");
        model.active = Some(key(&loose));
        assert!(model.tab(key(&loose)).is_none() && !model.lost_active(&core), "a torn tab waits for its window");
        model.active = None;
        assert!(model.lost_active(&core));
        core.disk.move_tab_to_space(other.id, space).unwrap();
        core.disk.delete_space(elsewhere).unwrap();
        model.reload_spaces(&core);
        model.reload_space(&core);
        let undone = model.tear_off(&core, key(&other), "https://a.test/", true).unwrap();
        undone.undo(&core);
        assert_eq!(core.disk.tab(other.id).unwrap().space_id, space, "a tab whose window did not open goes back");
        assert!(core.disk.temporary_space(undone.confined.unwrap().1).is_err());
        let closed = tab(TabKind::Ephemeral);
        model.reload_space(&core);
        core.disk.delete_tab(closed.id).unwrap();
        assert_eq!(model.tear_off(&core, key(&closed), "https://a.test/", true), None, "a tab another window closed does not tear off");
        assert_eq!(model.tear_off(&core, key(&closed), "https://a.test/", false), None, "nor into a full window");

        let mut confined = Model::new(4);
        let saved = SavedWindow { space_id: Some(temporary), active_tab_id: Some(loose.id), ..Default::default() };
        assert_eq!(confined.launch_space(&core, &saved), 0, "a saved window reopens confined");
        confined.switch_space(&core, 0).unwrap();
        assert_eq!((confined.spaces.len(), confined.tabs.len()), (1, 1));
        assert_eq!(confined.pick(|_| false), Some(key(&loose)));
        assert_eq!(confined.tear_off(&core, key(&loose), "https://b.test/", true), None, "a confined window keeps its only tab");
        assert_eq!(confined.tear_off_label(key(&loose), true), None);
        assert!(!confined.can_delete_space(0));
        assert_eq!((confined.private_space(&core), confined.open_burner(&core)), (None, None));
        assert!(core.memory.profiles().unwrap().is_empty(), "a confined window makes no private profile");
        core.disk.move_tab_to_space(other.id, temporary).unwrap();
        confined.reload_space(&core);
        let again = confined.tear_off(&core, key(&other), "https://a.test/", false).unwrap();
        assert!(again.confined.is_some_and(|(_, id)| id != temporary), "a confined window only tears into another temporary space");
        confined.release_confined(&core);
        assert!(core.disk.tab(loose.id).is_err() && core.disk.temporary_space(temporary).is_err());
    }

    #[test]
    fn a_confined_window_whose_space_went_lists_every_space() {
        let (_dir, core, mut model) = opened();
        let profile = model.current_space().unwrap().space.profile_id;
        let temporary = core.disk.create_temporary_space(profile, "Temporary", None).unwrap().id;
        model.confine(&core, false, temporary);
        assert_eq!(model.spaces.len(), 1);
        core.disk.delete_space(temporary).unwrap();
        model.reload_spaces(&core);
        assert!(model.confined.is_none() && model.spaces.len() == 1 && model.spaces[0].space.id != temporary);

        let again = core.disk.create_temporary_space(profile, "Temporary", None).unwrap().id;
        model.confine(&core, false, again);
        core.disk.delete_space(again).unwrap();
        let reused = core.disk.create_space(profile, "Home 2", "").unwrap().id;
        assert_eq!(reused, again, "SQLite hands out the deleted id again");
        model.release_confined(&core);
        assert!(core.disk.spaces(profile).unwrap().iter().any(|s| s.id == reused), "a regular space with the same id stays");
    }

    #[test]
    fn spaces_list_both_sides_and_keep_the_current_one() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        assert_eq!(model.spaces.len(), 1);
        let work = core.disk.create_space(p, "Work", "").unwrap();
        model.reload_spaces(&core);
        model.switch_space(&core, 1).unwrap();
        assert_eq!(model.current_space().unwrap().space.id, work.id);
        let ix = model.private_space(&core).unwrap();
        assert!(model.spaces[ix].private && model.spaces.len() == 3);
        assert_eq!(model.private_space(&core), Some(ix), "the private space is created once");
        assert_eq!(model.current_space().unwrap().space.id, work.id, "the current space stays current");
        core.disk.delete_space(work.id).unwrap();
        model.reload_spaces(&core);
        assert!(model.current_space().is_none(), "a deleted space is not read from a stale index");
        assert!(model.switch_space(&core, 9).is_none());
    }

    #[test]
    fn a_new_private_space_has_the_level_of_the_profile_it_opens_from() {
        for level in ShieldLevel::ALL {
            let (_dir, core, mut model) = opened();
            let from = model.profile().unwrap().1;
            core.disk.set_profile_shield_level(from, level).unwrap();
            let ix = model.private_space(&core).unwrap();
            let private = model.spaces[ix].space.profile_id;
            assert_eq!(core.store(true).profile(private).unwrap().shield_level, level);
            let ix = model.open_burner(&core).unwrap();
            let burner = model.spaces[ix].space.profile_id;
            assert_eq!(core.store(true).profile(burner).unwrap().shield_level, ShieldLevel::Strict);
        }
    }

    #[test]
    fn an_open_private_profile_goes_up_with_its_space_and_never_down() {
        let (_dir, core, mut model) = opened();
        let from = model.profile().unwrap();
        let ix = model.private_space(&core).unwrap();
        let private = model.spaces[ix].space.profile_id;
        assert_eq!(core.open_profile(true, private, || std::rc::Rc::new(|_| ())), Some(true));
        assert_eq!(core.level(true, private, None), Some(ShieldLevel::Standard));
        for level in [ShieldLevel::Lockdown, ShieldLevel::Standard] {
            core.disk.set_profile_shield_level(from.1, level).unwrap();
            model.raise_private(&core, ix, Some(from));
            assert_eq!(core.level(true, private, None), Some(ShieldLevel::Lockdown));
        }
    }

    #[test]
    fn a_tab_marked_unread_keeps_its_mark_while_another_space_opens_tabs() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        let home = model.spaces[0].space.id;
        core.disk.create_space(p, "Other", "").unwrap();
        let tab = core.disk.create_tab(home, TabKind::Ephemeral, None, "https://mail.test/", "").unwrap();
        model.reload_spaces(&core);
        model.reload_space(&core);
        let key = model.key(&tab);
        model.note_title(key, "Inbox", "(1) Inbox", false);
        model.switch_space(&core, 1).unwrap();
        model.new_tab(&core, "https://b.test/", None, TabPlacement::Side).unwrap();
        model.switch_space(&core, 0).unwrap();
        assert!(model.unread(key));
        core.disk.delete_tab(tab.id).unwrap();
        model.new_tab(&core, "https://c.test/", None, TabPlacement::Side).unwrap();
        assert!(!model.unread(key), "a closed tab's mark goes");
    }

    #[test]
    fn switching_spaces_returns_the_old_lists_and_clears_the_active_tab() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        let home = model.spaces[0].space.id;
        let other = core.disk.create_space(p, "Other", "").unwrap().id;
        let tab = core.disk.create_tab(home, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
        model.reload_spaces(&core);
        model.reload_space(&core);
        model.active = Some(model.key(&tab));
        let (from, (tabs, _, _)) = model.switch_space(&core, 1).unwrap();
        assert_eq!((from, tabs.len()), (0, 1));
        assert!(model.active.is_none() && model.tabs.is_empty());
        assert_eq!(model.current_space().unwrap().space.id, other);
        assert!(model.tab(TabKey { private: false, id: tab.id }).is_none(), "a tab of another space");
    }

    #[test]
    fn a_window_reopens_on_its_saved_place_or_the_latest_used_space() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        let (a, b) = (model.spaces[0].space.id, core.disk.create_space(p, "B", "").unwrap().id);
        let in_a = core.disk.create_tab(a, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
        let in_b = core.disk.create_tab(b, TabKind::Ephemeral, None, "https://b.test/", "").unwrap();
        core.disk.touch_tab(in_a.id, 10).unwrap();
        core.disk.touch_tab(in_b.id, 20).unwrap();
        model.reload_spaces(&core);
        assert_eq!(model.launch_space(&core, &SavedWindow::default()), 1, "the space used last");
        let saved = SavedWindow { space_id: Some(a), active_tab_id: Some(in_a.id), ..Default::default() };
        assert_eq!(model.launch_space(&core, &saved), 0);
        model.switch_space(&core, 0);
        assert_eq!(model.pick(|_| false), Some(TabKey { private: false, id: in_a.id }), "the saved tab first");
        assert!(model.restore_tab.is_none(), "and only once");
    }

    #[test]
    fn open_folders_belong_to_their_store() {
        let (_dir, core, mut model) = opened();
        let disk = core.disk.create_folder(model.spaces[0].space.id, None, "Disk").unwrap().id;
        let ix = model.private_space(&core).unwrap();
        let private = core.store(true).create_folder(model.spaces[ix].space.id, None, "Private").unwrap().id;
        assert_eq!(disk, private, "both stores number from the start");
        model.toggle_folder(disk);
        model.switch_space(&core, ix).unwrap();
        assert!(!model.expanded.contains(&private), "the private folder with that id stays shut");
        model.switch_space(&core, 0).unwrap();
        assert!(model.expanded.contains(&disk), "the open folder is open again");
    }

    #[test]
    fn dropping_on_a_row_uses_its_index_not_a_position_with_gaps() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = || core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id;
        let (a, b, c, d) = (tab(), tab(), tab(), tab());
        core.disk.delete_tab(b).unwrap();
        model.reload_space(&core);
        let at = |id| model.tabs.iter().find(|t| t.id == id).map(|t| model.zone_index(t)).unwrap();
        assert_eq!((at(a), at(c), at(d)), (0, 1, 2));
        core.disk.move_tab(c, TabKind::Ephemeral, None, at(c)).unwrap();
        model.reload_space(&core);
        let order: Vec<_> = model.tabs.iter().map(|t| t.id).collect();
        assert_eq!(order, [a, c, d], "dropping a tab on its own row keeps it in place");
    }

    #[test]
    fn a_tab_dropped_on_a_row_lands_just_above_or_below_it_from_either_side() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = || core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id;
        let (a, b, c) = (tab(), tab(), tab());
        model.reload_space(&core);
        let drop = |model: &mut Model, dragged: Id, on: Id, below: bool| {
            let target = model.tabs.iter().find(|t| t.id == on).unwrap().clone();
            let index = model.drop_index(TabKey { private: false, id: dragged }, &target, below);
            core.disk.move_tab(dragged, TabKind::Ephemeral, None, index).unwrap();
            model.reload_space(&core);
            model.tabs.iter().map(|t| t.id).collect::<Vec<_>>()
        };
        assert_eq!(drop(&mut model, a, c, false), [b, a, c], "dragged down");
        assert_eq!(drop(&mut model, c, b, false), [c, b, a], "dragged up");
        assert_eq!(drop(&mut model, c, b, true), [b, c, a], "dropped below the next row");
        assert_eq!(drop(&mut model, b, a, true), [c, a, b], "dropped below the last row");
        assert_eq!(drop(&mut model, b, c, true), [c, b, a], "dragged up below a row");
        assert!(!drops_below(0.2) && drops_below(0.8));
    }

    #[test]
    fn with_tabs_at_the_side_every_new_tab_goes_on_top() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let pinned = core.disk.create_tab(s, TabKind::Pinned, None, "https://pinned.test/", "").unwrap().id;
        let open = |model: &mut Model, opened: Opened| {
            let key = model.open_tab(&core, "https://a.test/", None, opened, TabPlacement::Side).unwrap();
            model.reload_space(&core);
            key
        };
        let loose = |model: &Model| model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral).map(|t| t.id).collect::<Vec<_>>();
        let a = open(&mut model, Opened::Typed);
        let b = open(&mut model, Opened::Typed);
        assert_eq!(loose(&model), [b.id, a.id], "typed tabs go on top");
        let a1 = open(&mut model, Opened::Link(a));
        let a11 = open(&mut model, Opened::Link(a1));
        assert_eq!(loose(&model), [a11.id, a1.id, b.id, a.id], "link tabs go on top too");
        let from_pinned = open(&mut model, Opened::Link(TabKey { private: false, id: pinned }));
        assert_eq!(loose(&model)[0], from_pinned.id);
        let group = core.disk.create_group(s, "G").unwrap().id;
        core.disk.set_tab_group(b.id, Some(group)).unwrap();
        model.reload_space(&core);
        let grouped = open(&mut model, Opened::Link(b));
        assert_eq!(model.tab(grouped).unwrap().group_id, Some(group), "a link's tab joins its opener's group");
        let in_group = model.tabs.iter().filter(|t| t.group_id == Some(group)).map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(in_group, [grouped.id, b.id], "on top of the group");
        let typed = open(&mut model, Opened::Typed);
        assert_eq!(model.tab(typed).unwrap().group_id, None);
    }

    #[test]
    fn with_tabs_on_top_or_the_gestures_bar_new_tabs_go_last() {
        for placement in [TabPlacement::Top, TabPlacement::Gestures] {
            let (_dir, core, mut model) = opened();
            let s = model.spaces[0].space.id;
            let pinned = core.disk.create_tab(s, TabKind::Pinned, None, "https://pinned.test/", "").unwrap().id;
            let mut open = |opened: Opened| {
                let key = model.open_tab(&core, "https://a.test/", None, opened, placement).unwrap();
                model.reload_space(&core);
                key
            };
            let a = open(Opened::Typed);
            let b = open(Opened::Typed);
            let a1 = open(Opened::Link(a));
            let a2 = open(Opened::Link(a));
            let b1 = open(Opened::Link(b));
            let a11 = open(Opened::Link(a1));
            let a3 = open(Opened::Link(a));
            let from_pinned = open(Opened::Link(TabKey { private: false, id: pinned }));
            let c = open(Opened::Typed);
            let loose = model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral).map(|t| t.id).collect::<Vec<_>>();
            let expected = [a.id, a1.id, a11.id, a2.id, a3.id, b.id, b1.id, from_pinned.id, c.id];
            assert_eq!(loose, expected, "{placement:?}: links stack after their opener in opening order, other tabs go last");
        }
    }

    #[test]
    fn a_copy_lands_below_its_tab_in_the_same_group() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = || core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id;
        let (a, b, c) = (tab(), tab(), tab());
        let group = core.disk.create_group(s, "G").unwrap().id;
        core.disk.set_tab_group(b, Some(group)).unwrap();
        let copy = tab();
        model.reload_space(&core);
        let key = |id| TabKey { private: false, id };
        model.place_copy(&core, key(copy), key(b));
        model.reload_space(&core);
        let first = model.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        model.reload_space(&core);
        model.place_copy(&core, first, key(a));
        model.reload_space(&core);
        assert_eq!(model.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [a, first.id, b, copy, c], "a copy from above lands below too");
        core.disk.delete_tab(first.id).unwrap();
        model.reload_space(&core);
        assert_eq!(model.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [a, b, copy, c]);
        assert_eq!(model.tab(key(copy)).unwrap().group_id, Some(group));
        model.place_copy(&core, key(copy), key(copy));
        model.reload_space(&core);
        assert_eq!(model.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [a, b, copy, c], "a tab is no copy of itself");
    }

    #[test]
    fn picking_prefers_live_then_recent_tabs_not_live_elsewhere() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = |at| {
            let t = core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
            core.disk.touch_tab(t.id, at).unwrap();
            TabKey { private: false, id: t.id }
        };
        let (old, new, never) = (tab(5), tab(9), tab(0));
        model.reload_space(&core);
        assert_eq!(model.pick(|_| false), Some(new));
        assert_eq!(model.pick(|k| k == new), Some(old), "a tab live in another window stays there");
        assert_eq!(model.pick(|_| true), None);
        model.lifecycle.activate(never);
        assert_eq!(model.pick(|_| true), Some(never), "a tab live here wins");
        model.touch(&core, old, 99);
        model.lifecycle.remove(never);
        assert_eq!(model.pick(|_| false), Some(old));
        assert_eq!(core.disk.tab(old.id).unwrap().last_active, 99);
    }

    #[test]
    fn small_tiles_fit_more_to_a_row() {
        assert_eq!(super::tile_row_sized(238., 8., 12, super::SMALL_TILE_MIN_WIDTH).0, 6);
        assert_eq!(super::tile_row(238., 8., 12).0, 4);
    }

    #[test]
    fn tiles_are_squares_of_one_size_in_as_many_columns_as_fit() {
        use super::tile_grid;
        assert_eq!(tile_grid(244., 8.), (4, 55.));
        assert_eq!(tile_grid(400., 8.), (7, 50.), "a wide sidebar fits more tiles a row");
        assert_eq!(tile_grid(250., 8.), (4, 56.), "the side is whole points so a full row fits");
        assert_eq!(tile_grid(10., 8.), (1, 10.), "a sidebar narrower than one tile stacks them");
    }

    #[test]
    fn fewer_tiles_than_fit_share_the_row() {
        use super::tile_row;
        assert_eq!(tile_row(244., 8., 2), (2, 118.));
        assert_eq!(tile_row(244., 8., 3), (3, 76.));
        assert_eq!(tile_row(244., 8., 4), (4, 55.));
        assert_eq!(tile_row(244., 8., 9), (4, 55.), "more tiles than fit keep the grid's columns");
        assert_eq!(tile_row(244., 8., 0), (1, 244.));
    }

    #[test]
    fn a_popup_with_nothing_left_to_show_returns_to_its_opener() {
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        let tab = |model: &mut Model, opened| {
            let key = model.open_tab(&core, "https://a.test/", None, opened, TabPlacement::default()).unwrap();
            model.reload_space(&core);
            key
        };
        let opener = tab(&mut model, Opened::Typed);
        let other = tab(&mut model, Opened::Typed);
        let popup = tab(&mut model, Opened::Link(opener));
        assert_eq!(model.after_popup(&core, popup, false), Some(Some(opener)), "not its neighbour");
        assert_eq!(model.after_popup(&core, other, false), None, "the user's own tab");

        let adopted = TabKey { private: false, id: core.disk.create_tab(model.spaces[0].space.id, TabKind::Ephemeral, None, "about:blank", "").unwrap().id };
        model.note_opener(adopted, popup);
        core.disk.create_space(profile, "B", "").unwrap();
        model.reload_spaces(&core);
        model.switch_space(&core, 1).unwrap();
        tab(&mut model, Opened::Typed);
        assert_eq!(model.after_popup(&core, adopted, false), Some(None), "known in another space too, where nothing moves");

        model.switch_space(&core, 0).unwrap();
        core.disk.delete_tab(popup.id).unwrap();
        model.reload_space(&core);
        let next = model.after_popup(&core, adopted, false).unwrap();
        assert_eq!(next, model.close_neighbour(adopted, &[adopted], false), "an opener that is gone leaves the neighbour");
        tab(&mut model, Opened::Typed);
        assert_eq!(model.after_popup(&core, adopted, false), None, "a new tab may have taken the opener's id");

        let pinned = tab(&mut model, Opened::Link(opener));
        core.disk.move_tab(pinned.id, TabKind::Pinned, None, 0).unwrap();
        model.reload_space(&core);
        assert_eq!(model.after_popup(&core, pinned, false), None, "a tab the user pinned");
    }

    #[test]
    fn slots_cycles_and_neighbours_follow_the_visible_order() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let ids: Vec<TabKey> =
            (0..3).map(|_| TabKey { private: false, id: core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id }).collect();
        let pinned = TabKey { private: false, id: core.disk.create_tab(s, TabKind::Pinned, None, "https://p.test/", "").unwrap().id };
        model.reload_space(&core);
        assert_eq!(model.visible_tab_order(), [pinned, ids[0], ids[1], ids[2]]);
        assert_eq!((model.slot(1), model.slot(9)), (Some(pinned), Some(ids[2])));
        model.active = Some(ids[2]);
        assert_eq!(model.cycled(true), Some(pinned));
        assert_eq!(model.close_neighbour(ids[1], &[], false), Some(ids[2]));
        assert_eq!(model.close_neighbour(ids[0], &[], true), Some(ids[1]), "a pinned tab is no neighbour");
        assert_eq!(model.close_neighbour(ids[0], &[ids[0], ids[1]], false), Some(ids[2]), "tabs closing with it are skipped");
        assert_eq!(model.close_neighbour(ids[2], &[ids[1], ids[2]], true), Some(ids[0]));
        assert_eq!(model.close_neighbour(ids[1], &ids, false), None);
        assert_eq!(model.close_neighbour(pinned, &[pinned], false), Some(ids[0]), "an unloaded pinned tab hands over to the next row");
        assert_eq!(model.close_neighbour(pinned, &[pinned], true), Some(ids[0]));
        assert_eq!(model.ephemeral_keys(), ids);
        assert_eq!(model.other_tabs(pinned), ids);
        assert_eq!(model.pin_toggle(pinned), Some((TabKind::Ephemeral, 3)));
        assert_eq!(model.pin_toggle(ids[0]), Some((TabKind::Pinned, 1)));
        assert_eq!(model.tile_toggle(pinned), Some((TabKind::Tile, 0)));
        let tile = TabKey { private: false, id: core.disk.create_tab(s, TabKind::Tile, None, "https://t.test/", "").unwrap().id };
        model.reload_space(&core);
        assert_eq!(model.tile_toggle(ids[0]), Some((TabKind::Tile, 1)));
        assert_eq!(model.tile_toggle(tile), Some((TabKind::Ephemeral, 3)));
    }

    #[test]
    fn favorites_in_every_space_show_in_the_profile_only() {
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        let (a, b) = (model.spaces[0].space.id, core.disk.create_space(profile, "B", "").unwrap().id);
        let other = core.disk.create_profile("Other", "other", false).unwrap();
        let elsewhere = core.disk.create_space(other.id, "C", "").unwrap().id;
        for (space, url) in [(a, "https://a.test/"), (b, "https://b.test/"), (b, "https://a.test/"), (elsewhere, "https://c.test/")] {
            core.disk.create_tab(space, TabKind::Tile, None, url, "").unwrap();
        }
        model.reload_spaces(&core);
        let tiles = |model: &Model| model.tabs.iter().filter(|t| t.kind == TabKind::Tile).map(|t| t.url.clone()).collect::<Vec<_>>();
        let ix = |model: &Model, id| model.spaces.iter().position(|s| s.space.id == id).unwrap();
        let (ia, ib, ic) = (ix(&model, a), ix(&model, b), ix(&model, elsewhere));
        model.switch_space(&core, ib).unwrap();
        assert_eq!(tiles(&model), ["https://b.test/", "https://a.test/"]);
        model.switch_space(&core, ia).unwrap();
        assert_eq!(tiles(&model), ["https://a.test/"]);
        assert!(crate::prefs::FAVORITES_EVERYWHERE.set(&core.disk, true));
        model.reload_space(&core);
        assert_eq!(tiles(&model), ["https://a.test/", "https://b.test/"]);
        model.switch_space(&core, ib).unwrap();
        assert_eq!(tiles(&model), ["https://b.test/", "https://a.test/"], "one tile per address, the space's own first");
        model.switch_space(&core, ia).unwrap();
        model.active = model.tabs.iter().find(|t| t.space_id == b).map(|t| model.key(t));
        assert!(model.active.is_some() && !model.lost_active(&core));
        let shown = model.active.unwrap();
        model.lifecycle.activate(shown);
        core.disk.update_tab_page(shown.id, "https://a.test/", "").unwrap();
        model.reload_space(&core);
        assert!(model.tab(shown).is_some() && !model.lost_active(&core), "the favorite on screen stays at an address another one has");
        let own = model.tabs.iter().find(|t| t.space_id == a).map(|t| model.key(t)).unwrap();
        let mut splits = Splits::default();
        assert!(splits.join(own, shown));
        model.active = Some(own);
        model.lifecycle.activate(own);
        model.reload_space(&core);
        assert!(!model.leave_moved_panes(&core, &mut splits, model.active) && splits.contains(shown), "so does one beside the active tab");
        assert!(model.tab(shown).is_some());
        model.lifecycle.remove(shown);
        model.reload_space(&core);
        assert_eq!(tiles(&model), ["https://a.test/"], "asleep, it is a duplicate like any other");
        model.lifecycle.activate(shown);
        model.switch_space(&core, ib).unwrap();
        assert!(model.tabs.iter().all(|t| t.space_id == b), "another space's awake duplicate is not listed after a switch");
        model.switch_space(&core, ia).unwrap();
        model.lifecycle.remove(shown);
        model.active = Some(shown);
        model.reload_space(&core);
        assert!(model.tab(shown).is_some(), "the active favorite stays while it is asleep");
        core.set_space_isolated(&model.spaces[ib], true).unwrap();
        model.reload_spaces(&core);
        model.reload_space(&core);
        assert!(model.lost_active(&core), "a favorite of a space separated since is not shown on");
        core.disk.update_tab_page(shown.id, "https://b.test/", "").unwrap();
        model.switch_space(&core, ib).unwrap();
        assert_eq!(tiles(&model), ["https://b.test/", "https://a.test/"]);
        model.switch_space(&core, ia).unwrap();
        assert_eq!(tiles(&model), ["https://a.test/"], "never into another store");
        model.switch_space(&core, ic).unwrap();
        assert_eq!(tiles(&model), ["https://c.test/"], "never across profiles");
        let private = model.private_space(&core).unwrap();
        model.switch_space(&core, private).unwrap();
        assert!(tiles(&model).is_empty(), "never in a private space");
    }

    #[test]
    fn a_favorite_shown_from_another_space_is_changed_from_its_own_space_only() {
        use crate::sidebar::{DropAt, drop_tab, land_on};
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        let (a, b) = (model.spaces[0].space.id, core.disk.create_space(profile, "B", "").unwrap().id);
        let own = core.disk.create_tab(a, TabKind::Tile, None, "https://a.test/", "").unwrap().id;
        let foreign = core.disk.create_tab(b, TabKind::Tile, None, "https://b.test/", "").unwrap().id;
        let loose = core.disk.create_tab(a, TabKind::Ephemeral, None, "https://l.test/", "").unwrap().id;
        assert!(crate::prefs::FAVORITES_EVERYWHERE.set(&core.disk, true));
        model.reload_spaces(&core);
        model.reload_space(&core);
        let key = |id| TabKey { private: false, id };
        let (own, foreign, loose) = (key(own), key(foreign), key(loose));
        assert!(model.tab(foreign).is_some() && model.foreign(foreign) && !model.foreign(own));
        assert_eq!((model.tile_toggle(foreign), model.pin_toggle(foreign)), (None, None));
        assert!(model.tile_toggle(own).is_some() && model.pin_toggle(loose).is_some());
        let before = core.disk.tabs(b).unwrap();
        assert!(drop_tab(&mut model, &core, foreign, DropAt::zone(TabKind::Ephemeral, None, None)).is_none());
        let onto_foreign = DropAt::before(&model, foreign).unwrap();
        assert!(drop_tab(&mut model, &core, loose, onto_foreign).is_none());
        assert!(land_on(&mut model, &core, own, foreign).is_none() && land_on(&mut model, &core, foreign, own).is_none());
        assert!(model.move_targets(&core, foreign).is_empty() && !model.move_to_space(&core, foreign, 0, "https://b.test/"));
        assert_eq!(core.disk.tabs(b).unwrap(), before, "the other space's rows are untouched");
        assert!(drop_tab(&mut model, &core, loose, DropAt::zone(TabKind::Tile, None, None)).is_some(), "an own tab still moves");
    }

    #[test]
    fn folders_open_with_their_parent_and_hold_their_subfolders_tabs() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let outer = model.new_folder(&core, None).unwrap();
        model.reload_space(&core);
        let inner = model.new_folder(&core, Some(outer.id)).unwrap();
        assert_eq!(inner.name, "Folder 2");
        assert!(model.expanded.contains(&outer.id) && model.expanded.contains(&inner.id));
        let tab = core.disk.create_tab(s, TabKind::Pinned, Some(inner.id), "https://a.test/", "").unwrap();
        model.reload_space(&core);
        let (tabs, tree) = model.folder_contents(outer.id);
        assert_eq!(tabs, [TabKey { private: false, id: tab.id }]);
        assert_eq!(tree, HashSet::from([outer.id, inner.id]));
        model.toggle_folder(outer.id);
        assert!(!model.expanded.contains(&outer.id));
        assert!(model.move_folder(&core, inner.id, None));
    }

    #[test]
    fn a_hidden_space_leaves_the_bar_and_the_swipes_but_not_while_in_use() {
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        for name in ["B", "C"] {
            core.disk.create_space(profile, name, "").unwrap();
        }
        model.reload_spaces(&core);
        let ix = |name: &str| model.spaces.iter().position(|s| s.space.name == name).unwrap();
        let (b, c) = (ix("B"), ix("C"));
        assert_eq!(model.set_space_hidden(&core, b, true), Some(None), "not in use: nothing to leave");
        assert!(!model.space_shown(b) && model.space_shown(c));
        let step = crate::sidebar::neighbour_space(&model, crate::sidebar::Step::Next, |_| true);
        assert_eq!(step, Some(c), "the swipe skips the hidden space");
        model.switch_space(&core, b).unwrap();
        assert!(model.space_shown(b), "the space in use stays in the bar");
        assert_eq!(model.set_space_hidden(&core, b, false), Some(None));
        model.switch_space(&core, c).unwrap();
        assert_eq!(model.set_space_hidden(&core, c, true), Some(Some(b)), "hiding the space in use leaves it for its neighbour");
        let home = model.spaces.iter().position(|s| !s.private && s.space.name != "B" && s.space.name != "C").unwrap();
        assert_eq!(model.set_space_hidden(&core, home, true), Some(None));
        assert!(!model.can_hide_space(b), "the last shown saved space stays");
        assert_eq!(model.set_space_hidden(&core, b, true), None);
    }

    #[test]
    fn the_last_space_of_the_last_profile_stays() {
        let (_dir, core, mut model) = opened();
        model.reload_spaces(&core);
        let home = model.spaces.iter().position(|s| !s.private).unwrap();
        assert!(!model.can_delete_space(home));
        assert_eq!(model.profile_deleted_with(home), None);
    }

    #[test]
    fn groups_take_only_unpinned_tabs_and_collapse() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let loose = core.disk.create_tab(s, TabKind::Ephemeral, None, "https://a.test/", "").unwrap();
        let pinned = core.disk.create_tab(s, TabKind::Pinned, None, "https://b.test/", "").unwrap();
        model.reload_space(&core);
        let group = model.new_group(&core, Some(model.key(&loose))).unwrap();
        assert_eq!(group.name, "Group 1");
        model.new_group(&core, Some(model.key(&pinned))).unwrap();
        model.reload_space(&core);
        assert_eq!(model.tabs.iter().filter(|t| t.group_id.is_some()).map(|t| t.id).collect::<Vec<_>>(), [loose.id]);
        let tab = || core.disk.create_tab(s, TabKind::Ephemeral, None, "https://c.test/", "").unwrap();
        let (a, b, g) = (tab(), tab(), tab());
        core.disk.set_tab_group(g.id, Some(group.id)).unwrap();
        model.reload_space(&core);
        let below = |model: &Model, t: &store::Tab| model.tabs_below(model.key(t)).into_iter().map(|k| k.id).collect::<Vec<_>>();
        assert_eq!(below(&model, &a), [b.id], "a grouped tab is listed above the loose ones");
        assert_eq!(below(&model, &loose), [g.id, a.id, b.id]);
        assert_eq!(below(&model, &pinned), [loose.id, g.id, a.id, b.id], "pinned tabs are never below");
        assert!(model.toggle_group(&core, group.id));
        assert!(model.groups[0].collapsed && core.disk.groups(s).unwrap()[0].collapsed);
        assert_eq!(below(&model, &pinned), [a.id, b.id], "a collapsed group's tabs are hidden");
        assert!(below(&model, &b).is_empty());
        assert!(!model.toggle_group(&core, 999));
    }

    #[test]
    fn tabs_move_only_between_spaces_of_their_profile_and_last_spaces_stay() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        let other = core.disk.create_profile("O", "uuid-o", false).unwrap();
        let theirs = core.disk.create_space(other.id, "Theirs", "").unwrap();
        let mine = core.disk.create_space(p, "Mine", "").unwrap();
        model.reload_spaces(&core);
        model.reload_space(&core);
        let home = model.spaces[0].space.id;
        let tab = core.disk.create_tab(home, TabKind::Ephemeral, None, "https://a.test/", "T").unwrap();
        model.reload_space(&core);
        let key = model.key(&tab);
        let ix = |id| model.spaces.iter().position(|s| s.space.id == id).unwrap();
        assert_eq!(model.move_targets(&core, key), [ix(mine.id)]);
        let elsewhere = core.disk.create_tab(theirs.id, TabKind::Ephemeral, None, "https://c.test/", "C").unwrap();
        assert_eq!(model.profile_of(&core, key), Some(p));
        assert_eq!(model.profile_of(&core, TabKey { private: false, id: elsewhere.id }), Some(other.id));
        assert_eq!(model.profile_of(&core, TabKey { private: true, id: tab.id }), None);
        assert!(!model.move_to_space(&core, key, ix(theirs.id), "https://b.test/"));
        assert!(model.move_to_space(&core, key, ix(mine.id), "https://b.test/"));
        let moved = core.disk.tab(tab.id).unwrap();
        assert_eq!((moved.space_id, moved.url.as_str()), (mine.id, "https://b.test/"));
        assert!(model.can_delete_space(ix(mine.id)));
        assert_eq!(model.profile_deleted_with(ix(mine.id)), None);
        assert!(model.can_delete_space(ix(theirs.id)), "the profile's last space, with its profile");
        assert_eq!(model.profile_deleted_with(ix(theirs.id)), Some(other.id));
        let asked = model.deletion(ix(mine.id)).unwrap();
        assert!(model.still_deletes(&asked) && asked.store.is_none());
        core.set_space_isolated(&model.spaces[ix(mine.id)], true).unwrap();
        model.reload_spaces(&core);
        let ix = |id| model.spaces.iter().position(|s| s.space.id == id).unwrap();
        assert!(!model.still_deletes(&asked), "the space has sign-ins of its own since");
        let asked = model.deletion(ix(mine.id)).unwrap();
        assert!(model.still_deletes(&asked) && asked.store.is_some());
        let last = model.deletion(ix(theirs.id)).unwrap();
        assert_eq!(last.profile, Some(other.id));
        assert!(!model.still_deletes(&Deletion { profile: None, ..last }), "never the profile unasked");
        assert_eq!(model.space_to_delete(&core, false, mine.id), Some((ix(mine.id), vec![key])));
        assert_eq!(model.space_to_delete(&core, false, theirs.id), None, "deleting the profile deletes it");
        assert_eq!(model.delete_space(&core, false, theirs.id), None);
        assert_eq!(model.delete_space(&core, false, mine.id), Some((vec![key], None)), "the space in use stays");
        assert!(core.disk.tab(tab.id).is_err() && !model.spaces.iter().any(|s| s.space.id == mine.id));
    }

    #[test]
    fn typed_urls_match_open_tabs_by_host_port_and_path() {
        let typed = |s: &str| Url::parse(s).unwrap();
        assert!(same_page(&typed("https://example.com/"), "https://example.com/"));
        assert!(same_page(&typed("https://example.com/a"), "http://www.Example.com/a/?q=1#top"));
        assert!(!same_page(&typed("https://example.com/a"), "https://example.com/b"));
        assert!(!same_page(&typed("http://localhost:3000/"), "http://localhost:5173/"));
        assert!(!same_page(&typed("https://example.com/"), "https://other.test/"));
        assert!(!same_page(&typed("about:blank"), "about:blank"));
        assert!(!same_page(&typed("https://example.com/"), "not a url"));
    }

    #[test]
    fn a_typed_query_the_open_tab_does_not_show_asks_for_another_page() {
        let other = |typed: &str, open| other_query(&Url::parse(typed).unwrap(), open);
        assert!(other("https://example.com/a?x=2", "https://example.com/a?x=1"));
        assert!(other("https://example.com/a?x=2", "https://example.com/a"));
        assert!(!other("https://example.com/a?x=1", "https://example.com/a?x=1#top"));
        assert!(!other("https://example.com/a", "https://example.com/a?x=1"));
        assert!(!other("https://example.com/a?", "https://example.com/a?x=1"));
    }

    #[test]
    fn duplicates_keep_the_pinned_then_active_then_latest_tab_per_page() {
        let tab = |id, kind, url: &str, last_active| Tab {
            id,
            space_id: 1,
            folder_id: None,
            kind,
            url: url.into(),
            title: String::new(),
            position: id,
            last_active,
            group_id: None,
            pinned_url: None,
            custom_title: String::new(),
            web_engine: None,
        };
        let tabs = [
            tab(1, TabKind::Ephemeral, "https://a.test/x#top", 5),
            tab(2, TabKind::Ephemeral, "https://a.test/x", 9),
            tab(3, TabKind::Ephemeral, "https://a.test/x#end", 1),
            tab(4, TabKind::Pinned, "https://b.test/", 0),
            tab(5, TabKind::Ephemeral, "https://b.test/", 7),
            tab(6, TabKind::Pinned, "https://b.test/", 0),
            tab(7, TabKind::Ephemeral, "https://a.test/y", 3),
            tab(8, TabKind::Ephemeral, "", 1),
            tab(9, TabKind::Ephemeral, "", 2),
        ];
        let sorted = |active| {
            let mut ids = duplicates(&tabs, active, |t| t.url.clone());
            ids.sort();
            ids
        };
        assert_eq!(sorted(None), [1, 3, 5]);
        assert_eq!(sorted(Some(3)), [1, 2, 5]);
        assert_eq!(duplicates(&tabs, None, |t| if t.id == 2 { "https://c.test/".into() } else { t.url.clone() }).len(), 2);
    }

    #[test]
    fn a_pinned_tab_drifts_from_its_pinned_url_and_a_loose_tab_never() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let pinned = core.disk.create_tab(s, TabKind::Pinned, None, "https://mail.test/inbox", "").unwrap();
        let loose = core.disk.create_tab(s, TabKind::Ephemeral, None, "https://mail.test/inbox", "").unwrap();
        model.reload_space(&core);
        let (pinned, loose) = (model.key(model.tab(TabKey { private: false, id: pinned.id }).unwrap()), TabKey { private: false, id: loose.id });
        assert_eq!(model.return_url(pinned, "https://mail.test/inbox?page=2").map(String::from), None);
        assert_eq!(model.return_url(pinned, "https://other.test/").map(String::from).as_deref(), Some("https://mail.test/inbox"));
        assert_eq!(model.return_url(loose, "https://other.test/"), None);
        let file = core.disk.create_tab(s, TabKind::Pinned, None, "file:///home/u/notes.html", "").unwrap();
        model.reload_space(&core);
        let file = TabKey { private: false, id: file.id };
        assert_eq!(model.return_url(file, "https://other.test/"), None, "a page Return could not load is not offered");
        assert!(model.pinned_drift(file, "https://other.test/").is_some(), "it can still be re-pinned");
    }

    #[test]
    fn a_tab_opened_on_a_pull_request_joins_the_pull_requests_group() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let pr = |url| core.disk.create_tab(s, TabKind::Ephemeral, None, url, "").unwrap();
        let (a, b, other) = (pr("https://github.com/o/r/pull/1"), pr("https://gitlab.test/g/p/-/merge_requests/2"), pr("https://github.com/o/r"));
        model.reload_space(&core);
        let key = |t: &Tab| TabKey { private: false, id: t.id };
        let off = pr("https://github.com/o/r/pull/9");
        assert!(!model.note_page(&core, key(&off), &off.url), "grouping waits for its switch");
        assert!(crate::prefs::PULL_REQUEST_GROUP.set(&core.disk, true));
        assert!(model.note_page(&core, key(&a), &a.url));
        model.reload_space(&core);
        assert!(model.note_page(&core, key(&b), &b.url));
        assert!(!model.note_page(&core, key(&other), &other.url));
        assert!(!model.note_page(&core, key(&other), "https://github.com/o/r/pull/3"), "only the page a tab opened on counts");
        model.reload_space(&core);
        let groups: Vec<_> = model.groups.iter().filter(|g| g.name == PULL_REQUESTS).collect();
        assert_eq!(groups.len(), 1);
        let grouped: Vec<_> = model.tabs.iter().filter(|t| t.group_id == Some(groups[0].id)).map(|t| t.id).collect();
        assert_eq!(grouped, [a.id, b.id]);
        let bar = crate::sidebar::sidebar(&model, &Default::default());
        assert_eq!(bar.top.as_ref().map(|(id, rows)| (*id, rows.len())), Some((groups[0].id, 2)), "the group sits above Tidy");
        assert!(bar.groups.is_empty());
        crate::prefs::PULL_REQUEST_GROUP.set(&core.disk, false);
        model.reload_space(&core);
        assert!(crate::sidebar::sidebar(&model, &Default::default()).top.is_none(), "switched off, it is a group like any other");
        core.disk.set_tab_group(a.id, None).unwrap();
        model.reload_space(&core);
        assert!(!model.note_page(&core, key(&a), &a.url), "a tab moved out stays out");
    }

    #[test]
    fn pull_requests_are_told_by_their_path() {
        for url in [
            "https://github.com/o/r/pull/12",
            "https://github.com/o/r/pull/12/files",
            "https://git.corp.test/o/r/pull/3",
            "https://gitlab.com/g/sub/p/-/merge_requests/4/diffs",
            "https://bitbucket.org/o/r/pull-requests/5",
            "https://codeberg.org/o/r/pulls/6",
            "https://github.com/pull/repo/pull/12",
            "https://gitlab.com/merge_requests/p/-/merge_requests/7",
        ] {
            assert!(pull_request(url), "{url}");
        }
        for url in [
            "https://github.com/o/r/pulls",
            "https://github.com/pull/1/x",
            "https://github.com/o/r/pull/new",
            "https://gitlab.com/g/p/merge_requests/4",
            "nonsense",
        ] {
            assert!(!pull_request(url), "{url}");
        }
    }

    #[test]
    fn a_custom_title_equal_to_the_page_title_is_not_kept() {
        assert_eq!(custom_title("Inbox", "  Inbox "), "");
        assert_eq!(custom_title("Mail", "Inbox"), "Mail");
    }

    #[test]
    fn drift_counts_host_and_path_only() {
        assert!(!drifted("https://github.com/", "https://github.com/?tab=repos#top"));
        assert!(!drifted("https://github.com/a", "https://www.github.com/a/"));
        assert!(drifted("https://github.com/", "https://github.com/settings"));
        assert!(drifted("https://github.com/", "https://gitlab.com/"));
        assert!(!drifted("not a url", "https://a.test/"));
    }

    #[test]
    fn a_switch_sets_the_engine_clears_saved_state_and_survives_relaunch() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let space = core.disk.spaces(core.disk.profiles().unwrap()[0].id).unwrap()[0].id;
        let id = core.disk.create_tab(space, TabKind::Ephemeral, None, "https://a.test/", "A").unwrap().id;
        core.disk.set_interaction_state(id, Some(&[7u8][..])).unwrap();
        set_web_engine(&core, TabKey { private: false, id }, Some(WebEngine::Chromium)).unwrap();
        let other = core.disk.create_tab(space, TabKind::Ephemeral, None, "https://b.test/", "B").unwrap().id;
        core.disk.set_interaction_state(other, Some(&[7u8][..])).unwrap();
        set_web_engine(&core, TabKey { private: false, id: other }, None).unwrap();
        drop(core);
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.tab(id).unwrap().web_engine, Some(WebEngine::Chromium));
        assert_eq!(store.interaction_state(id).unwrap(), None);
        assert_eq!((store.tab(other).unwrap().web_engine, store.interaction_state(other).unwrap()), (None, None));
    }

    #[test]
    fn a_page_is_kept_only_where_its_level_allows_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let space = core.disk.spaces(core.disk.profiles().unwrap()[0].id).unwrap()[0].id;
        let id = core.disk.create_tab(space, TabKind::Ephemeral, None, "https://a.test/", "").unwrap().id;
        let key = TabKey { private: false, id };
        keep_page_state(&core, key, ShieldLevel::Standard, || Some(vec![7]));
        assert_eq!(kept_page_state(&core, key, ShieldLevel::Standard), Some(vec![7]));
        assert_eq!(kept_page_state(&core, key, ShieldLevel::Lockdown), None, "the site moved to Lockdown since");
        keep_page_state(&core, key, ShieldLevel::Standard, || Some(vec![7; 3 << 20]));
        assert_eq!(kept_page_state(&core, key, ShieldLevel::Standard), None, "too large to keep");
        keep_page_state(&core, key, ShieldLevel::Standard, || Some(vec![7]));
        core.disk.update_tab_page(key.id, "https://a.test/next", "").unwrap();
        assert_eq!(kept_page_state(&core, key, ShieldLevel::Standard), None, "it is another address's");
        keep_page_state(&core, key, ShieldLevel::Standard, || Some(vec![7]));
        core.disk.update_tab_page(key.id, "https://a.test/next", "Title").unwrap();
        assert!(kept_page_state(&core, key, ShieldLevel::Standard).is_some());
        keep_page_state(&core, key, ShieldLevel::Lockdown, || unreachable!("never asked for"));
        assert_eq!(kept_page_state(&core, key, ShieldLevel::Standard), None, "what was kept before is gone too");
    }

    #[test]
    fn tabs_showing_a_page_skip_the_active_one_and_name_other_spaces() {
        let (_dir, core, mut model) = opened();
        let p = core.disk.profiles().unwrap()[0].id;
        let here = model.new_tab(&core, "https://www.a.test/x/", None, TabPlacement::Side).unwrap();
        let other = model.new_tab(&core, "https://a.test/x", None, TabPlacement::Side).unwrap();
        model.new_tab(&core, "https://a.test/y", None, TabPlacement::Side).unwrap();
        let work = core.disk.create_space(p, "Work", "").unwrap();
        let there = core.disk.create_tab(work.id, TabKind::Ephemeral, None, "https://a.test/x", "").unwrap().id;
        model.reload_spaces(&core);
        model.reload_space(&core);
        model.active = Some(here);
        let url = Url::parse("https://a.test/x").unwrap();
        let found: Vec<(Id, Option<String>)> = model.tabs_showing(&core, &url).into_iter().map(|(k, _, space)| (k.id, space)).collect();
        assert_eq!(found, [(other.id, None), (there, Some("Work".to_owned()))]);
    }

    #[test]
    fn new_tabs_join_the_current_space_with_the_engine_asked_for() {
        let (_dir, core, mut model) = opened();
        let key = model.new_tab(&core, "https://a.test/", Some(WebEngine::Chromium), TabPlacement::Side).unwrap();
        let tab = core.disk.tab(key.id).unwrap();
        assert_eq!((tab.space_id, tab.kind, tab.web_engine), (model.spaces[0].space.id, TabKind::Ephemeral, Some(WebEngine::Chromium)));
        assert_eq!(core.disk.tab(model.new_tab(&core, "https://b.test/", None, TabPlacement::Side).unwrap().id).unwrap().web_engine, None);
        let default = WebEngine::Chromium;
        assert_eq!(sleeping_engine(&tab, false, || ShieldLevel::Standard, WebEngine::WebKit), WebEngine::Chromium);
        assert_eq!(sleeping_engine(&Tab { web_engine: None, ..tab.clone() }, false, || ShieldLevel::Strict, default), default);
        assert_eq!(sleeping_engine(&tab, false, || ShieldLevel::Lockdown, default), WebEngine::WebKit);
        assert_eq!(sleeping_engine(&tab, true, || ShieldLevel::Standard, default), WebEngine::WebKit);
        let webkit = Tab { web_engine: Some(WebEngine::WebKit), ..tab.clone() };
        assert_eq!(sleeping_engine(&webkit, false, || unreachable!("a WebKit tab needs no Shield level"), default), WebEngine::WebKit);
    }

    #[test]
    fn a_burner_is_hidden_from_other_windows_and_burns_without_a_trace() {
        let (_dir, core, mut model) = opened();
        let mut other = Model::new(6);
        other.reload_spaces(&core);
        let spaces = other.spaces.len();
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        assert!(model.burner_shown());
        let profile = model.current_space().unwrap().space.profile_id;
        assert_eq!(core.store(true).profile(profile).unwrap().shield_level, ShieldLevel::Strict);
        assert!(!core.keeps_records(true, profile) && core.keeps_records(false, profile));
        let key = model.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        assert!(key.private);
        core.store(true).set_site_zoom(profile, "a.test", Some(1.5)).unwrap();
        other.reload_spaces(&core);
        assert_eq!(other.spaces.len(), spaces, "another window never lists this burner");
        let private = other.private_space(&core).unwrap();
        assert_ne!(Some(other.spaces[private].space.id), model.burner, "nor takes it for the private space");
        assert_eq!(model.private_space(&core).map(|ix| model.spaces[ix].space.profile_id == profile), Some(false));
        assert!(!model.can_delete_space(ix), "it burns instead");
        core.open_profile(true, profile, || std::rc::Rc::new(|_| {})).unwrap();
        assert_eq!(model.burner_tabs(&core), vec![key]);
        assert_eq!(model.burn(&core), Some(profile));
        assert!(model.burner.is_none() && !model.burner_shown() && model.current_space().is_none());
        assert!(core.store(true).spaces(profile).unwrap().is_empty() && core.store(true).tab(key.id).is_err());
        assert!(!core.profiles.borrow().contains_key(&(true, profile)) && core.store(true).site_zooms(profile).unwrap().is_empty());
        assert!(!core.keeps_records(true, profile), "a late download of the burned profile is still not kept");
        assert!(core.store(true).create_profile("Next", "u", true).unwrap().id != profile, "nor is its id reused");
        assert!(core.disk.history(core.disk.profiles().unwrap()[0].id, 10).unwrap().is_empty());
        assert_eq!(model.burn(&core), None);
    }

    #[test]
    fn a_closed_private_space_leaves_nothing_and_the_next_starts_anew() {
        let (_dir, core, mut model) = opened();
        assert_eq!(model.private_to_close(), None);
        let ix = model.private_space(&core).unwrap();
        assert_eq!(model.private_to_close(), Some(ix), "also from another space");
        model.switch_space(&core, ix).unwrap();
        let profile = model.current_space().unwrap().space.profile_id;
        let key = model.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        let store = core.store(true);
        store.create_space(profile, "Second", "").unwrap();
        store.add_history_bulk(profile, [("https://a.test/", "A", 1)]).unwrap();
        store.set_site_zoom(profile, "a.test", Some(1.5)).unwrap();
        core.open_profile(true, profile, || std::rc::Rc::new(|_| {})).unwrap();
        model.close_private(&core, profile);
        assert!(model.current_space().is_none() && model.private_to_close().is_none());
        assert!(store.spaces(profile).unwrap().is_empty() && store.tab(key.id).is_err());
        assert!(store.history(profile, 10).unwrap().is_empty() && store.site_zooms(profile).unwrap().is_empty());
        assert!(!core.profiles.borrow().contains_key(&(true, profile)));
        assert!(!core.keeps_records(true, profile), "a late download of it is not kept");
        let next = model.private_space(&core).unwrap();
        assert!(model.spaces[next].space.profile_id != profile && store.history(model.spaces[next].space.profile_id, 10).unwrap().is_empty());
    }

    #[test]
    fn the_way_back_is_the_space_left_while_it_is_listed() {
        let (_dir, core, mut model) = opened();
        let profile = core.disk.profiles().unwrap()[0].id;
        let second = core.disk.create_space(profile, "Second", "").unwrap().id;
        model.reload_spaces(&core);
        let first = model.way_back(None);
        assert!(!model.spaces[first].private);
        let private = model.private_space(&core).unwrap();
        let ix = model.way_back(Some((false, second)));
        assert_eq!(model.spaces[ix].space.id, second);
        assert_eq!(model.way_back(Some((true, model.spaces[private].space.id))), private);
        let burner = model.open_burner(&core).unwrap();
        assert_eq!(model.way_back(Some((true, model.spaces[burner].space.id))), first, "never back into the burner");
        core.disk.delete_space(second).unwrap();
        model.reload_spaces(&core);
        assert_eq!(model.way_back(Some((false, second))), first, "a space gone since falls back to the first");
    }

    #[test]
    fn the_way_back_finds_a_space_on_disk_that_shares_the_burners_id() {
        let (_dir, core, mut model) = opened();
        let profile = core.disk.profiles().unwrap()[0].id;
        model.private_space(&core).unwrap();
        let burner = model.open_burner(&core).unwrap();
        let id = model.spaces[burner].space.id;
        assert_ne!(model.spaces[model.way_back(None)].space.id, id, "the fallback is another space");
        while core.disk.spaces(profile).unwrap().iter().all(|s| s.id < id) {
            core.disk.create_space(profile, "More", "").unwrap();
        }
        model.reload_spaces(&core);
        let ix = model.way_back(Some((false, id)));
        assert!(!model.spaces[ix].private);
        assert_eq!(model.spaces[ix].space.id, id);
    }

    #[test]
    fn closing_the_private_space_goes_back_to_the_space_on_disk_left_last() {
        let (_dir, core, mut model) = opened();
        let profile = core.disk.profiles().unwrap()[0].id;
        let second = core.disk.create_space(profile, "Second", "").unwrap().id;
        model.reload_spaces(&core);
        let first = model.way_back(None);
        assert_eq!(model.way_back_from_private(), first, "the space it opened on");
        let ix = model.spaces.iter().position(|s| s.space.id == second).unwrap();
        model.switch_space(&core, ix).unwrap();
        let private = model.private_space(&core).unwrap();
        model.switch_space(&core, private).unwrap();
        assert_eq!(model.spaces[model.way_back_from_private()].space.id, second);
        core.disk.delete_space(second).unwrap();
        model.reload_spaces(&core);
        assert_eq!(model.way_back_from_private(), first, "a space gone since falls back to the first");
    }

    #[test]
    fn a_tab_goes_to_the_space_used_last_before_this_one_and_comes_back_to_its_place() {
        let (_dir, core, mut model) = opened();
        let profile = core.disk.profiles().unwrap()[0].id;
        let home = model.spaces[0].space.id;
        let folder = core.disk.create_folder(home, None, "Trips").unwrap().id;
        let tab = |space, kind, folder, name: &str| core.disk.create_tab(space, kind, folder, &format!("https://{name}.test/"), name).unwrap().id;
        let (held, after) = (tab(home, TabKind::Pinned, Some(folder), "a"), tab(home, TabKind::Pinned, Some(folder), "b"));
        let key = TabKey { private: false, id: held };
        model.reload_space(&core);
        assert_eq!(model.last_target(&core, key), None, "there is no other space");
        let [second, third] = ["Second", "Third"].map(|name| core.disk.create_space(profile, name, "").unwrap().id);
        let theirs = core.disk.create_profile("O", "uuid-o", false).unwrap().id;
        let theirs = core.disk.create_space(theirs, "Theirs", "").unwrap().id;
        core.disk.touch_tab(tab(third, TabKind::Ephemeral, None, "c"), 5).unwrap();
        model.reload_spaces(&core);
        let ix = |model: &Model, id| model.spaces.iter().position(|s| !s.private && s.space.id == id).unwrap();
        let last = |model: &Model| model.last_target(&core, key).map(|ix| model.spaces[ix].space.id);
        assert_eq!(last(&model), Some(third), "before any switch the one whose tab was used last");
        for space in [second, theirs, home] {
            let ix = ix(&model, space);
            model.switch_space(&core, ix).unwrap();
        }
        assert_eq!(last(&model), Some(second), "not another profile's");
        core.disk.set_space_hidden(second, true).unwrap();
        model.reload_spaces(&core);
        assert_eq!(last(&model), Some(third), "a hidden space is not named");
        core.disk.set_space_hidden(second, false).unwrap();
        model.reload_spaces(&core);

        let to = ix(&model, second);
        let away = crate::undo::Away::of(&model, key, to).unwrap();
        assert!(model.move_to_space(&core, key, to, "https://a.test/"));
        model.reload_space(&core);
        assert!(away.revert(&mut model, &core));
        assert_eq!(model.tabs.iter().filter(|t| t.folder_id == Some(folder)).map(|t| t.id).collect::<Vec<_>>(), [held, after]);
        assert!(!away.revert(&mut model, &core), "it is back already");
        assert!(model.move_to_space(&core, key, to, "https://a.test/"));
        core.disk.delete_tab(held).unwrap();
        assert!(!away.revert(&mut model, &core), "closed since");

        let private = model.private_space(&core).unwrap();
        model.switch_space(&core, private).unwrap();
        core.store(true).create_space(model.spaces[private].space.profile_id, "Other", "").unwrap();
        let private = TabKey {
            private: true,
            id: core.store(true).create_tab(model.spaces[private].space.id, TabKind::Ephemeral, None, "https://p.test/", "").unwrap().id,
        };
        model.reload_spaces(&core);
        model.reload_space(&core);
        assert_eq!((model.move_targets(&core, private).len(), model.last_target(&core, private)), (1, None));
    }

    #[test]
    fn an_agent_window_is_kept_to_a_throwaway_space_and_burns_without_a_trace() {
        let (_dir, core, mut model) = opened();
        let mut other = Model::new(6);
        other.reload_spaces(&core);
        let spaces = other.spaces.len();
        let ix = model.open_agent(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        assert_eq!(model.spaces.len(), 1, "the window shows only the agent's space");
        let profile = model.current_space().unwrap().space.profile_id;
        assert_eq!(model.agent_profile, Some(profile));
        assert!(model.agent_throwaway());
        assert_eq!(core.store(true).profile(profile).unwrap().shield_level, ShieldLevel::Strict);
        assert!(!core.keeps_records(true, profile));
        let a = model.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        let b = model.new_tab(&core, "https://b.test/", None, TabPlacement::Side).unwrap();
        assert!(a.private && b.private && a != b, "an agent window holds several tabs");
        model.reload_space(&core);
        assert!(model.tab(a).is_some());
        assert_eq!(model.tear_off_label(a, true), None, "no tab leaves the agent's window");
        assert!(model.shield_fixed(true, profile) && !model.shield_fixed(false, profile), "its level stays Strict");
        other.reload_spaces(&core);
        assert_eq!(other.spaces.len(), spaces, "another window never lists it");
        assert_eq!(model.burn_agent(&core), Some(profile));
        assert!(model.confined.is_none() && model.agent_profile.is_none());
        assert!(core.store(true).tab(a.id).is_err() && core.store(true).spaces(profile).unwrap().is_empty());
        assert_eq!(model.burn_agent(&core), None);
    }

    #[test]
    fn an_agent_window_in_the_users_profile_keeps_the_profile_and_drops_its_space() {
        let (_dir, core, mut model) = opened();
        let profile = model.current_space().unwrap().space.profile_id;
        let spaces = core.store(false).spaces(profile).unwrap().len();
        let mut agent = Model::new(6);
        let ix = agent.open_agent_in(&core, profile).unwrap();
        agent.switch_space(&core, ix).unwrap();
        assert_eq!(agent.spaces.len(), 1, "the window shows only the agent's space");
        let space = agent.current_space().unwrap().space.id;
        assert_eq!(agent.current_space().unwrap().space.profile_id, profile, "the agent uses the user's profile");
        assert!(!agent.shield_fixed(false, profile), "the profile keeps the level the user set");
        let a = agent.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        assert!(!a.private);
        assert_eq!(agent.tear_off_label(a, true), None, "no tab leaves the agent's window");
        model.reload_spaces(&core);
        assert!(model.spaces.iter().all(|s| s.space.id != space), "another window never lists it");
        let mut reset = Model::new(6);
        let ix = reset.open_agent_in(&core, profile).unwrap();
        reset.switch_space(&core, ix).unwrap();
        reset.confined = None;
        let (mut private, _) = throwaway(&core, "Other", false).unwrap();
        while private.id < profile {
            private = throwaway(&core, "Other", false).unwrap().0;
        }
        assert_eq!(private.id, profile, "a private profile shares the user profile's id");
        assert!(!reset.agent_throwaway(), "the user's profile is never the throwaway one");
        assert_eq!(reset.burn_agent(&core), None, "a window whose space went with a profile reset still never burns");
        assert_eq!(core.store(true).spaces(private.id).unwrap().len(), 1, "no private profile is touched");
        assert_eq!(agent.burn_agent(&core), None, "the user's profile is never burned");
        agent.release_confined(&core);
        assert!(core.store(false).tab(a.id).is_err() && core.store(false).temporary_space(space).is_err());
        assert_eq!(core.store(false).spaces(profile).unwrap().len(), spaces);
        assert!(core.store(false).profile(profile).is_ok());
    }

    #[test]
    fn a_private_space_writes_only_to_the_private_store() {
        let (_dir, core, mut model) = opened();
        let ix = model.private_space(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        let disk_tabs =
            |core: &TestCore| core.disk.spaces(core.disk.profiles().unwrap()[0].id).unwrap().iter().map(|s| core.disk.tabs(s.id).unwrap().len()).sum::<usize>();
        let key = model.new_tab(&core, "https://a.test/", None, TabPlacement::Side).unwrap();
        assert!(key.private);
        let folder = model.new_folder(&core, None).unwrap();
        let group = model.new_group(&core, Some(key)).unwrap();
        model.touch(&core, key, 7);
        let space = model.current_space().unwrap().space.id;
        let private = core.store(true);
        assert_eq!(private.tab(key.id).unwrap().last_active, 7);
        assert_eq!((private.folders(space).unwrap()[0].id, private.groups(space).unwrap()[0].id), (folder.id, group.id));
        assert_eq!(disk_tabs(&core), 0);
        assert!(core.disk.groups(space).unwrap().is_empty() && core.disk.folders(space).unwrap().is_empty());
    }

    #[test]
    fn new_tab_keeps_a_blank_current_tab_unless_pinned_or_split() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = |kind, url| TabKey { private: false, id: core.disk.create_tab(s, kind, None, url, "").unwrap().id };
        let (blank, pinned, beside) = (tab(TabKind::Ephemeral, ""), tab(TabKind::Pinned, ""), tab(TabKind::Ephemeral, ""));
        let opened = tab(TabKind::Ephemeral, "https://slow.test/");
        model.reload_space(&core);
        let mut splits = crate::split::Splits::default();
        assert_eq!(model.new_tab_reuses("", None, &splits), None, "no current tab");
        model.active = Some(blank);
        assert_eq!(model.new_tab_reuses("", None, &splits), Some(blank));
        assert_eq!(model.new_tab_reuses("about:blank", Some("about:blank"), &splits), Some(blank));
        assert_eq!(model.new_tab_reuses("https://a.test/", None, &splits), None, "a page");
        assert_eq!(model.new_tab_reuses("about:blank", Some("https://slow.test/"), &splits), None, "a first load under way");
        model.active = Some(opened);
        assert_eq!(model.new_tab_reuses("about:blank", None, &splits), None, "a tab opened at an address its view has not committed yet");
        model.active = Some(pinned);
        assert_eq!(model.new_tab_reuses("", None, &splits), None);
        assert!(splits.join(blank, beside));
        model.active = Some(blank);
        assert_eq!(model.new_tab_reuses("", None, &splits), None);
        model.active = Some(TabKey { private: true, id: blank.id });
        assert_eq!(model.new_tab_reuses("", None, &splits), None, "a tab of another space is not the current one");
    }
}
