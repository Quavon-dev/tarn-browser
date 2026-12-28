// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The part of running Tarn extensions every shell shares: the checked installs of each profile,
//! the session's site answers, the router and the install pages the shell opened. A shell reads
//! its state, forwards what the engine reports and carries out the returned `Effect`s.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use engine::Event;
use engine::tarn_ext::{FrameId, FrameNav, PageKind, World, WorldScripts};
use shield::ShieldLevel;
use store::{Id, InstalledExtension, Store};
use url::Url;

use super::grants::{Answer, Install};
use super::manifest::Command;
pub use super::router::CookieOp;
pub use super::router::Reason;
use super::router::{ActionState, Env, From, MenuContext, MenuGroup, Out, PageMenu, Router, Sender, TabInfo, Target};
use super::{Access, Context, FrameDecision, LoadError, Package, Resolver, Session};

/// What the shell knows about a persistent profile: the global "every site" switch, the hosts set
/// to Lockdown and the profile's Shield level.
#[derive(Clone, Debug)]
pub struct Policy {
    pub every_site: bool,
    pub lockdown_hosts: Vec<String>,
    pub level: ShieldLevel,
}

impl Policy {
    pub fn context(&self, view_level: ShieldLevel) -> Context {
        Context { private: false, burner: false, profile_level: self.level, view_level }
    }

    /// Whether `page` is on a host set to Lockdown, where no frame of it runs extensions.
    pub fn locks(&self, page: &Url) -> bool {
        let host = page.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
        self.lockdown_hosts.iter().any(|h| h.trim_end_matches('.').eq_ignore_ascii_case(&host))
    }
}

impl<D: crate::WebsiteData> crate::Core<D> {
    /// The extension policy of a persistent profile: its Lockdown hosts and level while it is
    /// open, else its stored level; Lockdown while its state is being changed.
    pub fn extension_policy(&self, profile: Id, every_site: bool) -> Policy {
        let locked = Policy { every_site, lockdown_hosts: Vec::new(), level: ShieldLevel::Lockdown };
        let Ok(profiles) = self.profiles.try_borrow() else { return locked };
        let Some(rt) = profiles.get(&(false, profile)) else {
            return Policy { level: self.disk.profile(profile).map_or(ShieldLevel::Lockdown, |p| p.shield_level), ..locked };
        };
        let Ok(overrides) = rt.overrides.try_borrow() else { return locked };
        let lockdown_hosts = overrides.iter().filter(|(_, level)| **level == ShieldLevel::Lockdown).map(|(host, _)| host.clone()).collect();
        Policy { every_site, lockdown_hosts, level: rt.profile.shield_level }
    }
}

/// What the shell knows at the moment of a message or click.
pub struct Call<'a> {
    pub tabs: &'a [TabInfo],
    pub store: Option<&'a Store>,
    pub policy: &'a Policy,
    pub now: Instant,
}

pub struct Loaded<I> {
    pub package: Rc<Package>,
    pub scripts: Rc<WorldScripts>,
    pub row: InstalledExtension,
    pub stored: Vec<(String, bool)>,
    pub icon: Option<I>,
}

impl<I> Loaded<I> {
    fn install<'a>(&'a self, policy: &'a Policy) -> Install<'a> {
        Install {
            row: &self.row,
            manifest: &self.package.manifest,
            every_site_pref: policy.every_site,
            stored: &self.stored,
            lockdown_hosts: &policy.lockdown_hosts,
        }
    }
}

/// One toolbar button or menu entry of an install with an action.
#[derive(Clone, Debug, PartialEq)]
pub struct Action<I> {
    pub install_id: String,
    pub name: String,
    pub state: ActionState,
    pub popup: bool,
    pub icon: Option<I>,
}

/// What the shell carries out. `Post` with `Target::Page` goes to `Runtime::page`; `Close` hands
/// back a page view to drop or close outside any borrow of the runtime.
pub enum Effect<P> {
    Post {
        profile: Id,
        install_id: String,
        target: Target,
        json: String,
    },
    StartBackground {
        profile: Id,
        install_id: String,
    },
    Close(P),
    /// Starts the install's `PageKind::Offscreen` page, hidden, at `Runtime::page_url`; the shell
    /// hands it to `Runtime::page_opened` like the background page.
    StartOffscreen {
        profile: Id,
        install_id: String,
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
        install_id: String,
    },
    CloseTab {
        profile: Id,
        tab: u64,
    },
    ReloadTab {
        profile: Id,
        tab: u64,
    },
    ActionChanged(Id),
    /// An install's content scripts changed: the shell gives the profile's views `Runtime::scripts` again.
    ScriptsChanged(Id),
    /// An install's network rules changed: after `RULES_DELAY` the shell applies
    /// `Runtime::update_rules` again, then carries out `Runtime::rules_applied`. Changes until then
    /// join this one.
    RulesChanged(Id),
    /// Shows a notification of the extension named `source`, replacing one with the same `id`;
    /// a click or dismissal goes to `Runtime::notification_event`.
    Notify {
        profile: Id,
        install_id: String,
        id: String,
        source: String,
        title: String,
        message: String,
    },
    Unnotify {
        profile: Id,
        install_id: String,
        id: String,
    },
    /// Opens the install's `PageKind::SidePanel` page beside the profile's tabs.
    OpenSidePanel {
        profile: Id,
        install_id: String,
    },
    /// Reads, writes or deletes in the profile's cookie jar; answered with `Runtime::cookies_read`
    /// or `Runtime::cookie_written`, or `Runtime::request_failed`.
    Cookies {
        profile: Id,
        request: u64,
        op: CookieOp,
    },
    /// Hands `url` to the download manager and its checks; answered with
    /// `Runtime::download_started`, or `Runtime::request_failed`.
    Download {
        profile: Id,
        request: u64,
        url: Url,
        filename: Option<String>,
    },
    /// Opens `url` in a Tarn-owned auth window of the profile that stops, without loading it, at
    /// the first address `router::auth_redirect(redirect, ..)` accepts; answered with
    /// `Runtime::auth_flow_done`, or `Runtime::request_failed`.
    AuthFlow {
        profile: Id,
        request: u64,
        url: Url,
        redirect: String,
    },
    /// The install of the auth window of `request` stopped: the shell closes that window without
    /// answering it.
    EndAuthFlow {
        profile: Id,
        request: u64,
    },
    /// Asks the user whether the pages of the extension named `name` may reach `servers`, each
    /// shown with `servers::shown`; answered with `Runtime::servers_answered`.
    AskServers {
        profile: Id,
        install_id: String,
        name: String,
        request: u64,
        servers: Vec<String>,
    },
    /// The install of the `AskServers` prompt of `request` stopped: the shell closes that prompt
    /// where it can; an answer that still comes is ignored.
    EndAskServers {
        profile: Id,
        request: u64,
    },
    /// The servers granted to the install's pages changed: the shell applies
    /// `Runtime::page_servers` to its open pages.
    ServersChanged {
        profile: Id,
        install_id: String,
    },
    /// `ExtensionView::run_extension_script` in the persistent tab `tab`'s view; the shell hands
    /// its answer, or `None` when the tab has no view, to `Runtime::script_done`.
    RunScript {
        profile: Id,
        install_id: String,
        tab: u64,
        run: engine::tarn_ext::ScriptRun,
        request: u64,
    },
}

struct Profile<P, I> {
    router: Router,
    loaded: BTreeMap<String, Loaded<I>>,
    resolver: Resolver,
    pages: HashMap<(String, PageKind), P>,
    rules: Option<BTreeMap<String, String>>,
    last: Option<Policy>,
    /// What decided the servers its pages reach at the last `level_changed`; `None` counts as no limit.
    reach: Option<Policy>,
    /// The tab last listed as active, and its window.
    last_active: Option<(u64, u64, usize)>,
}

pub struct Runtime<P, I = ()> {
    pub session: Session,
    profiles: HashMap<Id, Profile<P, I>>,
    expiry: Option<Instant>,
    expected: HashMap<(Id, String), Reason>,
    rules_due: HashMap<Id, Vec<Effect<P>>>,
}

/// How long a burst of rule changes gathers before the shell applies them once.
pub const RULES_DELAY: Duration = Duration::from_millis(300);

impl<P, I> Default for Runtime<P, I> {
    fn default() -> Self {
        Runtime { session: Session::default(), profiles: HashMap::new(), expiry: None, expected: HashMap::new(), rules_due: HashMap::new() }
    }
}

/// Loads every enabled Tarn install of `rows` from `dir(row)`, each checked against its recorded
/// tree hash. Blocks; run it off the main thread.
pub fn load_rows(
    rows: Vec<InstalledExtension>,
    dir: impl Fn(&InstalledExtension) -> PathBuf,
    classic_available: bool,
    seed: &str,
    locales: &[String],
) -> Vec<(InstalledExtension, Result<Package, LoadError>)> {
    rows.into_iter()
        .filter(|r| r.enabled)
        .filter_map(|row| {
            let dir = dir(&row);
            (row.tarn_runtime || super::uses_tarn_runtime(&dir, classic_available, false)).then(|| {
                let loaded = super::load(&dir, Some(&row.sha256), &row.install_id, seed, locales);
                (row, loaded)
            })
        })
        .collect()
}

pub fn row_dir(row: &InstalledExtension) -> PathBuf {
    Path::new(&row.path).to_owned()
}

/// A listing with no active tab (the user is in a private space, a burner tab or another
/// profile's space) keeps the tab last listed as active, and its window as the current one, so the
/// listing does not show when or how long the user is away; the state after a change `route`
/// drops (a removed tab still listed) and other windows' tabs still can. When that tab closed meanwhile, its
/// neighbour in the same window takes its place, as Chrome activates it, or else the first tab.
/// That window's tabs stay shown too, so a call on them answers as before; `route` drops what it
/// would do to a tab no window shows.
pub(super) fn keep_active(tabs: &[TabInfo], last: &mut Option<(u64, u64, usize)>) -> Option<Vec<TabInfo>> {
    if let Some(t) = tabs.iter().find(|t| t.active) {
        *last = Some((t.id, t.window_id, t.index));
        return None;
    }
    let (id, window, index) = (*last)?;
    let neighbour = || tabs.iter().filter(|t| t.window_id == window).min_by_key(|t| (t.index < index, t.index.abs_diff(index)));
    let kept = tabs.iter().find(|t| t.id == id).or_else(neighbour).or_else(|| tabs.first())?;
    *last = Some((kept.id, kept.window_id, kept.index));
    let (id, window) = (kept.id, kept.window_id);
    let away = !tabs.iter().any(|t| t.current_window);
    Some(
        tabs.iter()
            .map(|t| TabInfo {
                active: t.id == id,
                current_window: t.current_window || (away && t.window_id == window),
                shown: t.shown || t.window_id == window,
                ..t.clone()
            })
            .collect(),
    )
}

