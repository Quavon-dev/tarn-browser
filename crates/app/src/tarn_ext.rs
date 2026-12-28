// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn extensions in the desktop shell (`browser_core::tarn_ext`): checked installs go into the
//! profile's views, the site prompt is raised where the gate asks, and the runtime's effects are
//! carried out. Every decision is the core's; this module only renders and forwards.

#[cfg(target_os = "macos")]
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::tarn_ext::grants::Answer;
use browser_core::tarn_ext::load_hold::{self, LoadHolds};
use browser_core::tarn_ext::router::{From, Sender, TabInfo, Target};
use browser_core::tarn_ext::runtime::{self, Action, Call, CookieOp, Effect, Policy, Reason, Runtime};
use browser_core::tarn_ext::{self as core_ext, LoadError, Package};
use engine::tarn_ext::{ExtensionMenu, ExtensionView, FrameId, FrameNav, Gate, MenuContext, PageKind, PageSpec, ScriptRun, World};
use engine::{Event, ExtensionPage, Host, Prompt};
use futures::channel::mpsc::UnboundedSender;
use gpui::{
    App, AsyncApp, ClickEvent, Image, ImageFormat, InteractiveElement, IntoElement, ParentElement, Rgba, StatefulInteractiveElement, Styled, div, img,
    prelude::FluentBuilder, px,
};
use shield::ShieldLevel;
use store::{Id, InstalledExtension};
use ui::controls::{icon_button, tooltip};
use ui::icon::Icon;
use ui::theme::{TEXT_TINY, Theme};
use url::Url;

use crate::browser::{Browser, TabKey};
use crate::prefs::Pref;
use crate::shared::AppCore;

pub(crate) const TICK: Duration = Duration::from_secs(5);
/// How often an idle runtime is looked at again: the first tick after the first extension loads may
/// come this late, within the 30 s Chrome allows an alarm.
const IDLE_TICK: Duration = Duration::from_secs(30);
const OPTIONS_INSET: f64 = 16.;
const OPTIONS_TOP: f64 = 48.;
const OPTIONS_NEEDS_WINDOW: &str = "Open a window of this profile to see the extension's options.";
const PANEL_NEEDS_WINDOW: &str = "Open a window of this profile to see the extension's side panel.";
#[cfg(target_os = "macos")]
const GROUP: &str = "tarn-ext";

gpui::actions!(tarn, [CloseSidePanel]);

/// What reaches the shell from the engine and the UI, handled outside any window's update.
pub(crate) enum Msg {
    Tab { profile: Id, tab: u64, world: World, frame: FrameId, origin: Option<Url>, json: String },
    ScriptDone { profile: Id, world: World, request: u64, results: Vec<(FrameId, Option<String>)> },
    Page { profile: Id, install: String, kind: PageKind, event: Event },
    PageClosed { profile: Id, install: String, kind: PageKind },
    Answered(Answer),
    Clicked { profile: Id, install: String, tab: Option<u64>, host: Host, x: f64, y: f64 },
    Options { profile: Id, install: String },
    Command { profile: Id, install: String, name: String, tab: Option<u64> },
    Menu { profile: Id, install: String, id: String, ctx: Box<MenuContext>, tab: u64 },
    TabsChanged(Id),
    TabClosed(u64),
    Held(Id, u64),
    CookiesRead { profile: Id, request: u64, jar: Vec<engine::cookies::Cookie> },
    CookieWritten { profile: Id, request: u64, result: Result<(), String> },
    Notification { profile: Id, install: String, id: String, clicked: bool },
    DownloadStarted { profile: Id, request: u64, result: Result<u64, String> },
    DownloadChanged { profile: Id, download: u64, state: &'static str, filename: Option<String> },
    AuthDone { profile: Id, request: u64, redirect: Option<Url> },
}

type Effects = Vec<Effect<ExtensionPage>>;

const POPUP_RECLICK: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(crate) struct Tarn {
    rt: Runtime<ExtensionPage, Arc<Image>>,
    /// Hosts the gate asked about, by tab, raised once the tab's page commits.
    asks: HashMap<u64, Vec<(Id, String, String)>>,
    sender: Option<UnboundedSender<Msg>>,
    /// The worlds each profile's views were given.
    worlds: HashMap<Id, HashSet<World>>,
    /// Profiles whose rule lists Chromium's request filter holds.
    chromium_rules: HashSet<Id>,
    /// Profiles whose tab loads wait for their installs' rules.
    holds: LoadHolds<Id>,
    /// The commands whose shortcuts are bound now.
    bound: Vec<(String, String, String)>,
    /// The popup closed last and when: the mouse-down that closes it must not reopen it on the same click.
    closed_popup: Option<(Id, String, Instant)>,
}

impl Tarn {
    pub(crate) fn set_sender(&mut self, sender: UnboundedSender<Msg>) {
        self.sender = Some(sender);
    }

    pub(crate) fn send(&self, msg: Msg) {
        if let Some(sender) = &self.sender {
            sender.unbounded_send(msg).ok();
        }
    }

    pub(crate) fn has_options(&self, profile: Id, install: &str) -> bool {
        self.rt.has_options(profile, install)
    }

    /// Every running install's commands: install id, extension name and command.
    pub(crate) fn commands(&self) -> Vec<(String, String, core_ext::manifest::Command)> {
        self.rt.profiles().into_iter().flat_map(|p| self.rt.commands(p)).collect()
    }

    pub(crate) fn commands_of(&self, profile: Id) -> Vec<(String, String, core_ext::manifest::Command)> {
        self.rt.commands(profile)
    }

    pub(crate) fn server_grants(&self, profile: Id, install: &str, store: &store::Store) -> Option<(Vec<String>, bool)> {
        self.rt.server_grants(profile, install, store)
    }

