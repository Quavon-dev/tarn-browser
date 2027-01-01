// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use engine::Event;
use shield::ShieldLevel;
use shield::matcher::Matcher;
use store::{Id, Profile, Store, WebEngine};
use url::Url;

pub mod agent;
pub mod ai_features;
pub mod assistant;
pub mod backdrop;
pub mod backdrop_file;
pub mod bookmark_html;
pub mod bookmarks;
pub mod browse;
pub mod calendar;
pub mod capture;
pub mod cert_error;
pub mod cleanup;
pub mod closed;
pub mod command;
#[cfg(target_os = "macos")]
pub mod container;
pub mod crash;
pub mod creature;
pub mod creature_file;
pub mod creature_flock;
pub mod creature_paint;
pub mod data;
pub mod deck;
pub mod devtools;
pub mod easel;
pub mod effect_file;
pub mod effects;
pub mod ext_package;
pub mod extensions;
pub mod find;
pub mod floating;
pub mod focus;
pub mod fog;
pub mod formula;
pub mod frame;
pub mod fullscreen;
pub mod gesture;
pub mod github;
pub mod glyphs;
pub mod haptics;
pub mod hints;
pub mod history_days;
pub mod hover;
pub mod https_page;
pub mod icon;
pub mod import;
pub mod incoming;
pub mod layout;
pub mod library;
pub mod licences;
pub mod link_status;
pub mod live_folder;
pub mod load_error;
pub mod measure;
pub mod media;
pub mod memory;
pub mod menus;
pub mod motion;
pub mod notes;
pub mod onboarding;
pub mod open_file;
pub mod page_history;
pub mod page_ops;
pub mod pages;
pub mod palette;
pub mod passwords;
pub mod permissions;
pub mod prefs;
pub mod profile_data;
pub mod profiles;
pub mod prompts;
pub mod quick_links;
pub mod routing;
pub mod schedule;
pub mod settings;
pub mod settings_layout;
pub mod shield_card;
pub mod shortcuts;
pub mod sidebar;
pub mod sidebar_lines;
pub mod site;
pub mod snapshot;
pub mod snippets;
pub mod space_card;
pub mod space_share;
pub mod split;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub mod staleness;
pub mod suggest;
pub mod switcher;
pub mod sync;
pub mod system_screenshots;
pub mod tab_menu;
pub mod tabs;
pub mod tarn_ext;
pub mod text;
pub mod theme;
pub mod theme_fetch;
pub mod theme_library;
pub mod tilt;
pub mod tls;
pub mod toast;
pub mod type_scale;
pub mod undo;
pub mod voice;
pub mod windows;

pub use data::WebsiteData;

#[cfg(test)]
pub(crate) type TestCore = Core<data::fake::Memory>;
pub use site::{Overrides, Sets, SiteRules, effective_level};

pub const LICENCE: &str = "GNU GPL v3 or later";
pub const SOURCE_URL: &str = env!("CARGO_PKG_REPOSITORY");
pub const LICENCE_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");
pub const PRIVACY_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/PRIVACY.md");
pub const IMPRINT_URL: &str = "https://tarnbrowser.com/imprint";
pub const LINUX_LICENCES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/raw/v", env!("CARGO_PKG_VERSION"), "/packaging/third-party-licenses-linux.txt");

pub const VERSION: &str = match option_env!("TARN_BUILD_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Whether this build is for release, as the release workflow marks it.
pub fn release_build() -> bool {
    option_env!("TARN_RELEASE_BUILD").is_some_and(|v| !v.is_empty())
}

/// Where Tarn keeps its data: `TARN_DATA_DIR`, else `base`, else a portable Tarn's folder, else
/// the platform's default. iOS and Android have none, so their host passes `base`.
pub fn data_dir(base: Option<&Path>) -> Option<PathBuf> {
    let platform = if cfg!(windows) { "LOCALAPPDATA" } else { "XDG_DATA_HOME" };
    resolve_data_dir(std::env::var_os("TARN_DATA_DIR"), base.map(Path::to_owned).or_else(portable_dir), std::env::home_dir(), std::env::var_os(platform))
}

/// Why Tarn must not start: `TARN_DATA_DIR` is set but empty, which would put the data into whatever
/// folder Tarn was started from.
pub fn data_dir_refused() -> Option<&'static str> {
    refused_data_dir(std::env::var_os("TARN_DATA_DIR").as_deref())
}

fn refused_data_dir(tarn: Option<&std::ffi::OsStr>) -> Option<&'static str> {
    tarn.is_some_and(|dir| dir.is_empty()).then_some("TARN_DATA_DIR is set but empty. Name a folder or unset it.")
}

/// Marks a portable Tarn: a file of this name beside the executable keeps its data in `Data` there.
const PORTABLE_MARKER: &str = "tarn-portable";

/// The data folder of a portable Tarn, on Windows and Linux, decided once per run. macOS keeps site
/// data under `~/Library/WebKit` and secrets in the Keychain.
pub fn portable_dir() -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| if cfg!(any(windows, target_os = "linux")) { portable_dir_beside(&std::env::current_exe().ok()?) } else { None }).clone()
}

/// Limits a portable Tarn's data folder to the user with `restrict`, before anything is written into
/// it. The warning to show when that fails; Tarn still starts.
pub fn keep_portable_private(restrict: impl FnOnce(&Path) -> std::io::Result<()>) -> Option<String> {
    limit_portable(portable_dir(), data_dir(None), restrict)
}

fn limit_portable(portable: Option<PathBuf>, data: Option<PathBuf>, restrict: impl FnOnce(&Path) -> std::io::Result<()>) -> Option<String> {
    let dir = portable.filter(|dir| data.as_ref() == Some(dir))?;
    let e = restrict(&dir).err()?;
    Some(format!("Other accounts on this computer may read the portable data in {}: its permissions could not be limited to you ({e}).", dir.display()))
}

fn portable_dir_beside(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent().filter(|d| d.is_absolute())?;
    (dir.join(PORTABLE_MARKER).is_file() && owned_by_us(dir)).then(|| dir.join("Data"))
}

/// Whether only this user can put a marker into `dir`: a marker in a folder others can write, such
/// as `/tmp`, would otherwise move a user's profile there.
#[cfg(target_os = "linux")]
fn owned_by_us(dir: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // `/proc/self` belongs to the process's own user; this crate forbids the unsafe call to `getuid`.
    let (Ok(us), Ok(dir)) = (std::fs::metadata("/proc/self"), std::fs::metadata(dir)) else { return false };
    dir.uid() == us.uid() && dir.permissions().mode() & 0o022 == 0
}

#[cfg(not(target_os = "linux"))]
fn owned_by_us(_: &Path) -> bool {
    true
}

