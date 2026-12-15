// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use browser_core::prompts::Prompt;
use browser_core::split::{Divider, Share};
use browser_core::tabs::TabKey;
use serde_json::Value;
use store::{Folder, Group, Id, Tab, TabKind};

use crate::browser::{Browser, Notice};

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceItem {
    pub ix: usize,
    pub label: String,
    pub name: String,
    pub current: bool,
    pub icon: String,
    pub color: String,
    pub private: bool,
    /// In the space bar: not hidden, or the space in use (`Model::space_shown`).
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Tab(TabKey),
    Folder(Id),
    /// A split's panes side by side, at the place of the first of them in the list.
    Split(TabKey),
    /// A tab group's card: its header and, in `panes`, its tabs; only the active one while collapsed.
    Group(Id),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub label: String,
    /// A folder's chosen icon (`browser_core::icon`), empty for a tab.
    pub icon: String,
    pub host: String,
    pub depth: usize,
    pub active: bool,
    pub pinned: bool,
    pub open: bool,
    pub burner: bool,
    pub heavy: bool,
    pub asleep: bool,
    pub loading: bool,
    pub playing: bool,
    pub muted: bool,
    /// In a split: `Some(true)` for the split on screen.
    pub split: Option<bool>,
    /// A split row's panes, in layout order.
    pub panes: Vec<Row>,
    /// A group's colour as `0xRRGGBB`.
    pub color: u32,
    /// Retitled itself since it was last shown, while the sidebar marks that.
    pub unread: bool,
    pub drift: Option<String>,
    /// A closed card's first sites and how many tabs it holds.
    pub summary: Option<(Vec<String>, usize)>,
}