    pub(crate) fn loaded(&self, profile: Id, install: &str) -> Option<(String, String)> {
        let l = self.rt.loaded(profile, install)?;
        Some((l.package.name.clone(), l.package.manifest.version.clone()))
    }
}

pub(crate) fn ui_locales() -> Vec<String> {
    #[cfg(any(target_os = "macos", windows))]
    return engine::translation::preferred_languages();
    #[cfg(not(any(target_os = "macos", windows)))]
    Vec::new()
}

fn seed(core: &AppCore, profile: Id) -> Option<String> {
    core.disk.profile(profile).ok().map(|p| p.data_store_uuid)
}

fn policy(core: &AppCore, profile: Id) -> Policy {
    core.extension_policy(profile, core.pref(Pref::ExtensionsEverySite))
}

/// The engine's gate for a view of tab `tab` at `view_level`: the core decides, and a host the
/// extension wants but was not asked about yet is kept for the prompt after the page commits.
fn gate(core: &Rc<AppCore>, profile: Id, tab: u64, view_level: ShieldLevel) -> Gate {
    let weak = Rc::downgrade(core);
    Rc::new(move |world: &World, frame: &FrameNav| {
        let Some(core) = weak.upgrade() else { return Vec::new() };
        let policy = policy(&core, profile);
        let Ok(mut tarn) = core.tarn.try_borrow_mut() else { return Vec::new() };
        let decision = tarn.rt.gate(profile, world, frame, &policy, view_level, Instant::now());
        if let Some(host) = decision.ask {
            tarn.asks.entry(tab).or_default().push((profile, world.install_id().to_owned(), host));
        }
        decision.run
    })
}

/// What the profile's installs add to a page's context menu, asked as it opens; nothing in a view
/// at Lockdown.
fn menu(core: &Rc<AppCore>, profile: Id, view_level: ShieldLevel) -> ExtensionMenu {
    let weak = Rc::downgrade(core);
    Rc::new(move |ctx: &MenuContext| {
        let Some(core) = weak.upgrade().filter(|_| view_level != ShieldLevel::Lockdown) else { return Vec::new() };
        let policy = policy(&core, profile);
        let Ok(tarn) = core.tarn.try_borrow() else { return Vec::new() };
        tarn.rt.menu(profile, ctx, &Call { tabs: &[], store: None, policy: &policy, now: Instant::now() })
    })
}

/// Gives a tab's new view the gate, the context menu and the profile's extensions; never in a
/// private space.
pub(crate) fn attach(core: &Rc<AppCore>, key: TabKey, profile: Id, view: &dyn ExtensionView, view_level: ShieldLevel) {
    if key.private {
        return;
    }
    view.set_extension_gate(gate(core, profile, key.id as u64, view_level));
    view.set_extension_menu(menu(core, profile, view_level));
    let scripts = core.tarn.borrow().rt.scripts(profile);
    for scripts in scripts {
        view.add_extension_scripts(scripts);
    }
}

/// Loads a Tarn install whose tree hash matched its row, off the main thread, hashing it again
/// as it reads it: a change turns it off and drops its site permissions.
pub(crate) fn load(profile: Id, row: InstalledExtension, cx: &mut App) {
    let core = crate::shared::core(cx);
    let Some(seed) = seed(&core, profile) else { return };
    let (dir, expected, install) = (row.path.clone(), row.sha256.clone(), row.install_id.clone());
    let work =
        cx.background_executor().spawn(async move { core_ext::load(Path::new(&dir), Some(expected.as_str()), &install, &seed, &ui_locales()).map(Box::new) });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = work.await;
        cx.update(|cx| {
            let core = crate::shared::core(cx);
            match result {
                Ok(package) => {
                    add(&core, row.clone(), *package, Reason::Load, cx);
                    core.extensions.borrow_mut().mark_verified(&row.path);
                }
                Err(LoadError::Changed) => {
                    crate::extensions::turn_off_row(&core, profile, &row, "changed on disk and was turned off; its site permissions were removed.")
                }
                Err(LoadError::Refused(why)) => crate::extensions::turn_off_row(
                    &core,
                    profile,
                    &row,
                    &format!("could not be loaded and was turned off ({})", crate::extensions::shown(&why)),
                ),
            }
            crate::extensions::refresh(profile, cx);
        })
        .ok();
    })
    .detach();
}

/// Runs a confirmed or checked package in its profile.
pub(crate) fn add(core: &Rc<AppCore>, row: InstalledExtension, package: Package, reason: Reason, cx: &mut App) {
    let stored = core.disk.extension_hosts(row.profile_id, &row.install_id).unwrap_or_default();
    let icon = package.icon_png(32).map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png)));
    let policy = policy(core, row.profile_id);
    let call = Call { tabs: &[], store: Some(&core.disk), policy: &policy, now: Instant::now() };
    let effects = core.tarn.borrow_mut().rt.insert(row, package, stored, icon, reason, &call);
    let core = core.clone();
    cx.defer(move |cx| {
        run(&core, effects, cx);
        rebind_commands(&core, cx);
    });
}

/// Binds the running installs' command shortcuts again when they changed.
fn rebind_commands(core: &Rc<AppCore>, cx: &mut App) {
    let now: Vec<(String, String, String)> =
        core.tarn.borrow().commands().into_iter().map(|(id, _, c)| (id, format!("{:?}", c.shortcut(core_ext::manifest::platform())), c.name)).collect();
    let changed = core.tarn.borrow().bound != now;
    if changed {
        core.tarn.borrow_mut().bound = now;
        crate::shortcuts::rebind(cx);
    }
}

/// The key bindings of the running installs' commands, in GPUI's notation.
pub(crate) fn command_bindings(cx: &App) -> Vec<gpui::KeyBinding> {
    let Some(core) = crate::shared::try_core(cx) else { return Vec::new() };
    let platform = core_ext::manifest::platform();
    let commands = core.tarn.borrow().commands();
    commands
        .into_iter()
        .filter_map(|(install_id, _, c)| {
            let s = c.shortcut(platform)?;
            let primary = if platform == core_ext::manifest::Platform::Mac { "cmd" } else { "ctrl" };
            let key = match s.key.as_str() {
                "comma" => ",",
                "period" => ".",
                k => k,
            };
            let mods = [(s.control, "ctrl"), (s.alt, "alt"), (s.shift, "shift"), (s.primary, primary)];
            let keys = mods.iter().filter(|(on, _)| *on).map(|(_, m)| format!("{m}-")).collect::<String>() + key;
            Some(gpui::KeyBinding::new(&keys, crate::menubar::ExtensionCommand { install_id, name: c.name }, Some("Browser")))
        })
        .collect()
}

/// Brings the profile's views, pages and rules in line with its rows: an install turned off or
/// removed stops, its session answers and pages go.
pub(crate) fn reconcile(profile: Id, cx: &mut App) {
    let core = crate::shared::core(cx);
    let rows = core.disk.extensions(profile).unwrap_or_default();
    let effects = {
        let mut tarn = core.tarn.borrow_mut();
        if !tarn.rt.has_profile(profile) {
            drop(tarn);
            return release_if_ready(&core, profile);
        }
        tarn.rt.retain(profile, &rows, &core.disk)
    };
    run(&core, effects, cx);
    sync_views(&core, profile, cx);
    apply_rules(&core, profile);
    rebind_commands(&core, cx);
}

/// Stops the installs of a profile that is emptied or deleted and closes their pages;
/// `extensions::verify` reads them again where the profile goes on.
pub(crate) fn stop_all(core: &Rc<AppCore>, profile: Id, cx: &mut App) {
    let (effects, paths) = core.tarn.borrow_mut().rt.stop_all(profile, &core.disk);
    core.extensions.borrow_mut().unverify(&paths);
    let core = core.clone();
    cx.defer(move |cx| {
        run(&core, effects, cx);
        sync_views(&core, profile, cx);
        rebind_commands(&core, cx);
    });
}

/// Every view of the profile in every window gets the running installs' scripts and loses the others.
fn sync_views(core: &Rc<AppCore>, profile: Id, cx: &mut App) {
    let (scripts, dropped) = {
        let mut tarn = core.tarn.borrow_mut();
        let scripts = tarn.rt.scripts(profile);
        let now: HashSet<World> = scripts.iter().map(|s| s.world.clone()).collect();
        let before = tarn.worlds.insert(profile, now.clone()).unwrap_or_default();
        (scripts, before.difference(&now).cloned().collect::<Vec<World>>())
    };
    crate::shared::each(cx, |b, _, _| {
        for view in b.profile_views(profile) {
            for world in &dropped {
                view.remove_extension_scripts(world);
            }
            for s in &scripts {
                view.add_extension_scripts(s.clone());
            }
        }
    });
}

/// The installs' network rules for the hosts they hold grants for now: a content rule list per
/// install in WebKit, the same lists evaluated per request in Chromium. Their own pages get the
/// servers they may reach under the sites' levels now.
pub(crate) fn apply_rules(core: &Rc<AppCore>, profile: Id) {
    attach_rules(core, profile);
    release_if_ready(core, profile);
    refresh_servers(core, profile, None);
}

