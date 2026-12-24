// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod popup;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use browser_core::Core;
use browser_core::extensions::{EVERY_SITE_SETTING, every_site_setting};
use browser_core::tarn_ext::grants::Answer;
use browser_core::tarn_ext::load_hold;
use browser_core::tarn_ext::router::{CookieOp, From, Sender, TabInfo, Target};
use browser_core::tarn_ext::runtime::{self, Action, Call, Effect, Policy};
use browser_core::tarn_ext::{LoadError, Package};
use engine::tarn_ext::{FrameId, FrameNav, PageKind, World};
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::StreamExt;
use shield::ShieldLevel;
use store::{Id, InstalledExtension};
use url::Url;

use crate::data::{Data, StoreKey};
use crate::webview::ext::{self as view, Event, PageSpec};

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Ask {
        profile: Id,
        tab: u64,
        install: String,
        host: String,
    },
    OpenTab {
        profile: Id,
        url: Url,
        active: bool,
    },
    UpdateTab {
        profile: Id,
        tab: u64,
        url: Option<Url>,
        active: bool,
    },
    OpenOptions {
        profile: Id,
        install: String,
    },
    OpenSidePanel {
        profile: Id,
        install: String,
    },
    AuthFlow {
        profile: Id,
        request: u64,
        url: Url,
        redirect: String,
    },
    /// The profile moved to Lockdown: its sign-in window closes.
    Lockdown(Id),
    /// `downloads.download` in the view of a tab of the profile in front; its download events
    /// carry `asked`.
    Download {
        profile: Id,
        asked: u64,
        url: Url,
        name: Option<String>,
    },
    /// Whether the install's own pages may reach the servers the question names; the answer goes
    /// to `servers_answered`.
    AskServers {
        profile: Id,
        request: u64,
        title: String,
        detail: String,
    },
    /// The install of the sign-in window of `request` stopped: that window closes.
    EndAuthFlow {
        profile: Id,
        request: u64,
    },
    Notify {
        profile: Id,
        install: String,
        id: String,
        text: String,
    },
    Unnotify {
        profile: Id,
        install: String,
        id: String,
    },
    CloseTab {
        profile: Id,
        tab: u64,
    },
    ReloadTab {
        profile: Id,
        tab: u64,
    },
    Changed,
    PageClosed(u64),
}

/// An extension page the runtime keeps open; it is made and closed on the GTK thread.
#[derive(Debug)]
pub struct Page(u64);

impl Drop for Page {
    fn drop(&mut self) {
        view::close_page(self.0);
    }
}

static NEXT_PAGE: AtomicU64 = AtomicU64::new(1);

type Runtime = runtime::Runtime<Page, String>;
type Effects = Vec<Effect<Page>>;
pub type Button = Action<String>;

#[derive(Default)]
struct State {
    core: Option<Rc<Core<Data>>>,
    rt: Runtime,
    uuids: HashMap<Id, String>,
    active: Option<u64>,
    shown: HashMap<Id, Id>,
    loading: HashSet<u64>,
    notes: Option<UnboundedSender<Note>>,
    transfers: runtime::Transfers,
    #[cfg(test)]
    sent: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asking {
    pub name: String,
    pub badge: String,
}

const ICON_PIXELS: u32 = 32;

thread_local! {
    static RT: RefCell<State> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    RT.with_borrow_mut(f)
}

fn tab_prop(tab: u64) -> String {
    format!("false-{tab}")
}

fn note(rt: &mut State, n: Note) {
    #[cfg(test)]
    rt.sent.push(n.clone());
    if let Some(tx) = &rt.notes {
        drop(tx.unbounded_send(n));
    }
}

fn policy(core: &Core<Data>, profile: Id) -> Policy {
    core.extension_policy(profile, every_site_setting(core.disk.setting(EVERY_SITE_SETTING).ok().flatten().as_deref()))
}

pub fn ui_locales() -> Vec<String> {
    let lang = std::env::var("LANGUAGE").ok().or_else(|| std::env::var("LANG").ok()).unwrap_or_default();
    let mut out: Vec<String> =
        lang.split(':').map(|l| l.split(['.', '@']).next().unwrap_or_default().replace('_', "-")).filter(|l| !l.is_empty() && l != "C").collect();
    out.push("en".to_owned());
    out
}

impl State {
    fn core(&self) -> Option<Rc<Core<Data>>> {
        self.core.clone()
    }