/// `xdg` is `XDG_DATA_HOME` on Linux and `LOCALAPPDATA` on Windows.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
fn resolve_data_dir(tarn: Option<OsString>, base: Option<PathBuf>, home: Option<PathBuf>, xdg: Option<OsString>) -> Option<PathBuf> {
    if let Some(dir) = tarn {
        return Some(dir.into());
    }
    if let Some(base) = base {
        return Some(base);
    }
    #[cfg(target_os = "macos")]
    return Some(home.unwrap_or_default().join("Library/Application Support/Tarn"));
    #[cfg(target_os = "linux")]
    return xdg.map(PathBuf::from).filter(|d| d.is_absolute()).or_else(|| Some(home?.join(".local/share"))).map(|d| d.join("tarn"));
    #[cfg(windows)]
    return xdg.map(PathBuf::from).filter(|d| d.is_absolute()).map(|d| d.join("Tarn"));
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    None
}

pub fn shared_key(id: Id) -> String {
    format!("shared_store.{id}")
}

/// A profile created with "Share data" uses the other profile's website data store.
pub fn share_store(disk: &Store, profile: &mut Profile) {
    if let Some(uuid) = disk.setting(&shared_key(profile.id)).ok().flatten().filter(|u| !u.is_empty()) {
        profile.data_store_uuid = uuid;
    }
}

pub struct ProfileRuntime<D> {
    pub profile: Profile,
    data: D,
    /// The stores of the spaces that keep their own, by `Space::data_store_uuid`.
    spaces: HashMap<String, D>,
    downloads: Downloads,
    pub overrides: Overrides,
    pub rules: SiteRules,
    pub own_store: String,
}

impl<D: WebsiteData> ProfileRuntime<D> {
    /// The profile's own store, for what belongs to no space: extensions, cookie import and hidden views.
    pub fn data(&self) -> &D {
        &self.data
    }

    /// The store for the pages of a space with this `Space::data_store_uuid`: its own, or the
    /// profile's. `None` while its own is not open, where a page must not load rather than load in
    /// the profile's.
    pub fn data_of(&self, space_store: Option<&str>) -> Option<&D> {
        space_store.map_or(Some(&self.data), |uuid| self.spaces.get(uuid))
    }

    /// Every store of the profile, for a setting that must hold in each.
    pub fn stores(&self) -> impl Iterator<Item = &D> {
        std::iter::once(&self.data).chain(self.spaces.values())
    }

    /// `tell` for the downloads of the pages of a space with a store of its own, where a shell hears
    /// of them from the page, so that `download_store` knows them.
    pub fn downloads_of(&self, space_store: &str, tell: Rc<dyn Fn(Event)>) -> Rc<dyn Fn(Event)> {
        self.downloads.noting(space_store, tell)
    }

    /// The store of the space the download `id` came from; none where it was the profile's own.
    pub fn download_store(&self, id: u64) -> Option<String> {
        self.downloads.from.borrow().get(&id).filter(|store| **store != self.own_store).cloned()
    }

    pub fn into_stores(self) -> impl Iterator<Item = D> {
        std::iter::once(self.data).chain(self.spaces.into_values())
    }

    /// Lockdown empties the store and keeps the space's data in memory, as for the profile's own.
    fn open_space(&mut self, uuid: &str) {
        let downloads = self.downloads.of(uuid);
        let data = if self.profile.shield_level == ShieldLevel::Lockdown {
            D::wipe_persistent(uuid);
            D::ephemeral(downloads)
        } else {
            D::persistent(uuid, &self.own_store, downloads)
        };
        self.spaces.extend(data.map(|data| (uuid.to_owned(), data)));
    }
}

/// A store no space names any more.
pub struct Retired<D> {
    pub uuid: String,
    /// The store where its profile had it open, and whether a download still runs in it.
    pub open: Option<(D, bool)>,
}

/// The profile's download events from each of its stores: a store counts only its own active
/// downloads, and the shell gets the profile's.
struct Downloads {
    sink: Rc<dyn Fn(Event)>,
    active: Rc<RefCell<HashMap<String, usize>>>,
    /// The store each download of this run is in, by its id.
    from: Rc<RefCell<HashMap<u64, String>>>,
}

impl Downloads {
    fn of(&self, store: &str) -> Rc<dyn Fn(Event)> {
        let (sink, active, store) = (self.noting(store, self.sink.clone()), self.active.clone(), store.to_owned());
        Rc::new(move |event| {
            let event = match event {
                Event::DownloadsActive(count) => {
                    active.borrow_mut().insert(store.clone(), count);
                    Event::DownloadsActive(active.borrow().values().sum())
                }
                event => event,
            };
            sink(event);
        })
    }

    fn noting(&self, store: &str, tell: Rc<dyn Fn(Event)>) -> Rc<dyn Fn(Event)> {
        let (from, store) = (self.from.clone(), store.to_owned());
        Rc::new(move |event| {
            if let Event::DownloadProgress { id, .. } = &event {
                from.borrow_mut().entry(*id).or_insert_with(|| store.clone());
            }
            tell(event);
        })
    }
}

/// App-level state shared by every window. Fields change through `Cell`/`RefCell`, so callers
/// hold a borrow only for the statement that needs it and never across a call into a window.
pub struct Core<D: WebsiteData> {
    pub disk: Store,
    memory: Store,
    /// Why the profile data is not what the user expects: the database could not be opened, or
    /// the sandboxed app's data stayed in its container.
    pub storage_warning: Option<String>,
    pub profiles: RefCell<HashMap<(bool, Id), ProfileRuntime<D>>>,
    /// Data stores of deleted or wiped profiles, kept alive until the engine has removed them.
    pub retired_stores: RefCell<Vec<D>>,
    taken_stores: RefCell<HashSet<String>>,
    /// Downloads started before a profile was wiped are not recorded in it again.
    pub wiped_at: RefCell<HashMap<(bool, Id), i64>>,
    pub rule_lists: RefCell<HashMap<&'static str, D::RuleLists>>,
    /// Domain sets of the switched-on categories, shared with every view's `SiteFor`.
    pub sets: Rc<RefCell<Sets>>,
    pub youtube_script: RefCell<String>,
    /// Both groups of the installed bundle, for Chromium's request filter.
    pub matcher: RefCell<Matcher>,
    /// The profile whose choices Chromium's request filter reads, once it opened a Chromium view.
    pub chromium_profile: Cell<Option<Id>>,
    /// The `default_web_engine` setting.
    pub default_web_engine: Cell<WebEngine>,
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub updates: Cell<staleness::Updates>,
    /// The result of the last `check_chromium`.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub chromium_staleness: Cell<staleness::Staleness>,
    /// Until when the user goes on with an outdated Chromium, as of the last `check_chromium` (S45).
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub chromium_continues: Cell<Option<i64>>,
    /// When the user last chose that.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    chromium_chosen: Cell<Option<i64>>,
    /// When this build's Chromium was released.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub chromium_released: Cell<i64>,
    /// The last judged time and the monotonic instant it was judged at.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    judged: Cell<Option<(i64, std::time::Instant)>>,
    /// Profiles of the private store that each hold one window's burner tab.
    pub burners: RefCell<HashSet<Id>>,
    snippets: RefCell<Option<(Id, Rc<Vec<store::Snippet>>)>>,
    quick_links: RefCell<Option<quick_links::Cached>>,
    store_link_at: Cell<Option<std::time::Instant>>,
    /// The page behind each `tabs::link_opener`; only the fact that there is one is stored.
    link_openers: RefCell<HashMap<tabs::TabKey, Option<Url>>>,
}