fn attach_rules(core: &Rc<AppCore>, profile: Id) {
    if !core.profiles.borrow().contains_key(&(false, profile)) {
        return;
    }
    let policy = policy(core, profile);
    let (lists, before) = {
        let mut tarn = core.tarn.borrow_mut();
        if !tarn.rt.has_profile(profile) {
            return;
        }
        let tarn = &mut *tarn;
        tarn.holds.loaded(&profile, |id| tarn.rt.loaded(profile, id).is_some());
        let before = tarn.rt.update_rules(profile, &policy, Instant::now());
        if before.is_some() {
            tarn.chromium_rules.remove(&profile);
        }
        let lists = tarn.rt.rules(profile).cloned().unwrap_or_default();
        let before = before.unwrap_or_else(|| lists.clone());
        (lists, before)
    };
    #[cfg(any(windows, feature = "chromium"))]
    let all: Vec<String> = lists.values().cloned().collect();
    #[cfg(windows)]
    if !chromium_applied(core, profile)
        && let Some(rt) = core.profiles.borrow().get(&(false, profile))
    {
        rt.stores().for_each(|data| data.set_extension_rules(&all));
    }
    #[cfg(feature = "chromium")]
    if core.chromium_profile.get() == Some(profile) && !chromium_applied(core, profile) {
        engine::chromium::set_extension_rules(&all);
    }
    #[cfg(target_os = "macos")]
    webkit_rules(core, profile, &lists, &before);
    #[cfg(not(target_os = "macos"))]
    drop((lists, before));
}

/// Marks the profile's lists as given to Chromium; true when they already were.
#[cfg(any(windows, feature = "chromium"))]
fn chromium_applied(core: &AppCore, profile: Id) -> bool {
    !core.tarn.borrow_mut().chromium_rules.insert(profile)
}

/// A profile's data store opened (or opened again): it gets every rule list afresh. While its
/// installs on Tarn's runtime load and their rule lists attach, at most `load_hold::LIMIT`, its tabs'
/// loads wait, so their first pages are not loaded without the installs' network rules.
pub(crate) fn opened(core: &Rc<AppCore>, profile: Id) {
    let rows = core.disk.extensions(profile).unwrap_or_default();
    let installs = load_hold::held_installs(rows, runtime::row_dir, cfg!(target_os = "macos"), policy(core, profile).level);
    {
        let mut tarn = core.tarn.borrow_mut();
        tarn.rt.reset_rules(profile);
        tarn.chromium_rules.remove(&profile);
        let profiles = core.profiles.borrow();
        let rt = profiles.get(&(false, profile));
        let hold = tarn.holds.open(profile, if rt.is_some() { installs } else { HashSet::new() });
        if let (Some(rt), Some(hold)) = (rt, hold) {
            rt.stores().for_each(engine::DataStore::hold_loads);
            tarn.send(Msg::Held(profile, hold));
        }
    }
    apply_rules(core, profile);
}

/// Lets the profile's held loads go once its installs loaded (or went) and their lists attached.
fn release_if_ready(core: &Rc<AppCore>, profile: Id) {
    let enabled = std::cell::LazyCell::new(|| {
        core.disk.extensions(profile).unwrap_or_default().into_iter().filter(|r| r.enabled).map(|r| r.install_id).collect::<HashSet<_>>()
    });
    if core.tarn.borrow_mut().holds.ready(&profile, |id| enabled.contains(id)) {
        release(core, profile);
    }
}

fn release(core: &AppCore, profile: Id) {
    if let Some(rt) = core.profiles.borrow().get(&(false, profile)) {
        rt.stores().for_each(engine::DataStore::release_loads);
    }
}

/// The profile whose choices Chromium reads changed (macOS): its lists go to Chromium.
#[cfg(feature = "chromium")]
pub(crate) fn chromium_owner_changed(core: &Rc<AppCore>, profile: Id) {
    #[cfg(target_os = "macos")]
    if let Some(rt) = core.profiles.borrow().get(&(false, profile)) {
        engine::chromium::set_cert_exceptions(rt.data().cert_exceptions());
    }
    core.tarn.borrow_mut().chromium_rules.remove(&profile);
    apply_rules(core, profile);
}

#[cfg(target_os = "macos")]
fn webkit_rules(core: &Rc<AppCore>, profile: Id, lists: &BTreeMap<String, String>, before: &BTreeMap<String, String>) {
    use engine::FilterLists;
    for id in before.keys().filter(|id| !lists.contains_key(*id)) {
        let group = format!("{GROUP}.{id}");
        if let Some(rt) = core.profiles.borrow().get(&(false, profile)) {
            rt.stores().for_each(|data| data.set_extension_rule_lists(&group, None));
        }
        FilterLists::remove(&group);
    }
    for (id, json) in lists.iter().filter(|(id, json)| before.get(*id) != Some(*json)) {
        let group = format!("{GROUP}.{id}");
        let key = shield::groups::hex(shield::lists::fingerprint(&[json]));
        let (weak, id, expected) = (Rc::downgrade(core), id.clone(), json.clone());
        let hold = core.tarn.borrow_mut().holds.compiling(&profile);
        FilterLists::compile(&group.clone(), &key, vec![json.clone()], move |result| {
            let Some(core) = weak.upgrade() else { return };
            let current = core.tarn.borrow().rt.rules(profile).and_then(|r| r.get(&id).cloned()) == Some(expected);
            match result {
                Ok(lists) if current => {
                    if let Some(rt) = core.profiles.borrow().get(&(false, profile)) {
                        rt.stores().for_each(|data| data.set_extension_rule_lists(&group, Some(&lists)));
                    }
                }
                Ok(_) => {}
                Err(e) => eprintln!("tarn: an extension's rules failed to compile: {e}"),
            }
            core.tarn.borrow_mut().holds.compiled(&profile, hold);
            release_if_ready(&core, profile);
        });
    }
}

/// What the router needs to know now: the profile's tabs.
fn tab_infos(core: &AppCore, profile: Id, cx: &mut App) -> Vec<TabInfo> {
    let (mut active, mut current, mut shown, mut loading) = (HashSet::new(), HashSet::new(), HashSet::new(), HashSet::new());
    crate::shared::each(cx, |b, window, _| {
        if let Some(key) = b.model.active.filter(|k| !k.private && b.profile_of(*k) == Some(profile)) {
            active.insert(key.id);
        }
        if b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile) {
            shown.extend(b.model.tabs.iter().map(|t| t.id));
            loading.extend(b.model.tabs.iter().filter(|t| b.loading(TabKey { private: false, id: t.id })).map(|t| t.id));
            if crate::shared::window_in_use(window) {
                current.extend(b.model.tabs.iter().map(|t| t.id));
            }
        }
    });
    let mut tabs = TabInfo::listed(&core.disk, profile);
    for t in &mut tabs {
        let id = t.id as Id;
        (t.active, t.current_window, t.shown, t.loading) = (active.contains(&id), current.contains(&id), shown.contains(&id), loading.contains(&id));
    }
    tabs
}

/// The installs' pages hear the profile's tab changes since the last call.
fn sync_tabs(core: &Rc<AppCore>, profile: Id, cx: &mut App) {
    if !core.tarn.borrow_mut().rt.wants_tab_events(profile) {
        return;
    }
    let tabs = tab_infos(core, profile, cx);
    let policy = policy(core, profile);
    let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
    let effects = core.tarn.borrow_mut().rt.tabs_changed(profile, &call);
    run(core, effects, cx);
}

fn handle(core: &Rc<AppCore>, profile: Id, sender: Sender, json: &str, cx: &mut App) {
    let tabs = tab_infos(core, profile, cx);
    let policy = policy(core, profile);
    let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
    let effects = core.tarn.borrow_mut().rt.handle(profile, &sender, json, &call);
    run(core, effects, cx);
}