impl<P, I: Clone> Runtime<P, I> {
    fn profile(&mut self, profile: Id) -> &mut Profile<P, I> {
        self.profiles.entry(profile).or_insert_with(|| Profile {
            router: Router::new(profile),
            loaded: BTreeMap::new(),
            resolver: Resolver::default(),
            pages: HashMap::new(),
            rules: None,
            last: None,
            reach: None,
            last_active: None,
        })
    }

    pub fn profiles(&self) -> Vec<Id> {
        self.profiles.keys().copied().collect()
    }

    /// Whether a tick has nothing to do: no profile has loaded extensions and no grant expires.
    pub fn idle(&self) -> bool {
        self.profiles.values().all(|p| p.loaded.is_empty()) && self.expiry.is_none()
    }

    pub fn has_profile(&self, profile: Id) -> bool {
        self.profiles.contains_key(&profile)
    }

    pub fn loaded(&self, profile: Id, install_id: &str) -> Option<&Loaded<I>> {
        self.profiles.get(&profile)?.loaded.get(install_id)
    }

    /// The address the install's page of `kind` opens at; none under a Lockdown profile, where no
    /// extension page opens.
    pub fn page_url(&self, profile: Id, install_id: &str, kind: PageKind, policy: &Policy) -> Option<Url> {
        let package = &self.loaded(profile, install_id).filter(|_| policy.level != ShieldLevel::Lockdown)?.package;
        match kind {
            PageKind::Background => package.background_url(),
            PageKind::Popup => package.target_url(self.profiles.get(&profile)?.router.popup(install_id)?),
            PageKind::Options => package.options_url(),
            PageKind::SidePanel => package.target_url(self.profiles.get(&profile)?.router.side_panel(install_id)?),
            PageKind::Offscreen => package.target_url(self.profiles.get(&profile)?.router.offscreen_path(install_id)?),
        }
    }

    /// Whether the install has an options page (`PageKind::Options`) to open.
    pub fn has_options(&self, profile: Id, install_id: &str) -> bool {
        self.loaded(profile, install_id).is_some_and(|l| l.package.options_url().is_some())
    }

    /// Whether its toolbar button opens a popup (`PageKind::Popup`) rather than telling the background.
    pub fn has_popup(&self, profile: Id, install_id: &str) -> bool {
        self.profiles.get(&profile).is_some_and(|p| p.router.popup(install_id).is_some())
    }

    pub fn installs(&self, profile: Id) -> impl Iterator<Item = &Loaded<I>> {
        self.profiles.get(&profile).into_iter().flat_map(|p| p.loaded.values())
    }

    pub fn has_installs(&self) -> bool {
        self.profiles.keys().any(|&p| self.installs(p).next().is_some())
    }

    pub fn scripts(&self, profile: Id) -> Vec<Rc<WorldScripts>> {
        self.installs(profile).map(|l| l.scripts.clone()).collect()
    }

    pub fn resolver(&self, profile: Id) -> Option<Resolver> {
        Some(self.profiles.get(&profile)?.resolver.clone())
    }

    /// Runs a checked package. After an install or update its background starts and hears
    /// `runtime.onInstalled`; after a `Load` it hears `runtime.onStartup` when it first starts,
    /// and nothing starts now. Nothing is sent at Lockdown. An install already running from the same files only takes the new row and site
    /// answers; another version replaces it.
    pub fn insert(
        &mut self,
        row: InstalledExtension,
        mut package: Package,
        stored: Vec<(String, bool)>,
        icon: Option<I>,
        reason: Reason,
        call: &Call,
    ) -> Vec<Effect<P>> {
        let profile = row.profile_id;
        let id = row.install_id.clone();
        self.profile(profile).last = Some(call.policy.clone());
        if let Some(l) = self.profile(profile).loaded.get_mut(&id)
            && l.row.path == row.path
            && l.row.sha256 == row.sha256
            && l.row.api_switches == row.api_switches
        {
            l.row = row;
            l.stored = stored;
            return Vec::new();
        }
        let replacing = self.loaded(profile, &id).is_some();
        let mut effects = self.unload(profile, &id);
        if replacing {
            self.session.forget(profile, Some(&id));
        }
        package.switch_off(&super::confirmed_switches(&row));
        let p = self.profile(profile);
        p.router.add(&package);
        if let Some(store) = call.store {
            p.router.load_dnr(&id, store, &row.sha256);
        }
        package.rules = p.router.dnr_rules(&id).unwrap_or(package.rules);
        package.serve(&p.resolver);
        let scripts = Rc::new(package.scripts.clone());
        p.loaded.insert(id.clone(), Loaded { package: Rc::new(package), scripts, row, stored, icon });
        if call.policy.level != ShieldLevel::Lockdown {
            let outs = p.router.started(&id, reason, call.now);
            effects.extend(self.effects(profile, outs));
        }
        effects
    }

    fn unload(&mut self, profile: Id, install_id: &str) -> Vec<Effect<P>> {
        if self.loaded(profile, install_id).is_none() {
            return Vec::new();
        }
        let mut effects = self.route_last(profile, None, |router, env| router.remove(install_id, env));
        let Some(p) = self.profiles.get_mut(&profile) else { return effects };
        if let Some(old) = p.loaded.remove(install_id) {
            p.resolver.forget(&old.package.origin_id);
        }
        effects.extend(p.pages.extract_if(|(i, _), _| i == install_id).map(|(_, page)| Effect::Close(page)));
        effects
    }

    /// Brings the profile in line with its stored rows: an install removed, turned off or moved
    /// stops and its session answers go; the others take their current row and site answers.
    pub fn retain(&mut self, profile: Id, rows: &[InstalledExtension], store: &Store) -> Vec<Effect<P>> {
        let Some(p) = self.profiles.get_mut(&profile) else { return Vec::new() };
        let gone: Vec<(String, bool)> = p
            .loaded
            .iter()
            .filter_map(|(id, l)| {
                let row = rows.iter().find(|r| r.install_id == *id);
                let stopped = row.is_none_or(|r| !r.enabled || r.path != l.row.path);
                let switched = row.is_some_and(|r| r.api_switches != l.row.api_switches);
                (stopped || switched).then(|| (id.clone(), stopped))
            })
            .collect();
        let mut effects = Vec::new();
        for (id, stopped) in gone {
            effects.extend(self.unload(profile, &id));
            if stopped {
                self.session.forget(profile, Some(&id));
            }
            if rows.iter().all(|r| r.install_id != id) {
                self.expected.remove(&(profile, id));
            }
        }
        if let Some(p) = self.profiles.get_mut(&profile) {
            for (id, l) in &mut p.loaded {
                if let Some(row) = rows.iter().find(|r| r.install_id == *id) {
                    l.row = row.clone();
                    l.stored = store.extension_hosts(profile, id).unwrap_or_default();
                }
            }
        }
        effects
    }

    /// The shell wrote the row of an install the user just added (`Install`) or replaced
    /// (`Update`): the next `replace` that runs it says so. Any other load is a `Load`.
    pub fn expect(&mut self, profile: Id, install_id: &str, reason: Reason) {
        self.expected.insert((profile, install_id.to_owned()), reason);
    }

    /// Stops every install of a profile that is emptied or deleted and closes its pages. Gives their
    /// paths too: a profile that goes on reads them again.
    pub fn stop_all(&mut self, profile: Id, store: &Store) -> (Vec<Effect<P>>, Vec<String>) {
        let Some(p) = self.profiles.get_mut(&profile) else { return Default::default() };
        p.reach = None;
        let paths = p.loaded.values().map(|l| l.row.path.clone()).collect();
        (self.retain(profile, &[], store), paths)
    }

    /// The profile's running installs become `results`: a changed tree turns its install off and
    /// drops its site answers. Returns the effects and the installs that did not load.
    pub fn replace(
        &mut self,
        profile: Id,
        results: Vec<(InstalledExtension, Result<Package, LoadError>)>,
        store: &Store,
        icon: impl Fn(&Package) -> Option<I>,
        call: &Call,
    ) -> (Vec<Effect<P>>, Vec<(InstalledExtension, LoadError)>) {
        let p = self.profile(profile);
        p.last = Some(call.policy.clone());
        p.reach = None;
        let (ok, failed): (Vec<_>, Vec<_>) = results.into_iter().partition(|(_, r)| r.is_ok());
        let rows: Vec<InstalledExtension> = ok.iter().map(|(row, _)| row.clone()).collect();
        let mut effects = self.retain(profile, &rows, store);
        for (row, package) in ok {
            let Ok(package) = package else { continue };
            let stored = store.extension_hosts(profile, &row.install_id).unwrap_or_default();
            let icon = icon(&package);
            let reason = self.expected.remove(&(profile, row.install_id.clone())).unwrap_or(Reason::Load);
            effects.extend(self.insert(row, package, stored, icon, reason, call));
        }
        let mut errors = Vec::new();
        for (row, result) in failed {
            let Err(e) = result else { continue };
            self.expected.remove(&(profile, row.install_id.clone()));
            if e == LoadError::Changed {
                self.turn_off(store, &row);
            }
            errors.push((row, e));
        }
        (effects, errors)
    }

    /// Turns an install off whose files changed: it stops asking and its site answers go.
    pub fn turn_off(&mut self, store: &Store, row: &InstalledExtension) {
        crate::extensions::turn_off(store, row);
        self.session.forget(row.profile_id, Some(&row.install_id));
    }

    pub fn access(&self, profile: Id, install_id: &str, host: &str, policy: &Policy, now: Instant) -> Access {
        let Some(l) = self.loaded(profile, install_id) else { return Access::Denied };
        self.session.access(&l.install(policy), host, now)
    }

    /// The engine's gate for one frame. `ask` is set only the first time in the session, when
    /// the shell raises the site prompt.
    pub fn gate(&mut self, profile: Id, world: &World, nav: &FrameNav, policy: &Policy, view_level: ShieldLevel, now: Instant) -> FrameDecision {
        let install_id = world.install_id();
        let Some(l) = self.loaded(profile, install_id) else { return FrameDecision::default() };
        if !nav.main_frame && policy.locks(nav.top) {
            return FrameDecision::default();
        }
        let session = &self.session;
        let mut decision = super::frame_decision(&l.package, &policy.context(view_level), nav, |host| session.access(&l.install(policy), host, now));
        decision.ask = decision.ask.filter(|host| self.session.ask(profile, install_id, host));
        decision
    }

    /// The shell dropped a site prompt from `gate` without showing it: the next visit asks again.
    pub fn prompt_dropped(&mut self, profile: Id, install_id: &str, host: &str) {
        self.session.unask(profile, install_id, host);
    }

    /// The installs' network rule lists, by install, for views at `view_level`.
    pub fn rule_lists(&self, profile: Id, policy: &Policy, view_level: ShieldLevel, now: Instant) -> BTreeMap<String, String> {
        let context = policy.context(view_level);
        self.installs(profile)
            .filter_map(|l| Some((l.row.install_id.clone(), super::rule_list(&l.package, &context, &self.session.scope(&l.install(policy), now))?)))
            .collect()
    }

