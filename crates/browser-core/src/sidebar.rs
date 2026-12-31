// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::ops::Range;
use std::time::{Duration, Instant};

use shield::ShieldLevel;
use store::{Folder, Id, Store, Tab, TabKind};

use crate::closed::ClosedGroup;
use crate::split::Splits;
use crate::tabs::{Model, SpaceRef, TabKey, folder_tree};
use crate::toast::Tone;
use crate::{Core, WebsiteData};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Tab(TabKey),
    Split(Vec<TabKey>),
    Folder(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub kind: RowKind,
    pub depth: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sidebar {
    pub tiles: Vec<TabKey>,
    pub pinned: Vec<Vec<Row>>,
    pub top: Option<(Id, Vec<Row>)>,
    pub groups: Vec<(Id, Vec<Row>)>,
    pub loose: Vec<Row>,
}

fn sorted(model: &Model, keep: impl Fn(&Tab) -> bool) -> Vec<&Tab> {
    let mut tabs: Vec<&Tab> = model.tabs.iter().filter(|t| keep(t)).collect();
    tabs.sort_by_key(|t| t.position);
    tabs
}

fn tab_rows(model: &Model, splits: &Splits<TabKey>, tabs: &[&Tab], depth: usize) -> Vec<Row> {
    let keys: Vec<TabKey> = tabs.iter().map(|t| model.key(t)).collect();
    keys.iter()
        .filter_map(|key| {
            let kind = match splits.entry(*key, &keys)?.as_slice() {
                [one] => RowKind::Tab(*one),
                panes => RowKind::Split(panes.to_vec()),
            };
            Some(Row { kind, depth })
        })
        .collect()
}

fn folder_rows(model: &Model, splits: &Splits<TabKey>, folder: &Folder, depth: usize, open_all: bool, rows: &mut Vec<Row>) {
    rows.push(Row { kind: RowKind::Folder(folder.id), depth });
    if !open_all && !model.expanded.contains(&folder.id) {
        let tree = folder_tree(&model.folders, folder.id);
        let active = sorted(model, |t| t.folder_id.is_some_and(|f| tree.contains(&f)) && model.active == Some(model.key(t)));
        rows.extend(tab_rows(model, splits, &active, depth + 1));
        return;
    }
    let tabs = sorted(model, |t| t.kind == TabKind::Pinned && t.folder_id == Some(folder.id));
    rows.extend(tab_rows(model, splits, &tabs, depth + 1));
    for child in children(model, Some(folder.id)) {
        folder_rows(model, splits, child, depth + 1, open_all, rows);
    }
}

fn children(model: &Model, parent: Option<Id>) -> Vec<&Folder> {
    let mut folders: Vec<&Folder> = model.folders.iter().filter(|f| f.parent_id == parent).collect();
    folders.sort_by_key(|f| f.position);
    folders
}

pub fn sidebar(model: &Model, splits: &Splits<TabKey>) -> Sidebar {
    rows(model, splits, false)
}

/// `open_all` lists every folder's and group's tabs as if none were collapsed.
fn rows(model: &Model, splits: &Splits<TabKey>, open_all: bool) -> Sidebar {
    let tiles = sorted(model, |t| t.kind == TabKind::Tile).into_iter().map(|t| model.key(t)).collect();
    let mut pinned: Vec<Vec<Row>> =
        tab_rows(model, splits, &sorted(model, |t| t.kind == TabKind::Pinned && t.folder_id.is_none()), 0).into_iter().map(|r| vec![r]).collect();
    for folder in children(model, None) {
        let mut block = Vec::new();
        folder_rows(model, splits, folder, 0, open_all, &mut block);
        pinned.push(block);
    }
    let mut groups: Vec<(Id, Vec<Row>)> = model
        .groups
        .iter()
        .map(|g| {
            let tabs =
                sorted(model, |t| t.kind == TabKind::Ephemeral && t.group_id == Some(g.id) && (open_all || !g.collapsed || model.active == Some(model.key(t))));
            (g.id, tab_rows(model, splits, &tabs, 0))
        })
        .collect();
    let top = groups.iter().position(|(id, _)| Some(*id) == model.top_group()).map(|ix| groups.remove(ix));
    let loose = tab_rows(model, splits, &sorted(model, |t| t.kind == TabKind::Ephemeral && t.group_id.is_none()), 0);
    Sidebar { tiles, pinned, top, groups, loose }
}

/// The tab strip of a window with tabs on top (`layout::TabPlacement::Top`): the pinned tabs as
/// icons, then the other tabs, in the sidebar's order, also those of collapsed folders and groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    /// The favourites, then the pinned tabs.
    pub pinned: Vec<TabKey>,
    pub favourites: usize,
    pub tabs: Vec<TabKey>,
}

pub fn strip(model: &Model) -> Strip {
    let bar = rows(model, &Splits::default(), true);
    let keys = |rows: &[Row]| -> Vec<TabKey> {
        rows.iter()
            .flat_map(|r| match &r.kind {
                RowKind::Tab(key) => vec![*key],
                RowKind::Split(keys) => keys.clone(),
                RowKind::Folder(_) => Vec::new(),
            })
            .collect()
    };
    let pinned = bar.tiles.iter().copied().chain(bar.pinned.iter().flat_map(|block| keys(block))).collect();
    let tabs = bar.top.iter().chain(&bar.groups).flat_map(|(_, rows)| keys(rows)).chain(keys(&bar.loose)).collect();
    Strip { pinned, favourites: bar.tiles.len(), tabs }
}

/// Every tab in the strip's order, the desktop tab deck's cards.
pub fn deck(model: &Model) -> Vec<TabKey> {
    let strip = strip(model);
    strip.pinned.into_iter().chain(strip.tabs).filter(|k| model.tab(*k).is_some()).collect()
}

/// The most pinned tabs the start page shows under its card.
pub const START_PINS: usize = 6;

impl Strip {
    /// The pinned tabs the start page shows: the first `START_PINS` in the sidebar's order.
    pub fn start_pins(&self) -> &[TabKey] {
        &self.pinned[..self.pinned.len().min(START_PINS)]
    }
}

pub fn start_pins(model: &Model) -> Vec<TabKey> {
    strip(model).start_pins().to_vec()
}

/// `start_pins` for a start page with room for one short row: the favourites, or without any the pinned tabs.
pub fn start_favourites(model: &Model) -> Vec<TabKey> {
    let strip = strip(model);
    let pins = strip.start_pins();
    pins[..if strip.favourites > 0 { strip.favourites.min(pins.len()) } else { pins.len() }].to_vec()
}

/// `start_pins` for a start page that scrolls: every favourite, and pinned tabs up to `START_PINS`.
pub fn all_start_favourites(model: &Model) -> Vec<TabKey> {
    let mut strip = strip(model);
    strip.pinned.truncate(strip.favourites.max(START_PINS));
    strip.pinned
}

pub fn space_empty(model: &Model) -> bool {
    model.tabs.is_empty() && model.folders.is_empty()
}

pub fn cleanable(model: &Model) -> bool {
    !model.burner_shown() && crate::cleanup::cleanable(&model.tabs)
}

pub const ORGANIZE: &str = "Organize Tabs";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Organize {
    NewGroup,
    NewFolder,
    CleanUp,
    GroupWithAssistant,
    TidyTitles,
}

/// `tidy` is `tidy_offered`.
pub fn organize(cleanable: bool, assistant: bool, tidy: bool) -> Vec<(&'static str, Organize)> {
    let mut items = vec![("New Tab Group", Organize::NewGroup), ("New Folder", Organize::NewFolder)];
    if cleanable {
        items.push(("Clean Up", Organize::CleanUp));
        if assistant {
            items.push(("Group with Assistant", Organize::GroupWithAssistant));
        }
    }
    if tidy {
        items.push((crate::ai_features::AiFeature::TidyTitles.label(), Organize::TidyTitles));
    }
    items
}

/// Whether Tidy Tab Titles is offered: the assistant is, the profile switched it on and the
/// space has a pinned tab the user has not named.
pub fn tidy_offered<D: WebsiteData>(model: &Model, core: &Core<D>) -> bool {
    model.tabs.iter().any(|t| t.kind == TabKind::Pinned && t.custom_title.is_empty())
        && model.assistant_offered(core, None)
        && model.profile().is_some_and(|(_, profile)| crate::ai_features::AiFeature::TidyTitles.on(&core.disk, profile))
}

fn takes(model: &Model, kind: TabKind) -> bool {
    !model.burner_shown() || kind == TabKind::Ephemeral
}

/// Whether `drop_tab` puts the tab among those of `kind`.
pub fn droppable(model: &Model, key: TabKey, kind: TabKind) -> bool {
    model.tab(key).is_some() && !model.foreign(key) && takes(model, kind)
}

pub fn move_tab<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey, kind: TabKind, folder: Option<Id>, index: usize) -> bool {
    if !takes(model, kind) {
        return false;
    }
    let moved = core.store(key.private).move_tab(key.id, kind, folder, index).is_ok();
    if moved {
        model.reload_space(core);
    }
    moved
}

pub fn toggle_pin<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey) -> bool {
    model.pin_toggle(key).is_some_and(|(kind, end)| move_tab(model, core, key, kind, None, end))
}

pub fn toggle_tile<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey) -> bool {
    model.tile_toggle(key).is_some_and(|(kind, end)| move_tab(model, core, key, kind, None, end))
}

pub fn new_folder<D: WebsiteData>(model: &mut Model, core: &Core<D>, parent: Option<Id>) -> Option<Id> {
    let folder = model.new_folder(core, parent)?;
    model.reload_space(core);
    Some(folder.id)
}

/// Puts a folder, with all in it, at `index` among the folders of `parent`; true when it moved.
pub fn move_folder<D: WebsiteData>(model: &mut Model, core: &Core<D>, id: Id, parent: Option<Id>, index: usize) -> bool {
    let moved = core.store(model.private()).move_folder_to(id, parent, index).is_ok();
    if moved {
        model.expanded.extend(parent);
        model.reload_space(core);
    }
    moved
}