    fn gate(&mut self, profile: Id, tab: u64, world: &World, nav: &FrameNav) -> Vec<usize> {
        let Some(core) = self.core() else { return Vec::new() };
        let view_level = core.level(false, profile, Some(nav.top)).unwrap_or(ShieldLevel::Lockdown);
        let decision = self.rt.gate(profile, world, nav, &policy(&core, profile), view_level, Instant::now());
        if let Some(host) = decision.ask {
            note(self, Note::Ask { profile, tab, install: world.install_id().to_owned(), host });
        }
        decision.run
    }

    fn profile_of(&self, store: &str) -> Option<Id> {
        let core = self.core()?;
        let profiles = core.profiles.borrow();
        let uses = |rt: &browser_core::ProfileRuntime<Data>| rt.profile.data_store_uuid == store || rt.data_of(Some(store)).is_some();
        let mut users = profiles.iter().filter(|((private, _), rt)| !private && uses(rt)).map(|((_, id), rt)| (*id, rt));
        let (only, rt) = users.next().filter(|_| users.next().is_none())?;
        self.uuids.get(&only).is_some_and(|own| *own == rt.profile.data_store_uuid).then_some(only)
    }

    /// The website data stores the profile's tabs use: its own and those of its spaces.
    fn stores(&self, profile: Id) -> Vec<String> {
        let (Some(core), Some(own)) = (self.core(), self.uuids.get(&profile)) else { return Vec::new() };
        std::iter::once(own.clone()).chain(core.disk.space_stores(profile).unwrap_or_default()).collect()
    }

    fn rule_ids(&self, profile: Id) -> Vec<(String, String)> {
        self.rt
            .rules(profile)
            .into_iter()
            .flatten()
            .map(|(id, json)| {
                let hash = shield::groups::hex(shield::lists::fingerprint(&[json]));
                (format!("tarn-ext-{id}-{}", &hash[..16]), json.clone())
            })
            .collect()
    }

    /// Hands the profile's worlds and rules to its views.
    fn push(&mut self, profile: Id) {
        for store in self.stores(profile) {
            view::set_scripts(store, self.rt.scripts(profile).iter().map(|w| (**w).clone()).collect());
        }
        self.rt.reset_rules(profile);
        self.push_rules(profile);
    }

    /// The profile's network rules where its installs hold grants now; sent when they changed.
    fn push_rules(&mut self, profile: Id) {
        let Some(core) = self.core().filter(|_| self.uuids.contains_key(&profile)) else { return };
        if self.rt.update_rules(profile, &policy(&core, profile), Instant::now()).is_some() {
            self.stores(profile).into_iter().for_each(|store| view::set_rules(store, self.rule_ids(profile)));
        }
    }

    fn push_all_rules(&mut self) {
        self.rt.profiles().into_iter().for_each(|p| self.push_rules(p));
    }

    fn tabs(&self, profile: Id) -> Vec<TabInfo> {
        let Some(core) = self.core() else { return Vec::new() };
        let mut tabs = TabInfo::listed(&core.disk, profile);
        let active_space = tabs.iter().find(|t| Some(t.id) == self.active).map(|t| t.window_id);
        for t in &mut tabs {
            t.active = Some(t.id) == self.active;
            t.current_window = Some(t.window_id) == active_space;
            t.shown = self.shown.values().any(|space| *space as u64 == t.window_id);
            t.loading = self.loading.contains(&t.id);
        }
        tabs
    }

    /// Runs `f` with the profile's tabs and policy; a change to the installs' menu items redraws
    /// the tabs' `extensionMenu`.
    fn call(&mut self, profile: Id, f: impl FnOnce(&mut Runtime, &Call) -> Effects) -> Effects {
        let Some(core) = self.core() else { return Vec::new() };
        let tabs = self.tabs(profile);
        let policy = policy(&core, profile);
        let menus = self.rt.menu_revision();
        let effects = f(&mut self.rt, &Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() });
        if self.rt.menu_revision() != menus {
            note(self, Note::Changed);
        }
        effects
    }