impl<D: WebsiteData> Core<D> {
    /// Rereads a disk profile's Shield level and per-site levels after sync wrote them.
    pub fn refresh_levels(&self, profile_id: Id) {
        if let Some(rt) = self.profiles.borrow_mut().get_mut(&(false, profile_id)) {
            if let Ok(profile) = self.disk.profile(profile_id) {
                rt.profile.shield_level = profile.shield_level;
            }
            *rt.overrides.borrow_mut() = self.disk.site_overrides(profile_id).unwrap_or_default().into_iter().collect();
        }
    }

    /// `chromium` says whether this build can run Chromium; without it the default stays WebKit.
    pub fn open(dir: &Path, chromium: bool) -> Self {
        let (disk, storage_warning) = match Store::open(dir) {
            Ok(store) => (store, None),
            Err(e) => (Store::open_in_memory().expect("in-memory store"), Some(format!("Profile data could not be opened ({e}); nothing will be saved."))),
        };
        disk.settle_temporary_spaces().ok();
        if disk.profiles().map(|p| p.is_empty()).unwrap_or(false) {
            let uuid = uuid::Uuid::new_v4().to_string();
            disk.create_first_profile("Personal", &uuid, "Home", &onboarding::FRESH).ok();
        }
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        let updates = staleness::Updates::at_launch(
            now(),
            disk.setting(staleness::FEED_VERIFIED).ok().flatten().and_then(|v| v.parse().ok()),
            disk.setting(staleness::CRITICAL_FOUND).ok().flatten().and_then(|v| staleness::stored_critical(&v, staleness::VERSION)),
            disk.setting(staleness::NEWEST).ok().flatten().as_deref() == Some(staleness::VERSION),
        );
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        let chosen = disk.setting(staleness::CONTINUED).ok().flatten().and_then(|v| v.parse().ok());
        let default_web_engine =
            disk.setting(site::DEFAULT_WEB_ENGINE).ok().flatten().and_then(|v| WebEngine::parse(&v)).filter(|_| chromium).unwrap_or(WebEngine::WebKit);
        let memory = Store::open_in_memory().expect("in-memory store");
        if !prefs::SHIELD_SITES.on(&disk) {
            prefs::set_shield_sites(&memory, false);
        }
        Core {
            disk,
            memory,
            storage_warning,
            profiles: RefCell::default(),
            retired_stores: RefCell::default(),
            taken_stores: RefCell::default(),
            wiped_at: RefCell::default(),
            rule_lists: RefCell::default(),
            sets: Rc::default(),
            youtube_script: RefCell::new(shield::youtube::script(&shield::youtube::Config::default())),
            matcher: RefCell::default(),
            chromium_profile: Cell::new(None),
            default_web_engine: Cell::new(default_web_engine),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            updates: Cell::new(updates),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            chromium_staleness: Cell::new(staleness::Staleness::Unavailable(staleness::Reason::FeedNeverVerified)),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            chromium_continues: Cell::new(None),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            chromium_chosen: Cell::new(chosen),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            chromium_released: Cell::new(staleness::released_at()),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            judged: Cell::new(None),
            burners: RefCell::default(),
            snippets: RefCell::default(),
            quick_links: RefCell::default(),
            store_link_at: Cell::default(),
            link_openers: RefCell::default(),
        }
    }

    pub fn store(&self, private: bool) -> &Store {
        if private { &self.memory } else { &self.disk }
    }

    pub fn set_shield_sites(&self, on: bool) -> bool {
        self.set_switch(prefs::SHIELD_SITES, on)
    }

    pub fn set_switch(&self, switch: prefs::Switch, on: bool) -> bool {
        if switch != prefs::SHIELD_SITES {
            return prefs::set_switch(&self.disk, switch, on);
        }
        let (first, then) = if on { (&self.disk, &self.memory) } else { (&self.memory, &self.disk) };
        prefs::set_switch(first, switch, on) && prefs::set_switch(then, switch, on)
    }

    /// Whether the profile keeps history, site icons and downloads; a burner keeps nothing.
    pub fn keeps_records(&self, private: bool, profile_id: Id) -> bool {
        !(private && self.burners.borrow().contains(&profile_id))
    }

    pub fn keeps_record_since(&self, private: bool, profile_id: Id, started: i64) -> bool {
        self.keeps_records(private, profile_id) && self.wiped_at.borrow().get(&(private, profile_id)).is_none_or(|wiped| started >= *wiped)
    }

    /// Puts back the download rows a Clear removed (newest first, as listed), leaving out those a
    /// data wipe since then covers.
    pub fn restore_downloads(&self, private: bool, profile_id: Id, cleared: &[store::Download]) {
        for d in cleared.iter().rev().filter(|d| self.keeps_record_since(private, profile_id, d.started_at)) {
            self.store(private).add_download(profile_id, &d.url, &d.path, &d.state, d.started_at).ok();
        }
    }

    pub fn site_stopped(&self, private: bool, profile_id: Id, url: &Url) -> i64 {
        command::page_host(url).and_then(|host| self.store(private).shield_site_total(profile_id, host.trim_end_matches('.')).ok()).unwrap_or(0).max(0)
    }

    /// The Shield level for `url` under an opened profile.
    pub fn level(&self, private: bool, profile_id: Id, url: Option<&Url>) -> Option<ShieldLevel> {
        self.profiles.borrow().get(&(private, profile_id)).map(|rt| effective_level(&rt.profile, &rt.overrides, url))
    }

    pub fn admit_store_link(&self, now: std::time::Instant) -> bool {
        let admitted = self.store_link_at.get().is_none_or(|at| now.saturating_duration_since(at) >= extensions::install::STORE_LINK_INTERVAL);
        if admitted {
            self.store_link_at.set(Some(now));
        }
        admitted
    }

    pub fn store_link_allowed(&self, private: bool, profile_id: Id, page: Option<&Url>, store_url: &str) -> bool {
        let store = Url::parse(store_url).ok();
        !private && [None, page, store.as_ref()].into_iter().all(|url| self.level(false, profile_id, url).is_some_and(|l| l != ShieldLevel::Lockdown))
    }

    /// An address the user opens (typed, completed or from another app) without the tracking
    /// parameters its Shield level strips; links from pages are left alone.
    pub fn clean_user_url(&self, profile: Option<(bool, Id)>, url: Url) -> Url {
        let level = profile.and_then(|(private, id)| self.level(private, id, Some(&url))).unwrap_or_default();
        if level.policy().strip_tracking_params { shield::url_clean::strip_tracking_params(&url).unwrap_or(url) } else { url }
    }

