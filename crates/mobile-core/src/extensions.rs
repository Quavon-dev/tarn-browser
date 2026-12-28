// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use browser_core::extensions::install::installed_dir;
use browser_core::extensions::{EVERY_SITE_SETTING, badge, every_site_setting};
use browser_core::tabs::TabKey;
use browser_core::tarn_ext::LoadError;
use browser_core::tarn_ext::grants::Answer;
use browser_core::tarn_ext::load_hold;
use browser_core::tarn_ext::router::{From, Sender, TabInfo, Target};
use browser_core::tarn_ext::runtime::{self, Action, Call, CookieOp, Policy};
use browser_core::theme_fetch::shown;
use engine::tarn_ext::{FrameId, FrameNav, PageKind, World};
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::Id;
use url::Url;

use crate::data::Platform;
use crate::device::Device;
use crate::shell::{Effect, Load, Shell};

pub const TICK: std::time::Duration = std::time::Duration::from_secs(5);
pub const POST: &str = "extensionPost";
/// An extension page's servers, as its `servers` prop: sent as a command too, so they reach it before later posts.
pub const SERVERS: &str = "servers";
pub const MESSAGE: &str = "extensionMessage";
pub const FRAME: &str = "extensionFrame";
/// `run_extension_script` in a tab's view, answered with `RUN_DONE` and `results`, `[frame, text]`
/// for each frame it reached.
pub const RUN: &str = "extensionRun";
pub const RUN_DONE: &str = "extensionScriptDone";
/// `downloads.download` through a tab's view and its download checks; its `download` events carry the request.
pub const DOWNLOAD: &str = "extensionDownload";
/// A `cookies` call on the jar of a tab's profile, answered with an event of the same name.
pub const COOKIES: &str = "extensionCookies";
pub const MENU: &str = "extensionMenu";
/// An install's page closed itself: its rules for the servers it may reach could not be compiled.
pub const PAGE_FAILED: &str = "extensionPageFailed";
/// How large a loaded page asks to be, as `page_scripts::POPUP_SIZE_SCRIPT` answers.
pub const POPUP_SIZE: &str = "extensionPopupSize";

/// An extension page the shell shows: a hidden background page or the action popup.
#[derive(Clone, Debug, PartialEq)]
pub struct PageView {
    pub profile: Id,
    pub install_id: String,
    pub kind: PageKind,
    pub store_id: String,
    pub world: String,
    pub url: String,
    pub bootstrap: String,
    pub level: String,
    pub title: String,
}

/// The per-site question of an extension, shown over its tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub tab: TabKey,
    pub profile: Id,
    pub install_id: String,
    pub name: String,
    pub badge: String,
    pub host: String,
}

/// An extension's `identity.launchWebAuthFlow` sheet: the sign-in page in a view of the profile's
/// persistent store, which stops at the extension's redirect (`router::auth_stops`) without loading it.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthSheet {
    pub profile: Id,
    pub request: u64,
    pub redirect: String,
    pub url: String,
    pub title: String,
    pub load: crate::shell::Load,
    /// The page it last committed.
    pub page: Option<String>,
}

/// What an install's own pages may reach: their content rules in place of the built-in list, and
/// the CORS patterns of their servers (`servers::Servers`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageServers {
    pub rules: Option<String>,
    pub cors: Vec<String>,
}

/// An extension's `permissions.request` for servers, worded by `servers::question`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServersAsk {
    pub profile: Id,
    pub request: u64,
    pub title: String,
    pub detail: String,
}

pub type ActionItem = Action<()>;
type Effects = Vec<runtime::Effect<PageView>>;

#[derive(Default)]
pub struct Runtime {
    pub rt: runtime::Runtime<PageView>,
    pub asks: Vec<Ask>,
    pub queued: Vec<Effect>,
    /// A page asked for its options: the UI shows the popup screen.
    pub show_popup: bool,
    pub locales: Vec<String>,
    pub root: std::path::PathBuf,
    /// The notice showing an extension's notification: its text, profile, install and id.
    pub notification: Option<(String, Id, String, String)>,
    /// Downloads an extension started, as `DOWNLOAD`s and the transfers they became.
    pub transfers: runtime::Transfers,
    pub auth: Option<AuthSheet>,
    /// The servers of the installs with open pages, by profile and install.
    pub servers: std::collections::HashMap<(Id, String), PageServers>,
    pub servers_asks: Vec<ServersAsk>,
}

pub fn world(install_id: &str) -> String {
    World::for_install(install_id).map(|w| w.name().to_owned()).unwrap_or_default()
}

impl<D: Platform> Shell<D> {
    fn persistent_store(&self, profile: Id) -> Option<String> {
        self.core.profiles.borrow().get(&(false, profile)).map(|rt| rt.data().store_id())
    }

    /// The stores the profile's tabs use: its own and those of its spaces.
    fn tab_stores(&self, profile: Id) -> Vec<String> {
        self.core.profiles.borrow().get(&(false, profile)).map(|rt| rt.stores().map(D::store_id).collect()).unwrap_or_default()
    }

    fn profile_of_store(&self, store_id: &str) -> Option<Id> {
        let uses = |rt: &browser_core::ProfileRuntime<D>| rt.stores().any(|data| data.store_id() == store_id);
        self.core.profiles.borrow().iter().find(|((private, _), rt)| !private && uses(rt)).map(|((_, id), _)| *id)
    }

    /// The persistent profile on screen; none in a private space or burner tab.
    pub fn extension_profile(&self) -> Option<Id> {
        self.model.profile().filter(|(private, _)| !private).map(|(_, id)| id)
    }

    pub fn store_link_allowed(&self, key: TabKey, store_url: &str) -> bool {
        let page = self.pages.get(&key).and_then(|p| p.committed.as_deref()).and_then(|u| Url::parse(u).ok());
        let profile = self.model.profile_of(&self.core, key).filter(|p| self.extension_profile() == Some(*p));
        profile.is_some_and(|p| self.core.store_link_allowed(key.private, p, page.as_ref(), store_url))
    }

