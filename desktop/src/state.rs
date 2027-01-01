// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows' state: the core's spaces and tabs (`browser_core`, kept on disk by `store`), what
//! each live page reports, and the shell's own UI state. Views read the projection in `spaces`,
//! which `sync` rebuilds from the core after every change.

pub mod assistant;
mod browsing;
pub mod extensions;
mod hang;
pub mod incoming;
pub mod keyboard;
pub mod live;
pub mod safety;
mod scripts;
pub mod sidebar;
mod site;
pub mod spaces;
mod styles;
mod tabs;
pub mod windows;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use browser_core::command::Connection;
use browser_core::haptics::Event as Haptic;
use browser_core::incoming::WindowMode;
use browser_core::layout::TabPlacement;
use browser_core::load_error::{LoadError, Problem};
use browser_core::shortcuts;
use browser_core::tabs::{Model, TabKey};
use engine::nav_policy::OpenedAnyway;
use rune::{Pixels, TextEdit, WindowHandle};
use shield::ShieldLevel;
use store::{Id, TabKind, WebEngine};

use crate::keys::{Bindings, Command};

pub type Core = browser_core::Core<crate::native::DataStore>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Sidebar,
    TopTabs,
    /// The tabs behind a bar under the page.
    Gestures,
}

impl Layout {
    pub fn key(self) -> &'static str {
        match self {
            Layout::Sidebar => "sidebar",
            Layout::TopTabs => "top",
            Layout::Gestures => "gestures",
        }
    }

    fn from_key(key: &str) -> Layout {
        [Layout::TopTabs, Layout::Gestures].into_iter().find(|l| l.key() == key).unwrap_or(Layout::Sidebar)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Profiles,
    Themes,
    Sync,
    Privacy,
    Tabs,
    Search,
    Extensions,
    Shortcuts,
    Ai,
    About,
}

/// Everything that opens over the page or the sidebar, the topmost first, as `views::window` draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Menu,
    Space,
    SiteCard,
    ExtensionServers,
    QuickLink,
    Address,
    Command,
    Switcher,
    Style,
    Find,
}

impl Overlay {
    const ALL: [Overlay; 10] = [
        Overlay::Menu,
        Overlay::Space,
        Overlay::SiteCard,
        Overlay::ExtensionServers,
        Overlay::QuickLink,
        Overlay::Address,
        Overlay::Command,
        Overlay::Switcher,
        Overlay::Style,
        Overlay::Find,
    ];
}

impl Section {
    pub const ALL: [Section; 11] = [
        Section::General,
        Section::Profiles,
        Section::Themes,
        Section::Privacy,
        Section::Tabs,
        Section::Search,
        Section::Sync,
        Section::Extensions,
        Section::Shortcuts,
        Section::Ai,
        Section::About,
    ];

    /// The section's icon and the colour of its tile in the Settings sidebar.
    pub fn icon(self) -> (&'static str, &'static str) {
        match self {
            Section::General => ("gear", "#8E8E93"),
            Section::Profiles => ("person", "#32ADE6"),
            Section::Themes => ("palette", "#FF375F"),
            Section::Sync => ("reload", "#5AC8FA"),
            Section::Privacy => ("shield", "#0A84FF"),
            Section::Tabs => ("layout-grid", "#FF9F0A"),
            Section::Search => ("search", "#30B158"),
            Section::Ai => ("sparkles", "#FF375F"),
            Section::Extensions => ("braces", "#5E5CE6"),
            Section::Shortcuts => ("command", "#AF52DE"),
            Section::About => ("info", "#636366"),
        }
    }

    /// Words a Settings search finds this section by, besides its name.
    pub fn keywords(self) -> &'static str {
        match self {
            Section::General => {
                "motion haptics default browser engine webkit chromium developer tools inspector devtools localhost json measure downloads sort folders images videos documents screenshots library"
            }
            Section::Profiles => "accounts name colour new edit delete export json import another browser sites set up private developer",
            Section::Privacy => {
                "passwords autofill logins safari passkeys sign-in shield ads trackers cookies banners youtube pop-ups malware dangerous adult https tracking lockdown strict history clear sites permissions camera microphone zoom muted certificates connections filter lists updates"
            }
            Section::Tabs => "swipe gestures two fingers picture in picture video sleep awake archive close unused memory new tab start page",
            Section::Search => "engine duckduckgo startpage ecosia google brave bing suggestions shortcuts bangs",
            Section::Extensions => "add-ons addons plugins install github bitwarden servers sites permissions updates",
            Section::Shortcuts => "keyboard hotkeys keys",
            Section::Themes => {
                "theme themes dark light tabs on top sidebar accent colour density compact transparent motion colours colors gallery backdrop fog search bar address toolbar liquid glass frosted clear effect css github websites reset"
            }
            Section::Sync => "devices icloud drive google dropbox onedrive syncthing folder passphrase encrypted",
            Section::Ai => "assistant chat claude openai ollama codex cli api key commands browse for me voice history titles agents mcp control",
            Section::About => "version licence source code privacy notice imprint update updates nightly restart",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Profiles => "Profiles",
            Section::Themes => "Appearance",
            Section::Sync => "Sync",
            Section::Privacy => "Privacy & Shield",
            Section::Tabs => "Tabs",
            Section::Search => "Search",
            Section::Extensions => "Extensions",
            Section::Shortcuts => "Shortcuts",
            Section::Ai => "AI",
            Section::About => "About Tarn",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn key(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

/// The shell's own switches, kept in the profile store's settings under `desktop.`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub sleep_tabs: bool,
    pub suggestions: bool,
    pub reduce_motion: bool,
    pub keep_history: bool,
    pub keep_closed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { sleep_tabs: true, suggestions: true, reduce_motion: false, keep_history: true, keep_closed: false }
    }
}

/// Everything the shell saves, compared each frame so a change is written once.
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    prefs: Prefs,
    layout: Layout,
    theme: Theme,
    sidebar: bool,
    sidebar_width: i32,
    bindings: Bindings,
}

pub fn shield_label(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Standard => "Standard",
        ShieldLevel::Strict => "Strict",
        ShieldLevel::Lockdown => "Lockdown",
    }
}

/// What a live page reported; kept beside the stored tab so a reload of the lists loses nothing.
#[derive(Default)]
pub struct Live {
    applied_url: Option<String>,
    unsaved_mute: Option<String>,
    pub loading: bool,
    /// The page has content; until then the engine's view is see-through.
    pub committed: bool,
    /// When the shell sent the tab from the page it shows to another site; none once that page
    /// has been covered for the wait.
    left: Option<std::time::Instant>,
    /// The address to load in a new view, and since when the page covers the one that goes for it: a
    /// view that goes in plain sight leaves a hole for a frame or two.
    pub goes: Option<(url::Url, std::time::Instant)>,
    pub back: bool,
    pub forward: bool,
    pub blocked: u32,
    /// The page plays sound now.
    pub playing: bool,
    pub media: engine::lifecycle::MediaUse,
    /// The history row of the page shown, for its title once the page names itself.
    pub visit: Option<Id>,
    pub same_document: browser_core::page_history::SameDocument,
    /// Tarn sent the tab to an address whose page has not come yet.
    pub expected: bool,
    /// The page the user typed, so its visit counts as typed.
    pub typed: Option<String>,
    pub failed: Option<LoadError>,
    /// The page's process ended and the page has not come back since.
    pub crashed: bool,
    /// The page that said it has an article to read.
    pub article: Option<String>,
    /// Where the page was scrolled to when it went to sleep.
    pub scroll_back: Option<(url::Url, (f64, f64))>,
    /// The page is asked for its site's storage on its way to the other engine, which it goes to
    /// without an answer by then.
    pub switching: Option<std::time::Instant>,
    /// That storage and the profile it is from, until the new page exists.
    handover: Option<((bool, Id), engine::handover::Storage)>,
    /// The Back list of the page that kept the user's address back, and its profile, until the new page exists.
    apart: Option<((bool, Id), BackList)>,
    /// The page that kept the user's address back, until another one shows in the tab's new page.
    pub left_page: Option<url::Url>,
    pub safety: safety::TabSafety,
}

/// A tab as the views draw it.
pub struct Tab {
    pub key: TabKey,
    pub kind: TabKind,
    pub title: String,
    pub host: String,
    pub url: String,
    pub connection: Connection,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub blocked: u32,
    pub playing: bool,
    pub muted: bool,
    /// Its page changed its title since it was last shown.
    pub unread: bool,
    /// Its page, out of sight, asks something.
    pub waiting: bool,
    /// Among the background tabs that use the most memory.
    pub heavy: bool,
    pub sleeping: bool,
    /// A page of Tarn's says why its own could not load.
    pub failed: bool,
    pub icon: Option<Pixels>,
    pub engine: WebEngine,
}

pub struct Space {
    pub name: String,
    /// Of the colour the user picked by name.
    pub hue: Option<f32>,
    /// The user's own colour, in place of the hue.
    pub rgb: Option<u32>,
    pub private: bool,
    /// The tiles, the pinned tabs and the other tabs; filled for the current space only.
    pub tiles: Vec<Tab>,
    pub pinned: Vec<Tab>,
    pub tabs: Vec<Tab>,
}

/// A page's `interaction_state`, where its Back list goes along to the next page.
pub type BackList = Option<Vec<u8>>;

/// The shown tab, and where its window lists it: the layout, whether the sidebar and its downloads
/// show, the size, and how many tabs share its row.
pub type Shown = (TabKey, Layout, (bool, bool), Option<[f32; 2]>, usize);

type DeleteStore = fn(&str, Box<dyn FnOnce(bool)>);

pub struct State {
    pub core: Rc<Core>,
    /// Deletes the vaults of deleted profiles. Does nothing until `launch`, so no test reaches the Keychain.
    purge_vaults: fn(Vec<String>),
    /// Does nothing until `launch` either.
    pub give_vault: crate::passwords::GiveVault,
    /// The pages on screen at the last poll, whose login picker closes as they leave it.
    pub logins_shown: Vec<TabKey>,
    /// The colours every page's login picker was last given.
    pub picker_look: std::cell::Cell<[f32; 18]>,
    /// Deletes a website data store and says whether it is gone.
    delete_store: DeleteStore,
    pub model: Model,
    pub spaces: Vec<Space>,
    pub live: HashMap<TabKey, Live>,
    pub pages: HashMap<TabKey, crate::web::Page>,
    /// Site icons by profile and host, read and decoded as they are first shown.
    pub icons: RefCell<HashMap<crate::menubar::Site, Option<Pixels>>>,
    /// The hosts each profile has an icon of.
    pub icon_hosts: HashMap<(bool, Id), HashSet<String>>,
    pub layout: Layout,
    pub sidebar: bool,
    pub command: Option<TextEdit>,
    pub command_pose: crate::grow::Pose,
    pub picked: usize,
    /// The open menu, drawn by `menus::render` in the window that opened it.
    pub menu: Option<crate::menus::OpenMenu>,
    /// The menu a press outside it closed last, and when: its button's release must not reopen it.
    pub menu_closed: Option<(String, std::time::Instant)>,
    /// While the sidebar's edge is dragged: its width follows the pointer without a spring.
    pub resizing: bool,
    /// The new tab page's own search field.
    pub start: TextEdit,
    /// The toolbar's address while it is being edited.
    pub address: Option<TextEdit>,
    /// Where the address suggestions sit, so a press there doesn't close the field.
    pub suggestions_at: Option<[f32; 4]>,
    /// Whether the new tab page lists what its field would open; a press elsewhere hides it.
    pub start_open: bool,
    /// Find in page, while open.
    pub find: Option<TextEdit>,
    pub find_count: Option<(usize, Option<usize>)>,
    pub dark: Option<bool>,
    pub theme: Theme,
    pub sidebar_width: f32,
    /// The section the Settings window shows, and that window while it is open.
    pub section: Section,
    pub settings_window: Option<WindowHandle>,
    /// Set when something asked for Settings; the next handler with a `Tx` opens the window.
    pub want_settings: bool,
    pub bindings: Bindings,
    /// Bumped on every binding change, so each window installs the new keymap once.
    pub keys_version: u64,
    pub keys_applied: Vec<(String, u64)>,
    /// What the Settings sidebar's search field holds.
    pub settings_query: TextEdit,
    /// Every row of Settings while the search has words, and the one it led to.
    pub settings_found: std::cell::RefCell<Option<Vec<crate::settings::Found>>>,
    pub settings_shown: Option<String>,
    /// The folded parts of Settings that are open.
    pub settings_open: std::collections::HashSet<&'static str>,
    /// The command whose new keys the Settings window is waiting for.
    pub recording: Option<Command>,
    pub window: store::SavedWindow,
    /// The window whose own state is in place now, the others' (`windows`), and the browser window
    /// and the window of any kind used last.
    pub at: String,
    pub parked: HashMap<String, windows::Own>,
    pub front: String,
    pub focused: String,
    windows_opened: u32,
    /// Whether this window is on screen; the first one stays, hidden, once closed.
    pub open: bool,
    /// Where the window stands, until it rested long enough to save.
    frame: Option<(browser_core::windows::Frame, std::time::Instant)>,
    placed: bool,
    /// The stores' change counts this window last read its lists at.
    seen: (u64, u64),
    /// Windows of the last run still to open.
    restore: Vec<store::SavedWindow>,
    /// The window the launch asked for, opened with those.
    launch_window: Option<WindowMode>,
    /// Picks in the menu bar, for the window they are meant for.
    pub asked: Vec<(String, crate::Act)>,
    /// Windows closed while the session may end; they end once it goes on.
    closing: Vec<String>,
    pub menubar: crate::menubar::Shown,
    /// A choice of Chromium that waits for the user's answer.
    pub engine_ask: Option<crate::menus::engine_ask::Ask>,
    /// The command of a key press on its way to the page, which gets it first.
    pub page_first: Option<Command>,
    /// When the user last changed space by hand; schedules wait an hour after it.
    space_switched_at: Option<i64>,
    /// When other apps last sent links, so a flood of them is dropped.
    incoming: Vec<std::time::Instant>,
    /// Addresses of the command line, open already, which the system also hands over as links,
    /// once each.
    pub launched: Vec<(String, std::time::Instant)>,
    /// Whether macOS opens web links here, and when it was last asked.
    pub default_browser: Option<(bool, std::time::Instant)>,
    /// When this window last looked at the spaces' schedules.
    scheduled: Option<std::time::Instant>,
    /// The space or profile Delete is asking about.
    pub draft: Option<browser_core::space_card::SpaceDraft>,
    /// The open card for a space or profile.
    pub editor: Option<spaces::Editor>,
    pub prompt: Option<(Command, Option<TabKey>)>,
    pub pending_command: Option<Command>,
    /// An answer of the search bar, for the clipboard.
    pub pending_copy: Option<String>,
    typed_address: String,
    address_target: Option<url::Url>,
    pub row_actions: Option<crate::row_actions::RowActions>,
    page_keys: keyboard::PageKeys,
    pub prefs: Prefs,
    saved: Option<Saved>,
    pub engine: crate::web::Engine,
    /// A short message under the toolbar, and when it goes.
    pub toast: Option<crate::toast::Toast>,
    pub settings_toast: Option<crate::toast::Toast>,
    /// Settings has its turn, on the state of the browser window used last.
    pub in_settings: bool,
    /// Setup, while it runs.
    pub setup: Option<crate::settings::welcome::Setup>,
    pub intro: Option<crate::settings::welcome::intro::Intro>,
    pub rest: browsing::Rest,
    pub hung: hang::Hung,
    pub library: crate::library::Library,
    pub tools: crate::tools::Tools,
    pub dev: crate::dev::Dev,
    pub themes: crate::themes::Themes,
    pub backdrop: crate::backdrop::Backdrop,
    pub updates: crate::updates::Updates,
    pub outdated: crate::outdated::Outdated,
    pub folder_sync: crate::folder_sync::Sync,
    history: std::cell::RefCell<Option<HistoryCache>>,
    pub page_text: crate::page_text::Search,
    pub history_menu: Option<crate::menus::HistoryRequest>,
    /// A Chromium page's menu the user asked for with a right click.
    pub page_menu: Option<(TabKey, engine::osr::Menu)>,
    /// The tab whose page asked for full screen (a video), which then fills the window.
    pub page_fullscreen: Option<TabKey>,
    pub page_filling: browser_core::fullscreen::PageFullScreen,
    /// What `views::reveal_shown` last scrolled to.
    pub revealed: Option<Shown>,
    pub full_screen: bool,
    rules_warned: bool,
    missing_lists: browser_core::site::MissingLists,
    /// Where the pointer last was over a page, in its own points.
    pub page_pointer: (f32, f32),
    /// Whether pages are asked for their dark appearance.
    pub page_dark: bool,
    /// The appearance its window was last given.
    pub scheme: rune::ColorScheme,
    /// The tab pressed or dragged in the sidebar (`drag::TabDrag`).
    pub drag: Option<crate::drag::TabDrag>,
    /// Where each sidebar list lies in the window, for aiming a drag.
    pub zones: Vec<(crate::drag::Zone, [f32; 4])>,
    /// The tabs shown side by side.
    pub splits: browser_core::split::Splits<TabKey>,
    pub bar: sidebar::Bar,
    /// The space the burner tab was opened from, shown again once it burns.
    pub burner_from: Option<(bool, Id)>,
    /// The recent-tab switcher while its keys are held.
    pub switcher: Option<crate::switcher::Open>,
    /// Find in Tabs, while the command bar lists its matches.
    pub find_tabs: Option<crate::find_tabs::Search>,
    /// A tab opened from Find in Tabs, and what to find in it once its page is there.
    pub find_after: Option<(TabKey, String)>,
    pub mini: Option<windows::mini::Mini>,
    /// Whether the window last drew dark; WebKit pages follow it.
    pub drawn_dark: std::cell::Cell<bool>,
    /// A screen reader or another such program reads the window.
    pub heard: std::cell::Cell<bool>,
    /// When the window was last drawn, for `TARN_FRAME_TRACE`.
    pub drawn_at: std::cell::Cell<Option<std::time::Instant>>,
    /// Whether the sidebar was docked when last drawn, and since when it slides in.
    pub docks: std::cell::Cell<([bool; 2], Option<std::time::Instant>)>,
    /// How much of the window's top right its own buttons take.
    pub buttons: std::cell::Cell<f32>,
    /// Whether the bookmarks bar stands above the page, as last drawn.
    pub marks_bar: std::cell::Cell<bool>,
    /// The size the window was last drawn at; a new window hears of its own only once it moves.
    pub drawn_size: std::cell::Cell<Option<[f32; 2]>>,
    /// The page last drawn under the whole window, and since when it is covered.
    pub page_leaves: std::cell::Cell<Option<(TabKey, Option<std::time::Instant>)>>,
    /// What the window's floating sheets are made of, as last drawn.
    pub sheet_kind: std::cell::Cell<crate::themes::Sheet>,
    /// Whether the window was last drawn in a private space.
    pub drawn_private: std::cell::Cell<bool>,
    /// Filter-list bundles the worker prepared (`filters::start`).
    pub filters: Option<crate::filters::Worker>,
    pub filter_holds: crate::filters::Holds,
    /// When this start began to hold its pages for the filter lists.
    pub held_since: Option<std::time::Instant>,
    pub safety: safety::Safety,
    pub ext: extensions::Extensions,
    pub ext_here: extensions::Here,
    /// The system's blurs between the page and the sheets of glass too thin to hide its letters, by sheet.
    pub blurs: std::cell::RefCell<HashMap<String, rune::NativeView>>,
    pub assistant: assistant::Assistant,
    /// What Settings › AI is being told.
    pub ai: crate::settings::ai::Pane,
    pub agent: crate::agent::Agent,
    /// The data folder a test made for this state, which goes with it.
    #[cfg(test)]
    pub folder: Option<tempfile::TempDir>,
}