    fn tabs_changed(&mut self) -> Effects {
        let listening: Vec<Id> = self.rt.profiles().into_iter().filter(|p| self.rt.wants_tab_events(*p)).collect();
        listening.into_iter().flat_map(|profile| self.call(profile, |rt, call| rt.tabs_changed(profile, call))).collect()
    }

    fn lists(&self) -> Vec<String> {
        self.core().map(|c| shield::groups::switched_on(|k| c.disk.setting(k).ok().flatten())).unwrap_or_default()
    }

    fn page_spec(&self, profile: Id, install_id: &str, kind: PageKind) -> Option<PageSpec> {
        let core = self.core()?;
        let policy = policy(&core, profile);
        let url = self.rt.page_url(profile, install_id, kind, &policy)?;
        let l = self.rt.loaded(profile, install_id)?;
        let key = core.profiles.borrow().get(&(false, profile)).map(|rt| rt.data().key.clone());
        let (rules, cors) = self.page_servers(&core, profile, install_id, kind);
        Some(PageSpec {
            key: key.or_else(|| Some(StoreKey::Persistent(self.uuids.get(&profile)?.clone())))?,
            level: policy.level,
            lists: self.lists(),
            origin: l.package.origin_id.clone(),
            url,
            bootstrap: l.package.bootstrap(true),
            resources: self.rt.resolver(profile)?.handler(),
            rules,
            cors,
        })
    }

    /// The rules and CORS patterns of the install's own pages, from the servers the user granted them.
    fn page_servers(&self, core: &Core<Data>, profile: Id, install_id: &str, kind: PageKind) -> (Option<String>, Vec<String>) {
        let servers = self.rt.page_servers(profile, install_id, kind, &core.disk, &policy(core, profile));
        servers.map_or_else(Default::default, |s| (s.rules(), s.cors_patterns()))
    }

    /// Gives the profile's open extension pages, or only those of `install`, the servers they may reach now.
    fn refresh_servers(&self, profile: Id, install: Option<&str>) {
        let Some(core) = self.core() else { return };
        let level = policy(&core, profile).level;
        for (_, install, kind, page) in
            self.rt.pages().filter(|(p, i, k, _)| *p == profile && install.is_none_or(|x| x == *i) && browser_core::tarn_ext::servers::reaches_servers(*k))
        {
            let (rules, cors) = self.page_servers(&core, profile, install, kind);
            view::set_servers(page.0, level, self.lists(), rules, cors);
        }
    }
}

