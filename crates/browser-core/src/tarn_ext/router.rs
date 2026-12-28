// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Messages between an extension's content-script worlds, its pages and the shell. The sender is
//! what the engine and shell say it is (`Sender`), never what a message claims; every decision on
//! who receives what is made here so all clients behave alike.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use engine::tarn_ext::{FrameId, MAX_MESSAGE_BYTES, PageKind};
use serde_json::{Map, Value, json};
use store::{Id, Store};
use url::Url;

use super::patterns::Pattern;
use super::{Access, Package};

mod apis;
mod dnr;
mod extras;
mod offscreen;
mod permissions;
mod windows;
pub use apis::{CookieOp, DOWNLOAD_START, MAX_NOTIFY, auth_redirect, auth_stops};
pub use engine::tarn_ext::{MenuContext, MenuEntry, MenuGroup, MenuKind};
pub use extras::{MAX_MENU_ITEMS, MAX_REGISTERED_BYTES, PageMenu, Registered};

pub const MAX_RATE: usize = 200;
pub const QUOTA_BYTES: usize = 5 << 20;
pub const MAX_KEY_BYTES: usize = 1024;
pub const IDLE: Duration = Duration::from_secs(30);
pub const MAX_OPENED: usize = 3;
pub const MAX_CLOSED: usize = 16;
pub const MAX_ALARMS: usize = 64;
const MAX_ICONS: usize = 16;
const MAX_POPUP_TAIL: usize = 256;
pub const MIN_ALARM: Duration = Duration::from_secs(30);
const MAX_ALARM_MINUTES: f64 = 60. * 24. * 366.;
pub const OPENED_WINDOW: Duration = Duration::from_secs(10);
/// How long after the user clicked the install's button, ran its command or chose its menu entry it
/// may open its side panel.
pub const GESTURE_WINDOW: Duration = Duration::from_secs(5);
pub const MAX_BADGE_CHARS: usize = 4;
pub const MAX_QUEUED: usize = 64;
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
pub const MAX_DELIVERIES: usize = 256;
pub const MAX_PORTS: usize = 64;
const SETTLE: Duration = Duration::from_secs(1);
const MAX_TITLE_CHARS: usize = 256;
const WINDOW_ID_CURRENT: i64 = -2;
const NO_RECEIVER: &str = "Could not establish connection. Receiving end does not exist.";
const NO_ANSWER: &str = "The message port closed before a response was received.";
const NOT_STARTED: &str = "The extension's background page did not start.";
const QUEUE_FULL: &str = "Too many messages are waiting for the extension's page.";
const TOO_MANY_PORTS: &str = "Too many ports are open.";
const TOO_MANY: &str = "Too many messages are waiting for an answer.";
/// The install's pages other than the background, which open while the user looks at them.
const VIEWS: [PageKind; 3] = [PageKind::Popup, PageKind::Options, PageKind::SidePanel];
/// The pages the install's messages and ports may reach besides its background page.
const MESSAGED: [PageKind; 4] = [PageKind::Popup, PageKind::Options, PageKind::SidePanel, PageKind::Offscreen];

pub type TabId = u64;

/// Why an install's code started: the user added it, a new version replaced it, or the profile
/// opened with it already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Install,
    Update,
    Load,
}

/// Where a message came from, as the engine reported it: a frame of a tab's view, where the
/// install's world runs, or one of the install's own pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum From {
    Tab { tab: TabId, frame: FrameId },
    Page(PageKind),
}

/// `origin` is a subframe document's web origin as the engine reported it; a subframe message
/// without one is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub install_id: String,
    pub from: From,
    pub origin: Option<Url>,
}

/// A tab of the profile's persistent spaces; burner and private tabs are never listed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabInfo {
    pub id: TabId,
    pub url: Option<Url>,
    pub title: String,
    pub active: bool,
    pub current_window: bool,
    /// Whether a window of the shell shows the tab's space, so that an update, reload or removal can reach it.
    pub shown: bool,
    /// The tab's space, which stands for Chrome's window, and the tab's place in it.
    pub window_id: u64,
    pub index: usize,
    pub pinned: bool,
    pub loading: bool,
}

impl TabInfo {
    /// Every tab of the profile's persistent spaces as the store holds it; the shell fills in
    /// what only it knows (live address and title, activity, windows, loading).
    pub fn listed(store: &Store, profile: Id) -> Vec<TabInfo> {
        let spaces = store.every_space(profile).unwrap_or_default();
        spaces
            .iter()
            .flat_map(|s| store.tabs(s.id).unwrap_or_default().into_iter().enumerate())
            .map(|(index, t)| TabInfo {
                id: t.id as TabId,
                url: Url::parse(&t.url).ok(),
                title: t.title,
                window_id: t.space_id as u64,
                index,
                pinned: t.kind == store::TabKind::Pinned,
                ..TabInfo::default()
            })
            .collect()
    }

    fn status(&self) -> &'static str {
        if self.loading { "loading" } else { "complete" }
    }
}

/// What the shell knows at the moment of a call. `store` is `None` for a private profile, whose
/// storage stays in memory.
pub struct Env<'a> {
    pub tabs: &'a [TabInfo],
    pub access: &'a dyn Fn(&str, &str) -> Access,
    /// Whether a page is on a host set to Lockdown.
    pub locked: &'a dyn Fn(&Url) -> bool,
    pub store: Option<&'a Store>,
    pub now: Instant,
}

