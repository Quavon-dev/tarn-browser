// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser as the SwiftUI app sees it: the same core, tab model, Shield and history the
//! desktop shell drives, behind commands that answer with a snapshot of what to show.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::Receiver;

use browser_core::command::{ENGINES, Input, classify_input, display_title, engine_key};
use browser_core::layout::TabPlacement;
use browser_core::tabs::{Model, TabKey};
use serde_json::{Value, json};
use shield::ShieldLevel;
use shield::groups::GROUPS;
use store::{Id, TabKind};
use url::Url;

use crate::data::Data;
use crate::filters::{self, Group, Msg, PAUSABLE};

pub type Core = browser_core::Core<Data>;

/// Pages kept live at once; the rest sleep and reload when shown.
const LIVE_TABS: usize = 6;

/// One list of the space: Favorites tiles, pinned tabs or tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Tiles,
    Pinned,
    Tabs,
}

impl Zone {
    fn parse(s: &str) -> Option<Zone> {
        match s {
            "tiles" => Some(Zone::Tiles),
            "pinned" => Some(Zone::Pinned),
            "tabs" => Some(Zone::Tabs),
            _ => None,
        }
    }

    fn kind(self) -> TabKind {
        match self {
            Zone::Tiles => TabKind::Tile,
            Zone::Pinned => TabKind::Pinned,
            Zone::Tabs => TabKind::Ephemeral,
        }
    }
}

/// What the app keeps per tab between its page's events.
#[derive(Default)]
struct Live {
    /// The history visit the page's current address recorded, for its later title.
    visit: Option<Id>,
    /// An address the user typed, recorded as typed when it commits.
    typed: Option<String>,
    /// The host of a plain-HTTP load the level's rules upgrade, counted when the page commits.
    upgraded: Option<String>,
}

pub struct Browser {
    pub core: Core,
    model: Model,
    live: HashMap<TabKey, Live>,
    /// Closed tabs, newest last: private, space, address.
    closed: Vec<(bool, Id, String)>,
    filters: Option<Receiver<Msg>>,
    groups: Vec<Group>,
    inputs: Option<shield::groups::Inputs>,
    filter_version: Option<u64>,
    filter_error: Option<String>,
    /// Whether the worker has read the cached bundle, so a page loads with its lists.
    filters_read: bool,
}

fn now() -> i64 {
    browser_core::now()
}

fn host_of(url: &str) -> String {
    Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

/// A space's colour: its own colour name's hue, else one taken from its name.
fn space_hue(space: &store::Space) -> f32 {
    match space.color.as_str() {
        "blue" => 255.0,
        "purple" => 300.0,
        "pink" => 350.0,
        "red" => 25.0,
        "orange" => 55.0,
        "yellow" => 90.0,
        "green" => 145.0,
        "teal" | "mint" => 182.0,
        _ => (space.name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360) as f32,
    }
}

fn level_name(l: ShieldLevel) -> &'static str {
    match l {
        ShieldLevel::Standard => "standard",
        ShieldLevel::Strict => "strict",
        ShieldLevel::Lockdown => "lockdown",
    }
}

fn parse_level(s: &str) -> Option<ShieldLevel> {
    match s {
        "standard" => Some(ShieldLevel::Standard),
        "strict" => Some(ShieldLevel::Strict),
        "lockdown" => Some(ShieldLevel::Lockdown),
        _ => None,
    }
}

fn key_of(v: &Value) -> Option<TabKey> {
    Some(TabKey { private: v.get("private")?.as_bool()?, id: v.get("id")?.as_i64()? })
}

fn key_json(k: TabKey) -> Value {
    json!({ "id": k.id, "private": k.private })
}

/// The rules Tarn adds for a level by itself (HTTPS upgrades, private-network blocking), under
/// an identifier that changes with their content.
fn builtin(level: ShieldLevel) -> (String, String) {
    let json = shield::rules::builtin_rules(&level.policy());
    (format!("tarn-builtin-{}-{}", level_name(level), shield::groups::hex(shield::lists::fingerprint(&[&json]))), json)
}

impl Browser {
    pub fn open(dir: &Path) -> Browser {
        let core = Core::open(dir, false);
        let mut model = Model::new(LIVE_TABS);
        model.reload_spaces(&core);
        let ix = model.launch_space(&core, &store::SavedWindow::default());
        model.switch_space(&core, ix);
        let mut b = Browser {
            core,
            model,
            live: HashMap::new(),
            closed: Vec::new(),
            filters: None,
            groups: vec![filters::builtin_youtube()],
            inputs: None,
            filter_version: None,
            filter_error: None,
            filters_read: false,
        };
        if let Some(key) = b.model.pick(|_| false) {
            b.model.active = Some(key);
        }
        b.open_current_profile();
        b
    }

    /// Starts loading filter lists: the cached bundle, then updates while the switch is on.
    pub fn start_filters(&mut self, dir: &Path, fetch: filters::Fetch, wake: impl Fn() + Send + 'static) {
        self.filters = Some(filters::start(dir.join("filters"), self.filter_updates(), fetch, wake));
    }