/// Carries out the runtime's effects, outside its borrow.
fn carry_out(effects: Effects) {
    for effect in effects {
        match effect {
            Effect::Post { profile, install_id, target, json } => {
                let Some(world) = World::for_install(&install_id) else { continue };
                match target {
                    Target::Frame { tab, frame } => view::post(Some(tab_prop(tab)), world, Some(frame), json),
                    Target::Tab(tab) => view::post(Some(tab_prop(tab)), world, None, json),
                    Target::AllTabs => view::post(None, world, None, json),
                    Target::Page(kind) => {
                        if let Some(page) = with(|rt| rt.rt.page(profile, &install_id, kind).map(|p| p.0)) {
                            view::post_page(page, json);
                        }
                    }
                }
            }
            Effect::StartBackground { profile, install_id } => drop(start_page(profile, &install_id, PageKind::Background)),
            Effect::StartOffscreen { profile, install_id } => drop(start_page(profile, &install_id, PageKind::Offscreen)),
            Effect::Close(page) => {
                let id = page.0;
                drop(page);
                with(|rt| note(rt, Note::PageClosed(id)));
            }
            Effect::OpenTab { profile, url, active } => with(|rt| note(rt, Note::OpenTab { profile, url, active })),
            Effect::UpdateTab { profile, tab, url, active } => with(|rt| note(rt, Note::UpdateTab { profile, tab, url, active })),
            Effect::OpenOptions { profile, install_id } => with(|rt| note(rt, Note::OpenOptions { profile, install: install_id })),
            Effect::CloseTab { profile, tab } => with(|rt| note(rt, Note::CloseTab { profile, tab })),
            Effect::ReloadTab { profile, tab } => with(|rt| note(rt, Note::ReloadTab { profile, tab })),
            Effect::ActionChanged(_) => with(|rt| note(rt, Note::Changed)),
            Effect::ScriptsChanged(profile) => with(|rt| rt.push(profile)),
            Effect::RulesChanged(profile) => {
                webkit6::glib::timeout_add_local_once(runtime::RULES_DELAY, move || {
                    carry_out(with(|rt| {
                        rt.push_rules(profile);
                        rt.rt.rules_applied(profile)
                    }))
                });
            }
            Effect::OpenSidePanel { profile, install_id } => with(|rt| note(rt, Note::OpenSidePanel { profile, install: install_id })),
            Effect::Notify { profile, install_id, id, source, title, message } => {
                with(|rt| note(rt, Note::Notify { profile, install: install_id, id, text: format!("{source}: {title} \u{2014} {message}") }))
            }
            Effect::Unnotify { profile, install_id, id } => with(|rt| note(rt, Note::Unnotify { profile, install: install_id, id })),
            Effect::Cookies { profile, request, op } => cookies(profile, request, op),
            Effect::Download { profile, request, url, filename } => with(|rt| {
                let asked = rt.transfers.ask(profile, request);
                note(rt, Note::Download { profile, asked, url, name: filename });
            }),
            Effect::AuthFlow { profile, request, url, redirect } => with(|rt| note(rt, Note::AuthFlow { profile, request, url, redirect })),
            Effect::EndAuthFlow { profile, request } => with(|rt| note(rt, Note::EndAuthFlow { profile, request })),
            Effect::AskServers { profile, request, name, servers, .. } => {
                let (title, detail) = browser_core::tarn_ext::servers::question(&browser_core::theme_fetch::shown(&name), &servers);
                with(|rt| note(rt, Note::AskServers { profile, request, title, detail }));
            }
            // The platform alert cannot be closed from here; the runtime ignores its late answer.
            Effect::EndAskServers { .. } => {}
            Effect::ServersChanged { profile, install_id } => with(|rt| rt.refresh_servers(profile, Some(&install_id))),
            Effect::RunScript { profile, install_id, tab, run, request } => {
                if let Some(world) = World::for_install(&install_id) {
                    view::run(profile, tab_prop(tab), world, run, request);
                }
            }
        }
    }
}

/// Carries out a `cookies` call on the profile's own WebKitGTK jar.
fn cookies(profile: Id, request: u64, op: CookieOp) {
    let Some(key) = with(|rt| rt.uuids.get(&profile).cloned()).map(StoreKey::Persistent) else {
        return carry_out(with(|rt| rt.rt.request_failed(profile, request, "The profile is not open.")));
    };
    let written = move |result: Result<(), String>| carry_out(with(|rt| rt.rt.cookie_written(profile, request, result)));
    match op {
        CookieOp::Read => crate::webview::session::cookies(&key, move |jar| {
            carry_out(with(|rt| rt.call(profile, |rt, call| rt.cookies_read(profile, request, &jar, call))));
        }),
        CookieOp::Write(cookie) => crate::webview::session::set_cookie(&key, &cookie, move |ok| {
            written(if ok { Ok(()) } else { Err("cookies.set: the cookie could not be stored.".to_owned()) });
        }),
        CookieOp::Delete(cookie) => crate::webview::session::delete_cookie(&key, &cookie, move || written(Ok(()))),
    }
}

fn start_page(profile: Id, install_id: &str, kind: PageKind) -> Option<u64> {
    let spec = with(|rt| rt.page_spec(profile, install_id, kind))?;
    let id = NEXT_PAGE.fetch_add(1, Ordering::Relaxed);
    let returned = with(|rt| rt.rt.page_opened(profile, install_id, kind, Page(id), Instant::now()));
    let kept = returned.as_ref().is_none_or(|p| p.0 != id);
    if kept {
        view::open_page(id, spec);
    }
    if let Some(old) = returned.filter(|p| p.0 != id) {
        let old_id = old.0;
        drop(old);
        with(|rt| note(rt, Note::PageClosed(old_id)));
    }
    kept.then_some(id)
}