pub(crate) fn on_msg(msg: Msg, cx: &mut App) {
    let core = crate::shared::core(cx);
    match msg {
        Msg::Tab { profile, tab, world, frame, origin, json } => {
            handle(&core, profile, Sender { install_id: world.install_id().to_owned(), from: From::Tab { tab, frame }, origin }, &json, cx)
        }
        Msg::ScriptDone { profile, world, request, results } => {
            let effects = core.tarn.borrow_mut().rt.script_done(profile, &world, request, results, Instant::now());
            run(&core, effects, cx);
        }
        Msg::Page { profile, install, kind, event: Event::Closed } | Msg::PageClosed { profile, install, kind } => {
            if kind == PageKind::Popup {
                core.tarn.borrow_mut().closed_popup = Some((profile, install.clone(), Instant::now()));
            }
            let effects = core.tarn.borrow_mut().rt.page_closed(profile, &install, kind);
            run(&core, effects, cx);
        }
        Msg::Page { profile, install, kind, event } => match event {
            Event::ExtensionMessage { json, .. } => handle(&core, profile, Sender { install_id: install, from: From::Page(kind), origin: None }, &json, cx),
            Event::OpenTab { url, .. } => {
                if let Some(seed) = seed(&core, profile) {
                    crate::extensions::open_tab(&seed, &url, true, cx);
                }
            }
            _ => {}
        },
        Msg::Answered(answer) => answered(&core, answer, cx),
        Msg::Clicked { profile, install, tab, host, x, y } => clicked(&core, profile, &install, tab, (&host, x, y), cx),
        Msg::Options { profile, install } => open_options(&core, profile, &install, PageKind::Options, true, cx),
        Msg::CookiesRead { profile, request, jar } => {
            let tabs = tab_infos(&core, profile, cx);
            let policy = policy(&core, profile);
            let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
            let effects = core.tarn.borrow_mut().rt.cookies_read(profile, request, &jar, &call);
            run(&core, effects, cx);
        }
        Msg::CookieWritten { profile, request, result } => {
            let effects = core.tarn.borrow_mut().rt.cookie_written(profile, request, result);
            run(&core, effects, cx);
        }
        Msg::DownloadStarted { profile, request, result } => {
            let effects = core.tarn.borrow_mut().rt.download_started(profile, request, result);
            run(&core, effects, cx);
        }
        Msg::DownloadChanged { profile, download, state, filename } => {
            let effects = core.tarn.borrow_mut().rt.download_changed(profile, download, state, filename.as_deref());
            run(&core, effects, cx);
        }
        Msg::AuthDone { profile, request, redirect } => {
            let effects = core.tarn.borrow_mut().rt.auth_flow_done(profile, request, redirect.as_ref());
            run(&core, effects, cx);
        }
        Msg::Notification { profile, install, id, clicked } => {
            let tabs = tab_infos(&core, profile, cx);
            let policy = policy(&core, profile);
            let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
            let effects = core.tarn.borrow_mut().rt.notification_event(profile, &install, &id, clicked, &call);
            run(&core, effects, cx);
        }
        Msg::Command { profile, install, name, tab } => {
            let tabs = tab_infos(&core, profile, cx);
            let info = tab.and_then(|t| tabs.iter().find(|i| i.id == t)).cloned();
            let policy = policy(&core, profile);
            let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
            let effects = core.tarn.borrow_mut().rt.command(profile, &install, &name, info.as_ref(), &call);
            run(&core, effects, cx);
        }
        Msg::Menu { profile, install, id, ctx, tab } => {
            let tabs = tab_infos(&core, profile, cx);
            let Some(info) = tabs.iter().find(|i| i.id == tab).cloned() else { return };
            let policy = policy(&core, profile);
            let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
            let effects = core.tarn.borrow_mut().rt.menu_clicked(profile, &install, &id, &ctx, &info, &call);
            run(&core, effects, cx);
        }
        Msg::TabsChanged(profile) => sync_tabs(&core, profile, cx),
        Msg::Held(profile, hold) => cx
            .spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(load_hold::LIMIT).await;
                cx.update(|cx| {
                    let core = crate::shared::core(cx);
                    if core.tarn.borrow_mut().holds.expire(&profile, hold) {
                        release(&core, profile);
                    }
                })
                .ok();
            })
            .detach(),
        Msg::TabClosed(tab) => {
            let (effects, profiles) = {
                let mut tarn = core.tarn.borrow_mut();
                for (profile, install, host) in tarn.asks.remove(&tab).unwrap_or_default() {
                    tarn.rt.prompt_dropped(profile, &install, &host);
                }
                (tarn.rt.tab_gone(tab, true), tarn.rt.profiles())
            };
            run(&core, effects, cx);
            for profile in profiles {
                apply_rules(&core, profile);
                sync_tabs(&core, profile, cx);
            }
        }
    }
}

/// The profile's or a site's Shield level changed: at Lockdown the profile's extension pages and
/// sign-in window close, at any level the pages that lose a server they could reach.
pub(crate) fn level_changed(core: &Rc<AppCore>, profile: Id, cx: &mut App) {
    let policy = policy(core, profile);
    if policy.level == ShieldLevel::Lockdown {
        crate::shared::each(cx, |b, _, cx| b.close_auth_of(profile, cx));
    }
    let effects = core.tarn.borrow_mut().rt.level_changed(profile, &policy, &core.disk);
    run(core, effects, cx);
    refresh_servers(core, profile, None);
}

/// Grants or removes a server for the install's own pages; its open pages get the change at once.
pub(crate) fn set_server(core: &Rc<AppCore>, profile: Id, install: &str, server: &str, grant: bool, cx: &mut App) -> Result<(), String> {
    let effects = core.tarn.borrow_mut().rt.set_server(profile, install, server, grant, &core.disk)?;
    run(core, effects, cx);
    Ok(())
}

/// Forgets the install's site answers, stored and of this session: it asks again on every site.
pub(crate) fn forget_answers(core: &Rc<AppCore>, profile: Id, install: &str) -> Result<(), store::Error> {
    core.tarn.borrow_mut().rt.forget_answers(&core.disk, profile, install)?;
    apply_rules(core, profile);
    Ok(())
}

fn answered(core: &Rc<AppCore>, answer: Answer, cx: &mut App) {
    core.tarn.borrow_mut().rt.answer(&answer, &core.disk, Instant::now());
    apply_rules(core, answer.profile);
    if answer.allow
        && let Some(tab) = answer.tab
    {
        crate::shared::each(cx, |b, _, _| {
            b.reload_view(TabKey { private: false, id: tab as Id }, false);
        });
    }
}

/// A click on the install's toolbar button at `x, y` of `host`: its popup opens, or closes when
/// it is open; without one the router tells the background page.
fn clicked(core: &Rc<AppCore>, profile: Id, install: &str, tab: Option<u64>, (host, x, y): (&Host, f64, f64), cx: &mut App) {
    let tabs = tab_infos(core, profile, cx);
    let Some(info) = tab.and_then(|t| tabs.iter().find(|i| i.id == t)).cloned() else { return };
    let open = core.tarn.borrow_mut().rt.take_page(profile, install, PageKind::Popup);
    if let Some(page) = open {
        page.close_popup();
        return;
    }
    let just_closed = core.tarn.borrow().closed_popup.as_ref().is_some_and(|(p, i, at)| *p == profile && i == install && at.elapsed() < POPUP_RECLICK);
    if just_closed {
        return;
    }
    let policy = policy(core, profile);
    let call = Call { tabs: &tabs, store: Some(&core.disk), policy: &policy, now: Instant::now() };
    let effects = core.tarn.borrow_mut().rt.clicked(profile, install, &info, &call);
    run(core, effects, cx);
    show_page(core, profile, install, PageKind::Popup, (host, x, y));
}