/// A profile's history as last read, with the mark of the database's last write it was read at.
type HistoryCache = ((bool, Id), (i64, i64), Vec<store::HistoryEntry>);

pub const SIDEBAR_WIDTH: (f32, f32) = (180.0, 420.0);

/// Closes Chromium once its build is past security support, as Tarn does: from then every
/// Chromium request is refused and tabs open in WebKit.
pub fn check_chromium(core: &Core) {
    use browser_core::staleness::{Staleness, closes_at};
    let unavailable = matches!(core.check_chromium(), Staleness::Unavailable(_));
    let deadline = if unavailable { i64::MIN } else { closes_at(core.chromium_released.get(), core.updates.get()) };
    let judged = core.judged_now();
    engine::chromium::close_in(if unavailable { 0 } else { deadline.saturating_sub(judged) }, deadline);
    let until = core.chromium_continues.get().unwrap_or(i64::MIN);
    engine::chromium::continue_in(until.saturating_sub(judged), until);
}

pub fn now() -> i64 {
    browser_core::now()
}

pub fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_owned()
}

/// Stands for grey where a hue is asked for.
pub const GREY: f32 = 1000.0;

/// The hue of a colour the user picked by name, else one of its own for `name`.
pub fn colour_hue(colour: &str, name: &str) -> f32 {
    match colour {
        "blue" => 255.0,
        "purple" => 300.0,
        "pink" => 350.0,
        "red" => 25.0,
        "orange" => 55.0,
        "yellow" => 90.0,
        "green" => 145.0,
        "teal" | "mint" => 182.0,
        // The other clients' names.
        "graphite" => GREY,
        "vermilion" => 40.0,
        "indigo" => 275.0,
        _ => (name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360) as f32,
    }
}

/// A group's hue: its picked colour's, or one that stays with the group, whatever it is called.
pub fn group_hue(group: &store::Group) -> f32 {
    if !group.color.is_empty() {
        return colour_hue(&group.color, &group.color);
    }
    browser_core::tabs::group_color(group, &browser_core::space_card::PROFILE_COLORS.map(|(name, _)| (name, colour_hue(name, name) as u32))) as f32
}

/// Whether the Mac shows a page in WebKit whatever engine was chosen: a private or burner tab's, a
/// file, an agent's (`crate::agent`) and one at Lockdown.
fn webkit_only(private: bool, url: Option<&url::Url>, agents: bool, level: Option<ShieldLevel>) -> bool {
    private || agents || url.is_some_and(|u| u.scheme() == "file") || level == Some(ShieldLevel::Lockdown)
}

/// A busy page may never tell what it stored; it changes its engine without that then.
const SWITCH_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How long the page a tab leaves stays in sight, without input, so that a quick load does not flash.
const LEAVES_WITHIN: std::time::Duration = std::time::Duration::from_millis(300);