/// Connects the views on the GTK thread to this thread's runtime; their questions and page
/// messages arrive on the receiver, for `on_event`.
pub fn connect() -> UnboundedReceiver<Event> {
    let (tx, rx) = unbounded();
    view::connect(tx);
    rx
}

pub fn on_event(event: Event) {
    match event {
        Event::Frame(frame) => {
            let view::Frame { request, tab, store, worlds, url, top, main } = *frame;
            let nav = FrameNav { url: &url, top: &top, main_frame: main };
            let tab: Option<u64> = tab.strip_prefix("false-").and_then(|t| t.parse().ok());
            let runs = with(|rt| {
                let (Some(profile), Some(tab)) = (rt.profile_of(&store), tab) else { return Vec::new() };
                worlds
                    .into_iter()
                    .map(|w| {
                        let run = rt.gate(profile, tab, &w, &nav);
                        (w, run)
                    })
                    .collect()
            });
            view::answer(request, runs);
        }
        Event::PageMessage { page, json } => {
            let Some((profile, install_id, kind)) = page_of(page) else { return };
            let sender = Sender { install_id, from: From::Page(kind), origin: None };
            carry_out(with(|rt| rt.call(profile, |rt, call| rt.handle(profile, &sender, &json, call))));
        }
        Event::ScriptDone { profile, world, request, result } => {
            carry_out(with(|rt| rt.rt.script_done(profile, &world, request, vec![(FrameId::MAIN, result)], Instant::now())));
        }
        Event::PageFailed { page } => {
            let Some((profile, install_id, kind)) = page_of(page) else { return };
            eprintln!("tarn: a page of extension {install_id} could not open");
            carry_out(with(|rt| rt.rt.page_closed(profile, &install_id, kind)));
        }
    }
}

fn page_of(page: u64) -> Option<(Id, String, PageKind)> {
    with(|rt| rt.rt.pages().find(|(_, _, _, p)| p.0 == page).map(|(profile, install, kind, _)| (profile, install.to_owned(), kind)))
}

/// Runs `future` on this thread for as long as it needs, whatever view started it.
fn detached(future: impl Future<Output = ()> + 'static) {
    nsh_core::prelude::Owner::detached().run(|| drop(nsh_core::prelude::spawn(future)));
}

pub fn init(core: Rc<Core<Data>>) -> UnboundedReceiver<Note> {
    let (tx, rx) = unbounded();
    let profiles: Vec<Id> = core.disk.profiles().unwrap_or_default().into_iter().map(|p| p.id).collect();
    with(|rt| {
        rt.core = Some(core);
        rt.notes = Some(tx);
    });
    let mut events = connect();
    detached(async move {
        while let Some(event) = events.next().await {
            on_event(event);
        }
    });
    for profile in profiles {
        hold_loads(profile);
        reload(profile);
    }
    rx
}

/// At startup a profile's tab loads wait for its installs' network rules, as in Chrome.
fn hold_loads(profile: Id) {
    let Some(core) = with(|rt| rt.core()) else { return };
    let Ok(row) = core.disk.profile(profile) else { return };
    let rows = core.disk.extensions(profile).unwrap_or_default();
    let installs = load_hold::held_installs(rows, runtime::row_dir, false, policy(&core, profile).level);
    if !row.is_private && !installs.is_empty() {
        let spaces = core.disk.space_stores(profile).unwrap_or_default();
        spaces.into_iter().chain([row.data_store_uuid]).for_each(|store| view::hold_loads(store, installs.clone()));
    }
}

type Results = Vec<(InstalledExtension, Result<Package, LoadError>)>;