impl Row {
    pub fn id(&self) -> String {
        match &self.kind {
            RowKind::Tab(k) => format!("t{}-{}", k.private, k.id),
            RowKind::Folder(id) => format!("f{id}"),
            RowKind::Split(k) => format!("s{}-{}", k.private, k.id),
            RowKind::Group(id) => format!("g{id}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewItem {
    pub key: TabKey,
    /// The key's wake number; a new view replaces the old one when a closed tab's id is reused.
    pub born: u64,
    pub profile: String,
    pub level: String,
    pub levels: Value,
    pub lists: Vec<String>,
    pub filtered: bool,
    pub blocking: Value,
    pub styles: Value,
    pub theme_styles: Value,
    pub site_scripts: Value,
    pub zaps: Value,
    pub sort_downloads: bool,
    pub youtube: bool,
    pub inspectable: bool,
    pub load: Option<(String, u64)>,
    pub link: bool,
    pub file: bool,
    pub muted: bool,
    pub gestures: bool,
    /// The `assistantMenu` prop: the selection menu's commands, or null where the assistant may not see the page.
    pub assistant: Value,
    /// The `extensionMenu` prop: what the tab's extensions add to its context menu, or null.
    pub extension_menu: Value,
    /// The `agentSites` prop: the sites the agent's gate on a tab it controls lets through, or null for no gate.
    pub agent_sites: Value,
    pub extensions: bool,
    pub opener: String,
    pub active: bool,
    /// Its place in the split on screen.
    pub pane: Option<usize>,
}

pub type SwitcherCard = (TabKey, String, String);

fn card(b: &Browser, key: TabKey) -> SwitcherCard {
    let (host, title) = b.model.tab(key).map(|t| (crate::ui::host_of(&t.url), browser_core::text::bounded_title(&tab_label(t, b, key)))).unwrap_or_default();
    (key, host, title)
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeekItem {
    pub view: ViewItem,
    pub tab: String,
    pub title: String,
    pub host: String,
    pub insecure: bool,
    /// The redirect an extension's sign-in window stops at; `Null` for a peek or mini window.
    pub auth_redirect: Value,
    pub prompt: Option<browser_core::prompts::Prompt>,
    /// Whether the header offers Summarise for the page shown now.
    pub summary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub key: TabKey,
    pub title: String,
    pub host: String,
    pub focused: bool,
}

/// The split on screen, while the page area shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitView {
    pub panes: Vec<Pane>,
    pub layout: Vec<Share>,
    pub dividers: Vec<(Divider, Share)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub spaces: Vec<SpaceItem>,
    pub space_dots: browser_core::sidebar::SpaceDots,
    pub profile: String,
    pub profile_color: String,
    pub space_name: String,
    pub space_icon: String,
    /// The current space, private or not; the start card's text belongs to it.
    pub space: Option<(bool, Id)>,
    pub blank: bool,
    pub opening: bool,
    /// A tab is open, so page actions have a page to act on.
    pub tab: bool,
    pub secure: bool,
    pub private: bool,
    pub rows: Vec<Row>,
    /// Tabs on top: the strip's tabs, pinned ones first (`browser_core::sidebar::strip`); empty at the side.
    pub strip: Vec<Row>,
    /// The pinned tabs under the start card (`browser_core::sidebar::start_pins`).
    pub start_pins: Vec<Row>,
    pub tabs_top: bool,
    /// The tile grid above the pinned tabs.
    pub tiles: Vec<Row>,
    pub views: Vec<ViewItem>,
    pub split: Option<SplitView>,
    pub url: String,
    pub title: String,
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
    pub level: String,
    pub overridden: bool,
    pub host: String,
    pub bookmarked: bool,
    pub site_total: i64,
    pub zoom: f64,
    pub found: Option<u64>,
    pub error: Option<String>,
    /// The shown page has stopped answering (`engine::lifecycle::Hang`).
    pub hung: bool,
    pub blocked: Option<crate::browser::blocking::BlockedPage>,
    pub cert: Option<browser_core::cert_error::CertPage>,
    pub https: Option<browser_core::https_page::HttpsPage>,
    pub prompt: Option<Prompt>,
    pub notice: Option<Notice>,
    pub agent: Option<browser_core::agent::control::Banner>,
    pub folders: Vec<(Id, String)>,
    pub toast: Option<crate::browser::Toast>,
    /// The toasts waiting behind the one shown, as many as the stack draws.
    pub toasts_behind: Vec<crate::browser::Toast>,
    pub link: Option<(TabKey, String)>,
    pub reader: Option<crate::browser::ReaderView>,
    pub article: bool,
    pub burner: bool,
    pub find_rows: Vec<crate::browser::FindRow>,
    pub downloading: Option<f32>,
    /// Whether Clean Up has loose tabs to sort.
    pub cleanable: bool,
    pub compact: bool,
    pub original_logo: bool,
    pub quick_links: Option<(std::rc::Rc<Vec<browser_core::quick_links::QuickLink>>, bool)>,
    pub link_peek: Option<PeekItem>,
    pub mini_window: Option<PeekItem>,
    /// The recent-tab switcher's cards (tab, host and title) and the selected one.
    pub switcher: Option<(Vec<SwitcherCard>, usize)>,
    /// The gestures bar while this window shows it: how many tabs the deck holds and the active
    /// tab's card.
    pub gestures: Option<(usize, Option<SwitcherCard>)>,
    /// The open tab deck's cards and the selected one.
    pub deck: Option<(Vec<SwitcherCard>, usize)>,
    pub fullscreen: bool,
    pub devtools: bool,
    pub responsive: Option<devkit::responsive::Preset>,
    pub json: Option<std::rc::Rc<devkit::json_view::Tree>>,
    /// The active tab's source (View Page Source) and whether it was cut.
    pub source: Option<(std::rc::Rc<str>, bool)>,
    pub local_servers: Option<Vec<u16>>,
    /// The mini-player: its tab, title and whether it plays.
    pub media: Option<(TabKey, String, bool)>,
    pub media_polls: bool,
    pub meet: Option<(TabKey, Vec<(String, String)>)>,
    /// The sidebar holds the address field (`Browser::sidebar_chrome`).
    pub chrome: bool,
    /// Groups and folders as cards.
    pub cards: bool,
    pub tile_shape: browser_core::prefs::TileShape,
    /// A space without a tab or folder, whose sidebar shows a hint in place of the rule and Tidy.
    pub empty: bool,
    /// Sleeping tabs greyed out with a moon.
    pub dim: bool,
    pub chats: Option<Vec<browser_core::sidebar::ChatRow>>,
    /// The profile whose sidebar shows today's events.
    pub calendar: Option<store::Id>,
    pub bookmark_bar: Option<Vec<browser_core::bookmarks::BarItem>>,
    pub bookmarks: Option<Vec<browser_core::bookmarks::SidebarRow>>,
    pub bookmarks_open: bool,
    /// The footer's profile: its id while it can be edited, name and colour.
    pub avatar: Option<(Option<Id>, String, String)>,
}

pub fn tab_label(tab: &Tab, b: &Browser, key: TabKey) -> String {
    let page = b.pages.get(&key);
    let title = page.map(|p| p.title.as_str()).filter(|t| !t.is_empty()).unwrap_or(&tab.title);
    let custom = (!tab.custom_title.is_empty()).then_some(tab.custom_title.as_str());
    let url = page.map(|p| p.url.as_str()).filter(|u| !u.is_empty()).unwrap_or(&tab.url);
    let url = if url.is_empty() || url == crate::browser::START_URL { "New Tab" } else { url };
    let untitled = || url::Url::parse(url).ok().and_then(|u| browser_core::command::file_name(&u)).unwrap_or_else(|| url.to_owned());
    custom.or((!title.is_empty()).then_some(title)).map_or_else(untitled, str::to_owned)
}

fn space_label(b: &Browser, ix: usize) -> String {
    let s = &b.model.spaces[ix];
    if s.private {
        return if Some(s.space.id) == b.model.burner { "Burner".into() } else { "Private".into() };
    }
    let profile = b.core.disk.profile(s.space.profile_id).map(|p| p.name).unwrap_or_default();
    format!("{} · {}", profile, s.space.name)
}

/// Which tabs a list shows: those in `folder` and `group`, of `kind` when given.
#[derive(Clone, Copy)]
struct Zone {
    folder: Option<Id>,
    group: Option<Id>,
    kind: Option<TabKind>,
}

impl Zone {
    fn of(kind: TabKind) -> Zone {
        Zone { folder: None, group: None, kind: Some(kind) }
    }
}

fn tab_rows(b: &Browser, heavy: &HashSet<TabKey>, zone: Zone, depth: usize, rows: &mut Vec<Row>) {
    let mut list = Vec::new();
    tab_list(b, heavy, zone, depth, &mut list);
    let keys: Vec<TabKey> = list.iter().filter_map(|r| if let RowKind::Tab(k) = r.kind { Some(k) } else { None }).collect();
    let pane = |key| list.iter().find(|r| r.kind == RowKind::Tab(key)).cloned();
    for (row, &key) in list.iter().zip(&keys) {
        match b.splits.entry(key, &keys).as_deref() {
            None => {}
            Some([_]) => rows.push(row.clone()),
            Some(panes) => {
                let panes: Vec<Row> = panes.iter().filter_map(|k| pane(*k)).collect();
                let (active, loading) = (panes.iter().any(|p| p.active), panes.iter().any(|p| p.loading));
                rows.push(Row { kind: RowKind::Split(key), active, loading, panes, ..row.clone() });
            }
        }
    }
}

/// The strip's rows, empty at the side, and the pinned rows under the start card.
fn strip_rows(b: &Browser, heavy: &HashSet<TabKey>) -> (Vec<Row>, Vec<Row>) {
    let strip = browser_core::sidebar::strip(&b.model);
    let muted = b.muted_sites();
    let row = |k: &TabKey, pinned: bool| Some(Row { pinned, ..tab_row(b, heavy, b.model.tab(*k)?, 0, &muted) });
    let start = strip.start_pins().iter().filter_map(|k| row(k, true)).collect();
    if !b.tabs_on_top() {
        return (Vec::new(), start);
    }
    (strip.pinned.iter().filter_map(|k| row(k, true)).chain(strip.tabs.iter().filter_map(|k| row(k, false))).collect(), start)
}

fn tab_list(b: &Browser, heavy: &HashSet<TabKey>, zone: Zone, depth: usize, rows: &mut Vec<Row>) {
    let mut tabs: Vec<&Tab> =
        b.model.tabs.iter().filter(|t| t.folder_id == zone.folder && t.group_id == zone.group && zone.kind.is_none_or(|k| t.kind == k)).collect();
    tabs.sort_by_key(|t| t.position);
    let muted = if tabs.is_empty() { Vec::new() } else { b.muted_sites() };
    for tab in tabs {
        rows.push(tab_row(b, heavy, tab, depth, &muted));
    }
}

fn tab_row(b: &Browser, heavy: &HashSet<TabKey>, tab: &Tab, depth: usize, muted: &[String]) -> Row {
    let key = b.model.key(tab);
    let url = b.pages.get(&key).map(|p| p.url.as_str()).filter(|u| !u.is_empty()).unwrap_or(&tab.url);
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
    Row {
        kind: RowKind::Tab(key),
        label: tab_label(tab, b, key),
        icon: String::new(),
        burner: b.model.burner_shown(),
        heavy: heavy.contains(&key),
        asleep: b.model.active != Some(key) && !b.elsewhere.contains(&key) && !b.model.lifecycle.live().any(|k| k == key),
        loading: b.pages.get(&key).is_some_and(|p| p.loading),
        playing: b.playing.contains(&key),
        muted: b.muted_with(key, muted),
        split: b.splits.contains(key).then(|| b.in_split(key)),
        host,
        depth,
        active: b.model.active == Some(key),
        pinned: tab.kind == TabKind::Pinned,
        open: false,
        panes: Vec::new(),
        color: 0,
        unread: b.pref(browser_core::prefs::UNREAD_DOTS) && b.model.unread(key),
        drift: b.return_url(key).and_then(|u| u.host_str().map(str::to_owned)),
        summary: None,
    }
}

fn folder_rows(b: &Browser, heavy: &HashSet<TabKey>, parent: Option<Id>, depth: usize, rows: &mut Vec<Row>) {
    let mut folders: Vec<&Folder> = b.model.folders.iter().filter(|f| f.parent_id == parent).collect();
    folders.sort_by_key(|f| f.position);
    let card = depth == 0 && b.pref(browser_core::prefs::SIDEBAR_CARDS);
    for folder in folders {
        let open = b.model.expanded.contains(&folder.id);
        let mut inner = Vec::new();
        if open {
            folder_rows(b, heavy, Some(folder.id), depth + 1, &mut inner);
            tab_rows(b, heavy, Zone { folder: Some(folder.id), group: None, kind: None }, depth + 1, &mut inner);
        }
        let summary =
            (card && !open).then(|| hosts(browser_core::sidebar::folder_summary(&b.model, &browser_core::tabs::folder_tree(&b.model.folders, folder.id))));
        let panes = if card { std::mem::take(&mut inner) } else { Vec::new() };
        rows.push(Row {
            kind: RowKind::Folder(folder.id),
            label: folder.name.clone(),
            icon: folder.icon.clone(),
            host: String::new(),
            depth,
            active: false,
            pinned: false,
            open,
            burner: false,
            heavy: false,
            asleep: false,
            loading: false,
            playing: false,
            muted: false,
            split: None,
            panes,
            color: 0,
            unread: false,
            drift: None,
            summary,
        });
        rows.append(&mut inner);
    }
}

fn hosts((urls, count): (Vec<String>, usize)) -> (Vec<String>, usize) {
    (urls.iter().map(|u| crate::ui::host_of(u)).collect(), count)
}

fn group_rows(b: &Browser, heavy: &HashSet<TabKey>, rows: &mut Vec<Row>) {
    let cards = b.pref(browser_core::prefs::SIDEBAR_CARDS);
    let mut groups: Vec<&Group> = b.model.groups.iter().collect();
    groups.sort_by_key(|g| g.position);
    for group in groups {
        let mut panes = Vec::new();
        tab_rows(b, heavy, Zone { group: Some(group.id), ..Zone::of(TabKind::Ephemeral) }, 0, &mut panes);
        if group.collapsed {
            panes.retain(|r| r.active);
        }
        rows.push(Row {
            kind: RowKind::Group(group.id),
            label: group.name.clone(),
            host: String::new(),
            depth: 0,
            active: false,
            pinned: b.model.top_group() == Some(group.id),
            open: !group.collapsed,
            burner: false,
            heavy: false,
            asleep: false,
            loading: false,
            playing: false,
            muted: false,
            split: None,
            panes,
            color: browser_core::tabs::group_color(group, &tarn_nsh_shared::theme::PROFILE_COLORS),
            icon: group.icon.clone(),
            unread: false,
            drift: None,
            summary: (cards && group.collapsed).then(|| hosts(browser_core::sidebar::group_summary(&b.model, group.id))),
        });
    }
}

#[cfg(test)]
pub fn rows(b: &Browser) -> Vec<Row> {
    rows_with(b, &b.heavy_tabs())
}

fn rows_with(b: &Browser, heavy: &HashSet<TabKey>) -> Vec<Row> {
    let mut rows = Vec::new();
    tab_rows(b, heavy, Zone::of(TabKind::Pinned), 0, &mut rows);
    folder_rows(b, heavy, None, 0, &mut rows);
    let mut groups = Vec::new();
    group_rows(b, heavy, &mut groups);
    rows.extend(groups.extract_if(.., |r| r.pinned));
    if b.tabs_on_top() {
        rows.append(&mut groups);
    }
    tab_rows(b, heavy, Zone::of(TabKind::Ephemeral), 0, &mut rows);
    rows.append(&mut groups);
    rows
}

#[cfg(test)]
pub fn tiles(b: &Browser) -> Vec<Row> {
    tiles_with(b, &b.heavy_tabs())
}

fn tiles_with(b: &Browser, heavy: &HashSet<TabKey>) -> Vec<Row> {
    let mut tiles = Vec::new();
    tab_list(b, heavy, Zone::of(TabKind::Tile), 0, &mut tiles);
    tiles
}

pub fn views(b: &Browser, shown: bool) -> Vec<ViewItem> {
    let panes = b.shown_split().filter(|_| !b.page_fullscreen.is_on()).map(|s| s.panes().to_vec()).unwrap_or_default();
    let lists = b.lists();
    let sort_downloads = !b.setting_off(crate::browser::pages::SORT_DOWNLOADS);
    let youtube = b.setting_on(shield::groups::YOUTUBE_SETTING);
    let commands = b.model.assistant_commands(&b.core);
    let mut keys: Vec<TabKey> = b.model.lifecycle.live().filter(|k| b.model.tab(*k).is_some()).collect();
    keys.sort_by_key(|k| k.id);
    let mut site = HashMap::new();
    let muted = b.muted_sites();
    let gestures = b.pref(browser_core::prefs::GESTURES);
    keys.into_iter()
        .map(|key| {
            let page = b.pages.get(&key);
            let profile = b.model.profile_of(&b.core, key);
            let (styles, theme_styles, site_scripts, zaps) = site
                .entry((key.private, profile))
                .or_insert_with(|| (b.styles(key), b.theme_styles(key), b.site_scripts_in(key.private, profile), b.zaps(key)))
                .clone();
            ViewItem {
                key,
                born: b.model.lifecycle.born(key).unwrap_or_default(),
                profile: b.store_prop(key),
                level: page.map(|p| p.level).unwrap_or_default().as_str().to_owned(),
                levels: b.levels(key),
                lists: lists.clone(),
                filtered: !page.is_some_and(|p| p.paused),
                blocking: b.blocking(key),
                styles,
                theme_styles,
                site_scripts,
                zaps,
                sort_downloads,
                youtube,
                inspectable: b.inspectable(key),
                load: page.and_then(|p| p.load.clone()),
                link: page.is_some_and(|p| p.link),
                file: page.is_some_and(|p| p.file),
                muted: b.muted_with(key, &muted),
                gestures,
                assistant: page.and_then(|p| b.model.assistant_menu_for(&b.core, commands.as_ref(), &p.url)).map_or(Value::Null, Value::from),
                extension_menu: b.extension_menu(key),
                agent_sites: b.agent_gate(key).map_or(Value::Null, Value::from),
                extensions: b.model.agent_profile.is_none(),
                opener: page.and_then(|p| p.opener).map(view_tab).unwrap_or_default(),
                active: shown && (b.model.active == Some(key) || panes.contains(&key)),
                pane: panes.iter().position(|k| *k == key).filter(|_| shown),
            }
        })
        .collect()
}

const PEEK_TAB: &str = "-peek";
/// A mini window's view belongs to no tab, so `tab_key` reads none from it; its downloads belong
/// to the profile it names (`mini_owner`).
const MINI_TAB: &str = "-mini-";

pub fn mini_owner(tab: &str) -> Option<(bool, store::Id)> {
    let (private, rest) = tab.split_once(MINI_TAB)?;
    let profile = rest.split_once('-').map_or(rest, |(profile, _)| profile);
    Some((private.parse().ok()?, profile.parse().ok()?))
}

pub fn view_tab(key: TabKey) -> String {
    format!("{}-{}", key.private, key.id)
}

/// The tab name of the link peek's or mini window's view.
pub fn peek_tab(b: &Browser) -> Option<String> {
    let peek = b.link_peek.as_ref()?;
    Some(match peek.opener {
        Some(opener) => format!("{}{PEEK_TAB}", view_tab(opener)),
        None => format!("{}{MINI_TAB}{}-{}", peek.profile.0, peek.profile.1, b.window().id),
    })
}

pub fn tab_key(tab: &str) -> Option<TabKey> {
    let (private, id) = tab.strip_suffix(PEEK_TAB).unwrap_or(tab).split_once('-')?;
    Some(TabKey { private: private.parse().ok()?, id: id.parse().ok()? })
}

fn peek_item(b: &Browser) -> Option<PeekItem> {
    let peek = b.link_peek.as_ref()?;
    let (private, profile) = (peek.profile.0, Some(peek.profile.1));
    let (host, insecure) = url::Url::parse(&peek.url).ok().map(|u| browser_core::command::address(&u)).unwrap_or_default();
    let view = ViewItem {
        key: peek.opener.unwrap_or(TabKey { private, id: 0 }),
        born: 0,
        profile: b.store_prop_in(private, profile),
        level: peek.level.as_str().to_owned(),
        levels: b.levels_in(private, profile),
        lists: b.lists(),
        filtered: !peek.opener.and_then(|k| b.pages.get(&k)).is_some_and(|p| p.paused),
        blocking: b.blocking_in(private, profile),
        styles: b.styles_in(private, profile),
        theme_styles: b.theme_styles_in(private, profile),
        site_scripts: b.site_scripts_in(private, profile),
        zaps: b.zaps_in(private, profile),
        sort_downloads: !b.setting_off(crate::browser::pages::SORT_DOWNLOADS),
        youtube: b.setting_on(shield::groups::YOUTUBE_SETTING),
        inspectable: b.developer() || b.is_dev_profile(private, profile),
        load: Some(peek.load.clone()),
        link: peek.link,
        file: false,
        muted: false,
        gestures: b.pref(browser_core::prefs::GESTURES),
        assistant: Value::Null,
        extension_menu: Value::Null,
        agent_sites: b.agent_sites.clone().filter(|_| b.model.agent_profile.is_some()).map_or(Value::Null, Value::from),
        extensions: b.model.agent_profile.is_none(),
        opener: peek.opener.map(view_tab).unwrap_or_default(),
        active: true,
        pane: None,
    };
    let tab = peek_tab(b)?;
    let auth_redirect = peek.auth.as_ref().map_or(Value::Null, |(_, redirect)| Value::from(redirect.clone()));
    Some(PeekItem {
        view,
        tab,
        title: browser_core::text::bounded_title(&peek.title),
        host,
        insecure,
        auth_redirect,
        prompt: peek.prompt.clone(),
        summary: b.peek_summary_origin().is_some(),
    })
}

#[cfg(test)]
pub fn snapshot(b: &Browser, web_shown: bool) -> Snapshot {
    snapshot_with(b, web_shown, &b.heavy_tabs())
}

pub fn snapshot_with(b: &Browser, web_shown: bool, heavy: &HashSet<TabKey>) -> Snapshot {
    let key = b.model.active;
    let page = b.active_page().cloned().unwrap_or_default();
    let host = b.site_host().unwrap_or_default();
    let show_bar = b.pref(browser_core::prefs::BOOKMARK_BAR);
    let marks = if show_bar || !host.is_empty() { b.bookmarks() } else { Vec::new() };
    let (link_peek, mini_window) = match peek_item(b) {
        Some(peek) if b.mini_window() => (None, Some(peek)),
        peek => (peek.filter(|_| web_shown), None),
    };
    let profile_id = b.model.profile().map(|p| p.1);
    let private = b.model.private();
    let profile_row = b.model.current_space().filter(|s| !s.private).and_then(|s| b.core.disk.profile(s.space.profile_id).ok());
    let overridden = profile_id.is_some_and(|p| b.core.has_override(private, p, &host));
    let split = b.shown_split().filter(|_| !b.page_fullscreen.is_on());
    let blank = key.is_some() && split.is_none() && (page.url.is_empty() || page.url == crate::browser::START_URL) && page.error.is_none();
    let (strip, start_pins) = strip_rows(b, heavy);
    Snapshot {
        spaces: (0..b.model.spaces.len())
            .map(|ix| {
                let s = &b.model.spaces[ix];
                let label = space_label(b, ix);
                SpaceItem {
                    ix,
                    name: if s.private { label.clone() } else { s.space.name.clone() },
                    label,
                    current: ix == b.model.space_ix,
                    icon: s.space.icon.clone(),
                    color: s.space.color.clone(),
                    private: s.private,
                    shown: b.model.space_shown(ix),
                }
            })
            .collect(),
        space_dots: browser_core::sidebar::space_dots(&b.model, browser_core::sidebar::SPACE_DOTS_TARGETS, |_| true),
        profile: b.model.current_space().map(|_| space_label(b, b.model.space_ix)).unwrap_or_default(),
        profile_color: profile_row.map(|p| p.color).unwrap_or_default(),
        space_name: b.model.current_space().map(|s| if s.private { space_label(b, b.model.space_ix) } else { s.space.name.clone() }).unwrap_or_default(),
        space_icon: b.model.current_space().map(|s| s.space.icon.clone()).unwrap_or_default(),
        space: b.model.current_space().map(|s| (s.private, s.space.id)),
        blank,
        opening: blank && page.opening,
        tab: key.is_some(),
        secure: !page.url.starts_with("http:"),
        private,
        rows: rows_with(b, heavy),
        strip,
        start_pins,
        tabs_top: b.tabs_on_top(),
        tiles: tiles_with(b, heavy),
        views: views(b, web_shown && !blank),
        split: split.filter(|_| web_shown).map(|s| split_view(b, s)),
        url: page.url.clone(),
        title: page.title.clone(),
        can_back: page.can_back,
        can_forward: page.can_forward,
        loading: page.loading,
        level: page.level.as_str().to_owned(),
        overridden,
        site_total: b.model.active_profile(&b.core).zip(url::Url::parse(&page.url).ok()).map_or(0, |((private, p), url)| b.core.site_stopped(private, p, &url)),
        bookmarked: !host.is_empty() && browser_core::bookmarks::find(&marks, &page.url).is_some(),
        host,
        zoom: if page.zoom > 0.0 { page.zoom } else { 1.0 },
        found: page.found,
        error: page.error.clone(),
        hung: b.hung(),
        blocked: page.blocked.clone(),
        cert: page.cert.clone(),
        https: page.https.clone(),
        prompt: page.prompts.front().cloned(),
        notice: b.notice.clone(),
        agent: b.agent_banner.clone(),
        folders: b.model.folders.iter().map(|f| (f.id, f.name.clone())).collect(),
        toast: b.toast().cloned(),
        toasts_behind: b.toasts_behind(),
        link: b
            .hovered_link
            .get()
            .filter(|(key, _)| {
                !b.pages.get(key).is_some_and(|p| p.blocked.is_some() || p.cert.is_some() || p.https.is_some())
                    && !b.json_pages.contains_key(key)
                    && !b.source_pages.contains_key(key)
            })
            .map(|(key, text)| (key, text.to_owned())),
        reader: b.reader.clone().filter(|r| Some(r.key) == key),
        article: key.is_some_and(|k| b.articles.contains(&k)),
        burner: b.model.burner_shown(),
        find_rows: b.find_rows.clone(),
        downloading: downloading(b),
        cleanable: browser_core::sidebar::cleanable(&b.model),
        compact: b.compact_toolbar() || b.pref(browser_core::prefs::SIDEBAR_TOOLBAR),
        original_logo: b.pref(browser_core::prefs::ORIGINAL_LOGO),
        quick_links: b.pref(browser_core::quick_links::SHOW).then(|| (b.core.quick_links(b.model.profile()), b.core.quick_links_editable(b.model.profile()))),
        link_peek,
        mini_window,
        switcher: b.switcher.as_ref().filter(|open| open.shown).map(|open| (open.order.iter().map(|k| card(b, *k)).collect(), open.index)),
        gestures: b.gestures_bar().then(|| (b.deck_order().len(), b.model.active.map(|k| card(b, k)))),
        deck: b.deck.map(|d| {
            let cards: Vec<SwitcherCard> = b.deck_order().into_iter().map(|k| card(b, k)).collect();
            let selected = d.selected.min(cards.len().saturating_sub(1));
            (cards, selected)
        }),
        fullscreen: b.page_fullscreen.is_on(),
        devtools: b.devtools_on(),
        responsive: b.responsive_preset(),
        json: b.active_json(),
        source: b.active_source(),
        local_servers: b.local_servers.clone(),
        media: b.mini_player(),
        media_polls: b.player.polls(),
        meet: b.meet_chat(),
        chrome: b.sidebar_chrome(),
        cards: b.pref(browser_core::prefs::SIDEBAR_CARDS),
        tile_shape: browser_core::prefs::TileShape::new(b.pref(browser_core::prefs::SMALL_TILES), b.pref(browser_core::prefs::WIDE_TILES)),
        empty: browser_core::sidebar::space_empty(&b.model),
        dim: b.pref(browser_core::prefs::DIM_SLEEPING),
        chats: b.sidebar_chats(),
        calendar: b.calendar_profile(),
        bookmark_bar: show_bar.then(|| browser_core::bookmarks::bar_items(&marks)),
        bookmarks: b.sidebar_bookmarks(),
        bookmarks_open: b.bookmarks_open,
        avatar: b.model.current_space().and_then(|s| {
            let profile = b.core.store(s.private).profile(s.space.profile_id).ok()?;
            Some(((!s.private).then_some(profile.id), profile.name, profile.color))
        }),
    }
}

fn split_view(b: &Browser, split: &browser_core::split::Split<TabKey>) -> SplitView {
    let panes = split
        .panes()
        .iter()
        .map(|key| {
            let url = b.pages.get(key).map(|p| p.url.as_str()).filter(|u| !u.is_empty()).or(b.model.tab(*key).map(|t| t.url.as_str())).unwrap_or_default();
            Pane {
                key: *key,
                title: b.model.tab(*key).map(|t| tab_label(t, b, *key)).unwrap_or_default(),
                host: url::Url::parse(url).ok().map(|u| browser_core::command::address(&u).0).unwrap_or_default(),
                focused: b.model.active == Some(*key),
            }
        })
        .collect();
    SplitView { panes, layout: split.layout(), dividers: split.dividers() }
}

fn downloading(b: &Browser) -> Option<f32> {
    let running: Vec<_> = b.downloads.iter().filter(|d| d.state == "started").collect();
    if running.is_empty() {
        return None;
    }
    let (done, total) = running.iter().filter_map(|d| Some((d.done, d.total?))).fold((0u64, 0u64), |(a, b), (d, t)| (a + d, b + t));
    Some(if total > 0 { (done as f32 / total as f32).min(1.0) } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_list_pinned_then_folders_then_tabs_and_views_follow_the_live_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        b.set_pref(browser_core::prefs::SIDEBAR_CARDS, false);
        let pinned = b.model.active.unwrap();
        b.pin_toggle(pinned);
        b.new_folder(None);
        let folder = b.model.folders[0].id;
        let inside = b.new_tab("https://in.test/").unwrap();
        b.move_to_folder(inside, folder);
        let loose = b.new_tab("https://loose.test/").unwrap();
        let rows = rows(&b);
        let kinds: Vec<_> = rows.iter().map(|r| (r.kind.clone(), r.depth)).collect();
        assert_eq!(kinds, [(RowKind::Tab(pinned), 0), (RowKind::Folder(folder), 0), (RowKind::Tab(inside), 1), (RowKind::Tab(loose), 0)]);
        assert_eq!(rows[3].label, "https://loose.test/");
        assert!(rows[3].active);
        b.toggle_folder(folder);
        assert_eq!(super::rows(&b).len(), 3);
        let snap = snapshot(&b, true);
        assert_eq!(snap.views.iter().filter(|v| v.active).count(), 1);
        assert!(snapshot(&b, false).views.iter().all(|v| !v.active));
        assert_eq!(snap.views.len(), 3);
        assert!(snap.views.iter().all(|v| v.levels["*"] == "standard" && v.lists.len() == shield::groups::SETTINGS.len()));
        assert!(snap.views.iter().all(|v| v.youtube), "Block YouTube ads defaults on");
        b.toggle_setting(shield::groups::YOUTUBE_SETTING);
        assert!(snapshot(&b, true).views.iter().all(|v| !v.youtube));
        b.toggle_setting(shield::groups::YOUTUBE_SETTING);
        assert_eq!(snap.space_name, "Home");
        assert!(!snap.blank && snap.secure, "the active tab shows https://loose.test/");
    }

    #[test]
    fn a_start_tab_is_opening_only_while_its_typed_load_is_in_flight() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let key = b.model.active.unwrap();
        let event = |b: &mut Browser, name: &str, url: &str| b.on_event(key, name, &serde_json::json!({ "url": url, "title": "" }));
        let opening = |b: &Browser| {
            let snap = snapshot(b, true);
            (snap.blank, snap.opening)
        };
        assert_eq!(opening(&b), (true, false), "a start tab opens nothing");
        b.navigate_in("https://typed.test/", false);
        event(&mut b, "started", "");
        event(&mut b, "finished", "about:blank");
        assert_eq!(opening(&b), (true, true), "the new view's own about:blank does not end the typed load");
        assert_eq!(b.core.store(key.private).tab(key.id).unwrap().url, "https://typed.test/", "nor does it replace the address a restart restores");
        event(&mut b, "committed", "https://typed.test/");
        assert_eq!(opening(&b), (false, false));
        event(&mut b, "committed", "about:blank");
        assert_eq!(opening(&b), (true, false), "Back to the start page is the start page again");
        for end in ["stopped", "failed", "blocked"] {
            b.navigate_in("https://typed.test/", false);
            assert!(opening(&b).1);
            event(&mut b, end, "https://typed.test/");
            assert!(!b.pages[&key].opening, "a typed load that ends with {end} is no longer opening");
        }
        b.navigate_in("https://typed.test/", false);
        b.stop();
        assert!(!opening(&b).1, "Stop ends the typed load");
    }

    #[test]
    fn with_every_toolbar_folders_are_cards_and_loose_tabs_come_before_groups() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let first = b.model.active.unwrap();
        b.new_folder(None);
        let folder = b.model.folders[0].id;
        let inside = b.new_tab("https://in.test/").unwrap();
        b.move_to_folder(inside, folder);
        let grouped = b.new_tab("https://g.test/").unwrap();
        let group = b.new_group(Some(grouped)).unwrap();
        let loose = b.new_tab("https://loose.test/").unwrap();
        let rows = rows(&b);
        let kinds: Vec<_> = rows.iter().map(|r| r.kind.clone()).collect();
        assert_eq!(kinds, [RowKind::Folder(folder), RowKind::Tab(loose), RowKind::Tab(first), RowKind::Group(group)]);
        b.set_pref(browser_core::prefs::SIDEBAR_TOOLBAR, false);
        assert_eq!(super::rows(&b).iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), kinds, "the Classic toolbar keeps the same sidebar");
        let card = &rows[0];
        assert_eq!((card.panes.len(), card.panes[0].depth), (1, 1));
        b.toggle_folder(folder);
        assert_eq!(super::rows(&b)[0].summary, Some((vec!["in.test".to_owned()], 1)));
        b.toggle_group(group);
        assert_eq!(super::rows(&b).last().unwrap().summary, Some((vec!["g.test".to_owned()], 1)));
    }