    fn policy(&self, profile: Id) -> Policy {
        self.core.extension_policy(profile, every_site_setting(self.core.disk.setting(EVERY_SITE_SETTING).ok().flatten().as_deref()))
    }

    /// A persistent profile's store opened (or opened again): its tab loads wait until its
    /// installs on Tarn's runtime are loaded and their rule lists compiled, at most
    /// `load_hold::LIMIT`, so a first page is not loaded without their network rules.
    pub(crate) fn open_extensions(&mut self, profile: Id) {
        let stores = self.tab_stores(profile);
        if !stores.is_empty() {
            let root = self.ext.root.clone();
            let rows = self.core.disk.extensions(profile).unwrap_or_default();
            let installs = load_hold::held_installs(rows, |row| installed_dir(&root, row), false, self.policy(profile).level);
            if !installs.is_empty() {
                stores.iter().for_each(|id| D::Device::hold_loads(id, installs.clone()));
            }
        }
        self.load_extensions(profile);
    }

    /// Loads the enabled installs of an opened persistent profile, each only if its files still
    /// hash as recorded, and hands their scripts, rules and pages to the engine.
    pub fn load_extensions(&mut self, profile: Id) {
        let Some(seed) = self.core.profiles.borrow().get(&(false, profile)).map(|rt| rt.own_store.clone()) else { return };
        let rows = self.core.disk.extensions(profile).unwrap_or_default();
        let root = self.ext.root.clone();
        let results = runtime::load_rows(rows, |row| installed_dir(&root, row), false, &seed, &self.ext.locales);
        let policy = self.policy(profile);
        let call = Call { tabs: &[], store: Some(&self.core.disk), policy: &policy, now: Instant::now() };
        let (outs, failed) = self.ext.rt.replace(profile, results, &self.core.disk, |_| None, &call);
        for (row, error) in failed {
            self.notice = Some(match error {
                LoadError::Changed => format!("{} changed on disk and was turned off.", shown(&row.name)),
                LoadError::Refused(why) => format!("{}: {}", shown(&row.name), shown(&why)),
            });
        }
        let rt = &self.ext.rt;
        self.ext.asks.retain(|a| a.profile != profile || rt.loaded(profile, &a.install_id).is_some());
        let effects = self.carry(outs, Instant::now());
        self.ext.queued.extend(effects);
        self.push_extensions(profile);
        self.tab_stores(profile).iter().for_each(|id| D::Device::release_loads(id));
    }

    /// Hands the pages, scripts and rules of the profile's installs to every store its tabs use.
    pub(crate) fn push_extensions(&mut self, profile: Id) {
        for store_id in self.tab_stores(profile) {
            if let Some(resolver) = self.ext.rt.resolver(profile) {
                D::Device::serve(&store_id, resolver.handler());
            }
            let scripts = self.ext.rt.scripts(profile);
            if scripts.is_empty() || D::Device::worlds_supported() {
                D::Device::set_scripts(&store_id, scripts);
            }
        }
        self.ext.rt.reset_rules(profile);
        self.push_rules(profile, Instant::now());
    }

    /// Ends every install of a deleted profile and removes their files.
    pub(crate) fn drop_extensions(&mut self, profile: Id) {
        let policy = self.policy(profile);
        let call = Call { tabs: &[], store: Some(&self.core.disk), policy: &policy, now: Instant::now() };
        let (outs, _) = self.ext.rt.replace(profile, Vec::new(), &self.core.disk, |_| None, &call);
        self.ext.asks.retain(|a| a.profile != profile);
        let effects = self.carry(outs, Instant::now());
        self.ext.queued.extend(effects);
        browser_core::ext_package::remove_tree(&self.ext.root.join(profile.to_string())).ok();
    }

    /// The installs' network rules where they hold grants now; sent again only when they change.
    pub fn push_rules(&mut self, profile: Id, now: Instant) {
        self.refresh_servers(profile, None);
        let stores = self.tab_stores(profile);
        if stores.is_empty() {
            return;
        }
        let policy = self.policy(profile);
        if self.ext.rt.update_rules(profile, &policy, now).is_some() {
            let rules: Vec<(String, String)> = self.ext.rt.rules(profile).cloned().unwrap_or_default().into_iter().collect();
            stores.iter().for_each(|id| D::Device::set_rule_lists(id, rules.clone()));
        }
    }

    /// The engine's question for one frame: which of the world's scripts may run there.
    pub fn gate(&mut self, tab: &str, store_id: &str, world: &World, nav: &FrameNav, now: Instant) -> Vec<usize> {
        let (Some(profile), Some(id)) = (self.profile_of_store(store_id), tab.strip_prefix('n').and_then(|n| n.parse::<Id>().ok())) else { return Vec::new() };
        let policy = self.policy(profile);
        let view_level = self.core.level(false, profile, Some(nav.top)).unwrap_or(ShieldLevel::Lockdown);
        let decision = self.ext.rt.gate(profile, world, nav, &policy, view_level, now);
        if let Some(host) = decision.ask
            && let Some(l) = self.ext.rt.loaded(profile, world.install_id())
        {
            let ask = Ask {
                tab: TabKey { private: false, id },
                profile,
                install_id: l.row.install_id.clone(),
                name: l.package.name.clone(),
                badge: badge(&l.row.source),
                host,
            };
            self.ext.asks.push(ask);
        }
        decision.run
    }

