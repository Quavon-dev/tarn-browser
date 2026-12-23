//! The windows' state: the core's spaces and tabs (`browser_core`, kept on disk by `store`), what
//! each live page reports, and the shell's own UI state. Views read the projection in `spaces`,
//! which `sync` rebuilds from the core after every change.

mod browsing;
pub mod extensions;
pub mod incoming;
pub mod live;
pub mod assistant;
pub mod safety;
pub mod sidebar;
mod site;
pub mod spaces;
mod tabs;
pub mod windows;

use std::collections::HashMap;
use std::rc::Rc;

use browser_core::layout::TabPlacement;
use browser_core::tabs::{Model, TabKey};
use rune::{Pixels, TextEdit, WindowHandle};
use shield::ShieldLevel;
use store::{Id, TabKind, WebEngine};

use crate::keys::{Bindings, Command};

pub type Core = browser_core::Core<engine::DataStore>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Sidebar,
    TopTabs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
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

impl Section {
    pub const ALL: [Section; 10] = [Section::General, Section::Themes, Section::Privacy, Section::Tabs, Section::Search, Section::Sync, Section::Extensions, Section::Shortcuts, Section::Ai, Section::About];

    /// The section's icon and the colour of its tile in the Settings sidebar.
    pub fn icon(self) -> (&'static str, &'static str) {
        match self {
            Section::General => ("gear", "#8E8E93"),
            Section::Themes => ("palette", "#FF375F"),
            Section::Sync => ("reload", "#5AC8FA"),
            Section::Privacy => ("shield", "#0A84FF"),
            Section::Tabs => ("layout-grid", "#FF9F0A"),
            Section::Search => ("search", "#30B158"),
            Section::Ai => ("sparkles", "#FF375F"),
            Section::Extensions => ("braces", "#5E5CE6"),
            Section::Shortcuts => ("keyboard", "#AF52DE"),
            Section::About => ("info", "#636366"),
        }
    }