    #[test]
    fn in_card_mode_only_a_top_folder_is_a_card_and_its_subfolders_are_rows_one_level_deeper() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        b.new_folder(None);
        let top = b.model.folders[0].id;
        b.new_folder(Some(top));
        let sub = b.model.folders.iter().find(|f| f.parent_id == Some(top)).unwrap().id;
        b.new_folder(Some(sub));
        let subsub = b.model.folders.iter().find(|f| f.parent_id == Some(sub)).unwrap().id;
        let inside = b.new_tab("https://in.test/").unwrap();
        b.move_to_folder(inside, subsub);
        for id in [top, sub, subsub] {
            if !b.model.expanded.contains(&id) {
                b.toggle_folder(id);
            }
        }
        let rows = rows(&b);
        assert_eq!(rows[0].kind, RowKind::Folder(top));
        assert!(rows.iter().skip(1).all(|r| !matches!(r.kind, RowKind::Folder(_))), "subfolders sit inside the top card");
        let inner: Vec<_> = rows[0].panes.iter().map(|r| (r.kind.clone(), r.depth, r.panes.len(), r.summary.is_some())).collect();
        assert_eq!(inner, [(RowKind::Folder(sub), 1, 0, false), (RowKind::Folder(subsub), 2, 0, false), (RowKind::Tab(inside), 3, 0, false)]);
        b.toggle_folder(sub);
        assert_eq!(super::rows(&b)[0].panes.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), [RowKind::Folder(sub)]);
    }

    #[test]
    fn the_snapshot_counts_what_shield_stopped_on_the_site_and_marks_playing_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = Browser::open(dir.path());
        let key = b.model.active.unwrap();
        b.on_event(key, "committed", &serde_json::json!({ "url": "https://c.test/" }));
        assert_eq!(snapshot(&b, true).site_total, 0);
        b.on_event(key, "shielded", &serde_json::json!({ "kind": "https_upgrade", "url": "https://c.test/" }));
        b.on_event(key, "playing", &serde_json::json!({ "playing": true }));
        let snap = snapshot(&b, true);
        assert_eq!((snap.host.as_str(), snap.site_total), ("c.test", 1));
        assert!(snap.rows.iter().any(|r| r.kind == RowKind::Tab(key) && r.playing));
    }
}