pub fn delete_folder<D: WebsiteData>(model: &mut Model, core: &Core<D>, id: Id) -> bool {
    let tree = folder_tree(&model.folders, id);
    let deleted = core.store(model.private()).delete_folder(id).is_ok();
    if deleted {
        model.expanded.retain(|f| !tree.contains(f));
        model.reload_space(core);
    }
    deleted
}

pub fn new_group<D: WebsiteData>(model: &mut Model, core: &Core<D>, tab: Option<TabKey>) -> Option<Id> {
    let group = model.new_group(core, tab)?;
    model.reload_space(core);
    Some(group.id)
}

pub fn set_group<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey, group: Option<Id>) -> bool {
    let set = model.tab(key).is_some_and(|t| t.kind == TabKind::Ephemeral) && core.store(key.private).set_tab_group(key.id, group).is_ok();
    if set {
        model.reload_space(core);
    }
    set
}

pub fn group_tabs(model: &Model, id: Id) -> Vec<TabKey> {
    model.tabs.iter().filter(|t| t.group_id == Some(id)).map(|t| model.key(t)).collect()
}

pub fn remove_group<D: WebsiteData>(model: &mut Model, core: &Core<D>, id: Id, keep_tabs: bool) -> bool {
    let private = model.private();
    let store = core.store(private);
    let removed = if keep_tabs { store.ungroup(id) } else { store.delete_group(id) }.is_ok();
    if removed {
        model.closed_tabs.forget_group(private, id);
        model.reload_space(core);
    }
    removed
}

pub fn closed_group(model: &Model, id: Id) -> Option<ClosedGroup> {
    model.groups.iter().find(|g| g.id == id).map(|g| ClosedGroup { name: g.name.clone(), color: g.color.clone(), icon: g.icon.clone() })
}

pub fn rename_tab<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey, typed: &str, page_title: &str) -> bool {
    if model.tab(key).is_none_or(|t| t.kind == TabKind::Tile) {
        return false;
    }
    let custom = crate::tabs::custom_title(&crate::text::bounded_title(typed), page_title);
    let saved = core.store(key.private).set_tab_custom_title(key.id, &custom).is_ok();
    if saved {
        model.reload_space(core);
    }
    saved
}

/// Whether Sleep Tab may put `key` to sleep: it is awake, not `on_screen` and in no split.
pub fn sleepable(model: &Model, splits: &Splits<TabKey>, key: TabKey, on_screen: bool) -> bool {
    !on_screen && !splits.contains(key) && model.lifecycle.live().any(|k| k == key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DropAt {
    pub kind: TabKind,
    pub folder: Option<Id>,
    pub group: Option<Id>,
    pub before: Option<TabKey>,
    /// Lands after `before` instead of in its place (a drop on the lower half of its row).
    pub below: bool,
}

impl DropAt {
    pub fn zone(kind: TabKind, folder: Option<Id>, group: Option<Id>) -> Self {
        DropAt { kind, folder, group, before: None, below: false }
    }

    pub fn before(model: &Model, key: TabKey) -> Option<Self> {
        model.tab(key).map(|t| DropAt { kind: t.kind, folder: t.folder_id, group: t.group_id, before: Some(key), below: false })
    }
}

/// What a dragged tab or folder snaps into, felt as one tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    Favorites,
    Folder(Id),
    Group(Id),
    Split,
}

impl Snap {
    /// What a tab let go at `at` is in; the bare rows of a list are nothing to snap into.
    pub fn of(at: &DropAt) -> Option<Snap> {
        let holder = at.group.map(Snap::Group).or(at.folder.map(Snap::Folder));
        holder.or((at.kind == TabKind::Tile).then_some(Snap::Favorites))
    }

    /// Whether a drag that was over `before` and is over `now` taps: on the way in, not for the rows
    /// it passes inside.
    pub fn taps(before: Option<Snap>, now: Option<Snap>) -> bool {
        now.is_some() && now != before
    }
}

pub fn drop_tab<D: WebsiteData>(model: &mut Model, core: &Core<D>, dragged: TabKey, at: DropAt) -> Option<Vec<Tab>> {
    let before = at.before.and_then(|k| model.tab(k).filter(|_| k.private == dragged.private && !model.foreign(k)));
    if at.before.is_some() && before.is_none() {
        return None;
    }
    let index = before.map_or_else(|| model.zone_len(at.kind, at.folder), |t| model.drop_index(dragged, t, at.below));
    place(model, core, dragged, at, index)
}

pub fn land_on<D: WebsiteData>(model: &mut Model, core: &Core<D>, dragged: TabKey, target: TabKey) -> Option<Vec<Tab>> {
    let at = DropAt::before(model, target).filter(|_| target.private == dragged.private && !model.foreign(target))?;
    let index = model.tab(target).map(|t| model.zone_index(t))?;
    place(model, core, dragged, at, index)
}

fn place<D: WebsiteData>(model: &mut Model, core: &Core<D>, dragged: TabKey, at: DropAt, index: usize) -> Option<Vec<Tab>> {
    if at.before == Some(dragged) || !droppable(model, dragged, at.kind) {
        return None;
    }
    let group = (at.kind == TabKind::Ephemeral).then_some(at.group);
    let from = crate::undo::Move::of(model, dragged);
    core.store(dragged.private).move_tab_to(dragged.id, at.kind, at.folder, index, group).ok()?;
    if let Some(from) = from {
        model.undo.push(crate::undo::Step::Moved(from), dragged.private);
    }
    let old = model.reload_space(core);
    model.expanded.extend(at.folder);
    Some(old)
}

pub fn slides_under(sidebar: &Sidebar, closed: TabKey) -> Option<TabKey> {
    let lists = sidebar.top.iter().chain(&sidebar.groups).map(|(_, rows)| rows).chain([&sidebar.loose]);
    lists.into_iter().find_map(|rows| {
        let at = rows.iter().position(|r| r.kind == RowKind::Tab(closed))?;
        match rows.get(at + 1).map(|r| &r.kind) {
            Some(RowKind::Tab(next)) => Some(Some(*next)),
            _ => Some(None),
        }
    })?
}

pub fn saved_share(transfers: impl IntoIterator<Item = (u64, Option<u64>)>) -> Option<f32> {
    let (done, total) = transfers.into_iter().filter_map(|(done, total)| Some((done, total?))).fold((0, 0), |(d, s), (done, total)| (d + done, s + total));
    (total > 0).then(|| (done as f64 / total as f64) as f32)
}

pub struct CleanUp {
    pub text: String,
    pub tone: Tone,
    pub undo: Option<(bool, crate::cleanup::Undo)>,
}

/// `archived` is how many unused tabs the shell archived first (`Model::archive_unused`).
pub fn clean_up<D: WebsiteData>(model: &mut Model, core: &Core<D>, archived: usize, url: impl Fn(&Tab) -> String) -> Option<CleanUp> {
    let (private, space_id) = model.current_space().filter(|_| !model.burner_shown()).map(|s| (s.private, s.space.id))?;
    let store = core.store(private);
    let (Ok(tabs), Ok(groups)) = (store.tabs(space_id), store.groups(space_id)) else {
        return Some(CleanUp { text: "Could not sort the tabs".to_owned(), tone: Tone::Warning, undo: None });
    };
    let sort = crate::cleanup::plan(&tabs, &groups, url);
    let archiving = crate::closed::archive_after(&core.disk).is_some();
    Some(apply_sort(model, core, (private, space_id), &sort, (archived, archiving)))
}

fn apply_sort<D: WebsiteData>(
    model: &mut Model,
    core: &Core<D>,
    (private, space_id): (bool, Id),
    sort: &crate::cleanup::Sort,
    (archived, archiving): (usize, bool),
) -> CleanUp {
    let store = core.store(private);
    let applied = if sort.changed { crate::cleanup::apply(store, space_id, sort).map(Some) } else { Ok(None) };
    let text = sort.summary(applied.is_ok(), archived, archiving);
    let tone = if applied.is_ok() { Tone::Info } else { Tone::Warning };
    if sort.changed {
        model.reload_space(core);
    }
    let undo = applied.ok().flatten();
    if let Some(undo) = &undo {
        model.undo.push(crate::undo::Step::CleanUp(undo.clone()), private);
    }
    CleanUp { text, tone, undo: undo.map(|undo| (private, undo)) }
}

/// Clean Up's assistant request for the current space's loose tabs, only where the palette would
/// offer Ask; `page` gives each tab's address and effective Shield level. The space comes back for
/// `group_as_proposed`.
pub fn assistant_grouping<D: WebsiteData>(
    model: &Model,
    core: &Core<D>,
    page: impl Fn(&Tab) -> (String, ShieldLevel),
) -> Option<((bool, Id), crate::cleanup::ai::Request)> {
    let (private, space_id) = model.current_space().map(|s| (s.private, s.space.id))?;
    let origin = model.assistant_origin(core, None).filter(|_| model.assistant_offered(core, None))?;
    let tabs = core.store(private).tabs(space_id).ok()?;
    Some(((private, space_id), crate::cleanup::ai::request(origin, &tabs, page)?))
}

/// Whether a grouping asked for in `space` may still be shown and applied: that space is still the
/// current one and the assistant is still allowed there with its profile's AI on.
pub fn grouping_here<D: WebsiteData>(model: &Model, core: &Core<D>, space: (bool, Id)) -> bool {
    model.current_space().map(|s| (s.private, s.space.id)) == Some(space) && model.assistant_offered(core, None)
}

/// Tidy Tab Titles' request for the current space's pinned tabs, only where `tidy_offered`; the
/// space comes back for `retitle_as_proposed`.
pub fn assistant_titles<D: WebsiteData>(
    model: &Model,
    core: &Core<D>,
    page: impl Fn(&Tab) -> (String, ShieldLevel),
) -> Option<((bool, Id), crate::cleanup::ai::Request)> {
    let (private, space_id) = model.current_space().map(|s| (s.private, s.space.id)).filter(|_| tidy_offered(model, core))?;
    let origin = model.assistant_origin(core, None)?;
    let tabs = core.store(private).tabs(space_id).ok()?;
    Some(((private, space_id), crate::cleanup::ai::titles_request(origin, &tabs, page)?))
}

/// Gives the pinned tabs of `space` the titles the assistant proposed and the user accepted, as
/// one step Undo takes back.
pub fn retitle_as_proposed<D: WebsiteData>(model: &mut Model, core: &Core<D>, space: (bool, Id), renames: &[(Id, String)]) -> CleanUp {
    if !tidy_offered(model, core) {
        return CleanUp { text: "Nothing to rename".to_owned(), tone: Tone::Info, undo: None };
    }
    let Ok((renamed, undo)) = crate::cleanup::retitle(core.store(space.0), space.1, renames) else {
        return CleanUp { text: "Could not rename the tabs".to_owned(), tone: Tone::Warning, undo: None };
    };
    model.reload_space(core);
    if renamed == 0 {
        return CleanUp { text: "The titles are already short".to_owned(), tone: Tone::Info, undo: None };
    }
    model.undo.push(crate::undo::Step::CleanUp(undo.clone()), space.0);
    let text = if renamed == 1 { "Renamed 1 tab".to_owned() } else { format!("Renamed {renamed} tabs") };
    CleanUp { text, tone: Tone::Info, undo: Some((space.0, undo)) }
}

/// The titles a proposal gives, as the confirmation lists them: old title, new title.
pub fn retitle_preview(tabs: &[Tab], renames: &[(Id, String)]) -> Vec<(String, String)> {
    renames
        .iter()
        .filter_map(|(id, title)| {
            let tab = tabs.iter().find(|t| t.id == *id && t.kind == TabKind::Pinned && t.custom_title.is_empty())?;
            (!crate::tabs::custom_title(title, &tab.title).is_empty())
                .then(|| (crate::command::display_title(&tab.custom_title, &tab.title, &tab.url), title.clone()))
        })
        .collect()
}

/// Files the tabs of `space` the assistant grouped, of those it was `sent`, as an undoable Clean Up.
pub fn group_as_proposed<D: WebsiteData>(model: &mut Model, core: &Core<D>, space: (bool, Id), sent: &HashSet<Id>, proposal: &[(String, Vec<Id>)]) -> CleanUp {
    let store = core.store(space.0);
    let (Ok(tabs), Ok(groups)) = (store.tabs(space.1), store.groups(space.1)) else {
        return CleanUp { text: "Could not sort the tabs".to_owned(), tone: Tone::Warning, undo: None };
    };
    apply_sort(model, core, space, &crate::cleanup::ai::sort_from(&tabs, &groups, sent, proposal), (0, false))
}

pub fn undo_sort<D: WebsiteData>(model: &mut Model, core: &Core<D>, (private, undo): &(bool, crate::cleanup::Undo)) -> bool {
    let done = match crate::cleanup::undo(core.store(*private), undo) {
        Ok(dropped) => {
            dropped.iter().for_each(|id| model.closed_tabs.forget_group(*private, *id));
            true
        }
        Err(_) => false,
    };
    model.reload_space(core);
    done
}

pub fn tabs_below(model: &Model, key: TabKey) -> Vec<TabKey> {
    model.tabs_below(key)
}

pub fn other_unpinned(model: &Model, key: TabKey) -> Vec<TabKey> {
    model.ephemeral_keys().into_iter().filter(|k| *k != key).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
}

const SWIPE_THRESHOLD: f32 = 60.;
/// A pause in wheel events that ends one gesture and lets the next start.
pub const SWIPE_GAP: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Swipe {
    dx: f32,
    dy: f32,
    armed: bool,
    last: Option<Instant>,
    natural: bool,
}

impl Swipe {
    pub fn natural(natural: bool) -> Self {
        Swipe { natural, ..Swipe::default() }
    }

    fn restart(&mut self) {
        *self = Swipe { armed: true, ..Swipe::natural(self.natural) };
    }

    pub fn feed(&mut self, dx: f32, dy: f32, at: Instant) -> Option<Step> {
        if self.last.is_none_or(|last| at.saturating_duration_since(last) > SWIPE_GAP) {
            self.restart();
        }
        self.last = Some(at);
        self.moved(dx, dy)
    }

    pub fn touch(&mut self, phase: Phase, dx: f32, dy: f32) -> Option<Step> {
        match phase {
            Phase::Started => self.restart(),
            Phase::Ended => self.armed = false,
            Phase::Moved => return self.moved(dx, dy),
        }
        None
    }

    fn moved(&mut self, dx: f32, dy: f32) -> Option<Step> {
        if !self.armed {
            return None;
        }
        (self.dx, self.dy) = (self.dx + dx, self.dy + dy);
        if self.dy.abs() > SWIPE_THRESHOLD {
            self.armed = false;
        }
        if !self.armed || self.dx.abs() < SWIPE_THRESHOLD || self.dx.abs() < 2. * self.dy.abs() {
            return None;
        }
        self.armed = false;
        Some(if (self.dx > 0.) != self.natural { Step::Next } else { Step::Previous })
    }
}

/// Past this share of the sidebar's width, or flung faster than `FLING` points a step, a released
/// drag switches space; `ENGAGE` points of mostly horizontal travel start the drag.
const COMMIT: f32 = 0.35;
const FLING: f32 = 12.;
const ENGAGE: f32 = 10.;
/// How far up or down the fingers may stray before a drag that is not sideways yet is a scroll.
const STRAY: f32 = 3.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    /// Where the fingers have moved the list, positive to the right.
    Follow(f32),
    Release(Option<Step>),
}