    /// Allows, blocks or (with `None`) forgets a remembered permission; a pop-up rule also reaches
    /// the views of the profile if it is open.
    pub fn set_permission(&self, private: bool, profile_id: Id, origin: &str, kind: &str, allow: Option<bool>) -> Result<(), store::Error> {
        permissions::set(self.store(private), profile_id, origin, kind, allow)?;
        if kind == site::POPUPS
            && let Some(rt) = self.profiles.borrow().get(&(private, profile_id))
        {
            let mut popups = rt.rules.popups.borrow_mut();
            match allow {
                None => {
                    popups.remove(origin);
                }
                Some(allow) => {
                    popups.insert(origin.to_owned(), if allow { engine::nav_policy::PopupRule::Allow } else { engine::nav_policy::PopupRule::Block });
                }
            }
        }
        Ok(())
    }

    /// As `clean_user_url`, and counts the parameters taken out on the profile's Shield card.
    pub fn clean_counted_url(&self, profile: Option<(bool, Id)>, url: Url) -> Url {
        let clean = self.clean_user_url(profile, url.clone());
        let removed = shield::url_clean::removed_params(&url, &clean);
        if let Some((private, id)) = profile.filter(|(private, id)| removed > 0 && self.keeps_records(*private, *id)) {
            self.store(private).count(id, store::Counter::TrackingParams, removed, site::site_host(&clean)).ok();
        }
        clean
    }

    /// Whether an opened profile has its own level for `host`.
    pub fn has_override(&self, private: bool, profile_id: Id, host: &str) -> bool {
        self.profiles.borrow().get(&(private, profile_id)).is_some_and(|rt| rt.overrides.borrow().contains_key(host.trim_end_matches('.')))
    }

    /// The engine for a tab of an opened profile asking for `tab` and showing `url`.
    pub fn web_engine(&self, private: bool, profile_id: Id, tab: Option<WebEngine>, url: Option<&Url>) -> Option<WebEngine> {
        let profiles = self.profiles.borrow();
        let rt = profiles.get(&(private, profile_id))?;
        Some(site::web_engine(&rt.profile, &rt.overrides, tab, self.default_web_engine.get(), url))
    }

    /// True when the runtime was created by this call.
    pub fn open_profile(&self, private: bool, profile_id: Id, downloads: impl FnOnce() -> Rc<dyn Fn(Event)>) -> Option<bool> {
        if self.profiles.borrow().contains_key(&(private, profile_id)) {
            return Some(false);
        }
        let store = self.store(private);
        let mut profile = store.profile(profile_id).ok()?;
        let own_store = profile.data_store_uuid.clone();
        if !private {
            share_store(store, &mut profile);
        }
        let overrides = store.site_overrides(profile_id).unwrap_or_default().into_iter().collect();
        let rules = SiteRules::load(store, profile_id);
        let downloads = Downloads { sink: downloads(), active: Rc::default(), from: Rc::default() };
        let sink = downloads.of(&own_store);
        // Lockdown keeps website data in memory only and empties the profile's own persistent
        // store, so nothing a Lockdown session stored survives a quit. A store shared from
        // another profile stays while any other profile has it.
        let data = if private {
            D::ephemeral(sink)?
        } else if profile.shield_level == ShieldLevel::Lockdown {
            D::wipe_persistent(&own_store);
            if profile.data_store_uuid != own_store && !profile_data::store_is_held(store, profile_id, &profile.data_store_uuid) {
                D::wipe_persistent(&profile.data_store_uuid);
            }
            D::ephemeral(sink)?
        } else {
            D::persistent(&profile.data_store_uuid, &own_store, sink)?
        };
        let overrides = Rc::new(RefCell::new(overrides));
        let mut runtime = ProfileRuntime { profile, data, spaces: HashMap::new(), downloads, overrides, rules, own_store };
        if !private {
            store.space_stores(profile_id).unwrap_or_default().iter().for_each(|uuid| runtime.open_space(uuid));
        }
        self.profiles.borrow_mut().insert((private, profile_id), runtime);
        Some(true)
    }

    /// Gives a saved space a store of its own, opened with its profile, or takes the one `space`
    /// names, as it was when the user was asked, from every space that names it, a window torn off it
    /// included; `take_retired_stores` then has that store. A private space already keeps nothing, so
    /// it is left alone.
    pub fn set_space_isolated(&self, space: &tabs::SpaceRef, on: bool) -> Result<(), store::Error> {
        match &space.space.data_store_uuid {
            None if on && !space.private => {
                self.disk.set_space_store(space.space.id, &uuid::Uuid::new_v4().to_string())?;
                self.open_space_stores();
                Ok(())
            }
            Some(uuid) if !on => self.disk.clear_space_store(uuid),
            _ => Ok(()),
        }
    }

    /// Saves a space's draft and opens the store it gave the space; `take_retired_stores` has one it
    /// took away.
    pub fn save_space(&self, draft: &space_card::SpaceDraft, spaces: &[tabs::SpaceRef], profiles: &[Profile]) -> Result<Id, space_card::Unsaved> {
        let id = draft.save(&self.disk, self.store(draft.private), spaces, profiles)?;
        self.open_space_stores();
        Ok(id)
    }

    fn open_space_stores(&self) {
        for ((_, id), rt) in self.profiles.borrow_mut().iter_mut().filter(|((private, _), _)| !private) {
            for uuid in self.disk.space_stores(*id).unwrap_or_default() {
                if !rt.spaces.contains_key(&uuid) {
                    rt.open_space(&uuid);
                }
            }
        }
    }