    /// Every persistent tab of the profile, in all its spaces, as the router lists them; the
    /// tabs of the space on screen show their live address and title.
    fn tab_infos(&self, profile: Id) -> Vec<TabInfo> {
        let shown: std::collections::HashSet<Id> = if self.model.private() { Default::default() } else { self.model.tabs.iter().map(|t| t.id).collect() };
        let mut tabs = TabInfo::listed(&self.core.disk, profile);
        for t in &mut tabs {
            let key = TabKey { private: false, id: t.id as Id };
            let live = shown.contains(&key.id);
            let page = self.pages.get(&key).filter(|_| live);
            if live {
                t.url = Url::parse(&self.tab_url(key)).ok();
            }
            if let Some(page) = page {
                t.title.clone_from(&page.title);
            }
            (t.active, t.current_window, t.shown, t.loading) = (self.model.active == Some(key), live, live, page.is_some_and(|p| p.loading));
        }
        tabs
    }

    fn route(&mut self, profile: Id, now: Instant, f: impl FnOnce(&mut runtime::Runtime<PageView>, &Call) -> Effects) -> Vec<Effect> {
        let tabs = self.tab_infos(profile);
        let policy = self.policy(profile);
        let outs = f(&mut self.ext.rt, &Call { tabs: &tabs, store: Some(&self.core.disk), policy: &policy, now });
        self.carry(outs, now)
    }

    /// Whether the notice shows an extension's notification, which the user can open.
    pub fn can_open_notification(&self) -> bool {
        self.ext.notification.as_ref().is_some_and(|(text, ..)| self.notice.as_ref() == Some(text))
    }

    /// The user tapped Open on an extension's notification: its background hears `onClicked`.
    pub fn open_notification(&mut self) -> Vec<Effect> {
        if !self.can_open_notification() {
            return Vec::new();
        }
        let Some((_, profile, install, id)) = self.ext.notification.take() else { return Vec::new() };
        self.notice = None;
        self.route(profile, Instant::now(), |rt, call| rt.notification_event(profile, &install, &id, true, call))
    }

    /// The extension's notification left the notice unopened: its background hears `onClosed`.
    pub(crate) fn notification_went(&mut self, now: Instant) -> Vec<Effect> {
        let Some((_, profile, install, id)) = self.ext.notification.take() else { return Vec::new() };
        self.route(profile, now, |rt, call| rt.notification_event(profile, &install, &id, false, call))
    }

    /// A message from an install's world in a tab.
    pub fn extension_message(&mut self, key: TabKey, data: &Value, now: Instant) -> Vec<Effect> {
        let (Some(profile), false) = (self.extension_profile(), key.private) else { return Vec::new() };
        let world = data.get("world").and_then(Value::as_str).and_then(World::parse);
        let (Some(world), Some(frame), Some(json)) = (world, data.get("frame").and_then(Value::as_u64), data.get("json").and_then(Value::as_str)) else {
            return Vec::new();
        };
        let origin = data.get("origin").and_then(Value::as_str).and_then(|o| Url::parse(o).ok());
        let sender = Sender { install_id: world.install_id().to_owned(), from: From::Tab { tab: key.id as u64, frame: FrameId(frame) }, origin };
        self.route(profile, now, |rt, call| rt.handle(profile, &sender, json, call))
    }

    /// The tab's `extensionMenu` prop: what the extensions of the profile on screen add to its
    /// page's long-press and selection menus.
    pub fn extension_menu(&self, key: TabKey) -> Value {
        let page = self.pages.get(&key).and_then(|p| p.committed.as_deref()).and_then(|u| Url::parse(u).ok());
        let profile = self.extension_profile().filter(|_| !key.private);
        profile.zip(page).map_or(Value::Null, |(profile, page)| self.ext.rt.page_menu(profile, &page, &self.policy(profile), Instant::now()).to_json())
    }

    /// The user chose an entry the tab's `extensionMenu` listed; a selection read (`url`) from a
    /// page of another origin than the menu's is dropped.
    pub fn extension_menu_clicked(&mut self, key: TabKey, data: &Value, now: Instant) -> Vec<Effect> {
        let (Some(profile), false) = (self.extension_profile(), key.private) else { return Vec::new() };
        let text = |k: &str| data.get(k).and_then(Value::as_str);
        let (Some(install_id), Some(id)) = (text("install"), text("id")) else { return Vec::new() };
        let Some(tab) = self.tab_infos(profile).into_iter().find(|t| t.id == key.id as u64) else { return Vec::new() };
        let ctx = engine::tarn_ext::MenuContext::from_json(data.get("ctx").unwrap_or(&Value::Null));
        let read_from = text("url").map(|u| Url::parse(u).ok().map(|u| u.origin()));
        if read_from.is_some_and(|origin| origin.is_none() || origin != ctx.page.as_ref().map(Url::origin)) {
            return Vec::new();
        }
        let mut effects = self.route(profile, now, |rt, call| rt.menu_clicked(profile, install_id, id, &ctx, &tab, call));
        effects.extend(std::mem::take(&mut self.ext.queued));
        effects
    }

    /// A message from one of an install's own pages.
    pub fn page_message(&mut self, profile: Id, install_id: &str, kind: PageKind, data: &Value, now: Instant) -> Vec<Effect> {
        let from = data.get("world").and_then(Value::as_str);
        let Some(json) = data.get("json").and_then(Value::as_str).filter(|_| from == Some(world(install_id).as_str())) else { return Vec::new() };
        let sender = Sender { install_id: install_id.to_owned(), from: From::Page(kind), origin: None };
        self.route(profile, now, |rt, call| rt.handle(profile, &sender, json, call))
    }

    fn page(&mut self, profile: Id, install_id: &str, kind: PageKind) -> Option<PageView> {
        let policy = self.policy(profile);
        let url = self.ext.rt.page_url(profile, install_id, kind, &policy)?;
        let package = self.ext.rt.loaded(profile, install_id)?.package.clone();
        let level = policy.level;
        let title = self.ext.rt.action(profile, install_id, None).map_or_else(|| package.name.clone(), |a| a.title);
        let servers = self.page_servers(profile, install_id, &policy);
        self.ext.servers.insert((profile, install_id.to_owned()), servers);
        Some(PageView {
            profile,
            install_id: install_id.to_owned(),
            kind,
            store_id: self.persistent_store(profile)?,
            world: package.world.name().to_owned(),
            url: url.to_string(),
            bootstrap: package.bootstrap(true),
            level: level.as_str().to_owned(),
            title,
        })
    }