pub fn reload(profile: Id) {
    let Some(core) = with(|rt| rt.core()) else { return };
    let Ok(row) = core.disk.profile(profile) else { return };
    if row.is_private {
        return;
    }
    let rows: Vec<InstalledExtension> = core.disk.extensions(profile).unwrap_or_default().into_iter().filter(|r| r.enabled).collect();
    let seed = row.data_store_uuid.clone();
    if rows.is_empty() {
        return apply(profile, &seed, Vec::new());
    }
    let locales = ui_locales();
    detached(async move {
        let worker = seed.clone();
        let results = nsh_core::prelude::blocking(move || runtime::load_rows(rows, runtime::row_dir, false, &worker, &locales)).await.unwrap_or_default();
        apply(profile, &seed, results);
    });
}

pub fn restart(profile: Id) {
    if let Some(seed) = with(|rt| rt.uuids.get(&profile).cloned()) {
        apply(profile, &seed, Vec::new());
    }
    reload(profile);
}

/// A space of the profile uses another website data store now.
pub fn stores_changed(profile: Id) {
    with(|rt| rt.push(profile));
}

pub fn unload(profile: Id, seed: &str) {
    apply(profile, seed, Vec::new());
}

fn icon_file(package: &Package) -> Option<String> {
    let bytes = package.icon_png(ICON_PIXELS)?;
    let dir = crate::data::root().join("extension-icons");
    let path = dir.join(format!("{}.png", package.origin_id));
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)).ok()?;
    Some(path.to_string_lossy().into_owned())
}

fn apply(profile: Id, seed: &str, results: Results) {
    let Some(core) = with(|rt| rt.core()) else { return };
    let (effects, failed) = with(|rt| {
        rt.uuids.insert(profile, seed.to_owned());
        let call = Call { tabs: &[], store: Some(&core.disk), policy: &policy(&core, profile), now: Instant::now() };
        let done = rt.rt.replace(profile, results, &core.disk, icon_file, &call);
        rt.push(profile);
        rt.stores(profile).into_iter().for_each(view::release_loads);
        note(rt, Note::Changed);
        done
    });
    for (row, error) in failed {
        match error {
            LoadError::Changed => eprintln!("tarn: the files of extension {} changed on disk; it was turned off", row.install_id),
            LoadError::Refused(why) => eprintln!("tarn: extension {} was not loaded: {why}", row.install_id),
        }
    }
    carry_out(effects);
}

pub fn message(profile: Id, tab: u64, world: &str, json: &str) {
    let Some(world) = World::parse(world) else { return };
    let sender = Sender { install_id: world.install_id().to_owned(), from: From::Tab { tab, frame: FrameId::MAIN }, origin: None };
    carry_out(with(|rt| rt.call(profile, |rt, call| rt.handle(profile, &sender, json, call))));
}

/// A window activated `tab` while showing `space`; `None` for both in a private space or burner tab.
pub fn activated(window: Id, tab: Option<u64>, space: Option<Id>) {
    carry_out(with(|rt| {
        rt.active = tab;
        match space {
            Some(space) => rt.shown.insert(window, space),
            None => rt.shown.remove(&window),
        };
        rt.tabs_changed()
    }));
}

pub fn window_closed(window: Id) {
    with(|rt| rt.shown.remove(&window));
}

/// A persistent tab's page started or stopped loading.
pub fn loading(tab: u64, on: bool) {
    carry_out(with(|rt| {
        if on {
            rt.loading.insert(tab)
        } else {
            rt.loading.remove(&tab)
        };
        rt.tabs_changed()
    }));
}

#[cfg(test)]
pub fn is_loading(tab: u64) -> bool {
    with(|rt| rt.loading.contains(&tab))
}

pub fn tab_closed(tab: u64) {
    carry_out(with(|rt| {
        rt.loading.remove(&tab);
        let mut effects = rt.rt.tab_gone(tab, true);
        rt.push_all_rules();
        effects.extend(rt.tabs_changed());
        effects
    }));
}

pub fn prompt_dropped(profile: Id, install_id: &str, host: &str) {
    with(|rt| rt.rt.prompt_dropped(profile, install_id, host));
}

pub fn navigated(profile: Id, tab: u64, held_title: &str, held_url: Option<&str>) {
    carry_out(with(|rt| {
        let mut effects = rt.rt.navigated(profile, tab, held_title, held_url);
        effects.extend(rt.tabs_changed());
        effects
    }));
}

