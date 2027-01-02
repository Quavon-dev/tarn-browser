// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Extensions: a profile's installs are checked and loaded before its first page, then the core's
//! runtime (`browser_core::tarn_ext::runtime`) decides everything and this module carries it out.
//! Installing, updating and removing go through `browser_core::extensions::install`. Nothing here
//! runs in a private space or at Lockdown.
//!
//! macOS also runs packages Tarn's runtime does not cover, and extensions that come with apps, on
//! WebKit's own support ("classic" below), in WebKit tabs only.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use browser_core::extensions::install::{self, Offer, Pending, Replaced, Slot};
use browser_core::extensions::{EVERY_SITE_SETTING, Install, Step, Unpacked, every_site, every_site_setting, fetch_and_unpack, may_use, may_use_all_sites};
use browser_core::github::{Asset, Fetch};
use browser_core::tabs::TabKey;
use browser_core::tarn_ext::grants::Answer;
use browser_core::tarn_ext::load_hold::{self, LoadHolds};
use browser_core::tarn_ext::router::{From, Sender as Caller, TabInfo, Target};
use browser_core::tarn_ext::runtime::{self, Call, CookieOp, Effect, Policy, Reason, Runtime};
use browser_core::tarn_ext::{self as tarn, LoadError, Package, servers};
use browser_core::theme_fetch::{downloads_on, shown};
use engine::cookies::Cookie;
use engine::tarn_ext::{ExtensionView, FrameNav, Gate, MenuContext, PageKind, PageSpec, World};
use engine::{Event, Prompt};
use rune::{NativeView, Pixels, TextEdit, Tx};
use shield::ShieldLevel;
use store::{Id, InstalledExtension, WebEngine};
use url::Url;

use super::{Core, State};
use crate::native::extensions::{Enabled, Extension};
use crate::native::{ExtensionPage, FilterLists, PageHost};

type Rt = Runtime<ExtensionPage, Pixels>;
type Effects = Vec<Effect<ExtensionPage>>;

/// Written once by the store for a profile from before extensions had an "every site" switch.
const EVERY_SITE_NOTICE: &str = "extension_all_sites_notice";
/// The app extensions' switch for Bitwarden's native side (threat model S18); off by default.
const BITWARDEN: browser_core::prefs::Switch = browser_core::prefs::Switch { key: "extensions_bitwarden", default: false };
pub const DOWNLOADS_OFF: &str = "Extension downloads are off. Installing from a file still works.";
const WITHDRAWN: &str = "was withdrawn from the official catalog and was turned off.";
const NO_PAGE: &str =
    if cfg!(target_os = "macos") { "Show the toolbar to see the extension's page." } else { "Extensions are still starting. Try again in a moment." };
const TICK: Duration = Duration::from_secs(5);
/// How often open extension pages hear of tab changes.
const TABS_EVERY: Duration = Duration::from_millis(250);
/// The press that closes a popup must not open it again when it is let go.
const POPUP_RECLICK: Duration = Duration::from_millis(400);
/// Where a page of an extension without a button points: in from the window's right edge and top.
const OPTIONS_INSET: f64 = 16.0;
const OPTIONS_TOP: f64 = 48.0;

/// What the engine and the prompts report on the main thread, applied in the next `poll`.
pub enum Msg {
    Page {
        profile: Id,
        install: String,
        kind: PageKind,
        event: Event,
    },
    PageClosed {
        profile: Id,
        install: String,
        kind: PageKind,
    },
    Answered(Answer),
    CookiesRead {
        profile: Id,
        request: u64,
        jar: Vec<Cookie>,
    },
    CookieWritten {
        profile: Id,
        request: u64,
        result: Result<(), String>,
    },
    DownloadStarted {
        profile: Id,
        request: u64,
        result: Result<u64, String>,
    },
    DownloadChanged {
        profile: Id,
        download: u64,
        state: &'static str,
        filename: Option<String>,
    },
    MenuPicked {
        key: TabKey,
        install: String,
        id: String,
        ctx: MenuContext,
    },
    RulesCompiled {
        profile: Id,
        install: String,
        json: String,
        hold: Option<u64>,
        lists: Result<FilterLists, String>,
    },
    Apps(Vec<Extension>),
    /// WebKit read a checked install of the profile.
    Classic(InstalledExtension, Result<Extension, String>),
    /// WebKit read a package that waits for consent.
    ClassicOffer {
        generation: u64,
        slot: Slot,
        unpacked: Box<Unpacked>,
        read: Result<Extension, String>,
    },
    Removed(InstalledExtension),
    /// What the extensions of an emptied profile stored is gone.
    Emptied(Id),
    HostDecision(crate::native::extensions::HostDecision),
    /// An app's extension opens a web page: the store of its profile, the page and whether the
    /// window comes to the front.
    OpenTab(String, Url, bool),
}

/// What the worker threads report.
enum Work {
    Loaded(InstalledExtension, Result<Box<Package>, LoadError>),
    Hashed(InstalledExtension, Option<String>),
    Fetched { generation: u64, slot: Slot, got: Result<Got, String> },
    Catalog(Result<shield::catalog::Index, String>),
}

enum Got {
    Tarn(Box<Offer>),
    Classic(Box<Unpacked>),
    Choose(String, Vec<Asset>),
    Current,
}

/// What the engine's gates ask while a page navigates, without the shell's state at hand.
#[derive(Default)]
struct Shared {
    rt: RefCell<Rt>,
    /// Hosts the gate asked about, by tab, raised once the tab's page commits.
    asks: RefCell<HashMap<u64, Vec<(String, String)>>>,
}

/// An extension's question whether its own pages may reach servers.
pub struct Ask {
    profile: Id,
    request: u64,
    pub title: String,
    pub detail: String,
    since: Instant,
}

/// One row of Settings › Extensions.
pub struct Row {
    /// `None` for an app's extension never turned on in this profile.
    pub install: Option<String>,
    pub app: Option<PathBuf>,
    pub name: String,
    pub badge: String,
    pub permissions: Vec<String>,
    pub enabled: bool,
    pub icon: Option<Pixels>,
    /// Its own "every site" switch, where its source may have one and the global switch is off.
    pub all_sites: Option<bool>,
    pub options: bool,
    /// Only WebKit runs it.
    pub webkit_only: bool,
    pub apis: Vec<(&'static str, bool)>,
    /// The servers its own pages may reach, and whether it may be given every server.
    pub servers: Option<(Vec<String>, bool)>,
}

pub struct Extensions {
    shared: Rc<Shared>,
    queue: Rc<RefCell<Vec<Msg>>>,
    work: (Sender<Work>, Receiver<Work>),
    /// Profiles whose installs were read since launch.
    opened: HashSet<Id>,
    holds: LoadHolds<Id>,
    hold_until: Vec<(Instant, Id, u64)>,
    policies: HashMap<Id, (bool, Vec<String>, ShieldLevel)>,
    /// Paths whose tree hashed as their row says in this run.
    verified: HashSet<String>,
    checking: HashSet<String>,
    /// Installs the user just confirmed, and what their first start is told.
    fresh: HashMap<String, Reason>,
    /// App extensions turned back on by the user, whose changed bundle is accepted once.
    repin: HashSet<String>,
    /// Updates WebKit has not started yet, by install: the old version comes back if it does not.
    trials: HashMap<String, Replaced>,
    apps: Option<Vec<Extension>>,
    classic: HashMap<String, Extension>,
    icons: HashMap<String, Pixels>,
    running: HashMap<Id, Vec<String>>,
    worlds: HashMap<Id, HashSet<World>>,
    tabs: HashSet<u64>,
    rules_due: HashMap<Id, Instant>,
    ticked: Option<Instant>,
    listed: Option<Instant>,
    /// Hidden pages asked for before a window could hold them.
    starting: Vec<(Id, String, PageKind)>,
    closed_popup: Option<(Id, String, Instant)>,
    pub notices: Vec<String>,
    pub busy: Option<&'static str>,
    generation: u64,
    pub pending: Option<(Pending, Option<Extension>)>,
    pending_since: Option<Instant>,
    /// A repository whose release offers several packages, with them.
    pub choice: Option<(String, Vec<Asset>)>,
    updates: Vec<(Install, String)>,
    pub checking_updates: bool,
    catalog: Option<shield::catalog::Index>,
    /// What an Install in Tarn link asks to install, and the one the user said yes to.
    offer: install::StoreSheet,
    store_yes: Option<(u64, String)>,
    /// The install whose details Settings shows.
    pub open: Option<String>,
    pub repo: TextEdit,
    pub server: TextEdit,
    /// The field for a server takes the keyboard once Settings shows it.
    pub focus_server: bool,
    /// Whether an extension can be given servers (`native::PAGE_SERVERS`).
    pub page_servers: bool,
    pub ask: Option<Ask>,
}

/// What each browser window has of its own.
pub struct Here {
    /// The docked side panel's install, and where its page sits.
    panel: Option<(Id, String)>,
    pub panel_slot: NativeView,
    pub panel_width: f32,
    /// How wide the window is, which bounds the panel.
    pub room: f32,
    /// Holds the window for the extensions' own pages while no web page is shown.
    pub anchor: NativeView,
    /// The popup or options page a button of this window opened.
    popup: Option<(Id, String, PageKind)>,
    /// What the shell draws of the pages it draws itself.
    pictures: BTreeMap<Place, Picture>,
    /// Where the toolbar's extension buttons lie in the window, by their keys.
    pub places: HashMap<String, [f32; 4]>,
    /// How wide the field with those buttons is.
    pub field: f32,
}

/// Where a window shows an extension's own page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Popup,
    Panel,
}

/// An extension's page as its window last heard of it: its pixels with their scale, the size its
/// popup wants and the pointer it asks for.
#[derive(Default)]
pub struct Picture {
    pub pixels: Option<(Pixels, f32)>,
    pub size: (f32, f32),
    pub cursor: engine::osr::Cursor,
    pub menus: Vec<crate::web::DrawnMenu>,
    pub told: crate::told::Told,
}

impl Default for Here {
    fn default() -> Self {
        Here {
            panel: None,
            panel_slot: NativeView::new(),
            panel_width: browser_core::layout::SIDE_PANEL_WIDTH,
            room: f32::INFINITY,
            anchor: NativeView::new(),
            popup: None,
            pictures: BTreeMap::new(),
            places: HashMap::new(),
            field: f32::INFINITY,
        }
    }
}

impl Default for Extensions {
    fn default() -> Self {
        Extensions {
            shared: Rc::default(),
            queue: Rc::default(),
            work: channel(),
            opened: HashSet::new(),
            holds: LoadHolds::default(),
            hold_until: Vec::new(),
            policies: HashMap::new(),
            verified: HashSet::new(),
            checking: HashSet::new(),
            fresh: HashMap::new(),
            repin: HashSet::new(),
            trials: HashMap::new(),
            apps: None,
            classic: HashMap::new(),
            icons: HashMap::new(),
            running: HashMap::new(),
            worlds: HashMap::new(),
            tabs: HashSet::new(),
            rules_due: HashMap::new(),
            ticked: None,
            listed: None,
            starting: Vec::new(),
            closed_popup: None,
            notices: Vec::new(),
            busy: None,
            generation: 0,
            pending: None,
            pending_since: None,
            choice: None,
            updates: Vec::new(),
            checking_updates: false,
            catalog: None,
            offer: install::StoreSheet::default(),
            store_yes: None,
            open: None,
            repo: TextEdit::new(""),
            server: TextEdit::new(""),
            focus_server: false,
            page_servers: crate::native::PAGE_SERVERS,
            ask: None,
        }
    }
}

pub fn root() -> PathBuf {
    crate::own::data_dir().unwrap_or_else(std::env::temp_dir).join("Extensions")
}

fn catalog_dir() -> PathBuf {
    crate::own::data_dir().unwrap_or_else(std::env::temp_dir).join("catalog")
}

fn is_tarn(row: &InstalledExtension) -> bool {
    row.source != "appex" && tarn::uses_tarn_runtime(Path::new(&row.path), cfg!(target_os = "macos"), row.tarn_runtime)
}

/// The key WebKit knows a classic install by.
fn classic_key(row: &InstalledExtension) -> &str {
    if row.source == "appex" { &row.path } else { &row.install_id }
}

fn confirmed(e: &Extension) -> String {
    let ((apis, optional), (hosts, optional_hosts)) = (e.api_permissions(), e.host_patterns());
    [apis, optional, hosts, optional_hosts].concat().join("\n")
}

fn pixels(png: &[u8]) -> Option<Pixels> {
    rune::image::png_rgba_bytes(png).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba))
}

fn classic_icon(e: &Extension) -> Option<Pixels> {
    let png = if e.is_unpacked() { e.manifest_icons().iter().find_map(|rel| browser_core::extensions::png_icon(&e.path, rel)) } else { e.icon_png(16.0) };
    pixels(&png?)
}

fn one_jar(webkit: Vec<Cookie>, mut chromium: Vec<Cookie>) -> Vec<Cookie> {
    let held: HashSet<_> = chromium.iter().map(Cookie::key).collect();
    chromium.extend(webkit.into_iter().filter(|c| !held.contains(&c.key())));
    chromium
}

fn every_site_on(core: &Core) -> bool {
    every_site_setting(core.disk.setting(EVERY_SITE_SETTING).ok().flatten().as_deref())
}

fn policy_of(core: &Core, profile: Id) -> Policy {
    core.extension_policy(profile, every_site_on(core))
}

/// Downloads or reads a package and decides which runtime it goes to. Blocks.
fn fetch(net: &dyn Fetch, what: Install, slot: &Slot, revoked: &std::collections::BTreeSet<(String, String)>, seed: &str) -> Result<Got, String> {
    let step = fetch_and_unpack(net, what, slot.dir.clone(), revoked);
    let unpacked = match step {
        Ok(Step::Unpacked(u)) => *u,
        other => {
            slot.discard();
            return match other {
                Ok(Step::Choose(input, assets)) => Ok(Got::Choose(input, assets)),
                Ok(_) => Ok(Got::Current),
                Err(why) => Err(shown(&why)),
            };
        }
    };
    let placed = tarn::place(&unpacked.dir, slot.previous.as_ref(), cfg!(target_os = "macos"), &slot.install_id, seed, &locales());
    match placed {
        Ok(Some(package)) => Ok(Got::Tarn(Box::new(Offer::of(unpacked, &package)))),
        Ok(None) => Ok(Got::Classic(Box::new(unpacked))),
        Err(why) => {
            slot.discard();
            Err(shown(&why))
        }
    }
}

fn locales() -> Vec<String> {
    crate::native::preferred_languages()
}