    /// The stores nothing names any more, taken out of the open profiles, each once per run, for the
    /// shell to empty and delete. One stays listed (`profiles::retired_stores`) until the shell
    /// unlists it, so the next launch tries again.
    pub fn take_retired_stores(&self) -> Vec<Retired<D>> {
        let (mut profiles, mut taken) = (self.profiles.borrow_mut(), self.taken_stores.borrow_mut());
        let retired = profiles::retired_stores(&self.disk).into_iter().filter(|uuid| taken.insert(uuid.clone()));
        retired
            .map(|uuid| {
                let open = profiles.values_mut().find_map(|rt| {
                    let downloading = rt.downloads.active.borrow().get(&uuid).is_some_and(|n| *n > 0);
                    rt.spaces.remove(&uuid).map(|data| (data, downloading))
                });
                Retired { uuid, open }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_started_before_a_wipe_or_in_a_burner_are_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        assert!(core.keeps_record_since(false, 1, 10));
        core.wiped_at.borrow_mut().insert((false, 1), 20);
        assert!(!core.keeps_record_since(false, 1, 10));
        assert!(core.keeps_record_since(false, 1, 20));
        assert!(core.keeps_record_since(true, 1, 10), "the wipe was of the other store");
        core.burners.borrow_mut().insert(1);
        assert!(!core.keeps_record_since(true, 1, 30));
    }

    #[test]
    fn restored_downloads_leave_out_rows_a_wipe_covers() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap()[0].id;
        let row = |at: i64| store::Download { id: 0, url: format!("https://d.test/{at}"), path: String::new(), state: "finished".into(), started_at: at };
        core.wiped_at.borrow_mut().insert((false, profile), 20);
        core.restore_downloads(false, profile, &[row(30), row(25), row(10)]);
        let urls: Vec<String> = core.disk.downloads(profile).unwrap().into_iter().map(|d| d.url).collect();
        assert_eq!(urls.len(), 2);
        assert!(urls.iter().all(|u| !u.ends_with("/10")), "started before the wipe");
    }

    #[test]
    fn shared_store_replaces_the_uuid_only_when_set() {
        let store = Store::open_in_memory().unwrap();
        let a = store.create_profile("A", "uuid-a", false).unwrap();
        let mut b = store.create_profile("B", "uuid-b", false).unwrap();
        share_store(&store, &mut b);
        assert_eq!(b.data_store_uuid, "uuid-b");
        store.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        share_store(&store, &mut b);
        assert_eq!(b.data_store_uuid, "uuid-a");
        let mut c = store.create_profile("C", "uuid-c", false).unwrap();
        store.set_setting(&shared_key(c.id), "").unwrap();
        share_store(&store, &mut c);
        assert_eq!(c.data_store_uuid, "uuid-c");
    }

    #[test]
    fn a_fresh_database_gets_one_profile_with_one_space() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        assert!(core.storage_warning.is_none());
        let profiles = core.disk.profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(core.disk.spaces(profiles[0].id).unwrap().len(), 1);
        drop(core);
        assert_eq!(TestCore::open(dir.path(), false).disk.profiles().unwrap().len(), 1, "a reopened database is not seeded again");
        assert!(TestCore::open(dir.path(), false).store(true).profiles().unwrap().is_empty(), "the private store starts empty");
    }