    fn page_servers(&self, profile: Id, install_id: &str, policy: &Policy) -> PageServers {
        let servers = self.ext.rt.page_servers(profile, install_id, PageKind::Background, &self.core.disk, policy);
        servers.map_or_else(PageServers::default, |s| PageServers { rules: s.rules(), cors: s.cors_patterns() })
    }

    /// Gives the profile's open extension pages, or only those of `install`, the servers they may reach now.
    fn refresh_servers(&mut self, profile: Id, install: Option<&str>) {
        let open: std::collections::HashSet<(Id, String)> = self.ext.rt.pages().map(|(p, i, ..)| (p, i.to_owned())).collect();
        self.ext.servers.retain(|key, _| open.contains(key));
        let policy = self.policy(profile);
        for (p, i) in open.into_iter().filter(|(p, i)| *p == profile && install.is_none_or(|x| x == i)) {
            let servers = self.page_servers(p, &i, &policy);
            self.ext.servers.insert((p, i), servers);
        }
    }

    /// The `servers` prop of the install's page of `kind`: its rules (`null` for the built-in list) and CORS patterns.
    pub fn page_servers_prop(&self, profile: Id, install_id: &str, kind: PageKind) -> Value {
        let servers = self
            .ext
            .servers
            .get(&(profile, install_id.to_owned()))
            .filter(|_| browser_core::tarn_ext::servers::reaches_servers(kind))
            .cloned()
            .unwrap_or_default();
        json!({ "rules": servers.rules, "cors": servers.cors })
    }

    /// The servers prompt to show: the oldest of the profile on screen.
    pub fn servers_ask(&self) -> Option<&ServersAsk> {
        let profile = self.extension_profile()?;
        self.ext.servers_asks.iter().find(|a| a.profile == profile)
    }

    /// The user answered a servers prompt; an answer to one that ended meanwhile is dropped.
    pub fn answer_servers(&mut self, profile: Id, request: u64, allow: bool, now: Instant) -> Vec<Effect> {
        let Some(at) = self.ext.servers_asks.iter().position(|a| (a.profile, a.request) == (profile, request)) else { return Vec::new() };
        self.ext.servers_asks.remove(at);
        let outs = self.ext.rt.servers_answered(profile, request, allow, &self.core.disk, now);
        let mut effects = self.carry(outs, now);
        effects.extend(std::mem::take(&mut self.ext.queued));
        effects
    }

    /// What Settings › Extensions lists for the install (`Runtime::server_grants`).
    pub fn server_grants(&self, profile: Id, install_id: &str) -> Option<(Vec<String>, bool)> {
        self.ext.rt.server_grants(profile, install_id, &self.core.disk)
    }

    /// Grants or removes a server for the install's own pages; its open pages get the change at once.
    pub fn set_extension_server(&mut self, profile: Id, install_id: &str, server: &str, grant: bool) -> Result<Vec<Effect>, String> {
        let outs = self.ext.rt.set_server(profile, install_id, server, grant, &self.core.disk)?;
        let mut effects = self.carry(outs, Instant::now());
        effects.extend(std::mem::take(&mut self.ext.queued));
        Ok(effects)
    }

    /// One of the install's pages closed itself: its rules could not be compiled.
    pub fn extension_page_failed(&mut self, profile: Id, install_id: &str, kind: PageKind, now: Instant) -> Vec<Effect> {
        let outs = self.ext.rt.page_closed(profile, install_id, kind);
        self.carry(outs, now)
    }