/// Opens the install's page of `kind` as a popover or overlay at `x, y` of `host`.
fn show_page(core: &Rc<AppCore>, profile: Id, install: &str, kind: PageKind, (host, x, y): (&Host, f64, f64)) {
    let url = core.tarn.borrow().rt.page_url(profile, install, kind, &policy(core, profile));
    if let Some(url) = url
        && let Some(page) = open_page(core, profile, install, kind, host)
    {
        page.load(&url);
        page.show_popup(host, x, y);
        let replaced = core.tarn.borrow_mut().rt.page_opened(profile, install, kind, page, Instant::now());
        drop(replaced);
    }
}

/// Opens the install's options page at the top right, or its side panel beside the sidebar, of a
/// window showing the profile's persistent space, and nowhere else; with `toggle` an open one closes.
fn open_options(core: &Rc<AppCore>, profile: Id, install: &str, kind: PageKind, toggle: bool, cx: &mut App) {
    if kind == PageKind::SidePanel {
        return open_side_panel(core, profile, install, cx);
    }
    if core.tarn.borrow().rt.page(profile, install, kind).is_some() {
        if toggle && let Some(page) = core.tarn.borrow_mut().rt.take_page(profile, install, kind) {
            page.close_popup();
        }
        return;
    }
    let mut anchor = None;
    crate::shared::each(cx, |b, window, _| {
        let shows = b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile);
        if anchor.is_none()
            && shows
            && let Some(host) = b.host.clone()
        {
            anchor = Some((host, f64::from(f32::from(window.viewport_size().width)) - OPTIONS_INSET, OPTIONS_TOP));
        }
    });
    match anchor {
        Some((host, x, y)) => show_page(core, profile, install, kind, (&host, x, y)),
        None => {
            core.extensions.borrow_mut().notices.push(OPTIONS_NEEDS_WINDOW.to_owned());
            cx.refresh_windows();
        }
    }
}

/// Docks the install's side panel beside the sidebar of a window showing the profile's persistent
/// space, in place of the panel that window showed. One shown already stays; one hidden in a window
/// showing another space closes and opens here.
fn open_side_panel(core: &Rc<AppCore>, profile: Id, install: &str, cx: &mut App) {
    let Some(url) = core.tarn.borrow().rt.page_url(profile, install, PageKind::SidePanel, &policy(core, profile)) else { return };
    let target = Some((profile, install.to_owned()));
    let shows = |b: &Browser| b.model.agent_profile.is_none() && b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile);
    let open = core.tarn.borrow().rt.page(profile, install, PageKind::SidePanel).is_some();
    let mut shown = false;
    crate::shared::each(cx, |b, _, _| {
        if b.side_panel == target {
            shown = open && shows(b);
            b.side_panel = b.side_panel.take().filter(|_| shown);
        }
    });
    if shown {
        return;
    }
    if open {
        let effects = core.tarn.borrow_mut().rt.page_closed(profile, install, PageKind::SidePanel);
        run(core, effects, cx);
    }
    crate::shared::each(cx, |b, _, cx| {
        let Some(host) = b.host.clone().filter(|_| shows(b) && !shown) else { return };
        let Some(page) = open_page(core, profile, install, PageKind::SidePanel, &host) else { return };
        page.load(&url);
        b.close_side_panel();
        drop(core.tarn.borrow_mut().rt.page_opened(profile, install, PageKind::SidePanel, page, Instant::now()));
        b.side_panel = target.clone();
        shown = true;
        cx.notify();
    });
    if !shown {
        core.extensions.borrow_mut().notices.push(PANEL_NEEDS_WINDOW.to_owned());
        cx.refresh_windows();
    }
}

#[derive(Clone)]
struct PanelResize;

impl gpui::Render for PanelResize {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The docked side panel of this window: a column beside the sidebar with the extension's name,
/// a close button and its page, which a drag on its right edge resizes. Hidden while the window
/// shows another profile or a private space, or a card covers the page.
pub(crate) fn side_panel(b: &mut Browser, window: &gpui::Window, cx: &mut gpui::Context<Browser>) -> Option<gpui::AnyElement> {
    let (profile, install) = b.side_panel.clone()?;
    let name = {
        let tarn = b.core.tarn.borrow();
        tarn.rt.page(profile, &install, PageKind::SidePanel).map(|_| tarn.loaded(profile, &install).map(|(name, _)| name).unwrap_or_default())
    };
    let Some(name) = name else {
        b.side_panel = None;
        return None;
    };
    if !b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile) {
        b.dock_side_panel(None);
        return None;
    }
    let width = browser_core::layout::side_panel_width(b.side_panel_width, f32::from(window.viewport_size().width));
    let margin = crate::sidebar::inset();
    let header = div()
        .h(px(crate::sidebar::HEADER_HEIGHT))
        .flex_none()
        .pl_4()
        .pr_1p5()
        .flex()
        .items_center()
        .child(div().flex_1().min_w_0().text_size(px(ui::theme::TEXT)).font_weight(gpui::FontWeight::SEMIBOLD).child(ui::text::bounded_title(&name)))
        .child(
            ui::controls::tab_stop(icon_button("side-panel-close", Icon::Close, true))
                .tooltip(crate::shortcuts::tip("Close Side Panel", &CloseSidePanel))
                .on_click(cx.listener(|b, _, _, cx| {
                    b.close_side_panel();
                    cx.notify();
                })),
        );
    let (core, host, covered) = (b.core.clone(), b.host.clone()?, b.card_open() || b.float.is_some());
    let page = gpui::canvas(
        move |bounds, _, _| {
            let frame = (
                f32::from(bounds.origin.x).into(),
                f32::from(bounds.origin.y).into(),
                f32::from(bounds.size.width).into(),
                f32::from(bounds.size.height).into(),
            );
            dock(&core, profile, &install, &host, (!covered).then_some(frame));
        },
        |_, _, _, _| {},
    );
    let resize = div()
        .id("side-panel-resize")
        .absolute()
        .top(px(Theme::radius_tile()))
        .bottom(px(Theme::radius_tile()))
        .right(px(-margin))
        .w(px(margin + 3.))
        .cursor_col_resize()
        .on_drag(PanelResize, |d, _, _, cx| gpui::AppContext::new(cx, |_| d.clone()))
        .on_drag_move(cx.listener(move |b, e: &gpui::DragMoveEvent<PanelResize>, w, cx| {
            let left = f32::from(e.bounds.origin.x) + 3. - width;
            b.side_panel_width = browser_core::layout::side_panel_width(f32::from(e.event.position.x) - left, f32::from(w.viewport_size().width));
            cx.notify();
        }));
    let column = div()
        .id("side-panel")
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(Theme::radius_tile()))
        .border_1()
        .border_color(Theme::sidebar_edge())
        .bg(crate::sidebar::background(b, false))
        .child(header)
        .child(page.flex_1().w_full());
    Some(div().flex_none().h_full().py(px(margin)).pr(px(margin)).child(div().relative().w(px(width)).h_full().child(column).child(resize)).into_any_element())
}

fn dock(core: &AppCore, profile: Id, install: &str, host: &Host, frame: Option<(f64, f64, f64, f64)>) {
    if let Ok(tarn) = core.tarn.try_borrow()
        && let Some(page) = tarn.rt.page(profile, install, PageKind::SidePanel)
    {
        page.dock(host, frame);
    }
}

/// The rules and CORS patterns of the install's own pages, from the servers the user granted them.
fn page_servers(core: &AppCore, profile: Id, install: &str, kind: PageKind) -> (Option<String>, Vec<String>) {
    let servers = core.tarn.borrow().rt.page_servers(profile, install, kind, &core.disk, &policy(core, profile));
    servers.map_or_else(Default::default, |s| (s.rules(), s.cors_patterns()))
}