pub fn expect(profile: Id, install_id: &str, update: bool) {
    with(|rt| rt.rt.expect(profile, install_id, if update { runtime::Reason::Update } else { runtime::Reason::Install }));
}

pub fn tick() {
    let effects = with(|rt| {
        if !rt.rt.has_installs() {
            return Vec::new();
        }
        let (mut effects, expired) = rt.rt.tick(Instant::now());
        if expired {
            rt.push_all_rules();
        }
        effects.extend(rt.tabs_changed());
        effects
    });
    carry_out(effects);
}

pub fn buttons(profile: Id, tab: Option<u64>) -> Vec<Button> {
    with(|rt| rt.rt.actions(profile, tab))
}

pub fn commands(profile: Id) -> Vec<(String, String, browser_core::tarn_ext::manifest::Command)> {
    with(|rt| rt.rt.commands(profile))
}

/// The sign-in window of an `AuthFlow` stopped at `redirect`, or closed (`None`).
pub fn auth_done(profile: Id, request: u64, redirect: Option<&Url>) {
    carry_out(with(|rt| rt.rt.auth_flow_done(profile, request, redirect)));
}

/// A view's download event: the answer to `Note::Download` or a change of the download it became.
pub fn download_event(data: &serde_json::Value) {
    let text = |k: &str| data[k].as_str();
    carry_out(with(|rt| {
        let State { transfers, rt, .. } = rt;
        transfers.event(rt, text("id").unwrap_or_default(), text("state").unwrap_or_default(), data["request"].as_u64(), text("name"), text("message"))
    }));
}

/// No tab of the profile was in front to take a `Note::Download`.
pub fn download_failed(asked: u64) {
    let why = Some("no tab of this profile is on screen.");
    carry_out(with(|rt| {
        let State { transfers, rt, .. } = rt;
        transfers.event(rt, "", "failed", Some(asked), None, why)
    }));
}

/// No window could show the sign-in window of an `AuthFlow`.
pub fn auth_failed(profile: Id, request: u64) {
    let why = "identity.launchWebAuthFlow: no window shows this profile, or another window of it shows a page over it.";
    carry_out(with(|rt| rt.rt.request_failed(profile, request, why)));
}

/// The user answered a `Note::AskServers`; closing the question without an answer is `allow` false.
pub fn servers_answered(profile: Id, request: u64, allow: bool) {
    carry_out(with(|rt| rt.core().map(|core| rt.rt.servers_answered(profile, request, allow, &core.disk, Instant::now())).unwrap_or_default()));
}

/// No window shows the profile to ask a `Note::AskServers` in.
pub fn servers_failed(profile: Id, request: u64) {
    carry_out(with(|rt| rt.rt.request_failed(profile, request, "permissions.request: no window shows this profile.")));
}

/// The user clicked (`clicked`) the notification `id` of an install, or it went away unclicked.
pub fn notification_event(profile: Id, install_id: &str, id: &str, clicked: bool) {
    carry_out(with(|rt| rt.call(profile, |rt, call| rt.notification_event(profile, install_id, id, clicked, call))));
}

/// The user ran an install's command other than `_execute_action`, with `tab` in front.
pub fn command(profile: Id, install_id: &str, name: &str, tab: Option<u64>) {
    let effects = with(|rt| {
        let info = tab.and_then(|t| rt.tabs(profile).into_iter().find(|i| i.id == t));
        rt.call(profile, |rt, call| rt.command(profile, install_id, name, info.as_ref(), call))
    });
    carry_out(effects);
}

/// What the installs add to `page`'s context menu, as the tab's `extensionMenu` prop.
pub fn page_menu(profile: Id, page: &Url) -> serde_json::Value {
    with(|rt| rt.core().map_or(serde_json::Value::Null, |core| rt.rt.page_menu(profile, page, &policy(&core, profile), Instant::now()).to_json()))
}