    /// The profile's rule lists for views at its own level, kept for `rules`; the lists they
    /// replace when they changed.
    pub fn update_rules(&mut self, profile: Id, policy: &Policy, now: Instant) -> Option<BTreeMap<String, String>> {
        self.expiry = self.session.next_expiry(now);
        let lists = self.rule_lists(profile, policy, policy.level, now);
        let p = self.profiles.get_mut(&profile)?;
        if p.rules.as_ref() == Some(&lists) {
            return None;
        }
        Some(p.rules.replace(lists).unwrap_or_default())
    }

    pub fn rules(&self, profile: Id) -> Option<&BTreeMap<String, String>> {
        self.profiles.get(&profile)?.rules.as_ref()
    }

    /// The profile's views were rebuilt: the next `update_rules` hands them every list again.
    pub fn reset_rules(&mut self, profile: Id) {
        if let Some(p) = self.profiles.get_mut(&profile) {
            p.rules = None;
        }
    }

    fn effects(&mut self, profile: Id, outs: Vec<Out>) -> Vec<Effect<P>> {
        outs.into_iter()
            .filter_map(|out| match out {
                Out::Post { install_id, target, json } => Some(Effect::Post { profile, install_id, target, json }),
                Out::StartBackground(install_id) => Some(Effect::StartBackground { profile, install_id }),
                Out::StopBackground(install_id) => self.profiles.get_mut(&profile)?.pages.remove(&(install_id, PageKind::Background)).map(Effect::Close),
                Out::OpenTab { url, active } => Some(Effect::OpenTab { profile, url, active }),
                Out::UpdateTab { tab, url, active } => Some(Effect::UpdateTab { profile, tab, url, active }),
                Out::OpenOptions(install_id) => Some(Effect::OpenOptions { profile, install_id }),
                Out::CloseTab(tab) => Some(Effect::CloseTab { profile, tab }),
                Out::ReloadTab(tab) => Some(Effect::ReloadTab { profile, tab }),
                Out::ActionChanged(_) => Some(Effect::ActionChanged(profile)),
                Out::RunScript { install_id, tab, run, request } => Some(Effect::RunScript { profile, install_id, tab, run, request }),
                Out::ScriptsChanged(install_id) => {
                    let p = self.profiles.get_mut(&profile)?;
                    let l = p.loaded.get_mut(&install_id)?;
                    let mut package = (*l.package).clone();
                    package.set_registered(p.router.registered(&install_id));
                    l.scripts = Rc::new(package.scripts.clone());
                    l.package = Rc::new(package);
                    Some(Effect::ScriptsChanged(profile))
                }
                Out::RulesChanged(install_id, reply) => {
                    let p = self.profiles.get_mut(&profile)?;
                    let l = p.loaded.get_mut(&install_id)?;
                    let mut package = (*l.package).clone();
                    package.rules = p.router.dnr_rules(&install_id)?;
                    l.package = Rc::new(package);
                    let then = self.effects(profile, reply.map(|r| *r).into_iter().collect());
                    let first = !self.rules_due.contains_key(&profile);
                    self.rules_due.entry(profile).or_default().extend(then);
                    first.then_some(Effect::RulesChanged(profile))
                }
                Out::Notify { install_id, id, source, title, message } => Some(Effect::Notify { profile, install_id, id, source, title, message }),
                Out::Unnotify { install_id, id } => Some(Effect::Unnotify { profile, install_id, id }),
                Out::OpenSidePanel(install_id) => Some(Effect::OpenSidePanel { profile, install_id }),
                Out::StartOffscreen(install_id) => Some(Effect::StartOffscreen { profile, install_id }),
                Out::ClosePage(install_id, kind) => self.profiles.get_mut(&profile)?.pages.remove(&(install_id, kind)).map(Effect::Close),
                Out::CloseSidePanel(install_id) => self.profiles.get_mut(&profile)?.pages.remove(&(install_id, PageKind::SidePanel)).map(Effect::Close),
                Out::Cookies { request, op, .. } => Some(Effect::Cookies { profile, request, op }),
                Out::Download { request, url, filename, .. } => Some(Effect::Download { profile, request, url, filename }),
                Out::AuthFlow { request, url, redirect, .. } => Some(Effect::AuthFlow { profile, request, url, redirect }),
                Out::EndAuthFlow(request) => Some(Effect::EndAuthFlow { profile, request }),
                Out::AskServers { install_id, request, servers } => {
                    let name = self.profiles.get(&profile)?.loaded.get(&install_id)?.row.name.clone();
                    Some(Effect::AskServers { profile, install_id, name, request, servers })
                }
                Out::EndAskServers(request) => Some(Effect::EndAskServers { profile, request }),
                Out::ServersChanged(install_id) => Some(Effect::ServersChanged { profile, install_id }),
            })
            .collect()
    }

    fn route(&mut self, profile: Id, call: &Call, f: impl FnOnce(&mut Router, &Env) -> Vec<Out>) -> Vec<Effect<P>> {
        let Some(p) = self.profiles.get_mut(&profile) else { return Vec::new() };
        p.last = Some(call.policy.clone());
        let kept = keep_active(call.tabs, &mut p.last_active);
        let tabs = kept.as_deref().unwrap_or(call.tabs);
        let mut router = std::mem::take(&mut p.router);
        let outs = {
            let access = |install: &str, host: &str| self.access(profile, install, host, call.policy, call.now);
            f(
                &mut router,
                &Env {
                    tabs,
                    access: &access,
                    locked: &|u| call.policy.level == ShieldLevel::Lockdown || call.policy.locks(u),
                    store: call.store,
                    now: call.now,
                },
            )
        };
        if let Some(p) = self.profiles.get_mut(&profile) {
            p.router = router;
        }
        let hidden = |tab: &u64| !call.tabs.iter().any(|t| t.id == *tab && t.shown);
        let outs = outs.into_iter().filter(|o| !matches!(o, Out::UpdateTab { tab, .. } | Out::ReloadTab(tab) | Out::CloseTab(tab) if hidden(tab))).collect();
        self.effects(profile, outs)
    }

    /// `route` with the policy of the profile's last call: for what the shell reports
    /// without one, whose port ends may only reach tabs the install can still reach.
    fn route_last(&mut self, profile: Id, now: Option<Instant>, f: impl FnOnce(&mut Router, &Env) -> Vec<Out>) -> Vec<Effect<P>> {
        let last = self.profiles.get(&profile).and_then(|p| p.last.clone());
        let policy = last.unwrap_or(Policy { every_site: false, lockdown_hosts: Vec::new(), level: ShieldLevel::Lockdown });
        self.route(profile, &Call { tabs: &[], store: None, policy: &policy, now: now.unwrap_or_else(Instant::now) }, f)
    }

    /// A message from the install's world in a tab, or from one of its own open pages.
    pub fn handle(&mut self, profile: Id, sender: &Sender, json: &str, call: &Call) -> Vec<Effect<P>> {
        let refused = call.policy.level == ShieldLevel::Lockdown
            || match sender.from {
                From::Page(kind) => self.page(profile, &sender.install_id, kind).is_none(),
                From::Tab { tab, .. } => call.tabs.iter().find(|t| t.id == tab).and_then(|t| t.url.as_ref()).is_none_or(|u| call.policy.locks(u)),
            };
        if refused {
            return Vec::new();
        }
        self.route(profile, call, |router, env| router.handle(sender, json, env))
    }

    /// The engine's answer to `Effect::RunScript` `request` of the install of `world`.
    pub fn script_done(&mut self, profile: Id, world: &World, request: u64, results: Vec<(FrameId, Option<String>)>, now: Instant) -> Vec<Effect<P>> {
        self.route_last(profile, Some(now), |router, _| router.script_done(world.install_id(), request, results))
    }

    /// The user chose the install's action with `tab` in front. The shell opens its popup, if it
    /// has one.
    pub fn clicked(&mut self, profile: Id, install_id: &str, tab: &TabInfo, call: &Call) -> Vec<Effect<P>> {
        if call.policy.level == ShieldLevel::Lockdown {
            return Vec::new();
        }
        self.route(profile, call, |router, env| router.clicked(install_id, tab, env))
    }

    /// The items the profile's installs add to `page`'s context menu, for an NSH client to keep
    /// with the tab (`PageMenu::to_json`); none at Lockdown.
    pub fn page_menu(&self, profile: Id, page: &Url, policy: &Policy, now: Instant) -> PageMenu {
        let Some(p) = self.profiles.get(&profile).filter(|_| policy.level != ShieldLevel::Lockdown) else { return PageMenu::default() };
        let access = |install: &str, host: &str| self.access(profile, install, host, policy, now);
        p.router.page_menu(page, &Env { tabs: &[], access: &access, locked: &|u| policy.locks(u), store: None, now })
    }

    /// Changes whenever an install's menu items change, in any profile.
    pub fn menu_revision(&self) -> u64 {
        self.profiles.values().map(|p| p.router.menu_revision()).fold(0, u64::wrapping_add)
    }

    /// The entries the profile's installs add to a page's context menu opened at `ctx`; none at Lockdown.
    pub fn menu(&self, profile: Id, ctx: &MenuContext, call: &Call) -> Vec<MenuGroup> {
        ctx.page.as_ref().map(|page| self.page_menu(profile, page, call.policy, call.now).entries(ctx)).unwrap_or_default()
    }

    /// The user chose an entry `Runtime::menu` listed, in `tab`.
    pub fn menu_clicked(&mut self, profile: Id, install_id: &str, id: &str, ctx: &MenuContext, tab: &TabInfo, call: &Call) -> Vec<Effect<P>> {
        if call.policy.level == ShieldLevel::Lockdown {
            return Vec::new();
        }
        self.route(profile, call, |router, env| router.menu_clicked(install_id, id, ctx, tab, env))
    }

    /// The commands of the profile's running installs: install id, extension name and command.
    pub fn commands(&self, profile: Id) -> Vec<(String, String, Command)> {
        let Some(p) = self.profiles.get(&profile) else { return Vec::new() };
        p.loaded.iter().flat_map(|(id, l)| p.router.commands(id).iter().map(move |c| (id.clone(), l.package.name.clone(), c.clone()))).collect()
    }

    /// The user ran an install's command other than `_execute_action`, with `tab` in front.
    pub fn command(&mut self, profile: Id, install_id: &str, name: &str, tab: Option<&TabInfo>, call: &Call) -> Vec<Effect<P>> {
        if call.policy.level == ShieldLevel::Lockdown {
            return Vec::new();
        }
        self.route(profile, call, |router, env| router.command(install_id, name, tab, env))
    }