    /// Words a Settings search finds this section by, besides its name.
    pub fn keywords(self) -> &'static str {
        match self {
            Section::General => {
                "appearance theme dark light tabs on top sidebar accent colour density compact toolbar address transparent glass motion default browser profile engine webkit chromium developer tools inspector devtools localhost json measure"
            }
            Section::Privacy => {
                "passkeys sign-in shield ads trackers cookies banners youtube pop-ups malware dangerous adult https tracking lockdown strict history clear sites permissions camera microphone zoom muted certificates connections filter lists updates"
            }
            Section::Tabs => "swipe gestures two fingers picture in picture video sleep awake archive close unused memory new tab start page",
            Section::Search => "engine duckduckgo startpage ecosia google brave bing suggestions shortcuts bangs",
            Section::Extensions => "add-ons addons plugins install github bitwarden servers sites permissions updates",
            Section::Shortcuts => "keyboard hotkeys keys",
            Section::Themes => "theme appearance colours colors gallery backdrop fog search bar effect css github websites reset",
            Section::Sync => "devices icloud drive google dropbox onedrive syncthing folder passphrase encrypted",
            Section::Ai => "assistant chat claude openai ollama codex cli api key commands browse for me voice history titles agents mcp control",
            Section::About => "version licence source code privacy notice imprint update updates nightly restart",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Themes => "Themes",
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
    /// The window shows the desktop through its sidebar; off keeps the glass on menus only.
    pub translucent: bool,
    pub keep_history: bool,
    pub keep_closed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { sleep_tabs: true, suggestions: true, reduce_motion: false, translucent: true, keep_history: true, keep_closed: false }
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
    pub back: bool,
    pub forward: bool,
    pub blocked: u32,
    /// The page plays sound now.
    pub playing: bool,
    /// The history row of the page shown, for its title once the page names itself.
    pub visit: Option<Id>,
    /// The page the user typed, so its visit counts as typed.
    pub typed: Option<String>,
    pub failed: Option<String>,
    pub safety: safety::TabSafety,
}

/// A tab as the views draw it.
pub struct Tab {
    pub key: TabKey,
    pub kind: TabKind,
    pub title: String,
    pub host: String,
    pub url: String,
    pub secure: bool,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub blocked: u32,
    pub playing: bool,
    pub muted: bool,
    /// Its page changed its title since it was last shown.
    pub unread: bool,
    pub sleeping: bool,
    pub icon: Option<Pixels>,
    pub engine: WebEngine,
}

pub struct Space {
    pub name: String,
    pub hue: f32,
    /// The user's own colour, in place of the hue.
    pub rgb: Option<u32>,
    pub private: bool,
    /// The tiles, the pinned tabs and the other tabs; filled for the current space only.
    pub tiles: Vec<Tab>,
    pub pinned: Vec<Tab>,
    pub tabs: Vec<Tab>,
}

pub struct State {
    pub core: Rc<Core>,
    pub model: Model,
    pub spaces: Vec<Space>,
    pub live: HashMap<TabKey, Live>,
    pub pages: HashMap<TabKey, crate::web::Page>,
    /// Site icons by profile and host, decoded once.
    pub icons: HashMap<((bool, Id), String), Pixels>,
    icons_loaded: Vec<(bool, Id)>,
    pub layout: Layout,
    pub sidebar: bool,
    pub command: Option<TextEdit>,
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
    /// The command whose new keys the Settings window is waiting for.
    pub recording: Option<Command>,
    window: store::SavedWindow,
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
    /// Commands picked from the menu bar, for the window they are meant for.
    pub asked: Vec<(String, Command)>,
    /// When the user last changed space by hand; schedules wait an hour after it.
    space_switched_at: Option<i64>,
    /// When other apps last sent links, so a flood of them is dropped.
    incoming: Vec<std::time::Instant>,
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
    typed_address: String,
    address_target: Option<url::Url>,
    pub prefs: Prefs,
    saved: Option<Saved>,
    pub engine: crate::web::Engine,
    /// A short message under the toolbar, and when it goes.
    pub toast: Option<crate::toast::Toast>,
    /// The step setup is on, while it runs.
    pub setup: Option<usize>,
    pub rest: browsing::Rest,
    pub library: crate::library::Library,
    pub tools: crate::tools::Tools,
    pub dev: crate::dev::Dev,
    pub themes: crate::themes::Themes,
    pub backdrop: crate::backdrop::Backdrop,
    pub updates: crate::updates::Updates,
    pub folder_sync: crate::folder_sync::Sync,
    history: std::cell::RefCell<Option<HistoryCache>>,
    /// The pointer shape a Chromium page asks for.
    pub cursor: engine::osr::Cursor,
    /// The link under the pointer, shown at the page's bottom corner.
    pub hover_link: Option<String>,
    pub history_menu: Option<crate::menus::HistoryRequest>,
    /// A Chromium page's menu the user asked for with a right click.
    pub page_menu: Option<(TabKey, engine::osr::Menu)>,
    /// The tab whose page asked for full screen (a video), which then fills the window.
    pub page_fullscreen: Option<TabKey>,
    /// Whether the window was put in full screen for `page_fullscreen`.
    pub fullscreen_applied: bool,
    /// Where the pointer last was over a page, in its own points.
    pub page_pointer: (f32, f32),
    /// Whether pages are asked for their dark appearance.
    pub page_dark: bool,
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
    pub switcher: Option<(browser_core::switcher::Switcher, std::time::Instant)>,
    /// Find in Tabs, while the command bar lists its matches.
    pub find_tabs: Option<crate::find_tabs::Search>,
    /// A tab opened from Find in Tabs, and what to find in it once its page is there.
    pub find_after: Option<(TabKey, String)>,
    /// Whether the window last drew dark; WebKit pages follow it.
    pub drawn_dark: std::cell::Cell<bool>,
    /// Filter-list bundles the worker prepared (`filters::start`).
    pub filters: Option<crate::filters::Worker>,
    pub safety: safety::Safety,
    pub ext: extensions::Extensions,
    pub ext_here: extensions::Here,
    pub assistant: assistant::Assistant,
    /// What Settings › AI is being told.
    pub ai: crate::settings::ai::Pane,
    pub agent: crate::agent::Agent,
}

/// A profile's history as last read, with the mark of the database's last write it was read at.
type HistoryCache = ((bool, Id), (i64, i64), Vec<store::HistoryEntry>);

pub const SIDEBAR_WIDTH: (f32, f32) = (180.0, 420.0);

/// Closes Chromium once its build is past security support, as Tarn does: from then every
/// Chromium request is refused and tabs open in WebKit.
pub fn check_chromium(core: &Core) {
    use browser_core::staleness::{Staleness, closes_at, released_at};
    let unavailable = matches!(core.check_chromium(), Staleness::Unavailable(_));
    let deadline = if unavailable { i64::MIN } else { closes_at(released_at(), core.updates.get()) };
    let judged = core.judged_now();
    engine::chromium::close_in(if unavailable { 0 } else { deadline.saturating_sub(judged) }, deadline);
}

pub fn now() -> i64 {
    browser_core::now()
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_owned()
}

/// A space's colour: its own colour name's hue, else one taken from its name.
fn space_hue(space: &store::Space) -> f32 {
    colour_hue(&space.color, &space.name)
}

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
        "vermilion" => 40.0,
        "indigo" => 275.0,
        _ => (name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360) as f32,
    }
}