/// Tracks a two-finger swipe that the sidebar's list follows until the fingers lift.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pan {
    dx: f32,
    dy: f32,
    speed: f32,
    armed: bool,
    engaged: bool,
    inverted: bool,
}

impl Pan {
    pub fn new(natural: bool) -> Self {
        Pan { inverted: !natural, ..Pan::default() }
    }

    pub fn feed(&mut self, phase: Phase, dx: f32, dy: f32, width: f32) -> Option<Drag> {
        match phase {
            Phase::Started => {
                *self = Pan { armed: true, ..Pan::new(!self.inverted) };
                None
            }
            Phase::Ended => {
                let release = self.engaged.then(|| Drag::Release(release(self.dx, self.speed, width)));
                *self = Pan::new(!self.inverted);
                release
            }
            Phase::Moved if self.armed => {
                let x = if self.inverted { -dx } else { dx };
                self.dx += x;
                self.dy += dy;
                self.speed = x;
                if !self.engaged {
                    self.engaged = self.dx.abs() >= ENGAGE && self.dx.abs() >= 2. * self.dy.abs();
                    self.armed = self.engaged || self.dy.abs() < ENGAGE;
                }
                self.engaged.then_some(Drag::Follow(self.dx))
            }
            Phase::Moved => None,
        }
    }

    /// Whether the fingers may still be starting sideways, so that a list should not scroll yet.
    pub fn undecided(&self) -> bool {
        self.armed && !self.engaged && (self.dx.abs() > self.dy.abs() || self.dy.abs() < STRAY)
    }
}

/// A `Pan` fed by wheel events that carry no touch phases (NSH 0.11 on Linux): the first event
/// after a pause of `SWIPE_GAP` starts a gesture, and such a pause ends it (`paused`).
#[derive(Clone, Copy, Debug)]
pub struct WheelPan {
    pan: Pan,
    last: Option<Instant>,
}

impl WheelPan {
    pub fn new(natural: bool) -> Self {
        WheelPan { pan: Pan::new(natural), last: None }
    }

    pub fn feed(&mut self, dx: f32, dy: f32, at: Instant, width: f32) -> Option<Drag> {
        if self.last.is_none_or(|last| at.saturating_duration_since(last) > SWIPE_GAP) {
            self.pan.feed(Phase::Started, 0., 0., width);
        }
        self.last = Some(at);
        self.pan.feed(Phase::Moved, dx, dy, width)
    }

    /// Ends the gesture once the wheel has been still for `SWIPE_GAP`; `None` before then.
    pub fn paused(&mut self, at: Instant, width: f32) -> Option<Drag> {
        if self.last.is_none_or(|last| at.saturating_duration_since(last) < SWIPE_GAP) {
            return None;
        }
        self.last = None;
        self.pan.feed(Phase::Ended, 0., 0., width)
    }
}

/// Where a drag let go after `dx` points at `speed` points a step leads.
pub fn release(dx: f32, speed: f32, width: f32) -> Option<Step> {
    let commit = dx.abs() > COMMIT * width || (speed * dx > 0. && speed.abs() > FLING);
    commit.then_some(if dx < 0. { Step::Next } else { Step::Previous })
}

/// Where the list sits for a pull of `offset`: it never leaves its place towards a missing space.
pub fn follow(offset: f32, width: f32, neighbour: bool) -> f32 {
    if neighbour { offset.clamp(-width, width) } else { 0. }
}

/// Where the list of the space switched to starts its spring, `width` away on the side it comes
/// from. Only a switch that ends a swipe or interrupts its slide moves, picking up where the old
/// list stood (`shown`); a click or shortcut (`None`) switches at once, as does Reduce Motion.
pub fn slide_start(shown: Option<f32>, from: usize, to: usize, width: f32, reduce: bool) -> Option<f32> {
    let dir = if to > from { 1. } else { -1. };
    shown.filter(|_| from != to && !reduce).map(|shown| shown + dir * width)
}

pub fn neighbour_space(model: &Model, step: Step, allowed: impl Fn(&SpaceRef) -> bool) -> Option<usize> {
    let mut ix = model.space_ix;
    loop {
        ix = match step {
            Step::Next => ix.checked_add(1)?,
            Step::Previous => ix.checked_sub(1)?,
        };
        let space = model.spaces.get(ix)?;
        if model.space_shown(ix) && allowed(space) {
            return Some(ix);
        }
    }
}

/// How many dots the sidebar's bottom bar shows before the rest become "+N".
pub const SPACE_DOTS: usize = 5;

/// `SPACE_DOTS` where each dot is a full-size target, so the space name keeps its room.
pub const SPACE_DOTS_TARGETS: usize = 3;

/// The dots of the sidebar's bottom bar: `dots` are `model.spaces` indices in order, `current`
/// is where the current space sits among them, and `more` counts the spaces left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpaceDots {
    pub dots: Vec<usize>,
    pub current: Option<usize>,
    pub more: usize,
}