/// Gives the profile's open extension pages, or only those of `install`, the servers they may reach now.
#[cfg(target_os = "macos")]
fn refresh_servers(core: &Rc<AppCore>, profile: Id, install: Option<&str>) {
    let level = policy(core, profile).level;
    let pages: Vec<(String, PageKind)> = core
        .tarn
        .borrow()
        .rt
        .pages()
        .filter(|(p, i, kind, _)| *p == profile && install.is_none_or(|x| x == *i) && core_ext::servers::reaches_servers(*kind))
        .map(|(_, i, kind, _)| (i.to_owned(), kind))
        .collect();
    let profiles = core.profiles.borrow();
    let Some(rt) = profiles.get(&(false, profile)) else { return };
    for (install, kind) in pages {
        let (rules, cors) = page_servers(core, profile, &install, kind);
        for (_, _, _, page) in core.tarn.borrow().rt.pages().filter(|(p, i, k, _)| *p == profile && *i == install && *k == kind) {
            page.set_servers(rt.data(), level, rules.clone(), &cors);
        }
    }
}

#[cfg(windows)]
fn refresh_servers(_: &Rc<AppCore>, _: Id, _: Option<&str>) {}

/// Asks in a window showing the profile's persistent space whether the install's pages may reach
/// `servers`; the call fails without one.
#[cfg(target_os = "macos")]
fn ask_servers(core: &Rc<AppCore>, profile: Id, request: u64, (name, servers): (&str, &[String]), cx: &mut App) {
    let (title, detail) = core_ext::servers::question(&crate::extensions::shown(name), servers);
    let mut asked = false;
    crate::shared::each(cx, |b, window, cx| {
        let shows = b.model.agent_profile.is_none() && b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile);
        if !shows || asked {
            return;
        }
        asked = true;
        let answers = [gpui::PromptButton::new("Allow"), gpui::PromptButton::cancel("Don\u{2019}t Allow")];
        let answer = window.prompt(gpui::PromptLevel::Warning, &title, Some(&detail), &answers, cx);
        cx.spawn(async move |_, cx| {
            let allow = answer.await == Ok(0);
            cx.update(|cx| {
                let core = crate::shared::core(cx);
                let effects = core.tarn.borrow_mut().rt.servers_answered(profile, request, allow, &core.disk, Instant::now());
                run(&core, effects, cx);
            })
            .ok();
        })
        .detach();
    });
    if !asked {
        let effects = core.tarn.borrow_mut().rt.request_failed(profile, request, "permissions.request: no window shows this profile.");
        run(core, effects, cx);
    }
}

#[cfg(windows)]
fn ask_servers(core: &Rc<AppCore>, profile: Id, request: u64, _: (&str, &[String]), cx: &mut App) {
    let effects = core.tarn.borrow_mut().rt.request_failed(profile, request, "permissions.request: this client cannot ask for servers yet.");
    run(core, effects, cx);
}

/// One of the install's own pages, with the profile's built-in rules or those of its servers.
fn open_page(core: &Rc<AppCore>, profile: Id, install: &str, kind: PageKind, host: &Host) -> Option<ExtensionPage> {
    let level = policy(core, profile).level;
    let (rules, cors) = page_servers(core, profile, install, kind);
    let (spec, sender) = {
        let tarn = core.tarn.borrow();
        let l = tarn.rt.loaded(profile, install)?;
        let inspectable = core.profiles.borrow().get(&(false, profile)).is_some_and(|rt| rt.profile.is_dev);
        let spec = PageSpec {
            world: l.package.world.clone(),
            origin: l.package.origin_id.clone(),
            bootstrap: l.package.bootstrap(true),
            resources: tarn.rt.resolver(profile)?.handler(),
            inspectable,
            rules,
            cors,
        };
        (spec, tarn.sender.clone()?)
    };
    let (events, closing, id) = (sender.clone(), sender, install.to_owned());
    let sink: Rc<dyn Fn(Event)> = Rc::new(move |event| drop(events.unbounded_send(Msg::Page { profile, install: id.clone(), kind, event })));
    let id = install.to_owned();
    let closed: Rc<dyn Fn()> = Rc::new(move || drop(closing.unbounded_send(Msg::PageClosed { profile, install: id.clone(), kind })));
    let profiles = core.profiles.borrow();
    let rt = profiles.get(&(false, profile))?;
    ExtensionPage::new(host, rt.data(), level, spec, sink, closed)
}

/// Opens the install's background or offscreen page, which no window shows.
fn start_hidden(core: &Rc<AppCore>, profile: Id, install: &str, kind: PageKind, cx: &mut App) {
    let Some(host) = any_host(cx) else { return };
    let url = core.tarn.borrow().rt.page_url(profile, install, kind, &policy(core, profile));
    let Some(url) = url else { return };
    if let Some(page) = open_page(core, profile, install, kind, &host) {
        page.load(&url);
        let replaced = core.tarn.borrow_mut().rt.page_opened(profile, install, kind, page, Instant::now());
        drop(replaced);
    }
}

/// Carries out the runtime's effects.
fn run(core: &Rc<AppCore>, effects: Effects, cx: &mut App) {
    for effect in effects {
        match effect {
            Effect::Post { profile, install_id, target, json } => post(core, profile, &install_id, target, &json, cx),
            Effect::StartBackground { profile, install_id } => start_hidden(core, profile, &install_id, PageKind::Background, cx),
            Effect::StartOffscreen { profile, install_id } => start_hidden(core, profile, &install_id, PageKind::Offscreen, cx),
            Effect::Close(page) => drop(page),
            Effect::OpenTab { profile, url, active } => {
                if let Some(seed) = seed(core, profile) {
                    crate::extensions::open_tab(&seed, &url, active, cx);
                }
            }
            Effect::UpdateTab { tab, url, active, .. } => in_tab_window(cx, tab, |b, key, window, cx| {
                if let Some(url) = url {
                    b.link_tab(key, &url, window, cx);
                }
                if active {
                    b.activate(key, window, cx);
                }
            }),
            Effect::OpenOptions { profile, install_id } => open_options(core, profile, &install_id, PageKind::Options, false, cx),
            Effect::OpenSidePanel { profile, install_id } => open_options(core, profile, &install_id, PageKind::SidePanel, false, cx),
            Effect::CloseTab { tab, .. } => in_tab_window(cx, tab, |b, key, window, cx| b.close_tab(key, window, cx)),
            Effect::ReloadTab { tab, .. } => in_tab_window(cx, tab, |b, key, window, cx| b.reload_as_link(key, window, cx)),
            Effect::ActionChanged(_) => cx.refresh_windows(),
            Effect::ScriptsChanged(profile) => sync_views(core, profile, cx),
            Effect::RulesChanged(profile) => cx
                .spawn(async move |cx: &mut AsyncApp| {
                    cx.background_executor().timer(runtime::RULES_DELAY).await;
                    cx.update(|cx| {
                        let core = crate::shared::core(cx);
                        apply_rules(&core, profile);
                        let replies = core.tarn.borrow_mut().rt.rules_applied(profile);
                        run(&core, replies, cx);
                    })
                    .ok();
                })
                .detach(),
            Effect::Notify { profile, install_id, id, source, title, message } => {
                let action = crate::toast::Action::Notification(Box::new((profile, install_id, id)));
                notify(profile, &format!("{source}: {title} \u{2014} {message}"), action, cx)
            }
            Effect::Unnotify { profile, install_id, id } => {
                let action = crate::toast::Action::Notification(Box::new((profile, install_id, id)));
                crate::shared::each(cx, |b, _, cx| b.withdraw_toast(&action, cx));
            }
            Effect::Cookies { profile, request, op } => {
                let effects = cookies(core, profile, request, op);
                run(core, effects, cx);
            }
            Effect::Download { profile, request, url, filename } => {
                let effects = download(core, profile, request, (&url, filename.as_deref()), cx);
                run(core, effects, cx);
            }
            Effect::AuthFlow { profile, request, url, redirect } => auth_flow(core, profile, request, (url, redirect), cx),
            Effect::EndAuthFlow { profile, request } => crate::shared::each(cx, |b, _, cx| b.end_auth(profile, request, cx)),
            Effect::AskServers { profile, request, name, servers, .. } => ask_servers(core, profile, request, (&name, &servers), cx),
            Effect::EndAskServers { .. } => {}
            Effect::ServersChanged { profile, install_id } => refresh_servers(core, profile, Some(&install_id)),
            Effect::RunScript { profile, install_id, tab, run: script, request } => run_script(core, profile, &install_id, tab, &script, request, cx),
        }
    }
}

