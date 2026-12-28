// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use browser_core::closed::{Closed, ClosedGroup, ClosedTab};
use browser_core::command::{ENGINES, Input, classify_input, search_engine};
use browser_core::prompts::Prompt;
use browser_core::space_card::{SpaceDraft, Unsaved};
use browser_core::split::Splits;
use browser_core::suggest;
use browser_core::tabs::{Deletion, Model, TabKey};
use browser_core::toast;
use browser_core::{Core, site::site_host};
use engine::nav_policy::{OpenedAnyway, PopupRule};
use engine::view_policy::{DEFAULT_LEVEL_KEY, zoom_factor};
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::{Download, HistoryEntry, Id, Profile, SavedWindow, Store};
use url::Url;

use crate::data::Platform;
use crate::device::Device;

pub const SUGGESTIONS: usize = 6;
/// A phone or tablet keeps six tabs live unless Settings says otherwise, where the desktop clients keep ten.
pub const LIVE_TABS_DEFAULT: usize = 1;
pub const FILTER_SWITCHES: [(&str, &str, bool); 7] = [
    ("block_ads", "Ads", true),
    ("block_trackers", "Trackers", true),
    ("block_annoyances", "Cookie banners", true),
    ("block_malware", "Malware", true),
    ("block_popups", "Pop-ups and ad redirects", true),
    ("block_adult", "Adult content", false),
    (shield::groups::YOUTUBE_SETTING, "YouTube ads", true),
];
pub const BURNER_PREFIX: &str = "burner:";
/// What Android's main process writes into a new private session's data folder before starting it: `prefs::looks` of the main store.
pub const LOOKS_FILE: &str = "looks.json";

/// Whether the user typed input into the tab's committed page, as read when the tab left the screen; sleeping would lose it.
fn types_in(kept: &HashMap<TabKey, (String, engine::page_scripts::PageKeep)>, pages: &HashMap<TabKey, Page>, key: TabKey) -> bool {
    kept.get(&key).is_some_and(|(url, keep)| keep.edited && pages.get(&key).and_then(|p| p.committed.as_ref()) == Some(url))
}

/// A sign-in the view refused: its address, the page that led there and what the tab says of it until it is answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SignIn {
    pub url: String,
    pub from: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub back: bool,
    pub forward: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub zoom: f64,
    pub committed: Option<String>,
    pub awaiting_commit: bool,
    pub article: bool,
    /// The address the user last opened in this tab from the address field, until a load of it
    /// commits: that visit counts toward inline completion (`suggest::typed_visit`).
    pub typed: Option<String>,
    /// The certificate error page shown in place of the page (threat model S7).
    pub cert: Option<browser_core::cert_error::CertPage>,
    /// "Trust Certificate" waits for the owner check.
    pub cert_asking: bool,
    /// The page for a plain-HTTP load the site's Shield level kept from showing.
    pub https: Option<browser_core::https_page::HttpsPage>,
    /// The warning page a listed site's load shows in place of the page: its address and list.
    pub blocked: Option<(String, shield::Category)>,
    /// Why the only load of a tab without a page was refused, said until it is answered.
    pub refused: Option<String>,
    pub(crate) sign_in: Option<SignIn>,
    pub upgrade: browser_core::https_page::Upgrade,
    /// The engine committed its own error page for the failed load (Android), so it is a history
    /// entry Go Back leaves; iOS commits none.
    pub engine_error_page: bool,
    /// The address of the load that just failed, until another starts: the engine may still commit
    /// its own error page there.
    pub(crate) failed: Option<String>,
    /// The page that led to the address that did not open; `Some(None)` when the user asked for it.
    pub(crate) came: Option<Option<String>>,
    /// The address the user opens with Open Anyway, until the tab shows a page.
    pub(crate) anyway: Option<OpenedAnyway>,
    /// The failed address is named and the view covered, whatever it still shows.
    pub load_failed: bool,
    /// The view was made anew or its process ended, so `committed` is not on screen.
    pub(crate) emptied: bool,
    /// The host muted at Lockdown, which is not saved: the mute lasts while the tab stays on it.
    pub muted_host: Option<String>,
}

impl Page {
    /// Whether a warning of Tarn's own stands in the place of a page that did not open.
    pub fn stopped(&self) -> bool {
        self.cert.is_some() || self.https.is_some() || self.blocked.is_some()
    }

    /// The page before loads again into a view that lost it.
    pub(crate) fn comes_back(&self) -> bool {
        self.emptied && self.committed.as_ref() == Some(&self.url)
    }

    /// The load in progress ended without a page: the address names the one still on screen again,
    /// unless a card names the address that did not open.
    pub(crate) fn load_ended(&mut self) {
        self.loading = false;
        if self.stopped() || self.error.is_some() {
            return;
        }
        if let Some(url) = self.committed.clone() {
            self.url = url;
            self.awaiting_commit = false;
            self.typed = None;
            self.load_failed = self.engine_error_page;
            self.failed = self.failed.take().filter(|_| self.engine_error_page);
        }
    }