/// One dot per space the switcher lists and `allowed` lets this process show, at most `cap`, none
/// while there is only one; past the cap the current space takes the last dot.
pub fn space_dots(model: &Model, cap: usize, allowed: impl Fn(&SpaceRef) -> bool) -> SpaceDots {
    let shown: Vec<usize> = (0..model.spaces.len()).filter(|&ix| model.space_shown(ix) && allowed(&model.spaces[ix])).collect();
    dots_for(&shown, model.space_ix, cap)
}

fn dots_for(shown: &[usize], current: usize, cap: usize) -> SpaceDots {
    if shown.len() < 2 || cap == 0 {
        return SpaceDots::default();
    }
    let mut dots: Vec<usize> = shown.iter().copied().take(cap).collect();
    if !dots.contains(&current) && shown.contains(&current) {
        dots.pop();
        dots.push(current);
    }
    SpaceDots { current: dots.iter().position(|&ix| ix == current), more: shown.len() - dots.len(), dots }
}

/// What the dot of the space `name` says to a screen reader and in its tooltip.
pub fn space_dot_label(name: &str, current: bool) -> String {
    let name = crate::text::bounded_title(name);
    if current { format!("{name}, current space") } else { format!("Go to {name}") }
}

/// What the "+N" after the dots says to a screen reader and in its tooltip.
pub fn more_spaces_label(more: usize) -> String {
    format!("{more} more {}", if more == 1 { "space" } else { "spaces" })
}

/// How many of a profile's latest chats the sidebar lists.
pub const CHATS_SHOWN: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRow {
    pub id: Id,
    pub title: String,
    /// The time it last changed today, else its date.
    pub when: String,
}

/// The profile's latest chats, newest first.
pub fn chat_rows(store: &Store, profile: Id, now: i64) -> Vec<ChatRow> {
    let today = store.local_date(now).unwrap_or_default();
    let mut chats = store.chat_titles(profile).unwrap_or_default();
    chats.truncate(CHATS_SHOWN);
    chats
        .into_iter()
        .map(|c| {
            let date = store.local_date(c.updated).unwrap_or_default();
            let when = if date == today { store.local_clock(c.updated).unwrap_or_default() } else { short_date(&date) };
            ChatRow { id: c.id, title: c.title, when }
        })
        .collect()
}

/// The sidebar's chats, read again only when the profile, its chats, its settings or the minute
/// change, so a time from yesterday turns into its date soon after midnight.
#[derive(Default)]
pub struct ChatList {
    key: Option<((bool, Id), u64, u64, i64)>,
    rows: Option<Vec<ChatRow>>,
}

/// The profile whose chats the sidebar lists: the current one, while its AI is on and it is not
/// private. Listing titles sends nothing, so the profile's Shield level decides, not the page's.
pub fn chat_profile<D: WebsiteData>(model: &Model, core: &Core<D>) -> Option<Id> {
    let origin = model.assistant_origin(core, None).filter(|o| crate::assistant::allowed(*o))?;
    core.disk.profile(origin.profile).is_ok_and(|p| p.ai_enabled).then_some(origin.profile)
}

impl ChatList {
    /// `chat_profile`'s latest chats.
    pub fn rows<D: WebsiteData>(&mut self, model: &Model, core: &Core<D>, now: i64) -> Option<&[ChatRow]> {
        // Private profiles count their ids apart, so the store they live in is part of the key.
        let key = (model.profile()?, core.disk.chat_changes(), core.disk.settings_changes(), now / 60_000);
        if self.key != Some(key) {
            self.key = Some(key);
            self.rows = chat_profile(model, core).map(|p| chat_rows(&core.disk, p, now));
        }
        self.rows.as_deref()
    }
}

/// `YYYY-MM-DD` as `Mon D`, or as given when it is not such a date.
pub fn short_date(date: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = date.split('-').skip(1).map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(m @ 1..=12), Some(d)) => format!("{} {d}", MONTHS[m - 1]),
        _ => date.to_owned(),
    }
}

/// A collapsed group's first few page addresses and how many tabs it holds.
pub fn group_summary(model: &Model, group: Id) -> (Vec<String>, usize) {
    summary(model.tabs.iter().filter(|t| t.kind == TabKind::Ephemeral && t.group_id == Some(group)))
}

/// The same for a closed folder, whose `tree` (`tabs::folder_tree`) counts its subfolders' tabs too.
pub fn folder_summary(model: &Model, tree: &HashSet<Id>) -> (Vec<String>, usize) {
    summary(model.tabs.iter().filter(|t| t.folder_id.is_some_and(|f| tree.contains(&f))))
}

fn summary<'a>(tabs: impl Iterator<Item = &'a Tab>) -> (Vec<String>, usize) {
    let tabs: Vec<&Tab> = tabs.collect();
    (tabs.iter().take(3).map(|t| t.url.clone()).collect(), tabs.len())
}

#[derive(Debug, PartialEq)]
pub enum Span {
    Row(usize),
    Gap(f32),
}

/// Which of the rows `heights` tall and `gap` apart to build: those that reach into `near`,
/// measured from the first row's top, and those `keep` asks for. Each run of the others is one
/// gap as tall as they are together, so the list keeps its height.
pub fn spans(heights: &[f32], gap: f32, near: Range<f32>, keep: impl Fn(usize) -> bool) -> Vec<Span> {
    let mut out = Vec::new();
    let mut y = 0.;
    for (ix, &height) in heights.iter().enumerate() {
        if y + height > near.start && y < near.end || keep(ix) {
            out.push(Span::Row(ix));
        } else if let Some(Span::Gap(run)) = out.last_mut() {
            *run += gap + height;
        } else {
            out.push(Span::Gap(height));
        }
        y += height + gap;
    }
    out
}

/// Before the list's first layout, how far down from the top of the rows they are built.
const NEAR_FIRST_LAYOUT: f32 = 4000.;

/// The part of a list's rows worth building, measured from their top: the viewport, `height`
/// tall with its top `top` below theirs, and a viewport more on either side; before the list's
/// first layout (`height` 0), the rows near their top.
pub fn near(top: f32, height: f32) -> Range<f32> {
    if height > 0. { top - height..top + 2. * height } else { 0.0..NEAR_FIRST_LAYOUT }
}

/// Whether the rows built for a viewport whose top stood at `built` must be chosen again with it
/// at `top`: once it moved half its `height`, inside the viewport of rows `near` builds beyond it.
pub fn moved_far(built: f32, top: f32, height: f32) -> bool {
    (top - built).abs() >= height / 2.
}