    fn carry(&mut self, outs: Effects, now: Instant) -> Vec<Effect> {
        let mut effects = Vec::new();
        for out in outs {
            match out {
                runtime::Effect::Post { profile, install_id, target, json } => {
                    let world = world(&install_id);
                    let post = |key: TabKey, frame: Value| Effect::Command(key, POST, json!({ "world": world, "frame": frame, "json": json }));
                    let live = self.extension_profile() == Some(profile);
                    match target {
                        Target::Frame { tab, frame } if live => effects.push(post(TabKey { private: false, id: tab as Id }, json!(frame.0))),
                        Target::Tab(tab) if live => effects.push(post(TabKey { private: false, id: tab as Id }, Value::Null)),
                        Target::AllTabs if live => {
                            let keys: Vec<TabKey> = self.model.lifecycle.live().filter(|k| !k.private && self.model.tab(*k).is_some()).collect();
                            effects.extend(keys.into_iter().map(|k| post(k, Value::Null)));
                        }
                        Target::Page(kind) => effects.push(Effect::PagePost(install_id, kind, json)),
                        _ => {}
                    }
                }
                runtime::Effect::StartBackground { profile, install_id } => {
                    if let Some(page) = self.page(profile, &install_id, PageKind::Background) {
                        self.ext.rt.page_opened(profile, &install_id, PageKind::Background, page, now);
                    }
                }
                runtime::Effect::StartOffscreen { profile, install_id } => {
                    if let Some(page) = self.page(profile, &install_id, PageKind::Offscreen) {
                        self.ext.rt.page_opened(profile, &install_id, PageKind::Offscreen, page, now);
                    }
                }
                runtime::Effect::OpenTab { profile, url, active } => {
                    if self.extension_profile() == Some(profile)
                        && let Some(key) = self.model.new_tab(&self.core, url.as_str(), None, self.new_tab_placement())
                    {
                        self.model.reload_space(&self.core);
                        if active {
                            self.activate(key);
                        }
                    }
                }
                runtime::Effect::UpdateTab { profile, tab, url, active } => {
                    let key = TabKey { private: false, id: tab as Id };
                    if self.extension_profile() == Some(profile) && self.model.tab(key).is_some() {
                        if let Some(url) = url {
                            let opener = self.committed_opener(key);
                            self.load_in(key, url.as_str(), Some(opener));
                        }
                        if active {
                            self.activate(key);
                        }
                    }
                }
                runtime::Effect::OpenOptions { profile, install_id } => {
                    if self.extension_profile() == Some(profile) {
                        effects.extend(self.open_options(profile, &install_id, PageKind::Options, now));
                        self.ext.show_popup = self.popup().is_some();
                    }
                }
                runtime::Effect::OpenSidePanel { profile, install_id } => {
                    if self.extension_profile() == Some(profile) {
                        effects.extend(self.open_options(profile, &install_id, PageKind::SidePanel, now));
                        self.ext.show_popup = self.popup().is_some();
                    }
                }
                runtime::Effect::Notify { profile, install_id, id, source, title, message } => {
                    if self.extension_profile() == Some(profile) && self.model.current_space().is_some_and(|s| !s.private) {
                        let text = format!("{source}: {title} \u{2014} {message}");
                        if self.ext.notification.as_ref().is_some_and(|(_, p, i, n)| (*p, i, n) != (profile, &install_id, &id)) {
                            effects.extend(self.notification_went(now));
                        }
                        self.toast_as(browser_core::toast::Tone::Info, text.clone());
                        self.ext.notification = Some((text, profile, install_id, id));
                    }
                }
                runtime::Effect::Cookies { profile, request, op } => match self.extension_view(profile, false).filter(|_| D::Device::EXTENSION_COOKIES) {
                    Some(key) => {
                        let (op, cookie) = match op {
                            CookieOp::Read => ("read", Value::Null),
                            CookieOp::Write(cookie) => ("write", cookie.to_json()),
                            CookieOp::Delete(cookie) => ("delete", cookie.to_json()),
                        };
                        effects.push(Effect::Command(
                            key,
                            COOKIES,
                            json!({ "request": request, "op": op, "cookie": cookie, "store": self.persistent_store(profile) }),
                        ));
                    }
                    None => {
                        let why =
                            if D::Device::EXTENSION_COOKIES { "cookies: no tab of this profile is open." } else { "is not available in Tarn on Android." };
                        let outs = self.ext.rt.request_failed(profile, request, &format!("cookies {why}"));
                        effects.extend(self.carry(outs, now));
                    }
                },
                runtime::Effect::Download { profile, request, url, filename } => match self.extension_view(profile, true) {
                    Some(key) => {
                        // The view's answer may come through another view, of another profile, once this tab is gone.
                        let asked = self.ext.transfers.ask(profile, request);
                        effects.push(Effect::Command(key, DOWNLOAD, json!({ "request": asked, "url": url.as_str(), "name": filename })));
                    }
                    None => {
                        let outs = self.ext.rt.request_failed(profile, request, "downloads.download: no tab of this profile is on screen.");
                        effects.extend(self.carry(outs, now));
                    }
                },
                runtime::Effect::AuthFlow { profile, request, url, redirect } => {
                    let busy = self.ext.auth.is_some();
                    if busy || self.extension_profile() != Some(profile) {
                        let why = if busy { "another sign-in window is open." } else { "no window shows this profile." };
                        let outs = self.ext.rt.request_failed(profile, request, &format!("identity.launchWebAuthFlow: {why}"));
                        effects.extend(self.carry(outs, now));
                        continue;
                    }
                    self.seq += 1;
                    // Loaded as the extension's link (S10): its redirects never reach the private network.
                    let load = Load { url: url.to_string(), seq: self.seq, opener: Some(redirect.clone()), file: false, adopt: false, anyway: false };
                    self.ext.auth = Some(AuthSheet { profile, request, redirect, url: url.to_string(), title: String::new(), load, page: None });
                }
                runtime::Effect::AskServers { profile, request, name, servers, .. } => {
                    if self.extension_profile() == Some(profile) {
                        let (title, detail) = browser_core::tarn_ext::servers::question(&shown(&name), &servers);
                        self.ext.servers_asks.push(ServersAsk { profile, request, title, detail });
                    } else {
                        let outs = self.ext.rt.request_failed(profile, request, "permissions.request: no window shows this profile.");
                        effects.extend(self.carry(outs, now));
                    }
                }
                runtime::Effect::EndAskServers { profile, request } => self.ext.servers_asks.retain(|a| (a.profile, a.request) != (profile, request)),
                runtime::Effect::ServersChanged { profile, install_id } => {
                    self.refresh_servers(profile, Some(&install_id));
                    let servers = self.page_servers_prop(profile, &install_id, PageKind::Background);
                    effects.push(Effect::PageServers(install_id, servers));
                }
                runtime::Effect::EndAuthFlow { profile, request } => {
                    if self.ext.auth.as_ref().is_some_and(|a| (a.profile, a.request) == (profile, request)) {
                        self.ext.auth = None;
                    }
                }
                runtime::Effect::CloseTab { profile, tab } => {
                    let key = TabKey { private: false, id: tab as Id };
                    if self.extension_profile() == Some(profile) && self.model.tab(key).is_some() {
                        self.close_or_unload(key);
                    }
                }
                runtime::Effect::ReloadTab { profile, tab } => {
                    let key = TabKey { private: false, id: tab as Id };
                    if self.extension_profile() == Some(profile)
                        && self.model.tab(key).is_some()
                        && let Some(url) = self.reload_target(key)
                    {
                        let opener = self.committed_opener(key);
                        self.load_in(key, &url, Some(opener));
                    }
                }
                runtime::Effect::ScriptsChanged(profile) => {
                    for store_id in self.tab_stores(profile).into_iter().filter(|_| D::Device::worlds_supported()) {
                        D::Device::set_scripts(&store_id, self.ext.rt.scripts(profile));
                    }
                }
                runtime::Effect::RulesChanged(profile) => effects.push(Effect::RulesDue(profile)),
                runtime::Effect::RunScript { profile, install_id, tab, run, request } => {
                    let Some(world) = World::for_install(&install_id) else { continue };
                    let key = TabKey { private: false, id: tab as Id };
                    let live = self.extension_profile() == Some(profile) && self.model.lifecycle.live().any(|k| k == key) && D::Device::worlds_supported();
                    if live {
                        effects.push(Effect::Command(key, RUN, run_command::<D>(&world, request, &run)));
                    } else {
                        let done = self.ext.rt.script_done(profile, &world, request, Vec::new(), now);
                        effects.extend(self.carry(done, now));
                    }
                }
                runtime::Effect::Unnotify { profile, install_id, id } => {
                    if self.ext.notification.as_ref().is_some_and(|(_, p, i, n)| (*p, i, n) == (profile, &install_id, &id)) {
                        if self.can_open_notification() {
                            self.show_download_notice();
                        }
                        self.ext.notification = None;
                    }
                }
                runtime::Effect::Close(_) | runtime::Effect::ActionChanged(_) => {}
            }
        }
        effects
    }