    /// The load of `url` failed. `error_page`: the engine puts its own error page in the view, so
    /// the page before it is no longer on screen.
    pub(crate) fn not_loaded(&mut self, url: &str, error_page: bool) {
        self.loading = false;
        self.failed = Some(url.to_owned());
        if error_page && !url.is_empty() {
            self.back |= self.committed.as_deref().is_some_and(|shown| shown != url);
            self.committed = Some(url.to_owned());
            self.awaiting_commit = false;
            self.engine_error_page = true;
            self.title.clear();
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub url: String,
    pub seq: u64,
    pub opener: Option<String>,
    /// A file the user opened (S6): only this load may reach a `file:` URL.
    pub file: bool,
    /// Open in Tarn of the mini window: the engine may take over the mini window's live page
    /// instead of loading `url` again.
    pub adopt: bool,
    /// Open Anyway: the user's own load as far as `OpenedAnyway` follows it, and a link's beyond.
    pub anyway: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewProps {
    pub key: TabKey,
    /// The key's wake number; a new view replaces the old one when a closed tab's id is reused.
    pub born: u64,
    pub tab: String,
    pub profile: String,
    pub level: ShieldLevel,
    pub levels: BTreeMap<String, String>,
    pub lists: Vec<String>,
    pub styles: BTreeMap<String, String>,
    pub theme_styles: Vec<(String, String)>,
    /// The user's site scripts that may run, host → JavaScript (`settings::site_scripts_prop`).
    pub site_scripts: serde_json::Value,
    pub zaps: BTreeMap<String, Vec<String>>,
    pub sort_downloads: bool,
    pub safe_browsing: bool,
    /// Web Inspector may attach: the developer tools are on or the profile is the Developer profile.
    pub inspectable: bool,
    /// The YouTube ad script, while Block YouTube ads is on.
    pub youtube: Option<String>,
    pub cert_exceptions: Vec<browser_core::cert_error::Exception>,
    pub site_exceptions: Vec<String>,
    pub blocking: serde_json::Value,
    pub load: Option<Load>,
    /// The selection menu's assistant commands; none where the assistant may not see the page.
    pub assistant: Option<Vec<String>>,
    /// What the tab's extensions add to its page's menu (`PageMenu::to_json`), or null.
    pub extension_menu: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileProps {
    pub profile: String,
    pub level: ShieldLevel,
    pub levels: BTreeMap<String, String>,
    pub lists: Vec<String>,
    pub styles: BTreeMap<String, String>,
    pub theme_styles: Vec<(String, String)>,
    pub site_scripts: serde_json::Value,
    pub zaps: BTreeMap<String, Vec<String>>,
    pub sort_downloads: bool,
    pub safe_browsing: bool,
    pub inspectable: bool,
    pub youtube: Option<String>,
    pub cert_exceptions: Vec<browser_core::cert_error::Exception>,
    /// Malware hosts the user chose Visit Anyway for, until quit.
    pub site_exceptions: Vec<String>,
    /// The per-site choices (`SiteRules::to_json`).
    pub blocking: serde_json::Value,
    pub assistant: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptRequest {
    pub tab: TabKey,
    pub prompt: Prompt,
}

impl std::ops::Deref for PromptRequest {
    type Target = Prompt;

    fn deref(&self) -> &Prompt {
        &self.prompt
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Command(TabKey, &'static str, Value),
    Open(String),
    PagePost(String, engine::tarn_ext::PageKind, String),
    PageServers(String, Value),
    /// After `runtime::RULES_DELAY`, the UI calls `Shell::rules_due` for this profile.
    RulesDue(Id),
    /// One batch of a page's text for the device's translator.
    Translate {
        key: TabKey,
        page: String,
        start: usize,
        texts: Vec<String>,
        source: String,
        target: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpaceItem {
    pub ix: usize,
    pub name: String,
    pub profile: String,
    pub private: bool,
    pub burner: bool,
}

pub(crate) type IconAsk = ((bool, Id), String);

const SPLITS: &str = "tab_splits";

pub struct Shell<D: Platform> {
    pub core: Core<D>,
    /// Website data stores no space or profile uses any more, for the UI to delete.
    pub retired: Vec<String>,
    pub model: Model,
    pub splits: Splits<TabKey>,
    /// The splits as they are on disk, and as the last command left them.
    splits_kept: (String, String),
    /// Whether the layout is wide enough to show a split's panes; a phone shows one tab.
    pub wide: bool,
    pub layout: browser_core::layout::Layout,
    pub sidebar_open: bool,
    pub tab_placement: browser_core::layout::TabPlacement,
    pub sidebar_layout: bool,
    pub pages: HashMap<TabKey, Page>,
    pub prompts: Vec<PromptRequest>,
    pub external: Option<(TabKey, String)>,
    /// The page that asked, empty where the engine names none; `None` for an address the user entered.
    pub external_origin: Option<String>,
    pub notice: Option<String>,
    /// What the user has just closed, in words.
    pub(crate) closed: Option<String>,
    /// Another app's links have just opened, which the page in front has to show.
    pub(crate) arrived: bool,
    /// The tone of the notice with this text; any other notice reads as information.
    pub tone: Option<(String, browser_core::toast::Tone)>,
    pub open_offer: Option<(TabKey, String, String)>,
    pub found: Option<(usize, Option<usize>)>,
    pub undo: Option<(String, u64)>,
    /// Download notices waiting; a harmless one keeps the tab that was in front, which alone shows it.
    pub(crate) download_notices: browser_core::toast::Queue<(String, browser_core::toast::Tone, Option<TabKey>, bool)>,
    pub(crate) cleared_downloads: Option<(String, (bool, Id), Vec<Download>)>,
    /// When links from other apps came, for `browser_core::incoming::admit_links`.
    pub(crate) incoming: Vec<std::time::Instant>,
    /// Whether the device shows a link from another app in a window of its own: an iPad, or an
    /// Android tablet.
    pub mini_windows: bool,
    pub mini: Option<crate::mini_window::MiniWindow>,
    pub peek: Option<crate::link_peek::LinkPeek>,
    /// The address a view without a tab last failed to load, by view: Android commits its own error page there.
    unopened: HashMap<&'static str, String>,
    /// The page Summarise in the peek read, for the chat to summarise.
    pub peek_summary: Option<(browser_core::assistant::Origin, browser_core::assistant::Pill)>,
    pub sort_undo: Option<(String, (bool, browser_core::cleanup::Undo))>,
    /// Pages, tabs and selections read for the assistant, with the command a selection runs, for
    /// the chat to attach.
    pub assistant_pages: Vec<(browser_core::assistant::Origin, browser_core::assistant::Pill, Option<String>)>,
    pub(crate) chat: crate::assistant::Chat<D>,
    pub transfers: Vec<crate::scripts::Transfer>,
    pub(crate) ended_transfers: HashSet<String>,
    pub transfers_moved: std::time::Instant,
    /// When the last download was saved, in private or not, until the ring has said so.
    pub(crate) saved: Option<(bool, std::time::Instant)>,
    /// When the warning page last showed; Visit Anyway ignores presses in the moments after.
    pub warning_shown: std::time::Instant,
    pub reader: Option<crate::scripts::Reader>,
    /// View Page Source: the tab and the markup it held.
    pub source: Option<(TabKey, String)>,
    /// The JSON documents read in tabs with the developer tools on, with the address each was read from.
    pub json_pages: HashMap<TabKey, (String, Rc<devkit::json_view::Tree>)>,
    pub(crate) json_changes: u64,
    /// The common dev ports a server listens on, once probed.
    pub local_servers: Option<Vec<u16>>,
    pub(crate) probing_servers: bool,
    pub responsive: Option<usize>,
    pub find_tabs: crate::scripts::FindTabs,
    pub picking: Option<(TabKey, u64)>,
    /// Capture Element waiting for its pick: the tab, the request and the visible page in CSS pixels.
    pub capturing: Option<(TabKey, u64, (f64, f64))>,
    pub shots: HashMap<u64, crate::capture::Shot>,
    pub clip: Option<browser_core::easel::PendingClip>,
    pub(crate) live: Option<crate::easels::Live>,
    /// How often each clip was taken again since the start, which names its picture.
    pub(crate) clips: HashMap<Id, u64>,
    pub stills: browser_core::gesture::Stills<TabKey>,
    pub player: browser_core::media::Player,
    pub(crate) calendar: crate::calendar::Calendar,
    pub(crate) settings: crate::settings_pages::Kept,
    /// The chat of a Meet call the mini-player shows (S37).
    pub meet: Option<(TabKey, browser_core::page_ops::MeetChat)>,
    pub(crate) auto_pip: browser_core::media::AutoPip,
    /// The tabs whose page last answered that an audible element of it plays.
    pub(crate) audible: std::collections::HashSet<TabKey>,
    /// The tabs WebKit called paused before their page answered whether something in it plays.
    pub(crate) pip_paused: std::collections::HashSet<TabKey>,
    pub translation: crate::translate::Translation,
    /// Insert Snippet waiting for its answer: the tab and the request.
    pub inserting: Option<(TabKey, u64)>,
    /// The tab and committed address Insert Snippet opened on.
    pub(crate) snippet_page: Option<(TabKey, String)>,
    pub switched_at: Option<i64>,
    pub(crate) scripts: HashMap<u64, (TabKey, crate::scripts::Script)>,
    pub(crate) icon_asks: HashMap<TabKey, HashMap<IconAsk, engine::favicon::Ticket>>,
    pub(crate) shielded: HashMap<TabKey, HashSet<String>>,
    /// Tabs a page opened in which the user has loaded nothing since, asleep or awake: a listed
    /// site they reach is a pop-up, with no Open Anyway.
    pub(crate) by_page: HashSet<TabKey>,
    pub(crate) burner_from: Option<(bool, Id)>,
    pub(crate) loads: HashMap<TabKey, Load>,
    pub(crate) visits: HashMap<TabKey, Id>,
    pub(crate) crashed: HashSet<TabKey>,
    pub hang: engine::lifecycle::Hang<TabKey>,
    pub(crate) clock: crate::clock::Clock,
    input_at: Option<std::time::Instant>,
    back_forward: engine::lifecycle::BackForwardTrim<TabKey>,
    used: HashMap<TabKey, std::time::Instant>,
    /// What sleeping would lose on each background tab's committed page, read as the tab left the screen.
    pub(crate) kept: HashMap<TabKey, (String, engine::page_scripts::PageKeep)>,
    scroll_back: HashMap<TabKey, (String, (f64, f64))>,
    /// Web pages finished loading since launch.
    pub finished_loads: u32,
    pub saving_power: bool,
    pub(crate) seq: u64,
    pub themes: crate::themes::Themes,
    pub filters: shield::update::Status,
    pub(crate) dir: PathBuf,
    pub(crate) filters_dir: PathBuf,
    pub(crate) lists: crate::lists::Lists<D>,
    pub filters_held: bool,
    pub(crate) set_switches: std::cell::Cell<u64>,
    pub ext: crate::extensions::Runtime,
    pub sync: crate::sync::Syncing,
    pub icons: engine::favicon::Tracker<(bool, Id), String>,
    pub(crate) opened: PathBuf,
    /// The file each tab opened with Open File: a slept tab loads it again as Open File.
    pub(crate) opened_files: HashMap<TabKey, String>,
    /// Each profile's certificate exceptions and the sites that had one since launch.
    pub(crate) cert_seen: std::cell::RefCell<HashMap<Id, engine::cert::Exceptions>>,
}

pub(crate) fn downloads_sink() -> Rc<dyn Fn(engine::Event)> {
    Rc::new(|_| {})
}

impl<D: Platform> Shell<D> {
    pub fn open(dir: &Path) -> Self {
        let core = Core::open(dir, false);
        engine::startup::mark("store open");
        let retired = core.take_retired_stores().into_iter().map(|s| s.uuid).collect();
        if D::private_process()
            && let Ok(file) = std::fs::File::open(dir.join(LOOKS_FILE))
        {
            let mut looks = String::new();
            if std::io::Read::read_to_string(&mut std::io::Read::take(file, browser_core::prefs::MAX_LOOKS_BYTES as u64 + 1), &mut looks).is_ok() {
                browser_core::prefs::take_looks(&core.disk, &looks);
            }
            std::fs::remove_file(dir.join(LOOKS_FILE)).ok();
        }
        let mut model = Model::new(browser_core::settings::live_tabs_or(&core.disk, LIVE_TABS_DEFAULT));
        model.reload_spaces(&core);
        let ix = if D::private_process() {
            model.private_space(&core).filter(|&ix| model.spaces.get(ix).is_some_and(|s| s.private)).unwrap_or(usize::MAX)
        } else {
            model.launch_space(&core, &SavedWindow::default())
        };
        let themes = crate::themes::Themes::open(&core.disk, dir);
        let layout = browser_core::layout::Layout::load(&core.disk);
        let sidebar_open = browser_core::layout::sidebar_open(&core.disk) && !browser_core::prefs::AUTO_HIDE_SIDEBAR.on(&core.disk);
        let tab_placement = browser_core::layout::TabPlacement::load(&core.disk);
        let opened = dir.join("Opened");
        let filters_dir = D::lists_dir().unwrap_or_else(|| dir.join("filters"));
        browser_core::open_file::clear(&opened);
        let mut shell = Shell {
            core,
            retired,
            model,
            splits: Splits::default(),
            splits_kept: Default::default(),
            wide: false,
            layout,
            sidebar_open,
            tab_placement,
            sidebar_layout: false,
            pages: HashMap::new(),
            prompts: Vec::new(),
            external: None,
            external_origin: None,
            notice: None,
            closed: None,
            arrived: false,
            tone: None,
            open_offer: None,
            found: None,
            undo: None,
            download_notices: Default::default(),
            cleared_downloads: None,
            incoming: Vec::new(),
            mini_windows: false,
            mini: None,
            peek: None,
            unopened: HashMap::new(),
            peek_summary: None,
            sort_undo: None,
            assistant_pages: Vec::new(),
            chat: crate::assistant::Chat::default(),
            transfers: Vec::new(),
            ended_transfers: HashSet::new(),
            transfers_moved: std::time::Instant::now(),
            saved: None,
            warning_shown: std::time::Instant::now(),
            reader: None,
            source: None,
            json_pages: HashMap::new(),
            json_changes: 0,
            local_servers: None,
            probing_servers: false,
            responsive: None,
            find_tabs: crate::scripts::FindTabs::default(),
            picking: None,
            capturing: None,
            shots: HashMap::new(),
            clip: None,
            live: None,
            clips: HashMap::new(),
            stills: Default::default(),
            player: Default::default(),
            calendar: Default::default(),
            settings: Default::default(),
            meet: None,
            auto_pip: Default::default(),
            audible: Default::default(),
            pip_paused: Default::default(),
            translation: crate::translate::Translation::new(D::Device::translates()),
            inserting: None,
            snippet_page: None,
            switched_at: None,
            scripts: HashMap::new(),
            icon_asks: HashMap::new(),
            shielded: HashMap::new(),
            by_page: HashSet::new(),
            burner_from: None,
            loads: HashMap::new(),
            visits: HashMap::new(),
            crashed: HashSet::new(),
            hang: Default::default(),
            clock: crate::clock::Clock::new(),
            input_at: None,
            back_forward: Default::default(),
            used: HashMap::new(),
            kept: HashMap::new(),
            scroll_back: HashMap::new(),
            finished_loads: 0,
            saving_power: false,
            seq: 0,
            themes,
            filters: shield::update::Status::default(),
            dir: dir.to_owned(),
            filters_held: shield::update::configured() && shield::cache::load_state(&filters_dir).version.is_some(),
            filters_dir,
            lists: crate::lists::Lists::new(),
            set_switches: std::cell::Cell::new(0),
            ext: crate::extensions::Runtime::default(),
            sync: Default::default(),
            icons: engine::favicon::Tracker::default(),
            opened,
            opened_files: HashMap::new(),
            cert_seen: Default::default(),
        };
        shell.ext.root = dir.join("Extensions");
        shell.filters.updates = shell.filter_updates();
        shell.switch_space(ix);
        shell.apply_theme();
        if shell.model.current_space().is_none() {
            shell.toast_as(browser_core::toast::Tone::Warning, "The private space could not be opened.".into());
        }
        shell
    }

    pub fn store(&self) -> &Store {
        self.core.store(self.model.private())
    }

    pub fn profile_id(&self) -> Option<Id> {
        self.model.profile().map(|(_, id)| id)
    }

    pub fn active_prompt(&self) -> Option<&PromptRequest> {
        self.prompts.iter().find(|p| Some(p.tab) == self.model.active)
    }

    pub fn active_page(&self) -> Option<&Page> {
        self.model.active.and_then(|k| self.pages.get(&k))
    }

    pub fn active_url(&self) -> String {
        self.active_page().map(|p| p.url.clone()).filter(|u| !u.is_empty()).or_else(|| self.model.active_tab().map(|t| t.url.clone())).unwrap_or_default()
    }

    /// Whether New Tab keeps the current tab, which shows no page, instead of opening another.
    pub fn new_tab_reuses(&self) -> bool {
        let page = self.active_page();
        self.model.new_tab_reuses(page.and_then(|p| p.committed.as_deref()).unwrap_or_default(), page.map(|p| p.url.as_str()), &self.splits).is_some()
    }

    pub fn tab_count(&self) -> usize {
        self.model.tabs.len()
    }

    pub fn store_id(&self, private: bool, profile_id: Id) -> Option<String> {
        self.store_id_of(private, profile_id, None)
    }

    /// The store of the profile, or the own one of its space; none, so no page loads, while that
    /// store is not open.
    pub(crate) fn store_id_of(&self, private: bool, profile_id: Id, space_store: Option<&str>) -> Option<String> {
        let id = self.core.profiles.borrow().get(&(private, profile_id)).and_then(|rt| rt.data_of(space_store).map(D::store_id))?;
        let burner = private && self.core.burners.borrow().contains(&profile_id);
        Some(match id.strip_prefix("private:") {
            Some(session) if burner => format!("{BURNER_PREFIX}{session}"),
            _ => id,
        })
    }

    pub fn in_burner(&self) -> bool {
        self.model.burner_shown()
    }

    pub fn records(&self) -> bool {
        self.model.profile().is_some_and(|(private, id)| self.core.keeps_records(private, id))
    }

    /// What every view of the current profile shares, read from its stores.
    pub fn profile_props(&self) -> Option<ProfileProps> {
        let (private, profile_id) = self.model.profile()?;
        let props = self.profile_props_of(private, profile_id)?;
        Some(ProfileProps { assistant: self.model.assistant_commands(&self.core), ..props })
    }

    /// `profile_props` of any open profile, without the assistant's commands.
    pub fn profile_props_of(&self, private: bool, profile_id: Id) -> Option<ProfileProps> {
        let profile = self.store_id(private, profile_id)?;
        let profiles = self.core.profiles.borrow();
        let rt = profiles.get(&(private, profile_id))?;
        let mut levels: BTreeMap<String, String> = rt.overrides.borrow().iter().map(|(h, l)| (h.clone(), l.as_str().to_owned())).collect();
        levels.insert(DEFAULT_LEVEL_KEY.to_owned(), rt.profile.shield_level.as_str().to_owned());
        let store = self.core.store(private);
        let styles = engine::page_scripts::site_styles(store.site_css(profile_id).unwrap_or_default(), store.dark_sites(profile_id).unwrap_or_default())
            .into_iter()
            .collect();
        let mut zaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if !private {
            for (host, selector) in store.zapped_elements(profile_id).unwrap_or_default() {
                zaps.entry(host).or_default().push(selector);
            }
        }
        Some(ProfileProps {
            profile,
            level: rt.profile.shield_level,
            levels,
            lists: shield::groups::switched_on(|k| self.core.disk.setting(k).ok().flatten()),
            styles,
            theme_styles: self.theme_styles(private, profile_id),
            site_scripts: browser_core::settings::site_scripts_prop(&self.core.disk, store, profile_id, private),
            zaps,
            sort_downloads: self.setting_on(crate::scripts::SORT_DOWNLOADS),
            safe_browsing: browser_core::onboarding::privacy::BLOCK_DANGEROUS.on(&self.core.disk),
            inspectable: self.developer() || rt.profile.is_dev,
            youtube: self.filter_switch(shield::groups::YOUTUBE_SETTING).then(|| self.core.youtube_script.borrow().clone()),
            cert_exceptions: self.cert_exceptions_of(private, profile_id),
            site_exceptions: {
                let mut hosts: Vec<String> = rt.rules.exceptions.borrow().iter().cloned().collect();
                hosts.sort();
                hosts
            },
            blocking: rt.rules.to_json(),
            assistant: None,
        })
    }

    pub fn views(&self) -> Vec<ViewProps> {
        self.views_from(self.profile_props().as_ref())
    }

    /// The live tabs' views over `props`, which `profile_props` read and the caller may keep until
    /// the profile's data changes.
    pub fn views_from(&self, props: Option<&ProfileProps>) -> Vec<ViewProps> {
        let Some(props) = props else { return Vec::new() };
        let mut keys: Vec<TabKey> = self.model.lifecycle.live().filter(|k| self.model.tab(*k).is_some()).collect();
        keys.sort_by_key(|k| k.id);
        let local = browser_core::devtools::LOCAL_PAGES.on(&self.core.disk) && !cfg!(target_os = "android");
        let store = |key| {
            let space = self.model.space_of(&self.core, key)?;
            Some((key, self.store_id_of(space.private, space.space.profile_id, space.space.data_store_uuid.as_deref())?))
        };
        keys.into_iter()
            .filter_map(store)
            .map(|(key, profile)| ViewProps {
                born: self.model.lifecycle.born(key).unwrap_or_default(),
                profile,
                inspectable: self.inspectable(key, props, local),
                assistant: self.model.assistant_menu_for(&self.core, props.assistant.as_ref(), &self.tab_url(key)),
                extension_menu: self.extension_menu(key),
                ..self.view_of(props, key, format!("{}{}", if key.private { "p" } else { "n" }, key.id), self.loads.get(&key))
            })
            .collect()
    }

    /// A page over its profile's `props`, with the protections every view of it has.
    pub(crate) fn view_of(&self, props: &ProfileProps, key: TabKey, tab: String, load: Option<&Load>) -> ViewProps {
        let props = props.clone();
        ViewProps {
            key,
            born: 0,
            tab,
            profile: props.profile,
            level: props.level,
            levels: props.levels,
            lists: props.lists,
            styles: props.styles,
            theme_styles: props.theme_styles,
            site_scripts: props.site_scripts,
            zaps: props.zaps,
            sort_downloads: props.sort_downloads,
            safe_browsing: props.safe_browsing,
            inspectable: props.inspectable,
            youtube: props.youtube,
            cert_exceptions: props.cert_exceptions,
            site_exceptions: props.site_exceptions,
            blocking: props.blocking,
            load: load.filter(|_| !self.filters_held).cloned(),
            assistant: None,
            extension_menu: Value::Null,
        }
    }

    fn inspectable(&self, key: TabKey, props: &ProfileProps, local: bool) -> bool {
        let page = Url::parse(&self.tab_url(key)).ok();
        let level = self.model.profile_of(&self.core, key).and_then(|id| self.core.level(key.private, id, page.as_ref())).unwrap_or(ShieldLevel::Lockdown);
        browser_core::devtools::inspectable(props.inspectable, false, local, key.private, level, page.as_ref())
    }

    fn open_current_profile(&self) {
        if let Some((private, id)) = self.model.profile() {
            self.core.open_profile(private, id, downloads_sink);
            let space_store = self.model.current_space().and_then(|s| s.space.data_store_uuid.as_deref());
            if let Some(store) = self.core.profiles.borrow().get(&(private, id)).and_then(|rt| rt.data_of(space_store).map(D::store_id)) {
                D::Device::warm_up(store);
            }
        }
    }

    pub fn activate(&mut self, key: TabKey) {
        if self.model.tab(key).is_none() {
            return;
        }
        let _span = (self.model.active != Some(key)).then(|| engine::startup::span(engine::startup::TAB_SWITCH));
        let now = std::time::Instant::now();
        let leaving = self.visible_tabs();
        for tab in &leaving {
            self.back_forward.shown(*tab, now);
            self.used.insert(*tab, now);
        }
        if self.model.active != Some(key) && self.pages.get(&key).is_some_and(|p| p.blocked.is_some()) {
            browser_core::prompts::restart(&mut self.warning_shown, now);
        }
        let refused = self.refusal_shown() || self.sign_in_shown();
        self.model.active = Some(key);
        if refused || self.notice.is_none() || self.download_notices.iter().any(|n| self.notice.as_ref() == Some(&n.0)) {
            self.show_download_notice();
        }
        if self.external.as_ref().is_some_and(|(k, _)| *k != key) {
            self.external = None;
        }
        let mut partners = self.splits.partners(key, |pane| self.model.tab(pane).is_some());
        if !self.wide {
            partners.clear();
        }
        let (kept, pages) = (&self.kept, &self.pages);
        let gone = self.model.lifecycle.activate_with_sparing(&partners, key, |t| types_in(kept, pages, t));
        for gone in gone {
            if gone == key || partners.contains(&gone) {
                self.model.lifecycle.keep(gone);
            } else {
                self.sleep(gone);
            }
        }
        self.model.touch(&self.core, key, browser_core::now());
        for tab in leaving.into_iter().filter(|t| *t != key && !partners.contains(t)) {
            self.ask_keep(tab);
        }
        for pane in partners.into_iter().chain([key]) {
            self.kept.remove(&pane);
            self.wake(pane);
        }
    }

    /// Follows the layout's width: a wide one wakes the active tab's split, a phone lets it sleep.
    pub fn set_wide(&mut self, wide: bool) {
        if self.wide != wide {
            self.wide = wide;
            if let Some(active) = self.model.active {
                self.activate(active);
            }
        }
    }

    fn wake(&mut self, key: TabKey) {
        let Some(tab) = self.model.tab(key).cloned() else { return };
        if !self.loads.contains_key(&key) && !tab.url.is_empty() {
            self.start_load(key, &tab.url, None);
        }
        self.pages.entry(key).or_insert_with(|| Page { url: tab.url, title: tab.title, zoom: 1.0, ..Page::default() });
    }

    pub(crate) fn load_in(&mut self, key: TabKey, url: &str, opener: Option<String>) {
        self.by_page.remove(&key);
        self.start_load(key, url, opener);
    }

    /// Reloads the page `key` shows with the view's `command`; an address that did not open loads again as it was opened.
    pub(crate) fn reload(&mut self, key: TabKey, command: &'static str) -> Vec<Effect> {
        let failed = self.pages.get(&key).filter(|p| p.load_failed).and_then(|p| p.failed.clone()).filter(|url| Url::parse(url).is_ok());
        let again = failed.is_some();
        let url = failed.unwrap_or_else(|| self.named_url(key));
        if self.link_from(key, &url).is_none() && !again {
            return vec![Effect::Command(key, command, Value::Null)];
        }
        self.load_again(key, &url);
        Vec::new()
    }

    pub fn reload_active(&mut self, command: &'static str) -> Vec<Effect> {
        self.model.active.map(|key| self.reload(key, command)).unwrap_or_default()
    }

    pub(crate) fn start_load(&mut self, key: TabKey, url: &str, opener: Option<String>) {
        self.shielded.remove(&key);
        if opener.is_none() {
            self.crashed.remove(&key);
        }
        self.seq += 1;
        let file = self.opened_files.get(&key).is_some_and(|f| f == url);
        self.loads.insert(key, Load { url: url.to_owned(), seq: self.seq, opener, file, adopt: false, anyway: false });
        let page = self.pages.entry(key).or_insert_with(|| Page { zoom: 1.0, ..Page::default() });
        page.url = url.to_owned();
        page.came = None;
        page.anyway = None;
        page.error = None;
        page.cert = None;
        page.https = None;
        page.blocked = None;
        page.upgrade.clear();
        page.load_failed |= page.engine_error_page;
        page.loading = true;
        page.awaiting_commit = true;
        self.forget_refusal(key);
        self.forget_sign_in(key);
    }

    pub fn new_tab(&mut self, url: Option<&str>) -> Option<TabKey> {
        if self.in_burner()
            && let Some(key) = self.model.active
        {
            if let Some(url) = url.filter(|u| !u.is_empty()) {
                self.load_in(key, url, None);
            }
            return Some(key);
        }
        let key = self.model.new_tab(&self.core, url.unwrap_or_default(), None, self.new_tab_placement())?;
        self.model.reload_space(&self.core);
        self.activate(key);
        Some(key)
    }

    /// Shows a file the user picked, staged by `browser_core::open_file::stage`, in a new tab.
    pub fn open_file(&mut self, url: &Url) {
        let Some(key) = self.new_tab(None) else { return };
        // A burner's one view would keep the read grant of the file it showed before.
        if self.opened_files.insert(key, url.to_string()).is_some() {
            self.unmount(key);
            self.activate(key);
        }
        self.load_in(key, url.as_str(), None);
    }

    /// The largest file Open File takes: a copy of it lies in the app's data while its tab is open.
    pub const MAX_FILE: u64 = 1 << 30;

    /// `open_file` for the copy a shell made of the picked file.
    pub(crate) fn open_picked(&mut self, path: &std::path::Path, name: &str) {
        let staged = crate::picked::Picked::new::<D>(path).and_then(|file| {
            let small = file.path().metadata().is_ok_and(|m| m.len() <= Self::MAX_FILE);
            small.then_some(()).ok_or_else(|| "it is too large.".to_owned())?;
            browser_core::open_file::stage_moved(&self.opened_dir(), name, file.path()).map_err(|e| e.to_string())
        });
        match staged {
            Ok(url) => self.open_file(&url),
            Err(e) => self.toast_as(browser_core::toast::Tone::Warning, format!("The file could not be opened: {e}")),
        }
    }

    /// Where Open File copies a picked file: under this process's data folder, cleared at launch;
    /// a private space's and a burner's copies apart, so closing either deletes them.
    pub fn opened_dir(&self) -> PathBuf {
        if self.in_burner() {
            self.opened.join("burner")
        } else if self.model.private() {
            self.opened.join("private")
        } else {
            self.opened.clone()
        }
    }

    pub fn navigate(&mut self, text: &str) -> Vec<Effect> {
        self.open_input(text, false, false)
    }

    pub fn navigate_typed(&mut self, text: &str) -> Vec<Effect> {
        self.open_input(text, self.search_shortcuts(), false)
    }

    /// Whether typed `text` names an address Tarn does not open; the field says so instead of opening it.
    pub fn rejects(&self, text: &str) -> bool {
        matches!(classify_input(text, &ENGINES[self.search_engine()], self.search_shortcuts(), self.model.private()), Some(Input::Rejected))
    }

    /// Opens what was typed in a new tab: the address field opened by New Tab creates the tab
    /// only once the user picks something to open.
    pub fn open_typed_in_new_tab(&mut self, text: &str) -> Vec<Effect> {
        self.open_input(text, self.search_shortcuts(), true)
    }

    /// Whether typed `text` is searched for rather than opened as an address.
    pub fn searches(&self, text: &str) -> bool {
        matches!(classify_input(text, &ENGINES[self.search_engine()], self.search_shortcuts(), self.model.private()), Some(Input::Search(_)))
    }

    /// What Go does with typed `text`, in words and as an icon.
    pub fn first_row(&self, text: &str) -> (String, &'static str) {
        let (engine, shortcuts) = (&ENGINES[self.search_engine()], self.search_shortcuts());
        match classify_input(text, engine, shortcuts, self.model.private()) {
            Some(Input::Navigate(_)) => ("Open".into(), "globe"),
            Some(Input::External(url)) => (format!("Open in another app ({})", url.scheme()), "external-link"),
            Some(Input::Rejected) => ("This kind of address cannot be opened".into(), "triangle-alert"),
            _ => (format!("Search {}", search_engine(text, engine, shortcuts).name), "search"),
        }
    }

    fn open_input(&mut self, text: &str, shortcuts: bool, new_tab: bool) -> Vec<Effect> {
        let engine = &ENGINES[self.search_engine()];
        let input = match classify_input(text, engine, shortcuts, self.model.private()) {
            Some(Input::Navigate(url)) => Some(Input::Navigate(self.core.clean_counted_url(self.model.profile(), url))),
            input => input,
        };
        let credit = matches!(input, Some(Input::Navigate(_)));
        match input {
            Some(Input::Navigate(url) | Input::Search(url)) => {
                match self.model.active.filter(|_| !new_tab) {
                    Some(key) => {
                        self.load_in(key, url.as_str(), None);
                        let shown = self.pages.get(&key).and_then(|p| p.committed.clone());
                        self.model.note_pending(&self.core, key, url.as_str(), shown.as_deref());
                    }
                    None => {
                        self.new_tab(Some(url.as_str()));
                    }
                }
                if let Some(page) = self.model.active.filter(|_| credit).and_then(|key| self.pages.get_mut(&key)) {
                    page.typed = Some(url.to_string());
                }
                Vec::new()
            }
            Some(Input::External(url)) => {
                if let Some(key) = self.model.active {
                    self.external = Some((key, url.to_string()));
                    self.external_origin = None;
                }
                Vec::new()
            }
            Some(Input::Rejected) => {
                self.notice = Some("Tarn does not open this kind of address.".into());
                Vec::new()
            }
            Some(Input::Command(_)) | None => Vec::new(),
        }
    }

    pub fn close_or_unload(&mut self, key: TabKey) {
        if self.model.tab(key).is_some_and(|t| t.kind != store::TabKind::Ephemeral) {
            self.unload_tab(key);
        } else {
            self.close_tab(key);
        }
    }

    pub fn close_tab(&mut self, key: TabKey) {
        self.close_many(&[key]);
    }

    /// Brings back the splits of the last run.
    pub(crate) fn restore_splits(&mut self) {
        let kept = self.core.disk.setting(SPLITS).ok().flatten().unwrap_or_default();
        let place = |id| self.core.disk.tab(id).ok().map(|tab| (TabKey { private: false, id }, tab.space_id));
        self.splits = Splits::restored(&serde_json::from_str(&kept).unwrap_or_default(), place);
        self.splits_kept = (kept.clone(), kept);
    }

    /// Keeps the splits for the next run once a command has left them as they were, so that a divider on the move is
    /// not written at each step. A private tab's split is never kept.
    pub(crate) fn keep_splits(&mut self) {
        if D::private_process() {
            return;
        }
        let now = self.splits.kept(|key| (!key.private).then_some(key.id));
        let now = if now.as_array().is_some_and(Vec::is_empty) { String::new() } else { now.to_string() };
        if now != self.splits_kept.0 && now == self.splits_kept.1 && self.core.disk.set_setting(SPLITS, &now).is_ok() {
            self.splits_kept.0.clone_from(&now);
        }
        self.splits_kept.1 = now;
    }

    pub(crate) fn close_tabs(&mut self, keys: &[TabKey]) -> Option<u64> {
        self.close_batch(keys, None)
    }

    pub fn close_group(&mut self, id: Id) {
        let keys = browser_core::sidebar::group_tabs(&self.model, id);
        if self.in_burner() && !keys.is_empty() {
            self.burn_closed(toast::closed(true, keys.len()));
            return;
        }
        let group = browser_core::sidebar::closed_group(&self.model, id);
        let closed = self.close_batch(&keys, group).is_some();
        browser_core::sidebar::remove_group(&mut self.model, &self.core, id, false);
        if closed {
            self.toast_closed(toast::closed(true, keys.len()));
        }
    }

    pub(crate) fn unload_tab(&mut self, key: TabKey) {
        if self.model.tab(key).is_none_or(|t| t.kind == store::TabKind::Ephemeral) {
            return;
        }
        self.splits.leave(key);
        self.sleep(key);
        if self.model.active == Some(key) {
            self.show_after_close(key, None);
        }
    }

    /// The address `key` opens again as the user's own, which one a page led to is not.
    fn own_address(&self, key: TabKey) -> Option<String> {
        self.pages
            .get(&key)
            .and_then(|p| p.committed.clone())
            .filter(|url| self.link_from(key, url).is_none())
            .or_else(|| self.loads.get(&key).filter(|l| l.opener.is_none() && !l.file && !l.anyway).map(|l| l.url.clone()))
    }

    /// Closes `key`, which the user leaves, and shows `next`; without Undo where that would bring
    /// back an empty tab.
    pub(crate) fn close_left(&mut self, key: TabKey, next: Option<TabKey>) {
        let empty = self.model.tab(key).is_some_and(|t| t.kind == store::TabKind::Ephemeral && t.url.is_empty());
        if empty && self.own_address(key).is_none() {
            self.close_quietly(key, next);
            return;
        }
        self.model.active = None;
        self.close_or_unload(key);
        self.show_after_close(key, next);
    }

    fn close_batch(&mut self, keys: &[TabKey], group: Option<ClosedGroup>) -> Option<u64> {
        let (private, profile_id) = self.model.profile()?;
        let tabs: Vec<_> = keys.iter().filter_map(|k| self.model.tab(*k).cloned().map(|t| (*k, t))).collect();
        let space_id = tabs.first()?.1.space_id;
        let active = self.model.active.filter(|a| keys.contains(a));
        let neighbour = active.and_then(|a| {
            if let Some(heir) = self.splits.heir(a, keys) {
                return Some(heir);
            }
            let order = self.model.visible_tab_order();
            let at = order.iter().position(|k| *k == a)?;
            let after = order[at + 1..].iter().find(|k| !keys.contains(k));
            let before = order[..at].iter().rev().find(|k| !keys.contains(k));
            if browser_core::prefs::CLOSE_SELECTS_PREVIOUS.on(&self.core.disk) { before.or(after) } else { after.or(before) }.copied()
        });
        let closed = tabs
            .iter()
            .map(|(key, tab)| ClosedTab {
                url: self.own_address(*key).unwrap_or(tab.url.clone()),
                title: tab.title.clone(),
                state: None,
                position: tab.position,
                group: None,
                web_engine: None,
                link: None,
            })
            .collect();
        let serial = self.model.push_closed(Closed { private, profile_id, space_id, tabs: closed, group });
        for (key, _) in &tabs {
            self.forget(*key);
            self.store().delete_tab(key.id).ok();
        }
        self.model.reload_space(&self.core);
        if let Some(active) = active {
            self.show_after_close(active, neighbour);
        }
        Some(serial)
    }

    fn show_after_close(&mut self, key: TabKey, next: Option<TabKey>) {
        self.model.active = None;
        match next.or_else(|| self.model.pick(|k| k == key)) {
            Some(next) => self.activate(next),
            None => {
                self.new_tab(None);
            }
        }
    }

    /// Closes a tab a page opened that has nothing left to show, in this space or another, without a
    /// "Tab closed" notice, and goes back to its opener; `false` for any other tab, which stays.
    pub(crate) fn close_site_popup(&mut self, key: TabKey) -> bool {
        let previous_first = browser_core::prefs::CLOSE_SELECTS_PREVIOUS.on(&self.core.disk);
        let Some(next) = self.model.after_popup(&self.core, key, previous_first) else { return false };
        self.close_quietly(key, self.splits.heir(key, &[key]).or(next));
        true
    }

    fn close_quietly(&mut self, key: TabKey, next: Option<TabKey>) {
        let shown = self.model.active == Some(key);
        self.download_notices.iter_mut().filter(|n| n.2 == Some(key)).for_each(|n| n.2 = next);
        self.forget(key);
        self.core.store(key.private).delete_tab(key.id).ok();
        self.model.reload_space(&self.core);
        if shown {
            self.show_after_close(key, next);
            self.show_download_notice();
        }
    }

    fn unmount(&mut self, key: TabKey) {
        self.drop_scripts(key);
        self.extension_tab_gone(key, false);
        self.model.lifecycle.remove(key);
        self.used.remove(&key);
        self.kept.remove(&key);
        self.forget_refusal(key);
        self.forget_sign_in(key);
        self.pages.remove(&key);
        self.loads.remove(&key);
        self.prompts.retain(|p| p.tab != key);
        self.shots.retain(|_, shot| shot.key != key);
        if self.external.as_ref().is_some_and(|(k, _)| *k == key) {
            self.external = None;
        }
    }

    pub fn ask_still(&mut self, key: TabKey, (width, height): (f64, f64)) -> Vec<Effect> {
        let covered = self.pages.get(&key).is_some_and(crate::state::warns);
        let seq = self.next_seq();
        if covered || !self.stills.ask(key, seq, key.private || self.model.private()) {
            return Vec::new();
        }
        vec![Effect::Command(key, "snapshotRect", json!({ "seq": seq, "x": 0, "y": 0, "width": width, "height": height }))]
    }

    pub fn keep_space_stills(&mut self) {
        let live: Vec<TabKey> = self.model.tabs.iter().map(|t| self.model.key(t)).collect();
        self.stills.keep_only(&live);
    }

    pub fn forget(&mut self, key: TabKey) {
        self.opened_files.remove(&key);
        self.scroll_back.remove(&key);
        self.stills.forget(key);
        self.splits.leave(key);
        self.unmount(key);
        self.extension_tab_gone(key, true);
        self.shielded.remove(&key);
        self.by_page.remove(&key);
        self.download_notices.retain(|n| n.2 != Some(key));
        if self.reader.as_ref().is_some_and(|r| r.key == key) {
            self.reader = None;
        }
        if self.source.as_ref().is_some_and(|(k, _)| *k == key) {
            self.source = None;
        }
        self.forget_devtools(key);
        self.visits.remove(&key);
        self.crashed.remove(&key);
        self.translation.forget(key);
    }

    pub fn reopen_closed(&mut self) -> bool {
        let Some((ix, closed)) = self.model.closed_tabs.pop(&self.model.spaces) else { return false };
        self.restore_closed(ix, closed)
    }

    pub(crate) fn restore_closed(&mut self, ix: usize, closed: Closed) -> bool {
        if ix != self.model.space_ix {
            self.switch_space(ix);
        }
        let Some(id) = closed.restore(&self.core) else { return false };
        self.model.reload_space(&self.core);
        self.activate(TabKey { private: closed.private, id });
        true
    }

    pub fn spaces(&self) -> Vec<SpaceItem> {
        let names: HashMap<(bool, Id), String> = [false, true]
            .into_iter()
            .flat_map(|private| self.core.store(private).profiles().unwrap_or_default().into_iter().map(move |p| ((private, p.id), p.name)))
            .collect();
        self.model
            .spaces
            .iter()
            .enumerate()
            .map(|(ix, s)| SpaceItem {
                ix,
                name: s.space.name.clone(),
                profile: names.get(&(s.private, s.space.profile_id)).cloned().unwrap_or_default(),
                private: s.private,
                burner: s.private && Some(s.space.id) == self.model.burner,
            })
            .filter(|s| s.private || !D::private_process())
            .collect()
    }

    fn shows(space: &browser_core::tabs::SpaceRef) -> bool {
        space.private || !D::private_process()
    }

    pub fn space_dots(&self) -> browser_core::sidebar::SpaceDots {
        browser_core::sidebar::space_dots(&self.model, browser_core::sidebar::SPACE_DOTS_TARGETS, Self::shows)
    }

    pub fn neighbour_space(&self, step: browser_core::sidebar::Step) -> Option<usize> {
        browser_core::sidebar::neighbour_space(&self.model, step, Self::shows)
    }

    pub fn can_add_space(&self) -> bool {
        !D::private_process()
    }

    /// Whether the space had no tab, so the switch opened an empty one.
    pub fn switch_space(&mut self, ix: usize) -> bool {
        if !self.model.spaces.get(ix).is_some_and(Self::shows) {
            return false;
        }
        let _span = (ix != self.model.space_ix).then(|| engine::startup::span(engine::startup::SPACE_SWITCH)).flatten();
        let leaving_burner = self.in_burner() && ix != self.model.space_ix;
        if self.model.switch_space(&self.core, ix).is_none() {
            return false;
        }
        if leaving_burner {
            self.drop_burner();
        }
        self.follow_space_theme();
        let hidden: Vec<TabKey> = self.model.lifecycle.live().filter(|k| self.model.tab(*k).is_none()).collect();
        for key in hidden {
            self.unmount(key);
        }
        self.open_current_profile();
        if let Some(profile) = self.model.profile() {
            self.load_icons(profile);
        }
        self.ensure_extensions();
        match self.model.pick(|_| false) {
            Some(key) => {
                self.activate(key);
                false
            }
            None => {
                self.new_tab(None);
                true
            }
        }
    }

    pub fn profiles(&self) -> Vec<Profile> {
        self.core.disk.profiles().unwrap_or_default()
    }

    pub fn space_draft(&self, editing: Option<usize>) -> SpaceDraft {
        match editing.and_then(|ix| self.model.spaces.get(ix)) {
            Some(space) => SpaceDraft::edit(space),
            None => SpaceDraft::new(&self.model.spaces, self.model.current_space(), &self.profiles()),
        }
    }

    pub fn save_space(&mut self, draft: &SpaceDraft) -> bool {
        if D::private_process() && !draft.private {
            return false;
        }
        let saved = self.core.save_space(draft, &self.model.spaces, &self.profiles());
        if let (Ok(id), Some(_)) = (&saved, draft.separation()) {
            self.store_changed(*id);
        }
        match saved {
            Ok(id) if draft.editing.is_none() => self.show_space(draft.private, id),
            Ok(_) => {
                self.model.reload_spaces(&self.core);
                self.follow_space_theme();
                true
            }
            Err(Unsaved::Invalid) => false,
            Err(Unsaved::Failed(_)) => {
                self.toast_as(browser_core::toast::Tone::Warning, "The space could not be saved.".into());
                false
            }
        }
    }

    /// Loads the tabs of a space again in the store it uses since it was saved.
    fn store_changed(&mut self, id: Id) {
        self.model.reload_spaces(&self.core);
        let Some(profile) = self.model.spaces.iter().find(|s| !s.private && s.space.id == id).map(|s| s.space.profile_id) else { return };
        self.model.reload_space(&self.core);
        self.settle_stores();
        self.push_extensions(profile);
        self.leave_unlisted();
    }

    /// Lets go of the panes and the active tab the space does not list any more.
    fn leave_unlisted(&mut self) {
        self.model.leave_moved_panes(&self.core, &mut self.splits, self.model.active);
        if self.model.active.is_some_and(|k| self.model.tab(k).is_none()) {
            self.model.active = None;
            match self.model.pick(|_| false) {
                Some(key) => self.activate(key),
                None => drop(self.new_tab(None)),
            }
        }
    }

    /// Empties the website data stores no space or profile uses any more and leaves them to the UI
    /// to delete; each stays listed until it is gone, so a later launch retries.
    fn settle_stores(&mut self) {
        for store in self.core.take_retired_stores() {
            D::wipe_persistent(&store.uuid);
            self.retired.push(store.uuid);
        }
    }

    /// Hides the space at `ix` from the space list, leaving it for a shown neighbour when it is the
    /// one in use, or shows it again.
    pub fn set_space_hidden(&mut self, private: bool, id: Id, hidden: bool) {
        let Some(ix) = self.model.spaces.iter().position(|s| (s.private, s.space.id) == (private, id)) else { return };
        if let Some(Some(next)) = self.model.set_space_hidden(&self.core, ix, hidden) {
            self.switch_space(next);
        }
    }

    /// Deletes a space and its tabs, unless it is its profile's last (`Model::delete_space`).
    pub fn delete_space(&mut self, private: bool, id: Id) {
        let Some((keys, next)) = self.model.delete_space(&self.core, private, id) else { return };
        self.settle_stores();
        for key in keys {
            self.forget(key);
        }
        if let Some(next) = next {
            self.switch_space(next);
        }
    }

    /// Deletes the space, or with its profile's last space the profile, only as the user was told
    /// (`Model::deletion`): nothing when that changed since.
    pub fn delete_space_or_profile(&mut self, asked: &Deletion) {
        if !self.model.still_deletes(asked) {
            return;
        }
        match asked.profile {
            Some(profile) => drop(self.delete_profile(profile)),
            None => self.delete_space(asked.private, asked.space),
        }
    }

    /// Renames a profile or gives it another colour; false when another profile has the name.
    pub fn edit_profile(&mut self, id: Id, name: &str, color: &str) -> bool {
        let Some(name) = browser_core::profiles::profile_name(&self.core.disk, name, Some(id)) else { return false };
        if self.core.disk.set_profile(id, &name, color).is_err() {
            return false;
        }
        if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(false, id)) {
            rt.profile.name = name;
            rt.profile.color = color.into();
        }
        self.model.reload_spaces(&self.core);
        true
    }

    /// The first space of the profile, which the profile switcher shows.
    pub fn profile_space(&self, id: Id) -> Option<usize> {
        self.model.spaces.iter().position(|s| !s.private && s.space.profile_id == id && Self::shows(s))
    }

    /// Deletes a profile with its spaces and tabs; its website data is emptied unless another
    /// profile shares it. Never the last profile.
    pub fn delete_profile(&mut self, id: Id) -> bool {
        let Some(deleted) = browser_core::profiles::delete(&self.core.disk, id) else { return false };
        for key in self.tabs_gone() {
            self.forget(key);
        }
        self.drop_extensions(id);
        self.close_link_peek_of(|p| p == (false, id));
        self.forget_chat_of(id);
        if !deleted.still_used {
            D::wipe_persistent(&deleted.store);
            browser_core::profiles::set_retired(&self.core.disk, &deleted.store, true);
        }
        self.settle_stores();
        self.core.profiles.borrow_mut().remove(&(false, id));
        self.model.reload_spaces(&self.core);
        if self.model.current_space().is_none()
            && let Some(ix) = self.model.spaces.iter().position(Self::shows)
        {
            self.switch_space(ix);
        }
        true
    }

    /// Adds or updates the spaces of a shared file (`Core::import_spaces`) and shows the first; the
    /// tabs an update removed are let go.
    pub fn import_spaces(&mut self, profile: Id, shared: &[browser_core::space_share::Shared], update: bool) {
        let result = self.core.import_spaces(profile, shared, update);
        for key in self.tabs_gone() {
            self.forget(key);
        }
        self.model.reload_spaces(&self.core);
        let ids = match result {
            Ok(ids) => ids,
            Err(notice) => return self.toast_as(browser_core::toast::Tone::Warning, notice),
        };
        let Some(&id) = ids.first() else { return };
        self.show_space(false, id);
    }

    /// Shows what a sync round applied: spaces and tabs it `changed`, and the profile whose
    /// `levels` it wrote, which reach its pages and extensions at once.
    pub fn synced(&mut self, changed: bool, levels: Option<Id>) {
        if let Some(id) = levels {
            self.core.refresh_levels(id);
            self.extension_level_changed(id);
            self.push_rules(id, std::time::Instant::now());
        }
        if !changed {
            return;
        }
        self.settle_stores();
        let gone = self.tabs_gone();
        for key in &gone {
            self.forget(*key);
        }
        let store = &self.core;
        self.splits.retain(|k| store.store(k.private).tab(k.id).is_ok());
        let profile = self.model.profile();
        self.model.reload_spaces(&self.core);
        self.model.closed_tabs.retain(&self.model.spaces);
        if self.model.current_space().is_none() {
            let ix = self.model.spaces.iter().position(|s| Some((s.private, s.space.profile_id)) == profile).unwrap_or(0);
            self.switch_space(ix);
            return;
        }
        self.model.reload_space(&self.core);
        self.leave_unlisted();
    }

    /// Tabs live or asleep whose row another change deleted.
    fn tabs_gone(&self) -> HashSet<TabKey> {
        let asleep = self.scroll_back.keys().chain(self.opened_files.keys()).chain(self.visits.keys()).chain(self.shielded.keys());
        let asleep = asleep.chain(self.by_page.iter()).chain(self.crashed.iter()).copied();
        self.model.lifecycle.live().chain(asleep).filter(|k| self.core.store(k.private).tab(k.id).is_err()).collect()
    }

    fn show_space(&mut self, private: bool, id: Id) -> bool {
        self.model.reload_spaces(&self.core);
        let Some(ix) = self.model.spaces.iter().position(|s| s.private == private && s.space.id == id) else { return false };
        self.switch_space(ix);
        true
    }

    pub fn enter_private(&mut self) {
        if let Some(started) = D::open_private_space(&browser_core::prefs::looks(&self.core.disk)) {
            if !started {
                self.toast_as(browser_core::toast::Tone::Warning, "The private space could not be opened.".into());
            }
            return;
        }
        if let Some(ix) = self.model.private_space(&self.core) {
            self.switch_space(ix);
        }
    }

    pub fn close_private(&mut self) {
        if let Some(closed) = D::close_private_space() {
            if !closed {
                self.toast_as(browser_core::toast::Tone::Warning, "The private space could not be closed.".into());
            }
            return;
        }
        if self.in_burner() {
            self.burn();
        }
        self.part_transfers(|t| t.private);
        browser_core::open_file::clear(&self.opened.join("private"));
        let burner = self.model.burner;
        let private: Vec<(Id, Id)> =
            self.model.spaces.iter().filter(|s| s.private && Some(s.space.id) != burner).map(|s| (s.space.id, s.space.profile_id)).collect();
        let profiles: HashSet<Id> = private.iter().map(|(_, p)| *p).collect();
        let keys: Vec<TabKey> =
            self.model.lifecycle.live().filter(|k| k.private && self.model.profile_of(&self.core, *k).is_none_or(|p| profiles.contains(&p))).collect();
        for key in keys {
            self.forget(key);
        }
        // Private tab ids start again in the next session, so no private pane or peek may outlive this one.
        self.splits.retain(|k| !k.private);
        self.close_link_peek_of(|(private, _)| private);
        let burner: HashSet<TabKey> = self.model.burner_tabs(&self.core).into_iter().collect();
        self.by_page.retain(|k| !k.private || burner.contains(k));
        self.drop_private_notices();
        if self.sort_undo.as_ref().is_some_and(|(_, (private, _))| *private) {
            self.sort_undo = None;
        }
        self.opened_files.retain(|k, _| !k.private);
        for (_, profile_id) in &private {
            self.core.store(true).delete_profile(*profile_id).ok();
            self.forget_icons((true, *profile_id));
            self.core.profiles.borrow_mut().remove(&(true, *profile_id));
            self.model.closed_tabs.clear_profile(true, *profile_id);
        }
        for key in self.tabs_gone() {
            self.forget(key);
        }
        let was_private = self.model.private();
        self.model.reload_spaces(&self.core);
        if was_private || self.model.current_space().is_none() {
            let ix = self.model.way_back_from_private();
            self.switch_space(ix);
        }
    }

    pub fn site_level(&self) -> Option<ShieldLevel> {
        let (private, id) = self.model.profile()?;
        let url = Url::parse(&self.active_url()).ok();
        self.core.level(private, id, url.as_ref())
    }

    /// Whether the page shown came over https with a certificate the system trusts.
    pub fn page_secure(&self) -> bool {
        self.model.active.is_some_and(|key| self.secure(key))
    }

    /// Whether `key` shows the page of its address: loaded, not loading or stopped, and not in place of one that failed.
    fn loaded(&self, key: TabKey) -> bool {
        self.pages.get(&key).is_some_and(|p| {
            let failed = p.error.is_some() || p.stopped() || p.load_failed || p.engine_error_page;
            let origin = |url: &str| Url::parse(url).ok().map(|u| u.origin());
            !failed && !p.awaiting_commit && p.committed.as_deref().is_some_and(|url| origin(url) == origin(&p.url))
        })
    }

    pub(crate) fn secure(&self, key: TabKey) -> bool {
        let url = self.tab_url(key);
        self.loaded(key)
            && (url.starts_with("https://") || url.starts_with("blob:https://"))
            && !Url::parse(&url).is_ok_and(|url| self.model.profile().is_some_and(|profile| self.cert_excepted(profile, &url)))
    }

    /// Whether `key`'s address is marked as not secure: a page has loaded over plain HTTP or under a certificate the user trusted.
    pub fn not_secure(&self, key: TabKey) -> bool {
        self.loaded(key) && self.model.profile().is_some_and(|profile| self.committed_not_secure(profile, Some(&self.tab_url(key))))
    }

    /// `not_secure` for the page a view without a tab committed, if it has.
    pub(crate) fn committed_not_secure(&self, profile: (bool, Id), page: Option<&str>) -> bool {
        page.and_then(|page| Url::parse(page).ok()).is_some_and(|url| browser_core::command::address(&url).1 || self.cert_excepted(profile, &url))
    }

    pub fn page_not_secure(&self) -> bool {
        self.model.active.is_some_and(|key| self.not_secure(key))
    }

    /// The address the chrome names for `key`: of a page that did not open, not of the one still in its view.
    pub fn named_url(&self, key: TabKey) -> String {
        let unopened = self.pages.get(&key).filter(|page| page.stopped() || page.load_failed);
        unopened.map(|page| page.url.clone()).filter(|url| !url.is_empty()).unwrap_or_else(|| self.tab_url(key))
    }

    pub(crate) fn note_unopened(&mut self, view: &'static str, name: &str, url: &str) {
        match name {
            "started" => _ = self.unopened.remove(view),
            "failed" => _ = self.unopened.insert(view, url.to_owned()),
            _ => {}
        }
    }

    /// The page `view` committed, unless it is the engine's error page in place of one that failed.
    pub(crate) fn opened<'a>(&self, view: &str, page: Option<&'a str>) -> Option<&'a str> {
        page.filter(|page| self.unopened.get(view).is_none_or(|failed| failed != page))
    }

    /// The server in front and the profile it is open in, as a site card's calls name what they are about.
    pub(crate) fn site_about(&self) -> Option<String> {
        let ((private, profile), url) = (self.model.profile()?, Url::parse(&self.active_url()).ok()?);
        Some(format!("{}{profile}:{}:{}", if private { 'p' } else { 'n' }, site_host(&url)?, url.port_or_known_default().unwrap_or_default()))
    }

    pub fn active_host(&self) -> Option<String> {
        Url::parse(&self.active_url()).ok().and_then(|u| site_host(&u).map(str::to_owned))
    }

    pub fn set_site_level(&mut self, level: Option<ShieldLevel>) -> bool {
        let (Some((private, id)), Some(host)) = (self.model.profile(), self.active_host()) else { return false };
        if self.core.set_site_override(private, id, &host, level).is_err() {
            return false;
        }
        if !private {
            self.extension_level_changed(id);
            self.push_rules(id, std::time::Instant::now());
        }
        true
    }

    fn site_rules(&self) -> Option<(bool, Id, browser_core::site::SiteRules)> {
        let (private, id) = self.model.profile()?;
        Some((private, id, self.core.profiles.borrow().get(&(private, id))?.rules.clone()))
    }

    /// Whether the user turned ad, tracker and cookie-banner blocking off on the page's site.
    pub fn site_paused(&self) -> bool {
        self.active_host().zip(self.site_rules()).is_some_and(|(host, (_, _, rules))| rules.paused.borrow().contains(&host))
    }

    pub fn paused_sites(&self) -> Vec<String> {
        let mut hosts: Vec<String> = self.site_rules().map(|(_, _, rules)| rules.paused.borrow().iter().cloned().collect()).unwrap_or_default();
        hosts.sort();
        hosts
    }

    pub fn set_site_paused(&mut self, paused: bool) {
        if let Some(host) = self.active_host() {
            self.set_host_paused(host, paused);
        }
    }

    pub fn set_host_paused(&mut self, host: String, paused: bool) {
        let Some((private, id, rules)) = self.site_rules() else { return };
        if self.core.store(private).set_site_paused(id, &host, paused).is_err() {
            return;
        }
        if paused {
            rules.paused.borrow_mut().insert(host.clone());
        } else {
            rules.paused.borrow_mut().remove(&host);
        }
        self.reload_host(&host);
    }

    pub fn site_popups(&self) -> PopupRule {
        let origin = Url::parse(&self.active_url()).ok().map(|u| browser_core::site::popup_origin(&u));
        origin.zip(self.site_rules()).and_then(|(origin, (_, _, rules))| rules.popups.borrow().get(&origin).copied()).unwrap_or_default()
    }

    pub fn set_site_popups(&mut self, rule: PopupRule) {
        let (Ok(url), Some((private, id))) = (Url::parse(&self.active_url()), self.model.profile()) else { return };
        let allow = match rule {
            PopupRule::Default => None,
            PopupRule::Allow => Some(true),
            PopupRule::Block => Some(false),
        };
        self.core.set_permission(private, id, &browser_core::site::popup_origin(&url), browser_core::site::POPUPS, allow).ok();
    }

    pub fn site_overrides(&self) -> Vec<(String, ShieldLevel)> {
        let Some(profile) = self.model.profile() else { return Vec::new() };
        let profiles = self.core.profiles.borrow();
        let Some(rt) = profiles.get(&profile) else { return Vec::new() };
        let mut list: Vec<_> = rt.overrides.borrow().iter().map(|(h, l)| (h.clone(), *l)).collect();
        list.sort();
        list
    }

    pub fn remove_site_override(&mut self, host: &str) {
        let Some((private, id)) = self.model.profile() else { return };
        if self.core.set_site_override(private, id, host, None).is_ok() && !private {
            self.extension_level_changed(id);
            self.push_rules(id, std::time::Instant::now());
        }
    }

    pub fn default_level(&self) -> ShieldLevel {
        let Some((private, id)) = self.model.profile() else { return ShieldLevel::Standard };
        self.core.store(private).profile(id).map(|p| p.shield_level).unwrap_or_default()
    }

    pub fn shield_wipes_data(&self, level: ShieldLevel) -> Option<String> {
        let (private, id) = self.model.profile()?;
        browser_core::profiles::shield_wipes_data(level, private, self.default_level())
            .then(|| self.core.store(private).profile(id).map(|p| browser_core::text::bounded_title(&p.name)).unwrap_or_default())
    }

    pub fn set_default_level(&mut self, level: ShieldLevel) -> bool {
        let Some((private, id)) = self.model.profile() else { return false };
        if self.core.store(private).set_profile_shield_level(id, level).is_err() {
            return false;
        }
        self.core.profiles.borrow_mut().remove(&(private, id));
        self.open_current_profile();
        if !private {
            self.open_extensions(id);
            self.extension_level_changed(id);
        }
        true
    }

    fn engine_key(&self) -> Option<String> {
        let (private, id) = self.model.profile()?;
        Some(browser_core::command::engine_key(private, id))
    }

    pub fn search_engine(&self) -> usize {
        let stored = self.engine_key().and_then(|k| self.core.disk.setting(&k).ok().flatten());
        stored.and_then(|s| ENGINES.iter().position(|e| e.name == s)).unwrap_or(0)
    }

    pub fn set_search_engine(&self, ix: usize) {
        if let (Some(key), Some(engine)) = (self.engine_key(), ENGINES.get(ix)) {
            self.core.disk.set_setting(&key, engine.name).ok();
        }
    }

    pub fn filter_switch(&self, key: &str) -> bool {
        let default = FILTER_SWITCHES.iter().find(|(k, _, _)| *k == key).is_some_and(|(_, _, d)| *d);
        self.core.disk.setting(key).ok().flatten().map_or(default, |v| v == "on")
    }

    pub fn set_filter_switch(&mut self, key: &str, on: bool) -> bool {
        let saved = self.core.disk.set_setting(key, if on { "on" } else { "off" }).is_ok();
        if !saved {
            self.toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(key));
        }
        saved
    }

    pub fn clear_data(&mut self) {
        let Some((private, id)) = self.model.profile() else { return };
        if !private {
            self.close_auth_of(id);
        }
        let store = self.core.store(private);
        store.clear_history(id).ok();
        store.clear_downloads(id).ok();
        store.clear_cert_exceptions(id).ok();
        self.download_notices.clear();
        self.cleared_downloads = None;
        self.model.closed_tabs.clear_profile(private, id);
        self.forget_icons((private, id));
        if !private && self.mini.as_ref().is_some_and(|m| m.profile == id) {
            self.mini = None;
        }
        self.close_link_peek_of(|p| p == (private, id));
        if !private {
            self.forget_chat_of(id);
        }
        let before = self.store_id(private, id);
        if let Some(rt) = self.core.profiles.borrow_mut().remove(&(private, id)) {
            D::wipe_persistent(&rt.own_store);
            if !private {
                self.core.disk.space_stores(id).unwrap_or_default().iter().for_each(|uuid| D::wipe_persistent(uuid));
            }
        }
        self.open_current_profile();
        if !private {
            self.open_extensions(id);
        }
        if before.is_some() && before == self.store_id(private, id) && before.as_deref().is_some_and(|s| s.starts_with("private:")) {
            self.notice = Some("History cleared. Website data goes when the private space closes.".into());
            return;
        }
        self.notice = Some("Browsing data cleared.".into());
    }

    pub fn clear_history(&mut self, range: browser_core::library::HistoryRange) {
        let Some((private, id)) = self.model.profile() else { return };
        if browser_core::library::clear_history(self.core.store(private), id, range, browser_core::now()).is_err() {
            return;
        }
        if range == browser_core::library::HistoryRange::All {
            self.model.closed_tabs.clear_profile(private, id);
            self.forget_icons((private, id));
        }
        self.notice = Some("History cleared.".into());
    }

    pub fn remove_history_url(&mut self, url: &str) {
        if let Some((private, id)) = self.model.profile() {
            self.core.store(private).delete_history_url(id, url).ok();
        }
    }

    pub fn day_starts(&self, now: i64) -> (i64, i64) {
        browser_core::library::day_starts(self.store(), now)
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        self.profile_id().and_then(|id| self.store().history(id, 200).ok()).unwrap_or_default()
    }

    pub fn downloads(&self) -> Vec<Download> {
        self.profile_id().and_then(|id| self.store().downloads(id).ok()).unwrap_or_default()
    }

    pub fn clear_downloads(&mut self) {
        let Some(profile) = self.model.profile() else { return };
        let list = self.downloads();
        if self.core.store(profile.0).clear_downloads(profile.1).is_ok() {
            let text = "Downloads cleared".to_owned();
            self.cleared_downloads = Some((text.clone(), profile, list));
            self.notice = Some(text);
        }
    }

    /// For an address field edited from `typed` to `value` (`suggest::edit`): the history rows
    /// `value` names, and the completion to prefill from the open tabs and the history.
    pub fn suggestions(&self, typed: &str, value: &str) -> (Vec<HistoryEntry>, Option<suggest::Completion>) {
        self.suggest_from(&self.suggestion_history(), typed, value)
    }

    pub fn suggestion_history(&self) -> Vec<HistoryEntry> {
        if !self.suggesting() {
            return Vec::new();
        }
        self.profile_id().and_then(|id| self.store().history(id, 500).ok()).unwrap_or_default()
    }

    pub fn suggest_from(&self, history: &[HistoryEntry], typed: &str, value: &str) -> (Vec<HistoryEntry>, Option<suggest::Completion>) {
        let _span = engine::startup::span(engine::startup::PALETTE_QUERY);
        if !self.suggesting() {
            return (Vec::new(), None);
        }
        let (rows, completion) = suggest::edit(typed, value, &self.model.tabs, history, SUGGESTIONS, browser_core::now());
        (rows.into_iter().cloned().collect(), completion)
    }

    pub(crate) fn record_visit(&mut self, key: TabKey, url: &str, title: &str, now: i64) {
        let typed = self.pages.get_mut(&key).is_some_and(|p| suggest::typed_visit(&mut p.typed, url));
        let Some(id) = self.profile_id().filter(|_| self.records()) else { return };
        if !matches!(Url::parse(url).map(|u| u.scheme().to_owned()).as_deref(), Ok("http" | "https")) {
            return;
        }
        if let Ok(visit) = self.store().add_history(id, url, title, now, typed) {
            self.visits.insert(key, visit);
        }
    }

    pub(crate) fn retitle(&mut self, key: TabKey, url: &str, title: &str) {
        if let (Some(id), Some(visit)) = (self.profile_id(), self.visits.get(&key).copied()) {
            self.store().retitle_visit(id, visit, url, title).ok();
        }
        self.store().update_tab_page(key.id, url, title).ok();
        if let Some(tab) = self.model.tabs.iter_mut().find(|t| t.id == key.id) {
            tab.url = url.to_owned();
            tab.title = title.to_owned();
        }
    }

    /// `split` (Open Link in Split View) puts the tab beside its opener while the layout shows splits.
    pub(crate) fn new_popup_tab(&mut self, opener: TabKey, from: Option<String>, url: &str, link: bool, split: bool, by_page: bool) {
        let Some(from) = from else {
            self.notice = Some("Tarn did not open a popup from a page that is still loading.".into());
            return;
        };
        self.open_popup_tab(opener, from, url, link, split, by_page);
    }

    /// Opens `url` as `opener`'s pop-up tab, judged from the page `from` (S10).
    pub(crate) fn open_popup_tab(&mut self, opener: TabKey, from: String, url: &str, link: bool, split: bool, by_page: bool) {
        if self.in_burner() {
            self.notice = Some("A burner tab does not open pop-ups.".into());
            return;
        }
        let same_store = self.model.same_store(&self.core, opener);
        let fresh = Url::parse(url).ok().filter(|u| link && browser_core::extensions::store_install(u).is_none());
        if let Some(ix) = fresh.and_then(|u| self.routed_space(&u)) {
            self.switch_space(ix);
            if let Some(key) = self.new_tab(None) {
                self.load_in(key, url, Some(from));
                if by_page {
                    self.by_page.insert(key);
                }
            }
            return;
        }
        if !same_store {
            return;
        }
        let beside = split && self.wide && (self.model.active == Some(opener) || self.shown_split().is_some_and(|s| s.panes().contains(&opener)));
        let Some(key) = self.model.open_tab(&self.core, "", None, browser_core::tabs::Opened::Link(opener), self.new_tab_placement()) else {
            return;
        };
        self.model.reload_space(&self.core);
        self.load_in(key, url, Some(from));
        if by_page {
            self.by_page.insert(key);
        }
        if beside {
            self.splits.join(opener, key);
        }
        self.activate(key);
    }

    /// The user's own Stop, which not every engine answers with an event.
    pub fn stop_loading(&mut self) -> Vec<Effect> {
        if self.model.active.is_some_and(|key| self.load_ended(key, false)) {
            return Vec::new();
        }
        self.active_command("stop", Value::Null)
    }

    /// The load of `key` ended without a page. Where the view holds none either, the page before loads again,
    /// as its own load and not the user's; a card names it if that very load ended, unless the user asks for it
    /// `again`. Whether a load started.
    pub(crate) fn load_ended(&mut self, key: TabKey, again: bool) -> bool {
        let Some(page) = self.pages.get_mut(&key) else { return false };
        let ends = page.comes_back() && !again;
        page.load_ended();
        let Some(url) = page.committed.clone().filter(|_| page.emptied && !page.stopped() && page.error.is_none()) else { return false };
        if ends {
            page.failed = Some(url);
            page.load_failed = true;
            page.error = Some("Loading was stopped.".into());
            return false;
        }
        let from = Some(url.clone()).filter(|url| !url.starts_with("file:"));
        self.start_load(key, &url, from);
        true
    }

    pub fn active_command(&self, name: &'static str, args: Value) -> Vec<Effect> {
        self.model.active.map(|k| vec![Effect::Command(k, name, args)]).unwrap_or_default()
    }

    /// Each live tab off screen for `engine::lifecycle::BACK_FORWARD_IDLE` drops the pages kept for Back.
    pub fn drop_back_forward_caches(&mut self, now: std::time::Instant) -> Vec<Effect> {
        let shown = self.visible_tabs();
        let live: Vec<(TabKey, bool)> = self.model.lifecycle.live().map(|k| (k, shown.contains(&k))).collect();
        self.back_forward.due(live, now).into_iter().map(|k| Effect::Command(k, "dropBackForwardCache", Value::Null)).collect()
    }

    /// Puts a tab to sleep, keeping the offset its page was scrolled to for when the page loads again.
    pub(crate) fn sleep(&mut self, key: TabKey) {
        let committed = self.pages.get(&key).and_then(|p| p.committed.clone());
        if let Some((url, keep)) = self.kept.remove(&key).filter(|(url, keep)| committed.as_ref() == Some(url) && keep.scroll != (0., 0.)) {
            self.scroll_back.insert(key, (url, keep.scroll));
        }
        self.unmount(key);
    }

    /// The offset a slept tab's page returns to once it has loaded `url` again.
    pub(crate) fn scroll_back_to(&mut self, key: TabKey, url: &str) -> Option<(f64, f64)> {
        self.scroll_back.remove(&key).filter(|(slept, _)| slept == url).map(|(_, offset)| offset)
    }

    /// Applies the tab choices of Settings: tabs beyond the live-tab limit sleep at once, and turning
    /// sleeping on after Never counts every idle time from now.
    pub fn set_tab_choice(&mut self, key: &str, name: &str) -> Vec<Effect> {
        let was_never = browser_core::settings::sleep_after(&self.core.disk).is_none();
        self.core.disk.set_setting(key, name).ok();
        let shown = self.visible_tabs();
        let media = self.player.tab();
        let (kept, pages) = (&self.kept, &self.pages);
        for key in self.model.lifecycle.set_max_live_sparing(
            browser_core::settings::live_tabs_or(&self.core.disk, LIVE_TABS_DEFAULT),
            |k| media == Some(k) || shown.contains(&k),
            |k| types_in(kept, pages, k),
        ) {
            self.sleep(key);
        }
        let now = std::time::Instant::now();
        if was_never && browser_core::settings::sleep_after(&self.core.disk).is_some() {
            self.used.values_mut().for_each(|used| *used = now);
        }
        self.sleep_idle_tabs(now, browser_core::settings::Pressure::Normal);
        Vec::new()
    }

    /// Puts to sleep the temporary tabs off screen for `settings::max_idle`; pinned tabs, tiles and the tab
    /// holding the mini-player stay awake.
    pub fn sleep_idle_tabs(&mut self, now: std::time::Instant, pressure: browser_core::settings::Pressure) -> bool {
        let max_idle = browser_core::settings::max_idle(browser_core::settings::sleep_after(&self.core.disk), pressure, self.saving_power);
        let shown = self.visible_tabs();
        let media = self.player.tab();
        let live: Vec<TabKey> = self.model.lifecycle.live().collect();
        let before = live.len();
        for key in live {
            let ephemeral = self.model.tab(key).map(|t| t.kind == store::TabKind::Ephemeral);
            let used = *self.used.entry(key).or_insert(now);
            if ephemeral == Some(true)
                && !shown.contains(&key)
                && media != Some(key)
                && !types_in(&self.kept, &self.pages, key)
                && max_idle.is_some_and(|max| now.saturating_duration_since(used) >= max)
            {
                self.sleep(key);
            }
        }
        self.model.lifecycle.live().count() != before
    }

    /// A touch on the page or the app coming to the front: the pings below go on while the user is there.
    pub fn note_input(&mut self, now: std::time::Instant) {
        self.input_at = Some(now);
    }

    /// Pings the shown page, as `engine::lifecycle::Hang` asks, every `PING_EVERY` while `active` and in use.
    pub fn ping_page(&mut self, now: std::time::Instant, active: bool) -> Vec<Effect> {
        match self.model.active.filter(|k| active && !engine::lifecycle::waits_on_dialog(self.prompts.iter().filter(|p| p.tab == *k).map(|p| p.kind.as_str())))
        {
            Some(key) if self.hang.ping_while_used(key, now, self.input_at.map_or(std::time::Duration::ZERO, |at| now.saturating_duration_since(at))) => {
                vec![Effect::Command(key, "ping", serde_json::json!({ "seq": 0 }))]
            }
            Some(_) => Vec::new(),
            None => {
                self.hang.forget();
                Vec::new()
            }
        }
    }

    pub fn hung(&self, now: std::time::Instant) -> bool {
        self.hang.hung_on(self.model.active, now)
    }

    pub fn wait_for_page(&mut self, now: std::time::Instant) -> Vec<Effect> {
        self.hang.wait(now);
        Vec::new()
    }

    /// Reload on the hung-page card: the tab gets a new view, loaded at the page's address.
    pub fn reload_hung(&mut self) -> Vec<Effect> {
        self.hang.forget();
        if let Some(key) = self.model.active {
            let url = self.pages.get(&key).map(|p| p.url.clone()).filter(|u| !u.is_empty());
            let from = url.as_deref().and_then(|url| self.link_from(key, url));
            self.unmount(key);
            self.activate(key);
            if let Some(url) = url {
                self.load_in(key, &url, from);
            }
        }
        Vec::new()
    }

    pub fn dismiss_error(&mut self) -> Vec<Effect> {
        let Some(key) = self.model.active else { return Vec::new() };
        if let Some(page) = self.pages.get_mut(&key) {
            page.error = None;
            page.cert = None;
            page.https = None;
            page.blocked = None;
            self.load_ended(key, true);
        }
        Vec::new()
    }

    pub fn zoom_by(&mut self, step: f64) -> Vec<Effect> {
        let now = self.active_page().map_or(1.0, |p| p.zoom);
        self.zoom(if step == 0.0 { 1.0 } else { now + step })
    }

    pub fn zoom(&mut self, factor: f64) -> Vec<Effect> {
        let Some(key) = self.model.active else { return Vec::new() };
        let factor = zoom_factor(factor);
        if let Some(page) = self.pages.get_mut(&key) {
            page.zoom = factor;
        }
        vec![Effect::Command(key, "zoom", json!({ "factor": factor }))]
    }
}