impl State {
    /// Opens the profile store (`TARN_DATA_DIR`, else Tarn's data folder) and shows the space
    /// whose tab was used last.
    pub fn launch() -> State {
        let dir = browser_core::data_dir(None).unwrap_or_else(|| std::env::temp_dir().join("tarn-desktop"));
        std::fs::create_dir_all(&dir).ok();
        let mut s = Self::open(&dir);
        for uuid in browser_core::profiles::retired_stores(&s.core.disk) {
            s.remove_store(uuid);
        }
        // Addresses on the command line open in new tabs, as `open -a Tarn <url>` does.
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "--settings") {
            s.open_settings(Section::General);
        }
        if !args.iter().any(|a| a == "--snap") {
            s.load_themes();
            s.offer_setup();
            for arg in args.iter().filter(|a| a.starts_with("https://") || a.starts_with("http://")) {
                if let Some(url) = s.to_url(arg) {
                    s.new_tab(&url);
                }
            }
        }
        s
    }

    pub fn open(dir: &std::path::Path) -> State {
        let core = Core::open(dir, true);
        // The new shell runs pages in Chromium unless the user chose WebKit.
        if core.disk.setting(browser_core::site::DEFAULT_WEB_ENGINE).ok().flatten().is_none() {
            core.default_web_engine.set(WebEngine::Chromium);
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
            model,
            spaces: Vec::new(),
            live: HashMap::new(),
            pages: HashMap::new(),
            icons: HashMap::new(),
            icons_loaded: Vec::new(),
            layout: Layout::Sidebar,
            sidebar: true,
            command: None,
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
            asked: Vec::new(),
            space_switched_at: None,
            incoming: Vec::new(),
            default_browser: None,
            scheduled: None,
            draft: None,
            editor: None,
            prompt: None,
            pending_command: None,
            typed_address: String::new(),
            address_target: None,
            prefs: Prefs::default(),
            saved: None,
            engine: crate::web::Engine::default(),
            toast: None,
            setup: None,
            rest: Default::default(),
            library: Default::default(),
            tools: Default::default(),
            dev: Default::default(),
            themes: Default::default(),
            backdrop: Default::default(),
            updates: Default::default(),
            folder_sync: Default::default(),
            history: Default::default(),
            cursor: engine::osr::Cursor::Pointer,
            hover_link: None,
            history_menu: None,
            page_menu: None,
            page_fullscreen: None,
            fullscreen_applied: false,
            page_pointer: (0.0, 0.0),
            page_dark: false,
            filters: None,
            safety: Default::default(),
            ext: Default::default(),
            ext_here: Default::default(),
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
            drawn_dark: std::cell::Cell::new(false),
        };
        s.load_saved();
        if s.prefs.keep_closed && s.prefs.keep_history {
            s.model.load_recent(&s.core.disk);
        }
        if let Some(key) = s.model.pick(|_| false) {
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
        let d = Prefs::default();
        self.prefs = Prefs {
            sleep_tabs: on(self, "sleep_tabs", d.sleep_tabs),
            suggestions: on(self, "suggestions", d.suggestions),
            reduce_motion: on(self, "reduce_motion", d.reduce_motion),
            translucent: on(self, "translucent", d.translucent),
            keep_history: on(self, "keep_history", d.keep_history),
            keep_closed: on(self, "keep_closed", false),
        };
        self.layout = if self.setting("layout").as_deref() == Some("top") { Layout::TopTabs } else { Layout::Sidebar };
        self.theme = match self.setting("theme").as_deref() {
            Some("light") => Theme::Light,
            Some("dark") => Theme::Dark,
            Some(_) => Theme::System,
            None => crate::themes::first_appearance(&self.core.disk),
        };
        self.sidebar = on(self, "sidebar", true);
        if let Some(w) = self.setting("sidebar_width").and_then(|w| w.parse::<f32>().ok()) {
            self.sidebar_width = w.clamp(SIDEBAR_WIDTH.0, SIDEBAR_WIDTH.1);
        }
        for spec in crate::keys::specs() {
            // ⌃Tab moved from Next Space to the recent-tab switcher; a stored old default is no choice.
            if let Some(keys) = self.setting(&format!("keys.{}", spec.id)).filter(|k| !crate::keys::retired_default(spec.command, k)) {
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
        self.saved = Some(self.snapshot());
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
        set("translucent", flag(p.translucent));
        set("keep_history", flag(p.keep_history));
        set("keep_closed", flag(p.keep_closed));
        if !p.keep_history || !p.keep_closed {
            self.model.save_recent(disk, false);
        }
        set("layout", if now.layout == Layout::TopTabs { "top" } else { "sidebar" });
        set("theme", now.theme.key());
        set("sidebar", flag(now.sidebar));
        set("sidebar_width", &now.sidebar_width.to_string());
        for (c, keys) in &now.bindings.0 {
            set(&format!("keys.{}", crate::keys::spec(*c).id), keys.as_deref().unwrap_or(""));
        }
        self.saved = Some(now);
    }

    /// Rebuilds the views' spaces and tabs from the core and the live pages.
    pub fn sync(&mut self) {
        self.apply_sites();
        let current = self.model.space_ix;
        if let Some(space) = self.model.current_space() {
            let profile = (space.private, space.space.profile_id);
            self.load_icons(profile);
        }
        let mut peeked = None;
        let mut spaces = Vec::with_capacity(self.model.spaces.len());
        for (ix, sr) in self.model.spaces.iter().enumerate() {
            let mut space = Space { name: sr.space.name.clone(), hue: space_hue(&sr.space), rgb: browser_core::space_card::color_rgb(&sr.space.color, &[]), private: sr.private, tiles: vec![], pinned: vec![], tabs: vec![] };
            if ix == current {
                let mut tabs: Vec<&store::Tab> = self.model.tabs.iter().collect();
                tabs.sort_by_key(|t| (t.folder_id.is_some(), t.position));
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
        if let Some(peek) = &mut self.tools.peek {
            peek.tab = peeked;
        }
        self.sync_lines();
    }

    fn view_tab(&self, key: TabKey, t: &store::Tab, profile: (bool, Id)) -> Tab {
        let live = self.live.get(&key);
        let url = t.url.clone();
        let host = host_of(&url);
        let icon = self.icons.get(&(profile, host.trim_start_matches("www.").to_owned())).or_else(|| self.icons.get(&(profile, host.clone()))).cloned();
        let engine = match self.pages.get(&key) {
            Some(p) => p.engine(),
            None => self.engine_for(key, &url),
        };
        Tab {
            key,
            kind: t.kind,
            title: browser_core::command::display_title(&t.custom_title, &t.title, &url),
            secure: url.starts_with("https://"),
            host,
            url,
            loading: live.is_some_and(|l| l.loading),
            back: live.is_some_and(|l| l.back),
            forward: live.is_some_and(|l| l.forward),
            blocked: live.map_or(0, |l| l.blocked),
            playing: live.is_some_and(|l| l.playing),
            muted: self.pages.get(&key).is_some_and(|p| p.is_muted()),
            unread: self.model.unread(key),
            sleeping: self.sleeping(key),
            icon,
            engine,
        }
    }

    /// The profile's stored site icons, decoded once per launch.
    fn load_icons(&mut self, profile: (bool, Id)) {
        if self.icons_loaded.contains(&profile) {
            return;
        }
        self.icons_loaded.push(profile);
        for (host, png) in self.core.store(profile.0).favicons(profile.1).unwrap_or_default() {
            if let Some((w, h, rgba)) = rune::image::png_rgba_bytes(&png) {
                self.icons.insert((profile, host), Pixels::from_rgba(w, h, rgba));
            }
        }
    }

    pub fn set_icon(&mut self, key: TabKey, host: &str, png: &[u8]) {
        let Some(profile) = self.profile_of(key) else { return };
        if let Some((w, h, rgba)) = rune::image::png_rgba_bytes(png) {
            if self.core.keeps_records(profile.0, profile.1) && self.model.agent_profile.is_none() {
                self.core.store(profile.0).set_favicon(profile.1, host, png).ok();
            }
            self.icons.insert((profile, host.to_owned()), Pixels::from_rgba(w, h, rgba));
            self.sync();
        }
    }

    pub fn profile_of(&self, key: TabKey) -> Option<(bool, Id)> {
        self.model.profile_of(&self.core, key).map(|id| (key.private, id))
    }

    pub fn can_use_chromium(&self, key: TabKey) -> bool {
        !key.private && self.model.agent_profile.is_none() && self.profile_of(key).is_some_and(|(private, id)| self.core.level(private, id, None) != Some(ShieldLevel::Lockdown))
    }

    /// The engine a tab gets: its own choice, else the default; never Chromium in a private space
    /// or for a site at Lockdown.
    pub fn engine_for(&self, key: TabKey, url: &str) -> WebEngine {
        // An agent works in WebKit only (`crate::agent`).
        if key.private || url.starts_with("file:") || self.model.agent_profile.is_some() {
            return WebEngine::WebKit;
        }
        let Some((private, profile)) = self.profile_of(key) else { return WebEngine::WebKit };
        let tab = self.model.tab(key).and_then(|t| t.web_engine);
        let url = url::Url::parse(url).ok();
        let stale = matches!(self.core.chromium_staleness.get(), browser_core::staleness::Staleness::Unavailable(_));
        if stale || self.core.level(private, profile, url.as_ref()) == Some(ShieldLevel::Lockdown) {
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
        if !private {
            crate::web::resync_profile(&self.core, id);
        }
        self.drop_pages_of((private, id));
    }

    /// Sets the level the user picked; Lockdown, which deletes the profile's cookies and site data,
    /// asks first.
    pub fn choose_shield(&mut self, level: ShieldLevel) {
        use browser_core::profiles::{LOCKDOWN_WIPE, shield_wipes_data};
        let private = self.model.private();
        if !shield_wipes_data(level, private, self.shield()) {
            return self.set_shield(level);
        }
        let target = self.model.profile();
        self.offer(LOCKDOWN_WIPE, "Use Lockdown", move |s: &mut State, _| {
            if s.model.profile() == target {
                s.set_shield(level);
            }
        });
        self.hold_toast();
    }

    fn cross_lockdown(&mut self, id: Id, level: ShieldLevel) {
        let core = self.core.clone();
        self.drop_pages_of((false, id));
        if let Some(old) = core.profiles.borrow_mut().remove(&(false, id)) {
            // Its downloads go on; WebKit holds their delegate weakly.
            core.retired_stores.borrow_mut().push(old.data);
        }
        if level == ShieldLevel::Lockdown
            && let Some(data) = crate::web::chromium_data(&core, id)
        {
            crate::web::forget_chromium(&core, &data);
        }
        self.engine.open_profile(&core, false, id);
        crate::web::resync_profile(&core, id);
        self.sync();
    }

    /// Puts a profile's pages to sleep in every window; the ones on screen are made again.
    pub fn drop_pages_of(&mut self, profile: (bool, Id)) {
        self.each_window(|s| {
            let keys: Vec<TabKey> = s.pages.keys().copied().filter(|k| s.profile_of(*k) == Some(profile)).collect();
            for k in keys {
                s.drop_page(k);
            }
            s.sync();
        });
    }

    /// ⌘T: on the new tab page, its own field takes the typing; elsewhere the new tab popup opens,
    /// or the new tab page itself when the user chose that.
    pub fn new_tab_key(&mut self) {
        if self.on_start_page() || self.new_tab_shows_start() {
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
        self.start = TextEdit::new("");
        self.start.focused = true;
        self.start_open = true;
        self.picked = 0;
        self.command = None;
    }

    /// ⌘L or a click on the address: edit it in place, all of it selected. On the new tab page,
    /// its own field takes the typing instead.
    pub fn edit_address(&mut self) {
        if self.on_start_page() {
            return self.focus_start();
        }
        let url = self.active_tab().map(|t| t.url.clone()).unwrap_or_default();
        let mut edit = TextEdit::new(url.clone());
        edit.set_selection(0, url.len());
        edit.focused = true;
        self.typed_address.clear();
        self.address_target = None;
        self.address = Some(edit);
        self.picked = usize::MAX;
        self.command = None;
    }

    pub fn complete_address(&mut self) {
        self.address_target = None;
        self.picked = usize::MAX;
        let Some(edit) = &self.address else { return };
        let typed = std::mem::replace(&mut self.typed_address, edit.text.clone());
        if !self.prefs.suggestions || edit.focus != edit.text.len() || edit.anchor != edit.focus {
            return;
        }
        let completion = browser_core::suggest::edit(&typed, &edit.text, &self.model.tabs, &self.history(), 0, now()).1;
        if let (Some(edit), Some(completion)) = (&mut self.address, completion) {
            let at = edit.text.len();
            self.address_target = Some(completion.url);
            edit.text.push_str(&completion.suffix);
            edit.set_selection(at, edit.text.len());
        }
    }

    pub fn submit_address(&mut self) {
        let Some(q) = self.address.take().map(|e| e.text.clone()) else { return };
        let current = self.active_tab().map(|t| t.url.clone());
        if current.as_deref() == Some(q.as_str()) || q.trim().is_empty() {
            return;
        }
        if let Some(target) = self.address_target.take().filter(|_| self.picked == usize::MAX) {
            return self.navigate(target.as_str());
        }
        match self.results(&q).get(self.picked).cloned().unwrap_or(Pick::Go(q.clone())) {
            Pick::Go(q) => {
                if let Some(url) = self.to_url(&q) {
                    self.navigate(&url);
                } else {
                    self.go_external(&q);
                }
            }
            Pick::Visit(url, _) => self.navigate(&url),
            pick => self.run(pick),
        }
    }

    /// What typing `q` opens: an address as given (https when no scheme), a bang's site, anything
    /// else a search with the profile's engine.
    pub fn to_url(&self, q: &str) -> Option<String> {
        use browser_core::command::{ENGINES, Input, classify_input};
        let engine = self.search_engine();
        match classify_input(q, &ENGINES[engine], browser_core::settings::search_shortcuts(&self.core.disk), self.model.private())? {
            Input::Navigate(u) | Input::Search(u) => Some(u.to_string()),
            _ => None,
        }
    }

    /// Asks before a typed address of another app's scheme (`mailto:`) leaves Tarn.
    fn go_external(&mut self, q: &str) {
        use browser_core::command::{ENGINES, Input, classify_input};
        if let Some(Input::External(url)) = classify_input(q, &ENGINES[self.search_engine()], true, self.model.private()) {
            self.offer_external(url);
        }
    }

    pub fn search_engine(&self) -> usize {
        use browser_core::command::{ENGINES, engine_key};
        let Some((private, id)) = self.model.profile() else { return 0 };
        let name = self.core.store(private).setting(&engine_key(private, id)).ok().flatten();
        name.and_then(|n| ENGINES.iter().position(|e| e.name == n)).unwrap_or(0)
    }

    pub fn set_search_engine(&mut self, ix: usize) {
        use browser_core::command::{ENGINES, engine_key};
        let Some((private, id)) = self.model.profile() else { return };
        if let Some(e) = ENGINES.get(ix) {
            self.core.store(private).set_setting(&engine_key(private, id), e.name).ok();
        }
    }

    pub fn default_engine(&self) -> WebEngine {
        self.core.default_web_engine.get()
    }

    pub fn set_default_engine(&mut self, engine: WebEngine) {
        self.core.default_web_engine.set(engine);
        self.core.disk.set_setting(browser_core::site::DEFAULT_WEB_ENGINE, engine.as_str()).ok();
        self.sync();
    }

    /// Reopens the tab in the other engine, keeping its address.
    pub fn switch_engine(&mut self, key: TabKey) {
        let Some(t) = self.tab(key) else { return };
        let other = if t.engine == WebEngine::Chromium { WebEngine::WebKit } else { WebEngine::Chromium };
        if other == WebEngine::Chromium && !self.can_use_chromium(key) {
            return;
        }
        self.core.store(key.private).set_tab_web_engine(key.id, Some(other)).ok();
        self.model.reload_space(&self.core);
        self.drop_page(key);
        self.sync();
    }

    /// Loads `url` in the current tab, or a new one on the new tab page.
    pub fn navigate(&mut self, url: &str) {
        let Some(key) = self.model.active else { return self.new_tab(url) };
        let url = &self.clean(url);
        self.live_mut(key).typed = Some(url.to_owned());
        self.load_in(key, url);
    }

    pub fn load_in(&mut self, key: TabKey, url: &str) {
        let live = self.live_mut(key);
        live.failed = None;
        live.safety.new_load();
        self.core.store(key.private).update_tab_page(key.id, url, "").ok();
        if let Some(t) = self.model.tabs.iter_mut().find(|t| t.id == key.id) {
            t.url = url.to_owned();
            t.title.clear();
        }
        let engine = self.engine_for(key, url);
        match self.pages.get(&key) {
            Some(p) if p.engine() == engine => {
                p.load(url);
                self.live_mut(key).loading = true;
            }
            Some(_) => self.drop_page(key),
            None => {}
        }
        self.sync();
    }

    pub fn with_page(&self, f: impl FnOnce(&crate::web::Page)) {
        if let Some(p) = self.model.active.and_then(|k| self.pages.get(&k)) {
            f(p);
        }
    }

    pub fn open_command(&mut self) {
        self.find_tabs = None;
        self.bar.into_group = None;
        self.prompt = None;
        self.draft = None;
        self.address = None;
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
                    return self.show_toast(browser_core::live_folder::REFUSED);
                }
            }
            Some((c, _)) if !self.save_space(c, value) => return self.show_toast("Check the name and try again"),
            _ => {}
        }
        self.draft = None;
        self.prompt = None;
        self.command = None;
    }

    pub fn close_overlays(&mut self) -> bool {
        let open = self.editor.take().is_some() || self.command.is_some() || self.address.is_some() || self.menu.is_some() || self.find.is_some();
        self.menu = None;
        self.command = None;
        self.address = None;
        if self.find.take().is_some() {
            self.with_page(|p| p.clear_find());
            self.find_count = None;
        }
        open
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
        self.close_peek();
        self.stop_picking();
        self.address = None;
        if self.model.tab(key).is_none() {
            return;
        }
        if self.find.take().is_some() {
            self.with_page(|p| p.clear_find());
            self.find_count = None;
        }
        self.start.focused = false;
        self.model.active = Some(key);
        self.model.seen();
        browser_core::live_folder::opened(&mut self.model, &self.core, key);
        let shown = self.on_screen();
        let evicted = self.model.lifecycle.activate_with(&shown, key);
        if self.prefs.sleep_tabs {
            for k in evicted.into_iter().filter(|k| !shown.contains(k)) {
                self.drop_page(k);
            }
        }
        self.model.touch(&self.core, key, now());
        self.sync();
    }

    /// The `n`th visible tab, counted from 1; 9 is the last.
    pub fn select_slot(&mut self, n: usize) {
        if let Some(key) = self.model.slot(n) {
            self.select_key(key);
        }
    }

    pub fn drop_page(&mut self, key: TabKey) {
        self.pages.remove(&key);
        self.forget_media(key);
        if let Some(l) = self.live.get_mut(&key) {
            l.loading = false;
            l.applied_url = None;
            l.safety.page_gone();
        }
    }

    pub fn switch_space(&mut self, ix: usize) {
        if ix >= self.model.spaces.len() || ix == self.model.space_ix {
            return;
        }
        self.address = None;
        self.close_overlays();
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

    pub fn bind(&mut self, c: Command, keys: &str) {
        self.bindings.set(c, keys);
        self.keys_version += 1;
    }

    pub fn reset_binding(&mut self, c: Command) {
        self.bindings.reset(c);
        self.keys_version += 1;
    }

    pub fn new_tab(&mut self, url: &str) {
        self.follow_route(url);
        let url = &self.clean(url);
        // New tabs go below the others in both layouts, next to the New Tab button.
        let placement = TabPlacement::Top;
        let Some(key) = self.model.new_tab(&self.core, url, None, placement) else { return };
        if let Some(group) = self.bar.into_group.take() {
            self.core.store(key.private).set_tab_group(key.id, Some(group)).ok();
        }
        self.model.reload_space(&self.core);
        self.live_mut(key).typed = Some(url.to_owned());
        self.select_key(key);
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
            self.core.store(key.private).move_tab(key.id, kind, None, ix).ok();
            self.model.reload_space(&self.core);
            self.sync();
        }
    }

    /// Adds a tab to the tiles at the top of the sidebar, or takes it back out.
    pub fn toggle_tile(&mut self, key: TabKey) {
        if let Some((kind, ix)) = self.model.tile_toggle(key) {
            self.core.store(key.private).move_tab(key.id, kind, None, ix).ok();
            self.model.reload_space(&self.core);
            self.sync();
        }
    }

    /// Closes every unpinned tab of the space, as Arc's Clear does; each can still be reopened.
    pub fn clear_tabs(&mut self) {
        self.close_batch(self.model.ephemeral_keys());
    }

    pub fn duplicate(&mut self, key: TabKey) {
        if let Some(url) = self.model.tab(key).map(|t| t.url.clone()) {
            self.new_tab(&url);
        }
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
        // What an agent does leaves no history; a peek counts as a visit once the user keeps it.
        if self.peeks(key) || !self.prefs.keep_history || self.model.agent_profile.is_some() || !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let Some((private, profile)) = self.profile_of(key) else { return };
        if !self.core.keeps_records(private, profile) {
            return;
        }
        let typed = self.live.get(&key).and_then(|l| l.typed.as_deref()) == Some(url);
        if let Ok(visit) = self.core.store(private).add_history(profile, url, title, now(), typed) {
            let live = self.live_mut(key);
            live.visit = Some(visit);
            live.typed = None;
        }
    }

    pub fn retitle_visit(&mut self, key: TabKey, url: &str, title: &str) {
        let (Some((private, profile)), Some(visit)) = (self.profile_of(key), self.live.get(&key).and_then(|l| l.visit)) else { return };
        self.core.store(private).retitle_visit(profile, visit, url, title).ok();
    }

    /// What the new tab popup and the address offer for `query`: the typed place, matching open
    /// tabs, then pages from history. Commands only after `>`.
    pub fn results(&self, query: &str) -> Vec<Pick> {
        if let Some(search) = self.find_tabs.as_ref().filter(|_| self.command.is_some()) {
            return search.picks.clone();
        }
        if let Some(cmd) = query.trim_start().strip_prefix('>') {
            let q = cmd.trim().to_lowercase();
            let commands = crate::keys::specs().map(|spec| Action { id: ActionId::Command(spec.command), title: spec.title, keys: "" });
            let extensions = self.extension_picks().into_iter().filter(|(_, t)| t.to_lowercase().contains(&q)).map(|(pick, title)| Pick::Extension(pick, title));
            return commands.chain(ACTIONS.iter().copied()).filter(|a| a.title.to_lowercase().contains(&q)).map(Pick::Action).chain(extensions).collect();
        }
        let q = query.trim().to_lowercase();
        let hit = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let sp = self.current();
        let open: Vec<&Tab> = sp.tiles.iter().chain(&sp.pinned).chain(&sp.tabs).filter(|t| hit(&t.title) || hit(&t.url)).take(5).collect();
        let mut out: Vec<Pick> = Vec::new();
        if !q.is_empty() {
            out.push(Pick::Go(query.trim().to_owned()));
        }
        out.extend(open.iter().map(|t| Pick::Tab(t.key)));
        if !q.is_empty() && self.prefs.suggestions {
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
        out.truncate(10);
        out
    }

    pub fn run(&mut self, pick: Pick) {
        // A command bar left without a pick must not send a later tab into the group.
        if self.command.take().is_none() {
            self.bar.into_group = None;
        }
        self.start = TextEdit::new("");
        match pick {
            Pick::Tab(k) => self.select_key(k),
            Pick::Text(k, query, _) => self.find_text_in(k, query),
            Pick::Visit(url, _) => self.new_tab(&url),
            Pick::Extension(pick, _) => self.run_extension(pick),
            Pick::Go(q) => {
                if let Some(url) = self.to_url(&q) {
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
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Tab(TabKey),
    /// Text found in a tab: the tab, what was searched and the words around it.
    Text(TabKey, String, String),
    /// A page from history: its address and title.
    Visit(String, String),
    /// An extension's options or command, and its title.
    Extension(extensions::ExtensionPick, String),
    Action(Action),
    Go(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActionId {
    Command(Command),
    Shield(ShieldLevel),
    SwitchEngine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    pub id: ActionId,
    pub title: &'static str,
    pub keys: &'static str,
}

pub const ACTIONS: &[Action] = &[
    Action { id: ActionId::SwitchEngine, title: "Reopen Tab in Other Engine", keys: "" },
    Action { id: ActionId::Shield(ShieldLevel::Standard), title: "Shield: Standard", keys: "" },
    Action { id: ActionId::Shield(ShieldLevel::Strict), title: "Shield: Strict", keys: "" },
    Action { id: ActionId::Shield(ShieldLevel::Lockdown), title: "Shield: Lockdown", keys: "" },
];

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn fresh() -> State {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("tarn-desktop-test-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        State::open(&dir)
    }

    pub fn new_profile(s: &mut State, name: &str) {
        s.edit_space(Command::NewProfile);
        let e = s.editor.as_mut().unwrap();
        (e.name, e.profile) = (TextEdit::new(name), TextEdit::new(name));
        s.save_space_card();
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
        assert!(!s.results("").iter().any(|p| matches!(p, Pick::Action(_))));
        assert!(!s.results(">close").is_empty() && s.results(">close").iter().all(|p| matches!(p, Pick::Action(_))));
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
        let dir = std::env::temp_dir().join(format!("tarn-rune-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = State::open(&dir);
        assert!(!s.prefs.keep_closed);
        s.new_tab("https://one.test/");
        s.new_space();
        s.prefs.keep_closed = true;
        s.new_tab("https://two.test/");
        s.close_active();
        s.save_changes();
        drop(s);
        let mut s = State::open(&dir);
        assert_eq!(s.space(), 1);
        assert!(s.on_start_page());
        s.reopen_tab();
        assert_eq!(s.active_tab().unwrap().host, "two.test");
        s.clear_tabs();
        s.clear_history(browser_core::library::HistoryRange::All);
        drop(s);
        assert!(State::open(&dir).model.closed_tabs.newest().is_none());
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
        s.toggle_space_hidden();
        assert!(!s.model.space_shown(ix));
        s.switch_space(ix);
        s.toggle_space_hidden();
        assert!(s.model.space_shown(ix));
        s.edit_space(Command::DeleteSpace);
        s.submit_prompt("Other");
        assert_eq!(s.spaces.len(), 2);
        s.submit_prompt("Work");
        assert_eq!(s.spaces.len(), 1);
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
        assert!(s.can_use_chromium(key));
        s.close_active();
        s.edit_space(Command::DeleteProfile);
        s.submit_prompt("Work");
        assert_ne!(s.model.profile(), Some(profile));
        assert!(s.core.disk.profile(profile.1).is_err());
        assert!(s.model.closed_tabs.newest().is_none());
    }

    #[test]
    fn settings_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("tarn-desktop-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = State::open(&dir);
        s.layout = Layout::TopTabs;
        s.prefs.translucent = true;
        s.bind(Command::NewTab, "mod+shift+y");
        s.new_tab("https://example.org/");
        s.save_changes();
        drop(s);
        let s = State::open(&dir);
        assert_eq!((s.layout, s.prefs.translucent, s.bindings.get(Command::NewTab)), (Layout::TopTabs, true, Some("mod+shift+y")));
        assert_eq!(s.active_tab().map(|t| t.host.as_str()), Some("example.org"));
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