    /// A live view of a persistent tab of `profile` on screen to carry out an extension's call in:
    /// the active tab, or with `front` false any live one.
    fn extension_view(&self, profile: Id, front: bool) -> Option<TabKey> {
        let usable = |k: &TabKey| !k.private && self.model.tab(*k).is_some() && self.model.lifecycle.live().any(|l| l == *k);
        let on_screen = self.extension_profile() == Some(profile);
        let active = self.model.active.filter(usable);
        let any = || self.model.lifecycle.live().find(|k| usable(k) && self.model.profile_of(&self.core, *k) == Some(profile));
        if front { active.filter(|_| on_screen) } else { active.filter(|_| on_screen).or_else(any) }
    }

    /// A view's answer to `RUN`.
    pub(crate) fn extension_script_done(&mut self, key: TabKey, data: &Value, now: Instant) -> Vec<Effect> {
        let world = data.get("world").and_then(Value::as_str).and_then(World::parse);
        let (Some(profile), Some(world), Some(request)) = (self.model.profile_of(&self.core, key), world, data.get("request").and_then(Value::as_u64)) else {
            return Vec::new();
        };
        let results = data.get("results").and_then(Value::as_array).into_iter().flatten().filter_map(|r| {
            let frame = r.get(0).and_then(Value::as_u64).map(engine::tarn_ext::FrameId)?;
            Some((frame, r.get(1).and_then(Value::as_str).map(str::to_owned)))
        });
        let outs = self.ext.rt.script_done(profile, &world, request, results.collect(), now);
        self.carry(outs, now)
    }

    /// A view's answer to `COOKIES`: the profile's jar, or whether the write went through.
    pub(crate) fn extension_cookies(&mut self, key: TabKey, data: &Value, now: Instant) -> Vec<Effect> {
        let (Some(profile), Some(request)) = (self.model.profile_of(&self.core, key).filter(|_| !key.private), data.get("request").and_then(Value::as_u64))
        else {
            return Vec::new();
        };
        let outs = match data.get("jar").and_then(Value::as_array) {
            Some(jar) => {
                let jar: Vec<engine::cookies::Cookie> = jar.iter().filter_map(engine::cookies::Cookie::from_json).collect();
                let (tabs, policy) = (self.tab_infos(profile), self.policy(profile));
                self.ext.rt.cookies_read(profile, request, &jar, &Call { tabs: &tabs, store: Some(&self.core.disk), policy: &policy, now })
            }
            None if data.get("ok") == Some(&Value::Bool(true)) => self.ext.rt.cookie_written(profile, request, Ok(())),
            None => self.ext.rt.cookie_written(profile, request, Err("cookies.set: the cookie could not be stored.".to_owned())),
        };
        self.carry(outs, now)
    }

    /// A `download` event of a view: the answer to `DOWNLOAD` when it carries its request, else a
    /// change of a download an extension started (`downloads.onChanged`).
    pub(crate) fn extension_download(&mut self, data: &Value, now: Instant) -> Vec<Effect> {
        let text = |k: &str| data.get(k).and_then(Value::as_str);
        let asked = data.get("request").and_then(Value::as_u64);
        let outs =
            self.ext.transfers.event(&mut self.ext.rt, text("id").unwrap_or_default(), text("state").unwrap_or_default(), asked, text("name"), text("message"));
        self.carry(outs, now)
    }

    /// An event of the sign-in sheet's view: it ends at the extension's redirect or a warned site,
    /// and a level its view cannot change loads the page again in a fresh one.
    pub fn auth_event(&mut self, name: &str, data: &Value, now: Instant) -> Vec<Effect> {
        let text = |k: &str| data.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        self.note_unopened("auth", name, &text("url"));
        match name {
            engine::tarn_ext::AUTH_STOP_EVENT => return self.finish_auth(Url::parse(&text("url")).ok(), now),
            "blocked" if text("reason") == "listed" && shield::Category::parse(&text("category")).is_some_and(shield::Category::warns) => {
                return self.finish_auth(None, now);
            }
            _ => {}
        }
        let Some(auth) = self.ext.auth.as_mut() else { return Vec::new() };
        match name {
            "blocked" if text("reason") == "rebuild" => {
                self.seq += 1;
                auth.load = Load { url: text("url"), seq: self.seq, opener: Some(auth.url.clone()), file: false, adopt: false, anyway: false };
                auth.page = None;
            }
            "committed" | "finished" if !text("url").is_empty() => {
                (auth.url, auth.title) = (text("url"), text("title"));
                if name == "committed" {
                    auth.page = Some(auth.url.clone());
                }
            }
            "title" => auth.title = text("title"),
            _ => {}
        }
        Vec::new()
    }