    #[test]
    fn site_stopped_counts_the_page_hosts_total_in_its_profile() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let id = core.disk.profiles().unwrap()[0].id;
        core.disk.count(id, store::Counter::TrackingParams, 7, Some("news.test")).unwrap();
        let url = |u: &str| Url::parse(u).unwrap();
        assert_eq!(core.site_stopped(false, id, &url("https://NEWS.test/a")), 7);
        assert_eq!(core.site_stopped(false, id, &url("blob:https://news.test/x")), 7);
        assert_eq!(core.site_stopped(false, id, &url("https://news.test./")), 7);
        assert_eq!(core.site_stopped(false, id, &url("blob:https://news.test./x")), 7);
        assert_eq!(core.site_stopped(false, id, &url("https://other.test/")), 0);
        assert_eq!(core.site_stopped(false, id, &url("about:blank")), 0);
        assert_eq!(core.site_stopped(false, id + 1, &url("https://news.test/")), 0);
    }

    #[test]
    fn data_dir_prefers_the_override_then_the_host_then_the_platform() {
        let resolve = |tarn: Option<&str>, base: Option<&str>, home: Option<&str>, xdg: Option<&str>| {
            resolve_data_dir(tarn.map(OsString::from), base.map(PathBuf::from), home.map(PathBuf::from), xdg.map(OsString::from))
        };
        assert_eq!(resolve(Some("/t"), Some("/b"), Some("/h"), None), Some("/t".into()));
        assert_eq!(resolve(None, Some("/b"), Some("/h"), None), Some("/b".into()));
        let default = resolve(None, None, Some("/h"), Some("/x"));
        if cfg!(target_os = "macos") {
            assert_eq!(default, Some("/h/Library/Application Support/Tarn".into()));
        } else if cfg!(target_os = "linux") {
            assert_eq!(default, Some("/x/tarn".into()));
            assert_eq!(resolve(None, None, Some("/h"), Some("rel")), Some("/h/.local/share/tarn".into()), "a relative XDG_DATA_HOME is ignored");
            assert_eq!(resolve(None, None, Some("/h"), None), Some("/h/.local/share/tarn".into()));
            assert_eq!(resolve(None, None, None, None), None);
        } else if cfg!(windows) {
            assert_eq!(resolve(None, None, Some("C:\\h"), Some("C:\\l")), Some(PathBuf::from("C:\\l").join("Tarn")));
            assert_eq!(resolve(None, None, Some("C:\\h"), Some("rel")), None, "a relative LOCALAPPDATA is ignored");
        } else {
            assert_eq!(default, None, "the host passes the directory");
        }
    }

    #[test]
    fn an_empty_data_dir_is_refused() {
        assert_eq!(refused_data_dir(None), None);
        assert_eq!(refused_data_dir(Some("/t".as_ref())), None);
        assert!(refused_data_dir(Some("".as_ref())).is_some());
    }

    #[test]
    fn portable_dir_needs_the_marker_beside_the_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("tarn.exe");
        assert_eq!(portable_dir_beside(&exe), None);
        std::fs::create_dir(dir.path().join(PORTABLE_MARKER)).unwrap();
        assert_eq!(portable_dir_beside(&exe), None, "a folder is no marker");
        std::fs::remove_dir(dir.path().join(PORTABLE_MARKER)).unwrap();
        std::fs::write(dir.path().join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_dir_beside(&exe), Some(dir.path().join("Data")));
        assert_eq!(portable_dir_beside(Path::new("tarn")), None, "only an absolute path names a folder");
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            for (mode, portable) in [(0o700, true), (0o755, true), (0o775, false), (0o777, false), (0o1777, false)] {
                std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
                assert_eq!(portable_dir_beside(&exe).is_some(), portable, "mode {mode:o}");
            }
        }
    }

    #[test]
    fn only_the_portable_folder_in_use_is_limited_and_a_failure_is_told() {
        let portable = PathBuf::from("/usb/tarn/Data");
        let limited = std::cell::RefCell::new(Vec::new());
        let ok = |dir: &Path| {
            limited.borrow_mut().push(dir.to_owned());
            Ok(())
        };
        assert_eq!(limit_portable(None, Some("/home/a/tarn".into()), ok), None);
        assert_eq!(limit_portable(Some(portable.clone()), Some("/elsewhere".into()), ok), None, "a folder the user named is theirs to keep");
        assert!(limited.borrow().is_empty());
        assert_eq!(limit_portable(Some(portable.clone()), Some(portable.clone()), ok), None);
        assert_eq!(*limited.borrow(), std::slice::from_ref(&portable));
        let refused = limit_portable(Some(portable.clone()), Some(portable), |_| Err(std::io::ErrorKind::PermissionDenied.into())).unwrap();
        assert!(refused.contains("tarn/Data") && refused.contains("could not be limited to you"), "{refused}");
    }

    fn downloads() -> Rc<dyn Fn(Event)> {
        Rc::new(|_| {})
    }

    #[test]
    fn a_changed_popup_permission_reaches_the_open_profile() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap().remove(0);
        core.open_profile(false, profile.id, downloads);
        let rule = |core: &TestCore| core.profiles.borrow()[&(false, profile.id)].rules.popups.borrow().get("https://a.test").copied();
        core.set_permission(false, profile.id, "https://a.test", site::POPUPS, Some(true)).unwrap();
        assert_eq!(rule(&core), Some(engine::nav_policy::PopupRule::Allow));
        core.set_permission(false, profile.id, "https://a.test", site::POPUPS, None).unwrap();
        assert_eq!(rule(&core), None);
        assert!(core.disk.permissions(profile.id).unwrap().is_empty());
    }

    #[test]
    fn typed_addresses_lose_tracking_parameters_and_count_them() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let profile = core.disk.profiles().unwrap().remove(0);
        core.open_profile(false, profile.id, downloads);
        let url = Url::parse("https://shop.test/item?id=4&utm_source=x&fbclid=y").unwrap();
        let clean = core.clean_counted_url(Some((false, profile.id)), url);
        assert_eq!(clean.as_str(), "https://shop.test/item?id=4");
        assert_eq!(core.disk.shield_stats(profile.id).unwrap().tracking_params, 2);
        core.clean_counted_url(Some((false, profile.id)), clean);
        assert_eq!(core.disk.shield_stats(profile.id).unwrap().tracking_params, 2, "nothing removed, nothing counted");
    }

    #[test]
    fn profiles_open_once_with_the_data_their_level_allows() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let normal = core.disk.profiles().unwrap().remove(0);
        assert_eq!(core.open_profile(false, normal.id, downloads), Some(true));
        assert_eq!(core.open_profile(false, normal.id, || panic!("an open profile is reused")), Some(false));
        assert_eq!(core.profiles.borrow()[&(false, normal.id)].data.persistent.as_deref(), Some(normal.data_store_uuid.as_str()));
        let locked = core.disk.create_profile("L", "uuid-l", false).unwrap();
        core.disk.set_profile_shield_level(locked.id, ShieldLevel::Lockdown).unwrap();
        core.open_profile(false, locked.id, downloads).unwrap();
        assert!(core.profiles.borrow()[&(false, locked.id)].data.persistent.is_none(), "Lockdown keeps data in memory");
        assert!(data::fake::WIPED.with(|w| w.borrow().contains(&"uuid-l".to_owned())), "and empties its persistent store");
        let private = core.store(true).create_profile("P", "uuid-p", true).unwrap();
        core.open_profile(true, private.id, downloads).unwrap();
        assert!(core.profiles.borrow()[&(true, private.id)].data.persistent.is_none());
        assert_eq!(core.open_profile(true, normal.id + 100, downloads), None, "an unknown profile");
    }

    fn space(core: &TestCore, id: Id) -> tabs::SpaceRef {
        let profiles = core.disk.profiles().unwrap();
        let space = profiles.iter().flat_map(|p| core.disk.every_space(p.id).unwrap()).find(|s| s.id == id).unwrap();
        tabs::SpaceRef { private: false, space }
    }

    fn wiped(uuid: &str) -> bool {
        data::fake::WIPED.with(|w| w.borrow().iter().any(|w| w == uuid))
    }

    /// Swaps text of the same length in the database's stored schema.
    fn patch_schema(dir: &Path, from: &str, to: &str) {
        let path = dir.join("tarn.db");
        let mut bytes = std::fs::read(&path).unwrap();
        let at: Vec<usize> = (0..bytes.len() - from.len()).filter(|i| bytes[*i..].starts_with(from.as_bytes())).collect();
        assert!(from.len() == to.len() && !at.is_empty());
        at.into_iter().for_each(|i| bytes[i..i + to.len()].copy_from_slice(to.as_bytes()));
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_space_whose_sign_ins_cannot_be_set_is_not_saved_at_all() {
        let dir = tempfile::tempdir().unwrap();
        drop(TestCore::open(dir.path(), false));
        // The trigger that a space's new store fires fails from here on, after the rest was written.
        let (works, fails) = ("SET interaction_state = NULL WHERE space_id", "SET interaction_stat_ = NULL WHERE space_id");
        patch_schema(dir.path(), works, fails);

        let core = TestCore::open(dir.path(), false);
        let profiles = core.disk.profiles().unwrap();
        let mut model = tabs::Model::new(4);
        model.reload_spaces(&core);
        let stored = |core: &TestCore| {
            let profiles = core.disk.profiles().unwrap();
            let spaces: Vec<_> = profiles.iter().flat_map(|p| core.disk.spaces(p.id).unwrap()).collect();
            (profiles, spaces)
        };
        let before = stored(&core);
        let new = space_card::SpaceDraft { name: "Work".into(), separate: true, ..space_card::SpaceDraft::new(&model.spaces, None, &profiles) };
        let edited = space_card::SpaceDraft { name: "Renamed".into(), separate: true, ..space_card::SpaceDraft::edit(&model.spaces[0]) };
        let with_profile = space_card::SpaceDraft { profile: None, profile_name: "Work".into(), ..new.clone() };
        for draft in [&new, &edited, &with_profile] {
            assert!(matches!(core.save_space(draft, &model.spaces, &profiles), Err(space_card::Unsaved::Failed(_))));
            assert_eq!(stored(&core), before);
        }
        drop(core);

        patch_schema(dir.path(), fails, works);
        let core = TestCore::open(dir.path(), false);
        core.save_space(&new, &model.spaces, &profiles).unwrap();
        assert_eq!(stored(&core).1.iter().filter(|s| s.name == "Work").count(), 1, "the next try saves it once");
    }

    #[test]
    fn marked_spaces_get_stores_of_their_own_and_the_others_the_profile_s() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        let [home, a, b] = ["H", "A", "B"].map(|name| core.disk.create_space(p.id, name, "").unwrap().id);
        core.set_space_isolated(&space(&core, a), true).unwrap();
        core.open_profile(false, p.id, downloads).unwrap();
        core.set_space_isolated(&space(&core, b), true).unwrap();
        let store =
            |id| core.profiles.borrow()[&(false, p.id)].data_of(space(&core, id).space.data_store_uuid.as_deref()).map(|d| d.persistent.clone().unwrap());
        assert_eq!(store(home), Some(p.data_store_uuid.clone()));
        let (sa, sb) = (store(a).unwrap(), store(b).unwrap());
        assert!(sa != sb && sa != p.data_store_uuid && sb != p.data_store_uuid);
        assert_eq!(core.profiles.borrow()[&(false, p.id)].stores().count(), 3);
        core.set_space_isolated(&space(&core, a), true).unwrap();
        assert_eq!(store(a), Some(sa.clone()), "a space already marked keeps its store");
        let torn = core.disk.create_temporary_space(p.id, "T", Some(&sa)).unwrap();
        assert!(core.take_retired_stores().is_empty());

        let asked = space(&core, a);
        core.set_space_isolated(&asked, false).unwrap();
        assert_eq!((store(a), store(torn.id)), (store(home), store(home)), "with the window torn off it");
        assert!(matches!(core.take_retired_stores().as_slice(), [Retired { uuid, open: Some((_, false)) }] if *uuid == sa));
        assert!(core.take_retired_stores().is_empty(), "taken once");
        let spaces: Vec<_> = core.disk.spaces(p.id).unwrap().into_iter().map(|space| tabs::SpaceRef { private: false, space }).collect();
        let draft = space_card::SpaceDraft { separate: true, ..space_card::SpaceDraft::edit(&space(&core, a)) };
        core.save_space(&draft, &spaces, &core.disk.profiles().unwrap()).unwrap();
        let since = store(a).unwrap();
        assert!(since != sa && Some(&since) != store(home).as_ref(), "a saved draft's store is open at once");
        core.set_space_isolated(&asked, false).unwrap();
        assert_eq!(store(a), Some(since), "an answer about the old store leaves the new one");
        assert_eq!(profiles::retired_stores(&core.disk), [sa], "but listed until the shell deleted it");
        core.disk.delete_space(b).unwrap();
        assert!(matches!(core.take_retired_stores().as_slice(), [Retired { uuid, open: Some(_) }] if *uuid == sb), "a deleted space's store goes too");
    }

    #[test]
    fn a_download_is_known_by_the_store_of_its_space() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        core.open_profile(false, p.id, downloads).unwrap();
        let profiles = core.profiles.borrow();
        let rt = &profiles[&(false, p.id)];
        let progress = |id| Event::DownloadProgress { id, retry: None, path: "/tmp/a".into(), done: 1, total: None, paused: false };
        let heard = Rc::new(Cell::new(0));
        let hears = heard.clone();
        rt.downloads.of(&p.data_store_uuid)(progress(1));
        rt.downloads.of("own")(progress(2));
        rt.downloads_of("page", Rc::new(move |_| hears.set(hears.get() + 1)))(progress(3));
        assert_eq!([1, 2, 3, 4].map(|id| rt.download_store(id)), [None, Some("own".into()), Some("page".into()), None]);
        assert_eq!(heard.get(), 1);
    }

    #[test]
    fn a_marked_space_whose_store_is_not_open_gets_none() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        let a = core.disk.spaces(p.id).unwrap().remove(0).id;
        core.open_profile(false, p.id, downloads).unwrap();
        core.disk.set_space_store(a, data::fake::UNOPENABLE).unwrap();
        assert!(core.profiles.borrow()[&(false, p.id)].data_of(space(&core, a).space.data_store_uuid.as_deref()).is_none());
        core.profiles.borrow_mut().clear();
        core.open_profile(false, p.id, downloads).unwrap();
        assert!(
            core.profiles.borrow()[&(false, p.id)].data_of(space(&core, a).space.data_store_uuid.as_deref()).is_none(),
            "never the profile's store instead"
        );
    }

    #[test]
    fn lockdown_empties_a_marked_space_s_store_and_keeps_it_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0);
        let [a, b] = ["A", "B"].map(|name| core.disk.create_space(p.id, name, "").unwrap().id);
        core.set_space_isolated(&space(&core, a), true).unwrap();
        core.disk.set_profile_shield_level(p.id, ShieldLevel::Lockdown).unwrap();
        core.open_profile(false, p.id, downloads).unwrap();
        core.set_space_isolated(&space(&core, b), true).unwrap();
        let profiles = core.profiles.borrow();
        let rt = &profiles[&(false, p.id)];
        for id in [a, b] {
            let space = space(&core, id).space;
            let data = rt.data_of(space.data_store_uuid.as_deref()).unwrap();
            assert!(data.persistent.is_none() && !std::ptr::eq(data, rt.data()), "in memory, apart from the profile's");
            assert!(wiped(space.data_store_uuid.as_deref().unwrap()));
        }
    }

    #[test]
    fn a_private_space_cannot_be_marked() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let mut model = tabs::Model::new(4);
        let ix = model.private_space(&core).unwrap();
        core.set_space_isolated(&model.spaces[ix], true).unwrap();
        model.reload_spaces(&core);
        assert!(model.spaces[ix].space.data_store_uuid.is_none());
    }

    #[test]
    fn active_downloads_are_counted_over_every_store() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let shown = seen.clone();
        let downloads = Downloads {
            sink: Rc::new(move |event| {
                if let Event::DownloadsActive(n) = event {
                    shown.borrow_mut().push(n);
                }
            }),
            active: Rc::default(),
            from: Rc::default(),
        };
        let (a, b) = (downloads.of("a"), downloads.of("b"));
        a(Event::DownloadsActive(2));
        b(Event::DownloadsActive(1));
        a(Event::DownloadsActive(0));
        assert_eq!(*seen.borrow(), [2, 3, 1]);
    }

    #[test]
    fn a_shared_profile_opens_the_other_store_and_keeps_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-b", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        core.open_profile(false, b.id, downloads).unwrap();
        let profiles = core.profiles.borrow();
        let rt = &profiles[&(false, b.id)];
        assert_eq!(rt.data.persistent.as_deref(), Some(a.data_store_uuid.as_str()));
        assert_eq!(rt.own_store, "uuid-b");
    }

    #[test]
    fn lockdown_empties_a_shared_store_once_no_other_profile_has_it() {
        for third in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let core = TestCore::open(dir.path(), false);
            let a = core.disk.profiles().unwrap().remove(0);
            let b = core.disk.create_profile("B", "uuid-left", false).unwrap();
            core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
            if third {
                let c = core.disk.create_profile("C", "uuid-third", false).unwrap();
                core.disk.set_setting(&shared_key(c.id), &a.data_store_uuid).unwrap();
            }
            assert!(profiles::delete(&core.disk, a.id).unwrap().still_used);
            assert_eq!(profile_data::store_is_held(&core.disk, b.id, &a.data_store_uuid), third);
            assert_eq!(profiles::lockdown_wipe(&core.disk, b.id), profiles::LOCKDOWN_WIPE, "only what another profile shares stays");
            core.disk.set_profile_shield_level(b.id, ShieldLevel::Lockdown).unwrap();
            assert!(core.part_from_lockdown().is_empty());
            core.open_profile(false, b.id, downloads).unwrap();
            let wiped = data::fake::WIPED.with(|w| w.borrow().contains(&a.data_store_uuid));
            assert_eq!(wiped, !third);
        }
    }

    #[test]
    fn the_last_to_go_to_lockdown_empties_a_shared_store_whose_owner_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let borrowers = ["uuid-b", "uuid-c"].map(|uuid| core.disk.create_profile(uuid, uuid, false).unwrap().id);
        for id in borrowers {
            core.disk.set_setting(&shared_key(id), &a.data_store_uuid).unwrap();
        }
        assert!(profiles::delete(&core.disk, a.id).unwrap().still_used);
        for (id, empties) in borrowers.into_iter().zip([false, true]) {
            core.disk.set_profile_shield_level(id, ShieldLevel::Lockdown).unwrap();
            core.open_profile(false, id, downloads).unwrap();
            assert_eq!(data::fake::WIPED.with(|w| w.borrow().contains(&a.data_store_uuid)), empties);
        }
    }

    #[test]
    fn a_lockdown_profile_sharing_a_store_empties_only_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let a = core.disk.profiles().unwrap().remove(0);
        let b = core.disk.create_profile("B", "uuid-shares", false).unwrap();
        core.disk.set_setting(&shared_key(b.id), &a.data_store_uuid).unwrap();
        core.disk.set_profile_shield_level(b.id, ShieldLevel::Lockdown).unwrap();
        core.open_profile(false, b.id, downloads).unwrap();
        assert!(core.profiles.borrow()[&(false, b.id)].data.persistent.is_none());
        let wiped = data::fake::WIPED.with(|w| w.borrow().clone());
        assert!(wiped.contains(&"uuid-shares".to_owned()), "its own store is emptied");
        assert!(!wiped.contains(&a.data_store_uuid), "the store it shares stays with its owner");
    }

    #[test]
    fn the_default_engine_is_webkit_unless_the_build_has_chromium() {
        let dir = tempfile::tempdir().unwrap();
        TestCore::open(dir.path(), false).disk.set_setting(site::DEFAULT_WEB_ENGINE, "chromium").unwrap();
        assert_eq!(TestCore::open(dir.path(), false).default_web_engine.get(), WebEngine::WebKit);
        assert_eq!(TestCore::open(dir.path(), true).default_web_engine.get(), WebEngine::Chromium);
    }

    #[test]
    fn levels_and_engines_follow_the_opened_profile() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        core.default_web_engine.set(WebEngine::Chromium);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let url = Url::parse("https://locked.test./").unwrap();
        assert_eq!(core.level(false, p, Some(&url)), None, "not opened yet");
        assert_eq!(core.web_engine(false, p, None, Some(&url)), None);
        core.disk.set_site_override(p, "locked.test", Some(ShieldLevel::Lockdown)).unwrap();
        core.open_profile(false, p, downloads).unwrap();
        assert_eq!(core.level(false, p, Some(&url)), Some(ShieldLevel::Lockdown));
        assert!(core.has_override(false, p, "locked.test.") && !core.has_override(false, p, "other.test"));
        assert_eq!(core.web_engine(false, p, Some(WebEngine::Chromium), Some(&url)), Some(WebEngine::WebKit), "Lockdown runs in WebKit");
        assert_eq!(core.web_engine(false, p, None, Url::parse("https://a.test/").ok().as_ref()), Some(WebEngine::Chromium));
    }

    #[test]
    fn store_links_install_only_outside_private_spaces_and_lockdown() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let (page, locked) = (Url::parse("https://a.test/").unwrap(), Url::parse("https://locked.test/").unwrap());
        let (ext, theme) = (engine::tarn_ext::STORE_URL, engine::tarn_ext::THEME_STORE_URL);
        assert!(!core.store_link_allowed(false, p, Some(&page), ext), "not opened yet");
        core.disk.set_site_override(p, "locked.test", Some(ShieldLevel::Lockdown)).unwrap();
        core.open_profile(false, p, downloads).unwrap();
        assert!(core.store_link_allowed(false, p, Some(&page), ext) && core.store_link_allowed(false, p, None, ext));
        assert!(!core.store_link_allowed(true, p, Some(&page), ext), "private spaces and burner tabs");
        assert!(!core.store_link_allowed(false, p, Some(&locked), ext), "from a Lockdown site");
        core.profiles.borrow()[&(false, p)].overrides.borrow_mut().insert(engine::tarn_ext::STORE_HOST.to_owned(), ShieldLevel::Lockdown);
        assert!(!core.store_link_allowed(false, p, Some(&page), ext), "the store set to Lockdown");
        assert!(core.store_link_allowed(false, p, Some(&page), theme), "the other store is not");
        core.profiles.borrow()[&(false, p)].overrides.borrow_mut().insert(engine::tarn_ext::THEME_STORE_HOST.to_owned(), ShieldLevel::Lockdown);
        assert!(!core.store_link_allowed(false, p, Some(&page), theme), "the theme store set to Lockdown");
        let q = core.disk.create_profile("Q", "uuid-q", false).unwrap().id;
        core.disk.set_profile_shield_level(q, ShieldLevel::Lockdown).unwrap();
        core.open_profile(false, q, downloads).unwrap();
        assert!(!core.store_link_allowed(false, q, Some(&page), ext), "a Lockdown profile");
    }

    #[test]
    fn one_store_link_is_taken_per_interval() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        let start = std::time::Instant::now();
        let interval = extensions::install::STORE_LINK_INTERVAL;
        assert!(core.admit_store_link(start));
        assert!(!core.admit_store_link(start));
        assert!(!core.admit_store_link(start + interval - std::time::Duration::from_millis(1)), "inside the window it is ignored");
        assert!(core.admit_store_link(start + interval));
        assert!(!core.admit_store_link(start + interval + std::time::Duration::from_secs(9)), "an ignored link does not move the window");
        assert!(core.admit_store_link(start + interval * 2));
        assert!(!core.admit_store_link(start), "a clock that went back admits nothing");
    }

    #[test]
    fn the_shield_site_switch_also_holds_in_the_private_space() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), false);
        let private = core.memory.create_profile("Private", "p", true).unwrap().id;
        assert!(core.set_shield_sites(false));
        core.store(true).count(private, store::Counter::HttpsUpgrades, 1, Some("a.test")).unwrap();
        assert!(core.store(true).shield_sites(private, 5).unwrap().is_empty());
        drop(core);
        let core = TestCore::open(dir.path(), false);
        let private = core.memory.create_profile("Private", "p", true).unwrap().id;
        core.store(true).count(private, store::Counter::HttpsUpgrades, 1, Some("a.test")).unwrap();
        assert!(core.store(true).shield_sites(private, 5).unwrap().is_empty(), "a new launch keeps the choice");
    }

    #[test]
    fn user_addresses_lose_tracking_parameters() {
        let dir = tempfile::tempdir().unwrap();
        let core = TestCore::open(dir.path(), true);
        let p = core.disk.profiles().unwrap().remove(0).id;
        core.open_profile(false, p, downloads).unwrap();
        let url = Url::parse("https://a.test/p?id=7&utm_source=x").unwrap();
        assert_eq!(core.clean_user_url(Some((false, p)), url.clone()).as_str(), "https://a.test/p?id=7");
        assert_eq!(core.clean_user_url(None, url).as_str(), "https://a.test/p?id=7");
    }
}