/// Whether row `ix` of `len` stays built away from the viewport: the first and last, so focus and
/// drops reach the list's ends, the two either side of the keyboard's `focused` row, so the arrow
/// keys find their next row, and a row `held` for itself (active, animating, renamed, dragged).
pub fn kept(ix: usize, len: usize, focused: Option<usize>, held: bool) -> bool {
    held || ix == 0 || ix + 1 == len || focused.is_some_and(|f| f.abs_diff(ix) <= 2)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_closed_folder_sums_up_its_subfolders_too() {
        use super::folder_summary;
        let folder =
            |id, parent_id| store::Folder { id, space_id: 1, parent_id, name: String::new(), position: 0, icon: String::new(), live_source: String::new() };
        let tab = |id, folder_id: Option<store::Id>| store::Tab {
            id,
            space_id: 1,
            folder_id,
            kind: store::TabKind::Pinned,
            url: format!("https://{id}.test/"),
            title: String::new(),
            position: 0,
            last_active: 0,
            group_id: None,
            pinned_url: None,
            custom_title: String::new(),
            web_engine: None,
        };
        let mut model = crate::tabs::Model::new(4);
        model.folders = vec![folder(1, None), folder(2, Some(1)), folder(3, None)];
        model.tabs = vec![tab(10, Some(1)), tab(11, Some(2)), tab(12, Some(2)), tab(13, Some(2)), tab(14, Some(3)), tab(15, None)];
        let (urls, count) = folder_summary(&model, &crate::tabs::folder_tree(&model.folders, 1));
        assert_eq!((urls.len(), count), (3, 4), "three icons, and every tab of the folder and its subfolder");
        assert_eq!(folder_summary(&model, &crate::tabs::folder_tree(&model.folders, 3)).1, 1);
    }

    #[test]
    fn chats_show_their_time_today_and_their_date_before() {
        use super::{CHATS_SHOWN, chat_rows, short_date};
        let store = store::Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "u", false).unwrap().id;
        assert!(chat_rows(&store, profile, crate::now()).is_empty());
        let turns = [store::ChatTurn { you: true, text: "hi".into(), by: None, interrupted: false, command: false }];
        for n in 0..CHATS_SHOWN + 1 {
            store.save_chat(profile, None, Some(&format!("Chat {n}")), &turns, &[]).unwrap();
        }
        let rows = chat_rows(&store, profile, crate::now());
        assert_eq!(rows.len(), CHATS_SHOWN);
        assert!(rows.iter().all(|r| r.when.len() == 5 && r.when.as_bytes()[2] == b':'), "{rows:?}");
        assert!(chat_rows(&store, profile, crate::now() + 3 * 86_400_000).iter().all(|r| r.when.contains(' ')), "older chats show a date");
        assert_eq!(short_date("2026-11-07"), "Nov 7");
        assert_eq!(short_date("garbage"), "garbage");
    }

    #[test]
    fn organize_offers_clean_up_only_with_tabs_to_sort_and_the_assistant_only_when_allowed() {
        use super::{Organize, organize};
        let names = |c, a| organize(c, a, false).into_iter().map(|(_, o)| o).collect::<Vec<_>>();
        assert_eq!(names(false, true), [Organize::NewGroup, Organize::NewFolder]);
        assert_eq!(organize(false, false, true).last().map(|(_, o)| *o), Some(Organize::TidyTitles));
        assert_eq!(names(true, false), [Organize::NewGroup, Organize::NewFolder, Organize::CleanUp]);
        assert_eq!(names(true, true), [Organize::NewGroup, Organize::NewFolder, Organize::CleanUp, Organize::GroupWithAssistant]);
    }

    #[test]
    fn a_second_switch_retargets_the_slide_from_where_it_stands() {
        assert_eq!(slide_start(Some(0.), 0, 1, 250., false), Some(250.));
        assert_eq!(slide_start(Some(0.), 2, 1, 250., false), Some(-250.));
        assert_eq!(slide_start(Some(100.), 1, 2, 250., false), Some(350.), "mid-slide, it starts where the list stands");
        assert_eq!(slide_start(None, 0, 1, 250., false), None, "a click or shortcut switches at once");
        assert_eq!(slide_start(Some(0.), 1, 1, 250., false), None);
        assert_eq!(slide_start(Some(0.), 0, 1, 250., true), None, "Reduce Motion switches at once");
    }

    use super::*;

    fn pan(pan: &mut Pan, phase: Phase, x: f32, y: f32) -> Option<Drag> {
        pan.feed(phase, x, y, 200.)
    }

    #[test]
    fn the_list_follows_a_horizontal_drag_and_commits_past_the_threshold() {
        let mut p = Pan::default();
        assert_eq!(pan(&mut p, Phase::Moved, -30., 0.), None, "momentum without a started gesture");
        pan(&mut p, Phase::Started, 0., 0.);
        assert_eq!(pan(&mut p, Phase::Moved, -6., 0.), None);
        assert_eq!(pan(&mut p, Phase::Moved, -6., 1.), Some(Drag::Follow(-12.)));
        assert_eq!(pan(&mut p, Phase::Moved, -60., 0.), Some(Drag::Follow(-72.)));
        assert_eq!(pan(&mut p, Phase::Moved, -2., 0.), Some(Drag::Follow(-74.)));
        assert_eq!(pan(&mut p, Phase::Ended, 0., 0.), Some(Drag::Release(Some(Step::Next))));
        assert_eq!(pan(&mut p, Phase::Moved, -30., 0.), None);

        pan(&mut p, Phase::Started, 0., 0.);
        pan(&mut p, Phase::Moved, 40., 0.);
        pan(&mut p, Phase::Moved, -2., 0.);
        assert_eq!(pan(&mut p, Phase::Ended, 0., 0.), Some(Drag::Release(None)), "short and slow springs back");
    }

    #[test]
    fn a_drag_stays_undecided_until_it_is_clearly_a_scroll() {
        let mut p = Pan::default();
        assert!(!p.undecided(), "no gesture");
        pan(&mut p, Phase::Started, 0., 0.);
        pan(&mut p, Phase::Moved, 0., 2.);
        assert!(p.undecided(), "a slanted start");
        pan(&mut p, Phase::Moved, 0., 1.);
        assert!(!p.undecided(), "a scroll");
        pan(&mut p, Phase::Started, 0., 0.);
        pan(&mut p, Phase::Moved, 6., 4.);
        assert!(p.undecided(), "sideways, but not far enough yet");
        pan(&mut p, Phase::Ended, 0., 0.);
        assert!(!p.undecided());
    }

    #[test]
    fn a_fling_commits_and_natural_scrolling_off_flips_the_drag() {
        let mut p = Pan::new(false);
        pan(&mut p, Phase::Started, 0., 0.);
        assert_eq!(pan(&mut p, Phase::Moved, -20., 0.), Some(Drag::Follow(20.)));
        assert_eq!(pan(&mut p, Phase::Ended, 0., 0.), Some(Drag::Release(Some(Step::Previous))));
        assert_eq!(release(-20., 15., 200.), None, "flung back towards the rest point");
        assert_eq!(release(-71., 0., 200.), Some(Step::Next));
    }

    #[test]
    fn vertical_scrolls_never_engage_the_drag() {
        let mut p = Pan::default();
        pan(&mut p, Phase::Started, 0., 0.);
        assert_eq!(pan(&mut p, Phase::Moved, 4., 12.), None);
        assert_eq!(pan(&mut p, Phase::Moved, -150., 0.), None);
        assert_eq!(pan(&mut p, Phase::Ended, 0., 0.), None);
        pan(&mut p, Phase::Started, 0., 0.);
        assert_eq!(pan(&mut p, Phase::Moved, 12., 7.), None);
    }

    #[test]
    fn wheel_pauses_start_and_end_a_drag() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut w = WheelPan::new(true);
        assert_eq!(w.feed(-40., 0., ms(0), 200.), Some(Drag::Follow(-40.)));
        assert_eq!(w.feed(-40., 0., ms(10), 200.), Some(Drag::Follow(-80.)));
        assert_eq!(w.paused(ms(100), 200.), None, "still scrolling");
        assert_eq!(w.paused(ms(210), 200.), Some(Drag::Release(Some(Step::Next))));
        assert_eq!(w.paused(ms(500), 200.), None, "ended once");
        assert_eq!(w.feed(-20., 0., ms(600), 200.), Some(Drag::Follow(-20.)), "a new gesture starts from rest");
        assert_eq!(w.feed(-20., 0., ms(1000), 200.), Some(Drag::Follow(-20.)), "a pause starts another");
        assert_eq!(WheelPan::new(false).feed(40., 0., ms(0), 200.), Some(Drag::Follow(-40.)), "deltas that follow the content");
    }

    #[test]
    fn the_list_moves_only_towards_a_space_that_exists() {
        assert_eq!(follow(80., 200., false), 0.);
        assert_eq!(follow(-80., 200., true), -80.);
        assert_eq!(follow(-500., 200., true), -200.);
    }
    use crate::TestCore;

    #[test]
    fn rows_away_from_the_view_become_gaps_of_their_height() {
        let heights = [10., 10., 22., 10., 10., 10.];
        assert_eq!(spans(&heights, 2., 30.0..40., |_| false), [Span::Gap(22.), Span::Row(2), Span::Gap(34.)], "only the split row reaches in");
        assert_eq!(
            spans(&heights, 2., 30.0..40., |ix| ix == 4),
            [Span::Gap(22.), Span::Row(2), Span::Gap(10.), Span::Row(4), Span::Gap(10.)],
            "a kept row splits a gap"
        );
        assert_eq!(spans(&heights, 2., f32::NEG_INFINITY..f32::INFINITY, |_| false).len(), heights.len());
        let total = |spans: Vec<Span>| -> f32 {
            let n = spans.len() as f32;
            spans.iter().map(|s| if let Span::Gap(h) = s { *h } else { 0. }).sum::<f32>() + (n - 1.) * 2.
        };
        assert_eq!(total(spans(&heights, 2., 1000.0..2000., |_| false)), heights.iter().sum::<f32>() + 5. * 2., "a single gap keeps the height");
    }

    #[test]
    fn rows_a_viewport_either_side_of_the_view_are_near() {
        assert_eq!(near(500., 300.), 200.0..1100.);
        assert_eq!(near(0., 0.), 0.0..NEAR_FIRST_LAYOUT, "before the first layout the top rows are built");
        assert!(!moved_far(500., 640., 300.) && moved_far(500., 650., 300.) && moved_far(500., 350., 300.));
        assert!(moved_far(0., 0., 0.), "a list not laid out chooses again");
    }

    #[test]
    fn the_ends_the_held_rows_and_the_keyboards_neighbours_stay_built() {
        let built = |focused| (0..10).filter(|&ix| kept(ix, 10, focused, ix == 6)).collect::<Vec<_>>();
        assert_eq!(built(None), [0, 6, 9]);
        assert_eq!(built(Some(3)), [0, 1, 2, 3, 4, 5, 6, 9]);
    }

    fn opened() -> (tempfile::TempDir, TestCore, Model) {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let mut model = Model::new(4);
        model.reload_spaces(&core);
        model.switch_space(&core, 0).unwrap();
        (dir, core, model)
    }

    fn tab(core: &TestCore, model: &mut Model, kind: TabKind, folder: Option<Id>) -> TabKey {
        let s = model.spaces[0].space.id;
        let t = core.disk.create_tab(s, kind, folder, "https://a.test/", "").unwrap();
        model.reload_space(core);
        model.key(&t)
    }

    #[test]
    fn the_strip_lists_pinned_tabs_then_the_others_in_sidebar_order() {
        let (_dir, core, mut model) = opened();
        let tile = tab(&core, &mut model, TabKind::Tile, None);
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        let (a, b) = (tab(&core, &mut model, TabKind::Ephemeral, None), tab(&core, &mut model, TabKind::Ephemeral, None));
        let shown = strip(&model);
        assert_eq!(shown.pinned, [tile, pinned]);
        assert_eq!(shown.tabs, model.ephemeral_keys());
        assert!(shown.tabs.contains(&a) && shown.tabs.contains(&b));
    }

    #[test]
    fn the_deck_lists_pinned_tabs_then_the_others() {
        let (_dir, core, mut model) = opened();
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        let loose = tab(&core, &mut model, TabKind::Ephemeral, None);
        let order = deck(&model);
        assert_eq!(order.first(), Some(&pinned));
        assert!(order.contains(&loose));
        assert_eq!(order.len(), model.tabs.len());
    }

    #[test]
    fn the_strip_reaches_tabs_inside_collapsed_folders_and_groups() {
        let (_dir, core, mut model) = opened();
        let outer = new_folder(&mut model, &core, None).unwrap();
        let inner = new_folder(&mut model, &core, Some(outer)).unwrap();
        let (top, deep) = (tab(&core, &mut model, TabKind::Pinned, Some(outer)), tab(&core, &mut model, TabKind::Pinned, Some(inner)));
        let grouped = tab(&core, &mut model, TabKind::Ephemeral, None);
        let group = new_group(&mut model, &core, Some(grouped)).unwrap();
        let open = strip(&model);
        model.toggle_folder(outer);
        model.toggle_folder(inner);
        assert!(model.toggle_group(&core, group));
        model.active = None;
        let shown = strip(&model);
        assert_eq!(shown, open, "collapsing hides nothing from the strip");
        assert_eq!(shown.pinned, [top, deep]);
        assert_eq!(shown.tabs, [grouped]);
    }

    #[test]
    fn the_start_page_shows_the_first_six_pinned_tabs_in_sidebar_order() {
        let (_dir, core, mut model) = opened();
        let folder = new_folder(&mut model, &core, None).unwrap();
        let _loose = tab(&core, &mut model, TabKind::Ephemeral, None);
        let tile = tab(&core, &mut model, TabKind::Tile, None);
        let filed: Vec<TabKey> = (0..2).map(|_| tab(&core, &mut model, TabKind::Pinned, Some(folder))).collect();
        let pinned: Vec<TabKey> = (0..4).map(|_| tab(&core, &mut model, TabKind::Pinned, None)).collect();
        model.toggle_folder(folder);
        let shown = start_pins(&model);
        assert_eq!(shown.len(), START_PINS);
        assert_eq!(shown, strip(&model).pinned[..START_PINS], "the sidebar's order, folders and tiles included");
        assert_eq!(shown[0], tile);
        assert!(pinned.iter().all(|k| shown.contains(k)));
        assert!(shown.contains(&filed[0]), "a pinned tab in a closed folder counts");
        assert!(!shown.contains(&filed[1]), "the seventh and later stay off");
        assert_eq!(start_favourites(&model), [tile], "favourites stand alone");
        assert_eq!(all_start_favourites(&model), shown, "pinned tabs fill up a page that scrolls");
        let tiles: Vec<_> = (0..START_PINS + 1).map(|_| tab(&core, &mut model, TabKind::Tile, None)).collect();
        let all = all_start_favourites(&model);
        assert!(all.len() == tiles.len() + 1 && tiles.iter().all(|t| all.contains(t)), "no favourite stays off");
    }

    #[test]
    fn pinned_tabs_stand_in_for_missing_favourites() {
        let (_dir, core, mut model) = opened();
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        assert_eq!(start_favourites(&model), [pinned]);
    }

    #[test]
    fn a_drop_into_a_group_that_is_gone_changes_nothing() {
        let (_dir, core, mut model) = opened();
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        let gone = DropAt::zone(TabKind::Ephemeral, None, Some(9_999));
        assert!(drop_tab(&mut model, &core, pinned, gone).is_none(), "the drop reports its failure");
        assert_eq!(model.tab(pinned).unwrap().kind, TabKind::Pinned, "the tab keeps its place");
    }

    #[test]
    fn a_tab_landing_on_a_row_takes_its_place_and_its_group_in_one_write() {
        let (_dir, core, mut model) = opened();
        let (a, b, c) = (
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
        );
        let group = new_group(&mut model, &core, Some(a)).unwrap();
        assert!(land_on(&mut model, &core, c, a).is_some());
        assert_eq!(model.tab(c).unwrap().group_id, Some(group), "the row's group comes with its place");
        assert_eq!(model.ephemeral_keys(), [c, a, b]);
        assert!(land_on(&mut model, &core, c, b).is_some());
        assert_eq!((model.ephemeral_keys(), model.tab(c).unwrap().group_id), (vec![a, b, c], None), "from above it lands after the row");
        assert!(land_on(&mut model, &core, c, c).is_none());
        core.store(false).delete_group(group).unwrap();
        assert!(land_on(&mut model, &core, b, a).is_none(), "a row whose group is gone moves nothing");
    }

    #[test]
    fn a_burner_is_never_cleaned_up() {
        let (_dir, core, mut model) = opened();
        tab(&core, &mut model, TabKind::Ephemeral, None);
        tab(&core, &mut model, TabKind::Ephemeral, None);
        assert!(cleanable(&model));
        let ix = model.open_burner(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        let burner = model.burner.unwrap();
        for url in ["https://github.com/a", "https://gitlab.com/b"] {
            core.store(true).create_tab(burner, TabKind::Ephemeral, None, url, "").unwrap();
        }
        model.reload_space(&core);
        assert!(crate::cleanup::cleanable(&model.tabs) && model.burner_shown());
        assert!(!cleanable(&model), "a burner's tabs are never sorted");
    }

    #[test]
    fn tabs_below_follow_the_sidebar_where_groups_come_before_loose_tabs() {
        let (_dir, core, mut model) = opened();
        let (a, b, c) = (
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
        );
        let group = new_group(&mut model, &core, Some(c)).unwrap();
        assert_eq!(group_tabs(&model, group), [c]);
        assert_eq!(tabs_below(&model, a), [b], "the grouped tab shows above the loose ones");
        assert_eq!(tabs_below(&model, c), [a, b]);
        assert_eq!(tabs_below(&model, b), []);
    }

    #[test]
    fn rows_follow_the_sidebar_tiles_pinned_folders_groups_then_loose_tabs() {
        let (_dir, core, mut model) = opened();
        let tile = tab(&core, &mut model, TabKind::Tile, None);
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        let folder = new_folder(&mut model, &core, None).unwrap();
        let inside = tab(&core, &mut model, TabKind::Pinned, Some(folder));
        let grouped = tab(&core, &mut model, TabKind::Ephemeral, None);
        let group = new_group(&mut model, &core, Some(grouped)).unwrap();
        let (a, b) = (tab(&core, &mut model, TabKind::Ephemeral, None), tab(&core, &mut model, TabKind::Ephemeral, None));
        let mut splits = Splits::default();
        assert!(splits.join(a, b));
        let bar = sidebar(&model, &splits);
        assert_eq!(bar.tiles, [tile]);
        let row = |kind, depth| Row { kind, depth };
        assert_eq!(bar.pinned, [vec![row(RowKind::Tab(pinned), 0)], vec![row(RowKind::Folder(folder), 0), row(RowKind::Tab(inside), 1)]]);
        assert_eq!(bar.groups, [(group, vec![row(RowKind::Tab(grouped), 0)])]);
        assert_eq!(bar.loose, [row(RowKind::Split(vec![a, b]), 0)], "a split is one row");

        model.toggle_folder(folder);
        assert_eq!(sidebar(&model, &splits).pinned[1].len(), 1, "a closed folder hides its tabs");
        model.active = Some(inside);
        assert_eq!(sidebar(&model, &splits).pinned[1].len(), 2, "but keeps its active tab");
        assert!(model.toggle_group(&core, group));
        assert!(sidebar(&model, &splits).groups[0].1.is_empty(), "a collapsed group hides its tabs");
    }

    #[test]
    fn rows_pin_tile_group_and_clean_up_through_the_store() {
        let (_dir, core, mut model) = opened();
        let key = tab(&core, &mut model, TabKind::Ephemeral, None);
        assert!(toggle_pin(&mut model, &core, key));
        assert_eq!(model.tab(key).unwrap().kind, TabKind::Pinned);
        assert!(!set_group(&mut model, &core, key, None), "a pinned tab joins no group");
        assert!(toggle_pin(&mut model, &core, key) && toggle_tile(&mut model, &core, key));
        assert_eq!(model.tab(key).unwrap().kind, TabKind::Tile);
        assert!(toggle_tile(&mut model, &core, key));
        let group = new_group(&mut model, &core, None).unwrap();
        assert!(set_group(&mut model, &core, key, Some(group)));
        assert_eq!(group_tabs(&model, group), [key]);
        assert!(remove_group(&mut model, &core, group, true));
        assert!(model.groups.is_empty() && model.tab(key).unwrap().group_id.is_none(), "ungrouping keeps the tabs");

        let s = model.spaces[0].space.id;
        for url in ["https://github.com/a", "https://gitlab.com/b"] {
            core.disk.create_tab(s, TabKind::Ephemeral, None, url, "").unwrap();
        }
        model.reload_space(&core);
        assert!(crate::cleanup::cleanable(&model.tabs));
        model.undo.push(crate::undo::Step::Closed(1), false);
        assert!(!model.next_undo_is_sort(&core));
        let sorted = clean_up(&mut model, &core, 0, |t| t.url.clone()).unwrap();
        assert!(model.next_undo_is_sort(&core), "Undo would take the sort back, so its rows may move");
        model.undo.push(crate::undo::Step::Closed(999), false);
        assert!(model.next_undo_is_sort(&core), "a dead step on top is skipped, as Undo skips it");
        assert_eq!((sorted.text.as_str(), sorted.tone), ("Sorted 2 tabs into groups", Tone::Info));
        assert_eq!(model.groups.len(), 1);
        assert_eq!(model.groups[0].icon, "code", "a new group shows its category's icon");
        let again = clean_up(&mut model, &core, 0, |t| t.url.clone()).unwrap();
        assert!(again.undo.is_none(), "a second run changes nothing");
        assert!(undo_sort(&mut model, &core, &sorted.undo.unwrap()));
        assert!(model.groups.is_empty(), "Undo Sort removes the group it made");
    }

    #[test]
    fn the_assistant_groups_only_what_it_was_sent_and_undo_takes_it_back() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let tab = |url: &str| core.disk.create_tab(s, TabKind::Ephemeral, None, url, "T").unwrap().id;
        let (a, b, later) = (tab("https://a.test/"), tab("https://b.test/"), tab("file:///x"));
        model.reload_space(&core);
        let profile = model.profile().unwrap().1;
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let page = |t: &Tab| (t.url.clone(), ShieldLevel::Standard);
        assert!(assistant_grouping(&model, &core, page).is_none(), "nothing is sent with AI off");
        core.disk.set_profile_ai(profile, true).unwrap();
        let (space, request) = assistant_grouping(&model, &core, page).unwrap();
        assert_eq!(request.sent, HashSet::from([a, b]));
        assert!(grouping_here(&model, &core, space));
        assert!(!grouping_here(&model, &core, (true, space.1)), "another space is not where it was asked");
        core.disk.set_profile_ai(profile, false).unwrap();
        assert!(!grouping_here(&model, &core, space), "AI turned off since the request");
        core.disk.set_profile_ai(profile, true).unwrap();
        let done = group_as_proposed(&mut model, &core, space, &request.sent, &[("Reading".into(), vec![a, b, later])]);
        assert_eq!(done.tone, Tone::Info);
        let grouped: Vec<Id> = model.tabs.iter().filter(|t| t.group_id.is_some()).map(|t| t.id).collect();
        assert_eq!(grouped.len(), 2, "a tab that was not sent stays loose");
        assert!(!grouped.contains(&later));
        assert!(undo_sort(&mut model, &core, &done.undo.unwrap()));
        assert!(model.groups.is_empty());
    }

    #[test]
    fn tidy_titles_is_offered_only_with_its_switch_and_undo_gives_the_titles_back() {
        let (_dir, core, mut model) = opened();
        let s = model.spaces[0].space.id;
        let mail = core.disk.create_tab(s, TabKind::Pinned, None, "https://mail.test/inbox", "Inbox (3) - Mail").unwrap().id;
        model.reload_space(&core);
        let profile = model.profile().unwrap().1;
        core.open_profile(false, profile, || std::rc::Rc::new(|_| {}));
        let page = |t: &Tab| (t.url.clone(), ShieldLevel::Standard);
        core.disk.set_profile_ai(profile, true).unwrap();
        assert!(!tidy_offered(&model, &core) && assistant_titles(&model, &core, page).is_none(), "off until switched on");
        assert!(crate::ai_features::AiFeature::TidyTitles.set(&core.disk, profile, true));
        assert!(tidy_offered(&model, &core));
        let (space, request) = assistant_titles(&model, &core, page).unwrap();
        assert_eq!(request.sent, HashSet::from([mail]));
        let renames = [(mail, "Mail".to_owned())];
        assert_eq!(retitle_preview(&model.tabs, &renames), [("Inbox (3) - Mail".to_owned(), "Mail".to_owned())]);
        assert!(retitle_preview(&model.tabs, &[(mail, "Inbox (3) - Mail".to_owned())]).is_empty(), "no rename to the page's own title is listed");
        assert!(crate::ai_features::AiFeature::TidyTitles.set(&core.disk, profile, false));
        assert!(retitle_as_proposed(&mut model, &core, space, &renames).undo.is_none(), "switched off since the request");
        assert!(crate::ai_features::AiFeature::TidyTitles.set(&core.disk, profile, true));
        let done = retitle_as_proposed(&mut model, &core, space, &renames);
        assert_eq!(done.text, "Renamed 1 tab");
        assert!(!tidy_offered(&model, &core), "no unnamed pinned tab is left");
        assert!(crate::assistant::settings::set_provider(&core.disk, crate::assistant::settings::Provider::OpenAiApi));
        assert!(!crate::ai_features::AiFeature::TidyTitles.on(&core.disk, profile), "never sent to the OpenAI API");
        assert!(crate::assistant::settings::set_provider(&core.disk, crate::assistant::settings::Provider::ClaudeApi));
        assert!(model.next_undo_is_sort(&core));
        assert!(undo_sort(&mut model, &core, &done.undo.unwrap()));
        assert!(model.tabs.iter().all(|t| t.custom_title.is_empty()));
        core.disk.set_profile_ai(profile, false).unwrap();
        assert!(!tidy_offered(&model, &core), "AI off turns it off");
    }

    #[test]
    fn only_the_next_row_of_the_same_list_slides_under_a_closed_tab() {
        let key = |id| TabKey { private: false, id };
        let row = |id| Row { kind: RowKind::Tab(key(id)), depth: 0 };
        let bar = Sidebar { groups: vec![(9, vec![row(1), row(2)])], loose: vec![row(3), row(4)], ..Sidebar::default() };
        assert_eq!(slides_under(&bar, key(1)), Some(key(2)));
        assert_eq!(slides_under(&bar, key(2)), None, "the last tab of a group leaves the group header under the pointer");
        assert_eq!(slides_under(&bar, key(3)), Some(key(4)));
        assert_eq!(slides_under(&bar, key(4)), None);
        assert_eq!(slides_under(&bar, key(7)), None);
    }

    #[test]
    fn deleting_a_folder_closes_it_and_its_subfolders() {
        let (_dir, core, mut model) = opened();
        let outer = new_folder(&mut model, &core, None).unwrap();
        let inner = new_folder(&mut model, &core, Some(outer)).unwrap();
        let inside = tab(&core, &mut model, TabKind::Pinned, Some(inner));
        assert!(delete_folder(&mut model, &core, outer));
        assert!(model.folders.is_empty());
        assert!(model.tab(inside).is_none(), "its tabs go with it");
        assert!(!model.expanded.contains(&outer) && !model.expanded.contains(&inner));
    }

    #[test]
    fn closing_below_and_others_counts_only_unpinned_tabs() {
        let (_dir, core, mut model) = opened();
        let first = tab(&core, &mut model, TabKind::Ephemeral, None);
        let pinned = tab(&core, &mut model, TabKind::Pinned, None);
        let second = tab(&core, &mut model, TabKind::Ephemeral, None);
        assert_eq!(tabs_below(&model, first), [second]);
        assert!(tabs_below(&model, second).is_empty());
        assert_eq!(other_unpinned(&model, first), [second]);
        assert!(!other_unpinned(&model, first).contains(&pinned));
    }

    #[test]
    fn a_closed_group_keeps_its_name_and_colour_to_reopen() {
        let (_dir, core, mut model) = opened();
        let key = tab(&core, &mut model, TabKind::Ephemeral, None);
        let group = new_group(&mut model, &core, Some(key)).unwrap();
        core.disk.set_group_color(group, "green").unwrap();
        model.reload_space(&core);
        let closed = closed_group(&model, group).unwrap();
        assert_eq!((closed.name.as_str(), closed.color.as_str()), (model.groups[0].name.as_str(), "green"));
        assert!(closed_group(&model, group + 1).is_none());
    }

    #[test]
    fn a_rename_keeps_the_typed_name_until_it_is_the_page_title() {
        let (_dir, core, mut model) = opened();
        let key = tab(&core, &mut model, TabKind::Ephemeral, None);
        assert!(rename_tab(&mut model, &core, key, "  Mail  ", "Inbox"));
        let shown = |model: &Model, title: &str, url: &str| crate::command::display_title(&model.tab(key).unwrap().custom_title, title, url);
        assert_eq!(shown(&model, "Inbox", ""), "Mail");
        assert!(rename_tab(&mut model, &core, key, "   ", "Inbox"));
        assert_eq!(model.tab(key).unwrap().custom_title, "", "a blank name gives the page title back");
        assert!(rename_tab(&mut model, &core, key, "Mail", "Inbox"));
        assert!(rename_tab(&mut model, &core, key, "Inbox", "Inbox"));
        assert_eq!(model.tab(key).unwrap().custom_title, "", "the page title again follows the page");
        assert_eq!(shown(&model, "", ""), "New Tab");
        assert_eq!(shown(&model, "", "data:text/html,x"), "data:", "a page without a title shows its label, never its whole address");
        let tile = tab(&core, &mut model, TabKind::Tile, None);
        assert!(!rename_tab(&mut model, &core, tile, "Tile", ""), "tiles show no title");
    }

    #[test]
    fn only_an_awake_tab_off_screen_and_outside_a_split_may_sleep() {
        let (_dir, core, mut model) = opened();
        let (a, b) = (tab(&core, &mut model, TabKind::Ephemeral, None), tab(&core, &mut model, TabKind::Ephemeral, None));
        let mut splits = Splits::default();
        assert!(!sleepable(&model, &splits, a, false), "a sleeping tab");
        model.lifecycle.activate(a);
        assert!(sleepable(&model, &splits, a, false));
        assert!(!sleepable(&model, &splits, a, true), "a tab on screen");
        splits.join(a, b);
        assert!(!sleepable(&model, &splits, a, false), "a tab in a split");
    }

    #[test]
    fn undo_takes_back_moves_and_closes_newest_first() {
        let (_dir, core, mut model) = opened();
        let (a, b) = (tab(&core, &mut model, TabKind::Ephemeral, None), tab(&core, &mut model, TabKind::Ephemeral, None));
        let group = model.new_group(&core, Some(a)).unwrap().id;
        model.reload_space(&core);
        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Pinned, None, None)).is_some());
        let space = model.current_space().map(|s| (s.space.profile_id, s.space.id)).unwrap();
        let serial = model.push_closed(crate::closed::Closed { private: false, profile_id: space.0, space_id: space.1, tabs: Vec::new(), group: None });
        assert_eq!(model.pop_undo(&core), Some(crate::undo::Step::Closed(serial)));
        let Some(crate::undo::Step::Moved(from)) = model.pop_undo(&core) else { panic!("the move is next") };
        assert!(from.revert(&mut model, &core));
        let back = model.tab(a).unwrap();
        assert_eq!((back.kind, back.group_id, model.ephemeral_keys()), (TabKind::Ephemeral, Some(group), vec![a, b]));
        let serial = model.push_closed(crate::closed::Closed { private: false, profile_id: space.0, space_id: space.1, tabs: Vec::new(), group: None });
        model.closed_tabs.take(serial, &[]);
        assert_eq!(model.pop_undo(&core), None, "a close reopened since is skipped");
        model.push_closed(crate::closed::Closed { private: true, profile_id: space.0, space_id: space.1, tabs: Vec::new(), group: None });
        assert!(model.undo.is_empty() && !model.closed_tabs.is_empty(), "a private close is reopenable but never kept for Undo");
    }

    #[test]
    fn undo_skips_steps_whose_tab_or_space_is_gone() {
        let (_dir, core, mut model) = opened();
        let (a, b) = (tab(&core, &mut model, TabKind::Ephemeral, None), tab(&core, &mut model, TabKind::Ephemeral, None));
        assert!(drop_tab(&mut model, &core, b, DropAt::zone(TabKind::Pinned, None, None)).is_some());
        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Pinned, None, None)).is_some());
        core.disk.delete_tab(a.id).unwrap();
        model.reload_space(&core);
        let profile = model.spaces[0].space.profile_id;
        model.push_closed(crate::closed::Closed { private: false, profile_id: profile, space_id: 999, tabs: Vec::new(), group: None });
        let Some(crate::undo::Step::Moved(from)) = model.pop_undo(&core) else { panic!("the gone space's close and the gone tab's move are skipped") };
        assert_eq!(from.key, b);
        assert_eq!(model.pop_undo(&core), None);
    }

    #[test]
    fn a_dropped_tab_moves_into_the_zone_folder_or_group_it_lands_on() {
        let (_dir, core, mut model) = opened();
        let (a, b, c) = (
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
            tab(&core, &mut model, TabKind::Ephemeral, None),
        );
        let at = DropAt::before(&model, a).unwrap();
        assert!(drop_tab(&mut model, &core, c, at).is_some());
        assert_eq!(model.ephemeral_keys(), [c, a, b], "from below it goes before the row");
        let at = DropAt::before(&model, b).unwrap();
        assert!(drop_tab(&mut model, &core, c, at).is_some());
        assert_eq!(model.ephemeral_keys(), [a, c, b], "from above it goes after the row");
        let at = DropAt::before(&model, a).unwrap();
        assert!(drop_tab(&mut model, &core, a, at).is_none());

        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Pinned, None, None)).is_some());
        assert_eq!(model.tab(a).unwrap().kind, TabKind::Pinned);
        let at = DropAt::before(&model, a).unwrap();
        assert!(drop_tab(&mut model, &core, b, at).is_some());
        assert_eq!(model.tab(b).unwrap().kind, TabKind::Pinned, "a row of another zone takes the tab into it");
        assert!(drop_tab(&mut model, &core, b, DropAt::zone(TabKind::Tile, None, None)).is_some());
        assert_eq!(model.tab(b).unwrap().kind, TabKind::Tile);

        let folder = new_folder(&mut model, &core, None).unwrap();
        model.toggle_folder(folder);
        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Pinned, Some(folder), None)).is_some());
        assert_eq!(model.tab(a).unwrap().folder_id, Some(folder));
        assert!(model.expanded.contains(&folder), "the folder opens to show it");

        let group = new_group(&mut model, &core, None).unwrap();
        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Ephemeral, None, Some(group))).is_some());
        assert_eq!((model.tab(a).unwrap().kind, model.tab(a).unwrap().group_id), (TabKind::Ephemeral, Some(group)));
        assert!(drop_tab(&mut model, &core, a, DropAt::zone(TabKind::Ephemeral, None, None)).is_some());
        assert_eq!(model.tab(a).unwrap().group_id, None, "the loose tabs take it out of its group");
    }

    #[test]
    fn a_drag_taps_once_for_each_place_it_snaps_into() {
        let row = DropAt::zone(TabKind::Ephemeral, None, None);
        let inside = |folder, group, id| DropAt { before: Some(TabKey { private: false, id }), ..DropAt::zone(TabKind::Pinned, folder, group) };
        let tile = DropAt::zone(TabKind::Tile, None, None);
        let way = [row, inside(Some(1), None, 5), inside(Some(1), None, 6), inside(Some(2), None, 7), row, inside(None, Some(1), 8), tile, tile, row, tile];
        let mut last = None;
        let taps = way.map(|at| {
            let now = Snap::of(&at);
            Snap::taps(std::mem::replace(&mut last, now), now)
        });
        assert_eq!(taps, [false, true, false, true, false, true, true, false, false, true]);
        assert!(Snap::taps(None, Some(Snap::Split)) && !Snap::taps(Some(Snap::Split), Some(Snap::Split)) && !Snap::taps(Some(Snap::Split), None));
    }

    #[test]
    fn the_ring_shows_the_saved_share_of_downloads_with_a_known_size() {
        assert_eq!(saved_share([(50, Some(100)), (50, None), (150, Some(300))]), Some(0.5));
        assert_eq!(saved_share([(10, None)]), None);
        assert_eq!(saved_share([]), None);
    }

    #[test]
    fn one_swipe_step_per_gesture_past_the_threshold() {
        let (mut s, t) = (Swipe::default(), Instant::now());
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(s.feed(40., 0., ms(0)), None);
        assert_eq!(s.feed(40., 5., ms(10)), Some(Step::Next));
        assert_eq!(s.feed(200., 0., ms(20)), None, "the rest of the gesture");
        assert_eq!(s.feed(-70., 0., ms(400)), Some(Step::Previous), "a pause starts the next gesture");
        assert_eq!(s.feed(10., -70., ms(800)), None, "a vertical scroll");
        assert_eq!(s.feed(100., 0., ms(810)), None, "stays vertical until it pauses");
    }

    #[test]
    fn touch_phases_bound_one_gesture_and_natural_scrolling_flips_it() {
        let mut s = Swipe::natural(true);
        assert_eq!(s.touch(Phase::Moved, -100., 0.), None, "momentum without a started gesture");
        s.touch(Phase::Started, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, -40., 0.), None);
        assert_eq!(s.touch(Phase::Moved, -40., 5.), Some(Step::Next));
        assert_eq!(s.touch(Phase::Moved, -200., 0.), None, "the rest of the gesture");
        s.touch(Phase::Ended, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, 70., 0.), None, "after the fingers lift");
        s.touch(Phase::Started, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, 70., 0.), Some(Step::Previous));
        s.touch(Phase::Started, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, 0., 80.), None, "a vertical scroll");
        assert_eq!(s.touch(Phase::Moved, -200., 0.), None, "stays vertical until the next gesture");
        s.touch(Phase::Started, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, -70., 40.), None, "too steep");

        let mut s = Swipe::natural(false);
        s.touch(Phase::Started, 0., 0.);
        assert_eq!(s.touch(Phase::Moved, -70., 0.), Some(Step::Previous));
        let mut s = Swipe::natural(true);
        assert_eq!(s.feed(-70., 0., Instant::now()), Some(Step::Next), "timed wheel gestures follow the setting too");
    }

    #[test]
    fn a_swipe_reaches_only_spaces_that_exist() {
        let (_dir, core, mut model) = opened();
        let any = |_: &SpaceRef| true;
        assert_eq!(neighbour_space(&model, Step::Previous, any), None);
        assert_eq!(neighbour_space(&model, Step::Next, any), None);
        let profile = model.spaces[0].space.profile_id;
        core.disk.create_space(profile, "Work", "").unwrap();
        core.disk.create_space(profile, "Play", "").unwrap();
        model.reload_spaces(&core);
        assert_eq!(neighbour_space(&model, Step::Next, any), Some(1));
        let not_work = |s: &SpaceRef| s.space.name != "Work";
        assert_eq!(neighbour_space(&model, Step::Next, not_work), Some(2), "a space the process may not show is stepped over");
        assert_eq!(neighbour_space(&model, Step::Next, |_| false), None);
    }

    #[test]
    fn space_dots_list_shown_spaces_up_to_the_cap() {
        assert_eq!(dots_for(&[0], 0, 8), SpaceDots::default(), "one space shows only its name");
        assert_eq!(dots_for(&[], 0, 8), SpaceDots::default());
        assert_eq!(dots_for(&[0, 2, 3], 2, 8), SpaceDots { dots: vec![0, 2, 3], current: Some(1), more: 0 });
        let many: Vec<usize> = (0..11).collect();
        assert_eq!(dots_for(&many, 3, 8), SpaceDots { dots: (0..8).collect(), current: Some(3), more: 3 });
        let far = dots_for(&many, 10, 8);
        assert_eq!(far.dots, vec![0, 1, 2, 3, 4, 5, 6, 10], "the current space keeps its dot past the cap");
        assert_eq!((far.current, far.more), (Some(7), 3));
        assert_eq!(dots_for(&(0..8).collect::<Vec<_>>(), 7, 8).more, 0);
    }

    #[test]
    fn space_dots_skip_hidden_spaces_but_not_the_current_one() {
        let (_dir, core, mut model) = opened();
        assert_eq!(space_dots(&model, SPACE_DOTS, |_| true), SpaceDots::default());
        let profile = model.spaces[0].space.profile_id;
        core.disk.create_space(profile, "Work", "").unwrap();
        core.disk.create_space(profile, "Play", "").unwrap();
        model.reload_spaces(&core);
        assert_eq!(space_dots(&model, SPACE_DOTS, |_| true), SpaceDots { dots: vec![0, 1, 2], current: Some(0), more: 0 });
        model.spaces[1].space.hidden = true;
        assert_eq!(space_dots(&model, SPACE_DOTS, |_| true).dots, vec![0, 2]);
        model.space_ix = 1;
        assert_eq!(space_dots(&model, SPACE_DOTS, |_| true), SpaceDots { dots: vec![0, 1, 2], current: Some(1), more: 0 });
    }

    #[test]
    fn space_dots_keep_the_current_space_in_the_last_slot_past_the_real_cap() {
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        for name in ["Work", "Study", "Travel", "Music", "Garden", "Cooking", "Sport", "Reading", "Photos", "Taxes"] {
            core.disk.create_space(profile, name, "").unwrap();
        }
        model.reload_spaces(&core);
        model.space_ix = 10;
        let shown = space_dots(&model, SPACE_DOTS, |_| true);
        assert_eq!(shown, SpaceDots { dots: vec![0, 1, 2, 3, 10], current: Some(SPACE_DOTS - 1), more: 6 });
        let targets = space_dots(&model, SPACE_DOTS_TARGETS, |_| true);
        assert_eq!(targets, SpaceDots { dots: vec![0, 1, 10], current: Some(2), more: 8 });
    }

    #[test]
    fn space_dots_leave_out_spaces_the_process_may_not_show() {
        let (_dir, core, mut model) = opened();
        let profile = model.spaces[0].space.profile_id;
        core.disk.create_space(profile, "Work", "").unwrap();
        core.disk.create_space(profile, "Private", "").unwrap();
        model.reload_spaces(&core);
        model.spaces[2].private = true;
        model.space_ix = 2;
        let private_process = |s: &SpaceRef| s.private;
        assert_eq!(space_dots(&model, SPACE_DOTS, private_process), SpaceDots::default(), "only the private space is left, so no dots");
        core.disk.create_space(profile, "Burner", "").unwrap();
        model.reload_spaces(&core);
        model.spaces[2].private = true;
        model.spaces[3].private = true;
        model.space_ix = 2;
        assert_eq!(space_dots(&model, SPACE_DOTS, private_process), SpaceDots { dots: vec![2, 3], current: Some(0), more: 0 });
        assert_eq!(space_dots(&model, SPACE_DOTS, |_| true).dots, vec![0, 1, 2, 3]);
    }

    #[test]
    fn space_dot_labels_name_the_space_and_the_count() {
        assert_eq!(space_dot_label("Work", false), "Go to Work");
        assert_eq!(space_dot_label("Work", true), "Work, current space");
        assert_eq!(more_spaces_label(1), "1 more space");
        assert_eq!(more_spaces_label(3), "3 more spaces");
    }
}