/// Opens the sign-in window from a window showing the profile's persistent space, one at a time;
/// the call fails without one.
fn auth_flow(core: &Rc<AppCore>, profile: Id, request: u64, flow: (Url, String), cx: &mut App) {
    let (mut busy, mut opened) = (false, false);
    crate::shared::each(cx, |b, _, _| busy |= b.auth.is_some());
    crate::shared::each(cx, |b, window, cx| {
        if !busy && !opened && b.model.agent_profile.is_none() && b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile) {
            opened = b.open_auth_window(profile, request, flow.clone(), window, cx);
        }
    });
    if !opened {
        let why = if busy { "another sign-in window is open." } else { "no window shows this profile." };
        let effects = core.tarn.borrow_mut().rt.request_failed(profile, request, &format!("identity.launchWebAuthFlow: {why}"));
        run(core, effects, cx);
    }
}

/// Downloads `url` for an extension through the view of a tab the profile's persistent space
/// shows in front, with that tab's download checks; the download manager answers with its id.
fn download(core: &AppCore, profile: Id, request: u64, (url, name): (&Url, Option<&str>), cx: &mut App) -> Effects {
    let sender = core.tarn.borrow().sender.clone();
    let mut handed = false;
    crate::shared::each(cx, |b, _, _| {
        let front = b.model.active.filter(|k| !k.private && !handed && b.profile_of(*k) == Some(profile));
        if let (Some(view), Some(sender)) = (front.and_then(|k| b.views.get(&k)), sender.clone()) {
            handed = true;
            view.download(url, name, move |result| drop(sender.unbounded_send(Msg::DownloadStarted { profile, request, result })));
        }
    });
    if handed {
        return Vec::new();
    }
    core.tarn.borrow_mut().rt.request_failed(profile, request, "downloads.download: no window shows a tab of this profile.")
}

/// An extension's notification, as a toast in a window showing the profile's persistent space.
fn notify(profile: Id, text: &str, action: crate::toast::Action, cx: &mut App) {
    let mut shown = false;
    crate::shared::each(cx, |b, _, cx| {
        if !shown && b.model.current_space().is_some_and(|s| !s.private && s.space.profile_id == profile) {
            shown = true;
            b.show_toast(text.to_owned(), Some(action.clone()), cx);
        }
    });
}

/// Carries out a `cookies` call on the profile's jar (on macOS WebKit's, which the cookie bridge
/// shares with its Chromium tabs; on Windows Chromium's); the answer comes back as a `Msg`.
fn cookies(core: &AppCore, profile: Id, request: u64, op: CookieOp) -> Effects {
    let sender = core.tarn.borrow().sender.clone();
    let profiles = core.profiles.borrow();
    let (Some(rt), Some(sender)) = (profiles.get(&(false, profile)), sender) else {
        drop(profiles);
        return core.tarn.borrow_mut().rt.request_failed(profile, request, "The profile is not open.");
    };
    match op {
        CookieOp::Read => rt.data().cookies(move |jar| drop(sender.unbounded_send(Msg::CookiesRead { profile, request, jar }))),
        CookieOp::Write(cookie) => rt.data().set_cookie(&cookie, move |ok| {
            let result = if ok { Ok(()) } else { Err("cookies.set: the cookie could not be stored.".to_owned()) };
            drop(sender.unbounded_send(Msg::CookieWritten { profile, request, result }));
        }),
        CookieOp::Delete(cookie) => {
            rt.data().delete_cookie(&cookie, move || drop(sender.unbounded_send(Msg::CookieWritten { profile, request, result: Ok(()) })))
        }
    }
    Vec::new()
}

/// Runs `f` in the window that holds the persistent tab `tab`'s live view, else in the first one
/// whose current space shows it; a private space never does.
fn in_tab_window(cx: &mut App, tab: u64, f: impl FnOnce(&mut Browser, TabKey, &mut gpui::Window, &mut gpui::Context<Browser>)) {
    let key = TabKey { private: false, id: tab as Id };
    let mut f = Some(f);
    for live in [true, false] {
        crate::shared::each(cx, |b, window, cx| {
            if b.model.tab(key).is_some()
                && (!live || b.views.contains_key(&key))
                && let Some(f) = f.take()
            {
                f(b, key, window, cx);
            }
        });
    }
}

/// Runs an install's script in the live view of the persistent tab `tab`; without one the call ends at once.
fn run_script(core: &Rc<AppCore>, profile: Id, install: &str, tab: u64, script: &ScriptRun, request: u64, cx: &mut App) {
    let Some(world) = World::for_install(install) else { return };
    let mut sent = false;
    crate::shared::each(cx, |b, _, _| {
        if let Some((_, view)) = b.profile_views_keyed(profile).into_iter().find(|(key, _)| !sent && key.id as u64 == tab) {
            view.run_extension_script(&world, script, request);
            sent = true;
        }
    });
    if !sent {
        let effects = core.tarn.borrow_mut().rt.script_done(profile, &world, request, Vec::new(), Instant::now());
        run(core, effects, cx);
    }
}

fn any_host(cx: &mut App) -> Option<Host> {
    let mut found = None;
    crate::shared::each(cx, |b, _, _| {
        if found.is_none() {
            found = b.host.clone();
        }
    });
    found
}

fn post(core: &AppCore, profile: Id, install: &str, target: Target, json: &str, cx: &mut App) {
    let Some(world) = World::for_install(install) else { return };
    if let Target::Page(kind) = target {
        if let Some(page) = core.tarn.borrow().rt.page(profile, install, kind) {
            page.post(json);
        }
        return;
    }
    crate::shared::each(cx, |b, _, _| {
        for (key, view) in b.profile_views_keyed(profile) {
            match target {
                Target::Frame { tab, frame } if key.id as u64 == tab => view.post_extension_message(&world, Some(frame), json),
                Target::Tab(tab) if key.id as u64 == tab => view.post_extension_message(&world, None, json),
                Target::AllTabs => view.post_extension_message(&world, None, json),
                _ => {}
            }
        }
    });
}

/// Stops idle background pages, tells them of tab changes and, once a Once grant ran out, applies
/// the rule lists again; returns when to tick next: `TICK`, or `IDLE_TICK` with no extension loaded.
pub(crate) fn tick(cx: &mut App) -> Duration {
    let core = crate::shared::core(cx);
    if core.tarn.borrow().rt.idle() {
        return IDLE_TICK;
    }
    let (effects, expired) = core.tarn.borrow_mut().rt.tick(Instant::now());
    run(&core, effects, cx);
    let profiles = core.tarn.borrow().rt.profiles();
    for profile in profiles {
        if expired {
            apply_rules(&core, profile);
        }
        sync_tabs(&core, profile, cx);
    }
    TICK
}