    fn filter_updates(&self) -> bool {
        self.core.disk.setting(shield::update::SETTING).ok().flatten().as_deref() != Some("off")
    }

    fn open_current_profile(&self) {
        if let Some((private, id)) = self.model.profile() {
            self.core.open_profile(private, id, || std::rc::Rc::new(|_| {}));
        }
    }

    fn profile_of(&self, key: TabKey) -> Option<(bool, Id)> {
        self.model.profile_of(&self.core, key).map(|id| (key.private, id))
    }

    fn setting(&self, name: &str) -> Option<String> {
        self.core.disk.setting(&format!("ios.{name}")).ok().flatten()
    }

    fn flag(&self, name: &str, default: bool) -> bool {
        self.setting(name).map_or(default, |v| v == "on")
    }

    fn set_setting(&self, name: &str, value: &str) {
        self.core.disk.set_setting(&format!("ios.{name}"), value).ok();
    }

    fn search_engine(&self) -> usize {
        let Some((private, id)) = self.model.profile() else { return 0 };
        let name = self.core.store(private).setting(&engine_key(private, id)).ok().flatten();
        name.and_then(|n| ENGINES.iter().position(|e| e.name == n)).unwrap_or(0)
    }

    /// The profile level of the current space.
    fn level(&self) -> ShieldLevel {
        self.model.profile().and_then(|(private, id)| self.core.store(private).profile(id).ok()).map(|p| p.shield_level).unwrap_or_default()
    }

    /// What typing `q` opens: an address without the tracking parameters its level strips, a
    /// bang's site, else a search. `count` puts the parameters taken out on the site's Shield, for
    /// an address that opens; suggestions only show it.
    fn to_url(&self, q: &str, count: bool) -> Option<String> {
        match classify_input(q, &ENGINES[self.search_engine()], true, self.model.private())? {
            Input::Navigate(u) if count => Some(self.core.clean_counted_url(self.model.profile(), u).to_string()),
            Input::Navigate(u) => Some(self.core.clean_user_url(self.model.profile(), u).to_string()),
            Input::Search(u) => Some(u.to_string()),
            _ => None,
        }
    }

    fn tab_json(&self, t: &store::Tab, private: bool) -> Value {
        let key = TabKey { private, id: t.id };
        json!({
            "id": t.id,
            "private": private,
            "title": display_title(&t.custom_title, &t.title, &t.url),
            "url": t.url,
            "host": host_of(&t.url),
            "kind": match t.kind { TabKind::Tile => "tile", TabKind::Pinned => "pinned", TabKind::Ephemeral => "tab" },
            "active": self.model.active == Some(key),
        })
    }

    /// Everything the app shows, in one value.
    pub fn snapshot(&self) -> Value {
        let private = self.model.private();
        let mut tabs: Vec<&store::Tab> = self.model.tabs.iter().collect();
        tabs.sort_by_key(|t| (t.folder_id.is_some(), t.position));
        let list = |kind: TabKind| tabs.iter().filter(|t| t.kind == kind).map(|t| self.tab_json(t, private)).collect::<Vec<_>>();
        let spaces: Vec<Value> = self.model.spaces.iter().map(|s| json!({ "name": s.space.name, "hue": space_hue(&s.space), "private": s.private })).collect();
        json!({
            "spaces": spaces,
            "space": self.model.space_ix,
            "private": private,
            "tiles": list(TabKind::Tile),
            "pinned": list(TabKind::Pinned),
            "tabs": list(TabKind::Ephemeral),
            "active": self.model.active.map(key_json),
            "can_reopen": !self.closed.is_empty(),
            "settings": {
                "engine": self.search_engine(),
                "engines": ENGINES.iter().map(|e| e.name).collect::<Vec<_>>(),
                "level": level_name(self.level()),
                "keep_history": self.flag("keep_history", true),
                "suggestions": self.flag("suggestions", true),
                "filter_updates": self.filter_updates(),
                "theme": self.setting("theme").unwrap_or_else(|| "system".into()),
                "onboarded": self.flag("onboarded", false),
                "collapse_bar": self.flag("collapse_bar", true),
            },
            "filters": {
                "version": self.filter_version,
                "error": self.filter_error,
                "read": self.filters_read || self.filters.is_none(),
            },
        })
    }