impl State {
    /// Opens the profile store (`TARN_DATA_DIR`, else Tarn's data folder) and shows the space
    /// whose tab was used last.
    /// `kept` says what the move out of the old container left behind.
    pub fn launch(kept: Option<String>) -> State {
        let dir = crate::own::data_dir().unwrap_or_else(|| std::env::temp_dir().join("tarn-desktop"));
        std::fs::create_dir_all(&dir).ok();
        let mut s = Self::open(&dir);
        *s.filter_holds.borrow_mut() = crate::filters::hold_all();
        s.held_since = Some(std::time::Instant::now());
        #[cfg(target_os = "macos")]
        {
            s.themes.macos = Some(engine::macos_version());
        }
        s.warn_of_storage(kept);
        s.part_from_lockdown();
        let left = s.core.take_retired_stores().into_iter().filter(|retired| !s.remove_store(&retired.uuid)).count();
        if left > 0 {
            s.hold_warning(crate::web::DATA_LEFT);
        }
        // The user's own addresses on the command line open in new tabs; Rune hands them, and those
        // another app opened Tarn with, to `incoming::open_url` as well.
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "--settings") {
            s.open_settings(Section::General);
        }
        if !args.iter().any(|a| a == "--snap") {
            s.purge_vaults = crate::native::purge_vaults;
            s.give_vault = crate::passwords::give;
            s.purge_passwords();
            s.load_themes();
            let mode = incoming::window_action(&args);
            let (links, from_app) = browser_core::incoming::launch_links(args);
            if !from_app {
                s.launched = links
                    .iter()
                    .filter(|a| a.starts_with("https://") || a.starts_with("http://"))
                    .filter_map(|a| s.to_url(a))
                    .map(|url| (url, std::time::Instant::now()))
                    .collect();
            }
            for (url, _) in s.launched.clone() {
                s.new_tab(&url);
            }
            if let Some(mode) = mode {
                s.launch_asked(mode);
            }
            s.offer_setup();
        }
        s
    }

    /// Says that the profile's data could not be opened, or else `kept`, until the user dismisses it.
    fn warn_of_storage(&mut self, kept: Option<String>) {
        if let Some(warning) = self.core.storage_warning.clone().or(kept) {
            self.show_toast(warning);
            self.hold_toast();
        }
    }

    /// Says once that Tarn's built-in rules did not load, until the user dismisses it.
    pub fn warn_of_rules(&mut self, failed: bool) {
        if failed && self.toast.is_none() && !std::mem::replace(&mut self.rules_warned, true) {
            self.show_toast("Tarn's built-in protections failed to load: local-network blocking and HTTPS upgrades are off until Tarn restarts.");
            self.hold_toast();
        }
    }

    /// Says once per start that pages go without filter lists, when nothing else asks for a look.
    pub fn warn_of_missing_lists(&mut self) {
        if self.in_settings || self.setup_shown().is_some() || self.toast.is_some() || self.covered_by_page() || self.tab_safety().is_some_and(|t| t.asks()) {
            return;
        }
        let Some(worker) = &self.filters else { return };
        if let Some(text) = self.missing_lists.notice(&self.core.disk, &worker.status) {
            self.warn(text);
        }
    }

    pub fn open(dir: &std::path::Path) -> State {
        let core = Core::open(dir, true);
        engine::startup::mark("store open");
        if !crate::native::WEBKIT {
            core.default_web_engine.set(WebEngine::Chromium);
        } else if !crate::native::CHROMIUM {
            core.default_web_engine.set(WebEngine::WebKit);
        }
        #[cfg(target_os = "macos")]
        engine::prepare_builtin_rules();
        check_chromium(&core);
        crate::web::default_store(&core);
        let mut model = Model::new(browser_core::settings::live_tabs(&core.disk));
        model.reload_spaces(&core);
        let mut saved = core.disk.windows().unwrap_or_default().into_iter();
        let window = saved.next().unwrap_or_default();
        let ix = model.launch_space(&core, &window);
        model.switch_space(&core, ix);
        let bar = sidebar::Bar::load(&core.disk);
        let agent = crate::agent::Agent::new(&core.disk);
        let mut s = State {
            core: Rc::new(core),
            purge_vaults: |_| {},
            give_vault: |_, _, _, _| {},
            logins_shown: Vec::new(),
            picker_look: Default::default(),
            delete_store: |uuid, done| crate::native::DataStore::delete_persistent(uuid, done),
            model,
            spaces: Vec::new(),
            live: HashMap::new(),
            pages: HashMap::new(),
            icons: Default::default(),
            icon_hosts: HashMap::new(),
            layout: Layout::Sidebar,
            sidebar: true,
            command: None,
            command_pose: Default::default(),
            picked: 0,
            menu: None,
            menu_closed: None,
            resizing: false,
            start: TextEdit::new(""),
            address: None,
            suggestions_at: None,
            start_open: true,
            find: None,
            find_count: None,
            dark: None,
            theme: Theme::System,
            sidebar_width: 240.0,
            section: Section::General,
            settings_window: None,
            want_settings: false,
            bindings: Bindings::default(),
            keys_version: 0,
            keys_applied: Vec::new(),
            recording: None,
            settings_query: TextEdit::new(""),
            settings_found: Default::default(),
            settings_shown: None,
            settings_open: Default::default(),
            window,
            at: windows::MAIN.into(),
            parked: HashMap::new(),
            front: windows::MAIN.into(),
            focused: windows::MAIN.into(),
            windows_opened: 0,
            open: true,
            frame: None,
            placed: false,
            seen: (0, 0),
            restore: saved.collect(),
            launch_window: None,
            asked: Vec::new(),
            closing: Vec::new(),
            menubar: Default::default(),
            engine_ask: None,
            page_first: None,
            space_switched_at: None,
            incoming: Vec::new(),
            launched: Vec::new(),
            default_browser: None,
            scheduled: None,
            draft: None,
            editor: None,
            prompt: None,
            pending_command: None,
            pending_copy: None,
            typed_address: String::new(),
            address_target: None,
            row_actions: None,
            page_keys: Default::default(),
            prefs: Prefs::default(),
            saved: None,
            engine: crate::web::Engine::default(),
            toast: None,
            settings_toast: None,
            in_settings: false,
            setup: None,
            intro: None,
            rest: Default::default(),
            hung: Default::default(),
            library: Default::default(),
            tools: Default::default(),
            dev: Default::default(),
            themes: Default::default(),
            backdrop: Default::default(),
            updates: Default::default(),
            outdated: Default::default(),
            folder_sync: Default::default(),
            history: Default::default(),
            page_text: Default::default(),
            history_menu: None,
            page_menu: None,
            page_fullscreen: None,
            page_filling: Default::default(),
            revealed: None,
            full_screen: false,
            rules_warned: false,
            missing_lists: Default::default(),
            page_pointer: (0.0, 0.0),
            page_dark: false,
            scheme: Default::default(),
            filters: None,
            filter_holds: Default::default(),
            held_since: None,
            safety: Default::default(),
            ext: Default::default(),
            ext_here: Default::default(),
            blurs: Default::default(),
            assistant: Default::default(),
            ai: Default::default(),
            agent,
            drag: None,
            zones: Vec::new(),
            splits: Default::default(),
            bar,
            burner_from: None,
            switcher: None,
            find_tabs: None,
            find_after: None,
            mini: None,
            drawn_dark: std::cell::Cell::new(false),
            heard: Default::default(),
            drawn_at: std::cell::Cell::new(None),
            docks: std::cell::Cell::default(),
            buttons: std::cell::Cell::default(),
            marks_bar: std::cell::Cell::default(),
            drawn_size: std::cell::Cell::default(),
            page_leaves: std::cell::Cell::new(None),
            sheet_kind: Default::default(),
            drawn_private: Default::default(),
            #[cfg(test)]
            folder: None,
        };
        s.load_saved();
        if s.prefs.keep_closed && s.prefs.keep_history {
            s.model.load_recent(&s.core.disk);
        }
        if let Some(key) = s.pick_restored() {
            s.select_key(key);
        }
        s.sync();
        if s.on_start_page() {
            s.focus_start();
        }
        s
    }

    fn setting(&self, name: &str) -> Option<String> {
        self.core.disk.setting(&format!("desktop.{name}")).ok().flatten()
    }

    fn load_saved(&mut self) {
        let on = |s: &State, name: &str, default: bool| s.setting(name).map_or(default, |v| v == "on");
        let first = self.setting("layout").is_none();
        let disk = &self.core.disk;
        let d =
            Prefs { suggestions: browser_core::settings::suggestions(disk), reduce_motion: browser_core::prefs::REDUCE_MOTION.on(disk), ..Prefs::default() };
        self.prefs = Prefs {
            sleep_tabs: on(self, "sleep_tabs", d.sleep_tabs),
            suggestions: on(self, "suggestions", d.suggestions),
            reduce_motion: on(self, "reduce_motion", d.reduce_motion),
            keep_history: on(self, "keep_history", d.keep_history),
            keep_closed: on(self, "keep_closed", false),
        };
        let layout = self.setting("layout");
        self.layout = Layout::from_key(layout.as_deref().unwrap_or_else(|| TabPlacement::load(&self.core.disk).key()));
        self.theme = match self.setting("theme").as_deref() {
            Some("light") => Theme::Light,
            Some("dark") => Theme::Dark,
            Some(_) => Theme::System,
            None => crate::themes::first_appearance(&self.core.disk),
        };
        self.sidebar = on(self, "sidebar", browser_core::layout::sidebar_open(&self.core.disk));
        let width = self.setting("sidebar_width").or_else(|| self.core.disk.setting(browser_core::layout::SIDEBAR_WIDTH_SETTING).ok().flatten());
        if let Some(w) = width.and_then(|w| w.parse::<f32>().ok()).filter(|w| w.is_finite()) {
            self.sidebar_width = w.clamp(SIDEBAR_WIDTH.0, SIDEBAR_WIDTH.1);
        }
        for (command, keys) in crate::keys::earlier_choices(&self.core.disk) {
            if self.setting(&format!("keys.{}", crate::keys::spec(command).id)).is_none() {
                self.bindings.set(command, &keys);
            }
        }
        let old = self.setting("keys").as_deref() != Some(crate::keys::DEFAULTS);
        for spec in crate::keys::specs() {
            if let Some(keys) = self.setting(&format!("keys.{}", spec.id)).filter(|k| !old || !crate::keys::retired_default(spec.command, k)) {
                if keys.is_empty() {
                    self.bindings.unbind(spec.command);
                } else {
                    self.bindings.set(spec.command, &keys);
                }
            }
        }
        if self.bindings != Bindings::default() {
            self.keys_version += 1;
        }
        // The earlier shell's choices count once; from the first save on, this shell's own do.
        self.saved = (!first).then(|| self.snapshot());
    }

    fn snapshot(&self) -> Saved {
        Saved {
            prefs: self.prefs,
            layout: self.layout,
            theme: self.theme,
            sidebar: self.sidebar,
            sidebar_width: self.sidebar_width.round() as i32,
            bindings: self.bindings.clone(),
        }
    }

    /// Writes what changed since the last save; called every frame, cheap when nothing did.
    pub fn save_changes(&mut self) {
        self.save_place();
        self.save_frame();
        if self.resizing {
            return;
        }
        let now = self.snapshot();
        if self.saved.as_ref() == Some(&now) {
            return;
        }
        let disk = &self.core.disk;
        let set = |name: &str, v: &str| drop(disk.set_setting(&format!("desktop.{name}"), v));
        let flag = |b: bool| if b { "on" } else { "off" };
        let p = now.prefs;
        set("sleep_tabs", flag(p.sleep_tabs));
        set("suggestions", flag(p.suggestions));
        set("reduce_motion", flag(p.reduce_motion));
        set("keep_history", flag(p.keep_history));
        set("keep_closed", flag(p.keep_closed));
        if !p.keep_history || !p.keep_closed {
            self.model.save_recent(disk, false);
        }
        set("layout", now.layout.key());
        set("theme", now.theme.key());
        set("sidebar", flag(now.sidebar));
        set("sidebar_width", &now.sidebar_width.to_string());
        set("keys", crate::keys::DEFAULTS);
        for (c, keys) in &now.bindings.0 {
            set(&format!("keys.{}", crate::keys::spec(*c).id), keys.as_deref().unwrap_or(""));
        }
        self.saved = Some(now);
    }

    /// Rebuilds the views' spaces and tabs from the core and the live pages.
    pub fn sync(&mut self) {
        self.apply_sites();
        self.rest.heavy.retain(|k| self.model.active != Some(*k));
        let current = self.model.space_ix;
        if let Some(space) = self.model.current_space() {
            let profile = (space.private, space.space.profile_id);
            self.load_icons(profile);
        }
        let mut peeked = None;
        let mut spaces = Vec::with_capacity(self.model.spaces.len());
        for (ix, sr) in self.model.spaces.iter().enumerate() {
            let mut space = Space {
                name: sr.space.name.clone(),
                hue: (!sr.space.color.is_empty()).then(|| colour_hue(&sr.space.color, &sr.space.name)),
                rgb: browser_core::space_card::color_rgb(&sr.space.color, &[]),
                private: sr.private,
                tiles: vec![],
                pinned: vec![],
                tabs: vec![],
            };
            if ix == current {
                let mut tabs: Vec<&store::Tab> = self.model.tabs.iter().collect();
                tabs.sort_by_key(|t| (t.folder_id, t.position));
                for t in tabs {
                    let key = TabKey { private: sr.private, id: t.id };
                    let tab = self.view_tab(key, t, (sr.private, sr.space.profile_id));
                    // The sidebar lists a peek only once the user keeps it.
                    if self.peeks(key) {
                        peeked = Some(tab);
                        continue;
                    }
                    match t.kind {
                        TabKind::Tile => space.tiles.push(tab),
                        TabKind::Pinned => space.pinned.push(tab),
                        TabKind::Ephemeral => space.tabs.push(tab),
                    }
                }
            }
            spaces.push(space);
        }
        self.spaces = spaces;
        // A sign-in is still named in another space.
        let elsewhere = self.auth().and(self.tools.peek.as_ref()).map(|p| p.key).filter(|_| peeked.is_none());
        if let Some((key, t)) = elsewhere.and_then(|k| Some((k, self.core.store(k.private).tab(k.id).ok()?))) {
            peeked = self.profile_of(key).map(|profile| self.view_tab(key, &t, profile));
        }
        if let Some(peek) = &mut self.tools.peek {
            peek.tab = peeked;
        }
        self.sync_lines();
    }

    fn view_tab(&self, key: TabKey, t: &store::Tab, profile: (bool, Id)) -> Tab {
        let live = self.live.get(&key);
        let url = t.url.clone();
        let host = host_of(&url);
        let icon = self.site_icon(profile, &host);
        let engine = match self.pages.get(&key) {
            Some(p) => p.engine(),
            None => self.engine_for(key, &url),
        };
        Tab {
            key,
            kind: t.kind,
            title: browser_core::command::display_title(&t.custom_title, &t.title, &url),
            connection: self.connection(key, &url, profile),
            host,
            url,
            loading: live.is_some_and(|l| l.loading),
            back: live.is_some_and(|l| l.back) || self.page_behind(key).is_some(),
            forward: live.is_some_and(|l| l.forward),
            blocked: live.map_or(0, |l| l.blocked),
            playing: live.is_some_and(|l| l.playing),
            muted: self.pages.get(&key).map_or_else(|| self.site_muted(key) == Some(true), |p| p.is_muted()),
            unread: self.model.unread(key),
            waiting: self.model.active != Some(key) && live.is_some_and(|l| l.safety.kinds().next().is_some()),
            heavy: self.model.active != Some(key) && self.pages.contains_key(&key) && self.rest.heavy.contains(&key),
            sleeping: self.sleeping(key),
            failed: live.is_some_and(|l| l.failed.is_some()),
            icon,
            engine,
        }
    }

    /// What the address field says of a page: nothing while Tarn's own page stands in its place.
    fn connection(&self, key: TabKey, url: &str, profile: (bool, Id)) -> Connection {
        if self.stands_in(key) {
            return Connection::Unknown;
        }
        let committed = self.pages.get(&key).and_then(|p| p.committed_url());
        url::Url::parse(url).map_or(Connection::Unknown, |shown| Connection::of(&shown, committed.as_ref(), |page| self.cert_excepted(profile, page)))
    }

    pub fn host_icon(&self, host: &str) -> Option<Pixels> {
        self.site_icon(self.model.profile()?, host)
    }

    /// The name a site's icon is kept under, with or without "www.".
    pub fn icon_host<'a>(&self, profile: (bool, Id), host: &'a str) -> Option<&'a str> {
        let hosts = self.icon_hosts.get(&profile)?;
        [host.trim_start_matches("www."), host].into_iter().find(|h| hosts.contains(*h))
    }

    fn site_icon(&self, profile: (bool, Id), host: &str) -> Option<Pixels> {
        let host = self.icon_host(profile, host)?;
        let decode = || {
            let png = self.core.store(profile.0).favicon(profile.1, host).ok()??;
            rune::image::png_rgba_bytes(&png).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba))
        };
        self.icons.borrow_mut().entry((profile, host.to_owned())).or_insert_with(decode).clone()
    }

    /// Reads the icons of the profiles again as they are next shown.
    pub fn forget_icons(&mut self, of: impl Fn((bool, Id)) -> bool) {
        self.icons.borrow_mut().retain(|(p, _), _| !of(*p));
        self.icon_hosts.retain(|p, _| !of(*p));
        self.menubar.icons.retain(|(p, _), _| !of(*p));
    }

    /// Reads the icons of the profile's open tabs and names their hosts.
    pub fn read_open_icons(&self, profile: (bool, Id)) -> HashSet<String> {
        let store = self.core.store(profile.0);
        let tabs = store.spaces(profile.1).unwrap_or_default().into_iter().flat_map(|space| store.tabs(space.id).unwrap_or_default());
        let icon_of = |tab: store::Tab| {
            let host = host_of(&tab.url);
            self.site_icon(profile, &host)?;
            self.icon_host(profile, &host).map(str::to_owned)
        };
        tabs.filter_map(icon_of).collect()
    }

    /// After the history was cleared: `open` tabs keep their icons, the other cleared sites' go.
    pub fn keep_icons(&mut self, profile: (bool, Id), open: HashSet<String>) {
        let mut hosts = self.core.store(profile.0).favicon_hosts(profile.1).unwrap_or_default();
        hosts.extend(open);
        self.icons.borrow_mut().retain(|(p, host), _| *p != profile || hosts.contains(host));
        self.icon_hosts.insert(profile, hosts);
        self.menubar.icons.retain(|(p, _), _| *p != profile);
    }

    fn load_icons(&mut self, profile: (bool, Id)) {
        self.icon_hosts.entry(profile).or_insert_with(|| self.core.store(profile.0).favicon_hosts(profile.1).unwrap_or_default());
    }

    pub fn set_icon(&mut self, key: TabKey, host: &str, png: &[u8]) {
        let Some(profile) = self.profile_of(key) else { return };
        if let Some((w, h, rgba)) = rune::image::png_rgba_bytes(png) {
            if self.core.keeps_records(profile.0, profile.1) && self.model.agent_profile.is_none() {
                self.core.store(profile.0).set_favicon(profile.1, host, png).ok();
            }
            self.icon_hosts.entry(profile).or_default().insert(host.to_owned());
            self.icons.borrow_mut().insert((profile, host.to_owned()), Some(Pixels::from_rgba(w, h, rgba)));
            if let Some(kept) = self.menubar.icons.get_mut(&(profile, host.to_owned())) {
                *kept = png.into();
            }
            self.sync();
        }
    }

    pub fn profile_of(&self, key: TabKey) -> Option<(bool, Id)> {
        self.model.profile_of(&self.core, key).map(|id| (key.private, id))
    }

    /// The store of the space the tab is stored in, when it keeps its own.
    pub fn space_store(&self, key: TabKey) -> Option<String> {
        self.model.stored_space(&self.core, key)?.space.data_store_uuid.clone()
    }

    /// Whether the tab's space no longer uses the store `page` was made in.
    fn left_store(&self, key: TabKey, page: &crate::web::Page) -> bool {
        self.model.left_store(&self.core, key, page.store.as_deref())
    }

    /// Makes the pages again whose space uses another store by now and deletes the stores no space
    /// names any more; false, with a warning, where one stays on disk.
    pub fn settle_stores(&mut self) -> bool {
        self.each_window(|s| {
            let moved: Vec<TabKey> = s.pages.iter().filter(|(key, page)| s.left_store(**key, page)).map(|(key, _)| *key).collect();
            for key in &moved {
                s.drop_page(*key);
            }
            if !moved.is_empty() {
                s.sync();
            }
        });
        let mut gone = true;
        for retired in self.core.take_retired_stores() {
            // WebKit holds a download's delegate weakly, so the store outlives its downloads.
            self.core.retired_stores.borrow_mut().extend(retired.open.filter(|(_, downloading)| *downloading).map(|(data, _)| data));
            gone &= self.retire(&retired.uuid);
        }
        if !gone {
            self.hold_warning(crate::web::DATA_LEFT);
        }
        gone
    }

    pub fn can_use_chromium(&self, key: TabKey) -> bool {
        !crate::native::WEBKIT
            || crate::native::CHROMIUM
                && !key.private
                && self.space_store(key).is_none()
                && self.model.agent_profile.is_none()
                && self.profile_of(key).is_some_and(|(private, id)| self.core.level(private, id, None) != Some(ShieldLevel::Lockdown))
    }

    /// The engine a tab gets: its own choice, else the default; never Chromium in a private space
    /// or for a site at Lockdown. Off the Mac there is only one.
    pub fn engine_for(&self, key: TabKey, url: &str) -> WebEngine {
        if !(crate::native::WEBKIT && crate::native::CHROMIUM) {
            if let Some((private, profile)) = self.profile_of(key) {
                self.engine.open_profile(&self.core, private, profile);
            }
            return if crate::native::WEBKIT { WebEngine::WebKit } else { WebEngine::Chromium };
        }
        let Some((private, profile)) = self.profile_of(key).filter(|_| self.space_store(key).is_none()) else { return WebEngine::WebKit };
        let tab = self.model.tab(key).and_then(|t| t.web_engine);
        let url = url::Url::parse(url).ok();
        let stale = matches!(self.core.chromium_staleness.get(), browser_core::staleness::Staleness::Unavailable(_));
        let level = self.core.level(private, profile, url.as_ref());
        if stale || webkit_only(private, url.as_ref(), self.model.agent_profile.is_some(), level) {
            return WebEngine::WebKit;
        }
        self.engine.open_profile(&self.core, private, profile);
        self.core.web_engine(private, profile, tab, url.as_ref()).unwrap_or(WebEngine::WebKit)
    }

    pub fn space(&self) -> usize {
        self.model.space_ix
    }

    pub fn current(&self) -> &Space {
        &self.spaces[self.model.space_ix.min(self.spaces.len().saturating_sub(1))]
    }

    pub fn tab(&self, key: TabKey) -> Option<&Tab> {
        let s = self.spaces.get(self.model.space_ix)?;
        s.tiles.iter().chain(&s.pinned).chain(&s.tabs).chain(self.tools.peek.as_ref().and_then(|p| p.tab.as_ref())).find(|t| t.key == key)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tab(self.model.active?)
    }

    pub fn on_start_page(&self) -> bool {
        self.model.active.is_none()
    }

    pub fn live_mut(&mut self, key: TabKey) -> &mut Live {
        self.live.entry(key).or_default()
    }

    /// Marks the tab's next load as the link of the page `from` names, or as the user's own.
    pub fn set_link(&self, key: TabKey, from: Option<Option<url::Url>>) {
        browser_core::tabs::set_link_opener(&self.core, key, from);
    }

    /// The Shield level of the current space's profile.
    pub fn shield(&self) -> ShieldLevel {
        self.model.profile().and_then(|(private, id)| self.core.store(private).profile(id).ok()).map(|p| p.shield_level).unwrap_or_default()
    }

    /// Sets the profile's level; its open pages reload in views built for it.
    pub fn set_shield(&mut self, level: ShieldLevel) {
        let Some((private, id)) = self.model.profile() else { return };
        if self.model.shield_fixed(private, id) {
            return self.show_toast("An agent's window stays at Strict");
        }
        let was = self.shield();
        if self.core.store(private).set_profile_shield_level(id, level).is_err() {
            return;
        }
        if !private {
            self.core.refresh_levels(id);
        }
        if let Some(rt) = self.core.profiles.borrow_mut().get_mut(&(private, id)) {
            rt.profile.shield_level = level;
        }
        if !private {
            self.save_recent();
        }
        // Into or out of Lockdown the profile gets another website data store: none on disk in it.
        if !private && was != level && was.max(level) == ShieldLevel::Lockdown {
            return self.cross_lockdown(id, level);
        }
        crate::web::resync_profile(&self.core, (private, id));
        self.drop_pages_of((private, id));
    }

    /// Sets the level the user picked; Lockdown, which deletes the profile's cookies and site data,
    /// asks first.
    pub fn choose_shield(&mut self, level: ShieldLevel) {
        use browser_core::profiles::{lockdown_question, lockdown_wipe, shield_wipes_data};
        let private = self.model.private();
        if !shield_wipes_data(level, private, self.shield()) {
            return self.set_shield(level);
        }
        let target = self.model.profile();
        let name = target.and_then(|(_, id)| self.core.disk.profile(id).ok()).map(|p| browser_core::text::bounded_title(&p.name)).unwrap_or_default();
        let wipe = target.map(|(_, id)| lockdown_wipe(&self.core.disk, id)).unwrap_or_default();
        self.ask_level(format!("{} {wipe}", lockdown_question(&name)), "Use Lockdown", move |s: &mut State, _| {
            if s.model.profile() == target {
                s.set_shield(level);
            }
        });
    }

    /// Whether a download of the profile still needs the stores its runtime holds.
    pub(crate) fn saves_in_store(&self, id: Id) -> bool {
        self.library.transfers.iter().any(|t| t.profile == (false, id) && t.chromium != crate::native::WEBKIT)
    }

    fn cross_lockdown(&mut self, id: Id, level: ShieldLevel) {
        let core = self.core.clone();
        self.part_from_lockdown();
        if level == ShieldLevel::Lockdown {
            // Closes the pages of its extensions, which still run on the store.
            self.follow_policies();
        }
        self.let_store_go(id, false);
        if level == ShieldLevel::Lockdown
            && let Some(data) = crate::web::chromium_data(&core, id)
        {
            self.fail_transfers((false, id), false);
            if !crate::web::forget_chromium(&core, &data) {
                self.hold_warning(crate::web::DATA_LEFT);
            }
            // Leaving Lockdown in the same run, the profile and its spaces start on stores Chromium can open.
            if !crate::native::WEBKIT {
                data.renew(&core);
                core.renew_space_stores(id);
                self.each_window(|s| s.model.reload_spaces(&s.core));
                self.settle_stores();
            }
        }
        self.engine.open_profile(&core, false, id);
        crate::web::resync_profile(&core, (false, id));
        self.sync();
    }

    /// Puts a profile's pages to sleep in every window; the ones on screen are made again.
    pub fn drop_pages_of(&mut self, profile: (bool, Id)) {
        self.drop_handovers(profile);
        self.each_window(|s| {
            let keys: Vec<TabKey> = s.pages.keys().copied().filter(|k| s.profile_of(*k) == Some(profile)).collect();
            for k in keys {
                // Its address gave a download and no page: loaded again, it would start another.
                let gave = !crate::native::WEBKIT && !profile.0 && s.live.get(&k).is_some_and(|l| !l.loading && !l.committed);
                let gave = gave && s.pages[&k].osr().is_some_and(|v| v.gave_download());
                s.drop_page(k);
                if gave {
                    s.live_mut(k).failed = Some("This address is a download, not a page.".into());
                }
            }
            s.sync();
        });
    }

    /// ⌘T: the new tab page, whose own field takes the typing, or the command bar over the page when
    /// the user chose that.
    pub fn new_tab_key(&mut self) {
        if self.setup_shown().is_some() {
            self.open_command();
        } else if self.on_start_page() || self.new_tab_shows_start() {
            self.close_overlays();
            self.model.active = None;
            self.sync();
            self.focus_start();
        } else {
            self.open_command();
        }
    }

    pub fn focus_start(&mut self) {
        self.close_shelf();
        self.tools.deck = None;
        self.forget_completion();
        self.start = TextEdit::new("");
        self.start.focused = true;
        self.start_open = true;
        self.picked = 0;
        self.command = None;
    }

    /// ⌘L or a click on the address: edit it in place, all of it selected. On the new tab page,
    /// its own field takes the typing instead.
    pub fn edit_address(&mut self) {
        if self.setup_shown().is_some() && self.library.shelf.is_none() {
            return self.open_command();
        }
        if self.on_start_page() {
            return self.focus_start();
        }
        // Over a shelf of the library no site's address stands, so the field starts empty there.
        let url = self.active_tab().filter(|_| self.library.shelf.is_none()).map(|t| t.url.clone()).unwrap_or_default();
        let mut edit = TextEdit::new(url.clone());
        // The caret goes first, so a narrow field shows the site and not the address's end.
        edit.set_selection(url.len(), 0);
        edit.focused = true;
        self.forget_completion();
        self.address = Some(edit);
        self.picked = usize::MAX;
        self.command = None;
    }

    pub fn complete_address(&mut self) {
        self.complete(|s| s.address.as_mut());
        self.picked = usize::MAX;
    }

    /// As `complete_address`, in a field whose first row Return takes: the command bar's or the new
    /// tab page's.
    pub fn complete_search(&mut self, field: fn(&mut State) -> Option<&mut TextEdit>) {
        let asked = self.command.is_some() && (self.prompt.is_some() || self.find_tabs.is_some());
        let named = field(self).map(|e| e.text.trim().to_owned()).is_some_and(|text| self.names_command(&text));
        if asked || named {
            self.forget_completion();
        } else {
            self.complete(field);
        }
        self.picked = field(self).map(|e| e.text.clone()).map_or(0, |text| self.first_pick(&text));
    }

    fn forget_completion(&mut self) {
        self.typed_address.clear();
        (self.address_target, self.row_actions) = (None, None);
    }

    fn complete(&mut self, field: fn(&mut State) -> Option<&mut TextEdit>) {
        (self.address_target, self.row_actions) = (None, None);
        let Some((text, at_end)) = field(self).map(|e| (e.text.clone(), e.focus == e.text.len() && e.anchor == e.focus)) else { return };
        let typed = std::mem::replace(&mut self.typed_address, text.clone());
        if !self.prefs.suggestions || !at_end {
            return;
        }
        let completion = browser_core::suggest::edit(&typed, &text, &self.model.tabs, &self.history(), 0, now()).1;
        if let Some(completion) = completion
            && let Some(edit) = field(self)
        {
            let at = edit.text.len();
            edit.text.push_str(&completion.suffix);
            edit.set_selection(at, edit.text.len());
            self.address_target = Some(completion.url);
        }
    }

    pub fn submit_address(&mut self) {
        let row = self.address.as_ref().and_then(|e| self.shown_actions(&e.text)).and_then(|a| a.rows.get(self.picked)).cloned();
        if row.is_some_and(|row| self.act_in_place(&row)) {
            return;
        }
        let Some(q) = self.address.take().map(|e| e.text.clone()) else { return };
        if q.trim().is_empty() {
            return;
        }
        self.close_shelf();
        if self.active_tab().is_some_and(|t| t.url == q) {
            return;
        }
        if let Some(target) = self.address_target.take().filter(|_| self.picked == usize::MAX) {
            return self.navigate(target.as_str());
        }
        let pick = self.results(&q).get(self.picked).cloned().unwrap_or(Pick::Go(q));
        self.pick_address(pick);
    }

    /// Does what a row under the address field stands for, a page opening in the current tab.
    pub fn pick_address(&mut self, pick: Pick) {
        if self.act_in_place(&pick) {
            return;
        }
        self.address = None;
        self.address_target = None;
        self.close_shelf();
        match self.plain_pick(pick) {
            Pick::Go(q) => self.go(&q),
            Pick::Visit(url, _) => self.navigate(&url),
            pick => self.run(pick),
        }
    }

    /// Opens what `q` names in the current tab.
    pub fn go(&mut self, q: &str) {
        // Text of several lines pastes as one, as in the address field.
        let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
        if q.is_empty() {
        } else if let Some(url) = self.to_url(&q) {
            self.navigate(&url);
        } else {
            self.go_external(&q);
        }
    }

    /// What typing `q` opens: an address as given (https when no scheme), a bang's site, anything
    /// else a search with the profile's engine.
    pub fn to_url(&self, q: &str) -> Option<String> {
        use browser_core::command::Input;
        match self.classify(q)? {
            Input::Navigate(u) | Input::Search(u) => Some(u.to_string()),
            _ => None,
        }
    }

    pub fn classify(&self, q: &str) -> Option<browser_core::command::Input> {
        use browser_core::command::{ENGINES, classify_input};
        classify_input(q, &ENGINES[self.search_engine()], browser_core::settings::search_shortcuts(&self.core.disk), self.model.private())
    }

    /// Asks before a typed address of another app's scheme (`mailto:`) leaves Tarn.
    fn go_external(&mut self, q: &str) {
        use browser_core::command::Input;
        match self.classify(q) {
            Some(Input::External(url)) => self.offer_external(url),
            Some(Input::Rejected) => self.haptic(Haptic::Rejected),
            _ => {}
        }
    }

    pub fn search_engine(&self) -> usize {
        self.model.profile().map_or(0, |profile| self.search_engine_of(profile))
    }

    fn search_engine_of(&self, (private, id): (bool, Id)) -> usize {
        use browser_core::command::{ENGINES, engine_key};
        let name = self.core.store(private).setting(&engine_key(private, id)).ok().flatten();
        name.and_then(|n| ENGINES.iter().position(|e| e.name == n)).unwrap_or(0)
    }

    pub fn set_search_engine(&mut self, ix: usize) {
        use browser_core::command::{ENGINES, engine_key};
        let Some((private, id)) = self.model.profile() else { return };
        if let Some(e) = ENGINES.get(ix) {
            self.core.store(private).set_setting(&engine_key(private, id), e.name).ok();
        }
        self.each_window(|s| s.sync_page_menus());
    }

    /// The engine of the profile `key`'s page is in, which its menu searches selected text with;
    /// none where the menu offers no search.
    fn page_search(&self, key: TabKey) -> Option<&'static browser_core::command::Engine> {
        self.profile_of(key)
            .filter(|_| self.model.searches_selection(&self.core, key))
            .map(|profile| &browser_core::command::ENGINES[self.search_engine_of(profile)])
    }

    pub fn search_label(&self, key: TabKey) -> Option<String> {
        self.page_search(key).map(browser_core::command::search_label)
    }

    /// Searches for text the user selected in `key`'s page, in a new tab of its space.
    pub fn search_selection(&mut self, key: TabKey, text: &str) {
        let url = self.page_search(key).and_then(|engine| browser_core::command::selection_search(engine, text));
        if let Some(url) = url.map(|u| self.clean(u.as_str())) {
            self.open_beside(key, &url, None, false);
        }
    }

    pub fn default_engine(&self) -> WebEngine {
        self.core.default_web_engine.get()
    }

    pub fn set_default_engine(&mut self, engine: WebEngine) {
        use crate::menus::engine_ask::Ask;
        if cfg!(target_os = "macos") && engine == WebEngine::Chromium {
            // Chromium's security fixes reach users only through automatic updates.
            if self.chromium_closed() {
                return self.hold_warning(self.core.chromium_staleness.get().message());
            }
            if !self.agrees_to_google(Ask::Default) {
                return;
            }
            self.engine_ask = Some(Ask::Reload);
        }
        self.core.default_web_engine.set(engine);
        self.core.disk.set_setting(browser_core::site::DEFAULT_WEB_ENGINE, engine.as_str()).ok();
        self.sync();
    }

    /// Reopens the tab in the other engine, keeping its address.
    pub fn switch_engine(&mut self, key: TabKey) {
        let Some(t) = self.tab(key) else { return };
        if !cfg!(target_os = "macos") {
            return;
        }
        let other = if t.engine == WebEngine::Chromium { WebEngine::WebKit } else { WebEngine::Chromium };
        let locked = self.locked_down(key, &t.url);
        if other == WebEngine::Chromium && (!self.can_use_chromium(key) || !self.agrees_to_google(crate::menus::engine_ask::Ask::Tab(key))) {
            return;
        }
        browser_core::tabs::set_web_engine(&self.core, key, Some(other)).ok();
        self.model.reload_space(&self.core);
        if !locked && self.pages.get(&key).is_some_and(|page| page.ask_storage(&self.engine, key)) {
            self.live_mut(key).switching = Some(std::time::Instant::now() + SWITCH_WAIT);
        } else {
            self.drop_page(key);
        }
        self.sync();
    }

    /// Reopens the tab in the engine chosen for it, with what its page there stored for the site.
    pub fn finish_switch(&mut self, key: TabKey, storage: Option<engine::handover::Storage>) {
        if self.live.get_mut(&key).is_none_or(|l| l.switching.take().is_none()) {
            return;
        }
        self.drop_page(key);
        self.live_mut(key).handover = self.profile_of(key).zip(storage);
        self.sync();
    }

    /// `leave_page_for`, once a page in sight is covered.
    pub fn cover_page_for(&mut self, key: TabKey, url: url::Url) {
        if self.page_covered(key) || !self.on_screen().contains(&key) {
            return self.leave_page_for(key, &url);
        }
        self.live_mut(key).goes = Some((url, std::time::Instant::now()));
    }

    /// Loads `url`, which the user waits for and the tab's page keeps back, in a new view that keeps the Back list.
    pub fn leave_page_for(&mut self, key: TabKey, url: &url::Url) {
        let Some(page) = self.pages.get(&key).filter(|p| p.webkit().is_some_and(|v| v.kept_back(url))) else { return };
        let keeps = |url: &url::Url| self.model.level_for(&self.core, key, url.as_str()).policy().save_interaction_state;
        let crosses = !keeps(url) || !page.committed_url().is_some_and(|u| keeps(&u));
        let history = page.interaction_state().filter(|_| !crosses && !page.cleared.get());
        let left = page.committed_url().filter(|u| matches!(u.scheme(), "http" | "https") && u != url);
        self.drop_page(key);
        let apart = self.profile_of(key).zip(Some(history));
        let live = self.live_mut(key);
        (live.apart, live.left_page) = (apart, left);
        if self.opened_anyway(key, url) { self.load_past(key, url) } else { self.load_in(key, url.as_str()) }
    }

    #[cfg(test)]
    pub fn set_apart(&mut self, key: TabKey, profile: (bool, Id), history: BackList) {
        self.live_mut(key).apart = Some((profile, history));
    }

    pub fn take_apart(&mut self, key: TabKey) -> Option<BackList> {
        let profile = self.profile_of(key)?;
        self.live.get_mut(&key)?.apart.take().filter(|(from, _)| *from == profile).map(|(_, history)| history)
    }

    /// The storage for the tab's new page, unless the tab went to another profile since.
    pub fn take_handover(&mut self, key: TabKey) -> Option<engine::handover::Storage> {
        let profile = self.profile_of(key)?;
        self.live.get_mut(&key)?.handover.take().filter(|(from, _)| *from == profile).map(|(_, storage)| storage)
    }

    /// Lets go of storage on its way to the other engine once the profile's site data is deleted.
    pub fn drop_handovers(&mut self, profile: (bool, Id)) {
        self.each_window(|s| {
            let asked: Vec<TabKey> = s.live.iter().filter(|(k, l)| l.switching.is_some() && s.profile_of(**k) == Some(profile)).map(|(k, _)| *k).collect();
            asked.into_iter().for_each(|key| s.finish_switch(key, None));
            s.live.values_mut().for_each(|l| {
                l.handover.take_if(|(from, _)| *from == profile);
                l.apart.take_if(|(from, _)| *from == profile);
            });
            let left: Vec<TabKey> = s.live.iter().filter(|(k, l)| l.left_page.is_some() && s.profile_of(**k) == Some(profile)).map(|(k, _)| *k).collect();
            left.into_iter().for_each(|key| s.live_mut(key).left_page = None);
        });
    }

    /// Loads `url` in the current tab, or a new one on the new tab page.
    pub fn navigate(&mut self, url: &str) {
        let Some(key) = self.model.active else { return self.new_tab(url) };
        let url = &self.clean(url);
        self.load_in(key, url);
        self.live_mut(key).typed = Some(url.to_owned());
    }

    pub fn load_in(&mut self, key: TabKey, url: &str) {
        self.load_from(key, url, None, None);
    }

    /// Loads `url` again after the user went past a warning about it: that says nothing about where
    /// it leads, so a page's link stays that page's.
    pub fn load_past(&mut self, key: TabKey, url: &url::Url) {
        let (from, anyway) = (self.failed_link(key, url), self.word(key, url));
        self.load_from(key, url.as_str(), from, anyway);
    }

    /// Loads an address the user opened with Open Anyway. The tab stays a link's until the page
    /// shows, so once the user's word is forgotten the address is asked about again.
    pub fn load_anyway(&mut self, key: TabKey, url: &url::Url) {
        let from = self.failed_link(key, url).unwrap_or_default();
        self.load_from(key, url.as_str(), Some(from), Some(OpenedAnyway::new(url.clone())));
    }

    pub fn opened_anyway(&self, key: TabKey, url: &url::Url) -> bool {
        self.word(key, url).is_some()
    }

    /// What lets a link that is `url` into the local network: the user's Open Anyway, or the setting
    /// for localhost links from other apps.
    pub fn word(&self, key: TabKey, url: &url::Url) -> Option<OpenedAnyway> {
        let anyway = self.live.get(&key).and_then(|l| l.safety.anyway.clone());
        anyway.or_else(|| browser_core::tabs::app_link(&self.core, key).then(OpenedAnyway::this_computer)).filter(|word| word.covers(url))
    }

    fn load_from(&mut self, key: TabKey, url: &str, from: Option<Option<url::Url>>, word: Option<OpenedAnyway>) {
        crate::web::settle_load(self, key);
        self.load_starts(key);
        let left = self.page_usable(key).then(std::time::Instant::now);
        let live = self.live_mut(key);
        live.left = left.or(live.left);
        live.expected = true;
        live.failed = None;
        live.safety.new_load();
        live.safety.anyway.clone_from(&word);
        if word == Some(OpenedAnyway::this_computer()) {
            browser_core::tabs::set_app_link(&self.core, key);
        } else {
            self.set_link(key, from.clone());
        }
        let db = self.core.store(key.private);
        db.update_tab_page(key.id, url, "").ok();
        db.set_interaction_state(key.id, None).ok();
        if let Some(t) = self.model.tab_mut(key) {
            t.url = url.to_owned();
            t.title.clear();
        }
        let engine = self.engine_for(key, url);
        match self.pages.get(&key) {
            // A Chromium page shows only the file it was made for.
            Some(p) if p.engine() == engine && !(engine == WebEngine::Chromium && url.starts_with("file:")) && self.refused(key, url).is_none() => {
                match (word, from, url::Url::parse(url)) {
                    (Some(word), _, Ok(url)) => p.load_anyway(&url, &word),
                    (_, Some(from), Ok(url)) => p.load_link(&url, from.as_ref()),
                    _ => p.load(url),
                }
                self.live_mut(key).loading = true;
            }
            Some(_) => self.drop_page(key),
            None => {}
        }
        self.sync();
    }

    /// Why a tab does not load `url`; `None` when it does.
    pub fn refused(&self, key: TabKey, url: &str) -> Option<String> {
        url::Url::parse(url).ok().and_then(|u| engine::nav_policy::tab_refused(&u, self.opened_file(key, &u)))
    }

    /// Why the shown tab's page is not there, where a page of Tarn's says so on the user's backdrop.
    pub fn shows_load_error(&self) -> bool {
        let Some(tab) = self.active_tab() else { return false };
        tab.failed || self.says_refused()
    }

    /// Whether the shown tab says that its address is of a kind Tarn does not open.
    pub fn says_refused(&self) -> bool {
        self.model.active.is_some_and(|key| self.turned_away(key).is_some())
    }

    /// Why the tab has no page at all, where its address is of a kind Tarn does not open.
    pub fn turned_away(&self, key: TabKey) -> Option<String> {
        let empty = !self.stands_in(key) && self.pages.get(&key).is_none_or(|page| page.committed_url().is_none());
        self.refused(key, &self.model.tab(key).filter(|_| empty)?.url)
    }

    /// Try Again on the page that says why a load failed.
    pub fn retry(&mut self, key: TabKey) {
        self.live_mut(key).failed = None;
        self.drop_page(key);
        self.sync();
    }

    /// Loads the page in front again once the computer is back online.
    pub fn poll_offline(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(key) = self.model.active else { return false };
        let Some(error) = self.live.get_mut(&key).and_then(|l| l.failed.as_mut()).filter(|e| e.problem == Problem::Offline) else { return false };
        if error.comes_back(platform::network::online()) {
            self.retry(key);
            tx.animated();
            return true;
        }
        tx.wake_after_key(crate::Wake::Offline.key(), std::time::Duration::from_secs(2));
        false
    }

    /// Reloads the shown page, or makes it again where it could not open.
    pub fn reload_page(&mut self) {
        self.haptic(Haptic::Refresh);
        if let Some(key) = self.model.active {
            self.reload_tab(key);
        }
    }

    /// A link whose page has not been shown is loaded as that link again, and so is an address of the
    /// user's own in place of the page it is to replace.
    pub fn reload_tab(&mut self, key: TabKey) {
        self.reload_with(key, crate::web::Page::reload);
    }

    pub fn reload_with(&mut self, key: TabKey, reload: fn(&crate::web::Page)) {
        crate::web::settle_load(self, key);
        let url = self.model.tab(key).and_then(|t| url::Url::parse(&t.url).ok()).filter(|u| matches!(u.scheme(), "http" | "https"));
        let link = url.zip(browser_core::tabs::link_opener(&self.core, key));
        if self.pages.contains_key(&key) && link.is_some() {
            self.live_mut(key).loading = true;
        }
        match (self.pages.get(&key), link) {
            (Some(page), Some((url, from))) => match self.word(key, &url) {
                Some(word) => page.load_anyway(&url, &word),
                None => page.load_link(&url, from.as_ref()),
            },
            (Some(page), None) => match self.model.tab(key).and_then(|t| browser_core::page_history::awaited(page.committed_url().as_ref(), &t.url)) {
                Some(url) => self.load_in(key, url.as_str()),
                None => reload(page),
            },
            (None, _) => self.live_mut(key).failed = None,
        }
    }

    pub fn with_page(&self, f: impl FnOnce(&crate::web::Page)) {
        if let Some(p) = self.model.active.and_then(|k| self.pages.get(&k)) {
            f(p);
        }
    }

    /// Whether the page's full screen is a window of WebKit's own, which hides this one.
    pub fn owns_full_screen(&self, key: TabKey) -> bool {
        !crate::native::DRAWN && self.pages.get(&key).is_some_and(|p| p.engine() == WebEngine::WebKit)
    }

    /// Whether the page may have the screen to itself: its tab is the active one and nothing it
    /// would hide waits to be seen, an agent's bar (S22) included.
    fn may_have_screen(&self, key: TabKey) -> bool {
        let hides = self.ext.ask.is_some() || self.owns_full_screen(key) && (self.top_overlay().is_some() || self.agent_banner().is_some());
        self.model.active == Some(key) && !hides && !self.tab_safety().is_some_and(|t| t.interrupts())
    }

    /// Whether a page has the screen to itself, so that none of this window's messages shows.
    pub fn covered_by_page(&self) -> bool {
        crate::views::alone(self) || self.page_fullscreen.is_some_and(|key| self.owns_full_screen(key))
    }

    /// A page went full screen, which only one that may keeps, or left it.
    pub fn page_full_screen(&mut self, key: TabKey, on: bool) {
        if !on {
            self.page_fullscreen.take_if(|k| *k == key);
            self.came_forward();
        } else if self.page_usable(key) && self.may_have_screen(key) {
            self.page_fullscreen = Some(key);
        } else if let Some(page) = self.pages.get(&key) {
            page.exit_fullscreen();
        }
        if !self.owns_full_screen(key) && self.may_have_screen(key) {
            self.want_page_keys();
        }
    }

    /// Puts the window in full screen as a page's own (a video) starts, and back as it ends.
    /// A window that was in full screen before stays there.
    pub fn follow_page_fullscreen(&mut self) -> Option<bool> {
        if let Some(key) = self.page_fullscreen.filter(|k| !self.may_have_screen(*k)) {
            self.page_fullscreen = None;
            self.came_forward();
            if let Some(page) = self.pages.get(&key) {
                page.exit_fullscreen();
            }
        }
        if let Some(key) = self.page_fullscreen {
            self.page_filling.enter(false, self.full_screen || self.owns_full_screen(key)).filter(|entered| *entered)
        } else {
            self.page_filling.leave().filter(|entered| *entered).map(|_| false)
        }
    }

    /// Out of a page's full screen the toolbar and the origin come back first.
    pub fn toggle_full_screen(&mut self, tx: &mut rune::Tx) {
        if self.page_fullscreen.is_some() && self.page_fullscreen == self.model.active {
            self.with_page(|p| p.exit_fullscreen());
            self.page_fullscreen = None;
        } else {
            tx.toggle_full_screen();
        }
    }

    pub fn open_command(&mut self) {
        self.find_tabs = None;
        self.bar.into_group = None;
        self.prompt = None;
        self.draft = None;
        self.address = None;
        self.forget_completion();
        let mut edit = TextEdit::new("");
        edit.focused = true;
        self.command = Some(edit);
        self.picked = 0;
    }

    pub fn ask(&mut self, command: Command, key: Option<TabKey>, value: String) {
        self.open_command();
        self.prompt = Some((command, key));
        let mut edit = TextEdit::new(value);
        edit.set_selection(0, edit.text.len());
        edit.focused = true;
        self.command = Some(edit);
    }

    pub fn submit_prompt(&mut self, value: &str) {
        let prompt = self.prompt;
        match prompt {
            Some((Command::LiveFolder, _)) => {
                if !self.make_live(value) {
                    return self.warn(browser_core::live_folder::REFUSED);
                }
            }
            Some((c, _)) if !self.save_space(c, value) => return self.show_toast("Check the name and try again"),
            _ => {}
        }
        self.draft = None;
        self.prompt = None;
        self.command = None;
    }

    fn shows(&self, overlay: Overlay) -> bool {
        match overlay {
            Overlay::Menu => self.menu.is_some(),
            Overlay::Space => self.editor.is_some(),
            Overlay::SiteCard => self.safety.site_card,
            Overlay::ExtensionServers => self.ext.ask.is_some(),
            Overlay::QuickLink => self.library.editing.as_ref().is_some_and(|e| e.kind == crate::library::editor::Kind::Link) && self.on_start_page(),
            Overlay::Address => self.address.is_some(),
            Overlay::Command => self.command.is_some(),
            Overlay::Switcher => self.switcher.is_some(),
            Overlay::Style => self.bar.style.is_some(),
            Overlay::Find => self.find.is_some(),
        }
    }

    /// Closes the command bar with nothing chosen: the new tab page's field takes the typing again.
    pub fn leave_command(&mut self) {
        self.command = None;
        self.give_keys_back();
    }

    pub fn close_overlay(&mut self, overlay: Overlay) {
        match overlay {
            Overlay::Menu => self.menu = None,
            Overlay::Space => self.editor = None,
            Overlay::SiteCard => self.close_site_card(),
            Overlay::ExtensionServers => self.answer_servers(false),
            Overlay::QuickLink => self.library.editing = None,
            Overlay::Address => self.address = None,
            Overlay::Command => self.command = None,
            Overlay::Switcher => self.switcher = None,
            Overlay::Style => self.bar.style = None,
            Overlay::Find => {
                self.find = None;
                self.find_count = None;
                self.with_page(|p| p.clear_find());
            }
        }
    }

    /// What Esc closes first.
    pub fn top_overlay(&self) -> Option<Overlay> {
        Overlay::ALL.into_iter().find(|o| self.shows(*o))
    }

    /// Makes room for something else that is about to open; what waits for an answer stays.
    pub fn close_overlays(&mut self) {
        for overlay in [Overlay::Menu, Overlay::Space, Overlay::Address, Overlay::Command, Overlay::Find] {
            if self.shows(overlay) {
                self.close_overlay(overlay);
            }
        }
    }

    pub fn open_settings(&mut self, section: Section) {
        self.section = section;
        self.want_settings = true;
        self.command = None;
    }

    /// Follows a drag of the sidebar's edge from `start` by `dx`, within its limits.
    pub fn resize_sidebar(&mut self, start: f32, dx: f32) {
        self.sidebar_width = (start + dx).clamp(SIDEBAR_WIDTH.0, SIDEBAR_WIDTH.1);
    }

    /// Shows `key`: its page wakes, the least recently used page past the limit sleeps.
    pub fn select_key(&mut self, key: TabKey) {
        self.close_shelf();
        self.tools.deck = None;
        if self.peeks(key) {
            return self.keep_peek(false);
        }
        self.leave_peek();
        self.stop_picking();
        self.address = None;
        if self.model.tab(key).is_none() {
            return;
        }
        let _span = (self.model.active != Some(key)).then(|| engine::startup::span(engine::startup::TAB_SWITCH)).flatten();
        if self.find.take().is_some() {
            self.with_page(|p| p.clear_find());
            self.find_count = None;
        }
        self.start.focused = false;
        self.forget_setup_resume();
        self.model.active = Some(key);
        self.model.seen();
        browser_core::live_folder::opened(&mut self.model, &self.core, key);
        let shown = self.on_screen();
        self.rest.forget(key);
        let evicted = self.model.lifecycle.activate_with_sparing(&shown, key, |k| self.rest.typed.contains(&k));
        if self.prefs.sleep_tabs {
            self.let_sleep(evicted.into_iter().filter(|k| !shown.contains(k)));
        }
        self.model.touch(&self.core, key, now());
        self.want_page_keys();
        self.sync();
    }

    /// The `n`th visible tab, counted from 1; 9 is the last.
    pub fn select_slot(&mut self, n: usize) {
        if let Some(key) = self.model.slot(n) {
            self.select_key(key);
        }
    }

    /// Whether a card of Tarn's stands in place of the tab's page.
    pub fn stands_in(&self, key: TabKey) -> bool {
        self.live.get(&key).is_some_and(|l| l.failed.is_some() || l.safety.stopped.is_some())
    }

    /// Whether the user may see and use what the tab's page shows: no card stands in its place, and
    /// it is of the site the address names, which a load just begun has yet to reach.
    pub fn page_usable(&self, key: TabKey) -> bool {
        let (Some(page), Some(t)) = (self.pages.get(&key), self.model.tab(key)) else { return false };
        !self.stands_in(key) && browser_core::page_history::in_place(page.committed_url().as_ref(), &t.url)
    }

    /// Whether the page colour covers the tab's page: it has none yet, or shows one it is leaving.
    pub fn page_covered(&self, key: TabKey) -> bool {
        let live = self.live.get(&key);
        self.awaits_page(key) || live.is_some_and(|l| l.goes.is_some()) || !self.page_usable(key) && live.is_none_or(|l| l.left.is_none())
    }

    /// Covers the pages in sight that their tabs have been leaving for `LEAVES_WITHIN`. True when a
    /// redraw is due.
    pub fn poll_left(&mut self, tx: &mut rune::Tx) -> bool {
        let mut changed = false;
        let going: Vec<_> = self.live.iter().filter_map(|(key, l)| l.goes.clone().map(|goes| (*key, goes))).collect();
        for (key, (url, at)) in going {
            match crate::views::COVERED.checked_sub(at.elapsed()).filter(|_| self.on_screen().contains(&key)) {
                Some(rest) => tx.wake_after(rest),
                None => {
                    self.live_mut(key).goes = None;
                    self.leave_page_for(key, &url);
                    changed = true;
                }
            }
        }
        for key in self.on_screen() {
            if self.page_usable(key) {
                continue;
            }
            let Some(live) = self.live.get_mut(&key) else { continue };
            let Some(at) = live.left else { continue };
            match LEAVES_WITHIN.checked_sub(at.elapsed()) {
                Some(rest) => tx.wake_after(rest),
                None => (live.left, changed) = (None, true),
            }
        }
        changed
    }

    /// Whether the tab's page waits for the filter lists, and has for long enough to say so.
    pub fn waits_for_shield(&self, key: TabKey) -> bool {
        let held = match self.pages.get(&key).map(|p| p.engine()) {
            Some(WebEngine::WebKit) => engine::filter_lists_held(),
            _ => engine::filter_matcher_held(),
        };
        held && self.held_since.is_some_and(|at| at.elapsed() >= browser_core::site::SHIELD_WAIT)
            && !self.stands_in(key)
            && self.live.get(&key).is_none_or(|l| !l.committed)
    }

    /// Whether the tab's page has nothing to show: it is still on its way, or failed.
    pub fn awaits_page(&self, key: TabKey) -> bool {
        self.live.get(&key).is_some_and(|l| l.failed.is_some() || l.loading && !l.committed)
    }

    pub fn drop_page(&mut self, key: TabKey) {
        self.pages.remove(&key);
        self.rest.forget(key);
        self.forget_media(key);
        self.page_menu.take_if(|(k, _)| *k == key);
        self.page_fullscreen.take_if(|k| *k == key);
        if let Some(l) = self.live.get_mut(&key) {
            (l.loading, l.committed) = (false, false);
            (l.applied_url, l.goes) = (None, None);
            (l.switching, l.handover, l.apart, l.left_page) = (None, None, None, None);
            l.media = Default::default();
            l.safety.page_gone();
        }
    }

    /// Brings the private space at `ix` up to the level of the profile it is opened from; its open
    /// pages reload in views built for it.
    pub fn raise_private(&mut self, ix: usize, from: Option<(bool, Id)>) {
        if let Some(id) = self.model.raise_private(&self.core, ix, from) {
            crate::web::resync_profile(&self.core, (true, id));
            self.drop_pages_of((true, id));
        }
    }

    /// Shows a change at once, except that a private space fades in and out.
    pub fn lands(&self, tx: &mut rune::Tx) {
        if self.drawn_private.get() != self.model.private() && !self.still() { tx.animated() } else { tx.instant() }
    }

    pub fn switch_space(&mut self, ix: usize) {
        if ix >= self.model.spaces.len() || ix == self.model.space_ix {
            return;
        }
        let _span = engine::startup::span(engine::startup::SPACE_SWITCH);
        self.address = None;
        self.drop_pull();
        self.close_overlays();
        self.hand_pill_on(self.model.space_ix);
        self.raise_private(ix, self.model.profile());
        self.model.switch_space(&self.core, ix);
        self.space_switched_at = Some(now());
        self.burn_left();
        match self.pick_tab() {
            Some(key) => self.select_key(key),
            None => self.sync(),
        }
        if self.on_start_page() {
            self.focus_start();
        }
    }

    pub fn close_active(&mut self) {
        if let Some(key) = self.model.active {
            self.close_tab(key);
        }
    }

    pub fn step_tab(&mut self, forward: bool) {
        if let Some(key) = self.model.cycled(forward) {
            self.select_key(key);
        }
    }

    pub fn step_space(&mut self, by: isize) {
        let n = self.model.spaces.len() as isize;
        for step in 1..=n {
            let ix = (self.model.space_ix as isize + by * step).rem_euclid(n) as usize;
            if self.model.space_shown(ix) {
                return self.switch_space(ix);
            }
        }
    }

    /// Gives `c` the keys pressed for it, unless something else has them, which it then says.
    pub fn bind(&mut self, c: Command, keys: &str) {
        if let Some(does) = shortcuts::system_use(keys, crate::keys::keyboard()) {
            return self.refuse_keys(shortcuts::kept_by_system(&crate::keys::label(keys), does));
        }
        if let Some(user) = self.bindings.user(c, keys) {
            return self.refuse_keys(shortcuts::already_used(&crate::keys::label(keys), user));
        }
        self.bindings.set(c, keys);
        self.keys_version += 1;
    }

    pub fn set_ctrl_tab(&mut self, mode: shortcuts::CtrlTab) {
        match self.bindings.set_ctrl_tab(mode) {
            Ok(()) => self.keys_version += 1,
            Err(why) => self.refuse_keys(why),
        }
    }

    fn refuse_keys(&mut self, why: String) {
        self.show_toast(why);
        self.hold_toast();
    }

    pub fn reset_binding(&mut self, c: Command) {
        let keys = crate::keys::spec(c).default;
        if let Some(user) = self.bindings.user(c, keys) {
            return self.refuse_keys(shortcuts::now_used(&crate::keys::label(keys), user));
        }
        self.bindings.reset(c);
        self.keys_version += 1;
    }

    pub fn new_tab(&mut self, url: &str) {
        self.follow_route(url);
        let url = &self.clean(url);
        // A burner keeps its one tab.
        if let Some(only) = self.model.tabs.first().filter(|_| self.model.burner_shown()).map(|t| self.model.key(t)) {
            self.select_key(only);
            return self.navigate(url);
        }
        // New tabs go below the others in both layouts, next to the New Tab button.
        let placement = TabPlacement::Top;
        let Some(key) = self.model.new_tab(&self.core, url, self.window.web_engine, placement) else { return };
        self.set_link(key, None);
        if let Some(group) = self.bar.into_group.take() {
            self.core.store(key.private).set_tab_group(key.id, Some(group)).ok();
        }
        self.model.reload_space(&self.core);
        self.live_mut(key).typed = Some(url.to_owned());
        self.select_key(key);
        if !url.is_empty() {
            self.rest.behind.push(key);
        }
    }

    /// Sample tabs for the headless `--snap` scenes: Favorites, Pinned and tabs, with no pages.
    pub fn demo_tabs(&mut self) {
        const TABS: [(&str, &str); 9] = [
            ("https://github.com/", "GitHub"),
            ("https://news.ycombinator.com/", "Hacker News"),
            ("https://mail.example.com/", "Inbox"),
            ("https://docs.rs/", "Docs.rs"),
            ("https://en.wikipedia.org/wiki/Tarn_(lake)", "Tarn (lake) - Wikipedia"),
            ("https://www.youtube.com/", "I can't stand all this AI slop - YouTube"),
            ("https://www.apple.com/", "Apple"),
            ("https://developer.apple.com/documentation/swiftui", "SwiftUI | Apple Developer Documentation"),
            ("https://www.rust-lang.org/", "Rust Programming Language"),
        ];
        let mut keys = Vec::new();
        for (url, title) in TABS {
            if let Some(key) = self.model.new_tab(&self.core, url, None, TabPlacement::Top) {
                self.core.store(key.private).set_tab_title(key.id, title).ok();
                keys.push(key);
            }
        }
        self.model.reload_space(&self.core);
        for &k in &keys[..2] {
            self.toggle_tile(k);
        }
        for &k in &keys[2..4] {
            self.toggle_pin(k);
        }
        self.model.reload_space(&self.core);
        if let Some(&k) = keys.get(5) {
            self.model.active = Some(k);
        }
        self.sync();
    }

    /// The sample tabs in a folder, a group and a split, for the `--snap` scenes.
    pub fn demo_sidebar(&mut self) {
        self.demo_tabs();
        if let Some(folder) = browser_core::sidebar::new_folder(&mut self.model, &self.core, None) {
            self.core.disk.rename_folder(folder, "Reading").ok();
            let key = self.current().pinned[1].key;
            browser_core::sidebar::move_tab(&mut self.model, &self.core, key, TabKind::Pinned, Some(folder), 0);
        }
        let loose = self.model.ephemeral_keys();
        if let Some(group) = browser_core::sidebar::new_group(&mut self.model, &self.core, loose.get(3).copied()) {
            self.core.disk.update_group(group, "Work", false).ok();
            self.core.disk.set_group_color(group, "orange").ok();
            self.set_group(loose[4], Some(group));
        }
        self.model.reload_space(&self.core);
        self.sync();
    }

    /// Mutes the tab's page, or turns its sound back on.
    pub fn toggle_mute(&mut self, key: TabKey) {
        if let Some(page) = self.pages.get(&key) {
            page.set_muted(!page.is_muted());
            self.sync();
        }
    }

    /// Pins an unpinned tab or unpins a pinned one.
    pub fn toggle_pin(&mut self, key: TabKey) {
        if let Some((kind, ix)) = self.model.pin_toggle(key) {
            self.moving(key, |s| s.core.store(key.private).move_tab(key.id, kind, None, ix).ok());
            self.model.reload_space(&self.core);
            self.sync();
        }
    }

    /// Adds a tab to the tiles at the top of the sidebar, or takes it back out.
    pub fn toggle_tile(&mut self, key: TabKey) {
        if let Some((kind, ix)) = self.model.tile_toggle(key) {
            self.moving(key, |s| s.core.store(key.private).move_tab(key.id, kind, None, ix).ok());
            self.model.reload_space(&self.core);
            self.sync();
        }
    }

    /// Closes every unpinned tab of the space, as Arc's Clear does; each can still be reopened.
    pub fn clear_tabs(&mut self) {
        self.close_batch(self.model.ephemeral_keys());
    }

    /// Opens the tab's page again below it, in its group and in the engine chosen for it.
    pub fn duplicate(&mut self, key: TabKey) {
        let Some((url, engine)) = self.model.tab(key).map(|t| (t.url.clone(), t.web_engine)) else { return };
        let file = url::Url::parse(&url).ok().filter(|u| self.opened_file(key, u) && !self.model.burner_shown());
        let (link, app) = (browser_core::tabs::link_opener(&self.core, key), browser_core::tabs::app_link(&self.core, key));
        self.new_tab(&url);
        let Some(copy) = self.model.active.filter(|k| *k != key) else { return };
        if app {
            browser_core::tabs::set_app_link(&self.core, copy)
        } else {
            self.set_link(copy, link)
        }
        if let Some(file) = file {
            self.tools.files.insert(copy, file);
        }
        if engine.is_some() {
            browser_core::tabs::set_web_engine(&self.core, copy, engine).ok();
        }
        self.model.place_copy(&self.core, copy, key);
        self.model.reload_space(&self.core);
        self.sync();
    }

    #[cfg(test)]
    pub fn new_space(&mut self) {
        let Some((private, profile)) = self.model.profile() else { return };
        let name = format!("Space {}", self.model.spaces.len() + 1);
        if let Ok(space) = self.core.store(private).create_space(profile, &name, "") {
            self.model.reload_spaces(&self.core);
            if let Some(ix) = self.model.spaces.iter().position(|s| s.space.id == space.id && s.private == private) {
                self.switch_space(ix);
            }
            self.sync();
        }
    }

    /// Opens the private space, made on first use; it keeps nothing.
    pub fn private_space(&mut self) {
        if let Some(ix) = self.model.private_space(&self.core) {
            self.switch_space(ix);
            self.sync();
        }
    }

    /// History of the current profile, reread only when it changed.
    pub(crate) fn history(&self) -> std::cell::Ref<'_, Vec<store::HistoryEntry>> {
        let profile = self.model.profile().unwrap_or((false, 0));
        let store = self.core.store(profile.0);
        // `history_changes` only counts clears; a new visit has to show as well.
        let changes = store.bookmarks_signature(profile.1).unwrap_or_default().1;
        let fresh = self.history.borrow().as_ref().is_some_and(|(p, c, _)| *p == profile && *c == changes);
        if !fresh {
            let rows = store.history(profile.1, 2000).unwrap_or_default();
            *self.history.borrow_mut() = Some((profile, changes, rows));
        }
        static NONE: Vec<store::HistoryEntry> = Vec::new();
        std::cell::Ref::map(self.history.borrow(), |h| match h {
            Some((_, _, rows)) => rows,
            None => &NONE,
        })
    }

    /// Notes a page the tab showed in the profile's history, unless the profile keeps none.
    pub fn record_visit(&mut self, key: TabKey, url: &str, title: &str) {
        self.live_mut(key).visit = None;
        // What an agent does leaves no history; a peek and a mini window count once the user keeps them.
        if self.peeks(key)
            || self.mini.is_some()
            || !self.prefs.keep_history
            || self.model.agent_profile.is_some()
            || !(url.starts_with("http://") || url.starts_with("https://"))
        {
            return;
        }
        let Some((private, profile)) = self.profile_of(key) else { return };
        if !self.core.keeps_records(private, profile) {
            return;
        }
        let typed = browser_core::suggest::typed_visit(&mut self.live_mut(key).typed, url);
        if let Ok(visit) = self.core.store(private).add_history(profile, url, title, now(), typed) {
            self.live_mut(key).visit = Some(visit);
        }
    }

    pub fn retitle_visit(&mut self, key: TabKey, url: &str, title: &str) {
        let (Some((private, profile)), Some(visit)) = (self.profile_of(key), self.live.get(&key).and_then(|l| l.visit)) else { return };
        self.core.store(private).retitle_visit(profile, visit, url, title).ok();
    }

    /// What the new tab popup and the address offer for `query`: `typed_rows`, matching open tabs,
    /// then pages from history. After `>` only commands.
    pub fn results(&self, query: &str) -> Vec<Pick> {
        if let Some(search) = self.find_tabs.as_ref().filter(|_| self.command.is_some()) {
            return search.picks.clone();
        }
        if let Some(actions) = self.shown_actions(query) {
            return actions.rows.clone();
        }
        let _span = engine::startup::span(engine::startup::PALETTE_QUERY);
        if browser_core::palette::listing(query) {
            return self.command_list(query);
        }
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.empty_rows().into_iter().map(|(_, pick)| pick).collect();
        }
        let hit = |s: &str| s.to_lowercase().contains(&q);
        let sp = self.current();
        let mut out = self.typed_rows(query.trim());
        let found = sp.tiles.iter().chain(&sp.pinned).chain(&sp.tabs).filter(|t| hit(&t.title) || hit(&t.url));
        let open: Vec<&Tab> = found.filter(|t| !out.contains(&Pick::Tab(t.key))).take(5).collect();
        out.extend(open.iter().map(|t| Pick::Tab(t.key)));
        if self.prefs.suggestions {
            let history = self.history();
            for h in browser_core::suggest::rank_history(&q, &history, 6, now()) {
                if !open.iter().any(|t| t.url == h.url) {
                    out.push(Pick::Visit(h.url.clone(), h.title.clone()));
                }
            }
            for b in browser_core::bookmarks::search(&self.bookmarks(), &q, 4) {
                let url = b.url.as_deref().unwrap_or_default();
                if !open.iter().any(|t| t.url == url) && !out.iter().any(|p| matches!(p, Pick::Visit(u, _) if u == url)) {
                    out.push(Pick::Visit(url.to_owned(), b.title.clone()));
                }
            }
        }
        const MAX_ROWS: usize = 10;
        let listed = |url: &str| self.model.tabs.iter().any(|t| t.url == url) || out.iter().any(|p| matches!(p, Pick::Visit(u, _) if u == url));
        let said: Vec<_> = self.text_matches(&q).iter().filter(|h| !listed(&h.url)).map(|h| Pick::Visit(h.url.clone(), h.title.clone())).collect();
        // Text matches get up to half the room left below what was typed and the open tabs.
        let room = MAX_ROWS - (1 + open.len());
        out.truncate(MAX_ROWS - said.len().min(room / 2));
        out.extend(said);
        out.truncate(MAX_ROWS);
        out
    }

    pub fn run(&mut self, pick: Pick) {
        if self.act_in_place(&pick) {
            return;
        }
        let pick = self.plain_pick(pick);
        // A command bar left without a pick must not send a later tab into the group.
        if self.command.take().is_none() {
            self.bar.into_group = None;
        }
        self.start = TextEdit::new("");
        let completed = self.address_target.take();
        self.forget_completion();
        match pick {
            Pick::Tab(k) => self.select_key(k),
            Pick::Text(k, query, _) => self.find_text_in(k, query),
            Pick::Elsewhere { key, .. } => self.go_to_tab(key),
            Pick::Answer(answer) => {
                self.pending_copy = Some(answer.copy);
                self.show_toast("Copied");
            }
            Pick::Visit(url, _) => self.new_tab(&url),
            Pick::Extension(pick, _) => self.run_extension(pick),
            Pick::Act(item, act, _) => {
                self.address = None;
                self.act(item, act);
            }
            Pick::Go(q) => {
                if let Some(url) = completed.map(String::from).or_else(|| self.to_url(&q)) {
                    self.new_tab(&url);
                } else {
                    self.go_external(&q);
                }
            }
            Pick::Action(a) => match a.id {
                ActionId::Command(c) => self.pending_command = Some(c),
                ActionId::Shield(level) => self.choose_shield(level),
                ActionId::SwitchEngine => {
                    if let Some(k) = self.model.active {
                        self.switch_engine(k);
                    }
                }
                ActionId::Space(ix) => self.switch_space(ix),
                ActionId::MoveToSpace(ix) => {
                    if let Some(k) = self.model.active {
                        self.move_to_space(k, ix);
                    }
                }
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Tab(TabKey),
    /// An open tab of another space, and that space's name.
    Elsewhere {
        key: TabKey,
        title: String,
        space: String,
    },
    /// What Tarn answers itself; running it copies the answer.
    Answer(browser_core::palette::Answer),
    /// Text found in a tab: the tab, what was searched and the words around it.
    Text(TabKey, String, String),
    /// A page from history: its address and title.
    Visit(String, String),
    /// An extension's options or command, and its title.
    Extension(extensions::ExtensionPick, String),
    Action(Action),
    /// One of a row's actions, and its name.
    Act(browser_core::palette::Item, browser_core::palette::Action, String),
    Go(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActionId {
    Command(Command),
    Shield(ShieldLevel),
    SwitchEngine,
    Space(usize),
    MoveToSpace(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: ActionId,
    pub title: String,
}

pub const ACTIONS: &[(ActionId, &str)] = &[
    (ActionId::Shield(ShieldLevel::Standard), "Shield: Standard"),
    (ActionId::Shield(ShieldLevel::Strict), "Shield: Strict"),
    (ActionId::Shield(ShieldLevel::Lockdown), "Shield: Lockdown"),
];

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn fresh() -> State {
        browser_core::theme_library::set_lake(true);
        browser_core::theme_library::set_lake_without_glass(true);
        in_new_folder()
    }

    /// A state whose data folder is removed with it.
    pub fn in_new_folder() -> State {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        s.folder = Some(dir);
        s
    }

    #[test]
    fn setup_waits_for_a_start_that_shows_no_page() {
        let mut s = fresh();
        browser_core::onboarding::begin(&s.core.disk).unwrap();
        s.new_tab("https://a.test/");
        s.offer_setup();
        assert!(s.setup_shown().is_none() && s.model.active.is_some());
        s.model.active = None;
        assert!(s.setup_shown().is_some());
    }

    pub fn new_profile(s: &mut State, name: &str) {
        s.edit_space(Command::NewProfile);
        let e = s.editor.as_mut().unwrap();
        (e.name, e.profile) = (TextEdit::new(name), TextEdit::new(name));
        s.save_space_card();
    }

    #[test]
    fn a_page_that_waits_long_for_the_filter_lists_says_so_until_they_are_there() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        let hold = engine::hold_for_filter_lists();
        s.held_since = Some(std::time::Instant::now());
        assert!(!s.waits_for_shield(key), "a usual start says nothing");
        s.held_since = Some(std::time::Instant::now() - browser_core::site::SHIELD_WAIT);
        assert!(s.waits_for_shield(key));
        s.live_mut(key).failed = Some("It failed.".into());
        assert!(!s.waits_for_shield(key), "an error stands there");
        s.live_mut(key).failed = None;
        drop(hold);
        assert!(!s.waits_for_shield(key));
        engine::release_filter_matcher();
    }

    #[test]
    fn an_empty_command_bar_lists_open_tabs_then_favourites_then_the_rest() {
        use browser_core::command::Section::{Do, Favorites, Frequent, QuickActions, SwitchTo};
        let mut s = fresh();
        s.demo_sidebar();
        s.record_visit(s.model.active.unwrap(), "https://often.test/", "Often");
        let rows = s.empty_rows();
        let mut sections: Vec<_> = rows.iter().map(|(section, _)| *section).collect();
        sections.dedup();
        assert_eq!(sections, [SwitchTo, Favorites, Frequent, Do, QuickActions]);
        let tile = |p: &Pick| matches!(p, Pick::Tab(k) if s.current().tiles.iter().any(|t| t.key == *k));
        assert!(rows.iter().all(|(section, p)| !tile(p) || *section == Favorites));
        assert!(rows.iter().all(|(section, p)| matches!(p, Pick::Action(_)) == matches!(section, Do | QuickActions)));
        assert_eq!(s.results(""), rows.into_iter().map(|(_, p)| p).collect::<Vec<_>>());
    }

    #[test]
    fn an_empty_command_bar_without_tabs_starts_with_what_there_is() {
        let s = fresh();
        assert_eq!(s.empty_rows().first().map(|(section, _)| *section), Some(browser_core::command::Section::QuickActions));
    }

    #[test]
    fn tabs_open_close_and_reopen_through_the_store() {
        let mut s = fresh();
        assert!(s.on_start_page());
        s.new_tab("https://example.org/");
        s.new_tab("https://example.com/");
        assert_eq!(s.current().tabs.len(), 2);
        assert_eq!(s.active_tab().map(|t| t.host.as_str()), Some("example.com"));
        s.close_active();
        assert_eq!(s.current().tabs.len(), 1);
        assert_eq!(s.active_tab().map(|t| t.host.as_str()), Some("example.org"));
        s.reopen_tab();
        assert_eq!(s.current().tabs.len(), 2);
        s.close_active();
        s.close_active();
        assert!(s.on_start_page());
    }

    /// The space of a new profile at `level`.
    fn space_at(s: &mut State, level: ShieldLevel) -> usize {
        let profile = s.core.disk.create_profile("Other", level.as_str(), false).unwrap().id;
        s.core.disk.set_profile_shield_level(profile, level).unwrap();
        let space = s.core.disk.create_space(profile, "Other", "").unwrap().id;
        s.model.reload_spaces(&s.core);
        s.model.spaces.iter().position(|sp| !sp.private && sp.space.id == space).unwrap()
    }

    #[test]
    fn a_private_space_opened_again_goes_up_to_the_level_it_is_opened_from_and_never_down() {
        let ways = [
            ("command", State::private_space as fn(&mut State)),
            ("space list", |s| s.switch_space(s.model.spaces.iter().position(|sp| sp.private).unwrap())),
            ("closed tab", State::reopen_tab),
        ];
        for (way, enter) in ways {
            let mut s = fresh();
            s.private_space();
            let private = s.model.profile().unwrap();
            assert_eq!(s.shield(), ShieldLevel::Standard);
            s.new_tab("https://a.test/");
            let a = s.model.active.unwrap();
            s.new_tab("https://b.test/");
            s.close_active();
            let opens = s.engine.open_profile(&s.core.clone(), true, private.1);
            assert!(opens || cfg!(target_os = "macos"), "WebKit's store needs the main thread");
            s.pages.insert(a, crate::web::tests_page());
            s.switch_space(0);
            assert!(s.pages.contains_key(&a), "{way}: leaving changes nothing");
            let locked = space_at(&mut s, ShieldLevel::Lockdown);
            s.switch_space(locked);
            enter(&mut s);
            assert_eq!((s.model.profile(), s.shield()), (Some(private), ShieldLevel::Lockdown), "{way}");
            assert_eq!(s.core.level(true, private.1, None), opens.then_some(ShieldLevel::Lockdown), "{way}: for new loads too");
            assert!(!s.pages.contains_key(&a), "{way}: a page made at the old level does not stay");
            s.switch_space(0);
            s.private_space();
            assert_eq!(s.shield(), ShieldLevel::Lockdown, "{way}: never down");
        }
    }

    #[test]
    fn a_level_set_by_hand_in_the_private_space_stands() {
        for level in ShieldLevel::ALL {
            let mut s = fresh();
            let (strict, locked) = (space_at(&mut s, ShieldLevel::Strict), space_at(&mut s, ShieldLevel::Lockdown));
            s.switch_space(strict);
            s.private_space();
            assert_eq!(s.shield(), ShieldLevel::Strict);
            s.choose_shield(level);
            for from in [locked, 0] {
                s.switch_space(from);
                s.private_space();
                assert_eq!(s.shield(), level);
            }
        }
    }

    #[test]
    fn a_burner_stays_at_strict_wherever_it_opens() {
        for level in ShieldLevel::ALL {
            let mut s = fresh();
            let from = space_at(&mut s, level);
            s.switch_space(from);
            s.open_burner();
            assert_eq!((s.model.burner_shown(), s.shield()), (true, ShieldLevel::Strict));
        }
    }

    #[test]
    fn a_new_tab_shows_the_start_page_unless_the_user_chose_to_type_at_once() {
        for (chosen, start) in [(None, true), (Some(true), true), (Some(false), false)] {
            for private in [false, true] {
                let mut s = fresh();
                if let Some(on) = chosen {
                    s.set_switch(browser_core::prefs::NEW_TAB_START_PAGE, on);
                }
                assert_eq!(s.new_tab_shows_start(), start, "{chosen:?}: Settings shows it");
                if private {
                    s.private_space();
                }
                s.new_tab("https://a.test/");
                s.new_tab_key();
                assert_eq!((s.on_start_page(), s.start.focused, s.command.is_some()), (start, start, !start), "{chosen:?}, private {private}");
            }
        }
    }

    #[test]
    fn editing_the_address_selects_it_and_return_loads_in_the_same_tab() {
        let mut s = fresh();
        s.new_tab("https://example.com/");
        s.edit_address();
        assert!(s.address.as_ref().unwrap().focused);
        s.address = Some(TextEdit::new("example.org"));
        s.submit_address();
        assert_eq!((s.address.is_none(), s.active_tab().map(|t| t.host.as_str())), (true, Some("example.org")));
        assert_eq!(s.current().tabs.len(), 1);
    }

    #[test]
    fn typed_text_searches_and_commands_need_a_prompt() {
        let s = fresh();
        assert_eq!(s.to_url("alpine lakes").as_deref(), Some("https://duckduckgo.com/?q=alpine+lakes"));
        assert_eq!(s.to_url("example.org/a").as_deref(), Some("https://example.org/a"));
        assert!(!s.results("alpine lakes").iter().any(|p| matches!(p, Pick::Action(_))));
    }

    #[test]
    fn the_sidebar_resizes_within_its_limits() {
        let mut s = fresh();
        s.resize_sidebar(240.0, 1000.0);
        assert_eq!(s.sidebar_width, SIDEBAR_WIDTH.1);
        s.resize_sidebar(240.0, -1000.0);
        assert_eq!(s.sidebar_width, SIDEBAR_WIDTH.0);
    }

    #[test]
    fn a_dragged_tab_lands_where_it_is_let_go() {
        let mut s = fresh();
        for host in ["a.test", "b.test", "c.test"] {
            s.new_tab(&format!("https://{host}/"));
        }
        let first = s.current().tabs[0].key;
        let last = s.current().tabs[2].key;
        let at = browser_core::sidebar::DropAt::before(&s.model, last).unwrap();
        s.drop_at(first, browser_core::sidebar::DropAt { below: true, ..at });
        let hosts: Vec<&str> = s.current().tabs.iter().map(|t| t.host.as_str()).collect();
        assert_eq!(hosts, ["b.test", "c.test", "a.test"]);
        s.undo_step();
        assert_eq!(s.current().tabs[0].key, first, "Undo takes the move back");
    }

    #[test]
    fn dropping_a_tab_into_another_list_changes_what_it_is() {
        let zone = |kind| browser_core::sidebar::DropAt::zone(kind, None, None);
        let mut s = fresh();
        for host in ["a.test", "b.test"] {
            s.new_tab(&format!("https://{host}/"));
        }
        let a = s.current().tabs.iter().find(|t| t.host == "a.test").unwrap().key;
        s.drop_at(a, zone(TabKind::Pinned));
        assert_eq!(s.current().pinned.iter().map(|t| t.key).collect::<Vec<_>>(), [a]);
        s.drop_at(a, zone(TabKind::Tile));
        assert!(s.current().pinned.is_empty());
        assert_eq!(s.current().tiles.iter().map(|t| t.key).collect::<Vec<_>>(), [a]);
        s.drop_at(a, zone(TabKind::Ephemeral));
        assert_eq!(s.current().tabs[1].key, a);
    }

    #[test]
    fn closing_a_batch_undoes_together_and_keeps_pins() {
        let mut s = fresh();
        s.new_tab("https://pin.test/");
        let pin = s.model.active.unwrap();
        s.toggle_pin(pin);
        s.new_tab("https://one.test/");
        s.new_tab("https://two.test/");
        s.new_tab("https://two.test/");
        let active = s.model.active;
        s.close_duplicates();
        assert_eq!((s.current().tabs.len(), s.model.active), (2, active));
        s.clear_tabs();
        assert_eq!((s.current().tabs.len(), s.current().pinned.len()), (0, 1));
        s.undo_step();
        assert_eq!(s.current().tabs.len(), 2);
        s.undo_step();
        assert_eq!(s.current().tabs.len(), 3);
    }

    #[test]
    fn edited_titles_and_pinned_addresses_are_independent() {
        let mut s = fresh();
        s.new_tab("https://pin.test/");
        let k = s.model.active.unwrap();
        s.toggle_pin(k);
        s.rename_tab(k, "Reading");
        s.load_in(k, "https://next.test/");
        assert_eq!(s.tab(k).unwrap().title, "Reading");
        s.pinned_url(k, false);
        assert_eq!(s.tab(k).unwrap().url, "https://pin.test/");
        s.rename_tab(k, "");
        assert_ne!(s.tab(k).unwrap().title, "Reading");
    }

    #[test]
    fn an_empty_space_and_recently_closed_survive_restart_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        assert!(!s.prefs.keep_closed);
        s.new_tab("https://one.test/");
        s.new_space();
        s.prefs.keep_closed = true;
        s.new_tab("https://two.test/");
        s.close_active();
        s.save_changes();
        drop(s);
        let mut s = State::open(dir.path());
        assert_eq!(s.space(), 1);
        assert!(s.on_start_page());
        s.reopen_tab();
        assert_eq!(s.active_tab().unwrap().host, "two.test");
        s.clear_tabs();
        s.clear_history(browser_core::library::HistoryRange::All);
        drop(s);
        assert!(State::open(dir.path()).model.closed_tabs.newest().is_none());
    }

    #[test]
    fn the_earlier_shells_choices_come_along_once_and_stay_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let earlier = [
            ("keymap.tarn::NewTab", "cmd-l"),
            ("keymap.tarn::OpenLocation", "shift-cmd-y"),
            ("keymap.tarn::Print", "nonsense"),
            ("layout.tabs", "top"),
            ("sidebar_width", "312"),
            ("sidebar_open", "off"),
            ("reduce_motion", "on"),
            ("suggestions", "off"),
            ("theme.match_system", "off"),
        ];
        {
            let disk = store::Store::open(dir.path()).unwrap();
            disk.create_first_profile("Personal", "uuid", "Home", &[]).unwrap();
            earlier.iter().for_each(|(key, value)| disk.set_setting(key, value).unwrap());
        }
        let kept = |s: &State| earlier.iter().all(|(key, value)| s.core.disk.setting(key).unwrap().as_deref() == Some(*value));
        let mut s = State::open(dir.path());
        let keys = |s: &State, c| s.bindings.get(c).map(crate::keys::label);
        assert_eq!(keys(&s, Command::NewTab), Some(crate::keys::label("mod+l")));
        assert_eq!(keys(&s, Command::EditAddress), Some(crate::keys::label("mod+shift+y")));
        assert_eq!(s.bindings.get(Command::Print), Some("mod+p"), "keys that cannot be read leave the default");
        assert_eq!((s.layout, s.sidebar, s.sidebar_width), (Layout::TopTabs, false, 312.0));
        assert_eq!((s.prefs.reduce_motion, s.prefs.suggestions), (true, false));
        assert_ne!(s.theme, Theme::System);
        s.save_changes();
        assert!(kept(&s));
        s.layout = Layout::Sidebar;
        s.prefs.suggestions = true;
        s.bindings.reset(Command::NewTab);
        s.save_changes();
        drop(s);
        let s = State::open(dir.path());
        assert_eq!((s.layout, s.prefs.suggestions, s.bindings.get(Command::NewTab)), (Layout::Sidebar, true, Some("mod+t")));
        assert!(kept(&s), "the earlier shell finds its own settings unchanged");
    }

    #[test]
    fn spaces_can_be_edited_hidden_and_restored() {
        let mut s = fresh();
        s.new_space();
        s.edit_space(Command::EditSpace);
        let e = s.editor.as_mut().unwrap();
        e.pick_colour("teal");
        e.name = TextEdit::new("Work");
        s.save_space_card();
        assert_eq!(s.current().name, "Work");
        let ix = s.space();
        s.toggle_space_hidden(ix);
        assert!(!s.model.space_shown(ix));
        s.switch_space(ix);
        s.toggle_space_hidden(ix);
        assert!(s.model.space_shown(ix));
        s.edit_space(Command::DeleteSpace);
        s.submit_prompt("Other");
        assert_eq!(s.spaces.len(), 2);
        s.submit_prompt("Work");
        assert_eq!(s.spaces.len(), 1);
    }

    #[test]
    fn a_space_with_sign_ins_of_its_own_never_shows_a_page_of_another_store() {
        let mut s = fresh();
        s.set_default_engine(WebEngine::Chromium);
        s.new_tab("https://one.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.settle_stores();
        assert!(s.pages.contains_key(&key), "a page of the profile's store stays in a space that shares it");
        let space = s.model.current_space().unwrap().space.id;
        s.core.disk.set_space_store(space, "own-store").unwrap();
        s.model.reload_spaces(&s.core);
        assert_eq!(s.space_store(key).as_deref(), Some("own-store"));
        if cfg!(target_os = "macos") {
            assert!(!s.can_use_chromium(key) && s.engine_for(key, "https://one.test/") == WebEngine::WebKit, "Chromium has one store per profile there");
        }
        s.settle_stores();
        assert!(!s.pages.contains_key(&key), "the page was in the profile's store");
        let mut page = crate::web::tests_page();
        page.store = Some("own-store".into());
        s.pages.insert(key, page);
        s.settle_stores();
        assert!(s.pages.contains_key(&key));
        s.core.disk.clear_space_store("own-store").unwrap();
        s.model.reload_spaces(&s.core);
        s.settle_stores();
        assert!(!s.pages.contains_key(&key), "its store is gone");
    }

    #[test]
    fn a_new_profile_gets_a_separate_space_and_cannot_take_existing_tabs() {
        let mut s = fresh();
        s.new_tab("https://one.test/");
        let key = s.model.active.unwrap();
        new_profile(&mut s, "Work");
        assert_eq!(s.current().name, "Work");
        assert!(s.on_start_page());
        assert!(!s.model.same_profile(&s.core, key, s.space()));
        s.edit_space(Command::EditProfile);
        s.editor.as_mut().unwrap().profile = TextEdit::new("Office");
        s.save_space_card();
        assert_eq!(s.core.disk.profile(s.model.profile().unwrap().1).unwrap().name, "Office");
    }

    #[test]
    fn inline_completion_selects_the_suffix_and_keeps_the_matched_host() {
        let mut s = fresh();
        s.new_tab("https://other.test/");
        let (_, profile) = s.model.profile().unwrap();
        s.core.disk.add_history(profile, "https://www.example.org/", "Example", now(), true).unwrap();
        s.edit_address();
        let edit = s.address.as_mut().unwrap();
        edit.text = "e".into();
        edit.set_selection(1, 1);
        s.complete_address();
        let edit = s.address.as_ref().unwrap();
        assert_eq!((&*edit.text, edit.anchor, edit.focus), ("example.org", 1, 11));
        s.submit_address();
        assert_eq!(s.active_tab().unwrap().url, "https://www.example.org/");
    }

    #[test]
    fn a_row_under_the_address_field_opens_in_the_current_tab() {
        let mut s = fresh();
        s.new_tab("https://other.test/");
        let tab = s.model.active;
        for (pick, reached) in
            [(Pick::Visit("https://example.org/a".into(), "A".into()), "https://example.org/a"), (Pick::Go("example.net".into()), "https://example.net/")]
        {
            s.edit_address();
            s.pick_address(pick);
            assert!(s.address.is_none());
            assert_eq!((s.model.active, s.active_tab().unwrap().url.as_str()), (tab, reached));
        }
    }

    #[test]
    fn every_search_field_completes_a_visited_address() {
        let mut s = fresh();
        let (_, profile) = s.model.profile().unwrap();
        s.core.disk.add_history(profile, "http://127.0.0.1:48731/", "Local", now(), true).unwrap();
        let bar: fn(&mut State) -> Option<&mut TextEdit> = |s| s.command.as_mut();
        for field in [bar, |s| Some(&mut s.start)] {
            s.model.active = None;
            if field(&mut s).is_none() {
                s.open_command();
            } else {
                s.focus_start();
            }
            let type_ = |s: &mut State, text: &str| {
                let edit = field(s).unwrap();
                edit.text = text.into();
                edit.set_selection(text.len(), text.len());
                s.complete_search(field);
                field(s).map(|e| (e.text.to_string(), e.anchor)).unwrap()
            };
            assert_eq!(type_(&mut s, "1"), ("127.0.0.1:48731".into(), 1));
            assert_eq!(type_(&mut s, "12"), ("127.0.0.1:48731".into(), 2));
            assert_eq!(type_(&mut s, "1"), ("1".into(), 1), "deleting completes nothing");
            assert_eq!(type_(&mut s, "12"), ("127.0.0.1:48731".into(), 2));
            let pick = s.results("127.0.0.1:48731")[s.picked].clone();
            s.run(pick);
            assert_eq!(s.active_tab().unwrap().url, "http://127.0.0.1:48731/");
            s.close_active();
            s.run(Pick::Go("example.org".into()));
            assert_eq!(s.active_tab().unwrap().host, "example.org", "a completion serves one search");
        }
        s.ask(Command::LiveFolder, None, String::new());
        s.command.as_mut().unwrap().text = "1".into();
        s.command.as_mut().unwrap().set_selection(1, 1);
        s.complete_search(bar);
        assert_eq!(&*s.command.as_ref().unwrap().text, "1", "a name is not an address");
    }

    #[test]
    fn site_controls_only_affect_the_current_host() {
        let mut s = fresh();
        s.new_tab("https://example.org/a");
        let (_, profile) = s.model.profile().unwrap();
        s.site_shield(Some(ShieldLevel::Strict));
        assert_eq!(s.core.disk.site_override(profile, "example.org").unwrap(), Some(ShieldLevel::Strict));
        s.remember_zoom(1.2);
        assert_eq!(s.core.disk.site_zoom(profile, "example.org").unwrap(), Some(1.2));
        s.remember_zoom(1.);
        assert_eq!(s.core.disk.site_zoom(profile, "example.org").unwrap(), None);
        s.site_shield(None);
        assert_eq!(s.core.disk.site_override(profile, "example.org").unwrap(), None);
    }

    #[test]
    fn deleting_a_secondary_profile_drops_its_tabs_and_recent_entries() {
        let mut s = fresh();
        new_profile(&mut s, "Work");
        let profile = s.model.profile().unwrap();
        s.new_tab("https://work.test/");
        let key = s.model.active.unwrap();
        assert_eq!(s.can_use_chromium(key), crate::native::CHROMIUM);
        s.close_active();
        s.edit_space(Command::DeleteProfile);
        s.submit_prompt("Work");
        assert_ne!(s.model.profile(), Some(profile));
        assert!(s.core.disk.profile(profile.1).is_err());
        assert!(s.model.closed_tabs.newest().is_none());
    }

    #[test]
    fn what_chromium_must_not_show_on_the_mac_opens_in_webkit_and_elsewhere_there_is_no_webkit() {
        let page = url::Url::parse("https://a.test/").ok();
        let file = url::Url::parse("FILE:///tmp/a.html").ok();
        let standard = Some(ShieldLevel::Standard);
        assert!(!webkit_only(false, page.as_ref(), false, standard));
        assert!(webkit_only(true, page.as_ref(), false, standard), "a private or burner tab");
        assert!(webkit_only(false, file.as_ref(), false, standard), "a file");
        assert!(webkit_only(false, page.as_ref(), true, standard), "an agent's page");
        assert!(webkit_only(false, page.as_ref(), false, Some(ShieldLevel::Lockdown)), "a page at Lockdown");

        let engine = if crate::native::WEBKIT { WebEngine::WebKit } else { WebEngine::Chromium };
        for (open, url) in [
            (State::private_space as fn(&mut State), "https://a.test/"),
            (State::open_burner, "https://a.test/"),
            (|s| s.model.agent_profile = s.model.profile().map(|(_, id)| id), "https://a.test/"),
            (|s| s.set_shield(ShieldLevel::Lockdown), "https://a.test/"),
            (|_| (), "file:///tmp/a.html"),
        ] {
            let mut s = fresh();
            open(&mut s);
            s.new_tab("https://a.test/");
            assert_eq!(s.engine_for(s.model.active.unwrap(), url), engine);
        }
    }

    #[test]
    fn a_new_install_starts_in_webkit_where_tarn_has_it_and_a_stored_choice_stays() {
        let dir = tempfile::tempdir().unwrap().keep();
        let mac = cfg!(target_os = "macos");
        let mut s = State::open(&dir);
        assert_eq!(s.default_engine(), if crate::native::WEBKIT { WebEngine::WebKit } else { WebEngine::Chromium });
        s.core.chromium_staleness.set(browser_core::staleness::Staleness::Current);
        s.set_default_engine(WebEngine::Chromium);
        assert_eq!(s.default_engine() == WebEngine::Chromium, !mac, "on the Mac the notice about Google comes first");
        assert_eq!(s.engine_ask.is_some(), mac);
        s.core.disk.set_setting(browser_core::site::GOOGLE_NOTICE_SEEN, "1").unwrap();
        s.set_default_engine(WebEngine::Chromium);
        drop(s);
        let kept = if crate::native::CHROMIUM { WebEngine::Chromium } else { WebEngine::WebKit };
        assert_eq!(State::open(&dir).default_engine(), kept, "a choice of an engine this Tarn has");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        s.layout = Layout::TopTabs;
        browser_core::theme_library::set_glass_on(&s.core.disk, false).unwrap();
        s.bind(Command::NewTab, "mod+shift+y");
        s.new_tab("https://example.org/");
        s.save_changes();
        drop(s);
        let s = State::open(dir.path());
        assert_eq!(
            (s.layout, browser_core::theme_library::glass_on(&s.core.disk), s.bindings.get(Command::NewTab)),
            (Layout::TopTabs, false, Some("mod+shift+y"))
        );
        assert_eq!(s.active_tab().map(|t| t.host.as_str()), Some("example.org"));
    }

    #[test]
    fn a_shortcut_in_use_stays_where_it_is_and_the_shell_says_so() {
        let mut s = fresh();
        let version = s.keys_version;
        s.bind(Command::Reload, "mod+t");
        assert_eq!((s.bindings.get(Command::Reload), s.bindings.get(Command::NewTab)), (Some("mod+r"), Some("mod+t")));
        assert!(s.toast.take().is_some() && s.keys_version == version);
        s.bind(Command::NewTab, "mod+shift+y");
        s.bind(Command::Reload, "mod+t");
        assert!(s.toast.is_none());
        s.reset_binding(Command::NewTab);
        assert_eq!(s.bindings.get(Command::NewTab), Some("mod+shift+y"));
        assert!(s.toast.is_some() && s.expire_toast().is_none(), "it stays until dismissed");
    }

    #[test]
    fn a_page_is_in_place_only_under_an_address_of_its_own_site() {
        use browser_core::page_history::in_place;
        let page = url::Url::parse("https://a.test/x").unwrap();
        for own in ["https://a.test:443/y", "https://a.test/x#part"] {
            assert!(in_place(Some(&page), own), "{own}");
        }
        for other in ["http://a.test/x", "https://b.a.test/x", "https://b.test/", "https://a.test:8443/x", "about:blank"] {
            assert!(!in_place(Some(&page), other) && !in_place(None, other), "{other}");
        }
        assert!(in_place(None, ""), "a window a page opened empty and writes into");
    }

    #[test]
    fn a_page_being_left_stays_in_sight_for_a_moment_only() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.live_mut(key).left = Some(std::time::Instant::now());
        assert!(!s.page_usable(key) && !s.page_covered(key), "no flash on a quick load");
        assert!(!s.poll_left(&mut rune::Tx::default()));
        s.live_mut(key).left = std::time::Instant::now().checked_sub(LEAVES_WITHIN);
        assert!(s.poll_left(&mut rune::Tx::default()) && s.page_covered(key));
        assert!(!s.poll_left(&mut rune::Tx::default()));
    }

    #[test]
    fn a_page_goes_only_once_it_is_covered() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, crate::web::tests_page());
        s.live_mut(key).committed = true;
        s.live_mut(key).left = Some(std::time::Instant::now());
        assert!(s.on_screen().contains(&key) && !s.page_covered(key));
        s.cover_page_for(key, url::Url::parse("https://b.test/").unwrap());
        assert!(s.page_covered(key) && !s.poll_left(&mut rune::Tx::default()));
        s.live_mut(key).goes.as_mut().unwrap().1 -= crate::views::COVERED;
        assert!(s.poll_left(&mut rune::Tx::default()) && s.live[&key].goes.is_none());
        s.cover_page_for(key, url::Url::parse("https://b.test/").unwrap());
        assert!(!s.poll_left(&mut rune::Tx::default()) && s.page_covered(key));
        s.model.active = None;
        assert!(s.poll_left(&mut rune::Tx::default()), "once hidden it goes at once");
        s.model.active = Some(key);
        assert!(s.live[&key].goes.is_none() && !s.page_covered(key), "and shows right away when it comes back");
        s.model.active = None;
        s.cover_page_for(key, url::Url::parse("https://b.test/").unwrap());
        assert!(s.live[&key].goes.is_none(), "out of sight it goes at once");
    }

    #[test]
    fn a_profile_that_cannot_be_opened_is_not_shown_as_an_empty_one_without_a_word() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tarn.db"), "not a database, but the only copy of one").unwrap();
        let mut s = State::open(dir.path());
        s.warn_of_storage(None);
        assert!(s.toast.is_some() && s.expire_toast().is_none(), "it stays until dismissed");
        let mut s = fresh();
        s.warn_of_storage(None);
        assert!(s.toast.is_none());
        s.warn_of_storage(Some("kept".into()));
        assert!(s.toast.is_some());
    }

    #[test]
    fn protections_that_did_not_load_are_named_once_until_dismissed() {
        let mut s = fresh();
        s.warn_of_rules(false);
        assert!(s.toast.is_none());
        s.warn_of_rules(true);
        assert!(s.toast.is_some() && s.expire_toast().is_none(), "it stays until dismissed");
        s.toast = None;
        s.warn_of_rules(true);
        assert!(s.toast.is_none());
    }

    #[test]
    fn a_typed_address_counts_as_typed_past_its_sites_own_redirect_only() {
        let mut s = fresh();
        let mut typed = |typed: &str, reached: &str| {
            s.new_tab(typed);
            let key = s.model.active.unwrap();
            s.record_visit(key, reached, "");
            let profile = s.model.profile().unwrap().1;
            s.core.disk.history(profile, 50).unwrap().iter().find(|h| h.url == reached).map(|h| h.typed)
        };
        assert_eq!(typed("http://a.test/", "https://www.a.test/"), Some(1));
        assert_eq!(typed("https://b.test/", "https://c.test/"), Some(0));
    }

    #[test]
    fn a_page_that_crashes_loads_again_once() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let crash = |s: &mut State| {
            s.pages.insert(key, crate::web::tests_page());
            crate::web::kit_event(s, key, engine::Event::ContentProcessTerminated);
            s.live[&key].failed.is_some()
        };
        assert!(!crash(&mut s), "it loads again by itself");
        assert!(crash(&mut s), "but not over and over");
        let url = url::Url::parse("https://a.test/").unwrap();
        crate::web::kit_event(&mut s, key, engine::Event::Finished { url, title: String::new(), can_go_back: false, can_go_forward: false });
        assert!(!s.live[&key].crashed);
    }

    #[test]
    fn pinning_moves_a_tab_to_the_pinned_list() {
        let mut s = fresh();
        s.new_tab("https://example.com/");
        let key = s.model.active.unwrap();
        s.toggle_pin(key);
        assert_eq!((s.current().pinned.len(), s.current().tabs.len()), (1, 0));
    }
}