impl Browser {
    /// Raises the site prompt for the hosts the gate asked about in this tab, once its page shows.
    pub(crate) fn tarn_committed(&mut self, key: TabKey, url: &Url, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if key.private {
            return;
        }
        let Some(profile) = self.profile_of(key) else { return };
        let host = url.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase());
        let navigated;
        let (asks, sender) = {
            let mut tarn = self.core.tarn.borrow_mut();
            let held = self.store(false).tab(key.id).ok();
            navigated = tarn.rt.navigated(profile, key.id as u64, held.as_ref().map_or("", |t| &t.title), held.as_ref().map(|t| t.url.as_str()));
            let (asks, dropped): (Vec<_>, Vec<_>) =
                tarn.asks.remove(&(key.id as u64)).unwrap_or_default().into_iter().partition(|(_, _, h)| Some(h) == host.as_ref());
            for (profile, install, asked) in dropped {
                tarn.rt.prompt_dropped(profile, &install, &asked);
            }
            (asks, tarn.sender.clone())
        };
        let core = self.core.clone();
        cx.defer(move |cx| {
            run(&core, navigated, cx);
            sync_tabs(&core, profile, cx);
        });
        let Some(sender) = sender else { return };
        for (profile, install, asked) in asks {
            let Some((name, _)) = self.core.tarn.borrow().loaded(profile, &install) else { continue };
            let (sender, id, h, tab) = (sender.clone(), install.clone(), asked.clone(), key.id as u64);
            let prompt = Prompt::extension_access(name, install, asked, move |allow, remember| {
                if let Some(allow) = allow {
                    let answer = Answer { profile, install_id: id, host: h, allow, remember, tab: Some(tab) };
                    sender.unbounded_send(Msg::Answered(answer)).ok();
                }
            });
            self.queue_prompt(key, prompt, window, cx);
        }
    }

    /// The Options control of an install in Settings: its options page opens, or closes when open.
    pub(crate) fn tarn_options(&self, install: String) {
        if let Some(profile) = self.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id) {
            self.core.tarn.borrow().send(Msg::Options { profile, install });
        }
    }

    /// An install's command from its shortcut or the command bar: `_execute_action` is a click
    /// on its toolbar button, any other reaches its background. False where the space shown does
    /// not run the install, so the key goes on to the page.
    pub(crate) fn extension_command(&mut self, install: String, name: String, window: &mut gpui::Window) -> bool {
        let Some(profile) = self.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id) else { return false };
        if self.core.tarn.borrow().loaded(profile, &install).is_none() {
            return false;
        }
        if name == "_execute_action" {
            let size = window.viewport_size();
            // A point on the toolbar's button row: Windows places the popup a button's height below it.
            let y = if cfg!(windows) { 16. } else { 44. };
            self.tarn_clicked(install, f64::from(size.width) - 48., y);
            return true;
        }
        let tab = self.model.active.filter(|k| !k.private).map(|k| k.id as u64);
        self.core.tarn.borrow().send(Msg::Command { profile, install, name, tab });
        true
    }

    pub(crate) fn tarn_clicked(&mut self, install: String, x: f64, y: f64) {
        let (Some(host), Some(profile)) = (self.host.clone(), self.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id)) else { return };
        let tab = self.model.active.filter(|k| !k.private).map(|k| k.id as u64);
        self.core.tarn.borrow().send(Msg::Clicked { profile, install, tab, host, x, y });
    }
}

impl Browser {
    /// Closes this window's side panel; the extension hears it closed.
    pub(crate) fn close_side_panel(&mut self) {
        let Some((profile, install)) = self.side_panel.take() else { return };
        let page = self.core.tarn.borrow_mut().rt.take_page(profile, &install, PageKind::SidePanel);
        if page.is_some() {
            drop(page);
            self.core.tarn.borrow().send(Msg::PageClosed { profile, install, kind: PageKind::SidePanel });
        }
    }

    pub(crate) fn dock_side_panel(&self, frame: Option<(f64, f64, f64, f64)>) {
        if let (Some((profile, install)), Some(host)) = (&self.side_panel, &self.host) {
            dock(&self.core, *profile, install, host, frame);
        }
    }

    /// This window's live views of the profile's persistent tabs.
    pub(crate) fn profile_views(&self, profile: Id) -> Vec<Rc<engine::WebView>> {
        self.profile_views_keyed(profile).into_iter().map(|(_, v)| v).collect()
    }

    pub(crate) fn profile_views_keyed(&self, profile: Id) -> Vec<(TabKey, Rc<engine::WebView>)> {
        if self.model.agent_profile.is_some() {
            return Vec::new();
        }
        self.views.iter().filter(|(k, _)| !k.private && self.profile_of(**k) == Some(profile)).map(|(k, v)| (*k, v.clone())).collect()
    }

    /// Gives this window's view of `key` the gate and the profile's Tarn extensions.
    pub(crate) fn attach_tarn(&self, key: TabKey) {
        let (Some(view), Some(profile)) = (self.views.get(&key).filter(|_| self.model.agent_profile.is_none()), self.profile_of(key)) else { return };
        let url = view.url().or_else(|| self.tab_url(key).and_then(|u| Url::parse(&u).ok()));
        let level = self.core.level(key.private, profile, url.as_ref()).unwrap_or(ShieldLevel::Lockdown);
        attach(&self.core, key, profile, view.as_ref(), level);
    }
}

/// The toolbar buttons of the Tarn extensions running in the window's profile: icon, title,
/// badge; a click opens the popup or tells the background page.
pub(crate) fn buttons(b: &Browser, cx: &mut gpui::Context<Browser>) -> Vec<gpui::AnyElement> {
    let Some(profile) = b.model.current_space().filter(|s| !s.private).map(|s| s.space.profile_id) else { return Vec::new() };
    let tab = b.model.active.filter(|k| !k.private).map(|k| k.id as u64);
    let buttons: Vec<Action<Arc<Image>>> = b.core.tarn.borrow().rt.actions(profile, tab);
    buttons
        .into_iter()
        .enumerate()
        .map(|(ix, button)| {
            let element = match button.icon {
                Some(icon) => ui::controls::icon_frame(("tarn-extension", ix), true).child(img(icon).w(px(16.)).h(px(16.))),
                None => icon_button(("tarn-extension", ix), Icon::Braces, true),
            };
            let element = ui::glass::control(element, Theme::radius_row());
            let badge = button.state.badge_text.clone();
            let color = button.state.badge_color.map_or(Theme::accent(), |[r, g, bl, a]| Rgba {
                r: f32::from(r) / 255.,
                g: f32::from(g) / 255.,
                b: f32::from(bl) / 255.,
                a: f32::from(a) / 255.,
            });
            let install = button.install_id.clone();
            element
                .relative()
                .tooltip(tooltip(button.state.title.clone(), None))
                .when(!badge.is_empty(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(1.))
                            .right(px(1.))
                            .px(px(2.))
                            .rounded(px(3.))
                            .bg(color)
                            .text_color(Theme::on_fill(color))
                            .text_size(px(TEXT_TINY))
                            .child(badge),
                    )
                })
                .on_click(cx.listener(move |b, event: &ClickEvent, _, _| {
                    let at = event.position();
                    b.tarn_clicked(install.clone(), f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
                }))
                .into_any_element()
        })
        .collect()
}