impl State {
    fn rt(&self) -> std::cell::RefMut<'_, Rt> {
        self.ext.shared.rt.borrow_mut()
    }

    fn sender(&self) -> impl Fn(Msg) + Clone + 'static {
        let (queue, waker) = (self.ext.queue.clone(), self.engine.waker.clone());
        move |msg| {
            queue.borrow_mut().push(msg);
            if let Some(w) = &waker {
                w();
            }
        }
    }

    /// Runs `job` off the main thread; its result arrives in `poll_extensions`.
    fn spawn(&self, job: impl FnOnce() -> Work + Send + 'static) {
        let (tx, waker) = (self.ext.work.0.clone(), self.engine.waker.clone());
        let run = move || {
            tx.send(job()).ok();
            if let Some(w) = waker {
                w();
            }
        };
        std::thread::Builder::new().name("tarn-extensions".into()).spawn(run).ok();
    }

    /// The current space's profile, where extensions may be used in it.
    pub fn extension_profile(&self) -> Option<Id> {
        let (private, id) = self.model.profile().filter(|_| self.model.agent_profile.is_none())?;
        may_use(private, false, self.shield()).then_some(id)
    }

    /// The profile whose extensions run in the tab: never a private space's or an agent's own.
    fn runs_for(&self, key: TabKey) -> Option<Id> {
        let (private, profile) = self.profile_of(key).filter(|_| self.model.agent_profile.is_none())?;
        (!private).then_some(profile)
    }

    /// Runs `f` in the window `fits` holds for, this one first; whether there was one.
    pub(crate) fn in_window(&mut self, fits: impl Fn(&State) -> bool, f: impl FnOnce(&mut State)) -> bool {
        if fits(self) {
            f(self);
            return true;
        }
        let here = self.at.clone();
        for key in self.parked.keys().cloned().collect::<Vec<_>>() {
            self.show(&key);
            if fits(self) {
                f(self);
                self.show(&here);
                return true;
            }
        }
        self.show(&here);
        false
    }

    /// The window that shows `tab` in a page, else one that lists it.
    fn in_tab_window(&mut self, tab: u64, f: impl FnOnce(&mut State, TabKey)) {
        let key = TabKey { private: false, id: tab as Id };
        let mut f = Some(f);
        for live in [true, false] {
            let fits = |s: &State| s.open && if live { s.pages.contains_key(&key) } else { s.model.tab(key).is_some() };
            if f.is_some()
                && self.in_window(fits, |s| {
                    if let Some(f) = f.take() {
                        f(s, key);
                    }
                })
            {
                return;
            }
        }
    }

    fn shows_profile(profile: Id) -> impl Fn(&State) -> bool {
        move |s| s.open && s.mini.is_none() && s.extension_profile() == Some(profile)
    }

    fn profile_with_store(&self, store: &str) -> Option<Id> {
        self.core.disk.profiles().ok()?.into_iter().find(|p| p.data_store_uuid.eq_ignore_ascii_case(store)).map(|p| p.id)
    }

    fn seed(&self, profile: Id) -> String {
        self.core.disk.profile(profile).map(|p| p.data_store_uuid).unwrap_or_default()
    }

    fn rows(&self, profile: Id) -> Vec<InstalledExtension> {
        self.core.disk.extensions(profile).unwrap_or_default()
    }

    fn row(&self, install: &str) -> Option<InstalledExtension> {
        self.rows(self.extension_profile()?).into_iter().find(|r| r.install_id == install)
    }

    /// After launch: finds the extensions that come with apps, and clears files no install names.
    pub fn start_extensions(&mut self) {
        let send = self.sender();
        crate::native::extensions::on_host_decision(move |d| send(Msg::HostDecision(d)));
        let send = self.sender();
        crate::native::extensions::on_open_tab(move |store, url, front| send(Msg::OpenTab(store, url, front)));
        crate::native::extensions::leave_out_web_search();
        let send = self.sender();
        crate::native::extensions::discover(move |found| send(Msg::Apps(found)));
        if let Ok(paths) = self.core.disk.extension_paths() {
            let keep: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
            std::thread::spawn(move || browser_core::ext_package::sweep(&root(), &keep));
        }
        self.ext.catalog = install::cached_catalog(&catalog_dir(), &install::catalog_key());
        if let Some(index) = &self.ext.catalog {
            install::merge_revoked(&self.core.disk, index);
        }
    }

    /// Whether the tab's page waits for its profile's extensions, at most `load_hold::LIMIT`, so no
    /// page loads without their scripts and network rules.
    pub fn extensions_wait(&mut self, key: TabKey) -> bool {
        let Some(profile) = self.runs_for(key) else { return false };
        self.open_extensions(profile);
        self.ext.holds.held(&profile)
    }

    /// Reads, checks and loads the profile's enabled installs, once until they change.
    fn open_extensions(&mut self, profile: Id) {
        if self.engine.waker.is_none() || self.ext.opened.contains(&profile) || !self.engine.open_profile(&self.core, false, profile) {
            return;
        }
        self.ext.opened.insert(profile);
        let policy = policy_of(&self.core, profile);
        self.ext.policies.insert(profile, (policy.every_site, policy.lockdown_hosts, policy.level));
        if policy.level == ShieldLevel::Lockdown {
            return;
        }
        let rows: Vec<_> = self.rows(profile).into_iter().filter(|r| r.enabled).collect();
        let waiting = rows.iter().filter(|r| !self.ext.verified.contains(&r.path)).map(|r| r.install_id.clone()).collect();
        if let Some(hold) = self.ext.holds.open(profile, waiting) {
            self.ext.hold_until.push((Instant::now() + load_hold::LIMIT, profile, hold));
        }
        for row in rows {
            self.verify(row);
        }
        self.settle(profile);
    }

    fn withdrawn(&self, row: &InstalledExtension) -> bool {
        let id = row.source.strip_prefix("official:");
        id.is_some_and(|id| install::revoked(&self.core.disk).contains(&(id.to_owned(), row.archive_sha256.clone())))
    }

    /// Turns off what a newly read catalog withdraws.
    fn follow_catalog(&mut self) {
        for profile in self.ext.opened.clone() {
            let rows: Vec<_> = self.rows(profile).into_iter().filter(|r| r.enabled && self.withdrawn(r)).collect();
            for row in &rows {
                self.turn_off(row, WITHDRAWN);
            }
            if !rows.is_empty() {
                self.restart_extensions(profile);
            }
        }
    }

    /// Hashes an install and reads it when it is as its row says; a withdrawn package goes off.
    fn verify(&mut self, row: InstalledExtension) {
        if self.withdrawn(&row) {
            return self.turn_off(&row, WITHDRAWN);
        }
        if self.ext.verified.contains(&row.path) || (row.source == "appex" && self.ext.apps.is_none()) || !self.ext.checking.insert(row.path.clone()) {
            return;
        }
        if is_tarn(&row) {
            let seed = self.seed(row.profile_id);
            return self.spawn(move || {
                let loaded = tarn::load(Path::new(&row.path), Some(&row.sha256), &row.install_id, &seed, &locales());
                Work::Loaded(row, loaded.map(Box::new))
            });
        }
        self.spawn(move || {
            let hash = browser_core::ext_package::tree_sha256(Path::new(&row.path)).ok();
            Work::Hashed(row, hash)
        });
    }

    /// The row as it is now, if the check of `row` still speaks for it.
    fn row_now(&mut self, row: &InstalledExtension) -> Option<InstalledExtension> {
        self.ext.checking.remove(&row.path);
        self.rows(row.profile_id).into_iter().find(|r| r.install_id == row.install_id && r.path == row.path && r.sha256 == row.sha256 && r.enabled)
    }

    fn turn_off(&mut self, row: &InstalledExtension, why: &str) {
        if let Some(replaced) = self.ext.trials.remove(&row.install_id) {
            replaced.finish();
        }
        self.ext.checking.remove(&row.path);
        self.rt().turn_off(&self.core.disk, row);
        crate::native::extensions::forget_session(&self.seed(row.profile_id).to_uppercase(), Some(classic_key(row)));
        let name = if row.name.is_empty() { browser_core::extensions::badge(&row.source) } else { shown(&row.name) };
        self.ext.notices.push(format!("{name} {why}"));
        self.show_toast(format!("{name} {why}"));
        self.settle(row.profile_id);
    }

    fn loaded(&mut self, row: InstalledExtension, result: Result<Box<Package>, LoadError>) {
        let Some(row) = self.row_now(&row) else { return self.settle(row.profile_id) };
        let package = match result {
            Ok(package) => package,
            Err(LoadError::Changed) => return self.turn_off(&row, "changed on disk and was turned off; its site permissions were removed."),
            Err(LoadError::Refused(why)) => return self.turn_off(&row, &format!("could not be loaded and was turned off ({}).", shown(&why))),
        };
        let profile = row.profile_id;
        self.ext.verified.insert(row.path.clone());
        let stored = self.core.disk.extension_hosts(profile, &row.install_id).unwrap_or_default();
        let icon = package.icon_png(32).and_then(|png| pixels(&png));
        let reason = self.ext.fresh.remove(&row.install_id).unwrap_or(Reason::Load);
        let policy = policy_of(&self.core, profile);
        let call = Call { tabs: &[], store: Some(&self.core.disk), policy: &policy, now: Instant::now() };
        let effects = self.rt().insert(row, *package, stored, icon, reason, &call);
        self.run_extension_effects(effects);
        self.sync_scripts(profile);
        self.settle(profile);
        crate::menubar::refresh(self);
    }

    fn hashed(&mut self, row: InstalledExtension, hash: Option<String>) {
        let Some(mut row) = self.row_now(&row) else { return self.settle(row.profile_id) };
        let repinned = self.ext.repin.remove(&row.install_id);
        let Some(hash) = hash.filter(|h| row.sha256.is_empty() || row.sha256 == *h || repinned) else {
            return self.turn_off(&row, "changed on disk and was turned off; its site permissions were removed.");
        };
        if row.sha256 != hash {
            // An app the user turned back on after it changed: what it asks for now is what
            // Settings lists, and every site needs a new yes.
            if let Some(app) = self.ext.apps.iter().flatten().find(|a| a.path.to_string_lossy() == row.path)
                && (!row.sha256.is_empty() || row.permissions.is_empty())
            {
                row.permissions = confirmed(app);
                row.all_sites &= row.sha256.is_empty();
            }
            row.sha256 = hash;
            self.core.disk.put_extension(&row).ok();
        }
        if row.source == "appex" {
            self.ext.verified.insert(row.path.clone());
            return self.settle(row.profile_id);
        }
        let send = self.sender();
        let (path, id) = (row.path.clone(), row.install_id.clone());
        Extension::unpacked(Path::new(&path), &id, move |read| send(Msg::Classic(row, read)));
    }

    /// Brings the profile's views and rules in line with what is loaded, and lets its pages go once
    /// nothing is left to wait for.
    fn settle(&mut self, profile: Id) {
        if self.apply_classic(profile) {
            self.drop_pages(profile, true);
        }
        self.apply_rules(profile);
        let rows = self.rows(profile);
        let enabled: HashSet<&str> = rows.iter().filter(|r| r.enabled).map(|r| &*r.install_id).collect();
        self.ext.holds.ready(&profile, |id| enabled.contains(id));
    }

    /// Hands WebKit the profile's checked classic installs, none at Lockdown; whether what runs
    /// there changed.
    fn apply_classic(&mut self, profile: Id) -> bool {
        let policy = policy_of(&self.core, profile);
        let rows = if policy.level == ShieldLevel::Lockdown { Vec::new() } else { self.rows(profile) };
        let bitwarden = BITWARDEN.on(&self.core.disk);
        let enabled: Vec<Enabled> = rows
            .into_iter()
            .filter(|r| r.enabled && self.ext.verified.contains(&r.path))
            .filter_map(|r| {
                let app = || self.ext.apps.iter().flatten().find(|a| a.path.to_string_lossy() == r.path);
                let extension = if r.source == "appex" { app() } else { self.ext.classic.get(&r.path) }?.clone();
                let hosts = self.core.disk.extension_hosts(profile, &r.install_id).unwrap_or_default();
                let (allowed, denied): (Vec<_>, Vec<_>) = hosts.into_iter().partition(|(_, allow)| *allow);
                Some(Enabled {
                    extension,
                    all_sites: every_site(r.all_sites, policy.every_site, &r.source),
                    confirmed: r.permissions.lines().map(str::to_owned).collect(),
                    allowed: allowed.into_iter().map(|(h, _)| h).collect(),
                    denied: denied.into_iter().map(|(h, _)| h).collect(),
                    bitwarden,
                })
            })
            .collect();
        let profiles = self.core.profiles.borrow();
        let Some(rt) = profiles.get(&(false, profile)) else { return false };
        rt.data().set_extensions(&enabled, &policy.lockdown_hosts, policy.level);
        let loaded = rt.data().running_extensions();
        drop(profiles);
        let running: Vec<String> = enabled.into_iter().map(|e| e.extension.key).filter(|k| loaded.contains(k)).collect();
        self.ext.running.insert(profile, running.clone()).unwrap_or_default() != running
    }

    /// Whether the profile's WebKit tabs get WebKit's own extension support.
    pub fn runs_classic(&self, private: bool, profile: Id) -> bool {
        !private && self.ext.running.get(&profile).is_some_and(|r| !r.is_empty())
    }

    /// Closes the profile's pages (`webkit`: only WebKit's); those on screen open again.
    fn drop_pages(&mut self, profile: Id, webkit: bool) {
        self.each_window(|s| {
            let mine = |k: &TabKey| s.runs_for(*k) == Some(profile) && (!webkit || s.pages[k].webkit().is_some());
            for key in s.pages.keys().copied().filter(mine).collect::<Vec<_>>() {
                s.drop_page(key);
            }
        });
    }

    /// Closes what runs of a profile before its store goes; what it stored stays, but for what lives
    /// only in memory. `renew_extensions` starts it again.
    pub(super) fn stop_extensions(&mut self, profile: Id) {
        self.stop_loaded(profile);
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            rt.data().set_extensions(&[], &[], rt.profile.shield_level);
        }
    }

    fn stop_loaded(&mut self, profile: Id) {
        let (effects, paths) = self.rt().stop_all(profile, &self.core.disk);
        self.ext.verified.retain(|path| !paths.contains(path));
        self.run_extension_effects(effects);
        self.sync_scripts(profile);
        self.ext.running.remove(&profile);
    }

    /// Starts what runs of every profile again, whose own pages were refused or have to close. The
    /// tabs stay with what was typed in them; some extensions reach them again only once reloaded.
    pub fn reopen_extensions(&mut self) {
        for profile in self.ext.opened.clone() {
            self.stop_extensions(profile);
            self.ext.opened.remove(&profile);
            self.open_extensions(profile);
        }
    }

    /// Starts what runs of a profile again, on the store the profile has now.
    pub(super) fn renew_extensions(&mut self, profile: Id) {
        if self.ext.opened.contains(&profile) {
            self.engine.open_profile(&self.core, false, profile);
            self.restart_extensions(profile);
        }
    }

    /// After the user changed an install: what stopped goes, what runs is read again, and the
    /// profile's pages open anew with it.
    fn restart_extensions(&mut self, profile: Id) {
        let rows = self.rows(profile);
        let effects = self.rt().retain(profile, &rows, &self.core.disk);
        self.run_extension_effects(effects);
        self.sync_scripts(profile);
        self.ext.opened.remove(&profile);
        self.drop_pages(profile, false);
        self.open_extensions(profile);
        crate::menubar::refresh(self);
        self.sync();
    }

    /// The gate and scripts a new Chromium page of the tab starts with; none in a private space.
    pub fn extended(&self, key: TabKey) -> Option<engine::osr::Extended> {
        let profile = self.runs_for(key)?;
        Some(engine::osr::Extended { gate: self.gate(key, profile, None), scripts: self.rt().scripts(profile) })
    }

    /// Gives a new WebKit view of the tab its extensions; none in a private space.
    pub fn attach_extensions(&self, key: TabKey, view: &dyn ExtensionView, level: ShieldLevel) {
        let Some(profile) = self.runs_for(key) else { return };
        view.set_extension_gate(self.gate(key, profile, Some(level)));
        let (shared, core) = (Rc::downgrade(&self.ext.shared), Rc::downgrade(&self.core));
        view.set_extension_menu(Rc::new(move |ctx| {
            let (Some(shared), Some(core)) = (shared.upgrade(), core.upgrade()) else { return Vec::new() };
            if level == ShieldLevel::Lockdown {
                return Vec::new();
            }
            let policy = policy_of(&core, profile);
            let Ok(rt) = shared.rt.try_borrow() else { return Vec::new() };
            rt.menu(profile, ctx, &Call { tabs: &[], store: None, policy: &policy, now: Instant::now() })
        }));
        let (shared, core) = (Rc::downgrade(&self.ext.shared), Rc::downgrade(&self.core));
        view.set_page_menu(Rc::new(move |url| {
            let entries = shared.upgrade().zip(core.upgrade()).filter(|_| level != ShieldLevel::Lockdown).and_then(|(shared, core)| {
                let policy = policy_of(&core, profile);
                Some(shared.rt.try_borrow().ok()?.page_menu(profile, url, &policy, Instant::now()))
            });
            entries.unwrap_or_default().to_json()
        }));
        for scripts in self.rt().scripts(profile) {
            view.add_extension_scripts(scripts);
        }
    }

    /// Asked for every frame before it loads: the core decides which scripts run there. A view
    /// without a level of its own is judged by the address it shows.
    fn gate(&self, key: TabKey, profile: Id, level: Option<ShieldLevel>) -> Gate {
        let (shared, core, tab) = (Rc::downgrade(&self.ext.shared), Rc::downgrade(&self.core), key.id as u64);
        Rc::new(move |world: &World, frame: &FrameNav| {
            let (Some(shared), Some(core)) = (shared.upgrade(), core.upgrade()) else { return Vec::new() };
            let policy = policy_of(&core, profile);
            let level = level.or_else(|| core.level(false, profile, Some(frame.top))).unwrap_or(ShieldLevel::Lockdown);
            let Ok(mut rt) = shared.rt.try_borrow_mut() else { return Vec::new() };
            let decision = rt.gate(profile, world, frame, &policy, level, Instant::now());
            if let Some(host) = decision.ask {
                shared.asks.borrow_mut().entry(tab).or_default().push((world.install_id().to_owned(), host));
            }
            decision.run
        })
    }

    /// The live pages of the profile's tabs in every window.
    fn extension_views(&mut self, profile: Id) -> Vec<(TabKey, Rc<dyn ExtensionView>)> {
        fn view(page: &crate::web::Page) -> Option<Rc<dyn ExtensionView>> {
            match page.osr() {
                Some(v) => Some(v),
                None => Some(page.webkit()?),
            }
        }
        let mut found = Vec::new();
        self.each_window(|s| found.extend(s.pages.iter().filter(|(k, _)| s.runs_for(**k) == Some(profile)).filter_map(|(k, p)| Some((*k, view(p)?)))));
        found
    }

    fn sync_scripts(&mut self, profile: Id) {
        let scripts = self.rt().scripts(profile);
        let now: HashSet<World> = scripts.iter().map(|s| s.world.clone()).collect();
        let before = self.ext.worlds.insert(profile, now.clone()).unwrap_or_default();
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            rt.stores().for_each(|data| crate::native::set_scripts(data, before.difference(&now), &scripts));
        }
        for (_, view) in self.extension_views(profile) {
            for world in before.difference(&now) {
                view.remove_extension_scripts(world);
            }
            for s in &scripts {
                view.add_extension_scripts(s.clone());
            }
        }
    }

    /// The installs' network rules for the hosts they hold grants for now: a rule list per install
    /// in WebKit, the same lists read per request in Chromium. Their own pages get their servers.
    fn apply_rules(&mut self, profile: Id) {
        if self.core.profiles.borrow().contains_key(&(false, profile)) {
            let policy = policy_of(&self.core, profile);
            let (verified, rows) = (self.ext.verified.clone(), self.rows(profile));
            self.ext.holds.loaded(&profile, |id| rows.iter().any(|r| r.install_id == id && verified.contains(&r.path)));
            let changed = {
                let mut rt = self.rt();
                rt.update_rules(profile, &policy, Instant::now()).map(|before| (before, rt.rules(profile).cloned().unwrap_or_default()))
            };
            if let Some((before, lists)) = changed {
                let all: Vec<_> = lists.values().cloned().collect();
                crate::web::seats(&self.core, (false, profile)).iter().for_each(|seat| engine::osr::set_extension_rules(seat, &all));
                for install in before.keys().filter(|id| !lists.contains_key(*id)) {
                    self.set_webkit_rules(profile, install, None);
                    FilterLists::remove(&format!("tarn-ext.{install}"));
                }
                for (install, json) in lists.into_iter().filter(|(id, json)| before.get(id) != Some(json)) {
                    let key = shield::groups::hex(shield::lists::fingerprint(&[&json]));
                    let (send, hold) = (self.sender(), self.ext.holds.compiling(&profile));
                    FilterLists::compile(&format!("tarn-ext.{install}"), &key, vec![json.clone()], move |lists| {
                        send(Msg::RulesCompiled { profile, install, json, hold, lists });
                    });
                }
            }
        }
        self.refresh_servers(profile, None);
    }

    /// Hands every list to the profile's stores again, one of which just opened; pages wait for them.
    pub(super) fn renew_rules(&mut self, profile: Id) {
        if !self.ext.opened.contains(&profile) {
            return;
        }
        let waiting = self.rows(profile).into_iter().filter(|r| r.enabled).map(|r| r.install_id).collect();
        if let Some(hold) = self.ext.holds.open(profile, waiting) {
            self.ext.hold_until.push((Instant::now() + load_hold::LIMIT, profile, hold));
        }
        self.rt().reset_rules(profile);
        self.settle(profile);
    }

    fn set_webkit_rules(&self, profile: Id, install: &str, lists: Option<&FilterLists>) {
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            rt.stores().for_each(|data| data.set_extension_rule_lists(&format!("tarn-ext.{install}"), lists));
        }
    }

    /// The rules and CORS patterns of an install's own page, from the servers the user granted it.
    fn page_servers(&self, profile: Id, install: &str, kind: PageKind) -> (Option<String>, Vec<String>) {
        if !self.ext.page_servers {
            return Default::default();
        }
        let found = self.rt().page_servers(profile, install, kind, &self.core.disk, &policy_of(&self.core, profile));
        found.map_or_else(Default::default, |s| (s.rules(), s.cors_patterns()))
    }

    fn refresh_servers(&self, profile: Id, install: Option<&str>) {
        let level = policy_of(&self.core, profile).level;
        let pages: Vec<(String, PageKind)> = {
            let rt = self.ext.shared.rt.borrow();
            let mine = rt.pages().filter(|(p, i, kind, _)| *p == profile && install.is_none_or(|x| x == *i) && servers::reaches_servers(*kind));
            mine.map(|(_, i, kind, _)| (i.to_owned(), kind)).collect()
        };
        let profiles = self.core.profiles.borrow();
        let Some(data) = profiles.get(&(false, profile)).map(|rt| rt.data()) else { return };
        for (install, kind) in pages {
            let (rules, cors) = self.page_servers(profile, &install, kind);
            if let Some(page) = self.ext.shared.rt.borrow().page(profile, &install, kind) {
                page.set_servers(data, level, rules, &cors);
            }
        }
    }

    fn tab_infos(&mut self, profile: Id) -> Vec<TabInfo> {
        let mut tabs = TabInfo::listed(&self.core.disk, profile);
        let (front, mini) = (self.front.clone(), self.mini_tab());
        tabs.retain(|t| mini != Some(TabKey { private: false, id: t.id as Id }));
        self.each_window(|s| {
            if !Self::shows_profile(profile)(s) {
                return;
            }
            for t in &mut tabs {
                let key = TabKey { private: false, id: t.id as Id };
                let listed = s.model.tab(key).is_some();
                t.active |= s.model.active == Some(key);
                t.shown |= listed;
                t.current_window |= listed && s.at == front;
                t.loading |= s.live.get(&key).is_some_and(|l| l.loading);
            }
        });
        tabs
    }

    /// Runs one of the core's steps with what it needs to know now, then carries out its effects.
    fn with_call(&mut self, profile: Id, step: impl FnOnce(&mut Rt, &Call) -> Effects) {
        let (tabs, policy) = (self.tab_infos(profile), policy_of(&self.core, profile));
        let call = Call { tabs: &tabs, store: Some(&self.core.disk), policy: &policy, now: Instant::now() };
        let effects = step(&mut self.rt(), &call);
        self.run_extension_effects(effects);
    }

    fn fail(&mut self, profile: Id, request: u64, why: &str) {
        let effects = self.rt().request_failed(profile, request, why);
        self.run_extension_effects(effects);
    }

    fn sign_in(&mut self, profile: Id, request: u64, url: &Url, redirect: String) {
        if self.in_window(|s| s.auth().is_some(), |_| {}) {
            return self.fail(profile, request, "identity.launchWebAuthFlow: another sign-in window is open.");
        }
        let mut opened = false;
        self.in_window(Self::shows_profile(profile), |s| opened = s.open_auth(profile, request, url, redirect));
        if !opened {
            self.fail(profile, request, "identity.launchWebAuthFlow: no window shows this profile.");
        }
    }

    pub fn auth_done(&mut self, profile: Id, request: u64, redirect: Option<&Url>) {
        let effects = self.rt().auth_flow_done(profile, request, redirect);
        self.run_extension_effects(effects);
    }

    fn run_extension_effects(&mut self, effects: Effects) {
        for effect in effects {
            match effect {
                Effect::Post { profile, install_id, target, json } => self.post(profile, &install_id, target, &json),
                Effect::StartBackground { profile, install_id } => self.ext.starting.push((profile, install_id, PageKind::Background)),
                Effect::StartOffscreen { profile, install_id } => self.ext.starting.push((profile, install_id, PageKind::Offscreen)),
                Effect::Close(page) => drop(page),
                Effect::OpenTab { profile, url, active } => self.open_for_extension(profile, &url, active, false),
                Effect::UpdateTab { tab, url, active, .. } => self.in_tab_window(tab, |s, key| {
                    if let Some(url) = url {
                        s.load_as_link(key, &url);
                    }
                    if active {
                        s.select_key(key);
                    }
                }),
                Effect::ReloadTab { tab, .. } => self.in_tab_window(tab, |s, key| {
                    if let Some(url) = s.model.tab(key).and_then(|t| Url::parse(&t.url).ok()) {
                        s.load_as_link(key, &url);
                    }
                }),
                Effect::CloseTab { tab, .. } => self.in_tab_window(tab, State::close_tab),
                Effect::OpenOptions { profile, install_id } => self.open_shown(profile, &install_id, PageKind::Options),
                Effect::OpenSidePanel { profile, install_id } => self.open_shown(profile, &install_id, PageKind::SidePanel),
                Effect::ActionChanged(_) => {}
                Effect::ScriptsChanged(profile) => self.sync_scripts(profile),
                Effect::RulesChanged(profile) => drop(self.ext.rules_due.insert(profile, Instant::now() + runtime::RULES_DELAY)),
                Effect::Notify { profile, install_id, id, source, title, message } => {
                    self.in_window(Self::shows_profile(profile), |s| {
                        let of = (profile, install_id.clone(), id.clone());
                        s.offer(format!("{source}: {title} \u{2014} {message}"), "Open", move |s, _| {
                            let (install, id) = (install_id.clone(), id.clone());
                            s.with_call(profile, |rt, call| rt.notification_event(profile, &install, &id, true, call));
                        });
                        s.mark_notification(of);
                    });
                }
                Effect::Unnotify { profile, install_id, id } => self.withdraw_notification(&(profile, install_id, id)),
                Effect::Cookies { profile, request, op } => self.extension_cookies(profile, request, op),
                Effect::Download { profile, request, url, filename } => self.extension_download(profile, request, &url, filename.as_deref()),
                Effect::AuthFlow { profile, request, url, redirect } => self.sign_in(profile, request, &url, redirect),
                Effect::EndAuthFlow { profile, request } => {
                    self.in_window(
                        |s| s.auth().is_some_and(|a| (a.profile, a.request) == (profile, request)),
                        |s| {
                            s.close_peek();
                        },
                    );
                }
                Effect::AskServers { profile, request, name, servers, .. } => self.ask_servers(profile, request, &name, &servers),
                Effect::EndAskServers { profile, request } => {
                    self.ext.ask.take_if(|a| (a.profile, a.request) == (profile, request));
                }
                Effect::ServersChanged { profile, install_id } => self.refresh_servers(profile, Some(&install_id)),
                Effect::RunScript { profile, install_id, tab, run, request } => {
                    let Some(world) = World::for_install(&install_id) else { continue };
                    let view = self.extension_views(profile).into_iter().find(|(k, _)| k.id as u64 == tab);
                    if let Some((_, view)) = view {
                        view.run_extension_script(&world, &run, request);
                    } else {
                        let effects = self.rt().script_done(profile, &world, request, Vec::new(), Instant::now());
                        self.run_extension_effects(effects);
                    }
                }
            }
        }
    }

    fn post(&mut self, profile: Id, install: &str, target: Target, json: &str) {
        if let Target::Page(kind) = target {
            if let Some(page) = self.ext.shared.rt.borrow().page(profile, install, kind) {
                page.post(json);
            }
            return;
        }
        let Some(world) = World::for_install(install) else { return };
        for (key, view) in self.extension_views(profile) {
            match target {
                Target::Frame { tab, frame } if key.id as u64 == tab => view.post_extension_message(&world, Some(frame), json),
                Target::Tab(tab) if key.id as u64 == tab => view.post_extension_message(&world, None, json),
                Target::AllTabs => view.post_extension_message(&world, None, json),
                _ => {}
            }
        }
    }

    /// Opens a web page an extension asked for, as a page's link: never an address on the local
    /// network, and its redirects are judged as a link's (S10).
    fn open_for_extension(&mut self, profile: Id, url: &Url, active: bool, raise: bool) {
        use engine::nav_policy::{Decision, Source, decide};
        if decide(url, Source::Link) == Decision::Allow && !shield::rules::is_local(url, true) {
            self.in_window(Self::shows_profile(profile), |s| {
                s.open_link_tab(url, active);
                if raise {
                    s.asked.push((s.at.clone(), std::sync::Arc::new(|s: &mut State, tx: &mut Tx| tx.focus_window(s.at.clone()))));
                }
            });
        }
    }

    fn open_link_tab(&mut self, url: &Url, active: bool) {
        let Some(new) = self.model.open_tab(
            &self.core,
            url.as_str(),
            self.window.web_engine,
            self.model.active.map_or(browser_core::tabs::Opened::Typed, browser_core::tabs::Opened::Link),
            browser_core::layout::TabPlacement::Top,
        ) else {
            return;
        };
        self.model.reload_space(&self.core);
        self.set_link(new, Some(None));
        if active {
            if self.drawn_page(Place::Popup).is_some() {
                self.close_extension_popup();
            }
            self.select_key(new);
        }
        self.sync();
    }

    fn load_as_link(&mut self, key: TabKey, url: &Url) {
        let from = self.pages.get(&key).and_then(crate::web::Page::url);
        self.drop_page(key);
        self.load_in(key, url.as_str());
        self.set_link(key, Some(from));
    }

    /// A `cookies` call on both of the profile's jars, since a site keeps its own in the engine it
    /// runs in: Chromium's cookie stands for a WebKit one of the same name, and a change reaches both.
    /// Off the Mac the profile's store is Chromium's already.
    fn extension_cookies(&mut self, profile: Id, request: u64, op: CookieOp) {
        let send = self.sender();
        let seat = crate::web::seat(&self.core, (false, profile)).filter(|_| cfg!(target_os = "macos") && self.engine.running());
        let profiles = self.core.profiles.borrow();
        let Some(rt) = profiles.get(&(false, profile)) else {
            drop(profiles);
            return self.fail(profile, request, "The profile is not open.");
        };
        let written = move |send: &dyn Fn(Msg), ok: bool| {
            let result = if ok { Ok(()) } else { Err("cookies.set: the cookie could not be stored.".to_owned()) };
            send(Msg::CookieWritten { profile, request, result });
        };
        match op {
            CookieOp::Read => rt.data().cookies(move |webkit| {
                let read = move |jar| send(Msg::CookiesRead { profile, request, jar });
                match seat {
                    Some(seat) => engine::osr::cookies(&seat, move |chromium| read(one_jar(webkit, chromium))),
                    None => read(webkit),
                }
            }),
            CookieOp::Write(cookie) => {
                if let Some(seat) = seat {
                    engine::osr::set_cookie(&seat, cookie.clone(), |_| {});
                }
                rt.data().set_cookie(&cookie, move |ok| written(&send, ok));
            }
            CookieOp::Delete(cookie) => {
                if let Some(seat) = seat {
                    engine::osr::delete_cookie(&seat, &cookie, || {});
                }
                rt.data().delete_cookie(&cookie, move || written(&send, true));
            }
        }
    }

    /// Downloads through a tab of the profile in any window, with that tab's checks. Only an
    /// extension's own pages ask, which have the profile's sign-ins and never those of a space.
    fn extension_download(&mut self, profile: Id, request: u64, url: &Url, name: Option<&str>) {
        let send = self.sender();
        let fits = |s: &State| s.model.agent_profile.is_none() && s.saving_page((false, profile), |page| page.store.is_none()).is_some();
        let found = self.in_window(fits, |s| {
            if let Some(page) = s.saving_page((false, profile), |page| page.store.is_none()) {
                page.download(url, name, move |result| send(Msg::DownloadStarted { profile, request, result }));
            }
        });
        if !found {
            self.fail(profile, request, "downloads.download: no window shows a tab with the sign-ins of this profile.");
        }
    }

    /// Tells the extension that started a download how it stands, through the extensions' own queue so
    /// that it comes behind the answer with the download's id.
    pub fn tell_download(&self, (private, profile): (bool, Id), event: &Event) {
        if let Some((download, state, filename)) = runtime::download_change(event).filter(|_| !private) {
            self.sender()(Msg::DownloadChanged { profile, download, state, filename });
        }
    }

    fn host(&self) -> Option<PageHost> {
        let page = self.model.active.and_then(|k| self.pages.get(&k)).and_then(|p| p.slot());
        crate::native::page_host([Some(&self.ext_here.anchor), page].into_iter().flatten())
    }

    /// Whether the profile's own pages must wait for Chromium to open its store.
    fn pages_wait(&self, profile: Id) -> bool {
        self.core.profiles.borrow().get(&(false, profile)).is_some_and(|rt| self.hidden_waits(profile, rt.data()))
    }

    /// One of the install's own pages, with the built-in rules or those of its servers.
    fn open_page(&self, profile: Id, install: &str, kind: PageKind, host: &PageHost) -> Option<ExtensionPage> {
        let policy = policy_of(&self.core, profile);
        let url = self.rt().page_url(profile, install, kind, &policy)?;
        let (rules, cors) = self.page_servers(profile, install, kind);
        let profiles = self.core.profiles.borrow();
        let runtime = profiles.get(&(false, profile))?;
        let spec = {
            let rt = self.ext.shared.rt.borrow();
            let l = rt.loaded(profile, install)?;
            PageSpec {
                world: l.package.world.clone(),
                origin: l.package.origin_id.clone(),
                bootstrap: l.package.bootstrap(true),
                resources: rt.resolver(profile)?.handler(),
                inspectable: runtime.profile.is_dev,
                rules,
                cors,
            }
        };
        let (events, id) = (self.sender(), install.to_owned());
        let sink: Rc<dyn Fn(Event)> = Rc::new(move |event| events(Msg::Page { profile, install: id.clone(), kind, event }));
        let (closing, id) = (self.sender(), install.to_owned());
        let closed: Rc<dyn Fn()> = Rc::new(move || closing(Msg::PageClosed { profile, install: id.clone(), kind }));
        let page = ExtensionPage::new(host, runtime.data(), policy.level, spec, sink, closed)?;
        page.hide_web_search();
        page.load(&url);
        Some(page)
    }

    fn keep_page(&mut self, profile: Id, install: &str, kind: PageKind, page: ExtensionPage) {
        let replaced = self.rt().page_opened(profile, install, kind, page, Instant::now());
        drop(replaced);
    }

    /// Opens an options page or side panel in a window of the profile's.
    fn open_shown(&mut self, profile: Id, install: &str, kind: PageKind) {
        let opened = self.in_window(Self::shows_profile(profile), |s| {
            if kind == PageKind::SidePanel { s.open_panel(profile, install) } else { s.show_page(profile, install, kind, None) }
        });
        if !opened {
            self.ext.notices.push("Open a window of this profile to see the extension's page.".to_owned());
        }
    }

    /// Shows the install's popup or options page under the toolbar button `button`, else at the
    /// window's top right; an open one stays.
    fn show_page(&mut self, profile: Id, install: &str, kind: PageKind, button: Option<&str>) {
        if self.ext.shared.rt.borrow().page(profile, install, kind).is_some() {
            return;
        }
        let Some(host) = self.host().filter(|_| !self.pages_wait(profile)) else { return self.show_toast(NO_PAGE) };
        self.close_extension_popup();
        if let Some(page) = self.open_page(profile, install, kind, &host) {
            let (x, y) = self.popup_place(button);
            page.show_popup(&host, x, y);
            self.keep_page(profile, install, kind, page);
            self.ext_here.popup = Some((profile, install.to_owned(), kind));
        }
    }

    /// Closes the popup or options page this window shows; the extension hears it closed.
    pub fn close_extension_popup(&mut self) {
        if let Some((profile, install, kind)) = self.ext_here.popup.take() {
            self.extension_msg(Msg::PageClosed { profile, install, kind });
        }
    }

    /// The install whose popup or side panel this window draws itself, and the page.
    pub fn drawn_page(&self, place: Place) -> Option<(String, Rc<dyn crate::web::OwnPage>)> {
        let (profile, install, kind) = match place {
            Place::Popup => self.ext_here.popup.as_ref().map(|(p, i, k)| (*p, i, *k))?,
            Place::Panel => self.ext_here.panel.as_ref().map(|(p, i)| (*p, i, PageKind::SidePanel))?,
        };
        let page = self.ext.shared.rt.borrow().page(profile, install, kind).and_then(crate::native::drawn)?;
        (self.extension_profile() == Some(profile)).then(|| (install.clone(), page))
    }

    pub fn picture(&self, place: Place) -> Option<&Picture> {
        self.ext_here.pictures.get(&place)
    }

    /// Takes the newest pictures of the pages this window draws itself; whether any changed.
    fn poll_drawn_pages(&mut self, tx: &mut Tx) -> bool {
        let popup_left = self.ext_here.popup.as_ref().is_some_and(|(p, ..)| self.extension_profile() != Some(*p));
        if popup_left {
            self.close_extension_popup();
        }
        let (mut changed, mut said) = (popup_left, None);
        for place in [Place::Popup, Place::Panel] {
            let Some((_, page)) = self.drawn_page(place) else {
                let gone = self.ext_here.pictures.remove(&place).is_some();
                if let Some(key) = self.model.active.filter(|_| gone && place == Place::Popup) {
                    crate::views::focus_page(self, key, tx);
                }
                changed |= gone;
                continue;
            };
            page.show(place == Place::Popup);
            let new = !self.ext_here.pictures.contains_key(&place);
            if new && place == Place::Popup {
                tx.focus(crate::extensions::POPUP, false);
            }
            let picture = self.ext_here.pictures.entry(place).or_default();
            let (size, cursor) = (page.popup_size(), page.cursor());
            changed |= new || (picture.size, picture.cursor) != (size, cursor);
            (picture.size, picture.cursor) = (size, cursor);
            if let Some(view) = page.osr() {
                changed |= picture.told.follow(view, self.heard.get());
            }
            let view = page.drawn();
            said = view.notice().or(said);
            if let Some(menus) = view.take_menus() {
                picture.menus = menus;
                changed = true;
            }
            if let Some(f) = view.take_frame() {
                picture.pixels = Some((Pixels::from_shared(f.width, f.height, f.rgba), tx.scale()));
                changed = true;
            }
        }
        if let Some(said) = said {
            self.show_toast(said);
            changed = true;
        }
        changed
    }

    /// The middle of a toolbar button in the window, or the window's top right without one.
    pub fn popup_place(&self, button: Option<&str>) -> (f64, f64) {
        match button.and_then(|key| self.ext_here.places.get(key)) {
            Some([x, y, w, h]) => (f64::from(x + w / 2.0), f64::from(y + h / 2.0)),
            None => (self.size().map_or(0.0, |[w, _]| (f64::from(w) - OPTIONS_INSET).max(0.0)), OPTIONS_TOP),
        }
    }

    /// Whether what a toolbar button opened still points at it.
    pub fn extension_popup_shows(&self) -> bool {
        let own = |kind| matches!(kind, PageKind::Popup | PageKind::Options);
        crate::native::extensions::popup_showing() || self.ext.shared.rt.borrow().pages().any(|(_, _, kind, _)| own(kind))
    }

    /// The install's toolbar button: its popup opens or closes; without one its background hears it.
    pub fn click_extension(&mut self, install: &str) {
        let Some(profile) = self.extension_profile() else { return };
        let open = self.rt().take_page(profile, install, PageKind::Popup);
        if let Some(page) = open {
            return page.close_popup();
        }
        if self.ext.closed_popup.take().is_some_and(|(p, i, at)| p == profile && i == install && at.elapsed() < POPUP_RECLICK) {
            return;
        }
        let front = self.model.active.map(|k| k.id as u64);
        let Some(tab) = self.tab_infos(profile).into_iter().find(|t| Some(t.id) == front) else { return };
        self.with_call(profile, |rt, call| rt.clicked(profile, install, &tab, call));
        if self.rt().has_popup(profile, install) {
            let button = crate::extensions::button_key(self, install);
            self.show_page(profile, install, PageKind::Popup, Some(&button));
        }
    }

    /// A classic install's button: its popup in a WebKit tab, else the way to one.
    pub fn click_classic(&mut self, key: &str) {
        let Some((false, profile)) = self.model.profile() else { return };
        if let Some(tab) = self.model.active.filter(|k| self.pages.get(k).is_some_and(|p| p.osr().is_some())) {
            return self.offer("This extension runs in WebKit tabs only.", "Reload in WebKit", move |s, _| s.switch_engine(tab));
        }
        let Some(extension) = self.classic_extension(key) else { return };
        crate::native::extensions::clear_denied_request(&self.seed(profile).to_uppercase(), key);
        let at = self.popup_place(Some(&crate::extensions::button_key(self, key)));
        if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
            rt.data().open_extension_popup(&extension, Some(at));
        }
    }

    fn shows_chromium(&self) -> bool {
        self.model.active.and_then(|k| self.pages.get(&k)).is_some_and(|p| p.engine() == WebEngine::Chromium)
    }

    /// The switched-on extensions that do not run in the shown tab, because it is Chromium's.
    pub fn extensions_missing_here(&self) -> Vec<String> {
        let Some(running) = self.extension_profile().filter(|_| self.shows_chromium()).and_then(|profile| self.ext.running.get(&profile)) else {
            return Vec::new();
        };
        running.iter().filter_map(|key| Some(shown(&self.classic_extension(key)?.name()))).collect()
    }

    fn classic_extension(&self, key: &str) -> Option<Extension> {
        self.ext.apps.iter().flatten().chain(self.ext.classic.values()).find(|e| e.key == key).cloned()
    }

    /// The buttons of the installs running in the shown profile: id, title, badge, icon, classic.
    pub fn extension_buttons(&self) -> Vec<Button> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        let tab = self.model.active.map(|k| k.id as u64);
        let mut out: Vec<Button> = self
            .rt()
            .actions(profile, tab)
            .into_iter()
            .map(|a| Button {
                id: a.install_id,
                title: a.state.title,
                badge: a.state.badge_text,
                colour: a.state.badge_color,
                icon: a.icon,
                classic: false,
                denied: false,
            })
            .collect();
        let (seed, chromium) = (self.seed(profile), self.shows_chromium());
        for key in self.ext.running.get(&profile).into_iter().flatten() {
            if let Some(e) = self.classic_extension(key) {
                let (name, icon) = (shown(&e.name()), self.ext.icons.get(key).cloned());
                let denied = crate::native::extensions::denied_request(&seed, key);
                let title = match (chromium, denied) {
                    (true, _) => format!("{name} \u{2014} runs in WebKit tabs"),
                    (_, true) => format!("{name} \u{2014} a request was denied"),
                    _ => name,
                };
                out.push(Button { id: key.clone(), title, badge: String::new(), colour: None, icon, classic: true, denied });
            }
        }
        out
    }

    pub fn open_options(&mut self, install: &str) {
        let Some(profile) = self.extension_profile() else { return };
        if self.rt().has_options(profile, install) {
            return self.show_page(profile, install, PageKind::Options, None);
        }
        let Some(row) = self.row(install) else { return };
        if let (Some(e), Some(rt)) = (self.ext.classic.get(&row.path), self.core.profiles.borrow().get(&(false, profile))) {
            rt.data().open_extension_options(e);
        }
    }

    fn open_panel(&mut self, profile: Id, install: &str) {
        let open = self.rt().page(profile, install, PageKind::SidePanel).is_some();
        if open && self.ext_here.panel.as_ref().is_some_and(|(p, i)| *p == profile && i == install) {
            return;
        }
        self.close_panel();
        // An install has one side panel; another window's gives way.
        self.each_window(|s| drop(s.ext_here.panel.take_if(|(p, i)| *p == profile && i == install)));
        let Some(host) = self.host().filter(|_| !self.pages_wait(profile)) else { return self.show_toast(NO_PAGE) };
        let Some(page) = self.open_page(profile, install, PageKind::SidePanel, &host) else { return };
        self.keep_page(profile, install, PageKind::SidePanel, page);
        self.ext_here.panel = Some((profile, install.to_owned()));
    }

    /// Closes the side panel; the extension hears it closed. Whether one was open.
    pub fn close_panel(&mut self) -> bool {
        let Some((profile, install)) = self.ext_here.panel.take() else { return false };
        let effects = self.rt().page_closed(profile, &install, PageKind::SidePanel);
        self.run_extension_effects(effects);
        true
    }

    /// The side panel's name while the shown space may see it.
    pub fn panel_name(&self) -> Option<String> {
        let (profile, install) = self.ext_here.panel.as_ref()?;
        let rt = self.ext.shared.rt.borrow();
        rt.page(*profile, install, PageKind::SidePanel)?;
        (self.extension_profile() == Some(*profile)).then(|| rt.loaded(*profile, install).map(|l| shown(&l.package.name))).flatten()
    }

    /// Puts the side panel's page where the shell laid its slot out.
    pub fn place_panel(&self, width: f32, height: f32) {
        let Some((profile, install)) = &self.ext_here.panel else { return };
        let Some(host) = crate::native::page_host(std::iter::once(&self.ext_here.panel_slot)) else { return };
        if let Some(page) = self.ext.shared.rt.borrow().page(*profile, install, PageKind::SidePanel) {
            page.dock(&host, Some((0.0, 0.0, width.into(), height.into())));
        }
    }

    /// Asks in the window whether the install's pages may reach `servers`, one question at a time.
    fn ask_servers(&mut self, profile: Id, request: u64, name: &str, servers: &[String]) {
        if self.ext.ask.is_some() || self.extension_profile() != Some(profile) {
            return self.fail(profile, request, "permissions.request: no window can ask for this profile now.");
        }
        if !self.ext.page_servers {
            self.show_toast(format!("\u{201C}{}\u{201D} asked to read other servers, which extensions can\u{2019}t do here yet.", shown(name)));
            return self.fail(profile, request, "permissions.request: this client cannot ask for servers yet.");
        }
        let (title, detail) = servers::question(&shown(name), servers);
        self.ext.ask = Some(Ask { profile, request, title, detail, since: Instant::now() });
        self.came_forward();
    }

    /// Whether a yes to the server question still waits, so a click meant for the page does not count.
    pub fn servers_guarded(&self) -> bool {
        self.ext.ask.as_ref().is_some_and(|a| self.waits(a.since))
    }

    pub fn answer_servers(&mut self, allow: bool) {
        if allow && self.servers_guarded() {
            return;
        }
        let Some(ask) = self.ext.ask.take() else { return };
        let allow = allow && self.extension_profile() == Some(ask.profile);
        let effects = self.rt().servers_answered(ask.profile, ask.request, allow, &self.core.disk, Instant::now());
        self.run_extension_effects(effects);
    }

    /// Grants or removes a server for the install's own pages, from Settings.
    pub fn set_server(&mut self, install: &str, server: &str, grant: bool) {
        let Some(profile) = self.extension_profile() else { return };
        let result = self.rt().set_server(profile, install, server, grant, &self.core.disk);
        match result {
            Ok(effects) => {
                self.ext.server = TextEdit::new("");
                self.run_extension_effects(effects);
            }
            Err(why) => self.ext.notices.push(why),
        }
    }

    pub fn wants_every_server(&self, install: &str) -> Option<(String, String)> {
        let name = self.row(install)?.name;
        Some(servers::question(&shown(&name), &[servers::EVERY.to_owned()]))
    }

    /// Takes the events that belong to extensions; gives the others back.
    pub fn extension_event(&mut self, key: TabKey, event: Event) -> Option<Event> {
        let profile = self.runs_for(key);
        match (event, profile) {
            (event @ Event::Committed { .. }, Some(profile)) => {
                self.extension_committed(key, profile);
                return Some(event);
            }
            (Event::ExtensionMessage { world, frame, origin, json }, Some(profile)) => {
                let from = Caller { install_id: world.install_id().to_owned(), from: From::Tab { tab: key.id as u64, frame }, origin };
                self.with_call(profile, |rt, call| rt.handle(profile, &from, &json, call));
            }
            (Event::ExtensionScriptDone { world, request, results }, Some(profile)) => {
                let effects = self.rt().script_done(profile, &world, request, results, Instant::now());
                self.run_extension_effects(effects);
            }
            (Event::StoreInstall(payload), _) => self.store_link(key, &payload),
            (Event::ExtensionMenu { install_id, id, ctx }, Some(_)) => self.pick_menu(key, install_id, id, *ctx),
            (Event::ExtensionMessage { .. } | Event::ExtensionScriptDone { .. } | Event::ExtensionMenu { .. }, None) => {}
            (event, _) => return Some(event),
        }
        None
    }

    /// An entry of a page's menu; WebKit's selection is read now, if the page is still the same.
    pub fn pick_menu(&mut self, key: TabKey, install: String, id: String, ctx: MenuContext) {
        let send = self.sender();
        match self.pages.get(&key).and_then(|p| p.webkit()).filter(|_| ctx.selection.is_some()) {
            Some(view) => view.selected_text(move |read, text| {
                if Url::parse(&read).ok().map(|u| u.origin()) == ctx.page.as_ref().map(Url::origin) {
                    let ctx = ctx.clone().with_selection(Some(&text));
                    send(Msg::MenuPicked { key, install: install.clone(), id: id.clone(), ctx });
                }
            }),
            None => send(Msg::MenuPicked { key, install, id, ctx }),
        }
    }

    /// What the installs add to the menu of a Chromium page.
    pub fn extension_menu(&self, key: TabKey, ctx: &MenuContext) -> Vec<engine::tarn_ext::MenuGroup> {
        let Some(profile) = self.runs_for(key) else { return Vec::new() };
        let policy = policy_of(&self.core, profile);
        self.rt().menu(profile, ctx, &Call { tabs: &[], store: None, policy: &policy, now: Instant::now() })
    }

    /// The page shows: its old ports end.
    fn extension_committed(&mut self, key: TabKey, profile: Id) {
        let held = self.model.tab(key).map(|t| (t.title.clone(), t.url.clone())).unwrap_or_default();
        let effects = self.rt().navigated(profile, key.id as u64, &held.0, Some(&held.1));
        self.run_extension_effects(effects);
    }

    /// Asks for the hosts the gate asked about, once the page's load has dropped the questions of
    /// the page before it.
    pub fn ask_extension_sites(&mut self, key: TabKey, url: &Url) {
        let Some(profile) = self.runs_for(key) else { return };
        let tab = key.id as u64;
        let host = url.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase());
        let asks = self.ext.shared.asks.borrow_mut().remove(&tab).unwrap_or_default();
        for (install, asked) in asks {
            let name = self.rt().loaded(profile, &install).map(|l| shown(&l.package.name));
            let Some(name) = name.filter(|_| Some(&asked) == host.as_ref()) else {
                self.rt().prompt_dropped(profile, &install, &asked);
                continue;
            };
            let send = self.sender();
            let (install_id, host) = (install.clone(), asked.clone());
            let prompt = Prompt::extension_access(name, install, asked, move |allow, remember| {
                if let Some(allow) = allow {
                    send(Msg::Answered(Answer { profile, install_id, host, allow, remember, tab: Some(tab) }));
                }
            });
            self.safety_event(key, Event::Prompt(prompt));
        }
    }

    /// Once a frame: what the engine, the workers and the clock report. True when a redraw is due.
    pub fn poll_extensions(&mut self, tx: &mut Tx) -> bool {
        let now = Instant::now();
        let msgs = std::mem::take(&mut *self.ext.queue.borrow_mut());
        let work: Vec<Work> = self.ext.work.1.try_iter().collect();
        let mut changed = !msgs.is_empty() || !work.is_empty() || self.poll_drawn_pages(tx);
        let waiting: Vec<Id> = self.ext.hold_until.iter().map(|(_, p, _)| *p).filter(|p| self.ext.holds.held(p)).collect();
        for msg in msgs {
            self.extension_msg(msg);
        }
        for work in work {
            self.extension_work(work);
        }
        let expired: Vec<(Id, u64)> = self.ext.hold_until.extract_if(.., |(at, ..)| *at <= now).map(|(_, p, hold)| (p, hold)).collect();
        for (profile, hold) in expired {
            self.ext.holds.expire(&profile, hold);
        }
        let due: Vec<Id> = self.ext.rules_due.extract_if(|_, at| *at <= now).map(|(p, _)| p).collect();
        for profile in due {
            self.apply_rules(profile);
            let effects = self.rt().rules_applied(profile);
            self.run_extension_effects(effects);
        }
        self.follow_policies();
        self.start_waiting();
        self.forget_closed_tabs();
        // Pages that waited for their extensions open at the next poll.
        changed |= waiting.iter().any(|p| !self.ext.holds.held(p));
        if let Some(until) = self.ext.hold_until.iter().map(|(at, ..)| *at).min() {
            tx.wake_after_key(crate::Wake::ExtensionHolds.key(), until.saturating_duration_since(now));
        }
        if self.ext.shared.rt.borrow().idle() {
            return changed;
        }
        if self.ext.listed.is_none_or(|at| now - at >= TABS_EVERY) {
            self.ext.listed = Some(now);
            for profile in self.ext.opened.clone() {
                if self.rt().wants_tab_events(profile) {
                    self.with_call(profile, |rt, call| rt.tabs_changed(profile, call));
                }
            }
        }
        if self.ext.ticked.is_none_or(|at| now - at >= TICK) {
            self.ext.ticked = Some(now);
            let (effects, expired) = self.rt().tick(now);
            self.run_extension_effects(effects);
            for profile in self.ext.opened.clone().into_iter().filter(|_| expired) {
                self.apply_rules(profile);
            }
        }
        tx.wake_after_key(crate::Wake::Extensions.key(), if self.ext.rules_due.is_empty() { TICK } else { runtime::RULES_DELAY });
        changed
    }

    /// A Shield level, a site's Lockdown or the global switch changed: everything that rests on it
    /// is worked out again. Profiles at Lockdown lose their extension pages at once.
    pub(super) fn follow_policies(&mut self) {
        for profile in self.ext.opened.clone() {
            let Policy { every_site, lockdown_hosts, level } = policy_of(&self.core, profile);
            let now = (every_site, lockdown_hosts, level);
            let was = self.ext.policies.insert(profile, now.clone());
            if was.as_ref() == Some(&now) {
                continue;
            }
            let policy = policy_of(&self.core, profile);
            self.each_window(|s| s.end_locked_auth(profile, &policy));
            let effects = self.rt().level_changed(profile, &policy, &self.core.disk);
            self.run_extension_effects(effects);
            if level == ShieldLevel::Lockdown {
                self.each_window(|s| drop(s.ext_here.panel.take_if(|(p, _)| *p == profile)));
                self.ext.ask.take_if(|a| a.profile == profile);
            }
            if was.is_some_and(|w| w.2 == ShieldLevel::Lockdown) {
                self.ext.opened.remove(&profile);
                self.open_extensions(profile);
            } else {
                self.settle(profile);
            }
        }
    }

    /// Opens the hidden pages that were asked for, once a window can hold them.
    fn start_waiting(&mut self) {
        if self.ext.starting.is_empty() {
            return;
        }
        let Some(host) = self.host() else { return };
        let (later, now) = std::mem::take(&mut self.ext.starting).into_iter().partition(|(profile, ..)| self.pages_wait(*profile));
        self.ext.starting = later;
        for (profile, install, kind) in now {
            if let Some(page) = self.open_page(profile, &install, kind, &host) {
                self.keep_page(profile, &install, kind, page);
            }
        }
    }

    fn forget_closed_tabs(&mut self) {
        let live = self.pages.keys().chain(self.parked.values().flat_map(|w| w.pages.keys()));
        let open: HashSet<u64> = live.filter(|k| !k.private).map(|k| k.id as u64).collect();
        if open == self.ext.tabs {
            return;
        }
        let gone: Vec<u64> = std::mem::replace(&mut self.ext.tabs, open.clone()).difference(&open).copied().collect();
        for tab in gone {
            let asks = self.ext.shared.asks.borrow_mut().remove(&tab).unwrap_or_default();
            for profile in self.ext.opened.clone() {
                for (install, host) in &asks {
                    self.rt().prompt_dropped(profile, install, host);
                }
            }
            let closed = self.core.disk.tab(tab as Id).is_err();
            let effects = self.rt().tab_gone(tab, closed);
            self.run_extension_effects(effects);
            for profile in self.ext.opened.clone().into_iter().filter(|_| closed) {
                self.apply_rules(profile);
            }
        }
    }

    fn extension_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Page { profile, install, kind, event: Event::Closed } | Msg::PageClosed { profile, install, kind } => {
                if kind == PageKind::Popup {
                    self.ext.closed_popup = Some((profile, install.clone(), Instant::now()));
                }
                self.each_window(|s| {
                    s.ext_here.panel.take_if(|(p, i)| kind == PageKind::SidePanel && *p == profile && *i == install);
                    s.ext_here.popup.take_if(|(p, i, k)| *k == kind && *p == profile && *i == install);
                });
                let effects = self.rt().page_closed(profile, &install, kind);
                self.run_extension_effects(effects);
            }
            Msg::Page { profile, install, kind, event: Event::ExtensionMessage { json, .. } } => {
                let from = Caller { install_id: install, from: From::Page(kind), origin: None };
                self.with_call(profile, |rt, call| rt.handle(profile, &from, &json, call));
            }
            Msg::Page { profile, event: Event::OpenTab { url, .. }, .. } => self.open_for_extension(profile, &url, true, false),
            Msg::Page { .. } => {}
            Msg::Answered(answer) => {
                self.rt().answer(&answer, &self.core.disk, Instant::now());
                self.apply_rules(answer.profile);
                if let Some(tab) = answer.tab.filter(|_| answer.allow) {
                    self.in_tab_window(tab, |s, key| {
                        if s.pages.contains_key(&key) {
                            s.reload_tab(key);
                        }
                    });
                }
            }
            Msg::CookiesRead { profile, request, jar } => self.with_call(profile, |rt, call| rt.cookies_read(profile, request, &jar, call)),
            Msg::CookieWritten { profile, request, result } => {
                let effects = self.rt().cookie_written(profile, request, result);
                self.run_extension_effects(effects);
            }
            Msg::DownloadStarted { profile, request, result } => {
                let effects = self.rt().download_started(profile, request, result);
                self.run_extension_effects(effects);
            }
            Msg::DownloadChanged { profile, download, state, filename } => {
                let effects = self.rt().download_changed(profile, download, state, filename.as_deref());
                self.run_extension_effects(effects);
            }
            Msg::MenuPicked { key, install, id, ctx } => {
                let Some(profile) = self.runs_for(key) else { return };
                let Some(tab) = self.tab_infos(profile).into_iter().find(|t| t.id == key.id as u64) else { return };
                self.with_call(profile, |rt, call| rt.menu_clicked(profile, &install, &id, &ctx, &tab, call));
            }
            Msg::RulesCompiled { profile, install, json, hold, lists } => {
                let current = self.rt().rules(profile).and_then(|r| r.get(&install)) == Some(&json);
                match lists {
                    Ok(lists) if current => self.set_webkit_rules(profile, &install, Some(&lists)),
                    Ok(_) => {}
                    Err(why) => eprintln!("tarn: an extension's rules failed to compile: {why}"),
                }
                self.ext.holds.compiled(&profile, hold);
                self.settle(profile);
            }
            Msg::Apps(found) => {
                for e in &found {
                    if let Some(icon) = classic_icon(e) {
                        self.ext.icons.insert(e.key.clone(), icon);
                    }
                }
                self.ext.apps = Some(found);
                for profile in self.ext.opened.clone() {
                    for row in self.rows(profile).into_iter().filter(|r| r.enabled && r.source == "appex") {
                        self.verify(row);
                    }
                }
            }
            Msg::Classic(row, read) => {
                let Some(row) = self.row_now(&row) else { return };
                match read {
                    Ok(e) => {
                        self.ext.verified.insert(row.path.clone());
                        self.keep_classic(&row.path, e);
                        self.settle(row.profile_id);
                        self.trial_ends(&row);
                    }
                    Err(_) if self.ext.trials.contains_key(&row.install_id) => self.trial_ends(&row),
                    Err(_) => self.turn_off(&row, "could not be loaded and was turned off."),
                }
            }
            Msg::ClassicOffer { generation, slot, unpacked, read } => {
                let offer = read.map(|e| {
                    let ((apis, optional), (hosts, optional_hosts)) = (e.api_permissions(), e.host_patterns());
                    let offer = Offer {
                        unpacked,
                        name: shown(&e.name()),
                        version: shown(&e.version()),
                        description: String::new(),
                        apis: [apis, optional].concat(),
                        optional: Vec::new(),
                        sites: [hosts, optional_hosts].concat(),
                        servers: Vec::new(),
                    };
                    (Box::new(offer), Some(e))
                });
                self.offered(generation, slot, offer);
            }
            Msg::Removed(row) => self.removed(&row),
            Msg::Emptied(profile) => {
                if let Some(rt) = self.core.profiles.borrow().get(&(false, profile)) {
                    rt.data().set_extensions(&[], &[], rt.profile.shield_level);
                }
                self.restart_extensions(profile);
            }
            Msg::HostDecision(d) => {
                let Some(profile) = self.profile_with_store(&d.seed) else { return };
                if let Some(row) = self.rows(profile).iter().find(|r| r.install_id == d.key || r.path == d.key) {
                    self.core.disk.set_extension_host(profile, &row.install_id, &d.host, d.allow).ok();
                }
            }
            Msg::OpenTab(store, url, front) => {
                if let Some(profile) = self.profile_with_store(&store) {
                    self.open_for_extension(profile, &url, front, front);
                }
            }
        }
    }

    /// An update WebKit was to start: it runs and the old version's files go, or it does not and
    /// the old version runs again.
    fn trial_ends(&mut self, row: &InstalledExtension) {
        let profile = row.profile_id;
        let Some(replaced) = self.ext.trials.remove(&row.install_id) else { return };
        let runs = self.ext.running.get(&profile).is_some_and(|r| r.contains(&row.install_id));
        // At Lockdown nothing runs, which says nothing about the update.
        let gone = if runs || policy_of(&self.core, profile).level == ShieldLevel::Lockdown {
            replaced.finish();
            replaced.previous().path.clone()
        } else {
            if let Err(why) = replaced.restore(&self.core.disk) {
                return self.ext.notices.push(why);
            }
            self.ext.notices.push(format!("{} could not start after the update; the previous version runs again.", shown(&replaced.previous().name)));
            row.path.clone()
        };
        self.ext.classic.remove(&gone);
        self.ext.verified.remove(&gone);
        if gone == row.path {
            let old = &replaced.previous().path;
            if let Some(icon) = self.ext.classic.get(old).and_then(classic_icon) {
                self.ext.icons.insert(row.install_id.clone(), icon);
            }
            self.restart_extensions(profile);
        }
    }

    fn keep_classic(&mut self, path: &str, e: Extension) {
        if let Some(icon) = classic_icon(&e) {
            self.ext.icons.insert(e.key.clone(), icon);
        }
        self.ext.classic.insert(path.to_owned(), e);
    }

    fn extension_work(&mut self, work: Work) {
        match work {
            Work::Loaded(row, result) => self.loaded(row, result),
            Work::Hashed(row, hash) => self.hashed(row, hash),
            Work::Fetched { generation, slot, got } => {
                if generation != self.ext.generation {
                    return slot.discard();
                }
                match got {
                    Ok(Got::Tarn(offer)) => self.offered(generation, slot, Ok((offer, None))),
                    Ok(Got::Classic(unpacked)) => {
                        let send = self.sender();
                        let (dir, id) = (unpacked.dir.clone(), slot.install_id.clone());
                        Extension::unpacked(&dir, &id, move |read| send(Msg::ClassicOffer { generation, slot, unpacked, read }));
                    }
                    Ok(Got::Choose(input, assets)) => {
                        self.ext.busy = None;
                        self.ext.choice = Some((input, assets));
                    }
                    Ok(Got::Current) => {
                        let name = slot.previous.as_ref().map_or_else(String::new, |p| shown(&p.name));
                        self.install_ended(Some(format!("{name} is up to date.")));
                    }
                    Err(why) => self.install_ended(Some(why)),
                }
            }
            Work::Catalog(result) => {
                self.ext.busy = None;
                match result {
                    Ok(index) => {
                        install::catalog_fetched(&self.core.disk, &index);
                        self.ext.catalog = Some(index);
                        self.follow_catalog();
                        if std::mem::take(&mut self.ext.checking_updates) {
                            self.queue_updates();
                        }
                    }
                    Err(why) => {
                        self.ext.checking_updates = false;
                        self.ext.notices.push(why);
                    }
                }
            }
        }
    }

    fn install_ended(&mut self, notice: Option<String>) {
        self.ext.busy = None;
        self.ext.notices.extend(notice);
        self.next_update();
    }

    /// Checks and unpacks a package off the main thread, one at a time; then the user is asked.
    pub fn install_extension(&mut self, what: Install, update_of: Option<&str>) {
        let Some(profile) = self.extension_profile().filter(|_| self.ext.busy.is_none() && self.ext.pending.is_none()) else { return };
        let network = what.needs_network();
        if network && !downloads_on(&self.core.disk) {
            return self.ext.notices.push(DOWNLOADS_OFF.to_owned());
        }
        let slot = match install::slot(&self.core.disk, profile, &root(), update_of, install::new_id) {
            Ok(slot) => slot,
            Err(why) => return self.ext.notices.push(why),
        };
        self.ext.choice = None;
        self.ext.busy = Some(if network { "Downloading\u{2026}" } else { "Unpacking\u{2026}" });
        self.ext.generation += 1;
        let (generation, revoked, seed) = (self.ext.generation, install::revoked(&self.core.disk), self.seed(profile));
        self.spawn(move || {
            let got = fetch(&crate::net::Net::new(), what, &slot, &revoked, &seed);
            Work::Fetched { generation, slot, got }
        });
    }

    /// A package is ready: the user is shown what it asks for before anything runs.
    fn offered(&mut self, generation: u64, slot: Slot, offer: Result<(Box<Offer>, Option<Extension>), String>) {
        if generation != self.ext.generation {
            return slot.discard();
        }
        let (offer, classic) = match offer {
            Ok(offer) => offer,
            Err(why) => {
                slot.discard();
                return self.install_ended(Some(shown(&why)));
            }
        };
        match install::pending(slot, *offer) {
            Ok(mut pending) => {
                pending.row.tarn_runtime = classic.is_none();
                self.ext.busy = None;
                self.ext.pending = Some((pending, classic));
                let agreed = self
                    .ext
                    .store_yes
                    .take()
                    .is_some_and(|(g, id)| g == generation && self.ext.pending.as_ref().is_some_and(|(p, _)| install::store_confirmed(&id, &p.row.source)));
                if agreed {
                    self.ext.pending_since = None;
                    return self.confirm_install();
                }
                self.ext.pending_since = Some(Instant::now());
                self.came_forward();
                self.open_settings(super::Section::Extensions);
            }
            Err(why) => self.install_ended(Some(why)),
        }
    }

    pub fn install_guarded(&self) -> bool {
        self.ext.pending_since.is_some_and(|at| self.waits(at))
    }

    pub fn confirm_install(&mut self) {
        if self.install_guarded() {
            return;
        }
        let Some((pending, classic)) = self.ext.pending.take() else { return };
        // The question may outlive the space it was asked in, or its level.
        if self.extension_profile() != Some(pending.slot.profile_id) {
            pending.slot.discard();
            return self.install_ended(Some(install::STORE_REFUSED.to_owned()));
        }
        let (row, update) = (pending.row.clone(), pending.slot.previous.is_some());
        match install::accept(&self.core.disk, &pending) {
            Ok((on, replaced)) => {
                match replaced {
                    Some(replaced) if on && classic.is_some() => _ = self.ext.trials.insert(row.install_id.clone(), replaced),
                    Some(replaced) => replaced.finish(),
                    None => {}
                }
                if let Some(e) = classic {
                    self.keep_classic(&row.path, e);
                }
                self.ext.fresh.insert(row.install_id.clone(), if update { Reason::Update } else { Reason::Install });
                self.restart_extensions(row.profile_id);
                self.install_ended(None);
            }
            Err(why) => self.install_ended(Some(why)),
        }
    }

    /// Ends the install under way, asked about or offered for choice.
    pub fn cancel_install(&mut self) {
        self.ext.generation += 1;
        self.ext.busy = None;
        self.ext.choice = None;
        self.ext.updates.clear();
        self.ext.checking_updates = false;
        if let Some((pending, _)) = self.ext.pending.take() {
            pending.slot.discard();
        }
    }

    /// Asks GitHub and the catalog for newer versions, only when the user presses the button.
    pub fn check_extension_updates(&mut self) {
        let Some(profile) = self.extension_profile().filter(|_| self.ext.busy.is_none()) else { return };
        if !downloads_on(&self.core.disk) {
            return self.ext.notices.push(DOWNLOADS_OFF.to_owned());
        }
        if install::catalog_configured() && self.rows(profile).iter().any(|r| r.source.starts_with("official:")) {
            self.ext.checking_updates = true;
            return self.fetch_catalog();
        }
        self.queue_updates();
    }

    fn queue_updates(&mut self) {
        let Some(profile) = self.extension_profile() else { return };
        let found = self.rows(profile).into_iter().filter_map(|r| Some((install::update_of(&r, self.ext.catalog.as_ref())?, r.install_id)));
        self.ext.updates = found.collect();
        if self.ext.updates.is_empty() {
            return self.ext.notices.push("Every extension is up to date.".to_owned());
        }
        self.next_update();
    }

    fn next_update(&mut self) {
        while self.ext.busy.is_none() && self.ext.pending.is_none() && !self.ext.updates.is_empty() {
            let (what, id) = self.ext.updates.remove(0);
            self.install_extension(what, Some(&id));
        }
    }

    pub fn fetch_catalog(&mut self) {
        if !install::catalog_configured() || self.ext.busy.is_some() {
            return;
        }
        if !downloads_on(&self.core.disk) {
            return self.ext.notices.push(DOWNLOADS_OFF.to_owned());
        }
        self.ext.busy = Some("Loading the official catalog\u{2026}");
        let last = self.core.disk.setting(install::CATALOG_SEEN_SETTING).ok().flatten().and_then(|v| v.parse().ok());
        let now = super::now().unsigned_abs() / 1000;
        self.spawn(move || Work::Catalog(install::fetch_catalog(&crate::net::Net::new(), &catalog_dir(), last, now, &install::catalog_key())));
    }

    /// The catalog's rows: id, name, description, version and whether it is installed.
    pub fn catalog_rows(&self) -> Vec<(String, String, String, String, bool)> {
        let rows = self.extension_profile().map(|p| self.rows(p)).unwrap_or_default();
        self.ext.catalog.as_ref().map(|c| install::catalog_rows(c, &rows)).unwrap_or_default()
    }

    pub fn install_official(&mut self, id: &str) {
        let entry = self.ext.catalog.as_ref().filter(|c| !shield::catalog::is_old(c, super::now().unsigned_abs() / 1000));
        match entry.and_then(|c| c.extensions.iter().find(|e| e.id == id).cloned()) {
            Some(entry) => self.install_extension(Install::Official(entry), None),
            None => self.ext.notices.push("Load the official list again first: it is more than 30 days old.".to_owned()),
        }
    }

    /// A user's click on Install in Tarn on one of Tarn's stores. It makes no request: the sheet it
    /// opens in Settings does, on a yes.
    fn store_link(&mut self, key: TabKey, payload: &str) {
        use engine::tarn_ext::StoreLink;
        if !self.core.admit_store_link(Instant::now()) {
            return;
        }
        match StoreLink::parse(payload) {
            Some(StoreLink::Theme(id)) => self.offer_theme(key, &id),
            Some(StoreLink::Extension(id)) => {
                let mut sheet = self.ext.offer.clone();
                match self.store_check(key, |context, catalog| sheet.offer(key, &id, context, catalog, Instant::now())) {
                    Ok(()) => {
                        self.ext.offer = sheet;
                        self.came_forward();
                        self.open_settings(super::Section::Extensions);
                    }
                    Err(why) => self.hold_warning(why),
                }
            }
            None => {}
        }
    }

    /// Runs one of the core's store steps with where the link was clicked and the catalog as it is.
    fn store_check<R>(&self, key: TabKey, step: impl FnOnce(install::StoreContext, install::StoreCatalog) -> R) -> R {
        let page = self.pages.get(&key).and_then(|p| p.url());
        let profile = self.runs_for(key).filter(|p| self.extension_profile() == Some(*p));
        let allowed = profile.is_some_and(|p| self.core.store_link_allowed(key.private, p, page.as_ref(), engine::tarn_ext::STORE_URL));
        let busy = self.ext.busy.is_some() || self.ext.pending.is_some() || self.ext.choice.is_some();
        let context = install::StoreContext { allowed, configured: install::catalog_configured(), downloads: downloads_on(&self.core.disk), busy };
        let (rows, revoked) = (profile.map(|p| self.rows(p)).unwrap_or_default(), install::revoked(&self.core.disk));
        let now = super::now().unsigned_abs() / 1000;
        step(context, install::StoreCatalog { index: self.ext.catalog.as_ref(), now, revoked: &revoked, installed: &rows })
    }

    /// The store sheet Settings shows: its token, title and lines.
    pub fn store_offer(&self) -> Option<(install::StoreToken, String, Vec<String>)> {
        let offer = self.ext.offer.shown()?;
        let (title, lines) = install::store_sheet(&offer.entry);
        Some((offer.token.clone(), title, lines))
    }

    pub fn store_offer_guarded(&self) -> bool {
        self.ext.offer.shown().is_some_and(|o| self.waits(o.shown))
    }

    pub fn cancel_store_offer(&mut self) {
        self.ext.offer.clear();
    }

    pub fn confirm_store_offer(&mut self, token: &install::StoreToken) {
        if self.store_offer_guarded() {
            return;
        }
        let Some(offer) = self.ext.offer.take(token, Instant::now()) else { return };
        match self.store_check(offer.tab, |context, catalog| install::store_confirm(&offer.entry, context, catalog)) {
            Ok(entry) => {
                let before = self.ext.generation;
                self.install_extension(Install::Official(*entry), None);
                // The sheet already said what it asks for, so its own package needs no second yes.
                self.ext.store_yes = (self.ext.generation != before).then_some((self.ext.generation, offer.entry.id));
            }
            Err(why) => self.ext.notices.push(why),
        }
    }

    /// A repository, or a Chrome Web Store page, which opens in a tab: Tarn asks the store nothing.
    pub fn install_from(&mut self, input: &str) {
        let input = input.trim().to_owned();
        if let Some(page) = browser_core::extensions::web_store_page(&input) {
            self.new_tab(&page);
            return self.ext.notices.push(browser_core::extensions::WEB_STORE_NOTE.to_owned());
        }
        if !input.is_empty() {
            self.install_extension(Install::Github(input), None);
        }
    }

    /// Asks for a package, or with `folder` for an unpacked one where one dialog cannot offer both.
    pub fn choose_package(&mut self, folder: bool, tx: &mut Tx) {
        if self.extension_profile().is_none() {
            return self.show_toast(install::STORE_REFUSED);
        }
        let options = rune::FileDialogOptions { title: "Install Extension".into(), allow_directories: true, ..Default::default() };
        let chosen = |s: &mut State, picked: rune::FileDialogResult, _: &mut Tx| {
            let Some(path) = s.picked_file(picked) else { return };
            if path.is_dir() || browser_core::ext_package::is_package_file(&path) {
                s.install_extension(Install::File(path), None);
            } else {
                s.show_toast("Choose a folder, or a .zip, .crx or .xpi extension file.");
            }
        };
        if folder { tx.open_folder(options, chosen) } else { tx.open_file(options, chosen) }
    }

    pub fn catalog_is_old(&self) -> bool {
        self.ext.catalog.as_ref().is_some_and(|c| shield::catalog::is_old(c, super::now().unsigned_abs() / 1000))
    }

    pub fn every_site_notice(&self) -> bool {
        !self.every_site_switch() && self.core.disk.setting(EVERY_SITE_NOTICE).ok().flatten().is_some()
    }

    pub fn dismiss_every_site_notice(&mut self) {
        self.core.disk.delete_setting(EVERY_SITE_NOTICE).ok();
    }

    pub fn extension_rows(&self) -> Vec<Row> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        let (rows, every) = (self.rows(profile), every_site_on(&self.core));
        let rt = self.ext.shared.rt.borrow();
        let app_of = |path: &str| self.ext.apps.iter().flatten().find(|a| a.path.to_string_lossy() == path);
        let mut out: Vec<Row> = rows
            .iter()
            .map(|r| {
                let id = &r.install_id;
                let running = rt.loaded(profile, id);
                let classic = self.ext.classic.get(&r.path);
                Row {
                    install: Some(id.clone()),
                    app: None,
                    name: shown(&format!("{} {}", r.name, r.version)),
                    badge: browser_core::extensions::badge(&r.source),
                    permissions: r.permissions.lines().map(shown).collect(),
                    enabled: r.enabled,
                    icon: running.and_then(|l| l.icon.clone()).or_else(|| self.ext.icons.get(classic_key(r)).cloned()),
                    all_sites: (may_use_all_sites(&r.source) && !every).then_some(r.all_sites),
                    options: rt.has_options(profile, id) || (r.enabled && classic.is_some_and(Extension::has_options)),
                    webkit_only: cfg!(target_os = "macos") && !r.tarn_runtime && running.is_none(),
                    apis: if r.tarn_runtime || running.is_some() { tarn::switches(r) } else { Vec::new() },
                    servers: rt.server_grants(profile, id, &self.core.disk).filter(|_| self.ext.page_servers),
                }
            })
            .collect();
        for app in self.ext.apps.iter().flatten().filter(|a| !rows.iter().any(|r| app_of(&r.path).is_some_and(|x| x.path == a.path))) {
            out.push(Row {
                install: None,
                app: Some(app.path.clone()),
                name: shown(&format!("{} {}", app.name(), app.version())),
                badge: browser_core::extensions::badge("appex"),
                permissions: app.permissions().iter().map(|p| shown(p)).collect(),
                enabled: false,
                icon: self.ext.icons.get(&app.key).cloned(),
                all_sites: None,
                options: false,
                webkit_only: true,
                apis: Vec::new(),
                servers: None,
            });
        }
        out
    }

    /// Turns an app's extension on for the first time; the list Settings shows is the consent.
    pub fn enable_app(&mut self, path: &Path) {
        let Some(profile) = self.extension_profile() else { return };
        let Some(app) = self.ext.apps.iter().flatten().find(|a| a.path == path) else { return };
        let row = InstalledExtension {
            profile_id: profile,
            install_id: install::new_id(),
            source: "appex".into(),
            path: path.to_string_lossy().into_owned(),
            name: app.name(),
            version: app.version(),
            permissions: confirmed(app),
            enabled: true,
            ..Default::default()
        };
        if self.core.disk.put_extension(&row).is_ok() {
            self.restart_extensions(profile);
        }
    }

    pub fn set_extension(&mut self, install: &str, on: bool) {
        let Some(row) = self.row(install) else { return };
        // Read and hashed again when it is next on; an app that changed is accepted by turning it on.
        self.ext.verified.remove(&row.path);
        if on && row.source == "appex" && !row.enabled {
            self.ext.repin.insert(row.install_id.clone());
        }
        if install::set_enabled(&self.core.disk, &row, on).is_ok() {
            self.restart_extensions(row.profile_id);
        }
    }

    pub fn set_extension_every_site(&mut self, install: &str, on: bool) {
        let Some(row) = self.row(install) else { return };
        match install::set_all_sites(&self.core.disk, &row, on) {
            Ok(()) => self.restart_extensions(row.profile_id),
            Err(why) => self.ext.notices.push(why),
        }
    }

    pub fn set_extension_api(&mut self, install: &str, api: &str, on: bool) {
        let Some(row) = self.row(install) else { return };
        self.ext.verified.remove(&row.path);
        if install::set_api_switch(&self.core.disk, &row, api, on).is_ok() {
            self.restart_extensions(row.profile_id);
        }
    }

    pub fn every_site_switch(&self) -> bool {
        every_site_on(&self.core)
    }

    /// `follow_policies` applies it to every open profile.
    pub fn set_every_site(&mut self, on: bool) {
        if self.core.disk.set_setting(EVERY_SITE_SETTING, if on { "on" } else { "off" }).is_err() {
            self.warn(browser_core::prefs::not_saved(EVERY_SITE_SETTING));
        }
    }

    pub fn bitwarden(&self) -> bool {
        BITWARDEN.on(&self.core.disk)
    }

    pub fn set_bitwarden(&mut self, on: bool) {
        if !self.core.set_switch(BITWARDEN, on) {
            return self.warn(browser_core::prefs::not_saved(BITWARDEN.key));
        }
        for profile in self.ext.opened.clone() {
            self.apply_classic(profile);
            self.drop_pages(profile, true);
        }
    }

    pub fn set_extension_downloads(&mut self, on: bool) {
        let key = browser_core::theme_fetch::DOWNLOADS_SETTING;
        if self.core.disk.set_setting(key, if on { "on" } else { "off" }).is_err() {
            self.warn(browser_core::prefs::not_saved(key));
        }
    }

    /// Forgets the install's answers for sites, kept and of this session.
    pub fn forget_extension(&mut self, install: &str) {
        let Some(row) = self.row(install) else { return };
        let done = self.rt().forget_answers(&self.core.disk, row.profile_id, install);
        crate::native::extensions::forget_session(&self.seed(row.profile_id).to_uppercase(), Some(classic_key(&row)));
        match done {
            Ok(()) => {
                self.settle(row.profile_id);
                self.show_toast("It asks again on every site");
            }
            Err(e) => self.ext.notices.push(e.to_string()),
        }
    }

    /// Removes the install with its storage, answers, servers and files.
    pub fn remove_extension(&mut self, install: &str) {
        let Some(row) = self.row(install) else { return };
        if !is_tarn(&row)
            && let Some(rt) = self.core.profiles.borrow().get(&(false, row.profile_id))
        {
            let (send, key) = (self.sender(), classic_key(&row).to_owned());
            return rt.data().remove_extension(&key, move || send(Msg::Removed(row)));
        }
        self.removed(&row);
    }

    /// Stops what runs in a profile being emptied and removes what it stored. `keeps`: the profile
    /// goes on with the same storage, so nothing starts there before that is gone.
    pub fn empty_extensions(&mut self, profile: Id, own_store: &str, keeps: bool) {
        self.stop_loaded(profile);
        let profiles = self.core.profiles.borrow();
        let rt = profiles.get(&(false, profile));
        if let Some(rt) = rt.filter(|rt| keeps && rt.profile.shield_level != ShieldLevel::Lockdown) {
            let send = self.sender();
            return rt.data().remove_extension_data(move || send(Msg::Emptied(profile)));
        }
        if let Some(rt) = rt {
            rt.data().set_extensions(&[], &[], rt.profile.shield_level);
        }
        crate::native::DataStore::wipe_extensions(own_store);
        drop(profiles);
        self.ext.opened.remove(&profile);
    }

    fn removed(&mut self, row: &InstalledExtension) {
        if let Err(why) = install::remove(&self.core.disk, &root(), row) {
            return self.ext.notices.push(why);
        }
        self.ext.classic.remove(&row.path);
        self.ext.verified.remove(&row.path);
        self.ext.open.take_if(|id| *id == row.install_id);
        self.restart_extensions(row.profile_id);
    }

    /// The running installs' commands in the shown profile: install, name to show, command, keys.
    pub fn extension_commands(&self) -> Vec<(String, String, String, Option<String>)> {
        let Some(profile) = self.extension_profile() else { return Vec::new() };
        let platform = tarn::manifest::platform();
        self.rt()
            .commands(profile)
            .into_iter()
            .map(|(install, name, c)| {
                let keys = c.shortcut(platform).map(|s| {
                    let key = match s.key.as_str() {
                        "comma" => ",",
                        "period" => ".",
                        k => k,
                    };
                    let held = [(s.primary, "mod+"), (s.control, "ctrl+"), (s.alt, "alt+"), (s.shift, "shift+")];
                    held.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect::<String>() + key
                });
                (install, tarn::command_label(&name, &c), c.name, keys)
            })
            .collect()
    }

    pub fn run_extension(&mut self, pick: ExtensionPick) {
        match pick {
            ExtensionPick::Options(install) => self.open_options(&install),
            ExtensionPick::Servers(install) => {
                self.ext.open = Some(install);
                self.ext.server = TextEdit::new("");
                self.ext.focus_server = true;
                self.open_settings(super::Section::Extensions);
            }
            ExtensionPick::Command(install, name) if name == "_execute_action" => self.click_extension(&install),
            ExtensionPick::Command(install, name) => {
                let Some(profile) = self.extension_profile() else { return };
                let front = self.model.active.map(|k| k.id as u64);
                let tab = self.tab_infos(profile).into_iter().find(|t| Some(t.id) == front);
                self.with_call(profile, |rt, call| rt.command(profile, &install, &name, tab.as_ref(), call));
            }
        }
    }

    /// The command bar's rows for extensions, none where they may not run.
    pub fn extension_picks(&self) -> Vec<(ExtensionPick, String)> {
        if self.extension_profile().is_none() {
            return Vec::new();
        }
        let options = self.extension_rows().into_iter().flat_map(|r| {
            let id = r.install.unwrap_or_default();
            let own = r.options.then(|| (ExtensionPick::Options(id.clone()), format!("Extension Options: {}", r.name)));
            let servers = r.servers.map(|_| (ExtensionPick::Servers(id), format!("Add Server: {}\u{2026}", r.name)));
            own.into_iter().chain(servers)
        });
        let commands = self.extension_commands().into_iter().map(|(install, label, name, _)| (ExtensionPick::Command(install, name), label));
        options.chain(commands).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExtensionPick {
    Options(String),
    /// The install's servers in Settings, with the field to add one ready.
    Servers(String),
    /// An install's command, by install and name.
    Command(String, String),
}

/// A toolbar button of a running install; `id` is the install's, or a classic one's key.
pub struct Button {
    pub id: String,
    pub title: String,
    pub badge: String,
    pub colour: Option<[u8; 4]>,
    pub icon: Option<Pixels>,
    pub classic: bool,
    /// A request of it was refused without a question since its button was last pressed.
    pub denied: bool,
}

/// Samples for the headless `--snap` scenes and the tests.
impl State {
    /// A loaded extension with a popup, options and a server it may be granted.
    pub fn demo_sign_in(&mut self) {
        self.demo_tabs();
        if let (Some(profile), Ok(url)) = (self.extension_profile(), Url::parse("https://accounts.example/login")) {
            self.sign_in(profile, 1, &url, "https://demo.chromiumapp.org/".into());
        }
    }

    pub fn demo_extension(&mut self) {
        let Some((false, profile)) = self.model.profile() else { return };
        let id = install::new_id();
        let dir = std::env::temp_dir().join(format!("tarn-demo-{id}"));
        let manifest = r#"{"manifest_version": 3, "name": "Vault", "version": "2.1", "description": "Fills in your passwords.",
            "browser_specific_settings": {"tarn": {"runtime": 1}}, "permissions": ["storage", "alarms"], "action": {"default_title": "Vault"},
            "host_permissions": ["https://vault.example/*"], "options_ui": {"page": "options.html"}}"#;
        if std::fs::create_dir_all(&dir).is_err() || std::fs::write(dir.join("manifest.json"), manifest).is_err() {
            return;
        }
        std::fs::write(dir.join("options.html"), "").ok();
        let Ok(package) = tarn::load(&dir, None, &id, "SEED", &[]) else { return };
        let row = InstalledExtension {
            profile_id: profile,
            install_id: id.clone(),
            source: "github:7:tarn/vault".into(),
            path: dir.to_string_lossy().into_owned(),
            name: "Vault".into(),
            version: "2.1".into(),
            sha256: browser_core::ext_package::tree_sha256(&dir).unwrap_or_default(),
            permissions: "storage\nalarms\nhttps://vault.example/*".into(),
            enabled: true,
            tarn_runtime: true,
            ..Default::default()
        };
        self.core.disk.put_extension(&row).ok();
        self.ext.open = Some(id);
        self.loaded(row, Ok(Box::new(package)));
    }

    pub fn demo_ask(&mut self) {
        self.ext.page_servers = true;
        if let Some(profile) = self.extension_profile() {
            self.ask_servers(profile, 1, "Vault", &["https://vault.example".into(), "http://192.168.1.4:8080".into()]);
        }
    }

    pub fn demo_consent(&mut self) {
        let Some(profile) = self.extension_profile() else { return };
        let Ok(slot) = install::slot(&self.core.disk, profile, &root(), None, install::new_id) else { return };
        let unpacked = Unpacked {
            owner_id: 0,
            asset: String::new(),
            release_tag: String::new(),
            dir: slot.dir.clone(),
            archive_sha256: String::new(),
            tree: String::new(),
            source: "github:7:tarn/vault".into(),
            official: None,
        };
        let offer = Offer {
            unpacked: Box::new(unpacked),
            name: "Vault".into(),
            version: "2.1".into(),
            description: "Fills in your passwords.".into(),
            apis: vec!["storage".into(), "alarms".into()],
            optional: Vec::new(),
            sites: vec!["https://*/*".into()],
            servers: Vec::new(),
        };
        let generation = self.ext.generation;
        self.offered(generation, slot, Ok((Box::new(offer), None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn vault() -> (State, String) {
        let mut s = fresh();
        s.ext.page_servers = true;
        s.demo_extension();
        let id = s.ext.open.clone().unwrap();
        (s, id)
    }

    // An open profile answers it, and WebKit's needs the main thread.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_question_about_a_site_outlives_the_load_that_raised_it() {
        let (mut s, id) = vault();
        s.new_tab("https://vault.example/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.ext.shared.asks.borrow_mut().insert(key.id as u64, vec![(id, "vault.example".into())]);
        let url = Url::parse("https://vault.example/").unwrap();
        crate::web::kit_event(&mut s, key, Event::Committed { url, title: String::new(), can_go_back: false, can_go_forward: false, error_page: false });
        assert!(s.front_prompt().is_some_and(|p| matches!(p.kind, engine::PromptKind::ExtensionAccess { .. })));
    }

    #[test]
    fn a_loaded_extension_has_its_button_options_and_switches() {
        let (s, id) = vault();
        assert_eq!(s.extension_buttons().iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Vault"]);
        let rows = s.extension_rows();
        assert_eq!((rows[0].install.as_deref(), rows[0].options, rows[0].badge.as_str()), (Some(id.as_str()), true, "Unverified · tarn/vault"));
        assert!(rows[0].apis.iter().any(|(api, _)| *api == "storage"));
        assert!(rows[0].all_sites.is_none(), "an unverified extension is never offered every site");
        assert!(s.extension_picks().iter().any(|(p, _)| *p == ExtensionPick::Options(id.clone())));
    }

    #[test]
    fn a_page_an_apps_extension_opens_becomes_a_tab_unless_it_is_on_the_local_network() {
        let mut s = fresh();
        let store = s.seed(s.extension_profile().unwrap()).to_uppercase();
        let open = |s: &mut State, store: &str, url: &str, front| s.extension_msg(Msg::OpenTab(store.into(), Url::parse(url).unwrap(), front));
        open(&mut s, &store, "https://help.test/", true);
        assert_eq!((s.active_tab().unwrap().url.as_str(), s.asked.len()), ("https://help.test/", 1), "shown, and its window comes forward");
        let tabs = s.model.tabs.len();
        open(&mut s, &store, "http://192.168.0.1/", true);
        open(&mut s, "another-store", "https://help.test/", true);
        assert_eq!((s.model.tabs.len(), s.asked.len()), (tabs, 1));
    }

    #[test]
    fn a_tab_an_extension_reloads_before_it_shows_stays_a_link() {
        for chromium in [false, true] {
            let mut s = fresh();
            let profile = s.extension_profile().unwrap();
            s.new_tab("https://a.test/");
            let key = s.model.active.unwrap();
            s.set_link(key, Some(None));
            s.pages.insert(key, if chromium { crate::web::tests_chromium_page() } else { crate::web::tests_page() });
            s.run_extension_effects(vec![Effect::ReloadTab { profile, tab: key.id as u64 }]);
            assert!(!s.pages.contains_key(&key) && browser_core::tabs::link_opener(&s.core, key).is_some());
        }
    }

    #[test]
    fn a_downloads_changes_reach_the_extensions_of_a_saved_profile_only() {
        let mut s = fresh();
        let profile = s.extension_profile().unwrap();
        let path = PathBuf::from("/tmp/f.zip");
        let running = || Event::DownloadProgress { id: 41, retry: None, path: path.clone(), done: 1, total: None, paused: false };
        s.download_event((true, profile), false, running());
        s.download_event((false, profile), false, running());
        s.download_event((false, profile), false, Event::DownloadCancelled(41));
        let done = Event::DownloadFinished { id: 42, url: None, path: path.clone(), started: std::time::SystemTime::now(), quarantined: true };
        s.download_event((false, profile), false, done);
        let said: Vec<_> = s
            .ext
            .queue
            .take()
            .into_iter()
            .filter_map(|m| if let Msg::DownloadChanged { download, state, filename, .. } = m { Some((download, state, filename)) } else { None })
            .collect();
        assert_eq!(said, [(41, "in_progress", None), (41, "interrupted", None), (42, "complete", Some("f.zip".into()))]);
    }

    #[test]
    fn a_notification_an_extension_clears_leaves_every_window() {
        let mut s = fresh();
        let profile = s.extension_profile().unwrap();
        let text = |t: &str| t.to_owned();
        let clear = |install: &str, id: &str| vec![Effect::Unnotify { profile, install_id: text(install), id: text(id) }];
        let (source, title, message) = (text("Shop"), text("Hello"), text("World"));
        s.run_extension_effects(vec![Effect::Notify { profile, install_id: text("shop"), id: text("n1"), source, title, message }]);
        s.open_window(super::super::windows::Start::New, &mut Tx::default());
        let (first, second) = (s.at.clone(), s.front.clone());
        assert_ne!(first, second);
        s.show(&second);
        for (install, id) in [("shop", "n2"), ("other", "n1")] {
            s.run_extension_effects(clear(install, id));
        }
        s.show(&first);
        assert!(s.toast.is_some(), "it is another notification");
        s.show(&second);
        s.run_extension_effects(clear("shop", "n1"));
        s.show(&first);
        assert!(s.toast.is_none());
    }

    #[test]
    fn an_extensions_download_finds_a_tab_of_its_profile_in_any_window_and_engine() {
        for page in [crate::web::tests_page, crate::web::tests_chromium_page] {
            let mut s = fresh();
            let profile = s.extension_profile().unwrap();
            let url = Url::parse("https://files.test/a.zip").unwrap();
            let asked = |s: &mut State| {
                s.extension_download(profile, 7, &url, None);
                let queue = s.ext.queue.take();
                queue.iter().filter(|m| matches!(m, Msg::DownloadStarted { profile: p, request: 7, .. } if *p == profile)).count()
            };
            s.new_tab("https://a.test/");
            let key = s.model.active.unwrap();
            assert_eq!(asked(&mut s), 0, "no page of the profile is open to check it");
            s.pages.insert(key, page());
            s.new_tab("https://b.test/");
            assert_eq!(asked(&mut s), 1, "a tab behind the one in front");
            s.open_window(super::super::windows::Start::New, &mut Tx::default());
            let second = s.front.clone();
            s.show(&second);
            assert_eq!((asked(&mut s), &s.at), (1, &second), "a tab of another window");
        }
    }

    #[test]
    fn an_extensions_download_never_uses_the_sign_ins_of_a_space() {
        let mut s = fresh();
        let profile = s.extension_profile().unwrap();
        let url = Url::parse("https://files.test/a.zip").unwrap();
        let tab = |s: &mut State, store: Option<&str>| {
            s.new_tab("https://a.test/");
            let mut page = crate::web::tests_page();
            page.store = store.map(str::to_owned);
            s.pages.insert(s.model.active.unwrap(), page);
        };
        let asked = |s: &mut State| {
            s.extension_download(profile, 7, &url, None);
            s.ext.queue.take().iter().filter(|m| matches!(m, Msg::DownloadStarted { .. })).count()
        };
        tab(&mut s, Some("bank"));
        assert_eq!(asked(&mut s), 0, "only a tab with a space's own sign-ins is open");
        tab(&mut s, None);
        assert_eq!(asked(&mut s), 1);
    }

    #[test]
    fn the_end_of_a_wait_for_extensions_asks_for_another_poll() {
        let mut s = fresh();
        let profile = s.core.disk.profiles().unwrap()[0].id;
        let hold = s.ext.holds.open(profile, HashSet::from(["a".to_owned()])).unwrap();
        s.ext.hold_until.push((Instant::now() + load_hold::LIMIT, profile, hold));
        assert!(!s.poll_extensions(&mut Tx::default()));
        s.ext.hold_until[0].0 = Instant::now();
        assert!(s.poll_extensions(&mut Tx::default()), "the page that waited opens at once");
        assert!(!s.poll_extensions(&mut Tx::default()));
    }

    #[test]
    fn an_extensions_sign_in_opens_over_the_page_and_ends_at_its_redirect() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let (shown, profile) = (s.model.active, s.extension_profile().unwrap());
        let url = |u: &str| Url::parse(u).unwrap();
        let start = |s: &mut State, request| {
            let redirect = "https://abc.chromiumapp.org/".to_owned();
            s.run_extension_effects(vec![Effect::AuthFlow { profile, request, url: url("https://auth.test/login"), redirect }]);
            s.tools.peek.as_ref().map(|p| p.key)
        };
        let waits = |s: &State| s.auth().map(|a| a.request);
        let key = start(&mut s, 1).unwrap();
        assert_eq!((s.model.active, browser_core::tabs::link_opener(&s.core, key)), (shown, Some(None)), "the extension's link");
        let gate = s.auth_gate(key).unwrap();
        assert!(gate(&url("https://auth.test/next")) && !gate(&url("https://abc.chromiumapp.org/cb?code=1")));
        start(&mut s, 2);
        s.keep_peek(false);
        s.open_peek(None, "https://auth.test/mail", Some(None));
        assert_eq!(waits(&s), Some(1), "neither a second one, a shortcut nor another app's link ends it");
        s.new_tab("https://mail.test/");
        assert_eq!(waits(&s), Some(1), "nor does another tab, where its code may be");
        assert!(!s.on_screen().contains(&key) && s.tab(key).is_some_and(|t| t.host == "auth.test"), "its page hides and its site stays named");
        assert!(!s.close_tools() && waits(&s).is_some(), "Esc is the other page's");
        s.let_sleep([key]);
        assert!(s.model.lifecycle.live().any(|k| k == key), "its page does not sleep");
        s.open_peek(s.model.active, "https://mail.test/link", None);
        assert_eq!(waits(&s), Some(1), "a link peeked at becomes a tab");
        s.select_key(shown.unwrap());
        assert!(s.on_screen().contains(&key), "it shows again over the tab it was opened on");
        let popup = s.auth_event(key, Event::OpenTab { url: url("https://auth.test/help"), from: None, background: false, split: false });
        assert!(matches!(popup, Some(Event::RebuildForLink(_))), "it stays in its one page");
        assert!(s.auth_event(key, Event::AgentHeld(url("https://abc.chromiumapp.org/cb?code=1"))).is_none());
        assert!(waits(&s).is_none() && s.model.tab(key).is_none(), "nothing of it stays");
        let key = start(&mut s, 3).unwrap();
        s.close_tab(key);
        s.poll_peek();
        assert!(waits(&s).is_none());
        start(&mut s, 4);
        s.run_extension_effects(vec![Effect::EndAuthFlow { profile, request: 4 }]);
        assert!(waits(&s).is_none());
    }

    /// A sign-in over the first tab, as the user left it for another space.
    fn left_sign_in() -> (State, TabKey, Id) {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let profile = s.extension_profile().unwrap();
        s.sign_in(profile, 1, &Url::parse("https://auth.test/login").unwrap(), "https://abc.chromiumapp.org/".into());
        let key = s.tools.peek.as_ref().unwrap().key;
        (s, key, profile)
    }

    #[test]
    fn a_sign_in_left_for_another_space_is_named_by_the_site_it_is_on() {
        let (mut s, key, _) = left_sign_in();
        s.private_space();
        crate::web::tests_commit(&mut s, key, "https://other.test/consent");
        let named = |s: &State| s.tools.peek.as_ref().unwrap().tab.as_ref().unwrap().host.clone();
        assert_eq!(named(&s), "other.test");
        assert_eq!(s.core.disk.tab(key.id).unwrap().url, "https://other.test/consent", "so its page is not covered once shown");
    }

    #[test]
    fn the_burner_keeps_its_one_tab_while_a_sign_in_waits() {
        let (mut s, _, _) = left_sign_in();
        s.open_burner();
        s.new_tab("https://b.test/");
        let burner = s.model.active;
        s.open_peek(burner, "https://c.test/", None);
        assert_eq!((s.current().tabs.len(), s.model.active, s.tab(burner.unwrap()).unwrap().host.as_str()), (1, burner, "c.test"));
        s.open_peek(None, "https://d.test/", Some(None));
        assert_eq!(s.current().tabs.len(), 1);
        assert!(s.auth().is_some(), "the sign-in still waits");
    }

    #[test]
    fn lockdown_ends_a_sign_in_that_waits() {
        let policy = |level, hosts: &[&str]| Policy { every_site: false, lockdown_hosts: hosts.iter().map(|h| (*h).to_owned()).collect(), level };
        let (mut s, _, profile) = left_sign_in();
        s.end_locked_auth(profile, &policy(ShieldLevel::Strict, &["other.test"]));
        s.end_locked_auth(profile + 1, &policy(ShieldLevel::Lockdown, &[]));
        assert!(s.auth().is_some());
        s.end_locked_auth(profile, &policy(ShieldLevel::Standard, &["auth.test"]));
        assert!(s.auth().is_none(), "the site it is on");
        let (mut s, _, profile) = left_sign_in();
        s.ext.opened.insert(profile);
        s.follow_policies();
        assert!(s.auth().is_some());
        s.set_shield(ShieldLevel::Lockdown);
        s.follow_policies();
        assert!(s.auth().is_none(), "the profile");
    }

    #[test]
    fn a_cookie_both_engines_hold_is_listed_once_as_chromium_has_it() {
        let cookie = |name: &str, value: &str| Cookie {
            name: name.into(),
            value: value.into(),
            domain: "a.test".into(),
            host_only: true,
            path: "/".into(),
            secure: true,
            http_only: false,
            same_site: engine::cookies::SameSite::Lax,
            expires: None,
            partitioned: false,
        };
        let jar = one_jar(vec![cookie("id", "webkit"), cookie("only", "w")], vec![cookie("id", "chromium")]);
        assert_eq!(jar.iter().map(|c| (&*c.name, &*c.value)).collect::<Vec<_>>(), [("id", "chromium"), ("only", "w")]);
    }

    #[test]
    fn deleting_everything_or_the_profile_stops_its_extensions() {
        let (mut s, id) = vault();
        let profile = s.model.profile().unwrap().1;
        let stopped = |s: &mut State| s.rt().loaded(profile, &id).is_none() && s.ext.verified.is_empty() && !s.ext.opened.contains(&profile);
        assert!(!stopped(&mut s));
        s.delete_profile_data();
        assert!(stopped(&mut s) && s.rows(profile).len() == 1, "the install stays, to be read again");

        let (mut s, id) = vault();
        let profile = s.model.profile().unwrap().1;
        s.developer_profile();
        assert!(s.delete_profile(profile));
        assert!(s.rt().loaded(profile, &id).is_none() && s.ext.verified.is_empty());
    }

    #[test]
    fn an_outdated_chromium_opened_again_or_closed_starts_extensions_again() {
        for ends in [false, true] {
            let (mut s, _) = vault();
            let profile = s.model.profile().unwrap().1;
            s.demo_outdated(28);
            s.core.continue_chromium(true);
            if ends {
                s.poll_outdated();
                s.demo_extension();
                s.stop_outdated();
            }
            let id = s.ext.open.clone().unwrap();
            s.ext.opened.insert(profile);
            s.new_tab("https://a.test/");
            let key = s.model.active.unwrap();
            s.pages.insert(key, crate::web::tests_page());
            assert!(s.rt().loaded(profile, &id).is_some() && s.poll_outdated());
            assert_eq!(s.pages.contains_key(&key), !ends, "an open page keeps what was typed in it");
            assert!(s.rt().loaded(profile, &id).is_none() && s.ext.verified.is_empty() && !s.ext.opened.contains(&profile), "to be read again");
        }
    }

    #[test]
    fn a_profile_that_leaves_a_shared_store_reads_its_extensions_again() {
        type Leaves = fn(&mut State, Id);
        let parted: Leaves = |s, owner| {
            s.core.disk.set_profile_shield_level(owner, ShieldLevel::Lockdown).unwrap();
            s.part_from_lockdown();
        };
        let emptied: Leaves = |s, owner| {
            s.empty_shared("0b0b", owner, false);
        };
        for leaves in [parted, emptied] {
            let (mut s, id) = vault();
            let borrower = s.model.profile().unwrap().1;
            let owner = s.core.disk.create_profile("Owner", "0b0b", false).unwrap().id;
            s.core.disk.set_setting(&browser_core::shared_key(borrower), "0b0b").unwrap();
            s.core.disk.change_extension_storage(borrower, &id, &[("key".into(), Some("1".into()))]).unwrap();
            s.ext.opened.insert(borrower);
            leaves(&mut s, owner);
            assert_ne!(s.core.disk.setting(&browser_core::shared_key(borrower)).unwrap().as_deref(), Some("0b0b"));
            assert!(s.rt().loaded(borrower, &id).is_none() && s.ext.verified.is_empty(), "nothing goes on in the old store");
            assert_eq!((s.core.disk.extension_storage(borrower, &id).unwrap().len(), s.rows(borrower).len()), (1, 1), "what it stored stays");
        }
    }

    #[test]
    fn choosing_lockdown_reaches_a_profiles_extensions_at_once() {
        let (mut s, _) = vault();
        let profile = s.model.profile().unwrap().1;
        s.ext.opened.insert(profile);
        s.set_shield(ShieldLevel::Lockdown);
        assert_eq!(s.ext.policies[&profile].2, ShieldLevel::Lockdown, "their pages close before the store goes");
    }

    #[test]
    fn settings_grant_only_a_server_the_extension_asks_for() {
        let (mut s, id) = vault();
        s.set_server(&id, "https://other.example", true);
        assert!(s.extension_rows()[0].servers.as_ref().unwrap().0.is_empty() && !s.ext.notices.is_empty());
        s.set_server(&id, "https://vault.example", true);
        assert_eq!(s.extension_rows()[0].servers, Some((vec!["https://vault.example".to_owned()], false)));
        s.set_server(&id, "https://vault.example", false);
        assert!(s.extension_rows()[0].servers.as_ref().unwrap().0.is_empty());
    }

    #[test]
    fn nothing_of_extensions_shows_or_changes_in_a_private_space_or_at_lockdown() {
        let (mut s, id) = vault();
        let hidden = |s: &mut State| {
            assert!(s.extension_buttons().is_empty() && s.extension_rows().is_empty() && s.extension_picks().is_empty());
            s.set_server(&id, "https://vault.example", true);
            s.install_extension(Install::File("/nowhere".into()), None);
            assert!(s.ext.busy.is_none());
        };
        s.private_space();
        hidden(&mut s);
        s.switch_space(0);
        s.set_shield(ShieldLevel::Lockdown);
        hidden(&mut s);
        s.set_shield(ShieldLevel::Standard);
        assert!(s.extension_rows()[0].servers.as_ref().unwrap().0.is_empty(), "no server was granted meanwhile");
    }

    #[test]
    fn a_page_is_handed_its_extensions_entries_only_where_they_may_run() {
        #[derive(Default)]
        struct Menu(RefCell<Option<engine::tarn_ext::PageEntries>>);
        impl ExtensionView for Menu {
            fn set_extension_gate(&self, _: Gate) {}
            fn set_extension_menu(&self, _: engine::tarn_ext::ExtensionMenu) {}
            fn set_page_menu(&self, entries: engine::tarn_ext::PageEntries) {
                self.0.replace(Some(entries));
            }
            fn add_extension_scripts(&self, _: Rc<engine::tarn_ext::WorldScripts>) {}
            fn remove_extension_scripts(&self, _: &World) {}
            fn post_extension_message(&self, _: &World, _: Option<engine::tarn_ext::FrameId>, _: &str) {}
            fn run_extension_script(&self, _: &World, _: &engine::tarn_ext::ScriptRun, _: u64) {}
        }
        let (mut s, _) = vault();
        s.new_tab("https://vault.example/");
        let handed = |s: &State, level| {
            let menu = Menu::default();
            s.attach_extensions(s.model.active.unwrap(), &menu, level);
            menu.0.take().is_some()
        };
        assert!(handed(&s, ShieldLevel::Standard));
        s.private_space();
        s.new_tab("https://vault.example/");
        assert!(!handed(&s, ShieldLevel::Standard));
        s.switch_space(0);
        s.open_burner();
        s.new_tab("https://vault.example/");
        assert!(s.model.burner_shown() && !handed(&s, ShieldLevel::Strict));
    }

    #[test]
    fn a_server_question_needs_a_settled_yes_and_ends_with_lockdown() {
        let (mut s, _) = vault();
        let (_, profile) = s.model.profile().unwrap();
        s.ask_servers(profile, 1, "Vault", &["https://192.168.1.4".into()]);
        assert!(s.ext.ask.as_ref().unwrap().detail.contains("on your own network"));
        s.answer_servers(true);
        assert!(s.ext.ask.is_some(), "a yes in the first moment is a click meant for something else");
        s.ext.opened.insert(profile);
        s.set_shield(ShieldLevel::Lockdown);
        s.follow_policies();
        assert!(s.ext.ask.is_none());
    }

    #[test]
    fn a_server_question_ends_a_pages_full_screen() {
        let (mut s, _) = vault();
        let (_, profile) = s.model.profile().unwrap();
        s.new_tab("https://a.test/");
        s.page_fullscreen = s.model.active;
        s.follow_page_fullscreen();
        assert!(crate::views::alone(&s));
        s.ask_servers(profile, 1, "Vault", &["https://a.example".into()]);
        s.follow_page_fullscreen();
        assert!(s.page_fullscreen.is_none(), "the question is seen");
    }

    #[test]
    fn a_store_offer_takes_no_yes_in_its_first_moment_and_says_so() {
        let (mut s, tx) = (fresh(), &mut Tx::default());
        s.new_tab("https://a.test/");
        let entry = shield::catalog::Entry {
            id: "vault".into(),
            name: "Vault".into(),
            description: String::new(),
            version: "1".into(),
            url: String::new(),
            sha256: String::new(),
            size: 0,
            permissions: Vec::new(),
            optional_permissions: Vec::new(),
            hosts: Vec::new(),
        };
        s.ext.offer.show(s.model.active.unwrap(), entry, Instant::now());
        s.came_forward();
        let token = s.store_offer().unwrap().0;
        s.poll_safety(tx);
        s.confirm_store_offer(&token);
        assert!(s.store_offer_guarded() && s.store_offer().is_some());
        std::thread::sleep(browser_core::prompts::BYPASS_DELAY);
        assert!(s.poll_safety(tx) && !s.store_offer_guarded(), "it takes a yes and is drawn so");
        s.confirm_store_offer(&token);
        assert!(s.store_offer().is_none());
    }

    #[test]
    fn where_pages_cannot_read_servers_nobody_is_asked_and_nothing_is_offered() {
        let (mut s, id) = vault();
        s.set_server(&id, "https://vault.example", true);
        s.ext.page_servers = false;
        let (_, profile) = s.model.profile().unwrap();
        s.ask_servers(profile, 1, "Vault", &["https://b.example".into()]);
        assert!(s.ext.ask.is_none() && s.toast.is_some());
        assert!(s.extension_rows()[0].servers.is_none());
        assert_eq!(s.page_servers(profile, &id, PageKind::Popup), (None, Vec::new()), "an earlier grant holds nothing");
    }

    #[test]
    fn a_second_question_is_refused_while_one_is_open() {
        let (mut s, _) = vault();
        let (_, profile) = s.model.profile().unwrap();
        s.ask_servers(profile, 1, "Vault", &["https://a.example".into()]);
        s.ask_servers(profile, 2, "Vault", &["https://b.example".into()]);
        assert_eq!(s.ext.ask.as_ref().map(|a| a.request), Some(1));
    }

    #[test]
    fn removing_an_extension_takes_its_grants_with_it() {
        let (mut s, id) = vault();
        let (_, profile) = s.model.profile().unwrap();
        s.set_server(&id, "https://vault.example", true);
        s.remove_extension(&id);
        assert!(s.extension_rows().is_empty() && s.extension_buttons().is_empty());
        assert!(s.core.disk.extension_page_origins(profile, &id).unwrap().is_empty());
    }

    #[cfg(all(target_os = "linux", not(feature = "chromium-pages")))]
    #[test]
    fn a_space_with_its_own_sign_ins_runs_the_profiles_extensions_until_they_go() {
        let (mut s, id) = vault();
        let profile = s.extension_profile().unwrap();
        assert!(s.engine.open_profile(&s.core, false, profile));
        s.set_separate(&s.model.current_space().unwrap().clone(), true);
        s.sync_scripts(profile);
        s.set_webkit_rules(profile, &id, Some(&FilterLists::of_extension("tarn-ext-list", "[]")));
        let held = |s: &State| s.core.profiles.borrow()[&(false, profile)].stores().map(crate::native::extension_parts).collect::<Vec<_>>();
        assert_eq!(held(&s), [(1, 1), (1, 1)], "scripts and rules, with no page open");
        s.set_webkit_rules(profile, &id, None);
        s.remove_extension(&id);
        assert_eq!(held(&s), [(0, 0), (0, 0)]);
    }

    #[test]
    fn a_catalog_that_withdraws_a_running_extension_turns_it_off_at_once() {
        let (mut s, id) = vault();
        let profile = s.extension_profile().unwrap();
        let mut row = s.row(&id).unwrap();
        (row.source, row.archive_sha256) = ("official:vault".into(), "ab".into());
        s.core.disk.put_extension(&row).unwrap();
        s.ext.opened.insert(profile);
        s.follow_catalog();
        assert!(s.row(&id).unwrap().enabled && !s.extension_buttons().is_empty(), "nothing was withdrawn");
        s.core.disk.set_setting(install::REVOKED_SETTING, "vault ab").unwrap();
        s.follow_catalog();
        assert!(!s.row(&id).unwrap().enabled && s.extension_buttons().is_empty());
        assert!(s.ext.notices[0].ends_with(WITHDRAWN));
    }

    #[test]
    fn a_command_opens_the_servers_of_an_extension_that_asks_for_some() {
        let (mut s, id) = vault();
        s.ext.open = None;
        let (pick, title) = s.extension_picks().into_iter().find(|(p, _)| matches!(p, ExtensionPick::Servers(_))).unwrap();
        assert!(title.starts_with("Add Server: "));
        s.run_extension(pick);
        assert_eq!(s.ext.open, Some(id));
        assert!(s.want_settings && s.ext.focus_server);
    }

    #[test]
    fn the_notice_about_every_site_stays_until_it_is_read() {
        let mut s = fresh();
        s.core.disk.set_setting(EVERY_SITE_NOTICE, "1").unwrap();
        assert!(!s.every_site_notice(), "every site is allowed anyway");
        s.set_every_site(false);
        assert!(s.every_site_notice());
        s.dismiss_every_site_notice();
        assert!(!s.every_site_notice());
    }

    #[test]
    fn consent_is_asked_in_settings_and_cancel_leaves_nothing() {
        let mut s = fresh();
        s.demo_consent();
        assert!(s.want_settings && s.section == crate::state::Section::Extensions);
        s.confirm_install();
        assert!(s.ext.pending.is_some(), "the first moment takes no yes");
        s.cancel_install();
        assert!(s.ext.pending.is_none() && s.extension_rows().is_empty());
    }

    #[test]
    fn a_question_of_an_extension_is_drawn_again_once_it_takes_a_yes() {
        let (mut s, _) = vault();
        let (_, profile) = s.model.profile().unwrap();
        let tx = &mut Tx::default();
        let asks: [&dyn Fn(&mut State); 2] = [&State::demo_consent, &|s| s.ask_servers(profile, 1, "Vault", &["https://a.example".into()])];
        for ask in asks {
            s.tests_settle();
            s.poll_safety(tx);
            assert!(!s.poll_safety(tx));
            ask(&mut s);
            assert!(!s.poll_safety(tx) && (s.install_guarded() || s.servers_guarded()));
            std::thread::sleep(browser_core::prompts::BYPASS_DELAY);
            assert!(s.poll_safety(tx) && !s.install_guarded() && !s.servers_guarded());
        }
    }
}