impl<'a> Env<'a> {
    /// The tabs an install may know of: none on a Lockdown host.
    fn listed(&self) -> impl Iterator<Item = &'a TabInfo> + '_ {
        self.tabs.iter().filter(|t| !t.url.as_ref().is_some_and(|u| (self.locked)(u)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Frame {
        tab: TabId,
        frame: FrameId,
    },
    /// Every frame of the tab where the install's world runs.
    Tab(TabId),
    /// Every frame of every tab of the profile where the install's world runs.
    AllTabs,
    Page(PageKind),
}

/// What the shell carries out: `Post` is `ExtensionView::post_extension_message` into the
/// install's world (or its page's main world).
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Post {
        install_id: String,
        target: Target,
        json: String,
    },
    StartBackground(String),
    StopBackground(String),
    OpenTab {
        url: Url,
        active: bool,
    },
    UpdateTab {
        tab: TabId,
        url: Option<Url>,
        active: bool,
    },
    OpenOptions(String),
    CloseTab(TabId),
    ReloadTab(TabId),
    ActionChanged(String),
    /// The install's registered content scripts changed (`Router::registered`).
    ScriptsChanged(String),
    /// The install's network rules changed (`Router::dnr_rules`).
    /// The reply of the call that changed them is held until the shell has applied them.
    RulesChanged(String, Option<Box<Out>>),
    /// Shows a notification from the extension named `source`, replacing one of the same `id`.
    Notify {
        install_id: String,
        id: String,
        source: String,
        title: String,
        message: String,
    },
    Unnotify {
        install_id: String,
        id: String,
    },
    /// Opens the install's side panel (`Router::side_panel`) as `PageKind::SidePanel`.
    OpenSidePanel(String),
    /// Closes the install's open side panel.
    CloseSidePanel(String),
    /// Closes the install's open page of that kind (`chrome.windows.remove`).
    ClosePage(String, PageKind),
    /// Starts the install's offscreen document (`Router::offscreen_path`) as `PageKind::Offscreen`.
    StartOffscreen(String),
    /// Answered with `Router::cookies_read` or `Router::cookie_written`.
    Cookies {
        install_id: String,
        request: u64,
        op: CookieOp,
    },
    /// Hands `url` to the download manager; answered with `Router::download_started`.
    Download {
        install_id: String,
        request: u64,
        url: Url,
        filename: Option<String>,
    },
    /// Opens `url` in a Tarn-owned auth window that stops at the first address starting with
    /// `redirect` without loading it; answered with `Router::auth_flow_done`.
    AuthFlow {
        install_id: String,
        request: u64,
        url: Url,
        redirect: String,
    },
    /// The install stopped while its auth window of `request` was open: the window closes; the
    /// install already heard that the user did not approve access.
    EndAuthFlow(u64),
    /// Asks the user whether the install's pages may reach `servers` (stored forms, see
    /// `tarn_ext::servers`); answered with `Router::servers_answered`.
    AskServers {
        install_id: String,
        request: u64,
        servers: Vec<String>,
    },
    /// The install stopped while its `AskServers` prompt was open: the prompt closes.
    EndAskServers(u64),
    /// The servers granted to the install's pages changed in the store.
    ServersChanged(String),
    /// `ExtensionView::run_extension_script` in the tab's view; its answer goes to `Router::script_done`.
    RunScript {
        install_id: String,
        tab: TabId,
        run: engine::tarn_ext::ScriptRun,
        request: u64,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionState {
    pub title: String,
    pub badge_text: String,
    pub badge_color: Option<[u8; 4]>,
    pub badge_text_color: Option<[u8; 4]>,
    /// Set by `action.disable`; reported by `action.isEnabled`, the button still answers clicks.
    pub disabled: bool,
    /// The icon `action.setIcon` named, as sizes and package paths; checked, never drawn.
    pub icon: Vec<(u32, String)>,
}

struct Installed {
    dir: std::path::PathBuf,
    origin_id: String,
    /// The extension's name, which names its entries in a page's menu.
    name: String,
    title: String,
    storage: bool,
    alarms: bool,
    active_tab: bool,
    background: bool,
    popup: Option<String>,
    options: bool,
    options_path: Option<String>,
    sites: Vec<Pattern>,
    /// `host_permissions`: the servers its pages may be granted (`tarn_ext::servers`).
    hosts: Vec<Pattern>,
    scripting: bool,
    context_menus: bool,
    commands: Vec<super::manifest::Command>,
    static_scripts: usize,
    /// The `SWITCHED_APIS` permissions the manifest asks for, and those switched off.
    asked: Vec<&'static str>,
    off: Vec<&'static str>,
    side_panel: Option<String>,
    panel_enabled: bool,
    panel_on_click: bool,
    /// When a click on its button had to start its background, which only then says what a click does.
    woken_by_click: Option<Instant>,
    bootstrap: String,
    /// The package's script files, read once for `executeScript`'s `func` check.
    script_text: std::cell::OnceCell<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    Local,
    Sync,
    Session,
    Managed,
}

impl Area {
    const KEPT: [Area; 3] = [Area::Local, Area::Sync, Area::Session];

    fn parse(name: &str) -> Option<Area> {
        Some(match name {
            "local" => Area::Local,
            "sync" => Area::Sync,
            "session" => Area::Session,
            "managed" => Area::Managed,
            _ => return None,
        })
    }

    /// The key of the area's items in `Router::storage` and, for the areas kept on disk, in the store.
    fn key(self, install_id: &str) -> String {
        match self {
            Area::Local | Area::Managed => install_id.to_owned(),
            Area::Sync => Store::sync_key(install_id),
            Area::Session => format!("{install_id}#session"),
        }
    }

    fn on_disk(self) -> bool {
        matches!(self, Area::Local | Area::Sync)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiter {
    Frame(TabId, FrameId),
    Tab(TabId),
    Page(PageKind),
}

impl Waiter {
    fn answers(self, from: From) -> bool {
        match (self, from) {
            (Waiter::Frame(t, f), From::Tab { tab, frame }) => t == tab && f == frame,
            (Waiter::Tab(t), From::Tab { tab, .. }) => t == tab,
            (Waiter::Page(k), From::Page(kind)) => k == kind,
            _ => false,
        }
    }
}

/// A message waiting for its answer until `deadline`; `answered` once a receiver replied without
/// a value.
struct Delivery {
    install_id: String,
    reply_to: From,
    request: u64,
    waiting: Vec<Waiter>,
    deadline: Instant,
    answered: bool,
}

/// One side of a port: the world it lives in, and the number that world knows it by. The opener
/// numbers its ports below zero itself; the router numbers the ones it hands the receiver above.
#[derive(Clone, Copy)]
struct PortEnd {
    from: From,
    reference: i64,
}

struct Port {
    install_id: String,
    opener_url: Option<Url>,
    /// The top page of the tab at one end when the port opened; a navigation ends the port.
    top: Option<Url>,
    opener: PortEnd,
    receiver: PortEnd,
}

/// An alarm of an install: due at `at`, then every `period` if it has one. `scheduled` is what
/// `chrome.alarms` shows, in milliseconds since the epoch.
struct Alarm {
    at: Instant,
    scheduled: u64,
    period: Option<Duration>,
}

struct PageState {
    ready: bool,
    queue: Vec<String>,
    started: Instant,
    last: Instant,
}

#[derive(Default)]
pub struct Router {
    profile: Id,
    installs: HashMap<String, Installed>,
    rate: HashMap<(String, Option<TabId>), VecDeque<Instant>>,
    opened: HashMap<String, VecDeque<Instant>>,
    deliveries: HashMap<u64, Delivery>,
    next_delivery: u64,
    storage: HashMap<String, BTreeMap<String, String>>,
    actions: HashMap<(String, Option<TabId>), ActionState>,
    /// The tab each install's button was clicked in, and the host it showed then.
    active_tab: HashMap<String, (TabId, Option<String>)>,
    pages: HashMap<(String, PageKind), PageState>,
    ports: HashMap<u64, Port>,
    next_port: u64,
    startup: HashSet<String>,
    seen: Option<BTreeMap<TabId, TabInfo>>,
    /// Per tab, the title and site (scheme and host) it held when it last moved to another page.
    stale_titles: HashMap<TabId, (String, Option<String>)>,
    alarms: HashMap<String, BTreeMap<String, Alarm>>,
    menus: HashMap<String, Vec<extras::MenuItem>>,
    /// Counts the changes to `menus`, for a shell that keeps a tab's `PageMenu`.
    menu_rev: u64,
    registered: HashMap<String, Vec<Registered>>,
    dnr: HashMap<String, dnr::Dnr>,
    offscreen: HashMap<String, offscreen::Doc>,
    notes: HashMap<String, Vec<String>>,
    next_note: u64,
    notified: HashMap<String, VecDeque<Instant>>,
    pending: HashMap<u64, apis::Request>,
    next_request: u64,
    downloads: HashMap<String, Vec<apis::Download>>,
    /// When the user last clicked each install's button, ran its command or chose its menu entry.
    gesture: HashMap<String, Instant>,
    /// When the user last refused an install's `permissions.request`.
    refused: HashMap<String, Instant>,
    /// Tabs whose main frame committed a document since the listing last showed it.
    committed: HashSet<TabId>,
    runs: HashMap<u64, extras::Run>,
    next_run: u64,
}

fn target(from: From) -> Target {
    match from {
        From::Tab { tab, frame } => Target::Frame { tab, frame },
        From::Page(kind) => Target::Page(kind),
    }
}

fn in_tab(from: From, tab: TabId) -> bool {
    matches!(from, From::Tab { tab: t, .. } if t == tab)
}

/// The scheme and host a title belongs to; a grant is made for a host, and `https` and `http`
/// documents are told apart.
fn site_of(url: &Url) -> Option<String> {
    web_host(url).map(|h| format!("{}://{h}", url.scheme()))
}

fn web_host(url: &Url) -> Option<&str> {
    matches!(url.scheme(), "http" | "https").then(|| url.host_str()).flatten()
}

/// `tabs.query`'s title pattern: `*` stands for any run of characters, `?` for one.
fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            (star, mark, i) = (Some(i), j, i + 1);
        } else if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            (i, j) = (i + 1, j + 1);
        } else if let Some(s) = star {
            (i, mark) = (s + 1, mark + 1);
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// The request id of a message too large to parse, read from the shim's `{"id":<n>,` prefix.
fn leading_id(json: &str) -> Option<u64> {
    let digits: String = json.strip_prefix("{\"id\":")?.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

impl Router {
    pub fn new(profile: Id) -> Self {
        Router { profile, ..Router::default() }
    }

    pub fn add(&mut self, package: &Package) {
        let m = &package.manifest;
        if m.dnr.is_some() {
            self.add_dnr(&package.install_id, &m.rulesets, &package.rules);
        }
        let title = m.action.as_ref().and_then(|a| a.title.clone()).map_or_else(|| package.name.clone(), |t| super::i18n::localize(&t, &package.messages));
        self.installs.insert(
            package.install_id.clone(),
            Installed {
                dir: package.dir.clone(),
                origin_id: package.origin_id.clone(),
                name: crate::theme_fetch::shown(&package.name),
                title: crate::theme_fetch::shown(&title),
                storage: m.storage,
                alarms: m.alarms,
                active_tab: m.active_tab,
                background: m.background.is_some(),
                popup: m.action.as_ref().and_then(|a| a.popup.clone()),
                options: m.options.is_some(),
                options_path: m.options.clone(),
                sites: m.wanted().into_iter().cloned().collect(),
                hosts: m.host_permissions.clone(),
                scripting: m.scripting,
                context_menus: m.context_menus,
                commands: m
                    .commands
                    .iter()
                    .map(|c| {
                        let mut c = c.clone();
                        c.description = crate::theme_fetch::shown(&super::i18n::localize(&c.description, &package.messages));
                        c
                    })
                    .collect(),
                static_scripts: m.content_scripts.len(),
                asked: m.apis.clone(),
                off: package.off.clone(),
                side_panel: m.side_panel.clone(),
                panel_enabled: true,
                panel_on_click: false,
                woken_by_click: None,
                bootstrap: package.scripts.bootstrap.clone(),
                script_text: std::cell::OnceCell::new(),
            },
        );
    }

    pub fn remove(&mut self, install_id: &str, env: &Env) -> Vec<Out> {
        let mut out = self.end_auth_flows(install_id);
        out.extend(self.end_server_requests(install_id));
        if self.pages.remove(&(install_id.to_owned(), PageKind::Background)).is_some() {
            out.push(Out::StopBackground(install_id.to_owned()));
        }
        for kind in MESSAGED {
            self.pages.remove(&(install_id.to_owned(), kind));
        }
        out.extend(self.end_ports(|e| matches!(e.from, From::Page(_)), Some(install_id), Some(env)));
        self.startup.remove(install_id);
        self.alarms.remove(install_id);
        self.menu_rev += u64::from(self.menus.remove(install_id).is_some());
        self.registered.remove(install_id);
        self.dnr.remove(install_id);
        self.offscreen.remove(install_id);
        self.forget_requests(install_id);
        self.runs.retain(|_, r| r.install_id != install_id);
        self.installs.remove(install_id);
        self.deliveries.retain(|_, d| d.install_id != install_id);
        for area in Area::KEPT {
            self.storage.remove(&area.key(install_id));
        }
        self.actions.retain(|(i, _), _| i != install_id);
        self.active_tab.remove(install_id);
        self.rate.retain(|(i, _), _| i != install_id);
        self.opened.remove(install_id);
        self.gesture.remove(install_id);
        out
    }

    /// The package path of the popup the action opens: the manifest's, or the one `action.setPopup` set.
    /// None while a click opens the side panel instead (`sidePanel.setPanelBehavior`).
    pub fn popup(&self, install_id: &str) -> Option<&str> {
        if self.opens_panel_on_click(install_id) {
            return None;
        }
        self.installs.get(install_id)?.popup.as_deref()
    }

    pub fn action(&self, install_id: &str, tab: Option<TabId>) -> ActionState {
        let base = self.actions.get(&(install_id.to_owned(), None)).cloned().unwrap_or_default();
        let own = tab.and_then(|t| self.actions.get(&(install_id.to_owned(), Some(t))));
        let title = self.installs.get(install_id).map(|i| i.title.clone()).unwrap_or_default();
        let mut state = own.cloned().unwrap_or(base);
        if state.title.is_empty() {
            state.title = title;
        }
        state
    }

    /// The shell created the install's page view (after `StartBackground`, or a popup).
    pub fn page_opened(&mut self, install_id: &str, kind: PageKind, now: Instant) {
        self.pages.entry((install_id.to_owned(), kind)).or_insert(PageState { ready: false, queue: Vec::new(), started: now, last: now });
    }

    pub fn page_closed(&mut self, install_id: &str, kind: PageKind, env: &Env) -> Vec<Out> {
        self.pages.remove(&(install_id.to_owned(), kind));
        let mut out = self.end_ports(|e| e.from == From::Page(kind), Some(install_id), Some(env));
        out.extend(self.unanswered(|w| w == Waiter::Page(kind), Some(install_id), Ok(Value::Null)));
        if kind == PageKind::Offscreen {
            out.extend(self.offscreen_gone(install_id));
        }
        out
    }

    pub fn tab_closed(&mut self, tab: TabId) -> Vec<Out> {
        self.rate.retain(|(_, t), _| *t != Some(tab));
        self.active_tab.retain(|_, (t, _)| *t != tab);
        self.actions.retain(|(_, t), _| *t != Some(tab));
        self.stale_titles.remove(&tab);
        self.committed.remove(&tab);
        let mut out = self.runs_closed(tab);
        out.extend(self.end_ports(|e| in_tab(e.from, tab), None, None));
        out.extend(self.unanswered(|w| matches!(w, Waiter::Tab(t) | Waiter::Frame(t, _) if t == tab), None, Ok(Value::Null)));
        out
    }

    /// The tab's main frame committed a new document: an `activeTab` grant ends, and so do the
    /// ports of its frames.
    ///
    /// `held_title` and `held_url` are what the shell held for the tab at the commit: the page
    /// it left, since the new page's title arrives later. The tab shows no title while its title
    /// is still that one and its host is not the held one; a reload, a tab woken from sleep or a
    /// restored one stays on its host and keeps its title.
    pub fn navigated(&mut self, tab: TabId, held_title: &str, held_url: Option<&str>) -> Vec<Out> {
        let kept = self.stale_titles.get(&tab).is_some_and(|(title, _)| title == held_title);
        if !held_title.is_empty() && !kept {
            let site = held_url.and_then(|u| Url::parse(u).ok()).and_then(|u| site_of(&u));
            self.stale_titles.insert(tab, (held_title.to_owned(), site));
        }
        self.active_tab.retain(|_, (t, _)| *t != tab);
        self.committed.insert(tab);
        self.end_ports(|e| in_tab(e.from, tab), None, None)
    }

    /// The install's code started: its background hears `runtime.onInstalled` after an install or
    /// update. After a load it hears `runtime.onStartup` when the background first starts.
    pub fn started(&mut self, install_id: &str, reason: Reason, now: Instant) -> Vec<Out> {
        if !self.installs.get(install_id).is_some_and(|i| i.background) {
            return Vec::new();
        }
        let why = match reason {
            Reason::Load => {
                self.startup.insert(install_id.to_owned());
                return Vec::new();
            }
            Reason::Install => "install",
            Reason::Update => "update",
        };
        let event = json!({"event": "runtime.onInstalled", "details": {"reason": why}});
        self.deliver_to_page(install_id, PageKind::Background, event.to_string(), now)
    }

    /// The user clicked the install's toolbar button (or menu entry) with `tab` in front. With a
    /// popup the shell opens it; without, the background hears `action.onClicked`.
    pub fn clicked(&mut self, install_id: &str, tab: &TabInfo, env: &Env) -> Vec<Out> {
        self.observe_titles(env.tabs);
        let Some(installed) = self.installs.get(install_id) else { return Vec::new() };
        if installed.active_tab && tab.url.as_ref().and_then(|u| web_host(u)).is_some() {
            self.active_tab.insert(install_id.to_owned(), (tab.id, tab.url.as_ref().and_then(|u| web_host(u)).map(str::to_owned)));
        }
        self.gesture.insert(install_id.to_owned(), env.now);
        if self.opens_panel_on_click(install_id) {
            return vec![Out::OpenSidePanel(install_id.to_owned())];
        }
        if installed.popup.is_some() || !installed.background {
            return Vec::new();
        }
        let woken = self.pages.get(&(install_id.to_owned(), PageKind::Background)).is_none_or(|p| !p.ready);
        if let Some(installed) = self.installs.get_mut(install_id) {
            installed.woken_by_click = woken.then_some(env.now);
        }
        let info = self.tab_json(install_id, tab, env);
        self.deliver_to_page(install_id, PageKind::Background, json!({"event": "action.onClicked", "tab": info}).to_string(), env.now)
    }

    /// Stops background pages idle for `IDLE`, and those that did not get ready within it: the
    /// calls waiting for such a page get an error. Only events and messages to a page count as
    /// activity, not its own calls. Calls unanswered after `REPLY_TIMEOUT` end.
    pub fn tick(&mut self, env: &Env) -> Vec<Out> {
        let now = env.now;
        let waited: Vec<String> =
            self.deliveries.values().filter(|d| d.waiting.contains(&Waiter::Page(PageKind::Background))).map(|d| d.install_id.clone()).collect();
        let stopped: Vec<(String, bool)> = self
            .pages
            .iter()
            .filter(|((_, kind), _)| *kind == PageKind::Background)
            .filter_map(|((i, _), p)| {
                let failed = !p.ready && now.duration_since(p.started) >= IDLE;
                let idle = p.queue.is_empty() && now.duration_since(p.last) >= IDLE && !waited.contains(i);
                (failed || idle).then(|| (i.clone(), failed))
            })
            .collect();
        let mut out = Vec::new();
        for (install_id, failed) in stopped {
            self.pages.remove(&(install_id.clone(), PageKind::Background));
            out.push(Out::StopBackground(install_id.clone()));
            out.extend(self.end_ports(|e| e.from == From::Page(PageKind::Background), Some(&install_id), Some(env)));
            if failed {
                out.extend(self.unanswered(|w| w == Waiter::Page(PageKind::Background), Some(&install_id), Err(NOT_STARTED.to_owned())));
            }
        }
        out.extend(self.runs_expired(now));
        out.extend(self.offscreen_expired(env));
        let expired: Vec<u64> = self.deliveries.iter().filter(|(_, d)| d.deadline <= now).map(|(id, _)| *id).collect();
        for id in expired {
            let Some(d) = self.deliveries.remove(&id) else { continue };
            let result = if d.answered { Ok(Value::Null) } else { Err(NO_ANSWER.to_owned()) };
            let to = Sender { install_id: d.install_id, from: d.reply_to, origin: None };
            out.push(self.reply(&to, d.request, result));
        }
        out.extend(self.expire_downloads(now));
        out
    }

    pub fn handle(&mut self, sender: &Sender, json: &str, env: &Env) -> Vec<Out> {
        let Some(installed) = self.installs.get(&sender.install_id) else { return Vec::new() };
        let (storage_allowed, alarms_allowed) = (installed.storage, installed.alarms);
        let (scripting_allowed, menus_allowed) = (installed.scripting, installed.context_menus);
        self.observe_titles(env.tabs);
        if let From::Tab { tab, frame } = sender.from {
            let Some(info) = env.tabs.iter().find(|t| t.id == tab) else { return Vec::new() };
            let document = match frame {
                FrameId::MAIN => info.url.as_ref().filter(|u| sender.origin.as_ref().is_none_or(|o| o.origin() == u.origin())),
                _ => sender.origin.as_ref(),
            };
            if !document.is_some_and(|d| self.granted(&sender.install_id, d, env)) {
                return Vec::new();
            }
        }
        let tab_key = match sender.from {
            From::Tab { tab, .. } => Some(tab),
            From::Page(_) => None,
        };
        let window = self.rate.entry((sender.install_id.clone(), tab_key)).or_default();
        while window.front().is_some_and(|t| env.now.duration_since(*t) >= Duration::from_secs(1)) {
            window.pop_front();
        }
        if json.len() > MAX_MESSAGE_BYTES {
            return leading_id(json).map(|id| vec![self.reply(sender, id, Err("The message is larger than 1 MiB.".to_owned()))]).unwrap_or_default();
        }
        if window.len() >= MAX_RATE {
            let id = serde_json::from_str::<Value>(json).ok().and_then(|m| m.get("id")?.as_u64());
            return id.map(|id| vec![self.reply(sender, id, Err("Too many messages.".to_owned()))]).unwrap_or_default();
        }
        window.push_back(env.now);
        let Ok(Value::Object(message)) = serde_json::from_str::<Value>(json) else { return Vec::new() };
        let (Some(call), Some(Value::Array(args))) = (message.get("call").and_then(Value::as_str), message.get("args")) else { return Vec::new() };
        let id = message.get("id").and_then(Value::as_u64);
        let page = matches!(sender.from, From::Page(_));
        let arg = |n: usize| args.get(n).cloned().unwrap_or(Value::Null);
        let runtime_only = matches!(call, "ready" | "reply" | "runtime.sendMessage" | "runtime.getPlatformInfo" | "port.post" | "port.disconnect")
            || (call == "port.open" && args.get(1).and_then(Value::as_str) == Some("runtime"));
        if sender.from == From::Page(PageKind::Offscreen) && !runtime_only {
            return id.map(|id| vec![self.reply(sender, id, Err(format!("{call} is not available in an offscreen document.")))]).unwrap_or_default();
        }
        let result: Result<Value, String> = match call {
            "ready" if page => {
                if self.seen.is_none() && !env.tabs.is_empty() {
                    self.seen = Some(env.tabs.iter().map(|t| (t.id, t.clone())).collect());
                }
                return self.ready(sender);
            }
            "reply" => return self.answered(sender, arg(0).as_u64(), arg(1), env.now),
            "runtime.sendMessage" => return self.send_to_pages(sender, id, arg(0), env),
            "port.open" => return self.open_port(sender, args, env),
            "port.post" => return self.port_post(sender, args, env),
            "port.disconnect" => return self.port_close(sender, args, env),
            "runtime.getPlatformInfo" if page => Ok(platform_info()),
            "tabs.sendMessage" if page => return self.send_to_tab(sender, id, &arg(0), arg(1), &arg(2), env),
            "tabs.query" if page => self.query(&sender.install_id, &arg(0), env),
            "tabs.get" if page => self.tab(&sender.install_id, &arg(0), env),
            "tabs.getCurrent" if page => Ok(Value::Null),
            "tabs.create" if page => {
                let done = self.create(&sender.install_id, &arg(0), env.now);
                return self.finish(sender, id, done);
            }
            "tabs.update" if page => {
                let done = if arg(0).is_object() {
                    self.update_tab(&sender.install_id, &Value::Null, &arg(0), env)
                } else {
                    self.update_tab(&sender.install_id, &arg(0), &arg(1), env)
                };
                return self.finish(sender, id, done);
            }
            "tabs.reload" if page => {
                let done = self.reload_tab(&sender.install_id, &arg(0), env);
                return self.finish(sender, id, done);
            }
            "tabs.remove" if page => {
                let done = self.close_tabs(&sender.install_id, &arg(0), env);
                return self.finish(sender, id, done);
            }
            "runtime.openOptionsPage" if page => match self.installs.get(&sender.install_id) {
                Some(i) if i.options => {
                    if let Err(e) = self.may_navigate(&sender.install_id, call, env.now) {
                        return self.finish(sender, id, Err(e));
                    }
                    let out = vec![Out::OpenOptions(sender.install_id.clone())];
                    return self.finish(sender, id, Ok((Value::Null, out)));
                }
                _ => Err("runtime.openOptionsPage: this extension has no options page.".to_owned()),
            },
            "action.getBadgeText" | "action.getTitle" | "action.getBadgeBackgroundColor" | "action.getBadgeTextColor" | "action.getPopup" if page => {
                self.get_action(&sender.install_id, call, &arg(0), env)
            }
            "action.isEnabled" if page => self.get_action(&sender.install_id, call, &json!({"tabId": arg(0)}), env),
            "action.enable" | "action.disable" if page => self.set_action(&sender.install_id, call, &json!({"tabId": arg(0)}), env),
            "action.setBadgeText"
            | "action.setBadgeBackgroundColor"
            | "action.setBadgeTextColor"
            | "action.setTitle"
            | "action.setIcon"
            | "action.setPopup"
                if page =>
            {
                self.set_action(&sender.install_id, call, &arg(0), env)
            }
            c if c.starts_with("alarms.") && page && alarms_allowed => self.alarm_call(&sender.install_id, c, &arg(0), &arg(1), env.now),
            c if c.starts_with("storage.") && storage_allowed => return self.storage_call(sender, id, c, &arg(0), env),
            c if c.starts_with("contextMenus.") && page && menus_allowed => {
                let result = self.menu_call(&sender.install_id, c, &arg(0), &arg(1));
                self.menu_rev += u64::from(result.is_ok());
                result
            }
            c if c.starts_with("scripting.") && page && scripting_allowed => return self.scripting_call(sender, id, c, &arg(0), env),
            c if c.starts_with("declarativeNetRequest.") && page && self.dnr.contains_key(&sender.install_id) => {
                return self.dnr_call(sender, id, c, &arg(0), env);
            }
            c if c.starts_with("windows.") && page => return self.windows_call(sender, id, c, &arg(0), env),
            "commands.getAll" if page => Ok(self.commands_json(&sender.install_id)),
            c if c.starts_with("permissions.") && page => return self.permissions_call(sender, id, c, &arg(0), env),
            c if page && apis::api_of(c).is_some() => return self.api_call(sender, id, c, args, env),
            _ => Err(format!("{call} is not available here.")),
        };
        let mut out = Vec::new();
        if result.is_ok() && (call.starts_with("action.set") || matches!(call, "action.enable" | "action.disable")) {
            out.push(Out::ActionChanged(sender.install_id.clone()));
        }
        if let Some(id) = id {
            out.push(self.reply(sender, id, result));
        }
        out
    }

    /// The page a `runtime.connect` from `from` reaches: the background, else an open popup, else
    /// an open options page.
    fn port_page(&self, install_id: &str, from: From) -> Option<From> {
        let room = |kind: PageKind| self.pages.get(&(install_id.to_owned(), kind)).is_none_or(|p| p.ready || p.queue.len() < MAX_QUEUED);
        let background = self.installs.get(install_id).is_some_and(|i| i.background) && from != From::Page(PageKind::Background) && room(PageKind::Background);
        let open = |kind: PageKind| self.pages.contains_key(&(install_id.to_owned(), kind)) && from != From::Page(kind) && room(kind);
        let kind = if background { Some(PageKind::Background) } else { MESSAGED.into_iter().find(|k| open(*k)) };
        kind.map(From::Page)
    }

    fn peer(&self, install_id: &str, from: From, reference: i64) -> Option<(u64, PortEnd)> {
        self.ports.iter().filter(|(_, p)| p.install_id == install_id).find_map(|(id, p)| {
            let mine = |e: &PortEnd| e.from == from && e.reference == reference;
            if mine(&p.opener) { Some((*id, p.receiver)) } else { mine(&p.receiver).then_some((*id, p.opener)) }
        })
    }

    /// Tells a port's end that the port closed, without starting its page.
    fn disconnected(&mut self, install_id: &str, end: PortEnd, error: Option<&str>) -> Vec<Out> {
        let json = json!({"event": "port.onDisconnect", "port": end.reference, "error": error}).to_string();
        match end.from {
            From::Tab { tab, frame } => vec![Out::Post { install_id: install_id.to_owned(), target: Target::Frame { tab, frame }, json }],
            From::Page(kind) => match self.pages.get_mut(&(install_id.to_owned(), kind)) {
                Some(page) if page.ready => vec![Out::Post { install_id: install_id.to_owned(), target: Target::Page(kind), json }],
                Some(page) => {
                    let mut unheard = false;
                    page.queue.retain(|queued| {
                        let Ok(v) = serde_json::from_str::<Value>(queued) else { return true };
                        let ours = v["port"].as_i64() == Some(end.reference);
                        unheard |= ours && v["event"] == "runtime.onConnect";
                        !ours
                    });
                    // Past MAX_QUEUED on purpose: a page must hear every port of its end close, and
                    // there are at most MAX_PORTS of them.
                    if !unheard {
                        page.queue.push(json);
                    }
                    Vec::new()
                }
                None => Vec::new(),
            },
        }
    }

    /// Closes the ports with an end for which `ended` holds; the other end hears of it.
    fn end_ports(&mut self, ended: impl Fn(&PortEnd) -> bool, install_id: Option<&str>, env: Option<&Env>) -> Vec<Out> {
        let gone: Vec<u64> = self
            .ports
            .iter()
            .filter(|(_, p)| install_id.is_none_or(|i| i == p.install_id) && (ended(&p.opener) || ended(&p.receiver)))
            .map(|(id, _)| *id)
            .collect();
        let mut out = Vec::new();
        for id in gone {
            let Some(port) = self.ports.remove(&id) else { continue };
            for end in [port.opener, port.receiver].into_iter().filter(|e| !ended(e)) {
                if self.end_reachable(&port, end, &port.install_id, env) {
                    out.extend(self.disconnected(&port.install_id, end, None));
                }
            }
        }
        out
    }

    /// `port.open` `[reference, "runtime" | "tabs", name, tab, frameId]`: the sender's new port
    /// reaches the install's pages, or a tab's frame the install holds a grant for.
    fn open_port(&mut self, sender: &Sender, args: &[Value], env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.as_str();
        let Some(reference) = args.first().and_then(Value::as_i64).filter(|r| *r < 0) else { return Vec::new() };
        let opener = PortEnd { from: sender.from, reference };
        let mut out = self.end_ports(|e| e.from == opener.from && e.reference == reference, Some(install_id), Some(env));
        if self.ports.values().filter(|p| p.install_id == install_id).count() >= MAX_PORTS {
            out.extend(self.disconnected(install_id, opener, Some(TOO_MANY_PORTS)));
            return out;
        }
        let receiver = match (args.get(1).and_then(Value::as_str), sender.from) {
            (Some("runtime"), from) => self.port_page(install_id, from),
            (Some("tabs"), From::Page(_)) => {
                let tab = args.get(3).and_then(Value::as_u64).and_then(|t| env.tabs.iter().find(|i| i.id == t));
                let reachable = tab.filter(|t| t.url.as_ref().is_some_and(|u| self.granted(install_id, u, env)));
                reachable.map(|t| From::Tab { tab: t.id, frame: args.get(4).and_then(Value::as_u64).map_or(FrameId::MAIN, FrameId) })
            }
            _ => None,
        };
        let Some(receiver) = receiver else {
            out.extend(self.disconnected(install_id, opener, Some(NO_RECEIVER)));
            return out;
        };
        let tab = [receiver, sender.from].into_iter().find_map(|f| if let From::Tab { tab, .. } = f { Some(tab) } else { None });
        let top = tab.and_then(|t| env.tabs.iter().find(|i| i.id == t)).and_then(|t| t.url.clone());
        self.next_port += 1;
        let id = self.next_port;
        self.ports.insert(
            id,
            Port {
                install_id: install_id.to_owned(),
                top,
                opener_url: sender.origin.clone(),
                opener,
                receiver: PortEnd { from: receiver, reference: id as i64 },
            },
        );
        let name = args.get(2).and_then(Value::as_str).unwrap_or_default();
        let body = json!({"event": "runtime.onConnect", "port": id, "name": name, "sender": self.sender_json(sender, env)}).to_string();
        out.extend(match receiver {
            From::Page(kind) => self.deliver_to_page(install_id, kind, body, env.now),
            From::Tab { tab, frame } => vec![Out::Post { install_id: install_id.to_owned(), target: Target::Frame { tab, frame }, json: body }],
        });
        out
    }

    /// Whether a post on port `id` still holds: the opener's frame shows the origin it opened
    /// from, and a tab at the other end is still one the install holds a grant for (for the
    /// opener's own subframe, its origin).
    fn port_holds(&self, id: u64, sender: &Sender, to: PortEnd, env: &Env) -> bool {
        let Some(port) = self.ports.get(&id) else { return false };
        let same_document = sender.from != port.opener.from || sender.origin.as_ref().map(Url::origin) == port.opener_url.as_ref().map(Url::origin);
        let reachable = self.end_reachable(port, to, &sender.install_id, Some(env));
        same_document && reachable
    }

    /// Whether a tab at `end` of `port` is one the install holds a grant for; for the opener's
    /// own subframe, its origin. A page end always is.
    fn end_reachable(&self, port: &Port, end: PortEnd, install_id: &str, env: Option<&Env>) -> bool {
        let From::Tab { frame, .. } = end.from else { return true };
        let Some(env) = env else { return false };
        let own_frame = frame != FrameId::MAIN && port.opener.from == end.from && port.opener.reference == end.reference;
        let document = port.opener_url.as_ref().filter(|_| own_frame).or(port.top.as_ref());
        let unlocked = port.top.as_ref().is_none_or(|u| !(env.locked)(u));
        unlocked && document.is_some_and(|u| self.granted(install_id, u, env))
    }

    /// `port.post` `[reference, message]`, on to the port's other end.
    fn port_post(&mut self, sender: &Sender, args: &[Value], env: &Env) -> Vec<Out> {
        let Some(reference) = args.first().and_then(Value::as_i64) else { return Vec::new() };
        let Some((id, to)) = self.peer(&sender.install_id, sender.from, reference) else { return Vec::new() };
        if !self.port_holds(id, sender, to, env) {
            self.ports.remove(&id);
            let ends = [to, PortEnd { from: sender.from, reference }];
            return ends.into_iter().filter(|e| matches!(e.from, From::Page(_))).flat_map(|e| self.disconnected(&sender.install_id, e, None)).collect();
        }
        if let From::Page(kind) = to.from
            && self.pages.get(&(sender.install_id.clone(), kind)).is_some_and(|p| !p.ready && p.queue.len() >= MAX_QUEUED)
        {
            self.ports.remove(&id);
            if let Some(page) = self.pages.get_mut(&(sender.install_id.clone(), kind)) {
                let ours = |json: &String| serde_json::from_str::<Value>(json).is_ok_and(|v| v["port"].as_i64() == Some(to.reference));
                page.queue.retain(|json| !ours(json));
            }
            return self.disconnected(&sender.install_id, PortEnd { from: sender.from, reference }, Some(QUEUE_FULL));
        }
        let body = json!({"event": "port.onMessage", "port": to.reference, "message": args.get(1).cloned().unwrap_or(Value::Null)}).to_string();
        match to.from {
            From::Tab { tab, frame } => vec![Out::Post { install_id: sender.install_id.clone(), target: Target::Frame { tab, frame }, json: body }],
            From::Page(kind) if self.pages.contains_key(&(sender.install_id.clone(), kind)) => self.deliver_to_page(&sender.install_id, kind, body, env.now),
            From::Page(_) => Vec::new(),
        }
    }

    /// `port.disconnect` `[reference, refused]`; `refused` is a receiver with no listener.
    fn port_close(&mut self, sender: &Sender, args: &[Value], env: &Env) -> Vec<Out> {
        let Some(reference) = args.first().and_then(Value::as_i64) else { return Vec::new() };
        let Some((id, other)) = self.peer(&sender.install_id, sender.from, reference) else { return Vec::new() };
        let refused = args.get(1).and_then(Value::as_bool) == Some(true) && other.reference < 0;
        let reachable = self.ports.get(&id).is_some_and(|p| self.end_reachable(p, other, &sender.install_id, Some(env)));
        self.ports.remove(&id);
        if !reachable {
            return Vec::new();
        }
        self.disconnected(&sender.install_id, other, refused.then_some(NO_RECEIVER))
    }

    fn reply(&self, sender: &Sender, id: u64, result: Result<Value, String>) -> Out {
        let body = match result {
            Ok(value) => json!({"id": id, "result": value}),
            Err(error) => json!({"id": id, "error": error}),
        };
        Out::Post { install_id: sender.install_id.clone(), target: target(sender.from), json: body.to_string() }
    }

    fn ready(&mut self, sender: &Sender) -> Vec<Out> {
        let From::Page(kind) = sender.from else { return Vec::new() };
        let Some(page) = self.pages.get_mut(&(sender.install_id.clone(), kind)) else { return Vec::new() };
        page.ready = true;
        let mut out: Vec<Out> = std::mem::take(&mut page.queue)
            .into_iter()
            .map(|json| Out::Post { install_id: sender.install_id.clone(), target: Target::Page(kind), json })
            .collect();
        if kind == PageKind::Offscreen {
            out.extend(self.offscreen_ready(&sender.install_id));
        }
        out
    }

    fn deliver_to_page(&mut self, install_id: &str, kind: PageKind, json: String, now: Instant) -> Vec<Out> {
        let key = (install_id.to_owned(), kind);
        match self.pages.get_mut(&key) {
            Some(page) if page.ready => {
                page.last = now;
                vec![Out::Post { install_id: install_id.to_owned(), target: Target::Page(kind), json }]
            }
            Some(page) => {
                page.last = now;
                if page.queue.len() < MAX_QUEUED {
                    page.queue.push(json);
                }
                Vec::new()
            }
            None if kind == PageKind::Background => {
                let startup = self.startup.remove(install_id).then(|| json!({"event": "runtime.onStartup"}).to_string());
                let queue = startup.into_iter().chain([json]).collect();
                self.pages.insert(key, PageState { ready: false, queue, started: now, last: now });
                vec![Out::StartBackground(install_id.to_owned())]
            }
            None => Vec::new(),
        }
    }

    fn sender_json(&self, sender: &Sender, env: &Env) -> Value {
        let Some(installed) = self.installs.get(&sender.install_id) else { return Value::Null };
        match sender.from {
            From::Tab { tab, frame } => {
                let info = env.tabs.iter().find(|t| t.id == tab);
                let url = info.and_then(|t| t.url.as_ref());
                json!({
                    "id": installed.origin_id,
                    "tab": info.map(|t| self.tab_json(&sender.install_id, t, env)),
                    "frameId": frame.0,
                    "url": if frame == FrameId::MAIN { url.map(Url::as_str) } else { None },
                    "origin": if frame == FrameId::MAIN { url.map(|u| u.origin().ascii_serialization()) } else { None },
                })
            }
            From::Page(_) => json!({"id": installed.origin_id, "url": super::resources::base_url(&installed.origin_id)}),
        }
    }

    fn start_delivery(&mut self, sender: &Sender, id: Option<u64>, waiting: Vec<Waiter>, message: Value, env: &Env) -> String {
        self.next_delivery += 1;
        let delivery = self.next_delivery;
        let body = json!({"event": "runtime.onMessage", "delivery": delivery, "message": message, "sender": self.sender_json(sender, env)}).to_string();
        if let Some(request) = id {
            let (install_id, reply_to, deadline) = (sender.install_id.clone(), sender.from, env.now + REPLY_TIMEOUT);
            self.deliveries.insert(delivery, Delivery { install_id, reply_to, request, waiting, deadline, answered: false });
        }
        body
    }

    fn deliveries_full(&self, install_id: &str) -> bool {
        self.deliveries.values().filter(|d| d.install_id == install_id).count() >= MAX_DELIVERIES
    }

    /// Whether the install holds a grant for `url`'s host; a plain `http` document also needs a
    /// site pattern of the install that names `http`, so a grant made on `https` does not reach it.
    fn granted(&self, install_id: &str, url: &Url, env: &Env) -> bool {
        let Some(host) = web_host(url) else { return false };
        let scheme_wanted = url.scheme() == "https" || self.installs.get(install_id).is_some_and(|i| i.sites.iter().any(|p| p.covers(url)));
        scheme_wanted && (env.access)(install_id, host) == Access::Granted
    }

    fn send_to_pages(&mut self, sender: &Sender, id: Option<u64>, message: Value, env: &Env) -> Vec<Out> {
        let Some(installed) = self.installs.get(&sender.install_id) else { return Vec::new() };
        let mut kinds = Vec::new();
        if installed.background && sender.from != From::Page(PageKind::Background) {
            kinds.push(PageKind::Background);
        }
        for kind in MESSAGED {
            if self.pages.contains_key(&(sender.install_id.clone(), kind)) && sender.from != From::Page(kind) {
                kinds.push(kind);
            }
        }
        if kinds.is_empty() {
            return id.map(|id| vec![self.reply(sender, id, Err(NO_RECEIVER.to_owned()))]).unwrap_or_default();
        }
        kinds.retain(|k| self.pages.get(&(sender.install_id.clone(), *k)).is_none_or(|p| p.ready || p.queue.len() < MAX_QUEUED));
        if kinds.is_empty() {
            return id.map(|id| vec![self.reply(sender, id, Err(QUEUE_FULL.to_owned()))]).unwrap_or_default();
        }
        if id.is_some() && self.deliveries_full(&sender.install_id) {
            return id.map(|id| vec![self.reply(sender, id, Err(TOO_MANY.to_owned()))]).unwrap_or_default();
        }
        let body = self.start_delivery(sender, id, kinds.iter().map(|k| Waiter::Page(*k)).collect(), message, env);
        kinds.into_iter().flat_map(|kind| self.deliver_to_page(&sender.install_id, kind, body.clone(), env.now)).collect()
    }

    fn send_to_tab(&mut self, sender: &Sender, id: Option<u64>, tab: &Value, message: Value, options: &Value, env: &Env) -> Vec<Out> {
        let reachable =
            tab.as_u64().and_then(|t| env.tabs.iter().find(|i| i.id == t)).filter(|t| t.url.as_ref().is_some_and(|u| self.granted(&sender.install_id, u, env)));
        let Some(tab) = reachable else {
            return id.map(|id| vec![self.reply(sender, id, Err(NO_RECEIVER.to_owned()))]).unwrap_or_default();
        };
        if let Some(id) = id.filter(|_| self.deliveries_full(&sender.install_id)) {
            return vec![self.reply(sender, id, Err(TOO_MANY.to_owned()))];
        }
        let (waiter, to) = match options.get("frameId").and_then(Value::as_u64) {
            Some(frame) => (Waiter::Frame(tab.id, FrameId(frame)), Target::Frame { tab: tab.id, frame: FrameId(frame) }),
            None => (Waiter::Tab(tab.id), Target::Tab(tab.id)),
        };
        let body = self.start_delivery(sender, id, vec![waiter], message, env);
        vec![Out::Post { install_id: sender.install_id.clone(), target: to, json: body }]
    }

    /// A receiver's answer; only one the delivery went to counts. The first answer with a value
    /// wins, else the last one, as with several pages listening. A whole tab has an unknown number
    /// of frames, so an answer without a value from one of them settles only `SETTLE` later.
    fn answered(&mut self, sender: &Sender, delivery: Option<u64>, response: Value, now: Instant) -> Vec<Out> {
        let Some(delivery) = delivery else { return Vec::new() };
        let Some(d) = self.deliveries.get_mut(&delivery).filter(|d| d.install_id == sender.install_id) else { return Vec::new() };
        let Some(at) = d.waiting.iter().position(|w| w.answers(sender.from)) else { return Vec::new() };
        if response.is_null() {
            d.answered = true;
            if matches!(d.waiting[at], Waiter::Tab(_)) {
                d.deadline = d.deadline.min(now + SETTLE);
                return Vec::new();
            }
            d.waiting.remove(at);
            if !d.waiting.is_empty() {
                return Vec::new();
            }
        }
        let Some(d) = self.deliveries.remove(&delivery) else { return Vec::new() };
        let to = Sender { install_id: d.install_id, from: d.reply_to, origin: None };
        vec![self.reply(&to, d.request, Ok(response))]
    }

    fn unanswered(&mut self, gone: impl Fn(Waiter) -> bool, install_id: Option<&str>, result: Result<Value, String>) -> Vec<Out> {
        let ids: Vec<u64> = self.deliveries.iter().filter(|(_, d)| install_id.is_none_or(|i| i == d.install_id)).map(|(id, _)| *id).collect();
        let mut out = Vec::new();
        for id in ids {
            let Some(d) = self.deliveries.get_mut(&id) else { continue };
            d.waiting.retain(|w| !gone(*w));
            if d.waiting.is_empty()
                && let Some(d) = self.deliveries.remove(&id)
            {
                let to = Sender { install_id: d.install_id, from: d.reply_to, origin: None };
                out.push(self.reply(&to, d.request, result.clone()));
            }
        }
        out
    }

    /// `url` and `title` only for tabs whose site the install holds a grant for, or the tab its
    /// toolbar button was clicked in (`activeTab`), for as long as it shows the host it showed then.
    fn visible(&self, install_id: &str, tab: &TabInfo, env: &Env) -> bool {
        let host = tab.url.as_ref().and_then(|u| web_host(u));
        let given = self.active_tab.get(install_id).is_some_and(|(id, at)| *id == tab.id && at.as_deref() == host);
        let clicked = given && !tab.url.as_ref().is_some_and(|u| (env.locked)(u));
        clicked || tab.url.as_ref().is_some_and(|u| self.granted(install_id, u, env))
    }

    fn tab_json(&self, install_id: &str, tab: &TabInfo, env: &Env) -> Value {
        let mut out = json!({
            "id": tab.id, "active": tab.active, "highlighted": tab.active, "windowId": tab.window_id, "index": tab.index,
            "pinned": tab.pinned, "status": tab.status(), "incognito": false,
        });
        if self.visible(install_id, tab, env) {
            out["url"] = tab.url.as_ref().map_or(Value::Null, |u| u.as_str().into());
            let stale = self.is_stale(tab);
            out["title"] = if stale { String::new() } else { tab.title.clone() }.into();
        }
        out
    }

    /// Whether the tab's title is still the one it held on the page it left, on another host.
    fn is_stale(&self, tab: &TabInfo) -> bool {
        let site = tab.url.as_ref().and_then(site_of);
        self.stale_titles.get(&tab.id).is_some_and(|(title, held)| *title == tab.title && *held != site)
    }

    /// A stale title ends once the tab's title is another one.
    fn observe_titles(&mut self, tabs: &[TabInfo]) {
        if !tabs.is_empty() {
            self.stale_titles.retain(|id, (title, _)| tabs.iter().any(|t| t.id == *id && t.title == *title));
        }
    }

    fn tab(&self, install_id: &str, id: &Value, env: &Env) -> Result<Value, String> {
        let tab = id.as_u64().and_then(|id| env.listed().find(|t| t.id == id));
        tab.map(|t| self.tab_json(install_id, t, env)).ok_or_else(|| format!("No tab with id: {id}."))
    }

    /// Whether any page of the profile's installs is open to hear tab events. When none is, the
    /// next `tabs_changed` starts afresh, so a shell need not list the tabs meanwhile.
    pub fn listening(&mut self) -> bool {
        let any = self.pages.values().any(|p| p.ready);
        if !any {
            self.seen = None;
        }
        any
    }

    /// The shell lists the profile's tabs as they are now: each install's open pages hear what
    /// changed since the last call, with an address or title only for a tab the install may see.
    /// The first call only records the tabs; a tab on a Lockdown host raises nothing. Pages that
    /// are not running are not started for these events.
    pub fn tabs_changed(&mut self, env: &Env) -> Vec<Out> {
        self.observe_titles(env.tabs);
        let now: BTreeMap<TabId, TabInfo> = env.tabs.iter().map(|t| (t.id, t.clone())).collect();
        let Some(before) = self.seen.replace(now.clone()) else {
            self.committed.clear();
            return Vec::new();
        };
        let quiet = |t: &TabInfo| t.url.as_ref().is_some_and(|u| (env.locked)(u));
        let mut out = Vec::new();
        for install_id in self.installs.keys() {
            let mut events = Vec::new();
            for tab in env.tabs.iter().filter(|t| !quiet(t)) {
                let Some(old) = before.get(&tab.id) else {
                    events.push(json!({"event": "tabs.onCreated", "args": [self.tab_json(install_id, tab, env)]}));
                    if tab.active {
                        events.push(json!({"event": "tabs.onActivated", "args": [{"tabId": tab.id, "windowId": tab.window_id}]}));
                    }
                    events.extend(self.navigation_events(install_id, None, tab, env));
                    continue;
                };
                let mut change = Map::new();
                if self.visible(install_id, tab, env) {
                    if old.url != tab.url {
                        change.insert("url".to_owned(), tab.url.as_ref().map_or(Value::Null, |u| u.as_str().into()));
                    }
                    if old.title != tab.title && !self.is_stale(tab) {
                        change.insert("title".to_owned(), tab.title.clone().into());
                    }
                    // A load that started and finished between two listings still reports both.
                    let missed = old.url != tab.url && !old.loading && !tab.loading;
                    if missed {
                        let mut started = Map::from_iter([("status".to_owned(), "loading".into())]);
                        started.extend(change.remove("url").map(|u| ("url".to_owned(), u)));
                        events.push(json!({"event": "tabs.onUpdated", "args": [tab.id, started, self.tab_json(install_id, tab, env)]}));
                    }
                    if missed || old.loading != tab.loading {
                        change.insert("status".to_owned(), tab.status().into());
                    }
                }
                if !change.is_empty() {
                    events.push(json!({"event": "tabs.onUpdated", "args": [tab.id, change, self.tab_json(install_id, tab, env)]}));
                }
                events.extend(self.navigation_events(install_id, Some(old), tab, env));
                if tab.active && !old.active {
                    events.push(json!({"event": "tabs.onActivated", "args": [{"tabId": tab.id, "windowId": tab.window_id}]}));
                }
            }
            for gone in before.values().filter(|t| !now.contains_key(&t.id) && !quiet(t)) {
                events.push(json!({"event": "tabs.onRemoved", "args": [gone.id, {"isWindowClosing": false}]}));
            }
            events.truncate(MAX_QUEUED);
            out.extend(events.iter().flat_map(|e| self.to_ready_pages(install_id, &e.to_string())));
        }
        self.committed.clear();
        out
    }

    /// Posts to the install's pages that are running and ready; nothing starts, and the post is
    /// not activity that keeps the background page alive.
    fn to_ready_pages(&self, install_id: &str, json: &str) -> Vec<Out> {
        self.to_ready_among(install_id, json, &[PageKind::Background, PageKind::Popup, PageKind::Options, PageKind::SidePanel])
    }

    fn to_ready_among(&self, install_id: &str, json: &str, kinds: &[PageKind]) -> Vec<Out> {
        kinds
            .iter()
            .filter(|kind| self.pages.get(&(install_id.to_owned(), **kind)).is_some_and(|p| p.ready))
            .map(|kind| Out::Post { install_id: install_id.to_owned(), target: Target::Page(*kind), json: json.to_owned() })
            .collect()
    }

    fn query(&self, install_id: &str, info: &Value, env: &Env) -> Result<Value, String> {
        let flag = |key: &str| info.get(key).and_then(Value::as_bool);
        let patterns: Option<Vec<Pattern>> = match info.get("url") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(vec![Pattern::parse(s)?]),
            Some(Value::Array(list)) => Some(list.iter().map(|p| Pattern::parse(p.as_str().unwrap_or_default())).collect::<Result<_, _>>()?),
            Some(_) => return Err("tabs.query: \"url\" must be a match pattern.".to_owned()),
        };
        let title = match info.get("title") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => return Err("tabs.query: \"title\" must be a string.".to_owned()),
        };
        let status = info.get("status").and_then(Value::as_str);
        let index = info.get("index").and_then(Value::as_u64);
        let window = info.get("windowId").and_then(Value::as_i64);
        let tabs = env
            .listed()
            .filter(|t| flag("active").is_none_or(|a| a == t.active))
            .filter(|t| flag("highlighted").is_none_or(|a| a == t.active))
            .filter(|t| flag("pinned").is_none_or(|p| p == t.pinned))
            .filter(|t| [flag("currentWindow"), flag("lastFocusedWindow")].into_iter().flatten().all(|c| c == t.current_window))
            .filter(|t| window.is_none_or(|w| if w == WINDOW_ID_CURRENT { t.current_window } else { u64::try_from(w) == Ok(t.window_id) }))
            .filter(|t| index.is_none_or(|i| i == t.index as u64))
            .filter(|t| status.is_none_or(|s| s == t.status()))
            .filter(|t| title.is_none_or(|g| self.visible(install_id, t, env) && !self.is_stale(t) && glob(g, &t.title)))
            .filter(|t| patterns.as_ref().is_none_or(|ps| self.visible(install_id, t, env) && t.url.as_ref().is_some_and(|u| ps.iter().any(|p| p.matches(u)))))
            .map(|t| self.tab_json(install_id, t, env))
            .collect();
        Ok(Value::Array(tabs))
    }

    /// `alarms.create([name], info)`, `get`, `getAll`, `clear` and `clearAll`. A delay or period
    /// below `MIN_ALARM` is raised to it, as Chrome does; at most `MAX_ALARMS` per install.
    fn alarm_call(&mut self, install_id: &str, call: &str, first: &Value, second: &Value, now: Instant) -> Result<Value, String> {
        let (name, info) = if first.is_object() { (String::new(), first) } else { (first.as_str().unwrap_or_default().to_owned(), second) };
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let alarms = self.alarms.entry(install_id.to_owned()).or_default();
        match call {
            "alarms.create" => {
                if name.len() > MAX_KEY_BYTES {
                    return Err("alarms.create: the name is longer than 1 KiB.".to_owned());
                }
                let minutes = |key: &str| match &info[key] {
                    Value::Null => Ok(None),
                    v => v
                        .as_f64()
                        .filter(|m| (0. ..=MAX_ALARM_MINUTES).contains(m))
                        .map(|m| Some(Duration::from_secs_f64(m * 60.).max(MIN_ALARM)))
                        .ok_or_else(|| format!("alarms.create: \"{key}\" must be a number of minutes.")),
                };
                let (delay, period) = (minutes("delayInMinutes")?, minutes("periodInMinutes")?);
                let when = info["when"].as_f64().map(|w| Duration::from_millis((w - wall as f64).clamp(0., MAX_ALARM_MINUTES * 60_000.) as u64).max(MIN_ALARM));
                let first = match (when, delay, period) {
                    (Some(_), Some(_), _) => return Err("alarms.create: set \"when\" or \"delayInMinutes\", not both.".to_owned()),
                    (Some(d), None, _) | (None, Some(d), _) | (None, None, Some(d)) => d,
                    (None, None, None) => return Err("alarms.create: set \"when\", \"delayInMinutes\" or \"periodInMinutes\".".to_owned()),
                };
                if alarms.len() >= MAX_ALARMS && !alarms.contains_key(&name) {
                    return Err("alarms.create: too many alarms.".to_owned());
                }
                alarms.insert(name, Alarm { at: now + first, scheduled: wall + first.as_millis() as u64, period });
                Ok(Value::Null)
            }
            "alarms.get" => Ok(alarms.get(&name).map_or(Value::Null, |a| alarm_json(&name, a))),
            "alarms.getAll" => Ok(alarms.iter().map(|(name, a)| alarm_json(name, a)).collect()),
            "alarms.clear" => Ok(alarms.remove(&name).is_some().into()),
            "alarms.clearAll" => Ok((!std::mem::take(alarms).is_empty()).into()),
            _ => Err(format!("{call} is not available here.")),
        }
    }

    /// Sends `alarms.onAlarm` for the alarms that are due and sets the next of a repeating one a
    /// period from now. The background page starts for it, if the install has one, and the
    /// popup and options pages that are open hear it too; an alarm the background's queue has no
    /// room for stays due for the next call. The shell does not call this at Lockdown.
    pub fn fire_alarms(&mut self, env: &Env) -> Vec<Out> {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let mut due = Vec::new();
        for (install_id, alarms) in &mut self.alarms {
            let queued = self.pages.get(&(install_id.clone(), PageKind::Background));
            let mut room = match queued {
                _ if !self.installs.get(install_id).is_some_and(|i| i.background) => usize::MAX,
                Some(page) if page.ready => usize::MAX,
                Some(page) => MAX_QUEUED.saturating_sub(page.queue.len()),
                None => MAX_QUEUED - usize::from(self.startup.contains(install_id)),
            };
            alarms.retain(|name, a| {
                if a.at > env.now || room == 0 {
                    return true;
                }
                room -= 1;
                due.push((install_id.clone(), json!({"event": "alarms.onAlarm", "args": [alarm_json(name, a)]}).to_string()));
                let Some(period) = a.period else { return false };
                (a.at, a.scheduled) = (env.now + period, wall + period.as_millis() as u64);
                true
            });
        }
        due.sort();
        let mut out = Vec::new();
        for (install_id, json) in due {
            if self.installs.get(&install_id).is_some_and(|i| i.background) {
                out.extend(self.deliver_to_page(&install_id, PageKind::Background, json.clone(), env.now));
            }
            out.extend(self.to_ready_among(&install_id, &json, &VIEWS));
        }
        out
    }

    /// A call's reply, after the effects it asked for.
    fn finish(&self, sender: &Sender, id: Option<u64>, done: Result<(Value, Vec<Out>), String>) -> Vec<Out> {
        let (result, mut out) = match done {
            Ok((value, out)) => (Ok(value), out),
            Err(e) => (Err(e), Vec::new()),
        };
        out.extend(id.map(|id| self.reply(sender, id, result)));
        out
    }

    /// The tab `id` names (the active tab of the current window for `null`), if the install may
    /// see it and its host is not at Lockdown: the tabs it may change.
    fn find_tab<'e>(&self, install_id: &str, id: &Value, env: &Env<'e>) -> Result<&'e TabInfo, String> {
        let wanted = id.as_u64();
        let found = match id {
            Value::Null => env.tabs.iter().find(|t| t.active && t.current_window),
            _ => env.tabs.iter().find(|t| Some(t.id) == wanted),
        };
        let may = |t: &&TabInfo| t.shown && self.visible(install_id, t, env) && !t.url.as_ref().is_some_and(|u| (env.locked)(u));
        found.filter(may).ok_or_else(|| if id.is_null() { "No active tab can be changed.".to_owned() } else { format!("No tab with id: {id}.") })
    }

    fn update_tab(&mut self, install_id: &str, tab: &Value, props: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let tab = self.find_tab(install_id, tab, env)?;
        let url = match &props["url"] {
            Value::Null => None,
            url => Some(self.checked_url(install_id, "tabs.update", url, env.now)?),
        };
        let active = props["active"].as_bool() == Some(true);
        if active && url.is_none() {
            self.may_navigate(install_id, "tabs.update", env.now)?;
        }
        let mut reply = self.tab_json(install_id, tab, env);
        if active {
            (reply["active"], reply["highlighted"]) = (true.into(), true.into());
        }
        if url.is_some() {
            reply["status"] = "loading".into();
        }
        if let Some(url) = url.as_ref().filter(|_| reply.get("url").is_some()) {
            reply["url"] = url.as_str().into();
        }
        let out = (url.is_some() || active).then_some(Out::UpdateTab { tab: tab.id, url, active });
        Ok((reply, out.into_iter().collect()))
    }

    fn reload_tab(&mut self, install_id: &str, tab: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let tab = self.find_tab(install_id, if tab.is_object() { &Value::Null } else { tab }, env)?;
        if tab.url.as_ref().is_some_and(|u| !engine::tarn_ext::opens_as_tab(u)) {
            return Err("tabs.reload: this tab cannot be reloaded.".to_owned());
        }
        self.may_navigate(install_id, "tabs.reload", env.now)?;
        Ok((Value::Null, vec![Out::ReloadTab(tab.id)]))
    }

    /// All of the tabs or none: every id must be a tab the install may change.
    fn close_tabs(&mut self, install_id: &str, ids: &Value, env: &Env) -> Result<(Value, Vec<Out>), String> {
        let ids = match ids {
            Value::Array(list) => list.as_slice(),
            one => std::slice::from_ref(one),
        };
        if ids.len() > MAX_CLOSED || ids.iter().any(|id| !id.is_u64()) {
            return Err(format!("tabs.remove: \"tabIds\" must be at most {MAX_CLOSED} tab ids."));
        }
        let mut tabs: Vec<TabId> = ids.iter().map(|id| self.find_tab(install_id, id, env).map(|t| t.id)).collect::<Result<_, _>>()?;
        tabs.sort_unstable();
        tabs.dedup();
        if tabs.is_empty() {
            return Ok((Value::Null, Vec::new()));
        }
        self.may_navigate(install_id, "tabs.remove", env.now)?;
        Ok((Value::Null, tabs.into_iter().map(Out::CloseTab).collect()))
    }

    fn create(&mut self, install_id: &str, props: &Value, now: Instant) -> Result<(Value, Vec<Out>), String> {
        let url = self.checked_url(install_id, "tabs.create", &props["url"], now)?;
        let active = props["active"].as_bool().unwrap_or(true);
        Ok((json!({"url": url.as_str(), "active": active}), vec![Out::OpenTab { url, active }]))
    }

    /// Web pages only, through `nav_policy`, never a private-network address (S10); it counts
    /// toward `MAX_OPENED` like every navigation an extension starts.
    fn checked_url(&mut self, install_id: &str, call: &str, url: &Value, now: Instant) -> Result<Url, String> {
        let url = url.as_str().and_then(|u| Url::parse(u).ok()).ok_or_else(|| format!("{call}: \"url\" must be an absolute web address."))?;
        if !engine::tarn_ext::opens_as_tab(&url) {
            return Err(format!("{call}: this address cannot be opened."));
        }
        self.may_navigate(install_id, call, now)?;
        Ok(url)
    }

    /// At most `MAX_OPENED` tabs opened, navigated or reloaded per `OPENED_WINDOW` per install.
    fn may_navigate(&mut self, install_id: &str, call: &str, now: Instant) -> Result<(), String> {
        self.can_navigate(install_id, call, now, self.waiting(install_id))?;
        self.opened.entry(install_id.to_owned()).or_default().push_back(now);
        Ok(())
    }

    /// Whether the install may open one more tab or window at `now`, with `in_flight` more that
    /// the shell has not taken yet counted as opened.
    fn can_navigate(&mut self, install_id: &str, call: &str, now: Instant, in_flight: usize) -> Result<(), String> {
        let opened = self.opened.entry(install_id.to_owned()).or_default();
        while opened.front().is_some_and(|t| now.duration_since(*t) >= OPENED_WINDOW) {
            opened.pop_front();
        }
        if opened.len() + in_flight >= MAX_OPENED {
            return Err(format!("{call}: too many tabs opened or navigated."));
        }
        Ok(())
    }

    fn action_tab(details: &Value, env: &Env) -> Result<Option<TabId>, String> {
        match details.get("tabId") {
            None | Some(Value::Null) => Ok(None),
            Some(t) => Ok(Some(t.as_u64().filter(|t| env.listed().any(|i| i.id == *t)).ok_or("action: no tab with this \"tabId\".")?)),
        }
    }

    fn get_action(&self, install_id: &str, call: &str, details: &Value, env: &Env) -> Result<Value, String> {
        let state = self.action(install_id, Self::action_tab(details, env)?);
        Ok(match call {
            "action.getBadgeText" => state.badge_text.into(),
            "action.getTitle" => state.title.into(),
            "action.isEnabled" => (!state.disabled).into(),
            "action.getBadgeTextColor" => state.badge_text_color.unwrap_or_default().to_vec().into(),
            "action.getPopup" => {
                let installed = self.installs.get(install_id);
                installed.and_then(|i| Some(format!("{}{}", super::resources::base_url(&i.origin_id), i.popup.as_ref()?))).unwrap_or_default().into()
            }
            _ => state.badge_color.unwrap_or_default().to_vec().into(),
        })
    }

    fn set_action(&mut self, install_id: &str, call: &str, details: &Value, env: &Env) -> Result<Value, String> {
        let tab = Self::action_tab(details, env)?;
        if call == "action.setPopup" {
            let popup = details.get("popup").and_then(Value::as_str).ok_or("action.setPopup: \"popup\" is missing.")?;
            if tab.is_some() {
                return Err("action.setPopup: a popup is set for the whole extension.".to_owned());
            }
            let installed = self.installs.get_mut(install_id).ok_or("action.setPopup: the extension is gone.")?;
            let (file, tail) = popup.split_at(popup.find(['?', '#']).unwrap_or(popup.len()));
            let named = super::manifest::package_path(file).filter(|f| tail.len() <= MAX_POPUP_TAIL && super::resources::is_file_inside(&installed.dir, f));
            installed.popup = match (popup.is_empty(), named) {
                (true, _) => None,
                (false, Some(file)) => Some(format!("{file}{tail}")),
                (false, None) => return Err("action.setPopup: \"popup\" must name a file of the package.".to_owned()),
            };
            return Ok(Value::Null);
        }
        let key = (install_id.to_owned(), tab);
        let mut state = self.actions.get(&key).cloned().unwrap_or_else(|| ActionState { title: String::new(), ..self.action(install_id, tab) });
        match call {
            "action.setBadgeText" => {
                let text = details.get("text").and_then(Value::as_str).ok_or("action.setBadgeText: \"text\" is missing.")?;
                let text = crate::theme_fetch::shown(text);
                if text.chars().count() > MAX_BADGE_CHARS {
                    return Err("action.setBadgeText: at most 4 characters.".to_owned());
                }
                state.badge_text = text;
            }
            "action.setBadgeBackgroundColor" => state.badge_color = Some(color(details.get("color")).ok_or("action.setBadgeBackgroundColor: invalid color.")?),
            "action.setBadgeTextColor" => state.badge_text_color = Some(color(details.get("color")).ok_or("action.setBadgeTextColor: invalid color.")?),
            "action.enable" | "action.disable" => state.disabled = call == "action.disable",
            "action.setIcon" => {
                state.icon =
                    icon_paths(details.get("path")).ok_or("action.setIcon: \"path\" must name an icon file of the package; imageData is not supported.")?
            }
            _ => {
                let title = details.get("title").and_then(Value::as_str).ok_or("action.setTitle: \"title\" is missing.")?;
                state.title = crate::theme_fetch::shown(&title.chars().take(MAX_TITLE_CHARS).collect::<String>());
            }
        }
        self.actions.insert(key, state);
        Ok(Value::Null)
    }

    fn load(&mut self, install_id: &str, area: Area, env: &Env) -> Result<(), String> {
        let key = area.key(install_id);
        if !self.storage.contains_key(&key) {
            let kept = match env.store.filter(|_| area.on_disk()) {
                Some(store) => store.extension_storage(self.profile, &key).map_err(|e| e.to_string())?,
                None => Vec::new(),
            };
            self.storage.insert(key, kept.into_iter().collect());
        }
        Ok(())
    }

    fn storage_call(&mut self, sender: &Sender, id: Option<u64>, call: &str, arg: &Value, env: &Env) -> Vec<Out> {
        let install_id = sender.install_id.clone();
        let profile = self.profile;
        let rest = call.strip_prefix("storage.").unwrap_or(call);
        let (area_name, op) = rest.split_once('.').unwrap_or(("local", rest));
        let call = format!("storage.{area_name}.{op}");
        let wanted = |k: &str| match arg {
            Value::Null => true,
            Value::String(s) => s == k,
            Value::Array(a) => a.iter().any(|x| x.as_str() == Some(k)),
            Value::Object(o) => o.contains_key(k),
            _ => false,
        };
        let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
        let area = Area::parse(area_name).filter(|a| *a != Area::Session || matches!(sender.from, From::Page(_)));
        let mut changes: Vec<(String, Option<String>)> = Vec::new();
        let loaded = if area.is_some_and(|a| a != Area::Managed) { Area::KEPT.into_iter().try_for_each(|a| self.load(&install_id, a, env)) } else { Ok(()) };
        let result: Result<Value, String> = match (area, op) {
            (None, _) => Err(format!("{call} is not available here.")),
            (Some(Area::Managed), "get") => Ok(Value::Object(arg.as_object().cloned().unwrap_or_default())),
            (Some(Area::Managed), _) => Err(format!("{call}: this area is read-only.")),
            (Some(_), _) if loaded.is_err() => Err(format!("{call}: the stored items could not be read.")),
            (Some(area), _) => {
                let total: usize = Area::KEPT.iter().filter_map(|a| self.storage.get(&a.key(&install_id))).flatten().map(|(k, v)| k.len() + v.len()).sum();
                let items = self.storage.entry(area.key(&install_id)).or_default();
                match (op, arg) {
                    ("get", _) => {
                        let mut out: Map<String, Value> = arg.as_object().cloned().unwrap_or_default();
                        out.extend(items.iter().filter(|(k, _)| wanted(k)).map(|(k, v)| (k.clone(), parse(v))));
                        Ok(Value::Object(out))
                    }
                    ("getBytesInUse", _) => Ok(items.iter().filter(|(k, _)| wanted(k)).map(|(k, v)| k.len() + v.len()).sum::<usize>().into()),
                    ("set", Value::Object(new)) if new.keys().any(|k| k.len() > MAX_KEY_BYTES) => Err(format!("{call}: a key is longer than 1 KiB.")),
                    ("set", Value::Object(new)) => {
                        changes = new.iter().map(|(k, v)| (k.clone(), Some(v.to_string()))).collect();
                        let after = changes.iter().fold(total, |sum, (k, v)| {
                            let old = items.get(k).map_or(0, |o| k.len() + o.len());
                            sum - old + k.len() + v.as_ref().map_or(0, String::len)
                        });
                        if after > QUOTA_BYTES {
                            changes.clear();
                            Err("QUOTA_BYTES quota exceeded".to_owned())
                        } else {
                            Ok(Value::Null)
                        }
                    }
                    ("set", _) => Err(format!("{call}: items must be an object.")),
                    ("remove", Value::String(_) | Value::Array(_)) | ("clear", _) => {
                        changes = items.keys().filter(|k| op == "clear" || wanted(k)).map(|k| (k.clone(), None)).collect();
                        Ok(Value::Null)
                    }
                    _ => Err(format!("{call} is not available here.")),
                }
            }
        };
        let key = area.map(|a| a.key(&install_id)).unwrap_or_default();
        let saved =
            changes.is_empty() || area.is_some_and(|a| !a.on_disk()) || env.store.is_none_or(|s| s.change_extension_storage(profile, &key, &changes).is_ok());
        let mut diff = Map::new();
        if let (true, Some(items)) = (saved, self.storage.get_mut(&key)) {
            for (k, v) in &changes {
                let old = match v {
                    Some(v) => items.insert(k.clone(), v.clone()),
                    None => items.remove(k),
                };
                if old.as_ref() == v.as_ref() {
                    continue;
                }
                let mut change = Map::new();
                change.extend(old.map(|o| ("oldValue".to_owned(), parse(&o))));
                change.extend(v.as_ref().map(|n| ("newValue".to_owned(), parse(n))));
                diff.insert(k.clone(), Value::Object(change));
            }
        }
        let result = if saved { result } else { Err(format!("storage.{area_name}: the change could not be saved.")) };
        let mut out = Vec::new();
        if !diff.is_empty() {
            let body = json!({"event": "storage.onChanged", "changes": diff, "area": area_name}).to_string();
            if area != Some(Area::Session) {
                out.push(Out::Post { install_id: install_id.clone(), target: Target::AllTabs, json: body.clone() });
            }
            out.extend(self.to_ready_pages(&install_id, &body));
        }
        out.extend(id.map(|id| self.reply(sender, id, result)));
        out
    }
}

fn alarm_json(name: &str, alarm: &Alarm) -> Value {
    let mut out = json!({"name": name, "scheduledTime": alarm.scheduled});
    if let Some(period) = alarm.period {
        out["periodInMinutes"] = (period.as_secs_f64() / 60.).into();
    }
    out
}

fn platform_info() -> Value {
    let os = match std::env::consts::OS {
        "macos" | "ios" => "mac",
        "windows" => "win",
        os => os,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86-64",
        "x86" => "x86-32",
        "aarch64" => "arm64",
        arch => arch,
    };
    json!({"os": os, "arch": arch, "nacl_arch": arch})
}

fn icon_paths(value: Option<&Value>) -> Option<Vec<(u32, String)>> {
    let path = |v: &Value| v.as_str().and_then(super::manifest::package_path);
    match value? {
        Value::Object(sizes) if sizes.len() <= MAX_ICONS => sizes.iter().map(|(size, p)| Some((size.parse().ok()?, path(p)?))).collect(),
        one => Some(vec![(0, path(one)?)]),
    }
}

fn color(value: Option<&Value>) -> Option<[u8; 4]> {
    match value? {
        Value::String(s) => {
            let hex = s.strip_prefix('#')?;
            let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
            match digits.as_slice() {
                [r, g, b] => Some([r * 17, g * 17, b * 17, 255]),
                [r1, r2, g1, g2, b1, b2] => Some([r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2, 255]),
                _ => None,
            }
        }
        Value::Array(parts) if parts.len() == 4 => {
            let v: Vec<u8> = parts.iter().map(|p| p.as_u64().filter(|n| *n <= 255).map(|n| n as u8)).collect::<Option<_>>()?;
            Some([v[0], v[1], v[2], v[3]])
        }
        _ => None,
    }
}