/// The user chose an entry the tab's `extensionMenu` listed.
pub fn menu_clicked(profile: Id, install_id: &str, id: &str, ctx: &engine::tarn_ext::MenuContext, tab: u64) {
    let effects = with(|rt| {
        let Some(info) = rt.tabs(profile).into_iter().find(|t| t.id == tab) else { return Vec::new() };
        rt.call(profile, |rt, call| rt.menu_clicked(profile, install_id, id, ctx, &info, call))
    });
    carry_out(effects);
}

pub fn clicked(profile: Id, install_id: &str, tab: u64) -> bool {
    let (popup, effects) = with(|rt| {
        let popup = rt.rt.has_popup(profile, install_id);
        let Some(info) = rt.tabs(profile).into_iter().find(|t| t.id == tab) else { return (false, Vec::new()) };
        (popup, rt.call(profile, |rt, call| rt.clicked(profile, install_id, &info, call)))
    });
    carry_out(effects);
    popup
}

/// Opens the install's popup or options page; the GTK thread shows the returned page with `show_page`.
pub fn open_page(profile: Id, install_id: &str, kind: PageKind) -> Option<u64> {
    start_page(profile, install_id, kind)
}

pub fn has_options(profile: Id, install_id: &str) -> bool {
    with(|rt| rt.rt.has_options(profile, install_id))
}

pub fn popup_closed(profile: Id, install_id: &str, page: u64) {
    carry_out(with(|rt| {
        let shown = [PageKind::Popup, PageKind::Options, PageKind::SidePanel]
            .into_iter()
            .find(|kind| rt.rt.page(profile, install_id, *kind).is_some_and(|p| p.0 == page));
        shown.map(|kind| rt.rt.page_closed(profile, install_id, kind)).unwrap_or_default()
    }));
}

/// Forgets the install's site answers.
pub fn forget_answers(profile: Id, install_id: &str) -> Result<(), String> {
    with(|rt| {
        let core = rt.core().ok_or("Extensions are not running.")?;
        let forgot = rt.rt.forget_answers(&core.disk, profile, install_id).map_err(|e| e.to_string());
        rt.push_rules(profile);
        forgot
    })
}

/// The servers the install's own pages may reach, for Settings, and whether every server may be offered.
pub fn server_grants(profile: Id, install_id: &str) -> Option<(Vec<String>, bool)> {
    with(|rt| rt.rt.server_grants(profile, install_id, &rt.core()?.disk))
}

/// Grants or removes a server for the install's own pages; its open pages get the change at once.
pub fn set_server(profile: Id, install_id: &str, server: &str, grant: bool) -> Result<(), String> {
    let effects = with(|rt| {
        let core = rt.core().ok_or("Extensions are not running.")?;
        rt.rt.set_server(profile, install_id, server, grant, &core.disk)
    })?;
    carry_out(effects);
    Ok(())
}

/// The profile's Shield level or a site's level changed: its installs' rules are worked out
/// again, at a Lockdown profile its extension pages close, and the others get the servers they
/// may reach now.
pub fn levels_changed(profile: Id) {
    carry_out(with(|rt| {
        rt.push_rules(profile);
        let Some(core) = rt.core() else { return Vec::new() };
        let policy = policy(&core, profile);
        if policy.level == ShieldLevel::Lockdown {
            note(rt, Note::Lockdown(profile));
        }
        rt.rt.level_changed(profile, &policy)
    }));
    with(|rt| rt.refresh_servers(profile, None));
}

pub fn asking(profile: Id, install_id: &str) -> Option<Asking> {
    with(|rt| {
        let l = rt.rt.loaded(profile, install_id)?;
        Some(Asking { name: browser_core::theme_fetch::shown(&l.package.name), badge: browser_core::extensions::badge(&l.row.source) })
    })
}

pub fn answer(profile: Id, install_id: &str, host: &str, allow: bool, remember: bool, tab: u64) -> bool {
    let answer = Answer { profile, install_id: install_id.to_owned(), host: host.to_owned(), allow, remember, tab: Some(tab) };
    with(|rt| {
        if let Some(core) = rt.core() {
            rt.rt.answer(&answer, &core.disk, Instant::now());
            rt.push_rules(profile);
        }
    });
    allow
}

#[cfg(test)]
pub mod tests;