    /// The user clicked (`clicked`) or dismissed a notification the shell showed for `Effect::Notify`.
    pub fn notification_event(&mut self, profile: Id, install_id: &str, id: &str, clicked: bool, call: &Call) -> Vec<Effect<P>> {
        if call.policy.level == ShieldLevel::Lockdown {
            return Vec::new();
        }
        self.route(profile, call, |router, env| router.notification_event(install_id, id, clicked, env))
    }

    /// The shell read the profile's cookie jar for an `Effect::Cookies` with `CookieOp::Read`.
    pub fn cookies_read(&mut self, profile: Id, request: u64, jar: &[engine::cookies::Cookie], call: &Call) -> Vec<Effect<P>> {
        self.route(profile, call, |router, env| router.cookies_read(request, jar, env))
    }

    /// The shell wrote or deleted the cookie of an `Effect::Cookies`.
    pub fn cookie_written(&mut self, profile: Id, request: u64, result: Result<(), String>) -> Vec<Effect<P>> {
        self.route_last(profile, None, |router, _| router.cookie_written(request, result))
    }

    /// The download manager took the download of an `Effect::Download` under its own id, or refused it.
    pub fn download_started(&mut self, profile: Id, request: u64, result: Result<u64, String>) -> Vec<Effect<P>> {
        self.route_last(profile, None, |router, _| router.download_started(request, result))
    }

    /// A download changed state (`in_progress`, `interrupted`, `complete`): the install that
    /// started it hears `downloads.onChanged`.
    pub fn download_changed(&mut self, profile: Id, download: u64, state: &'static str, filename: Option<&str>) -> Vec<Effect<P>> {
        self.route_last(profile, None, |router, _| router.download_changed(download, state, filename))
    }

    /// The auth window of an `Effect::AuthFlow` stopped at `redirect`, or closed (`None`).
    pub fn auth_flow_done(&mut self, profile: Id, request: u64, redirect: Option<&Url>) -> Vec<Effect<P>> {
        self.route_last(profile, None, |router, _| router.auth_flow_done(request, redirect))
    }

    /// The user answered an `Effect::AskServers`.
    pub fn servers_answered(&mut self, profile: Id, request: u64, allow: bool, store: &Store, now: Instant) -> Vec<Effect<P>> {
        self.route_last(profile, Some(now), |router, env| router.servers_answered(request, allow, store, env.now))
    }

    /// What the install's own page of `kind` may reach under `policy`, while it is loaded; a grant
    /// the store cannot read counts as none, and an offscreen document reaches none.
    pub fn page_servers(&self, profile: Id, install_id: &str, kind: PageKind, store: &Store, policy: &Policy) -> Option<super::servers::Servers> {
        if !super::servers::reaches_servers(kind) {
            return None;
        }
        let loaded = self.profiles.get(&profile)?.loaded.get(install_id)?;
        let stored = store.extension_page_origins(profile, install_id).unwrap_or_default();
        Some(super::servers::servers(&loaded.package.manifest, &stored, policy))
    }

    /// What Settings › Extensions lists for the install: its stored server grants, and whether it
    /// may be granted every server; `None` when it is not loaded or asks for no sites.
    pub fn server_grants(&self, profile: Id, install_id: &str, store: &Store) -> Option<(Vec<String>, bool)> {
        let manifest = &self.profiles.get(&profile)?.loaded.get(install_id)?.package.manifest;
        if manifest.host_permissions.is_empty() {
            return None;
        }
        Some((store.extension_page_origins(profile, install_id).unwrap_or_default(), super::servers::wants_every(manifest)))
    }

    /// Grants or removes a server (stored form) from Settings › Extensions; only one the
    /// install's `host_permissions` reach may be granted. Removing one closes the install's open
    /// pages that reach servers.
    pub fn set_server(&mut self, profile: Id, install_id: &str, server: &str, grant: bool, store: &Store) -> Result<Vec<Effect<P>>, String> {
        let loaded = self.profiles.get(&profile).and_then(|p| p.loaded.get(install_id)).ok_or("The extension is not loaded.")?;
        let server =
            if server == super::servers::EVERY { server.to_owned() } else { super::servers::requested(server).ok_or("This is not a server address.")? };
        if grant && !super::servers::grantable(&loaded.package.manifest.host_permissions, &server) {
            return Err("The extension does not ask for this server.".to_owned());
        }
        let changed = store.set_extension_page_origin(profile, install_id, &server, grant).map_err(|e| e.to_string())?;
        let changed: Vec<String> = changed.then_some(server).into_iter().collect();
        let mut effects = Vec::new();
        if !grant && !changed.is_empty() {
            let open: Vec<PageKind> = self
                .pages()
                .filter(|(p, i, kind, _)| (*p, *i) == (profile, install_id) && super::servers::reaches_servers(*kind))
                .map(|(_, _, kind, _)| kind)
                .collect();
            effects.extend(open.into_iter().flat_map(|kind| self.page_closed(profile, install_id, kind)));
        }
        let outs = self.profiles.get(&profile).map(|p| p.router.servers_event(install_id, grant, &changed)).unwrap_or_default();
        effects.extend(self.effects(profile, outs));
        Ok(effects)
    }

    /// The shell cannot carry out a request on this client: the call fails with `why`.
    pub fn request_failed(&mut self, profile: Id, request: u64, why: &str) -> Vec<Effect<P>> {
        self.route_last(profile, None, |router, _| router.request_failed(request, why))
    }

    /// The shell created one of the install's page views. Returns a page it did not keep: the
    /// one replaced, or `page` itself once the install is gone.
    pub fn page_opened(&mut self, profile: Id, install_id: &str, kind: PageKind, page: P, now: Instant) -> Option<P> {
        let Some(p) = self.profiles.get_mut(&profile).filter(|p| p.loaded.contains_key(install_id)) else { return Some(page) };
        p.router.page_opened(install_id, kind, now);
        p.pages.insert((install_id.to_owned(), kind), page)
    }

    pub fn page(&self, profile: Id, install_id: &str, kind: PageKind) -> Option<&P> {
        self.profiles.get(&profile)?.pages.get(&(install_id.to_owned(), kind))
    }

    pub fn pages(&self) -> impl Iterator<Item = (Id, &str, PageKind, &P)> {
        self.profiles.iter().flat_map(|(id, p)| p.pages.iter().map(move |((i, k), page)| (*id, i.as_str(), *k, page)))
    }

    /// Takes the page view out, for the shell to close; `page_closed` follows once it is gone.
    pub fn take_page(&mut self, profile: Id, install_id: &str, kind: PageKind) -> Option<P> {
        self.profiles.get_mut(&profile)?.pages.remove(&(install_id.to_owned(), kind))
    }

    /// The page view closed: callers waiting for it get their error.
    pub fn page_closed(&mut self, profile: Id, install_id: &str, kind: PageKind) -> Vec<Effect<P>> {
        let Some(p) = self.profiles.get_mut(&profile) else { return Vec::new() };
        let page = p.pages.remove(&(install_id.to_owned(), kind));
        let mut effects: Vec<Effect<P>> = page.map(Effect::Close).into_iter().collect();
        effects.extend(self.route_last(profile, None, |router, env| router.page_closed(install_id, kind, env)));
        effects
    }

    /// The user's answer to the site prompt; a remembered one is stored. The shell then applies
    /// the rule lists again.
    pub fn answer(&mut self, answer: &Answer, store: &Store, now: Instant) {
        let wanted = self.loaded(answer.profile, &answer.install_id).is_some_and(|l| l.package.manifest.wants_host(&answer.host));
        if answer.allow && !wanted {
            return;
        }
        if let Some((host, allow)) = self.session.answer(answer, now) {
            store.set_extension_host(answer.profile, &answer.install_id, &host, allow).ok();
            let stored = store.extension_hosts(answer.profile, &answer.install_id).unwrap_or_default();
            if let Some(l) = self.profiles.get_mut(&answer.profile).and_then(|p| p.loaded.get_mut(&answer.install_id)) {
                l.stored = stored;
            }
        }
        self.expiry = self.session.next_expiry(now);
    }

    /// Forgets the install's site answers, stored and of this session: it asks again on every site.
    pub fn forget_answers(&mut self, store: &Store, profile: Id, install_id: &str) -> Result<(), store::Error> {
        store.retain_extension_hosts(profile, install_id, |_| false)?;
        self.session.forget(profile, Some(install_id));
        if let Some(l) = self.profiles.get_mut(&profile).and_then(|p| p.loaded.get_mut(install_id)) {
            l.stored.clear();
        }
        Ok(())
    }

    /// The profile's or a site's Shield level changed: at Lockdown the profile's open pages close,
    /// since no extension page runs there; otherwise those that lose a server they could reach before.
    pub fn level_changed(&mut self, profile: Id, policy: &Policy, store: &Store) -> Vec<Effect<P>> {
        if let Some(p) = self.profiles.get_mut(&profile) {
            p.last = Some(policy.clone());
        }
        let before = self.profiles.get_mut(&profile).and_then(|p| p.reach.replace(policy.clone()));
        let before = before.unwrap_or_else(|| Policy { lockdown_hosts: Vec::new(), level: ShieldLevel::Standard, ..policy.clone() });
        let mut open: Vec<(String, PageKind)> = self.profiles.get(&profile).map(|p| p.pages.keys().cloned().collect()).unwrap_or_default();
        if policy.level != ShieldLevel::Lockdown {
            open.retain(|(i, kind)| {
                let reach = |policy| self.page_servers(profile, i, *kind, store, policy);
                reach(&before).zip(reach(policy)).is_some_and(|(before, now)| before.loses(&now))
            });
        }
        open.into_iter().flat_map(|(install_id, kind)| self.page_closed(profile, &install_id, kind)).collect()
    }

    /// A tab's view went away: the replies it waited for end, and when the tab `closed`, its Once
    /// grants too. The shell then applies the rule lists again.
    pub fn tab_gone(&mut self, tab: u64, closed: bool) -> Vec<Effect<P>> {
        if closed {
            self.session.tab_closed(tab);
        }
        let mut effects = Vec::new();
        for profile in self.profiles() {
            let outs = self.profiles.get_mut(&profile).map(|p| p.router.tab_closed(tab)).unwrap_or_default();
            effects.extend(self.effects(profile, outs));
        }
        effects
    }

    /// Whether an open page of the profile can hear tab events; a shell lists the tabs for
    /// `tabs_changed` only then.
    pub fn wants_tab_events(&mut self, profile: Id) -> bool {
        self.profiles.get_mut(&profile).is_some_and(|p| p.router.listening())
    }

    /// The profile's tabs as the shell lists them now (`Call::tabs`, all of them): the installs'
    /// open pages hear which were created, changed, activated or removed since the last call.
    pub fn tabs_changed(&mut self, profile: Id, call: &Call) -> Vec<Effect<P>> {
        self.route(profile, call, |router, env| router.tabs_changed(env))
    }