    /// Takes a prepared filter bundle when the worker has one; true when something changed.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.filters else { return false };
        let mut changed = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Ready(p) => {
                    *self.core.sets.borrow_mut() = p.sets;
                    *self.core.youtube_script.borrow_mut() = p.youtube;
                    let mut groups = p.groups;
                    if !groups.iter().any(|g| g.name == shield::groups::YOUTUBE_GROUP) {
                        groups.push(filters::builtin_youtube());
                    }
                    self.groups = groups;
                    self.inputs = Some(p.inputs);
                    self.filter_version = Some(p.version);
                    self.filter_error = None;
                }
                Msg::Cached => self.filters_read = true,
                Msg::Failed(e) => self.filter_error = Some(e),
            }
            changed = true;
        }
        changed
    }

    /// Every content rule list a view may need, by identifier, for the app to compile once and
    /// cache: the built-in rules of each level and each group's chunks.
    pub fn rules(&self) -> Value {
        let mut lists: Vec<Value> = [ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown]
            .into_iter()
            .map(builtin)
            .map(|(id, json)| json!({ "id": id, "json": json }))
            .collect();
        for g in &self.groups {
            lists.extend(g.ids().map(|(id, json)| json!({ "id": id, "json": json })));
        }
        json!({ "lists": lists, "youtube": *self.core.youtube_script.borrow() })
    }

    /// The JSON of rule list `id`, converting its group again when the app's compiled copy is gone.
    fn rule_json(&mut self, id: &str) -> Option<String> {
        let ix = self.groups.iter().position(|g| g.ids().any(|(i, _)| i == id))?;
        if self.groups[ix].chunks.is_empty() {
            let inputs = self.inputs.as_ref()?;
            let name = GROUPS.into_iter().find(|n| *n == self.groups[ix].name)?;
            self.groups[ix] = filters::convert(inputs, name);
        }
        self.groups[ix].ids().find(|(i, _)| i == id).and_then(|(_, json)| json.cloned())
    }

    /// What a view showing `url` in tab `key` is built with: its level (JavaScript off at
    /// Lockdown), the rule lists it attaches (a paused site keeps only what pausing never turns
    /// off), its data store, and what the site settings sheet shows.
    pub fn site(&self, key: TabKey, url: &str) -> Value {
        let Some((private, profile)) = self.profile_of(key) else { return Value::Null };
        self.core.open_profile(private, profile, || std::rc::Rc::new(|_| {}));
        let profiles = self.core.profiles.borrow();
        let Some(rt) = profiles.get(&(private, profile)) else { return Value::Null };
        let parsed = Url::parse(url).ok();
        let level = browser_core::site::effective_level(&rt.profile, &rt.overrides, parsed.as_ref());
        let site = parsed.as_ref().map(|u| browser_core::site::site(level, &rt.rules, &self.core.sets, u));
        let filtered = site.as_ref().is_none_or(|s| s.filtered);
        let mut lists = vec![builtin(level).0];
        for g in &self.groups {
            let pausable = PAUSABLE.iter().find(|(n, _)| *n == g.name).is_none_or(|(_, p)| *p);
            if filtered || !pausable {
                lists.extend(g.ids().map(|(id, _)| id));
            }
        }
        let host = parsed.as_ref().and_then(|u| browser_core::site::site_host(u)).unwrap_or_default().to_owned();
        let site_override = if host.is_empty() { None } else { rt.overrides.borrow().get(&host).copied() };
        json!({
            "level": level_name(level),
            "javascript": level.policy().javascript,
            "filtered": filtered,
            "lists": lists,
            "store": rt.data.store,
            "host": host,
            "override": site_override.map(level_name),
            "profile_level": level_name(rt.profile.shield_level),
            "blocked": site.and_then(|s| s.blocked).map(|c| format!("{c:?}")),
            "stopped": parsed.as_ref().and_then(|u| browser_core::shield_card::stopped_chip(self.core.site_stopped(private, profile, u))),
        })
    }

    fn select(&mut self, key: TabKey) {
        if self.model.tab(key).is_none() {
            return;
        }
        self.model.active = Some(key);
        self.model.lifecycle.activate(key);
        self.model.touch(&self.core, key, now());
    }

    /// Opens `url` in a new tab at the top of the tabs and shows it.
    fn new_tab(&mut self, url: &str) -> Option<TabKey> {
        let key = self.model.new_tab(&self.core, url, None, TabPlacement::Top)?;
        self.model.reload_space(&self.core);
        self.live.entry(key).or_default().typed = Some(url.to_owned());
        self.select(key);
        Some(key)
    }

    fn close(&mut self, key: TabKey) {
        let Some(t) = self.model.tab(key).cloned() else { return };
        let next = if self.model.active == Some(key) { self.model.close_neighbour(key, &[key], false) } else { self.model.active };
        if t.kind == TabKind::Ephemeral {
            self.closed.push((key.private, t.space_id, t.url.clone()));
            self.core.store(key.private).delete_tab(key.id).ok();
            self.live.remove(&key);
        }
        self.model.lifecycle.remove(key);
        self.model.reload_space(&self.core);
        self.model.active = None;
        if let Some(n) = next.filter(|n| *n != key) {
            self.select(n);
        }
    }

    fn switch_space(&mut self, ix: usize) {
        if ix >= self.model.spaces.len() || ix == self.model.space_ix {
            return;
        }
        self.model.switch_space(&self.core, ix);
        self.model.active = None;
        if let Some(key) = self.model.pick(|_| false) {
            self.select(key);
        }
        self.open_current_profile();
    }

    fn move_to(&mut self, key: TabKey, zone: Zone, index: usize) {
        if self.model.foreign(key) {
            return;
        }
        self.core.store(key.private).move_tab(key.id, zone.kind(), None, index).ok();
        self.model.reload_space(&self.core);
    }

    fn zone_keys(&self, kind: TabKind) -> Vec<TabKey> {
        let private = self.model.private();
        let mut tabs: Vec<&store::Tab> = self.model.tabs.iter().filter(|t| t.kind == kind).collect();
        tabs.sort_by_key(|t| t.position);
        tabs.into_iter().map(|t| TabKey { private, id: t.id }).collect()
    }

    /// A page committed `url`: the tab keeps it and history notes it.
    fn committed(&mut self, key: TabKey, url: &str, title: &str) {
        // A page that commits before it has a title keeps the one it had at the same address.
        let kept = self.model.tabs.iter().find(|t| t.id == key.id).filter(|t| title.is_empty() && t.url == url).map(|t| t.title.clone());
        let title = kept.as_deref().unwrap_or(title);
        self.core.store(key.private).update_tab_page(key.id, url, title).ok();
        if let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id) {
            t.url = url.to_owned();
            t.title = title.to_owned();
        }
        self.count_upgrade(key, url);
        if !self.flag("keep_history", true) || !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let Some((private, profile)) = self.profile_of(key) else { return };
        if !self.core.keeps_records(private, profile) {
            return;
        }
        let live = self.live.entry(key).or_default();
        let typed = live.typed.as_deref() == Some(url);
        if let Ok(visit) = self.core.store(private).add_history(profile, url, title, now(), typed) {
            let live = self.live.entry(key).or_default();
            live.visit = Some(visit);
            live.typed = None;
        }
    }

    /// Counts the HTTPS upgrade of the page that commits, as the desktop does, on the site's Shield.
    fn count_upgrade(&mut self, key: TabKey, url: &str) {
        let Some(host) = self.live.entry(key).or_default().upgraded.take() else { return };
        let Some((private, profile)) = self.profile_of(key).filter(|(p, id)| self.core.keeps_records(*p, *id)) else { return };
        if Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some(host.as_str())) {
            self.core.store(private).count(profile, store::Counter::HttpsUpgrades, 1, Some(&host)).ok();
        }
    }

    fn retitled(&mut self, key: TabKey, url: &str, title: &str) {
        self.core.store(key.private).set_tab_title(key.id, title).ok();
        if let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id) {
            t.title = title.to_owned();
        }
        if let (Some((private, profile)), Some(visit)) = (self.profile_of(key), self.live.get(&key).and_then(|l| l.visit)) {
            self.core.store(private).retitle_visit(profile, visit, url, title).ok();
        }
    }

    /// What the search field offers for `q`: the typed place, open tabs, then history.
    fn suggest(&self, q: &str) -> Value {
        let query = q.trim();
        let lower = query.to_lowercase();
        let mut out = Vec::new();
        if query.is_empty() {
            return json!([]);
        }
        let go = self.to_url(query, false);
        out.push(json!({ "kind": "go", "title": query, "url": go }));
        let private = self.model.private();
        let mut urls = Vec::new();
        for t in self.model.tabs.iter().filter(|t| t.url.to_lowercase().contains(&lower) || t.title.to_lowercase().contains(&lower)).take(4) {
            urls.push(t.url.clone());
            out.push(json!({ "kind": "tab", "title": display_title(&t.custom_title, &t.title, &t.url), "url": t.url, "tab": key_json(TabKey { private, id: t.id }) }));
        }
        if self.flag("suggestions", true)
            && let Some((private, profile)) = self.model.profile()
        {
            let history = self.core.store(private).history(profile, 2000).unwrap_or_default();
            for h in browser_core::suggest::rank_history(&lower, &history, 6, now()) {
                if !urls.contains(&h.url) {
                    out.push(json!({ "kind": "visit", "title": h.title, "url": h.url }));
                }
            }
        }
        out.truncate(10);
        Value::Array(out)
    }

    /// The profile's stored site icons, 64-pixel PNGs by host, as base64.
    fn icons(&self) -> Value {
        use base64::Engine;
        let Some((private, profile)) = self.model.profile() else { return json!({}) };
        let icons = self.core.store(private).favicons(profile).unwrap_or_default();
        Value::Object(icons.into_iter().map(|(host, png)| (host, Value::String(base64::engine::general_purpose::STANDARD.encode(png)))).collect())
    }

    /// The script that reads a page's declared icons (`engine::page_scripts`), run in the app's
    /// isolated world; none at Lockdown, where no script of Tarn's runs on the page.
    fn icon_links(&self, key: TabKey, url: &str) -> Value {
        let Ok(u) = Url::parse(url) else { return Value::Null };
        let Some((private, profile)) = self.profile_of(key) else { return Value::Null };
        if self.core.level(private, profile, Some(&u)) == Some(ShieldLevel::Lockdown) || engine::favicon::icon_host(&u, false).is_none() {
            return Value::Null;
        }
        engine::page_scripts::icon_links_script(&u).map_or(Value::Null, |script| json!({ "script": script }))
    }

    /// The script that fetches the best of the icons `links` names, from inside the page.
    fn icon_fetch(&self, url: &str, links: &str) -> Value {
        let Ok(u) = Url::parse(url) else { return Value::Null };
        let urls = engine::favicon::candidates(&u, links);
        if urls.is_empty() {
            return Value::Null;
        }
        engine::page_scripts::fetch_icon_script(&u, &urls, engine::favicon::MAX_BYTES).map_or(Value::Null, |script| json!({ "script": script }))
    }

    /// Takes a fetched icon: checked and redrawn as a small PNG, kept unless the profile keeps
    /// no records, and handed back for the app to show.
    fn icon_data(&self, key: TabKey, url: &str, data: &str) -> Value {
        use base64::Engine;
        let (Ok(u), Some(png)) = (Url::parse(url), engine::favicon::normalize(data)) else { return Value::Null };
        let Some(host) = engine::favicon::icon_host(&u, false) else { return Value::Null };
        if let Some((private, profile)) = self.profile_of(key)
            && self.core.keeps_records(private, profile)
        {
            self.core.store(private).set_favicon(profile, &host, &png).ok();
        }
        json!({ "host": host, "png": base64::engine::general_purpose::STANDARD.encode(png) })
    }

    fn history(&self, q: &str) -> Value {
        let Some((private, profile)) = self.model.profile() else { return json!([]) };
        let rows = self.core.store(private).history(profile, 500).unwrap_or_default();
        let q = q.trim().to_lowercase();
        Value::Array(
            rows.iter()
                .filter(|h| q.is_empty() || h.url.to_lowercase().contains(&q) || h.title.to_lowercase().contains(&q))
                .take(200)
                .map(|h| json!({ "title": h.title, "url": h.url, "at": h.visited_at }))
                .collect(),
        )
    }

    fn set_site_level(&mut self, key: TabKey, url: &str, level: Option<ShieldLevel>) {
        let (Some((private, profile)), Some(host)) = (self.profile_of(key), Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned))) else { return };
        let host = host.trim_end_matches('.').to_owned();
        self.core.store(private).set_site_override(profile, &host, level).ok();
        if private {
            if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(private, profile)) {
                let mut o = rt.overrides.borrow_mut();
                match level {
                    Some(l) => drop(o.insert(host, l)),
                    None => drop(o.remove(&host)),
                }
            }
        } else {
            self.core.refresh_levels(profile);
        }
    }

    fn set_paused(&mut self, key: TabKey, url: &str, paused: bool) {
        let Some((private, profile)) = self.profile_of(key) else { return };
        let Some(host) = Url::parse(url).ok().and_then(|u| browser_core::site::site_host(&u).map(str::to_owned)) else { return };
        self.core.store(private).set_site_paused(profile, &host, paused).ok();
        if let Some(rt) = self.core.profiles.borrow().get(&(private, profile)) {
            let mut set = rt.rules.paused.borrow_mut();
            if paused {
                set.insert(host);
            } else {
                set.remove(&host);
            }
        }
    }

    fn set_level(&mut self, level: ShieldLevel) {
        let Some((private, id)) = self.model.profile() else { return };
        if self.core.store(private).set_profile_shield_level(id, level).is_err() {
            return;
        }
        if !private {
            self.core.refresh_levels(id);
        }
        if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(private, id)) {
            rt.profile.shield_level = level;
        }
    }

    /// Runs one command from the app and answers it.
    pub fn call(&mut self, req: &Value) -> Value {
        let cmd = req.get("cmd").and_then(Value::as_str).unwrap_or("");
        let key = req.get("tab").and_then(key_of);
        let s = |name: &str| req.get(name).and_then(Value::as_str).unwrap_or("").to_owned();
        let mut load: Option<(TabKey, String)> = None;
        match cmd {
            "state" => {}
            "poll" => {
                self.poll();
            }
            "rules" => return self.rules(),
            "rule_json" => return self.rule_json(&s("id")).map_or(Value::Null, Value::String),
            "site" => return key.map_or(Value::Null, |k| self.site(k, &s("url"))),
            "suggest" => return self.suggest(&s("q")),
            "icons" => return self.icons(),
            "icon_links" => return key.map_or(Value::Null, |k| self.icon_links(k, &s("url"))),
            "icon_fetch" => return self.icon_fetch(&s("url"), &s("links")),
            "icon_data" => return key.map_or(Value::Null, |k| self.icon_data(k, &s("url"), &s("data"))),
            "history" => return self.history(&s("q")),
            "open" => {
                if let Some(url) = self.to_url(&s("text"), true) {
                    let in_tab = key.filter(|_| !req.get("new").and_then(Value::as_bool).unwrap_or(false));
                    match in_tab {
                        Some(k) if self.model.tab(k).is_some() => {
                            self.live.entry(k).or_default().typed = Some(url.clone());
                            self.select(k);
                            load = Some((k, url));
                        }
                        _ => load = self.new_tab(&url).map(|k| (k, url)),
                    }
                }
            }
            "new_tab" => {
                let url = s("url");
                if !url.is_empty() {
                    load = self.new_tab(&url).map(|k| (k, url));
                }
            }
            "select" => {
                if let Some(k) = key {
                    self.select(k);
                }
            }
            "close" => {
                if let Some(k) = key {
                    self.close(k);
                }
            }
            "close_all" => {
                for k in self.zone_keys(TabKind::Ephemeral) {
                    self.close(k);
                }
            }
            "reopen" => {
                if let Some((private, space, url)) = self.closed.pop() {
                    if let Some(ix) = self.model.spaces.iter().position(|sp| sp.private == private && sp.space.id == space) {
                        self.switch_space(ix);
                    }
                    load = self.new_tab(&url).map(|k| (k, url));
                }
            }
            "pin" => {
                if let Some((kind, ix)) = key.and_then(|k| self.model.pin_toggle(k)) {
                    let k = key.expect("checked");
                    self.core.store(k.private).move_tab(k.id, kind, None, ix).ok();
                    self.model.reload_space(&self.core);
                }
            }
            "tile" => {
                if let Some((kind, ix)) = key.and_then(|k| self.model.tile_toggle(k)) {
                    let k = key.expect("checked");
                    self.core.store(k.private).move_tab(k.id, kind, None, ix).ok();
                    self.model.reload_space(&self.core);
                }
            }
            "move" => {
                if let (Some(k), Some(zone)) = (key, Zone::parse(&s("zone"))) {
                    let index = req.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    self.move_to(k, zone, index);
                }
            }
            "navigate" => {
                if let (Some(k), Ok(url)) = (key, Url::parse(&s("url"))) {
                    let level = self.profile_of(k).and_then(|(private, profile)| self.core.level(private, profile, Some(&url))).unwrap_or_default();
                    let live = self.live.entry(k).or_default();
                    live.upgraded =
                        engine::nav_policy::upgrades_to_https(&url, level.policy().https_only).then(|| url.host_str().unwrap_or_default().to_owned());
                }
                return Value::Null;
            }
            "committed" => {
                if let Some(k) = key {
                    self.committed(k, &s("url"), &s("title"));
                }
            }
            "title" => {
                if let Some(k) = key {
                    self.retitled(k, &s("url"), &s("title"));
                }
            }
            "switch_space" => {
                if let Some(ix) = req.get("index").and_then(Value::as_u64) {
                    self.switch_space(ix as usize);
                }
            }
            "new_space" => {
                if let Some((private, profile)) = self.model.profile() {
                    let name = s("name");
                    let name = if name.trim().is_empty() { format!("Space {}", self.model.spaces.len() + 1) } else { name };
                    if let Ok(space) = self.core.store(private).create_space(profile, &name, "") {
                        self.model.reload_spaces(&self.core);
                        if let Some(ix) = self.model.spaces.iter().position(|sp| sp.space.id == space.id && sp.private == private) {
                            self.switch_space(ix);
                        }
                    }
                }
            }
            "private_space" => {
                if let Some(ix) = self.model.private_space(&self.core) {
                    self.switch_space(ix);
                }
            }
            "set_level" => {
                if let Some(l) = parse_level(&s("level")) {
                    self.set_level(l);
                }
            }
            "set_site_level" => {
                if let Some(k) = key {
                    self.set_site_level(k, &s("url"), parse_level(&s("level")));
                }
            }
            "set_paused" => {
                if let Some(k) = key {
                    self.set_paused(k, &s("url"), req.get("paused").and_then(Value::as_bool).unwrap_or(false));
                }
            }
            "set_engine" => {
                if let (Some(ix), Some((private, id))) = (req.get("index").and_then(Value::as_u64), self.model.profile())
                    && let Some(e) = ENGINES.get(ix as usize)
                {
                    self.core.store(private).set_setting(&engine_key(private, id), e.name).ok();
                }
            }
            "set_pref" => {
                let name = s("name");
                if ["keep_history", "suggestions", "onboarded", "collapse_bar"].contains(&name.as_str()) {
                    self.set_setting(&name, if req.get("value").and_then(Value::as_bool).unwrap_or(false) { "on" } else { "off" });
                } else if name == "theme" {
                    self.set_setting("theme", &s("value"));
                } else if name == "filter_updates" {
                    let on = req.get("value").and_then(Value::as_bool).unwrap_or(true);
                    self.core.disk.set_setting(shield::update::SETTING, if on { "on" } else { "off" }).ok();
                }
            }
            "clear_history" => {
                if let Some((private, profile)) = self.model.profile() {
                    self.core.store(private).clear_history(profile).ok();
                }
            }
            _ => return json!({ "error": format!("unknown command {cmd}") }),
        }
        let mut out = json!({ "state": self.snapshot() });
        if let Some((k, url)) = load {
            out["load"] = json!({ "tab": key_json(k), "url": url });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> (tempfile::TempDir, Browser) {
        let dir = tempfile::tempdir().unwrap();
        let b = Browser::open(dir.path());
        (dir, b)
    }

    fn call(b: &mut Browser, v: Value) -> Value {
        b.call(&v)
    }

    fn bundle() -> shield::bundle::VerifiedBundle {
        use shield::bundle::{Kind, VerifiedBundle, VerifiedList};
        let list =
            |category: &str, kind, data: &[u8]| VerifiedList { name: format!("{category}.x"), category: category.into(), kind, count: 1, data: data.to_vec() };
        VerifiedBundle {
            version: 7,
            created: String::new(),
            lists: vec![
                list("ads", Kind::Filters, b"||ads.example^\n##.banner\n"),
                list("trackers", Kind::Filters, b"||tracker.example^\n"),
                list("malware", Kind::Domains, b"evil.example\n"),
                list("annoyances", Kind::Filters, b"||consent.example^\n##.cookie-banner\n"),
            ],
        }
    }

    #[test]
    fn groups_webkit_compiled_are_converted_only_when_asked() {
        let mut state = shield::cache::State::default();
        let first = filters::prepare(&bundle(), &mut state);
        assert!(first.groups.iter().all(|g| g.count == g.chunks.len() && g.count > 0));
        assert_eq!(state.compiled.len(), GROUPS.len());
        let again = filters::prepare(&bundle(), &mut state);
        assert!(again.groups.iter().all(|g| g.chunks.is_empty()));
        let ids = |p: &filters::Prepared| p.groups.iter().flat_map(|g| g.ids().map(|(id, _)| id).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(ids(&first), ids(&again));

        let (_dir, mut b) = fresh();
        let want = first.groups.iter().find(|g| g.name == "annoyances").unwrap();
        let (id, json) = want.ids().last().unwrap();
        let json = json.unwrap().clone();
        b.groups = again.groups;
        b.inputs = Some(again.inputs);
        let listed = b.rules()["lists"].as_array().unwrap().iter().find(|l| l["id"] == id.as_str()).cloned().unwrap();
        assert!(listed["json"].is_null());
        assert_eq!(call(&mut b, json!({ "cmd": "rule_json", "id": id })), Value::String(json));
        assert!(call(&mut b, json!({ "cmd": "rule_json", "id": "tarn-nope-0" })).is_null());
    }

    #[test]
    fn typing_opens_a_tab_and_searches_what_is_not_an_address() {
        let (_d, mut b) = fresh();
        let out = call(&mut b, json!({ "cmd": "open", "text": "example.org" }));
        assert_eq!(out["load"]["url"], "https://example.org/");
        let out = call(&mut b, json!({ "cmd": "open", "text": "rust ownership", "new": true }));
        assert!(out["load"]["url"].as_str().unwrap().starts_with("https://duckduckgo.com/"));
        assert_eq!(out["state"]["tabs"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn pinning_and_favorites_move_tabs_between_lists_and_closing_can_be_undone() {
        let (_d, mut b) = fresh();
        let out = call(&mut b, json!({ "cmd": "new_tab", "url": "https://a.test/" }));
        let tab = out["load"]["tab"].clone();
        let out = call(&mut b, json!({ "cmd": "pin", "tab": tab }));
        assert_eq!(out["state"]["pinned"].as_array().unwrap().len(), 1);
        let out = call(&mut b, json!({ "cmd": "move", "tab": tab, "zone": "tiles", "index": 0 }));
        assert_eq!(out["state"]["tiles"].as_array().unwrap().len(), 1);
        call(&mut b, json!({ "cmd": "move", "tab": tab, "zone": "tabs", "index": 0 }));
        let out = call(&mut b, json!({ "cmd": "close", "tab": tab }));
        assert!(out["state"]["tabs"].as_array().unwrap().is_empty());
        let out = call(&mut b, json!({ "cmd": "reopen" }));
        assert_eq!(out["load"]["url"], "https://a.test/");
    }

    #[test]
    fn a_tab_moved_onto_another_list_goes_where_it_was_dropped() {
        let (_d, mut b) = fresh();
        let a = call(&mut b, json!({ "cmd": "new_tab", "url": "https://a.test/" }))["load"]["tab"].clone();
        let c = call(&mut b, json!({ "cmd": "new_tab", "url": "https://c.test/" }))["load"]["tab"].clone();
        call(&mut b, json!({ "cmd": "pin", "tab": a }));
        let out = call(&mut b, json!({ "cmd": "move", "tab": c, "zone": "pinned", "index": 0 }));
        let urls = |list: &Value| list.as_array().unwrap().iter().map(|t| t["url"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(urls(&out["state"]["pinned"]), ["https://c.test/", "https://a.test/"]);
        let out = call(&mut b, json!({ "cmd": "move", "tab": c, "zone": "pinned", "index": 1 }));
        assert_eq!(urls(&out["state"]["pinned"]), ["https://a.test/", "https://c.test/"]);
    }

    #[test]
    fn a_paused_site_keeps_only_the_rules_pausing_never_turns_off() {
        let (_d, mut b) = fresh();
        let tab = call(&mut b, json!({ "cmd": "new_tab", "url": "https://a.test/" }))["load"]["tab"].clone();
        let before = call(&mut b, json!({ "cmd": "site", "tab": tab, "url": "https://a.test/" }));
        assert_eq!(before["filtered"], true);
        call(&mut b, json!({ "cmd": "set_paused", "tab": tab, "url": "https://a.test/", "paused": true }));
        let after = call(&mut b, json!({ "cmd": "site", "tab": tab, "url": "https://a.test/" }));
        assert_eq!(after["filtered"], false);
        assert!(after["lists"].as_array().unwrap().len() < before["lists"].as_array().unwrap().len());
    }

    #[test]
    fn a_site_at_lockdown_runs_without_javascript() {
        let (_d, mut b) = fresh();
        let tab = call(&mut b, json!({ "cmd": "new_tab", "url": "https://bank.test/" }))["load"]["tab"].clone();
        call(&mut b, json!({ "cmd": "set_site_level", "tab": tab, "url": "https://bank.test/", "level": "lockdown" }));
        let site = call(&mut b, json!({ "cmd": "site", "tab": tab, "url": "https://bank.test/" }));
        assert_eq!((site["level"].as_str(), site["javascript"].as_bool()), (Some("lockdown"), Some(false)));
    }

    #[test]
    fn icons_are_read_from_the_page_except_at_lockdown() {
        let (_d, mut b) = fresh();
        let tab = call(&mut b, json!({ "cmd": "new_tab", "url": "https://a.test/" }))["load"]["tab"].clone();
        assert!(call(&mut b, json!({ "cmd": "icon_links", "tab": tab, "url": "https://a.test/" }))["script"].is_string());
        call(&mut b, json!({ "cmd": "set_site_level", "tab": tab, "url": "https://a.test/", "level": "lockdown" }));
        assert!(call(&mut b, json!({ "cmd": "icon_links", "tab": tab, "url": "https://a.test/" })).is_null());
        assert!(call(&mut b, json!({ "cmd": "icon_data", "tab": tab, "url": "https://a.test/", "data": "not an image" })).is_null());
    }

    #[test]
    fn the_sheet_counts_what_tarn_stopped_on_the_site() {
        let (_d, mut b) = fresh();
        let tab = call(&mut b, json!({ "cmd": "open", "text": "news.test/a?utm_source=x&id=2" }))["load"]["tab"].clone();
        let site = |b: &mut Browser| call(b, json!({ "cmd": "site", "tab": tab, "url": "https://news.test/a?id=2" }))["stopped"].clone();
        assert_eq!(site(&mut b), "1");
        for q in ["news.test/a?utm_source=x", "news.test/a?utm_source=x&id=2"] {
            let go = call(&mut b, json!({ "cmd": "suggest", "q": q }));
            assert!(go.to_string().contains("news.test/a"), "{go}");
        }
        assert_eq!(site(&mut b), "1");
        call(&mut b, json!({ "cmd": "set_level", "level": "strict" }));
        call(&mut b, json!({ "cmd": "navigate", "tab": tab, "url": "http://news.test/b" }));
        call(&mut b, json!({ "cmd": "committed", "tab": tab, "url": "https://news.test/b", "title": "" }));
        assert_eq!(site(&mut b), "2");
        call(&mut b, json!({ "cmd": "navigate", "tab": tab, "url": "http://news.test:8080/c" }));
        call(&mut b, json!({ "cmd": "committed", "tab": tab, "url": "http://news.test:8080/c", "title": "" }));
        assert_eq!(site(&mut b), "2");
        call(&mut b, json!({ "cmd": "set_level", "level": "standard" }));
        call(&mut b, json!({ "cmd": "navigate", "tab": tab, "url": "http://news.test/d" }));
        call(&mut b, json!({ "cmd": "committed", "tab": tab, "url": "http://news.test/d", "title": "" }));
        assert_eq!(site(&mut b), "2");
    }

    #[test]
    fn visits_reach_history_and_suggestions() {
        let (_d, mut b) = fresh();
        let tab = call(&mut b, json!({ "cmd": "new_tab", "url": "https://docs.rs/" }))["load"]["tab"].clone();
        call(&mut b, json!({ "cmd": "committed", "tab": tab, "url": "https://docs.rs/", "title": "Docs.rs" }));
        let hist = call(&mut b, json!({ "cmd": "history", "q": "" }));
        assert_eq!(hist[0]["url"], "https://docs.rs/");
        let sug = call(&mut b, json!({ "cmd": "suggest", "q": "docs" }));
        assert!(sug.as_array().unwrap().iter().any(|s| s["url"] == "https://docs.rs/"));
    }
}