    pub fn auth_insecure(&self) -> bool {
        self.ext.auth.as_ref().is_some_and(|auth| self.committed_not_secure((false, auth.profile), self.opened("auth", auth.page.as_deref())))
    }

    /// Closes the sign-in sheet: the extension hears `redirect`, or that the user did not approve.
    pub fn finish_auth(&mut self, redirect: Option<Url>, now: Instant) -> Vec<Effect> {
        let Some(auth) = self.ext.auth.take() else { return Vec::new() };
        let outs = self.ext.rt.auth_flow_done(auth.profile, auth.request, redirect.as_ref());
        self.carry(outs, now)
    }

    /// Closes the sign-in sheet of `profile`, whose data or level is about to change.
    pub fn close_auth_of(&mut self, profile: Id) {
        if self.ext.auth.as_ref().is_some_and(|a| a.profile == profile) {
            let effects = self.finish_auth(None, Instant::now());
            self.ext.queued.extend(effects);
        }
    }

    /// The user cancelled the transfer `id`; an extension that started it hears so.
    pub(crate) fn extension_download_cancelled(&mut self, id: &str, now: Instant) -> Vec<Effect> {
        let outs = self.ext.transfers.cancelled(&mut self.ext.rt, id);
        self.carry(outs, now)
    }

    /// What an extension's navigation of `key` is judged from (S10): the page the tab committed,
    /// never an address it was only asked to load; opaque without one.
    fn committed_opener(&self, key: TabKey) -> String {
        self.pages.get(&key).and_then(|p| p.committed.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| "about:blank".to_owned())
    }

    /// The page `tabs.reload` loads again: the tab's page, else the address it sleeps on.
    fn reload_target(&self, key: TabKey) -> Option<String> {
        let page = self.pages.get(&key).and_then(|p| p.committed.clone().or_else(|| Some(p.url.clone())));
        page.filter(|u| !u.is_empty()).or_else(|| self.model.tab(key).map(|t| t.url.clone()).filter(|u| !u.is_empty()))
    }

    /// The profile's or a site's Shield level changed: at Lockdown the profile's extension pages and
    /// sign-in sheet close, at any level the pages that lose a server they could reach.
    pub fn extension_level_changed(&mut self, profile: Id) {
        let policy = self.policy(profile);
        if policy.level == ShieldLevel::Lockdown {
            self.close_auth_of(profile);
        }
        let outs = self.ext.rt.level_changed(profile, &policy, &self.core.disk);
        let effects = self.carry(outs, Instant::now());
        self.ext.queued.extend(effects);
        self.refresh_servers(profile, None);
    }

    /// Forgets the install's site answers, stored and of this session: it asks again on every site.
    pub fn forget_site_answers(&mut self, profile: Id, install_id: &str) -> Result<(), String> {
        self.ext.rt.forget_answers(&self.core.disk, profile, install_id).map_err(|e| e.to_string())?;
        self.push_rules(profile, Instant::now());
        Ok(())
    }