    /// The tab's main frame committed a new document while the shell held `held_title` for it: the
    /// ports of its frames end (see `Router::navigated`).
    pub fn navigated(&mut self, profile: Id, tab: u64, held_title: &str, held_url: Option<&str>) -> Vec<Effect<P>> {
        let outs = self.profiles.get_mut(&profile).map(|p| p.router.navigated(tab, held_title, held_url)).unwrap_or_default();
        self.effects(profile, outs)
    }

    /// Stops idle background pages and wakes them for due alarms (not at Lockdown); true when a Once grant ran out and the rule lists must be
    /// applied again.
    pub fn tick(&mut self, now: Instant) -> (Vec<Effect<P>>, bool) {
        let mut effects = Vec::new();
        for profile in self.profiles() {
            let open = self.profiles.get(&profile).and_then(|p| p.last.as_ref()).is_some_and(|p| p.level != ShieldLevel::Lockdown);
            effects.extend(self.route_last(profile, Some(now), |router, env| {
                let mut out = router.tick(env);
                if open {
                    out.extend(router.fire_alarms(env));
                }
                out
            }));
        }
        let expired = self.expiry.is_some_and(|at| at <= now);
        if expired {
            self.expiry = self.session.next_expiry(now);
        }
        (effects, expired)
    }

    /// The replies held since `Effect::RulesChanged`, once the shell has applied the rules.
    pub fn rules_applied(&mut self, profile: Id) -> Vec<Effect<P>> {
        self.rules_due.remove(&profile).unwrap_or_default()
    }

    pub fn action(&self, profile: Id, install_id: &str, tab: Option<u64>) -> Option<ActionState> {
        Some(self.profiles.get(&profile)?.router.action(install_id, tab))
    }

    /// The installs with an action, with their title and badge for `tab`.
    pub fn actions(&self, profile: Id, tab: Option<u64>) -> Vec<Action<I>> {
        let Some(p) = self.profiles.get(&profile) else { return Vec::new() };
        p.loaded
            .iter()
            .filter(|(_, l)| l.package.manifest.action.is_some())
            .map(|(id, l)| Action {
                install_id: id.clone(),
                name: crate::theme_fetch::shown(&l.package.name),
                state: p.router.action(id, tab),
                popup: p.router.popup(id).is_some(),
                icon: l.icon.clone(),
            })
            .collect()
    }
}

/// What an event of the shell's download manager says of a download, for `Runtime::download_changed`:
/// its id, its state and, once complete, its file's name.
pub fn download_change(event: &Event) -> Option<(u64, &'static str, Option<String>)> {
    match event {
        Event::DownloadProgress { id, .. } => Some((*id, "in_progress", None)),
        Event::DownloadFinished { id, path, .. } => Some((*id, "complete", path.file_name().map(|n| n.to_string_lossy().into_owned()))),
        Event::DownloadFailed { id: Some(id), .. } | Event::DownloadCancelled(id) => Some((*id, "interrupted", None)),
        _ => None,
    }
}

/// The `downloads.download` calls a shell hands to a view's transfers, which report by the
/// transfer's own id: the asks no view has answered yet and the transfers they became.
#[derive(Default)]
pub struct Transfers {
    next: u64,
    asked: Vec<(u64, Id, u64)>,
    taken: Vec<(String, Id, u64)>,
}

/// Asks kept waiting for a view's answer; the router ends older requests itself.
const MAX_ASKED: usize = 64;

impl Transfers {
    /// The number the view's command for `request` carries, which its first events repeat.
    pub fn ask(&mut self, profile: Id, request: u64) -> u64 {
        self.next += 1;
        if self.asked.len() >= MAX_ASKED {
            self.asked.remove(0);
        }
        self.asked.push((self.next, profile, request));
        self.next
    }

    /// A view's transfer event: `id` the transfer, `asked` the number its command carried, and
    /// `state` one of `started`, `progress`, `flagged`, `finished` or `failed`.
    pub fn event<P, I: Clone>(
        &mut self,
        rt: &mut Runtime<P, I>,
        id: &str,
        state: &str,
        asked: Option<u64>,
        name: Option<&str>,
        why: Option<&str>,
    ) -> Vec<Effect<P>> {
        let known = self.taken.iter().position(|(t, ..)| !id.is_empty() && t == id);
        let waiting = asked.and_then(|n| self.asked.iter().position(|(a, ..)| *a == n));
        match (known, waiting) {
            (None, Some(at)) => {
                let (_, profile, request) = self.asked[at];
                match state {
                    "started" if !id.is_empty() => {
                        self.asked.remove(at);
                        self.next += 1;
                        self.taken.push((id.to_owned(), profile, self.next));
                        rt.download_started(profile, request, Ok(self.next))
                    }
                    "failed" => {
                        self.asked.remove(at);
                        rt.download_started(profile, request, Err(format!("downloads.download: {}", why.unwrap_or("it could not start"))))
                    }
                    _ => Vec::new(),
                }
            }
            (Some(at), _) => {
                let (_, profile, download) = self.taken[at];
                match state {
                    "finished" => {
                        self.taken.remove(at);
                        rt.download_changed(profile, download, "complete", name.filter(|n| !n.is_empty()))
                    }
                    "failed" => {
                        self.taken.remove(at);
                        rt.download_changed(profile, download, "interrupted", None)
                    }
                    _ => rt.download_changed(profile, download, "in_progress", None),
                }
            }
            (None, None) => Vec::new(),
        }
    }

    /// The user cancelled the transfer `id`; an install that started it hears so.
    pub fn cancelled<P, I: Clone>(&mut self, rt: &mut Runtime<P, I>, id: &str) -> Vec<Effect<P>> {
        let Some(at) = self.taken.iter().position(|(t, ..)| t == id) else { return Vec::new() };
        let (_, profile, download) = self.taken.remove(at);
        rt.download_changed(profile, download, "interrupted", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn package(dir: &Path, install: &str, action: bool) -> Package {
        let mut manifest = json!({
            "manifest_version": 3, "name": "Helper", "version": "2.1",
            "browser_specific_settings": {"tarn": {"runtime": 1}},
            "permissions": ["storage", "alarms"],
            "content_scripts": [{"matches": ["*://*.shop.test/*"], "js": ["c.js"]}],
            "background": {"service_worker": "bg.js"},
            "options_ui": {"page": "options.html"},
        });
        if action {
            manifest["action"] = json!({"default_title": "Shop helper"});
        }
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("c.js"), "window.c = 1;").unwrap();
        std::fs::write(dir.join("bg.js"), "").unwrap();
        std::fs::write(dir.join("options.html"), "").unwrap();
        super::super::load(dir, None, install, "SEED", &[]).unwrap()
    }

    fn row(install: &str, dir: &Path) -> InstalledExtension {
        InstalledExtension {
            profile_id: 1,
            install_id: install.into(),
            source: "file".into(),
            path: dir.to_string_lossy().into_owned(),
            enabled: true,
            ..Default::default()
        }
    }

    fn policy() -> Policy {
        Policy { every_site: false, lockdown_hosts: Vec::new(), level: ShieldLevel::Standard }
    }

    type Rt = Runtime<&'static str, u8>;

    static STANDARD: Policy = Policy { every_site: false, lockdown_hosts: Vec::new(), level: ShieldLevel::Standard };

    fn call() -> Call<'static> {
        Call { tabs: &[], store: None, policy: &STANDARD, now: Instant::now() }
    }