    /// The action entries of the profile on screen, with their title and badge for the active tab.
    pub fn action_items(&self) -> Vec<ActionItem> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        self.ext.rt.actions(profile, self.model.active.map(|k| k.id as u64))
    }

    /// The user ran an install's command other than `_execute_action` from the command bar.
    pub fn run_command(&mut self, install_id: &str, name: &str, now: Instant) -> Vec<Effect> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        let tab = self.model.active.and_then(|k| self.tab_infos(profile).into_iter().find(|t| t.id == k.id as u64));
        let mut effects = self.route(profile, now, |rt, call| rt.command(profile, install_id, name, tab.as_ref(), call));
        effects.extend(std::mem::take(&mut self.ext.queued));
        effects
    }

    /// The user chose an action entry: its popup opens, or its background hears `onClicked`.
    pub fn click_action(&mut self, install_id: &str, now: Instant) -> Vec<Effect> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        let Some(tab) = self.model.active.and_then(|k| self.tab_infos(profile).into_iter().find(|t| t.id == k.id as u64)) else { return Vec::new() };
        let mut effects = self.route(profile, now, |rt, call| rt.clicked(profile, install_id, &tab, call));
        if self.popup().is_none()
            && let Some(page) = self.page(profile, install_id, PageKind::Popup)
        {
            self.ext.rt.page_opened(profile, install_id, PageKind::Popup, page, now);
        }
        effects.extend(std::mem::take(&mut self.ext.queued));
        effects
    }

    /// Opens the install's options page or side panel (`kind`) in the popup's place; an open popup
    /// closes first, and such a page already open stays.
    pub fn open_options(&mut self, profile: Id, install_id: &str, kind: PageKind, now: Instant) -> Vec<Effect> {
        if self.ext.rt.page(profile, install_id, kind).is_some() {
            return std::mem::take(&mut self.ext.queued);
        }
        let mut effects = self.close_popup();
        if let Some(page) = self.page(profile, install_id, kind) {
            self.ext.rt.page_opened(profile, install_id, kind, page, now);
        }
        effects.extend(std::mem::take(&mut self.ext.queued));
        effects
    }

    /// The action popup or options page on screen.
    pub fn popup(&self) -> Option<PageView> {
        self.ext.rt.pages().find(|(_, _, kind, _)| !matches!(kind, PageKind::Background | PageKind::Offscreen)).map(|(_, _, _, page)| page.clone())
    }

    pub fn close_popup(&mut self) -> Vec<Effect> {
        let Some(page) = self.popup() else { return Vec::new() };
        let outs = self.ext.rt.page_closed(page.profile, &page.install_id, page.kind);
        self.carry(outs, Instant::now())
    }

    pub fn active_ask(&self) -> Option<&Ask> {
        self.ext.asks.iter().find(|a| Some(a.tab) == self.model.active)
    }

    /// Allow or Deny, Once (an hour, or until the tab closes) or remembered.
    pub fn answer_ask(&mut self, allow: bool, remember: bool, now: Instant) -> Vec<Effect> {
        let Some(at) = self.ext.asks.iter().position(|a| Some(a.tab) == self.model.active) else { return Vec::new() };
        let ask = self.ext.asks.remove(at);
        let answer = Answer { profile: ask.profile, install_id: ask.install_id.clone(), host: ask.host.clone(), allow, remember, tab: Some(ask.tab.id as u64) };
        self.ext.rt.answer(&answer, &self.core.disk, now);
        self.push_rules(ask.profile, now);
        if allow { vec![Effect::Command(ask.tab, "reload", Value::Null)] } else { Vec::new() }
    }

    pub fn has_extensions(&self) -> bool {
        self.ext.rt.has_installs()
    }

    /// Applies the network rules changed since `Effect::RulesDue`, then answers the calls that changed them.
    pub fn rules_due(&mut self, profile: Id, now: Instant) -> Vec<Effect> {
        self.push_rules(profile, now);
        let replies = self.ext.rt.rules_applied(profile);
        self.carry(replies, now)
    }

    /// Stops idle background pages and renews the network rules when a Once answer ends.
    pub fn extensions_tick(&mut self, now: Instant) -> Vec<Effect> {
        let (outs, expired) = self.ext.rt.tick(now);
        let mut effects = self.carry(outs, now);
        effects.extend(self.extension_tabs_changed(now));
        if expired {
            for profile in self.ext.rt.profiles() {
                self.push_rules(profile, now);
            }
        }
        let live: Vec<TabKey> = self.model.lifecycle.live().collect();
        self.drop_asks(|a| live.contains(&a.tab));
        effects
    }

    /// Keeps the asks `keep` holds; the others were never answered, so their sites may ask again.
    fn drop_asks(&mut self, keep: impl Fn(&Ask) -> bool) {
        let (kept, dropped): (Vec<Ask>, Vec<Ask>) = std::mem::take(&mut self.ext.asks).into_iter().partition(keep);
        self.ext.asks = kept;
        for a in dropped {
            self.ext.rt.prompt_dropped(a.profile, &a.install_id, &a.host);
        }
    }

    /// The pages of the installs on screen hear the tab changes since the last call.
    fn extension_tabs_changed(&mut self, now: Instant) -> Vec<Effect> {
        let Some(profile) = self.extension_profile().filter(|p| self.ext.rt.wants_tab_events(*p)) else { return Vec::new() };
        self.route(profile, now, |rt, call| rt.tabs_changed(profile, call))
    }

    /// A tab's view went away (closed or put to sleep): its pending replies end.
    pub(crate) fn extension_tab_gone(&mut self, key: TabKey, closed: bool) {
        if key.private {
            return;
        }
        self.drop_asks(|a| a.tab != key);
        let outs = self.ext.rt.tab_gone(key.id as u64, closed);
        if closed {
            for profile in self.ext.rt.profiles() {
                self.push_rules(profile, Instant::now());
            }
        }
        let mut effects = self.carry(outs, Instant::now());
        effects.extend(self.extension_tabs_changed(Instant::now()));
        self.ext.queued.extend(effects);
    }

    /// A persistent tab's page started or stopped loading.
    pub(crate) fn extension_loading_changed(&mut self, key: TabKey) {
        if !key.private {
            let effects = self.extension_tabs_changed(Instant::now());
            self.ext.queued.extend(effects);
        }
    }

    /// The tab's main frame committed a new document.
    pub(crate) fn extension_navigated(&mut self, key: TabKey) {
        if let Some(profile) = self.extension_profile().filter(|_| !key.private) {
            let held = self.pages.get(&key).map(|p| p.title.clone()).unwrap_or_default();
            let outs = self.ext.rt.navigated(profile, key.id as u64, &held, Some(&self.tab_url(key)));
            let mut effects = self.carry(outs, Instant::now());
            effects.extend(self.extension_tabs_changed(Instant::now()));
            self.ext.queued.extend(effects);
        }
    }

    /// Loads the profile on screen once it is open.
    pub(crate) fn ensure_extensions(&mut self) {
        if let Some(profile) = self.extension_profile()
            && !self.ext.rt.has_profile(profile)
        {
            self.open_extensions(profile);
        }
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.ext.queued)
    }

    pub fn page_views(&self) -> Vec<PageView> {
        let mut pages: Vec<PageView> = self
            .ext
            .rt
            .pages()
            .filter(|(_, _, kind, _)| matches!(kind, PageKind::Background | PageKind::Offscreen))
            .map(|(_, _, _, page)| page.clone())
            .collect();
        pages.sort_by(|a, b| (a.profile, &a.install_id).cmp(&(b.profile, &b.install_id)));
        pages
    }
}

#[cfg(all(test, not(any(target_os = "ios", target_os = "android"))))]
mod tests;

/// What `RUN` gives a view: the top frame's `scripts` where the run reaches it, and the `subframes`
/// scripts for the subframes `frames` names (`"all"`, or their ids) where the install's world runs.
fn run_command<D: Platform>(world: &World, request: u64, run: &engine::tarn_ext::ScriptRun) -> Value {
    use engine::tarn_ext::{FrameId, RunFrames};
    let top = if run.frames.reaches(FrameId::MAIN) { D::Device::run_scripts(run) } else { Vec::new() };
    let frames = match &run.frames {
        RunFrames::Top => json!([]),
        RunFrames::All => json!("all"),
        RunFrames::Only(ids) => json!(ids.iter().filter(|f| **f != FrameId::MAIN).map(|f| f.0).collect::<Vec<_>>()),
    };
    json!({ "world": world.name(), "request": request, "scripts": top, "subframes": D::Device::subframe_scripts(&run.sources), "frames": frames })
}