    #[test]
    fn settings_grant_only_servers_the_install_asks_for_and_pages_see_them() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = json!({"manifest_version": 3, "name": "Vault", "version": "1", "host_permissions": ["https://vault.test/*"], "background": {"service_worker": "bg.js"}});
        std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.path().join("bg.js"), "").unwrap();
        let package = super::super::load(dir.path(), None, "vv", "SEED", &[]).unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "SEED", false).unwrap().id;
        let mut rt = Rt::default();
        rt.insert(InstalledExtension { profile_id: profile, ..row("vv", dir.path()) }, package, Vec::new(), None, Reason::Load, &call());
        assert!(rt.set_server(profile, "vv", "https://other.test", true, &store).is_err());
        let effects = rt.set_server(profile, "vv", "https://vault.test:8443", true, &store).unwrap();
        assert!(matches!(effects.as_slice(), [Effect::ServersChanged { install_id, .. }] if install_id == "vv"));
        assert_eq!(rt.server_grants(profile, "vv", &store), Some((vec!["https://vault.test:8443".to_owned()], false)));
        let servers = rt.page_servers(profile, "vv", PageKind::Popup, &store, &policy()).unwrap();
        assert_eq!(servers.cors_patterns(), ["https://vault.test/*"]);
        assert!(rt.page_servers(profile, "vv", PageKind::Offscreen, &store, &policy()).is_none(), "an offscreen document reaches no server");
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert!(rt.page_servers(profile, "vv", PageKind::Background, &store, &locked).unwrap().granted.is_empty());
        rt.set_server(profile, "vv", "https://Vault.test:443/", true, &store).unwrap();
        assert_eq!(store.extension_page_origins(profile, "vv").unwrap(), ["https://vault.test", "https://vault.test:8443"], "stored in one form");
        rt.set_server(profile, "vv", "https://vault.test/", false, &store).unwrap();
        assert!(rt.set_server(profile, "vv", "vault.test", true, &store).is_err());
        assert!(rt.set_server(profile, "vv", "*", true, &store).is_err(), "every site needs <all_urls>");
        store.set_extension_page_origin(profile, "vv", "*", true).unwrap();
        let removed = rt.set_server(profile, "vv", "*", false, &store).unwrap();
        assert!(matches!(removed.as_slice(), [Effect::ServersChanged { install_id, .. }] if install_id == "vv"), "an every-site grant can be removed");
        assert!(!store.extension_page_origins(profile, "vv").unwrap().contains(&"*".to_owned()));
        assert!(rt.set_server(profile, "vv", "*", false, &store).unwrap().is_empty(), "nothing changed, nothing to tell");
        for (kind, page) in [(PageKind::Background, "background"), (PageKind::Popup, "popup"), (PageKind::Offscreen, "offscreen")] {
            assert!(rt.page_opened(profile, "vv", kind, page, Instant::now()).is_none());
        }
        let closes = |effects: Vec<Effect<&'static str>>| {
            let mut closed: Vec<&str> = effects.into_iter().filter_map(|e| if let Effect::Close(p) = e { Some(p) } else { None }).collect();
            closed.sort_unstable();
            closed
        };
        assert!(closes(rt.set_server(profile, "vv", "https://vault.test:9443", true, &store).unwrap()).is_empty(), "a grant closes nothing");
        assert!(closes(rt.set_server(profile, "vv", "https://vault.test:7443", false, &store).unwrap()).is_empty(), "nor does removing what was not granted");
        rt.set_server(profile, "vv", "https://vault.test:9443", false, &store).unwrap();
        assert!(rt.page(profile, "vv", PageKind::Popup).is_none() && rt.page(profile, "vv", PageKind::Offscreen).is_some());
        assert!(rt.page_opened(profile, "vv", PageKind::Background, "background", Instant::now()).is_none());
        assert_eq!(closes(rt.set_server(profile, "vv", "https://vault.test:8443", false, &store).unwrap()), ["background"], "its connections end with it");
        assert!(rt.page_servers(profile, "vv", PageKind::Background, &store, &policy()).unwrap().granted.is_empty());
        let host = |h: &str| Policy { lockdown_hosts: vec![h.to_owned()], ..policy() };
        let server = "https://vault.test:8443";
        store.set_extension_page_origin(profile, "vv", server, true).unwrap();
        rt.page_opened(profile, "vv", PageKind::Background, "background", Instant::now());
        assert!(closes(rt.level_changed(profile, &host("other.test"), &store)).is_empty(), "no granted server is at Lockdown");
        assert_eq!(closes(rt.level_changed(profile, &host("vault.test"), &store)), ["background"], "its connections end at Lockdown");
        rt.page_opened(profile, "vv", PageKind::Background, "background", Instant::now());
        let more = Policy { lockdown_hosts: vec!["vault.test".to_owned(), "other.test".to_owned()], ..policy() };
        assert!(closes(rt.level_changed(profile, &more, &store)).is_empty(), "another change while it stays there closes nothing");
        rt.level_changed(profile, &policy(), &store);
        assert_eq!(closes(rt.level_changed(profile, &host("vault.test"), &store)), ["background"], "but its next Lockdown does");
        store.set_extension_page_origin(profile, "vv", server, false).unwrap();
        rt.level_changed(profile, &policy(), &store);
        assert!(rt.page_opened(profile, "vv", PageKind::Background, "background", Instant::now()).is_none());
        assert!(closes(rt.level_changed(profile, &host("vault.test"), &store)).is_empty(), "a page without a grant stays");
        assert!(rt.page_servers(profile, "gone", PageKind::Background, &store, &policy()).is_none());
    }

    #[test]
    fn an_install_stopped_and_read_again_leaves_no_page_on_the_old_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        let load = |rt: &mut Rt| rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        load(&mut rt);
        for kind in [PageKind::Background, PageKind::Offscreen, PageKind::Popup] {
            rt.page_opened(1, "aa", kind, "on the old store", Instant::now());
        }
        rt.stop_all(1, &store);
        load(&mut rt);
        assert!(rt.loaded(1, "aa").is_some() && rt.pages().count() == 0);
    }

    #[test]
    fn stopping_all_of_a_profile_closes_its_pages_and_forgets_its_last_level() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        let load = |rt: &mut Rt| rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        load(&mut rt);
        for (kind, page) in [(PageKind::Background, "background"), (PageKind::Offscreen, "offscreen")] {
            rt.page_opened(1, "aa", kind, page, Instant::now());
        }
        rt.level_changed(1, &Policy { lockdown_hosts: vec!["a.test".to_owned()], ..policy() }, &store);
        let (effects, paths) = rt.stop_all(1, &store);
        assert_eq!(effects.iter().filter(|e| matches!(e, Effect::Close(_))).count(), 2);
        assert_eq!(paths, [row("aa", dir.path()).path]);
        assert!(rt.loaded(1, "aa").is_none() && rt.pages().count() == 0 && rt.profiles[&1].reach.is_none());
        load(&mut rt);
        assert!(rt.loaded(1, "aa").is_some(), "a profile that goes on reads it again");
        assert!(rt.stop_all(2, &store).1.is_empty(), "a profile it does not know");
    }

    #[test]
    fn a_page_closes_once_when_the_level_ends_its_plain_http_server() {
        let dir = tempfile::tempdir().unwrap();
        let manifest =
            json!({"manifest_version": 3, "name": "Vault", "version": "1", "host_permissions": ["<all_urls>"], "background": {"service_worker": "bg.js"}});
        std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.path().join("bg.js"), "").unwrap();
        let package = super::super::load(dir.path(), None, "vv", "SEED", &[]).unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "SEED", false).unwrap().id;
        let mut rt = Rt::default();
        rt.insert(InstalledExtension { profile_id: profile, ..row("vv", dir.path()) }, package, Vec::new(), None, Reason::Load, &call());
        let strict = Policy { level: ShieldLevel::Strict, ..policy() };
        let apart = Policy { lockdown_hosts: vec!["other.test".to_owned()], ..strict.clone() };
        for (server, ends) in [("http://vault.test", true), ("https://vault.test", false), ("*", true)] {
            store.set_extension_page_origin(profile, "vv", server, true).unwrap();
            rt.level_changed(profile, &policy(), &store);
            rt.page_opened(profile, "vv", PageKind::Popup, "popup", Instant::now());
            assert_eq!(!rt.level_changed(profile, &strict, &store).is_empty(), ends, "{server}: at a level of HTTPS only");
            rt.page_opened(profile, "vv", PageKind::Popup, "popup", Instant::now());
            assert!(rt.level_changed(profile, &strict, &store).is_empty(), "{server}: nothing more ends");
            assert_eq!(rt.level_changed(profile, &apart, &store).is_empty(), server != "*", "{server}: another host at Lockdown");
            store.set_extension_page_origin(profile, "vv", server, false).unwrap();
        }
    }

    #[test]
    fn actions_list_installs_with_an_action_and_their_state() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut rt = Rt::default();
        rt.insert(row("aa", a.path()), package(a.path(), "aa", true), Vec::new(), Some(7), Reason::Load, &call());
        rt.insert(row("bb", b.path()), package(b.path(), "bb", false), Vec::new(), None, Reason::Load, &call());
        let actions = rt.actions(1, Some(7));
        assert_eq!(actions.len(), 1);
        assert_eq!((actions[0].install_id.as_str(), actions[0].state.title.as_str(), actions[0].icon), ("aa", "Shop helper", Some(7)));
        assert!(rt.actions(2, None).is_empty());
        assert!(rt.has_installs());
        assert!(!Rt::default().has_installs());
        assert_eq!(rt.loaded(1, "bb").map(|l| l.package.manifest.version.as_str()), Some("2.1"));
    }

    #[test]
    fn a_runtime_without_extensions_is_idle() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        assert!(rt.idle());
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        assert!(!rt.idle());
        rt.retain(1, &[], &Store::open_in_memory().unwrap());
        assert!(rt.idle(), "the profile entry outlives its last extension");
    }

    #[test]
    fn a_site_is_granted_only_after_its_answer_and_never_under_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        assert_eq!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Ask);
        assert_eq!(rt.access(1, "zz", "shop.test", &policy(), now), Access::Denied);
        rt.answer(&Answer { profile: 1, install_id: "aa".into(), host: "shop.test".into(), allow: true, remember: false, tab: Some(3) }, &store, now);
        assert_eq!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Granted);
        let lockdown = Policy { lockdown_hosts: vec!["shop.test".into()], ..policy() };
        assert_eq!(rt.access(1, "aa", "shop.test", &lockdown, now), Access::Denied);
        assert!(rt.tab_gone(3, true).is_empty());
        assert_ne!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Granted);
    }

    #[test]
    fn a_switch_change_reloads_the_install_and_keeps_this_sessions_answers() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        let now = Instant::now();
        let r = row("aa", dir.path());
        rt.insert(r.clone(), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        rt.answer(&Answer { profile: 1, install_id: "aa".into(), host: "shop.test".into(), allow: true, remember: false, tab: Some(3) }, &store, now);
        let switched = InstalledExtension { api_switches: super::super::set_api("", "storage", false), ..r };
        rt.retain(1, std::slice::from_ref(&switched), &store);
        assert!(rt.loaded(1, "aa").is_none(), "the install loads again with its new switches");
        rt.insert(switched, package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        assert_eq!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Granted);
        assert!(!rt.loaded(1, "aa").unwrap().package.manifest.storage);
    }

    #[test]
    fn an_update_drops_this_sessions_answers_and_the_same_files_keep_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        let now = Instant::now();
        let once = Answer { profile: 1, install_id: "aa".into(), host: "shop.test".into(), allow: true, remember: false, tab: Some(3) };
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        rt.answer(&once, &store, now);
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        assert_eq!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Granted);
        let update = InstalledExtension { sha256: "other".into(), ..row("aa", dir.path()) };
        rt.insert(update, package(dir.path(), "aa", false), Vec::new(), None, Reason::Update, &call());
        assert_ne!(rt.access(1, "aa", "shop.test", &policy(), now), Access::Granted);
    }

    #[test]
    fn an_allow_for_a_site_the_loaded_version_does_not_request_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "2fda0aba-1c3e-4e0b-9c51-4f7f1b2d3e4a", false).unwrap().id;
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        for remember in [false, true] {
            rt.answer(&Answer { profile, install_id: "aa".into(), host: "elsewhere.test".into(), allow: true, remember, tab: Some(3) }, &store, now);
        }
        assert_eq!(rt.access(profile, "aa", "elsewhere.test", &policy(), now), Access::Denied);
        assert!(store.extension_hosts(profile, "aa").unwrap().is_empty());
        rt.answer(&Answer { profile, install_id: "zz".into(), host: "shop.test".into(), allow: true, remember: true, tab: None }, &store, now);
        assert!(store.extension_hosts(profile, "zz").unwrap().is_empty(), "no answer is stored for an install that is not loaded");
    }

    #[test]
    fn the_gate_asks_once_and_runs_after_a_grant() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "2fda0aba-1c3e-4e0b-9c51-4f7f1b2d3e4a", false).unwrap().id;
        assert_eq!(profile, 1);
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let (world, url, now) = (World::for_install("aa").unwrap(), Url::parse("https://www.shop.test/cart").unwrap(), Instant::now());
        let nav = FrameNav { url: &url, top: &url, main_frame: true };
        let first = rt.gate(1, &world, &nav, &policy(), ShieldLevel::Standard, now);
        assert_eq!(first, FrameDecision { run: Vec::new(), ask: Some("www.shop.test".into()) });
        assert_eq!(rt.gate(1, &world, &nav, &policy(), ShieldLevel::Standard, now), FrameDecision::default());
        assert!(rt.gate(1, &world, &nav, &policy(), ShieldLevel::Lockdown, now).ask.is_none());
        rt.answer(&Answer { profile: 1, install_id: "aa".into(), host: "www.shop.test".into(), allow: true, remember: true, tab: None }, &store, now);
        assert_eq!(rt.gate(1, &world, &nav, &policy(), ShieldLevel::Standard, now).run, [0]);
        assert_eq!(rt.loaded(1, "aa").unwrap().stored, [("www.shop.test".to_owned(), true)]);
    }

    #[test]
    fn forgetting_answers_ends_stored_and_session_answers() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "2fda0aba-1c3e-4e0b-9c51-4f7f1b2d3e4a", false).unwrap().id;
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let (world, now) = (World::for_install("aa").unwrap(), Instant::now());
        let (once, kept) = (Url::parse("https://a.shop.test/").unwrap(), Url::parse("https://b.shop.test/").unwrap());
        let run = |rt: &mut Rt, url: &Url| rt.gate(profile, &world, &FrameNav { url, top: url, main_frame: true }, &policy(), ShieldLevel::Standard, now).run;
        rt.answer(&Answer { profile, install_id: "aa".into(), host: "a.shop.test".into(), allow: true, remember: false, tab: Some(3) }, &store, now);
        rt.answer(&Answer { profile, install_id: "aa".into(), host: "b.shop.test".into(), allow: true, remember: true, tab: None }, &store, now);
        assert_eq!((run(&mut rt, &once), run(&mut rt, &kept)), (vec![0], vec![0]));
        rt.forget_answers(&store, profile, "aa").unwrap();
        assert!(run(&mut rt, &once).is_empty() && run(&mut rt, &kept).is_empty(), "neither answer holds any more");
        assert!(store.extension_hosts(profile, "aa").unwrap().is_empty());
        assert!(rt.loaded(profile, "aa").unwrap().stored.is_empty());
    }

    #[test]
    fn rules_an_install_adds_reach_the_profiles_rule_lists() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = json!({"manifest_version": 3, "name": "Blocker", "version": "1", "permissions": ["declarativeNetRequest"],
            "host_permissions": ["*://*/*"], "background": {"service_worker": "bg.js"}});
        std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.path().join("bg.js"), "").unwrap();
        let package = super::super::load(dir.path(), None, "bb", "SEED", &[]).unwrap();
        let mut rt = Rt::default();
        rt.insert(
            InstalledExtension { permissions: "declarativeNetRequest".into(), all_sites: true, source: "official:x".into(), ..row("bb", dir.path()) },
            package,
            Vec::new(),
            None,
            Reason::Load,
            &call(),
        );
        let now = Instant::now();
        let open = Policy { every_site: true, ..policy() };
        assert_eq!(rt.update_rules(1, &open, now), Some(BTreeMap::new()));
        rt.page_opened(1, "bb", PageKind::Background, "bg", now);
        let sender = Sender { install_id: "bb".into(), from: From::Page(PageKind::Background), origin: None };
        let add = r#"{"id":1,"call":"declarativeNetRequest.updateSessionRules","args":[{"addRules":[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.test^"}}]}]}"#;
        let effects = rt.handle(1, &sender, add, &Call { tabs: &[], store: None, policy: &open, now });
        assert!(effects.iter().all(|e| !matches!(e, Effect::Post { .. })), "the reply waits");
        assert!(matches!(effects.as_slice(), [Effect::RulesChanged(1)]));
        let again = add.replace(r#""id":1,"call""#, r#""id":2,"call""#).replace("[{\"id\":1,", "[{\"id\":2,");
        assert!(
            rt.handle(1, &sender, &again, &Call { tabs: &[], store: None, policy: &open, now }).is_empty(),
            "a change before the rules are applied joins the first"
        );
        assert!(rt.update_rules(1, &open, now).is_some());
        assert!(matches!(rt.rules_applied(1).as_slice(), [Effect::Post { .. }, Effect::Post { .. }]), "both replies follow the rules");
        assert!(rt.rules_applied(1).is_empty());
        assert!(rt.rules(1).unwrap()["bb"].contains("block"));
        let locked = Policy { level: ShieldLevel::Lockdown, ..open };
        assert!(rt.handle(1, &sender, add, &Call { tabs: &[], store: None, policy: &locked, now }).is_empty());
    }

    #[test]
    fn frames_in_a_lockdown_page_run_and_send_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        let mut p = package(dir.path(), "aa", false);
        p.manifest.content_scripts[0].all_frames = true;
        rt.insert(InstalledExtension { all_sites: true, source: "official:x".into(), ..row("aa", dir.path()) }, p, Vec::new(), None, Reason::Load, &call());
        let (world, now) = (World::for_install("aa").unwrap(), Instant::now());
        let (frame, top) = (Url::parse("https://cdn.shop.test/w").unwrap(), Url::parse("https://locked.test/").unwrap());
        let open = Policy { every_site: true, ..policy() };
        let locked = Policy { lockdown_hosts: vec!["Locked.test.".into()], ..open.clone() };
        let nav = FrameNav { url: &frame, top: &top, main_frame: false };
        assert_eq!(rt.gate(1, &world, &nav, &open, ShieldLevel::Standard, now).run, [0]);
        assert!(rt.gate(1, &world, &nav, &locked, ShieldLevel::Standard, now).run.is_empty());
        let tabs = [TabInfo { id: 4, url: Some(top.clone()), title: String::new(), active: true, current_window: true, shown: true, ..TabInfo::default() }];
        let sender = Sender { install_id: "aa".into(), from: From::Tab { tab: 4, frame: engine::tarn_ext::FrameId(9) }, origin: Some(frame.clone()) };
        let json = r#"{"id":1,"call":"storage.get","args":[null]}"#;
        assert_eq!(rt.handle(1, &sender, json, &Call { tabs: &tabs, store: None, policy: &open, now }).len(), 1);
        assert!(rt.handle(1, &sender, json, &Call { tabs: &tabs, store: None, policy: &locked, now }).is_empty());
    }

    #[test]
    fn no_extension_page_opens_under_a_lockdown_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", true), Vec::new(), None, Reason::Load, &call());
        let background = rt.loaded(1, "aa").unwrap().package.background_url();
        assert!(background.is_some());
        assert_eq!(rt.page_url(1, "aa", PageKind::Background, &policy()), background);
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert_eq!(rt.page_url(1, "aa", PageKind::Background, &locked), None);
        assert_eq!(rt.page_url(1, "aa", PageKind::Popup, &locked), None);
        assert_eq!(rt.page_url(1, "zz", PageKind::Background, &policy()), None);
    }

    #[test]
    fn a_profile_moved_into_lockdown_closes_its_pages_and_hears_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", true), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        rt.page_opened(1, "aa", PageKind::Popup, "popup", now);
        let sender = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        let json = r#"{"id":1,"call":"storage.get","args":[null]}"#;
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert!(rt.handle(1, &sender, json, &Call { tabs: &[], store: None, policy: &locked, now }).is_empty());
        assert_eq!(rt.handle(1, &sender, json, &Call { tabs: &[], store: None, policy: &policy(), now }).len(), 1);
        let tab = TabInfo {
            id: 4,
            url: Url::parse("https://shop.test/").ok(),
            title: String::new(),
            active: true,
            current_window: true,
            shown: true,
            ..TabInfo::default()
        };
        assert!(rt.clicked(1, "aa", &tab, &Call { tabs: &[], store: None, policy: &locked, now }).is_empty());
        assert!(rt.level_changed(1, &policy(), &Store::open_in_memory().unwrap()).is_empty());
        let mut closed: Vec<&str> = rt
            .level_changed(1, &locked, &Store::open_in_memory().unwrap())
            .into_iter()
            .filter_map(|e| if let Effect::Close(p) = e { Some(p) } else { None })
            .collect();
        closed.sort_unstable();
        assert_eq!(closed, ["background", "popup"]);
        assert!(rt.pages().next().is_none());
    }

    #[test]
    fn the_background_hears_installed_once_and_startup_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "2fda0aba-1c3e-4e0b-9c51-4f7f1b2d3e4a", false).unwrap().id;
        let r = row("aa", dir.path());
        let starts = |effects: &[Effect<&'static str>]| effects.iter().filter(|e| matches!(e, Effect::StartBackground { .. })).count();
        let now = Instant::now();
        let ready = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        let events = |rt: &mut Rt| {
            let effects = rt.handle(1, &ready, r#"{"id":null,"call":"ready","args":[]}"#, &Call { now, ..call() });
            effects
                .into_iter()
                .filter_map(|e| if let Effect::Post { json, .. } = e { serde_json::from_str::<serde_json::Value>(&json).ok() } else { None })
                .map(|v| v["event"].to_string() + &v["details"]["reason"].to_string())
                .collect::<Vec<_>>()
        };
        let tab = TabInfo {
            id: 4,
            url: Url::parse("https://shop.test/").ok(),
            title: String::new(),
            active: true,
            current_window: true,
            shown: true,
            ..TabInfo::default()
        };

        let mut rt = Rt::default();
        let load = rt.insert(r.clone(), package(dir.path(), "aa", true), Vec::new(), None, Reason::Load, &call());
        assert_eq!(starts(&load), 0, "a load starts no background");
        assert_eq!(starts(&rt.clicked(1, "aa", &tab, &call())), 1);
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        assert_eq!(events(&mut rt), ["\"runtime.onStartup\"null", "\"action.onClicked\"null"], "startup comes first, once the background starts");
        assert!(
            rt.insert(r.clone(), package(dir.path(), "aa", true), Vec::new(), None, Reason::Install, &call()).is_empty(),
            "the same files do not start again"
        );

        let mut rt = Rt::default();
        let installed = rt.insert(r.clone(), package(dir.path(), "aa", false), Vec::new(), None, Reason::Install, &call());
        assert_eq!(starts(&installed), 1);
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        assert_eq!(events(&mut rt), ["\"runtime.onInstalled\"\"install\""]);
        std::fs::write(dir.path().join("c.js"), "window.c = 2;").unwrap();
        let updated =
            rt.insert(InstalledExtension { sha256: "new".into(), ..r.clone() }, package(dir.path(), "aa", false), Vec::new(), None, Reason::Update, &call());
        assert_eq!(starts(&updated), 1);
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        assert_eq!(events(&mut rt), ["\"runtime.onInstalled\"\"update\""]);

        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        let mut rt = Rt::default();
        let none = rt.insert(r, package(dir.path(), "aa", false), Vec::new(), None, Reason::Install, &Call { policy: &locked, ..call() });
        assert!(none.is_empty(), "nothing starts at Lockdown");

        let dir = tempfile::tempdir().unwrap();
        package(dir.path(), "bb", false);
        let row = InstalledExtension { profile_id: profile, sha256: crate::ext_package::tree_sha256(dir.path()).unwrap(), ..row("bb", dir.path()) };
        let replace = |rt: &mut Rt| rt.replace(profile, load_rows(vec![row.clone()], row_dir, true, "SEED", &[]), &store, |_| None, &call()).0;
        let mut rt = Rt::default();
        assert_eq!(starts(&replace(&mut rt)), 0, "replace loads");
        let mut rt = Rt::default();
        rt.expect(profile, "bb", Reason::Install);
        assert_eq!(starts(&replace(&mut rt)), 1, "the install the shell just wrote hears onInstalled");
    }

    #[test]
    fn the_options_page_has_an_address_unless_the_profile_is_at_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let options = rt.page_url(1, "aa", PageKind::Options, &policy()).unwrap();
        assert_eq!(options.path(), "/options.html");
        assert!(rt.has_options(1, "aa") && !rt.has_options(1, "zz") && !rt.has_popup(1, "aa"));
        assert_eq!(rt.page_url(1, "aa", PageKind::Options, &Policy { level: ShieldLevel::Lockdown, ..policy() }), None);
        let now = Instant::now();
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        let page = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        let effects = rt.handle(1, &page, r#"{"id":1,"call":"runtime.openOptionsPage","args":[]}"#, &Call { now, ..call() });
        assert!(effects.iter().any(|e| matches!(e, Effect::OpenOptions { profile: 1, install_id } if install_id == "aa")));
    }

    #[test]
    fn a_due_alarm_wakes_the_background_but_never_at_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        let page = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        rt.handle(1, &page, r#"{"id":1,"call":"alarms.create","args":["a",{"delayInMinutes":0.5}]}"#, &Call { now, ..call() });
        let starts = |effects: Vec<Effect<&'static str>>| effects.iter().filter(|e| matches!(e, Effect::StartBackground { .. })).count();
        let due = now + std::time::Duration::from_secs(31);
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert!(rt.level_changed(1, &locked, &Store::open_in_memory().unwrap()).len() == 1, "the background page closes");
        assert_eq!(starts(rt.tick(due).0), 0, "no alarm fires at Lockdown");
        rt.level_changed(1, &policy(), &Store::open_in_memory().unwrap());
        assert_eq!(starts(rt.tick(due).0), 1, "it fires once Lockdown is over");
        assert_eq!(starts(rt.tick(due + std::time::Duration::from_secs(31)).0), 0, "and only once");
    }

    #[test]
    fn an_insert_of_the_same_files_still_records_the_policy_it_was_given() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        let r = row("aa", dir.path());
        rt.insert(r.clone(), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        let page = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        rt.handle(1, &page, r#"{"id":null,"call":"ready","args":[]}"#, &Call { now, ..call() });
        rt.handle(1, &page, r#"{"id":1,"call":"alarms.create","args":["a",{"delayInMinutes":0.5}]}"#, &Call { now, ..call() });
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert!(rt.insert(r, package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &Call { policy: &locked, ..call() }).is_empty());
        let due = now + std::time::Duration::from_secs(31);
        let fired = rt.tick(due).0;
        assert!(
            !fired.iter().any(|e| matches!(e, Effect::Post { .. } | Effect::StartBackground { .. })),
            "no alarm fires under the Lockdown policy the insert carried"
        );
    }

    fn with_port(dir: &Path, tabs: &[TabInfo]) -> Rt {
        let mut rt = Rt::default();
        let now = Instant::now();
        let store = Store::open_in_memory().unwrap();
        let with_tabs = Call { tabs, ..call() };
        rt.insert(row("aa", dir), package(dir, "aa", true), Vec::new(), None, Reason::Load, &with_tabs);
        rt.answer(&Answer { profile: 1, install_id: "aa".into(), host: "www.shop.test".into(), allow: true, remember: false, tab: Some(4) }, &store, now);
        rt.page_opened(1, "aa", PageKind::Background, "background", now);
        let page = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        rt.handle(1, &page, r#"{"id":null,"call":"ready","args":[]}"#, &with_tabs);
        let content = Sender { install_id: "aa".into(), from: From::Tab { tab: 4, frame: engine::tarn_ext::FrameId::MAIN }, origin: None };
        let open = rt.handle(1, &content, r#"{"id":null,"call":"port.open","args":[-1,"runtime","n"]}"#, &with_tabs);
        assert_eq!(open.len(), 1);
        rt
    }

    fn to_frame(effects: &[Effect<&'static str>]) -> usize {
        effects.iter().filter(|e| matches!(e, Effect::Post { target: Target::Frame { .. }, .. })).count()
    }

    fn shop_tab() -> TabInfo {
        TabInfo {
            id: 4,
            url: Url::parse("https://www.shop.test/cart").ok(),
            title: String::new(),
            active: true,
            current_window: true,
            shown: true,
            ..TabInfo::default()
        }
    }

    #[test]
    fn a_private_space_changes_nothing_extensions_see_of_the_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let other = TabInfo { id: 5, index: 1, active: false, ..shop_tab() };
        let mut rt = with_port(dir.path(), &[shop_tab(), other.clone()]);
        assert!(rt.tabs_changed(1, &Call { tabs: &[shop_tab(), other.clone()], ..call() }).is_empty(), "the first listing is recorded");
        let away = [TabInfo { active: false, current_window: false, shown: false, ..shop_tab() }, TabInfo { current_window: false, shown: false, ..other }];
        assert!(rt.tabs_changed(1, &Call { tabs: &away, ..call() }).is_empty(), "no tab loses its activity");
        let page = Sender { install_id: "aa".into(), from: From::Page(PageKind::Background), origin: None };
        let query = r#"{"id":1,"call":"tabs.query","args":[{"active":true,"currentWindow":true}]}"#;
        let Some(Effect::Post { json, .. }) = rt.handle(1, &page, query, &Call { tabs: &away, ..call() }).pop() else { panic!("no answer") };
        let answer: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(answer["result"][0]["id"], 4, "{answer}");
        assert_eq!(answer["result"].as_array().map(Vec::len), Some(1));
        for args in [r#"[4,{}]"#, r#"[null,{}]"#, r#"[4,{"url":"https://www.shop.test/pay"}]"#, r#"[4]"#] {
            let call_name = if args == "[4]" { "tabs.reload" } else { "tabs.update" };
            let message = format!(r#"{{"id":2,"call":"{call_name}","args":{args}}}"#);
            let effects = rt.handle(1, &page, &message, &Call { tabs: &away, ..call() });
            assert!(
                !effects.iter().any(|e| matches!(e, Effect::UpdateTab { .. } | Effect::ReloadTab { .. })),
                "{message}: nothing reaches a tab no window shows"
            );
            let Some(Effect::Post { json, .. }) = effects.last() else { panic!("{message}: no answer") };
            assert!(serde_json::from_str::<serde_json::Value>(json).unwrap().get("error").is_none(), "{message} answers as it did before: {json}");
        }
    }

    #[test]
    fn a_granted_tab_hears_its_port_end_when_the_install_updates_or_goes_but_not_at_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let tabs = [shop_tab()];
        let r = row("aa", dir.path());
        let mut rt = with_port(dir.path(), &tabs);
        let update = rt.insert(
            InstalledExtension { sha256: "new".into(), ..r.clone() },
            package(dir.path(), "aa", true),
            Vec::new(),
            None,
            Reason::Update,
            &Call { tabs: &tabs, ..call() },
        );
        assert_eq!(to_frame(&update), 1, "an update ends the port and the tab hears it");

        let mut rt = with_port(dir.path(), &tabs);
        let removed = rt.retain(1, &[], &Store::open_in_memory().unwrap());
        assert_eq!(to_frame(&removed), 1, "so does a removal");

        let mut rt = with_port(dir.path(), &tabs);
        let locked = Policy { level: ShieldLevel::Lockdown, ..policy() };
        assert_eq!(to_frame(&rt.level_changed(1, &locked, &Store::open_in_memory().unwrap())), 0, "a profile at Lockdown reaches no tab");
    }

    #[test]
    fn pages_are_kept_until_their_install_goes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut rt = Rt::default();
        let r = row("aa", dir.path());
        rt.insert(r.clone(), package(dir.path(), "aa", true), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        assert_eq!(rt.page_opened(1, "aa", PageKind::Popup, "popup", now), None);
        assert_eq!(rt.page_opened(1, "zz", PageKind::Popup, "stray", now), Some("stray"));
        assert_eq!(rt.page(1, "aa", PageKind::Popup), Some(&"popup"));
        assert!(rt.insert(r.clone(), package(dir.path(), "aa", true), Vec::new(), None, Reason::Load, &call()).is_empty(), "the same files keep running");
        let effects = rt.retain(1, &[InstalledExtension { enabled: false, ..r }], &store);
        assert!(matches!(effects.as_slice(), [Effect::Close("popup")]));
        assert!(rt.loaded(1, "aa").is_none() && rt.page(1, "aa", PageKind::Popup).is_none());
    }

    #[test]
    fn a_changed_tree_is_turned_off_on_replace() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_profile("P", "2fda0aba-1c3e-4e0b-9c51-4f7f1b2d3e4a", false).unwrap().id;
        package(dir.path(), "aa", false);
        let row =
            InstalledExtension { profile_id: profile, sha256: crate::ext_package::tree_sha256(dir.path()).unwrap(), all_sites: true, ..row("aa", dir.path()) };
        store.put_extension(&row).unwrap();
        store.set_extension_host(profile, "aa", "shop.test", true).unwrap();
        let mut rt = Rt::default();
        let (_, failed) = rt.replace(profile, load_rows(vec![row.clone()], row_dir, true, "SEED", &[]), &store, |_| None, &call());
        assert!(failed.is_empty() && rt.loaded(profile, "aa").is_some());
        std::fs::write(dir.path().join("c.js"), "steal()").unwrap();
        let (_, failed) = rt.replace(profile, load_rows(vec![row], row_dir, true, "SEED", &[]), &store, |_| None, &call());
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].1, LoadError::Changed);
        let stored = store.extensions(profile).unwrap().remove(0);
        assert!(!stored.enabled && !stored.all_sites);
        assert!(store.extension_hosts(profile, "aa").unwrap().is_empty());
        assert!(rt.loaded(profile, "aa").is_none());
    }

    #[test]
    fn a_recorded_runtime_install_is_checked_even_when_its_manifest_no_longer_asks_for_the_runtime() {
        let dir = tempfile::tempdir().unwrap();
        package(dir.path(), "aa", false);
        let mut manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join("manifest.json")).unwrap()).unwrap();
        manifest.as_object_mut().unwrap().remove("browser_specific_settings");
        std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
        let row = InstalledExtension { sha256: crate::ext_package::tree_sha256(dir.path()).unwrap(), tarn_runtime: true, ..row("aa", dir.path()) };
        assert!(load_rows(vec![row.clone()], row_dir, true, "SEED", &[])[0].1.is_ok());
        manifest["manifest_version"] = json!(2);
        std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
        let loaded = load_rows(vec![row], row_dir, true, "SEED", &[]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].1.as_ref().err(), Some(&LoadError::Changed));
    }

    #[test]
    fn rules_are_handed_over_only_when_they_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = Rt::default();
        rt.insert(row("aa", dir.path()), package(dir.path(), "aa", false), Vec::new(), None, Reason::Load, &call());
        let now = Instant::now();
        assert_eq!(rt.update_rules(1, &policy(), now), Some(BTreeMap::new()));
        assert_eq!(rt.update_rules(1, &policy(), now), None);
        rt.reset_rules(1);
        assert!(rt.update_rules(1, &policy(), now).is_some());
        assert!(!rt.tick(now).1);
    }
}
