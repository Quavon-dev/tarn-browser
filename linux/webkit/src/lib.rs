// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod browse;
pub mod data;
pub mod ext;
pub mod extensions;
mod fields;
pub mod filters;
pub mod host;
pub use engine::view_policy as policy;
pub use serde_json;
pub mod power;
mod print;
pub mod processes;
pub mod scratch;
mod scripts;
pub mod session;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::{Rc, Weak};
use std::time::Instant;

use browser_core::page_history;
use browser_core::site::SiteRules;
use engine::nav_policy::{self, GateAction, PopupRule, Site};
use serde_json::{Value as JsonValue, json};
use shield::{Category, ShieldLevel};
use url::Url;
use webkit6::prelude::*;
use webkit6::{
    AuthenticationRequest, AuthenticationScheme, ColorChooserRequest, Credential, CredentialPersistence, Download, FileChooserRequest, FindOptions,
    GeolocationPermissionRequest, LoadEvent, MediaCaptureState, NavigationPolicyDecision, NavigationType, NetworkError, PermissionRequest, PolicyDecisionType,
    PolicyError, PrintOperation, ResponsePolicyDecision, ScriptDialog, ScriptDialogType, SnapshotOptions, SnapshotRegion, UserContentFilter,
    UserContentManager, UserMediaPermissionRequest, WebProcessTerminationReason, WebView, gio, glib,
};

use self::policy::{Burst, Levels, Navigation, PopupTurn, Verdict};
use data::StoreKey;

const FIND_MAX: u32 = 1000;
const SHIFT_MASK: u32 = 1;
const CONTROL_MASK: u32 = 1 << 2;
const SNAPSHOT_WIDTH: i32 = 752;
const HANDOFF_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
static HANDOFFS: std::sync::Mutex<Vec<Handoff>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    static VIEWS: RefCell<Vec<Weak<State>>> = RefCell::default();
    static LAST_INPUT: Cell<Instant> = Cell::new(Instant::now());
    static WATCHED: RefCell<Vec<gtk::glib::WeakRef<gtk::Window>>> = RefCell::default();
    static PARKED: RefCell<Vec<(u64, Rc<State>)>> = RefCell::default();
}

pub fn input_idle() -> std::time::Duration {
    LAST_INPUT.get().elapsed()
}

fn watch_input(web: &WebView) {
    use gtk::gdk::EventType;
    let Some(window) = web.root().and_downcast::<gtk::Window>() else { return };
    let new = WATCHED.with_borrow_mut(|watched| {
        watched.retain(|w| w.upgrade().is_some());
        let new = !watched.iter().any(|w| w.upgrade().as_ref() == Some(&window));
        if new {
            watched.push(window.downgrade());
        }
        new
    });
    if !new {
        return;
    }
    let input = gtk::EventControllerLegacy::new();
    input.set_propagation_phase(gtk::PropagationPhase::Capture);
    input.connect_event(|_, event| {
        if matches!(event.event_type(), EventType::KeyPress | EventType::ButtonPress | EventType::Scroll | EventType::TouchBegin | EventType::TouchUpdate) {
            LAST_INPUT.set(Instant::now());
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(input);
}

enum Pending {
    Dialog(ScriptDialog),
    Permission(PermissionRequest),
    Credentials(AuthenticationRequest),
    Resend(webkit6::PolicyDecision, Box<dyn FnOnce()>),
    Colour(fields::Colour),
}

#[derive(Clone, PartialEq)]
struct Build {
    key: StoreKey,
    level: ShieldLevel,
    lists: Vec<String>,
}

/// Who hears a view's events (`docs/shared-core.md` §1), by name.
pub type Listener = Rc<dyn Fn(&str, JsonValue)>;

/// Where a hidden view's events go instead of a listener.
type Sink = fn(&State, &str, &JsonValue);

#[derive(Default)]
struct State {
    listener: RefCell<Option<Listener>>,
    container: Option<gtk::Box>,
    adopted: Cell<bool>,
    view: RefCell<Option<WebView>>,
    built: RefCell<Option<Build>>,
    tab: RefCell<String>,
    profile: RefCell<String>,
    level: Cell<ShieldLevel>,
    inspectable: Cell<bool>,
    levels: RefCell<Levels>,
    lists: RefCell<Vec<String>>,
    rules: SiteRules,
    unfiltered: Cell<bool>,
    main_pending: Cell<bool>,
    load: RefCell<Option<(String, u64)>>,
    loaded_seq: Cell<Option<u64>>,
    shell_url: RefCell<Option<String>>,
    shell_file: Cell<bool>,
    opened_files: RefCell<std::collections::HashSet<String>>,
    link_url: RefCell<Option<String>>,
    load_link: Cell<bool>,
    /// The page whose link the first load is, where the shell knows it.
    load_from: RefCell<Option<Url>>,
    load_file: Cell<bool>,
    upgraded: RefCell<Option<(String, bool, bool)>>,
    user_step: Cell<bool>,
    posted: RefCell<Option<Url>>,
    page: RefCell<Option<Url>>,
    failed: Cell<bool>,
    scheduled: Cell<bool>,
    silenced: Cell<bool>,
    commits: Cell<u64>,
    /// The shell shows cards over pages, which then start nothing (`cards`).
    cards: Cell<bool>,
    waiting: RefCell<nav_policy::UserLoad>,
    printing: Cell<bool>,
    /// The files the shell let go over the page, which WebKit opens where the page takes none.
    dropped: RefCell<Vec<String>>,
    /// Its last print dialog was cancelled, so its own script opens none until the page is used or left.
    print_refused: Cell<bool>,
    prompts: RefCell<HashMap<u64, Pending>>,
    next_prompt: Cell<u64>,
    files: fields::Files,
    bursts: RefCell<Rc<Bursts>>,
    turn: Cell<PopupTurn>,
    /// Enter and Space go to a field, so they open nothing (`typing`).
    typing: Cell<bool>,
    /// A held key repeats without a release between.
    held: Cell<bool>,
    /// The shell takes over the views of the windows its pages open (`openers`).
    openers: Cell<bool>,
    /// Shared by a page and the windows opened from it, which run in its process: the views of the closed ones.
    family: RefCell<Rc<RefCell<Vec<WebView>>>>,
    /// This view is such a window.
    opened: Cell<bool>,
    /// What a window a page opened said before the shell took it over.
    early: RefCell<Option<Early>>,
    /// The address a window a page opened was let through for, until its first navigation.
    opening: RefCell<Option<Url>>,
    download_burst: RefCell<Burst>,
    download_notices: RefCell<Burst>,
    auth_failures: RefCell<HashMap<String, u32>>,
    find_text: RefCell<String>,
    zoom: Cell<f64>,
    muted: Cell<bool>,
    gestures: Cell<bool>,
    content: RefCell<Option<UserContentManager>>,
    style_script: RefCell<Option<webkit6::UserScript>>,
    site_scripts: RefCell<Vec<(String, String)>>,
    site_script_scripts: RefCell<Vec<webkit6::UserScript>>,
    page_scripts: RefCell<Vec<webkit6::UserScript>>,
    ext: ext::Ext,
    styles: RefCell<Vec<(String, String)>>,
    theme_styles: RefCell<Vec<(String, String)>>,
    zaps: RefCell<Vec<(String, String)>>,
    zap_filter: RefCell<Option<String>>,
    sort_downloads: Cell<bool>,
    youtube: Cell<bool>,
    /// The commands a selection's menu offers after Ask Assistant about Selection; none hides both.
    assistant_menu: RefCell<Option<Vec<String>>>,
    /// What the entry that searches the web for a selection says; none hides it.
    search_menu: RefCell<Option<String>>,
    /// Whether the menu offers Zap Element.
    page_entries: Cell<bool>,
    /// What the tab's extensions add to its context menu (`extensionMenu`).
    extension_menu: RefCell<browser_core::tarn_ext::router::PageMenu>,
    processes: RefCell<std::collections::HashSet<i32>>,
    process: Cell<Option<i32>>,
    /// The sites an AI agent lets page-started navigations of a tab it controls reach; `None` is no gate.
    agent_sites: RefCell<Option<HashSet<String>>>,
    /// The page's load has begun and shows nothing yet.
    starting: Cell<bool>,
    /// The shell's own load until it shows, where `agent_sites` never let it through: the user's.
    own_load: RefCell<Option<Url>>,
    /// The view belongs to an AI agent's window, where no extension runs (`extensions` false).
    no_extensions: Cell<bool>,
    /// The redirect an extension's sign-in window stops at; `None` outside one.
    auth_redirect: RefCell<Option<String>>,
    opener: RefCell<Option<Url>>,
    sink: Cell<Option<Sink>>,
    #[cfg(test)]
    events: RefCell<Vec<(String, JsonValue)>>,
}

type Early = Rc<RefCell<Vec<(String, JsonValue)>>>;

#[derive(Default)]
struct Bursts {
    prompts: RefCell<Burst>,
    popups: RefCell<VecDeque<Instant>>,
    popup_notices: RefCell<Burst>,
}

/// Whether a shell with cards answers the event with one over the page, as `engine::Event::covers` says.
pub fn covers(name: &str, data: &JsonValue) -> bool {
    match name {
        "failed" | "certificate_error" => true,
        "blocked" => {
            let refused = data["reason"] == "https_only" && data["user"] == true;
            data["popup"] != true && (refused || data["category"].is_string())
        }
        _ => false,
    }
}

impl State {
    fn emit(&self, name: &str, data: JsonValue) {
        if self.cards.get() && covers(name, &data) {
            self.waiting.borrow_mut().cover(true);
        }
        if cfg!(debug_assertions) && std::env::var_os("TARN_LOG_EVENTS").is_some() {
            eprintln!("[tarn] event {name} {data}");
        }
        #[cfg(test)]
        self.events.borrow_mut().push((name.to_owned(), data.clone()));
        if let Some(sink) = self.sink.get() {
            sink(self, name, &data);
        }
        let listener = self.listener.borrow().clone();
        if let Some(listener) = listener {
            listener(name, data);
        }
    }

    fn shielded(&self, kind: &str, url: &str) {
        self.emit("shielded", json!({ "kind": kind, "url": url }));
    }

    fn note_processes(&self) {
        *self.processes.borrow_mut() = processes::web_processes(std::path::Path::new("/proc"), std::process::id() as i32);
    }

    fn claim_process(&self) {
        let now = processes::web_processes(std::path::Path::new("/proc"), std::process::id() as i32);
        let new: Vec<i32> = now.difference(&self.processes.borrow()).copied().collect();
        *self.processes.borrow_mut() = now;
        if let [pid] = new[..]
            && self.process.replace(Some(pid)) != Some(pid)
        {
            self.emit("process", json!({ "pid": pid }));
        }
    }

    fn container(&self) -> &gtk::Box {
        self.container.as_ref().expect("made in new")
    }

    fn web(&self) -> Option<WebView> {
        self.view.borrow().clone()
    }

    fn page_state(&self, web: &WebView) -> JsonValue {
        json!({
            "url": web.uri().map(|u| u.to_string()).unwrap_or_default(),
            "title": policy::title(&web.title().unwrap_or_default()),
            "canGoBack": web.can_go_back(),
            "canGoForward": web.can_go_forward(),
        })
    }

    fn admit_prompt(&self) -> bool {
        self.bursts.borrow().prompts.borrow_mut().admit(policy::PROMPT_BURST, Instant::now())
    }

    /// Uses up the click or key that may open one pop-up; `chosen` for a link the user opened from the page's menu.
    fn admit_popup(&self, chosen: bool) -> bool {
        let lockdown = self.asking_page().is_some_and(|p| self.levels.borrow().level(&p) == ShieldLevel::Lockdown);
        let burst_only = chosen || lockdown || self.level.get() == ShieldLevel::Lockdown || self.agent_sites.borrow().is_some();
        let mut turn = if chosen { PopupTurn::Spent } else { self.turn.take() };
        turn.admit(burst_only, &mut self.bursts.borrow().popups.borrow_mut(), Instant::now())
    }

    fn admit_popup_notice(&self) -> bool {
        self.bursts.borrow().popup_notices.borrow_mut().admit(1, Instant::now())
    }

    fn site(&self, url: &Url) -> Site {
        filters::site(self.levels.borrow().level(url), &self.rules, url)
    }

    fn listed(&self, url: &str, category: Category) {
        self.main_pending.set(false);
        self.emit("blocked", json!({ "url": url, "reason": "listed", "category": category.as_str() }));
    }

    /// The page whose word counts here: a blank one speaks for the page that opened it.
    fn asking_page(&self) -> Option<Url> {
        let page = self.page.borrow().clone();
        page.as_ref().filter(|p| p.scheme() != "about").cloned().or_else(|| self.load_from.borrow().clone()).or(page)
    }

    fn origin(&self) -> String {
        self.asking_page().as_ref().and_then(policy::origin).unwrap_or_default()
    }

    fn decline_all(&self) {
        for (_, pending) in self.prompts.borrow_mut().drain() {
            decline(pending);
        }
        self.files.decline();
    }

    fn drop_view(&self) {
        self.decline_all();
        ext::detach(self);
        self.style_script.replace(None);
        self.site_script_scripts.take();
        self.page_scripts.take();
        self.content.replace(None);
        if let Some(old) = self.view.replace(None) {
            old.stop_loading();
            if old.parent().is_some() {
                self.container().remove(&old);
            }
            WebViewExt::network_session(&old).into_iter().for_each(session::end_closed_pages);
            let family = self.family.take();
            if self.opened.take() {
                // WebKitGTK never lets go of a view `create` returned, so its page would run on. With its
                // scripts on, the page could cancel the blank load by navigating again and again.
                old.set_settings(&webkit6::Settings::builder().enable_javascript(false).build());
                old.load_uri("about:blank");
                family.borrow_mut().push(old);
            }
            if Rc::strong_count(&family) == 1 {
                family.take().iter().for_each(WebView::terminate_web_process);
            }
        }
    }
}

impl session::DownloadSink for State {
    fn tab(&self) -> String {
        self.tab.borrow().clone()
    }

    fn admit_download(&self, now: Instant) -> bool {
        self.download_burst.borrow_mut().admit(policy::DOWNLOAD_BURST, now)
    }

    fn showed_page(&self) -> bool {
        self.commits.get() > 0
    }

    fn sort_downloads(&self) -> bool {
        self.sort_downloads.get()
    }

    fn page(&self) -> Option<Url> {
        self.page.borrow().clone()
    }

    fn malware(&self) -> Option<std::sync::Arc<shield::domains::DomainSet>> {
        self.lists.borrow().iter().any(|l| l == "malware").then(filters::malware).flatten()
    }
}

fn decline(pending: Pending) {
    match pending {
        Pending::Dialog(dialog) => {
            if matches!(dialog.dialog_type(), ScriptDialogType::Confirm | ScriptDialogType::BeforeUnloadConfirm) {
                dialog.confirm_set_confirmed(false);
            }
            dialog.close();
        }
        Pending::Permission(request) => request.deny(),
        Pending::Credentials(request) => request.cancel(),
        Pending::Resend(decision, _) => decision.ignore(),
        Pending::Colour(colour) => colour.end(),
    }
}

pub fn adopt_download(download: &Download) {
    let owner = download.web_view();
    if owner.as_ref().is_some_and(|view| session::adopt_fetched(download, view)) {
        return;
    }
    let state = VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).find(|s| owner.is_some() && s.web() == owner));
    let url = download.request().and_then(|r| r.uri()).and_then(|u| Url::parse(&u).ok());
    let response = owner.and_then(|view| view.main_resource()).and_then(|r| r.response());
    let shown = response.as_ref().and_then(|r| r.mime_type());
    let pdf = url.as_ref().is_some_and(from_pdf_viewer);
    match state {
        Some(_) if pdf && shown.as_deref() != Some("application/pdf") => download.cancel(),
        Some(state) if state.opener.borrow().is_none() && !url.is_some_and(|u| refuses_download(&state, &u)) => {
            let name = response.filter(|_| pdf).map(|r| {
                let page = r.uri().and_then(|u| Url::parse(&u).ok());
                engine::downloads::shown_pdf_name(r.suggested_filename().as_deref(), page.as_ref())
            });
            session::track(download, &*state, None, name)
        }
        _ => download.cancel(),
    }
}

/// The save button of WebKit's PDF viewer, which also shows a PDF in a frame; as on macOS only a
/// PDF shown as the page itself is saved, since downloads come from the main frame only (S11).
fn from_pdf_viewer(url: &Url) -> bool {
    url.scheme() == "blob" && url.path().starts_with("webkit-pdfjs-viewer:")
}

/// A domain set the user did not let through names the download's address.
fn refuses_download(state: &State, url: &Url) -> bool {
    nav_policy::gate(state.site(url).blocked, false, false, true) == GateAction::Cancel
}

fn sets_changed() {
    let views: Vec<Rc<State>> = VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).collect());
    for state in views {
        let Some(url) = state.page.borrow().clone() else { continue };
        if let Some(category) = state.site(&url).blocked.filter(|c| c.warns()) {
            if let Some(web) = state.web() {
                web.stop_loading();
            }
            state.listed(url.as_str(), category);
        }
    }
}

fn schedule(state: &Rc<State>) {
    if state.scheduled.replace(true) {
        return;
    }
    let weak = Rc::downgrade(state);
    glib::idle_add_local_once(move || {
        if let Some(state) = weak.upgrade() {
            state.scheduled.set(false);
            apply(&state);
        }
    });
}

fn apply(state: &Rc<State>) {
    let Some(key) = StoreKey::parse(&state.profile.borrow()) else {
        state.drop_view();
        *state.built.borrow_mut() = None;
        return state.emit("failed", json!({ "url": "", "message": "This profile's data store is not valid." }));
    };
    let unfiltered = state.unfiltered.get();
    let youtube = state.youtube.get().then(|| shield::groups::YOUTUBE_GROUP.to_owned());
    let lists = state.lists.borrow().iter().cloned().chain(youtube).filter(|g| !unfiltered || !shield::groups::pausable(g)).collect();
    let level = state.level.get();
    let wanted = Build { key, level, lists };
    if state.built.borrow().as_ref() == Some(&wanted) {
        if state.web().is_some() {
            load(state, None);
        }
        return;
    }
    let current = state.page.borrow().as_ref().map(Url::to_string);
    state.drop_view();
    *state.built.borrow_mut() = Some(wanted.clone());
    let weak = Rc::downgrade(state);
    filters::with_filters(wanted.level, wanted.lists.clone(), move |result| {
        let Some(state) = weak.upgrade() else { return };
        if state.built.borrow().as_ref() != Some(&wanted) {
            return;
        }
        match result {
            Ok(filters) => {
                engine::startup::mark("filter lists attached");
                build(&state, &wanted, &filters, None);
                load(&state, current);
            }
            Err(e) => {
                *state.built.borrow_mut() = None;
                state.emit("failed", json!({ "url": "", "message": format!("Shield rules did not compile: {e}") }));
            }
        }
    });
}

fn inspectable(state: &State, level: ShieldLevel) -> bool {
    state.inspectable.get() && level != ShieldLevel::Lockdown
}

/// `opener`: the view whose page opens this one as a window, in its process and store.
fn build(state: &Rc<State>, wanted: &Build, filters: &[UserContentFilter], opener: Option<&WebView>) {
    let view = match opener {
        Some(opener) => WebView::builder().related_view(opener),
        None => {
            let Some(session) = session::acquire(&wanted.key) else {
                *state.built.borrow_mut() = None;
                return state.emit("failed", json!({ "url": "", "message": "The profile's data store could not be opened." }));
            };
            WebView::builder().network_session(&session)
        }
    };
    let content = UserContentManager::new();
    filters.iter().for_each(|f| content.add_filter(f));
    scripts::apply_styles(state, &content);
    scripts::apply_page_scripts(state, &content);
    scripts::apply_site_scripts(state, &content);
    *state.content.borrow_mut() = Some(content.clone());
    *state.zap_filter.borrow_mut() = None;
    apply_zaps(state);
    ext::attach(state);
    let web = view.user_content_manager(&content).build();
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_javascript(wanted.level.policy().javascript);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_enable_developer_extras(inspectable(state, wanted.level));
    }
    let weak = Rc::downgrade(state);
    web.connect_map(move |web| {
        swipes(web, weak.upgrade().is_some_and(|s| s.gestures.get()));
        watch_input(web);
    });
    web.connect_unmap(move |web| swipes(web, false));
    web.set_hexpand(true);
    web.set_vexpand(true);
    if state.zoom.get() > 0.0 {
        web.set_zoom_level(state.zoom.get());
    }
    web.set_is_muted(state.muted.get());
    connect(state, &web);
    state.note_processes();
    attach_when_sized(state, &web);
    *state.view.borrow_mut() = Some(web);
}

fn swipes(web: &WebView, on: bool) {
    WebViewExt::settings(web).into_iter().for_each(|s| s.set_enable_back_forward_navigation_gestures(on));
}

fn attach_when_sized(state: &Rc<State>, web: &WebView) {
    let weak = Rc::downgrade(state);
    let web = web.clone();
    state.container().add_tick_callback(move |container, _| {
        let current = weak.upgrade().is_some_and(|s| s.web().as_ref() == Some(&web));
        if current && (container.width() == 0 || container.height() == 0) {
            return glib::ControlFlow::Continue;
        }
        if current {
            container.append(&web);
        }
        glib::ControlFlow::Break
    });
}

fn swap_group(name: &str, old: &[UserContentFilter], new: &[UserContentFilter]) {
    let views: Vec<Rc<State>> = VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).collect());
    for state in views {
        let uses = state.built.borrow().as_ref().is_some_and(|b| b.lists.iter().any(|l| l == name));
        let Some(content) = state.content.borrow().clone().filter(|_| uses) else { continue };
        old.iter().filter_map(UserContentFilter::identifier).for_each(|id| content.remove_filter_by_id(&id));
        new.iter().for_each(|f| content.add_filter(f));
    }
}

fn apply_zaps(state: &Rc<State>) {
    let Some(content) = state.content.borrow().clone() else { return };
    let zaps: Vec<(String, String)> = scripts::unlocked(state, &state.zaps.borrow()).cloned().collect();
    let json = shield::lists::compile_zaps(zaps.iter().map(|(h, s)| (h.as_str(), s.as_str())));
    let id = json.as_ref().map(|j| format!("tarn-zaps-{}", &shield::groups::hex(shield::lists::fingerprint(&[j]))[..16]));
    if *state.zap_filter.borrow() == id {
        return;
    }
    if let Some(old) = state.zap_filter.replace(id.clone()) {
        content.remove_filter_by_id(&old);
    }
    let (Some(json), Some(id)) = (json, id) else { return };
    let weak = Rc::downgrade(state);
    filters::compile_one(id.clone(), json, move |filter| {
        let (Some(state), Some(filter)) = (weak.upgrade(), filter) else { return };
        if *state.zap_filter.borrow() == Some(id)
            && let Some(content) = state.content.borrow().as_ref()
        {
            content.add_filter(&filter);
        }
    });
}

/// The back (`true`) or forward list, nearest page first, up to the first entry without an address.
fn history_list(web: &WebView, back: bool) -> Vec<engine::view_policy::HistoryItem> {
    let Some(list) = web.back_forward_list() else { return Vec::new() };
    let step = if back { -1 } else { 1 };
    (1..)
        .map_while(|n| list.nth_item(step * n))
        .take(page_history::MAX_SHOWN)
        .map_while(|item| {
            Some(engine::view_policy::HistoryItem { url: Url::parse(&item.uri()?).ok()?, title: item.title().map(|t| t.to_string()).unwrap_or_default() })
        })
        .collect()
}

/// Stops the page, and the shell's load still held for the extensions' rules with it.
fn stop(state: &State, web: &webkit6::WebView) {
    state.ext.waiting_load.take();
    if let Some((_, seq)) = state.load.borrow().clone() {
        state.loaded_seq.set(Some(seq));
    }
    web.stop_loading();
}

fn load(state: &Rc<State>, current: Option<String>) {
    let Some(web) = state.web() else { return };
    if ext::waits(state) {
        let mut waiting = state.ext.waiting_load.borrow_mut();
        if current.is_some() || waiting.is_none() {
            *waiting = Some(current);
        }
        return;
    }
    let wanted = state.load.borrow().clone();
    let (target, file) = match wanted {
        Some((url, seq)) if state.loaded_seq.get() != Some(seq) => {
            state.loaded_seq.set(Some(seq));
            *state.link_url.borrow_mut() = state.load_link.get().then(|| url.clone());
            (Some(url), state.load_file.get())
        }
        _ => {
            let opened = current.as_ref().is_some_and(|c| state.opened_files.borrow().contains(c));
            (current, opened)
        }
    };
    let Some(target) = target else { return };
    let Ok(url) = Url::parse(&target) else {
        return state.emit("blocked", json!({ "url": target, "reason": "nav_policy" }));
    };
    if let GateAction::Warn(category) | GateAction::Notice(category) = nav_policy::gate(state.site(&url).blocked, true, true, false) {
        return state.listed(url.as_str(), category);
    }
    state.silenced.set(false);
    *state.shell_url.borrow_mut() = Some(url.to_string());
    state.shell_file.set(file);
    state.waiting.borrow_mut().cover(false);
    if file && url.scheme() == "file" {
        state.opened_files.borrow_mut().insert(url.to_string());
    }
    web.load_uri(url.as_str());
}

fn navigation_uri(decision: &webkit6::PolicyDecision) -> Option<(webkit6::NavigationAction, String)> {
    let action = decision.downcast_ref::<NavigationPolicyDecision>()?.navigation_action()?;
    let uri = action.request()?.uri()?.to_string();
    Some((action, uri))
}

/// A dropped view goes nowhere but to the blank page `drop_view` sends it to.
fn decide_dropped(decision: &webkit6::PolicyDecision, kind: PolicyDecisionType) -> bool {
    if kind == PolicyDecisionType::NavigationAction && navigation_uri(decision).is_some_and(|(_, uri)| uri == "about:blank") {
        decision.use_();
    } else {
        decision.ignore();
    }
    true
}

fn decide(state: &Rc<State>, web: &WebView, decision: &webkit6::PolicyDecision, kind: PolicyDecisionType) -> bool {
    match kind {
        PolicyDecisionType::NavigationAction => decide_navigation(state, web, decision),
        PolicyDecisionType::NewWindowAction => {
            let Some((action, uri)) = navigation_uri(decision) else {
                decision.ignore();
                return true;
            };
            let plain = action.mouse_button() != 2 && action.modifiers() & (SHIFT_MASK | CONTROL_MASK) == 0;
            // WebKit gives a window its opener's scripts and rules for good, so a link in a blank one,
            // which has no opener to keep, opens as a tab of its own.
            let blank = is_link(&action) && action.frame_name().is_some_and(|name| name.eq_ignore_ascii_case("_blank"));
            if state.openers.get() && plain && !blank {
                // `create` judges it, with the form it may send and the page that opened it.
                decision.use_();
                return true;
            }
            open_popup(state, &uri, action.is_user_gesture(), is_link(&action), By::Page, is_peek(&action), false);
            decision.ignore();
            true
        }
        PolicyDecisionType::Response => decide_response(state, decision),
        _ => false,
    }
}

fn decide_response(state: &State, decision: &webkit6::PolicyDecision) -> bool {
    let Some(response) = decision.downcast_ref::<ResponsePolicyDecision>() else { return false };
    let attachment = response
        .response()
        .and_then(|r| r.http_headers())
        .and_then(|h| h.one("Content-Disposition"))
        .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("attachment"));
    match (attachment || !response.is_mime_type_supported(), response.is_main_frame_main_resource()) {
        (false, _) => ext::hold(state, response),
        (true, true) if state.opener.borrow().is_none() => {
            decision.download();
            true
        }
        (true, main) => {
            if main && state.opener.borrow().is_some() {
                let url = response.request().and_then(|r| r.uri()).unwrap_or_default();
                state.emit("blocked", json!({ "url": url.as_str(), "reason": "download" }));
            } else if !main && state.opener.borrow().is_none() && state.download_notices.borrow_mut().admit(1, Instant::now()) {
                session::refuse(&state.tab.borrow(), nav_policy::FRAME_DOWNLOAD_BLOCKED, false);
            }
            decision.ignore();
            true
        }
    }
}

fn is_link(action: &webkit6::NavigationAction) -> bool {
    action.navigation_type() == NavigationType::LinkClicked
}

fn is_peek(action: &webkit6::NavigationAction) -> bool {
    is_link(action) && action.mouse_button() != 2 && action.modifiers() & SHIFT_MASK != 0 && action.modifiers() & CONTROL_MASK == 0
}

/// WebKit's Open Link in New Window opens a tab, so it says so, and Open Link in Split View
/// follows it, through the same pop-up checks.
fn link_menu(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu, hit: &webkit6::HitTestResult) {
    use webkit6::{ContextMenuAction, ContextMenuItem};
    let Some(link) = hit.link_uri().filter(|_| hit.context_is_link()).map(|u| u.to_string()) else { return };
    let items = menu.items();
    let Some(at) = items.iter().position(|item| item.stock_action() == ContextMenuAction::OpenLinkInNewWindow) else { return };
    menu.remove(&items[at]);
    for (ix, (name, label, split)) in
        [("open-link-in-new-tab", "Open Link in New Tab", false), ("open-link-in-split-view", "Open Link in Split View", true)].into_iter().enumerate()
    {
        let (action, state, link) = (gio::SimpleAction::new(name, None), state.clone(), link.clone());
        action.connect_activate(move |_, _| {
            if let Some(s) = state.upgrade() {
                open_popup(&s, &link, true, true, By::Menu, false, split);
            }
        });
        menu.insert(&ContextMenuItem::from_gaction(&action, label, None), (at + ix) as i32);
    }
}

/// The tab's extension entries after a separator, a submenu per extension. WebKitGTK reports no
/// frame and does not tell audio from video, which it reports as video; a selection's text is read
/// once an entry is chosen.
fn extension_menu_items(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu, hit: &webkit6::HitTestResult) {
    use engine::tarn_ext::{MenuContext, MenuKind, has_children, menu_choices};
    use webkit6::{ContextMenu, ContextMenuItem};
    let Some(s) = state.upgrade().filter(|s| !scripts::locked(s)) else { return };
    let url = |u: Option<glib::GString>| u.and_then(|u| Url::parse(&u).ok());
    let media = url(hit.media_uri()).filter(|_| hit.context_is_media()).map(|u| (u, "video"));
    let ctx = MenuContext {
        page: s.page.borrow().clone(),
        frame: None,
        link: url(hit.link_uri()).filter(|_| hit.context_is_link()),
        src: media.or_else(|| url(hit.image_uri()).filter(|_| hit.context_is_image()).map(|u| (u, "image"))),
        selection: hit.context_is_selection().then(String::new),
        editable: hit.context_is_editable(),
    };
    let groups = s.extension_menu.borrow().entries(&ctx);
    if groups.is_empty() {
        return;
    }
    let choices = menu_choices(&groups);
    menu.append(&ContextMenuItem::new_separator());
    let mut index = 0;
    for (_, name, entries) in &groups {
        let top = ContextMenu::new();
        let mut open = vec![top.clone()];
        for (at, entry) in entries.iter().enumerate() {
            let this = index;
            index += 1;
            open.truncate(entry.depth + 1);
            let Some(parent) = open.last().cloned() else { continue };
            if entry.kind == MenuKind::Separator {
                parent.append(&ContextMenuItem::new_separator());
                continue;
            }
            if has_children(entries, at) {
                let sub = ContextMenu::new();
                parent.append(&ContextMenuItem::with_submenu(&entry.title, &sub));
                open.push(sub);
                continue;
            }
            let action_name = format!("extension-menu-{this}");
            let action = match entry.kind {
                MenuKind::Checkbox | MenuKind::Radio => gio::SimpleAction::new_stateful(&action_name, None, &entry.checked.to_variant()),
                _ => gio::SimpleAction::new(&action_name, None),
            };
            action.set_enabled(entry.enabled);
            let (state, (install_id, id), ctx) = (state.clone(), choices[this].clone(), ctx.clone());
            action.connect_activate(move |_, _| {
                if let Some(s) = state.upgrade() {
                    scripts::extension_menu(&s, install_id.clone(), id.clone(), ctx.clone());
                }
            });
            parent.append(&ContextMenuItem::from_gaction(&action, &entry.title, None));
        }
        menu.append(&ContextMenuItem::with_submenu(name, &top));
    }
}

fn snippet_menu_item(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu, hit: &webkit6::HitTestResult) {
    if !hit.context_is_editable() || state.upgrade().is_none_or(|s| scripts::locked(&s)) {
        return;
    }
    let action = gio::SimpleAction::new("insert-snippet", None);
    let state = state.clone();
    action.connect_activate(move |_, _| {
        if let Some(s) = state.upgrade() {
            s.emit("insertSnippet", JsonValue::Null);
        }
    });
    menu.append(&webkit6::ContextMenuItem::new_separator());
    menu.append(&webkit6::ContextMenuItem::from_gaction(&action, "Insert Snippet\u{2026}", None));
}

fn zap_menu_item(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu) {
    if state.upgrade().is_none_or(|s| !s.page_entries.get() || scripts::locked(&s)) {
        return;
    }
    let action = gio::SimpleAction::new("zap-element", None);
    let state = state.clone();
    action.connect_activate(move |_, _| {
        if let Some(s) = state.upgrade() {
            s.emit("zapElement", JsonValue::Null);
        }
    });
    menu.append(&webkit6::ContextMenuItem::new_separator());
    menu.append(&webkit6::ContextMenuItem::from_gaction(&action, engine::view_policy::ZAP_ELEMENT, None));
}

fn search_menu_item(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu, hit: &webkit6::HitTestResult) {
    let Some(label) = state.upgrade().filter(|_| hit.context_is_selection()).and_then(|s| s.search_menu.borrow().clone()) else { return };
    let action = gio::SimpleAction::new("search-selection", None);
    let state = state.clone();
    action.connect_activate(move |_, _| {
        if let Some(s) = state.upgrade() {
            s.emit("searchSelection", JsonValue::Null);
        }
    });
    menu.append(&webkit6::ContextMenuItem::new_separator());
    menu.append(&webkit6::ContextMenuItem::from_gaction(&action, &label, None));
}

fn assistant_menu_items(state: &std::rc::Weak<State>, menu: &webkit6::ContextMenu, hit: &webkit6::HitTestResult) {
    use webkit6::{ContextMenu, ContextMenuItem};
    let Some(s) = state.upgrade().filter(|_| hit.context_is_selection()) else { return };
    let Some(commands) = s.assistant_menu.borrow().clone() else { return };
    let item = |name: &str, label: &str, command: Option<String>| {
        let action = gio::SimpleAction::new(name, None);
        let state = state.clone();
        action.connect_activate(move |_, _| {
            if let Some(s) = state.upgrade() {
                scripts::ask_selection(&s, command.clone());
            }
        });
        ContextMenuItem::from_gaction(&action, label, None)
    };
    menu.append(&ContextMenuItem::new_separator());
    menu.append(&item("ask-assistant", engine::view_policy::ASK_SELECTION, None));
    if !commands.is_empty() {
        let sub = ContextMenu::new();
        for (ix, name) in commands.into_iter().enumerate() {
            sub.append(&item(&format!("ask-assistant-{ix}"), &name, Some(name.clone())));
        }
        menu.append(&ContextMenuItem::with_submenu(engine::view_policy::ASSISTANT_COMMANDS, &sub));
    }
}

/// Who opens a link in a new tab. A window the page opens and a link chosen from its menu are judged
/// by its site's pop-up rule and the domain sets at once; one the user opens with a modifier or the
/// middle button is judged when its tab loads it, but uses the click up, since WebKitGTK does not
/// tell it from one a script made.
#[derive(Clone, Copy, PartialEq)]
enum By {
    Page,
    Menu,
    Click,
}

/// `split` puts the tab beside the page in split view.
fn open_popup(state: &Rc<State>, uri: &str, gesture: bool, link: bool, by: By, peek: bool, split: bool) {
    let Ok(url) = Url::parse(uri) else { return };
    if popup_opens(state, &url, gesture, by) {
        state.emit(if peek { "peek" } else { "popup" }, json!({ "url": url.as_str(), "link": link, "split": split }))
    }
}

/// Whether `url` may open in a window of its own now; the shell hears why not.
fn popup_opens(state: &Rc<State>, url: &Url, gesture: bool, by: By) -> bool {
    let page = state.asking_page();
    match policy::popup(&state.levels.borrow(), state.level.get(), url, page.as_ref()) {
        Verdict::Allow { .. } if gesture && by != By::Click && !nav_policy::popup_allowed(opener(state, page.as_ref()), Some(state.site(url))) => {
            state.emit("blocked", json!({ "url": url.as_str(), "reason": "shield", "popup": true }))
        }
        Verdict::Allow { .. } if gesture && state.admit_popup(by == By::Menu) => return true,
        Verdict::Allow { .. } if gesture && state.admit_popup_notice() => {
            state.emit("blocked", json!({ "url": url.as_str(), "reason": "popup_limit", "popup": true }))
        }
        // WebKitGTK does not say which frame opened a window, so the question names none.
        Verdict::External if gesture && state.admit_prompt() => state.emit("external", json!({ "url": url.as_str(), "origin": "" })),
        Verdict::Blocked(reason) => {
            state.emit("blocked", json!({ "url": url.as_str(), "reason": reason, "popup": true, "clicked": gesture && by == By::Click }))
        }
        Verdict::Allow { .. } if !gesture => state.shielded("popup", url.as_str()),
        _ => {}
    }
    false
}

/// `create`: with `openers` the window's own view, which keeps `window.opener` where the page did not
/// refuse it; the shell takes it over by its number (`take_popup`) or ends it (`drop_popup`).
fn create(state: &Rc<State>, web: &WebView, action: &webkit6::NavigationAction) -> Option<gtk::Widget> {
    let uri = action.request().and_then(|r| r.uri()).filter(|u| !u.is_empty());
    let url = Url::parse(uri.as_deref().unwrap_or("about:blank")).ok()?;
    if !popup_opens(state, &url, action.is_user_gesture(), By::Page) {
        return None;
    }
    let (link, peek) = (is_link(action), is_peek(action));
    let opened = if state.openers.get() && !peek { popup_view(state, web, &url) } else { None };
    let mut data = json!({ "url": url.as_str(), "link": link, "split": false, "agent": state.agent_sites.borrow().is_some() });
    if let Some((id, _)) = &opened {
        data["view"] = json!(id);
    }
    if opened.is_some() || uri.is_some() {
        state.emit(if peek { "peek" } else { "popup" }, data);
    }
    opened.map(|(_, view)| view.upcast())
}

/// `None` where its filter lists are not compiled yet: a window never opens without them.
fn popup_view(opener: &Rc<State>, web: &WebView, url: &Url) -> Option<(u64, WebView)> {
    let built = opener.built.borrow().clone()?;
    let filters = filters::ready_filters(built.level, &built.lists)?;
    let early = Early::default();
    let said = early.clone();
    let state = placed(Rc::new(move |name, data| said.borrow_mut().push((name.to_owned(), data))));
    macro_rules! same {
        ($($field:ident)*) => { $(*state.$field.borrow_mut() = opener.$field.borrow().clone();)* };
    }
    same!(profile levels lists bursts styles theme_styles zaps site_scripts agent_sites auth_redirect assistant_menu search_menu);
    state.rules.paused.borrow_mut().clone_from(&opener.rules.paused.borrow());
    state.rules.popups.borrow_mut().clone_from(&opener.rules.popups.borrow());
    state.rules.exceptions.borrow_mut().clone_from(&opener.rules.exceptions.borrow());
    for (own, its) in [
        (&state.unfiltered, &opener.unfiltered),
        (&state.no_extensions, &opener.no_extensions),
        (&state.sort_downloads, &opener.sort_downloads),
        (&state.youtube, &opener.youtube),
        (&state.gestures, &opener.gestures),
        (&state.openers, &opener.openers),
        (&state.cards, &opener.cards),
    ] {
        own.set(its.get());
    }
    state.level.set(built.level);
    *state.load_from.borrow_mut() = opener.asking_page();
    *state.opening.borrow_mut() = Some(url.clone()).filter(|u| u.scheme() != "about");
    *state.early.borrow_mut() = Some(early);
    *state.built.borrow_mut() = Some(built.clone());
    *state.family.borrow_mut() = opener.family.borrow().clone();
    state.opened.set(true);
    build(&state, &built, &filters, Some(web));
    let view = state.web()?;
    if let Some(pid) = opener.process.get() {
        state.process.set(Some(pid));
        state.emit("process", json!({ "pid": pid }));
    }
    let id = next_handoff();
    PARKED.with_borrow_mut(|p| p.push((id, state)));
    glib::timeout_add_local_once(HANDOFF_WAIT, move || drop_popup(id));
    Some((id, view))
}

/// Has the view that next shows tab `to` take over window `id` (`popup`'s `view`), on the GTK thread.
pub fn take_popup(id: u64, to: &str) {
    handoffs().push(Handoff { id, from: format!("popup-{id}"), to: to.to_owned() });
}

/// Ends window `id` unless a tab shows it already, on the GTK thread.
pub fn drop_popup(id: u64) {
    handoffs().retain(|h| h.id != id);
    let left: Vec<Rc<State>> = PARKED.with_borrow_mut(|p| p.extract_if(.., |(parked, _)| *parked == id).map(|(_, s)| s).collect());
    left.iter().for_each(|s| s.drop_view());
}

/// The opening page's verdict. WebKitGTK does not say which frame opened a window, so a site's
/// "Allow" counts as "Default": it must not cover the ad frames the site embeds.
fn opener(state: &State, page: Option<&Url>) -> Site {
    let site = page.map_or(Site::new(state.level.get()), |p| state.site(p));
    Site { popups: if site.popups == PopupRule::Allow { PopupRule::Default } else { site.popups }, ..site }
}

fn opens_popup(state: &Rc<State>, action: &webkit6::NavigationAction, nav_type: NavigationType, uri: &str, gesture: bool, link: bool) -> bool {
    let peek = gesture && is_peek(action);
    if link && gesture && (peek || action.mouse_button() == 2 || action.modifiers() & CONTROL_MASK != 0) {
        open_popup(state, uri, true, nav_type == NavigationType::LinkClicked, By::Click, peek, false);
        return true;
    }
    false
}

fn gated(state: &Rc<State>, uri: &str, blocked: Option<Category>, main_frame: bool, from_shell: bool) -> bool {
    match nav_policy::gate(blocked, main_frame, from_shell, false) {
        GateAction::Allow => false,
        GateAction::Warn(category) | GateAction::Notice(category) => {
            state.listed(uri, category);
            true
        }
        GateAction::Cancel => true,
    }
}

fn store_install_intercepted(state: &Rc<State>, url: &Url, store: engine::nav_policy::StoreNav) -> bool {
    if engine::nav_policy::store_link_asks(store)
        && let Some(id) = engine::tarn_ext::store_install(url)
    {
        state.emit(engine::tarn_ext::STORE_EVENT, json!({ "id": id }));
        return true;
    }
    false
}

/// A page-started navigation of an agent's tab to a site its gate refuses is cancelled. Only a
/// known main-frame one is reported (`agentHeld`), since allowing it loads the address in the tab;
/// WebKitGTK cannot tell a frame's navigation from a script's top-level one.
fn agent_held(state: &State, url: &Url, page_started: bool, main_frame: bool) -> bool {
    let refused = page_started && state.agent_sites.borrow().as_ref().is_some_and(|sites| !browser_core::agent::gate_lets(sites, url));
    if refused && main_frame {
        state.emit("agentHeld", json!({ "url": url.as_str() }));
    }
    refused
}

/// Stops the page's load to an address the agent may not go to any more; the user's own goes on.
fn agent_left(state: &State, web: &WebView) {
    let going = web.uri().and_then(|u| Url::parse(&u).ok()).filter(|u| state.starting.get() && state.own_load.borrow().as_ref() != Some(u));
    if going.is_some_and(|url| state.agent_sites.borrow().as_ref().is_some_and(|sites| !browser_core::agent::gate_lets(sites, &url))) {
        stop(state, web);
    }
}

/// A sign-in window cancels every navigation to its extension's redirect host before it is
/// requested (`router::auth_stops`), its own loads included; a known main-frame one is reported
/// (`authStop`) for the core to judge.
fn auth_stopped(state: &State, url: &Url, main_frame: bool) -> bool {
    let stops = state.auth_redirect.borrow().as_deref().is_some_and(|r| browser_core::tarn_ext::router::auth_stops(r, url));
    if stops && main_frame {
        state.emit(engine::tarn_ext::AUTH_STOP_EVENT, json!({ "url": url.as_str() }));
    }
    stops
}

fn browse_refused(state: &State, url: &Url, likely_subframe: bool) -> bool {
    let refused = state.opener.borrow().is_some()
        && !(likely_subframe && matches!(url.scheme(), "data" | "about"))
        && !browser_core::browse::Browse::may_load(url, |u| state.levels.borrow().level(u));
    if refused {
        state.emit("blocked", json!({ "url": url.as_str(), "reason": "nav_policy" }));
    }
    refused
}

fn allow_navigation(state: &Rc<State>, web: &WebView, action: &webkit6::NavigationAction, url: &Url, javascript: bool, main_frame: bool) {
    let nav_type = action.navigation_type();
    let form = matches!(nav_type, NavigationType::FormSubmitted | NavigationType::FormResubmitted);
    let get = action.request().and_then(|r| r.http_method()).is_none_or(|m| m.eq_ignore_ascii_case("GET"));
    if form && !get {
        *state.posted.borrow_mut() = Some(url.clone());
    }
    if !javascript && let Some(settings) = WebViewExt::settings(web) {
        settings.set_enable_javascript(false);
    }
    if main_frame {
        state.main_pending.set(true);
    }
}

fn upgrade_navigation(state: &Rc<State>, web: &WebView, target: Url, nav: &Navigation) {
    state.shielded("https_upgrade", target.as_str());
    *state.upgraded.borrow_mut() = Some((target.to_string(), nav.user_link, nav.from_shell || nav.user_step));
    if nav.from_shell {
        *state.shell_url.borrow_mut() = Some(target.to_string());
    }
    let web = web.clone();
    glib::idle_add_local_once(move || web.load_uri(target.as_str()));
}

fn apply_verdict(
    state: &Rc<State>,
    web: &WebView,
    action: &webkit6::NavigationAction,
    nav: &Navigation,
    uri: &str,
    main_frame: bool,
    verdict: Verdict,
) -> bool {
    match verdict {
        Verdict::Allow { javascript } => {
            allow_navigation(state, web, action, nav.url, javascript, main_frame);
            return false;
        }
        Verdict::Blocked(reason) => {
            if reason == "local_network" {
                state.shielded("local_network", uri);
            }
            let user = reason == "https_only" && main_frame && (nav.from_shell || nav.user_step || nav.user_link);
            state.emit("blocked", if user { json!({ "url": uri, "reason": reason, "user": true }) } else { json!({ "url": uri, "reason": reason }) })
        }
        Verdict::Rebuild => state.emit("blocked", json!({ "url": uri, "reason": "rebuild", "user": nav.from_shell || nav.user_step })),
        Verdict::External => {
            if nav.from_shell || state.admit_prompt() {
                // WebKitGTK does not say which frame or window started it, so the question names none.
                state.emit("external", json!({ "url": uri, "origin": "" }));
            }
        }
        Verdict::Upgrade(target) => upgrade_navigation(state, web, target, nav),
    }
    true
}

/// WebKit loads a dropped file the page does not take, but may refuse that load as one outside its sandbox without a word.
/// It tells the page of a drop only where the page takes it, and gives scripts no file from one.
const DROP_LEFT: &str = "return new Promise(done => {
    const own = new AbortController();
    const on = (kind, run) => addEventListener(kind, e => e.isTrusted && run(e), { capture: true, signal: own.signal });
    let quiet;
    const end = how => { own.abort(); clearTimeout(quiet); done(how); };
    for (const kind of ['dragenter', 'dragover']) on(kind, () => { clearTimeout(quiet); quiet = setTimeout(end, 1000, 'left'); });
    on('drop', e => end(e.composedPath()[0]?.type === 'file' ? 'taken' : 'unread'));
    setTimeout(end, 5000, 'taken');
});";

fn watch_drop(state: &Rc<State>) {
    let Some(web) = state.web().filter(|_| !state.dropped.borrow().is_empty()) else { return };
    let weak = Rc::downgrade(state);
    web.call_async_javascript_function(DROP_LEFT, None, Some(scripts::WORLD), None, None::<&gio::Cancellable>, move |how| {
        let (Some(state), Ok(how)) = (weak.upgrade(), how) else { return };
        let how = how.to_str();
        if state.dropped.take().is_empty() || how == "taken" {
            return;
        }
        match how.as_str() {
            "left" => state.emit("filesLeft", json!({})),
            _ => state.emit("notice", json!({ "message": "This page cannot read dropped files. Choose the file with the page\u{2019}s own button." })),
        }
    });
}

fn decide_navigation(state: &Rc<State>, web: &WebView, decision: &webkit6::PolicyDecision) -> bool {
    let Some((action, uri)) = navigation_uri(decision) else {
        decision.ignore();
        return true;
    };
    let nav_type = action.navigation_type();
    let opening = state.opening.take().is_some_and(|judged| Url::parse(&uri).is_ok_and(|u| u == judged));
    let gesture = action.is_user_gesture() || opening;
    let link = matches!(nav_type, NavigationType::LinkClicked | NavigationType::FormSubmitted) || opening;
    #[cfg(test)]
    state.events.borrow_mut().push(("decided".to_owned(), json!({ "url": uri, "user": gesture && link })));
    if !opening && opens_popup(state, &action, nav_type, &uri, gesture, link) {
        decision.ignore();
        return true;
    }
    let from_shell = state.shell_url.borrow_mut().take_if(|s| *s == uri).is_some();
    let shell_file = from_shell && state.shell_file.take();
    let upgraded = state.upgraded.borrow_mut().take_if(|(s, _, _)| *s == uri);
    let step = matches!(nav_type, NavigationType::BackForward | NavigationType::Reload | NavigationType::FormResubmitted) && state.user_step.take();
    let shell_started = from_shell || step || upgraded.as_ref().is_some_and(|(_, _, user)| *user);
    // A frame's load cannot be told from a script's own, so it waits for the card to go as well.
    let own = shell_started || (action.is_redirect() && state.main_pending.get());
    if state.waiting.borrow_mut().refuses(nav_policy::Next { own, gesture }) {
        decision.ignore();
        return true;
    }
    if !shell_started && state.dropped.borrow().contains(&uri) {
        state.dropped.take();
        state.emit("filesLeft", json!({}));
        decision.ignore();
        return true;
    }
    let file_open = shell_file || (step && state.opened_files.borrow().contains(&uri));
    let Ok(url) = Url::parse(&uri) else {
        decision.ignore();
        return true;
    };
    if shell_started && !state.agent_sites.borrow().as_ref().is_some_and(|sites| browser_core::agent::gate_lets(sites, &url)) {
        *state.own_load.borrow_mut() = Some(url.clone());
    }
    let page_link = state.link_url.borrow_mut().take_if(|s| *s == uri).is_some();
    let redirect = action.is_redirect();
    let main_frame = from_shell || step || gesture || upgraded.is_some() || (redirect && state.main_pending.get());
    let site = state.site(&url);
    let store = engine::nav_policy::StoreNav { redirect, shell_load: from_shell, page_link, clicked: nav_type == NavigationType::LinkClicked && gesture };
    let likely_subframe = !from_shell && !gesture && nav_type == NavigationType::Other;
    if browse_refused(state, &url, likely_subframe)
        || auth_stopped(state, &url, main_frame)
        || gated(state, &uri, site.blocked, main_frame, from_shell)
        || store_install_intercepted(state, &url, store)
        || agent_held(state, &url, !shell_started, main_frame)
    {
        decision.ignore();
        return true;
    }
    let (opener, page) = (state.opener.borrow().clone(), state.asking_page());
    let nav = Navigation {
        url: &url,
        site_filtered: site.filtered,
        filtered: !state.unfiltered.get(),
        from_shell: from_shell && opener.is_none(),
        user_link: (link && gesture) || upgraded.as_ref().is_some_and(|(_, link, _)| *link),
        user_step: step || upgraded.as_ref().is_some_and(|(_, _, step)| *step),
        page: opener.as_ref().or(page.as_ref()),
        upgraded: upgraded.is_some(),
        likely_subframe,
        file_open,
    };
    let verdict = policy::navigation(&state.levels.borrow(), state.level.get(), &nav);
    if let (NavigationType::FormResubmitted, Verdict::Allow { javascript }) = (nav_type, &verdict) {
        ask_to_resend(state, web, decision, &action, &nav, *javascript, main_frame);
        return true;
    }
    let ignore = apply_verdict(state, web, &action, &nav, &uri, main_frame, verdict);
    if ignore {
        decision.ignore();
    }
    ignore
}

fn ask_to_resend(
    state: &Rc<State>,
    web: &WebView,
    decision: &webkit6::PolicyDecision,
    action: &webkit6::NavigationAction,
    nav: &Navigation,
    javascript: bool,
    main_frame: bool,
) {
    let url = nav.url;
    if !nav.user_step || !may_prompt(state) {
        decision.ignore();
        state.emit("blocked", json!({ "url": url.as_str(), "reason": "resend" }));
        return;
    }
    let (weak, web, action, url) = (Rc::downgrade(state), web.clone(), action.clone(), url.clone());
    let allow = Box::new(move || {
        if let Some(state) = weak.upgrade() {
            allow_navigation(&state, &web, &action, &url, javascript, main_frame);
        }
    });
    prompt(state, Pending::Resend(decision.clone(), allow), json!({ "kind": "resend form", "origin": state.origin(), "message": "" }));
}

fn prompt(state: &Rc<State>, pending: Pending, data: JsonValue) {
    if state.prompts.borrow().len() >= policy::MAX_PROMPTS {
        return decline(pending);
    }
    let id = state.next_prompt.get() + 1;
    state.next_prompt.set(id);
    let mut data = data;
    data["id"] = json!(id);
    state.prompts.borrow_mut().insert(id, pending);
    state.emit("prompt", data);
}

fn may_prompt(state: &Rc<State>) -> bool {
    if state.silenced.get() {
        return false;
    }
    let admitted = state.admit_prompt();
    if !admitted {
        state.silenced.set(true);
    }
    admitted
}

fn script_dialog(state: &Rc<State>, dialog: &ScriptDialog) -> bool {
    let kind = match dialog.dialog_type() {
        ScriptDialogType::Alert => "alert",
        ScriptDialogType::Confirm | ScriptDialogType::BeforeUnloadConfirm => "confirm",
        ScriptDialogType::Prompt => "text",
        _ => return false,
    };
    if state.opener.borrow().is_some() || !may_prompt(state) {
        if kind == "confirm" {
            dialog.confirm_set_confirmed(false);
        }
        return true;
    }
    let message: String = dialog.message().unwrap_or_default().chars().take(4096).collect();
    let default = (kind == "text").then(|| dialog.prompt_get_default_text().unwrap_or_default().to_string());
    let data = json!({ "kind": kind, "origin": state.origin(), "message": message, "default": default });
    prompt(state, Pending::Dialog(dialog.clone()), data);
    true
}

fn permission(state: &Rc<State>, request: &PermissionRequest) -> bool {
    let kind = if let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        if media.is_for_video_device() { "camera" } else { "microphone" }
    } else if request.is::<GeolocationPermissionRequest>() {
        "location"
    } else {
        request.deny();
        return true;
    };
    let page_level = state.asking_page().map(|p| state.levels.borrow().level(&p));
    if state.level.get() == ShieldLevel::Lockdown || page_level == Some(ShieldLevel::Lockdown) || !may_prompt(state) {
        request.deny();
        return true;
    }
    let Some(web) = state.web() else {
        request.deny();
        return true;
    };
    let (origin, commit, request) = (state.origin(), state.commits.get(), request.clone());
    let weak = Rc::downgrade(state);
    web.call_async_javascript_function("return window.length;", None, Some(scripts::WORLD), None, None::<&gio::Cancellable>, move |frames| {
        let Some(state) = weak.upgrade().filter(|s| !s.silenced.get() && s.commits.get() == commit) else {
            return request.deny();
        };
        let top = frames.ok().is_some_and(|v| v.is_number() && v.to_int32() == 0);
        let data = json!({ "kind": kind, "origin": origin, "topOrigin": if top { origin.as_str() } else { "" } });
        prompt(&state, Pending::Permission(request), data);
    });
    true
}

fn authenticate(state: &Rc<State>, web: &WebView, request: &AuthenticationRequest) -> bool {
    let http = matches!(
        request.scheme(),
        AuthenticationScheme::HttpBasic | AuthenticationScheme::HttpDigest | AuthenticationScheme::Ntlm | AuthenticationScheme::Negotiate
    );
    let challenge = request.security_origin().map(|o| o.to_str().to_string()).and_then(|o| Url::parse(&o).ok());
    let page = web.uri().and_then(|u| Url::parse(&u).ok());
    let Some(challenge) = challenge.filter(|_| http && !request.is_for_proxy()) else {
        request.cancel();
        return true;
    };
    let origin = policy::origin(&challenge).unwrap_or_default();
    let failures = {
        let mut map = state.auth_failures.borrow_mut();
        let count = map.entry(origin.clone()).or_default();
        if request.is_retry() {
            *count += 1;
        }
        *count
    };
    if !policy::may_ask_credentials(&challenge, page.as_ref(), failures) || !may_prompt(state) {
        request.cancel();
        return true;
    }
    request.set_can_save_credentials(false);
    let data = json!({
        "kind": "credentials",
        "origin": origin,
        "realm": request.realm().unwrap_or_default().to_string(),
        "insecure": challenge.scheme() != "https",
    });
    prompt(state, Pending::Credentials(request.clone()), data);
    true
}

fn answer(state: &Rc<State>, args: &JsonValue) {
    if args["silence"].as_bool() == Some(true) {
        state.silenced.set(true);
        return state.decline_all();
    }
    let Some(pending) = args["id"].as_u64().and_then(|id| state.prompts.borrow_mut().remove(&id)) else { return };
    if !args["accept"].as_bool().unwrap_or(false) {
        return decline(pending);
    }
    match pending {
        Pending::Dialog(dialog) => {
            match dialog.dialog_type() {
                ScriptDialogType::Prompt => dialog.prompt_set_text(args["text"].as_str().unwrap_or_default()),
                ScriptDialogType::Confirm | ScriptDialogType::BeforeUnloadConfirm => dialog.confirm_set_confirmed(true),
                _ => {}
            }
            dialog.close();
        }
        Pending::Permission(request) => request.allow(),
        Pending::Credentials(request) => {
            let user = args["user"].as_str().unwrap_or_default();
            let password = args["password"].as_str().unwrap_or_default();
            request.authenticate(Some(&Credential::new(user, password, CredentialPersistence::None)));
        }
        Pending::Resend(decision, allow) => {
            allow();
            decision.use_();
        }
        Pending::Colour(colour) => colour.give(state, args["text"].as_str().unwrap_or_default()),
    }
}

fn save_pdf(state: &Rc<State>, web: &WebView, args: &JsonValue) {
    let Some(path) = args["path"].as_str().map(std::path::PathBuf::from).filter(|p| p.is_absolute()) else { return };
    let settings = gtk::PrintSettings::new();
    print::to_file(&settings, &path);
    let operation = PrintOperation::builder().web_view(web).print_settings(&settings).build();
    let tab = state.tab.borrow().clone();
    let url = web.uri().map(|u| policy::without_credentials(&u)).unwrap_or_default();
    let held = Rc::new(RefCell::new(Some(operation.clone())));
    let (failed, failed_tab, failed_url, failed_path) = (held.clone(), tab.clone(), url.clone(), path.clone());
    operation.connect_failed(move |_, error| {
        if failed.take().is_some() {
            session::report_saved(&failed_tab, &failed_url, &failed_path, Err(error.message().to_owned()));
        }
    });
    operation.connect_finished(move |_| {
        if held.take().is_some() {
            session::report_saved(&tab, &url, &path, Ok(()));
        }
    });
    operation.print();
}

const NO_ROOM_TO_INSPECT: &str = "The window is too small for the Web Inspector. Make it larger and open it again.";

fn toggle_inspector(state: &Rc<State>) {
    let Some(inspector) = state.web().and_then(|w| w.inspector()) else { return };
    if inspector.web_view().is_some() {
        inspector.close()
    } else if inspectable(state, state.level.get()) {
        inspector.show()
    }
}

fn find(state: &Rc<State>, args: &JsonValue) {
    let Some(web) = state.web() else { return };
    let Some(finder) = web.find_controller() else { return };
    let text = args["text"].as_str().unwrap_or_default().to_owned();
    if text.is_empty() {
        clear_find(state);
        return state.emit("found", json!({ "matched": 0 }));
    }
    let backwards = args["backwards"].as_bool().unwrap_or(false);
    if *state.find_text.borrow() == text {
        if backwards {
            finder.search_previous()
        } else {
            finder.search_next()
        }
        return;
    }
    let mut options = FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND;
    if backwards {
        options |= FindOptions::BACKWARDS;
    }
    finder.search_finish();
    *state.find_text.borrow_mut() = text.clone();
    // `count_matches` beside it would keep the marks of the text searched for before.
    finder.search(&text, options.bits(), FIND_MAX);
}

/// A load error as the Foundation code the shared `LoadError` and `Failure` read.
fn load_code(err: &glib::Error) -> i64 {
    use gio::{IOErrorEnum as Io, ResolverError};
    if err.is::<PolicyError>() {
        return 104;
    }
    if err.is::<gio::TlsError>() {
        return -1200;
    }
    if err.is::<ResolverError>() {
        return -1003;
    }
    match err.kind::<Io>() {
        Some(Io::HostNotFound) => -1003,
        Some(Io::NetworkUnreachable) => -1009,
        Some(Io::TimedOut) => -1001,
        Some(Io::ConnectionRefused | Io::HostUnreachable) => -1004,
        Some(Io::PartialInput | Io::BrokenPipe) => -1005,
        _ => -998,
    }
}

/// `clear_find`: unmarks the matches a `find` left; the last one stays selected, as in Safari.
fn clear_find(state: &State) {
    if let Some(finder) = state.web().and_then(|web| web.find_controller()) {
        finder.search_finish();
    }
    state.find_text.borrow_mut().clear();
}

fn mute(state: &State, muted: bool) {
    state.muted.set(muted);
    if let Some(web) = state.web() {
        web.set_is_muted(muted);
    }
}

fn snapshot(state: &Rc<State>, web: &WebView, args: &JsonValue) {
    let seq = args["seq"].clone();
    let width = args["width"].as_i64().and_then(|w| i32::try_from(w).ok()).map_or(SNAPSHOT_WIDTH, |w| w.max(1));
    let weak = Rc::downgrade(state);
    web.snapshot(webkit6::SnapshotRegion::Visible, webkit6::SnapshotOptions::NONE, None::<&webkit6::gio::Cancellable>, move |result| {
        let Some(state) = weak.upgrade() else { return };
        let png = result.ok().and_then(|texture| scaled_png(&texture, width));
        state.emit("snapshot", json!({ "seq": seq, "png": png.map(|b| format!("data:image/png;base64,{}", glib::base64_encode(&b))) }));
    });
}

fn scaled_png(texture: &webkit6::gdk::Texture, max_width: i32) -> Option<glib::Bytes> {
    let (width, height) = (texture.width(), texture.height());
    if width <= 0 || height <= 0 {
        return None;
    }
    if width <= max_width {
        return Some(texture.save_to_png_bytes());
    }
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    texture.download(&mut pixels, width as usize * 4);
    let (scaled, w, h) = scale_down(&pixels, width as usize, height as usize, max_width as usize);
    let small =
        webkit6::gdk::MemoryTexture::new(w as i32, h as i32, webkit6::gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(scaled), w * 4);
    Some(small.save_to_png_bytes())
}

fn scale_down(pixels: &[u8], width: usize, height: usize, max_width: usize) -> (Vec<u8>, usize, usize) {
    let w = max_width.clamp(1, width);
    let h = (height * w / width).max(1);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = (y * height / h) * width;
        for x in 0..w {
            let at = (row + x * width / w) * 4;
            out.extend_from_slice(&pixels[at..at + 4]);
        }
    }
    (out, w, h)
}

fn snapshot_rect(state: &Rc<State>, web: &WebView, args: &JsonValue) {
    let seq = args["seq"].as_u64().unwrap_or_default();
    let weak = Rc::downgrade(state);
    let answer = move |png: Option<glib::Bytes>| {
        if let Some(state) = weak.upgrade() {
            state.emit("snapshotRect", json!({ "seq": seq, "png": png.map(|b| format!("data:image/png;base64,{}", glib::base64_encode(&b))) }));
        }
    };
    match browser_core::page_ops::snapshot_area(args, device_scale(web)) {
        None => answer(None),
        area => snapshot_texture(state, web, area, move |texture| answer(texture.map(|t| t.save_to_png_bytes()))),
    }
}

type Texture = webkit6::gdk::Texture;

fn device_scale(web: &WebView) -> f64 {
    f64::from(web.scale_factor()) * web.zoom_level()
}

/// WebKitGTK cannot clip a full-document snapshot, so a document over `SNAPSHOT_MAX_SIDE` or
/// `SNAPSHOT_MAX_PIXELS` gives none.
fn snapshot_texture(state: &Rc<State>, web: &WebView, area: Option<engine::view_policy::SnapshotArea>, done: impl FnOnce(Option<Texture>) + 'static) {
    use engine::view_policy::{SNAPSHOT_MAX_PIXELS, SnapshotArea};
    let done = move |texture: Option<Texture>| done(texture.filter(|t| f64::from(t.width()) * f64::from(t.height()) <= SNAPSHOT_MAX_PIXELS));
    let visible = |web: &WebView, done: Box<dyn FnOnce(Option<Texture>)>| {
        web.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gio::Cancellable>, move |result| done(result.ok()))
    };
    match area {
        None => visible(web, Box::new(done)),
        Some(SnapshotArea::Rect { x, y, width, height }) => {
            let css_width = f64::from(web.width()) / web.zoom_level();
            visible(
                web,
                Box::new(move |texture| {
                    done(texture.and_then(|texture| {
                        let bounds = pixel_rect([x, y, width, height], f64::from(texture.width()) / css_width, texture.width(), texture.height())?;
                        Some(cropped(&texture, bounds))
                    }))
                }),
            )
        }
        Some(SnapshotArea::FullPage) if scripts::locked(state) => visible(web, Box::new(done)),
        Some(SnapshotArea::FullPage) => {
            let (view, scale) = (web.clone(), device_scale(web));
            web.call_async_javascript_function(
                engine::page_scripts::DOCUMENT_SIZE,
                None,
                Some(scripts::WORLD),
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    let answer = result.ok().filter(|v| v.is_string()).map(|v| v.to_str().to_string()).unwrap_or_default();
                    let size = serde_json::from_str::<[f64; 4]>(&answer).ok();
                    let fits = engine::page_scripts::document_size(&answer, scale);
                    let Some([_, _, w, h]) = fits.filter(|[_, _, fw, fh]| size.is_some_and(|[_, _, w, h]| w == *fw && h == *fh)) else { return done(None) };
                    view.snapshot(SnapshotRegion::FullDocument, SnapshotOptions::NONE, None::<&gio::Cancellable>, move |result| {
                        done(result.ok().filter(|t| as_checked((t.width(), t.height()), [w, h], scale)))
                    });
                },
            );
        }
    }
}

/// The size limits were checked on the document as measured, so a page that grew before WebKit drew
/// it is refused.
fn as_checked((texture_width, texture_height): (i32, i32), [width, height]: [f64; 2], scale: f64) -> bool {
    f64::from(texture_width) <= (width * scale).ceil() && f64::from(texture_height) <= (height * scale).ceil()
}

/// The texture pixels `[x0, y0, x1, y1]` a CSS-pixel `[x, y, width, height]` covers at `per_css`
/// texture pixels each, inside the texture; `None` when nothing of it is.
fn pixel_rect([x, y, width, height]: [f64; 4], per_css: f64, texture_width: i32, texture_height: i32) -> Option<[usize; 4]> {
    if !per_css.is_finite() || per_css <= 0. {
        return None;
    }
    let edge = |v: f64, max: i32| (v * per_css).clamp(0., f64::from(max.max(0))) as usize;
    let (x0, y0) = (edge(x, texture_width), edge(y, texture_height));
    let (x1, y1) = (edge((x + width).ceil(), texture_width), edge((y + height).ceil(), texture_height));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

fn cropped(texture: &Texture, [x0, y0, x1, y1]: [usize; 4]) -> Texture {
    let width = texture.width() as usize;
    let mut pixels = vec![0u8; width * texture.height() as usize * 4];
    texture.download(&mut pixels, width * 4);
    let (w, h) = (x1 - x0, y1 - y0);
    let rows = crop(&pixels, width, [x0, y0, x1, y1]);
    webkit6::gdk::MemoryTexture::new(w as i32, h as i32, webkit6::gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(rows), w * 4).upcast()
}

fn crop(pixels: &[u8], width: usize, [x0, y0, x1, y1]: [usize; 4]) -> Vec<u8> {
    (y0..y1).flat_map(|y| &pixels[(y * width + x0) * 4..(y * width + x1) * 4]).copied().collect()
}

/// `screenshot`: saves the visible page, or the area of `snapshot_area` the command names, under
/// Downloads, and copies it when the command says `copy` (never for a private space).
fn screenshot(state: &Rc<State>, web: &WebView, args: &JsonValue) {
    let seq = args["seq"].as_u64().unwrap_or_default();
    let name = engine::downloads::sanitize_filename(args["name"].as_str().unwrap_or_default());
    let weak = Rc::downgrade(state);
    let answer = move |saved: Result<std::path::PathBuf, String>| {
        let Some(state) = weak.upgrade() else { return };
        state.emit(
            "screenshot",
            match saved {
                Ok(path) => json!({ "seq": seq, "path": path.to_string_lossy() }),
                Err(message) => json!({ "seq": seq, "message": message }),
            },
        );
    };
    let area = browser_core::page_ops::snapshot_area(args, device_scale(web));
    if area.is_none() && (args.get("fullPage").is_some() || args.get("x").is_some()) {
        return answer(Err("Nothing to capture in that area".to_owned()));
    }
    let clipboard = (args["copy"].as_bool() == Some(true)).then(|| web.clipboard());
    snapshot_texture(state, web, area, move |texture| {
        answer(texture.ok_or_else(|| "WebKit could not capture the page".to_owned()).and_then(|texture| {
            if let Some(clipboard) = &clipboard {
                clipboard.set_texture(&texture);
            }
            let dir = session::downloads_dir();
            std::fs::create_dir_all(&dir).and_then(|()| browser_core::capture::save_new(&dir, &name, &texture.save_to_png_bytes())).map_err(|e| e.to_string())
        }))
    });
}

fn media_changed(state: &Weak<State>, web: &WebView) {
    let capturing = |state| state != MediaCaptureState::None;
    let playing = web.is_playing_audio() || capturing(web.camera_capture_state()) || capturing(web.microphone_capture_state());
    if let Some(s) = state.upgrade() {
        s.emit("playing", json!({ "playing": playing }));
    }
}

/// The address of the document just committed. `WebView::uri` already names a load that began after it.
fn committed_url(web: &WebView) -> Option<Url> {
    let shown = web.uri().and_then(|u| Url::parse(&u).ok());
    let Some(loaded) = web.main_resource().and_then(|r| r.uri()).and_then(|u| Url::parse(&u).ok()) else {
        return shown.filter(|u| u.scheme() == "about");
    };
    let bare = |u: &Url| u[..url::Position::AfterQuery].to_owned();
    shown.filter(|u| bare(u) == bare(&loaded)).or(Some(loaded))
}

/// The state behind `web`, unless another view took its place.
fn showing(state: &Weak<State>, web: &WebView) -> Option<Rc<State>> {
    state.upgrade().filter(|s| s.web().as_ref() == Some(web))
}

fn connect(state: &Rc<State>, web: &WebView) {
    let weak = Rc::downgrade(state);
    let w = weak.clone();
    web.connect_mouse_target_changed(move |_, hit, _| {
        if let Some(s) = w.upgrade() {
            let link = hit.link_uri().map(|u| u.chars().take(engine::view_policy::MAX_HOVERED_LINK).collect::<String>());
            s.emit("hover", json!({ "url": link }));
        }
    });
    let w = weak.clone();
    web.connect_cursor_notify(move |web| {
        if let Some(s) = w.upgrade() {
            s.emit("cursor", json!({ "name": web.cursor().and_then(|c| c.name()).map(String::from) }));
        }
    });
    let w = weak.clone();
    web.connect_decide_policy(move |web, decision, kind| match showing(&w, web) {
        Some(s) => decide(&s, web, decision, kind),
        None => decide_dropped(decision, kind),
    });
    let w = weak.clone();
    web.connect_load_changed(move |web, event| {
        let Some(s) = showing(&w, web) else { return };
        match event {
            LoadEvent::Started | LoadEvent::Redirected => {
                s.failed.set(false);
                s.note_processes();
                ext::started(&s);
                s.emit("started", json!({}));
                s.starting.set(true);
                agent_left(&s, web);
            }
            LoadEvent::Committed => {
                engine::startup::mark("first page commit");
                s.main_pending.set(false);
                s.starting.set(false);
                s.own_load.take();
                s.waiting.borrow_mut().cover(false);
                s.print_refused.set(false);
                s.printing.set(false);
                ext::committed(&s, web);
                let page = committed_url(web);
                let user_step = s.user_step.replace(false);
                s.decline_all();
                s.commits.set(s.commits.get() + 1);
                *s.page.borrow_mut() = page.clone();
                s.turn.take();
                if page.as_ref().is_some_and(|p| p.scheme() != "about") {
                    s.load_from.take();
                }
                if let Some(url) = page.as_ref().filter(|u| policy::needs_stricter_view(&s.levels.borrow(), s.level.get(), u)) {
                    web.stop_loading();
                    return s.emit("blocked", json!({ "url": url.as_str(), "reason": "rebuild", "user": user_step }));
                }
                let settings = WebViewExt::settings(web);
                let enabled = settings.as_ref().is_some_and(|settings| settings.enables_javascript());
                if let (Some(url), Some(settings)) = (page.as_ref(), settings)
                    && policy::javascript_restored(&s.levels.borrow(), s.level.get(), url, enabled)
                {
                    settings.set_enable_javascript(true);
                    if s.posted.take().as_ref() != Some(url) {
                        web.stop_loading();
                        return web.reload();
                    }
                }
                s.posted.take();
                s.silenced.set(false);
                s.auth_failures.borrow_mut().clear();
                s.find_text.borrow_mut().clear();
                s.claim_process();
                let mut shown = s.page_state(web);
                shown["url"] = page.map(String::from).unwrap_or_default().into();
                s.emit("committed", shown);
            }
            LoadEvent::Finished => {
                s.starting.set(false);
                s.user_step.set(false);
                if !s.failed.get() {
                    s.emit("finished", s.page_state(web));
                }
            }
            _ => {}
        }
    });
    let w = weak.clone();
    web.connect_title_notify(move |web| {
        if let Some(s) = showing(&w, web) {
            s.emit("title", json!({ "title": policy::title(&web.title().unwrap_or_default()) }));
        }
    });
    let w = weak.clone();
    web.connect_uri_notify(move |web| {
        let Some(s) = showing(&w, web).filter(|_| !web.is_loading() && web.uri().is_some_and(|u| !u.is_empty())) else { return };
        ext::moved(&s, web);
        s.user_step.set(false);
        *s.page.borrow_mut() = web.uri().and_then(|u| Url::parse(&u).ok());
        s.emit("finished", s.page_state(web));
    });
    let w = weak.clone();
    web.connect_load_failed(move |_, _, uri, err| {
        if let Some(s) = w.upgrade() {
            s.failed.set(true);
            s.main_pending.set(false);
            s.starting.set(false);
            // The load that takes its place may be decided already.
            s.own_load.borrow_mut().take_if(|own| own.as_str() == uri);
            if !err.matches(NetworkError::Cancelled) && !err.matches(PolicyError::FrameLoadInterruptedByPolicyChange) {
                s.emit("failed", json!({ "url": uri, "message": err.message(), "domain": err.domain().as_str().as_str(), "code": load_code(err) }));
            } else {
                s.emit("stopped", json!({}));
            }
        }
        true
    });
    let w = weak.clone();
    web.connect_load_failed_with_tls_errors(move |_, uri, cert, flags| {
        if let Some(s) = w.upgrade() {
            s.failed.set(true);
            s.main_pending.set(false);
            let chain = std::iter::successors(Some(cert.clone()), gio::prelude::TlsCertificateExt::issuer)
                .take(engine::cert::MAX_CHAIN)
                .map(|c| c.certificate().map(|der| der.to_vec()).unwrap_or_default());
            let chain: Vec<String> = engine::cert::bounded_chain(chain).iter().map(|der| glib::base64_encode(der).to_string()).collect();
            let problem = engine::cert::Problem::from_gtls(flags.bits());
            s.emit("certificate_error", json!({ "url": uri, "problem": problem.as_str(), "chain": chain }));
        }
        true
    });
    let w = weak.clone();
    web.connect_web_process_terminated(move |_, reason| {
        if let Some(s) = w.upgrade().filter(|_| reason != WebProcessTerminationReason::TerminatedByApi) {
            s.emit("crashed", JsonValue::Null);
        }
    });
    let w = weak.clone();
    web.connect_script_dialog(move |web, dialog| match showing(&w, web) {
        Some(s) => script_dialog(&s, dialog),
        None => {
            if dialog.dialog_type() == ScriptDialogType::BeforeUnloadConfirm {
                dialog.confirm_set_confirmed(true);
            }
            true
        }
    });
    let w = weak.clone();
    web.connect_permission_request(move |web, request| {
        if !showing(&w, web).is_some_and(|s| permission(&s, request)) {
            request.deny();
        }
        true
    });
    let w = weak.clone();
    web.connect_authenticate(move |web, request| {
        if !showing(&w, web).is_some_and(|s| authenticate(&s, web, request)) {
            request.cancel();
        }
        true
    });
    let w = weak.clone();
    web.connect_enter_fullscreen(move |web| {
        let Some(s) = showing(&w, web) else { return true };
        let window_full_screen = web.root().and_downcast::<gtk::Window>().is_some_and(|window| window.is_fullscreen());
        s.emit("fullscreen", json!({ "on": true, "windowFullScreen": window_full_screen }));
        false
    });
    let w = weak.clone();
    web.connect_leave_fullscreen(move |_| {
        if let Some(s) = w.upgrade() {
            s.emit("fullscreen", json!({ "on": false }));
        }
        false
    });
    let w = weak.clone();
    web.connect_is_playing_audio_notify(move |web| media_changed(&w, web));
    let w = weak.clone();
    web.connect_camera_capture_state_notify(move |web| media_changed(&w, web));
    let w = weak.clone();
    web.connect_microphone_capture_state_notify(move |web| media_changed(&w, web));
    let w = weak.clone();
    web.connect_close(move |web| {
        if let Some(s) = showing(&w, web) {
            s.emit("closed", JsonValue::Null);
        }
    });
    let w = weak.clone();
    web.connect_print(move |web, operation| {
        let Some(s) = showing(&w, web) else { return true };
        if !s.cards.get() {
            return false;
        }
        print::run(&s, web, operation.clone(), true);
        true
    });
    let w = weak.clone();
    web.connect_run_file_chooser(move |web, request| {
        let Some(s) = showing(&w, web) else {
            request.cancel();
            return true;
        };
        if !s.cards.get() {
            return false;
        }
        if let Some(asked) = s.files.ask(request) {
            s.emit("files", asked);
        }
        true
    });
    let w = weak.clone();
    web.connect_run_color_chooser(move |web, request| {
        let Some(s) = showing(&w, web) else {
            request.cancel();
            return true;
        };
        if !s.cards.get() {
            return false;
        }
        fields::ask_colour(&s, web, request);
        true
    });
    if let Some(inspector) = web.inspector() {
        let w = weak.clone();
        inspector.connect_detach(move |_| w.upgrade().is_some_and(|s| s.cards.get()));
        let w = weak.clone();
        inspector.connect_open_window(move |inspector| {
            let Some(s) = w.upgrade().filter(|s| s.cards.get()) else { return false };
            let docked = inspector.web_view().is_some_and(|view| view.parent().is_some());
            let inspector = inspector.clone();
            glib::idle_add_local_once(move || if docked { inspector.attach() } else { inspector.close() });
            if !docked {
                s.emit("notice", json!({ "message": NO_ROOM_TO_INSPECT }));
            }
            true
        });
    }
    let w = weak.clone();
    web.connect_create(move |web, action| create(&showing(&w, web)?, web, action));
    let w = weak.clone();
    web.connect_context_menu(move |_, menu, hit| {
        link_menu(&w, menu, hit);
        snippet_menu_item(&w, menu, hit);
        search_menu_item(&w, menu, hit);
        assistant_menu_items(&w, menu, hit);
        extension_menu_items(&w, menu, hit);
        zap_menu_item(&w, menu);
        false
    });
    if let Some(finder) = web.find_controller() {
        let w = weak.clone();
        finder.connect_found_text(move |_, count| {
            if let Some(s) = w.upgrade() {
                s.emit("found", json!({ "matched": count }));
            }
        });
        finder.connect_failed_to_find_text(move |_| {
            if let Some(s) = weak.upgrade() {
                s.emit("found", json!({ "matched": 0 }));
            }
        });
    }
}

fn set_blocking(state: &Rc<State>, value: &JsonValue) {
    state.rules.set_from_json(value);
    let mut categories: Vec<Category> = value["sets"].as_array().into_iter().flatten().filter_map(|c| c.as_str().and_then(Category::parse)).collect();
    categories.retain(|c| browser_core::site::SET_SWITCHES.iter().any(|(s, ..)| s == c));
    categories.sort();
    categories.dedup();
    filters::want_sets(categories);
}

#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod ext_display_tests;

/// Lets the view that next shows tab `to` take over the live page of tab `from`, with its history
/// and state, when a tab moves to another window or a peek becomes a tab. A page nobody takes over
/// within `HANDOFF_WAIT` is closed. Called from NSH's engine thread; the views live on the GTK thread.
pub fn hand_off(from: &str, to: &str) {
    let id = next_handoff();
    handoffs().push(Handoff { id, from: from.to_owned(), to: to.to_owned() });
    glib::MainContext::default().invoke(move || {
        glib::timeout_add_local_once(HANDOFF_WAIT, move || {
            handoffs().retain(|h| h.id != id);
            let stale: Vec<Rc<State>> = PARKED.with_borrow_mut(|p| p.extract_if(.., |(parked, _)| *parked == id).map(|(_, s)| s).collect());
            stale.iter().for_each(|s| s.drop_view());
        });
    });
}

fn next_handoff() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct Handoff {
    id: u64,
    from: String,
    to: String,
}

fn handoffs() -> std::sync::MutexGuard<'static, Vec<Handoff>> {
    HANDOFFS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn take_handoff(to: &str, except: &Rc<State>) -> Option<Rc<State>> {
    let handoff = {
        let mut h = handoffs();
        let ix = h.iter().rposition(|h| h.to == to)?;
        h.remove(ix)
    };
    PARKED.with_borrow_mut(|p| p.iter().position(|(id, _)| *id == handoff.id).map(|ix| p.remove(ix).1)).or_else(|| {
        VIEWS.with_borrow(|views| {
            views.iter().filter_map(Weak::upgrade).find(|s| *s.tab.borrow() == handoff.from && !Rc::ptr_eq(s, except) && s.web().is_some())
        })
    })
}

/// Sends `gesture::PINCH_EVENT` for a touchpad pinch that began with the page at its smallest
/// zoom; the page still gets every event.
fn pinch(state: &Rc<State>) -> gtk::GestureZoom {
    let zoom = gtk::GestureZoom::new();
    zoom.set_propagation_phase(gtk::PropagationPhase::Capture);
    let armed = Rc::new(Cell::new(false));
    let scale = Rc::new(Cell::new(1.));
    let (weak, began, from) = (Rc::downgrade(state), armed.clone(), scale.clone());
    zoom.connect_begin(move |_, _| {
        began.set(false);
        from.set(1.);
        let Some(state) = weak.upgrade() else { return };
        let began = began.clone();
        scripts::run(&state, Some(engine::page_scripts::PAGE_SCALE.to_owned()), move |_, _, answer| {
            began.set(browser_core::gesture::unzoomed(engine::page_scripts::page_scale(&answer)));
        });
    });
    let changed = scale.clone();
    zoom.connect_scale_changed(move |_, s| changed.set(s));
    let weak = Rc::downgrade(state);
    zoom.connect_end(move |_, _| {
        if armed.replace(false)
            && let Some(state) = weak.upgrade()
        {
            state.emit(browser_core::gesture::PINCH_EVENT, json!({ "scale": scale.get() }));
        }
    });
    zoom
}

/// A web view as a shell places it: `outer` holds the container of the state it shows, which
/// another view can take over (`hand_off`); `None` outside the shell.
pub struct TarnWebView(Rc<State>, Option<gtk::Box>);

/// A view's state in a container of its own, which a shell can place.
fn placed(listener: Listener) -> Rc<State> {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    container.set_hexpand(true);
    container.set_vexpand(true);
    let state = Rc::new(State { listener: RefCell::new(Some(listener)), container: Some(container), ..State::default() });
    // A split's pane takes the focus when its page is clicked; the page gets the click too.
    let pressed = gtk::GestureClick::new();
    pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(&state);
    pressed.connect_pressed(move |_, _, _, _| {
        if let Some(state) = weak.upgrade() {
            state.emit("pressed", JsonValue::Null);
        }
    });
    state.container().add_controller(pressed);
    state.container().add_controller(turns(&state));
    state.container().add_controller(pinch(&state));
    VIEWS.with_borrow_mut(|views| {
        views.retain(|v| v.strong_count() > 0);
        views.push(Rc::downgrade(&state));
    });
    state
}

/// The turn to open one pop-up that an event of the user's gives; `key_down` is whether Enter or Space is held.
fn turn_of(event: &gtk::gdk::Event, key_down: &Cell<bool>) -> Option<PopupTurn> {
    use gtk::gdk::{ButtonEvent, EventType, Key, KeyEvent};
    let opens = event.downcast_ref::<KeyEvent>().is_some_and(|k| matches!(k.keyval(), Key::Return | Key::KP_Enter | Key::ISO_Enter | Key::space));
    match event.event_type() {
        EventType::ButtonPress => event.downcast_ref::<ButtonEvent>().filter(|b| b.button() != gtk::gdk::BUTTON_SECONDARY).map(|_| PopupTurn::Click),
        EventType::TouchBegin => Some(PopupTurn::Click),
        EventType::KeyPress if opens => Some(PopupTurn::of_key(key_down.replace(true))),
        EventType::KeyRelease if opens => {
            key_down.set(false);
            None
        }
        _ => None,
    }
}

/// Each click or tap, and Enter or Space outside a field, may open one pop-up.
fn turns(state: &Rc<State>) -> gtk::EventControllerLegacy {
    use gtk::gdk::EventType;
    let input = gtk::EventControllerLegacy::new();
    input.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(state);
    input.connect_event(move |_, event| {
        let Some(state) = weak.upgrade() else { return glib::Propagation::Proceed };
        if matches!(event.event_type(), EventType::ButtonPress | EventType::TouchBegin | EventType::KeyPress) {
            state.print_refused.set(false);
        }
        if let Some(turn) = turn_of(event, &state.held)
            && (turn == PopupTurn::Click || !state.typing.get())
        {
            state.turn.set(turn);
        }
        glib::Propagation::Proceed
    });
    input
}

impl TarnWebView {
    pub fn new(listener: Listener) -> Self {
        let state = placed(listener);
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        outer.append(state.container());
        TarnWebView(state, Some(outer))
    }

    fn owns(&self) -> bool {
        self.1.as_ref().is_none_or(|outer| self.0.container().parent().as_ref() == Some(outer.upcast_ref()))
    }

    fn adopt(&mut self, source: Rc<State>) {
        let Some(outer) = &self.1 else { return };
        outer.remove(self.0.container());
        if let Some(parent) = source.container().parent().and_downcast::<gtk::Box>() {
            parent.remove(source.container());
        }
        outer.append(source.container());
        *source.listener.borrow_mut() = self.0.listener.take();
        *source.tab.borrow_mut() = self.0.tab.borrow().clone();
        if let Some(early) = source.early.take() {
            self.0 = source;
            if let Some(listener) = &*self.0.listener.borrow() {
                early.take().into_iter().for_each(|(name, data)| listener(&name, data));
            }
            return;
        }
        source.decline_all();
        if let Some(web) = source.web() {
            web.set_is_muted(source.muted.get());
        }
        match self.0.load.take() {
            Some((url, seq)) => {
                source.loaded_seq.set(Some(seq));
                *source.load.borrow_mut() = Some((url, seq));
            }
            None => source.adopted.set(true),
        }
        self.0 = source;
        let weak = Rc::downgrade(&self.0);
        glib::idle_add_local_once(move || {
            let Some((state, web)) = weak.upgrade().and_then(|s| s.web().map(|w| (s, w))) else { return };
            state.emit("committed", state.page_state(&web));
            if !web.is_loading() {
                state.emit("finished", state.page_state(&web));
            }
            if let Some(pid) = state.process.get() {
                state.emit("process", json!({ "pid": pid }));
            }
            media_changed(&Rc::downgrade(&state), &web);
        });
    }
}

impl Drop for TarnWebView {
    fn drop(&mut self) {
        if !self.owns() {
            return;
        }
        let pending = handoffs().iter().rev().find(|h| h.from == *self.0.tab.borrow()).map(|h| h.id);
        if let Some((id, web)) = pending.zip(self.0.web()) {
            web.set_is_muted(true);
            return PARKED.with_borrow_mut(|p| p.push((id, self.0.clone())));
        }
        self.0.drop_view();
    }
}

impl TarnWebView {
    pub fn widget(&self) -> gtk::Widget {
        self.1.clone().map_or_else(|| self.0.container().clone().upcast(), |outer| outer.upcast())
    }

    pub fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        if !self.owns() {
            return;
        }
        if name == "tab" {
            *self.0.tab.borrow_mut() = value.and_then(JsonValue::as_str).unwrap_or_default().to_owned();
            let tab = self.0.tab.borrow().clone();
            if let Some(source) = take_handoff(&tab, &self.0) {
                self.adopt(source);
            }
            return;
        }
        let state = &self.0;
        let null = JsonValue::Null;
        let value = value.unwrap_or(&null);
        match name {
            "extensions" => {
                state.no_extensions.set(value.as_bool() == Some(false));
                return ext::attach(state);
            }
            "burstsOf" => {
                let opener = value.as_str().filter(|tab| !tab.is_empty() && *tab != *state.tab.borrow());
                let shared = opener.and_then(|tab| {
                    VIEWS.with_borrow(|views| views.iter().filter_map(Weak::upgrade).find(|s| *s.tab.borrow() == tab).map(|s| s.bursts.borrow().clone()))
                });
                if let Some(bursts) = shared {
                    *state.bursts.borrow_mut() = bursts;
                }
                return;
            }
            "openers" => return state.openers.set(value.as_bool() == Some(true)),
            "cards" => return state.cards.set(value.as_bool() == Some(true)),
            "typing" => return state.typing.set(value.as_bool() == Some(true)),
            // A page nobody sees: each address and hop must pass `browse_refused`, and it saves nothing.
            "hidden" => {
                *state.opener.borrow_mut() = value.as_str().and_then(|u| Url::parse(u).ok());
                return;
            }
            "profile" => *state.profile.borrow_mut() = value.as_str().unwrap_or_default().to_owned(),
            "level" => state.level.set(value.as_str().and_then(ShieldLevel::parse).unwrap_or(ShieldLevel::Lockdown)),
            "inspectable" => {
                state.inspectable.set(value.as_bool() == Some(true));
                if let Some(web) = state.web() {
                    let on = inspectable(state, state.level.get());
                    if let Some(settings) = WebViewExt::settings(&web) {
                        settings.set_enable_developer_extras(on);
                    }
                    if let Some(inspector) = web.inspector().filter(|i| !on && i.web_view().is_some()) {
                        inspector.close();
                    }
                }
            }
            "levels" => {
                *state.levels.borrow_mut() = Levels::parse(value, state.level.get());
                if let Some(content) = state.content.borrow().as_ref() {
                    scripts::apply_styles(state, content);
                    scripts::apply_page_scripts(state, content);
                    scripts::apply_site_scripts(state, content);
                }
                apply_zaps(state);
            }
            "lists" => {
                let mut lists: Vec<String> = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .filter(|v| shield::groups::GROUPS.contains(v))
                    .map(str::to_owned)
                    .collect();
                lists.sort();
                lists.dedup();
                *state.lists.borrow_mut() = lists;
            }
            "styles" | "themeStyles" => {
                if name == "styles" {
                    *state.styles.borrow_mut() = scripts::styles(value);
                } else {
                    *state.theme_styles.borrow_mut() = scripts::theme_styles(value);
                }
                if let Some(content) = state.content.borrow().as_ref() {
                    scripts::apply_styles(state, content);
                }
                return;
            }
            "siteScripts" => {
                *state.site_scripts.borrow_mut() = engine::page_scripts::site_scripts_prop(value);
                if let Some(content) = state.content.borrow().as_ref() {
                    scripts::apply_site_scripts(state, content);
                }
                return;
            }
            "zaps" => {
                *state.zaps.borrow_mut() = scripts::zaps(value);
                return apply_zaps(state);
            }
            "youtube" => state.youtube.set(value.as_bool().unwrap_or(false)),
            "filtered" => state.unfiltered.set(value.as_bool() == Some(false)),
            "blocking" => return set_blocking(state, value),
            "sortDownloads" => return state.sort_downloads.set(value.as_bool().unwrap_or(false)),
            "muted" => return mute(state, value.as_bool().unwrap_or(false)),
            "gestures" => {
                state.gestures.set(value.as_bool() == Some(true));
                if let Some(web) = state.web().filter(|w| w.is_mapped()) {
                    swipes(&web, state.gestures.get());
                }
                return;
            }
            "assistantMenu" => {
                *state.assistant_menu.borrow_mut() = engine::view_policy::menu_commands(value);
                return;
            }
            "searchMenu" => {
                *state.search_menu.borrow_mut() = value.as_str().map(str::to_owned);
                return;
            }
            "pageEntries" => return state.page_entries.set(value.as_bool() == Some(true)),
            "extensionMenu" => {
                *state.extension_menu.borrow_mut() = browser_core::tarn_ext::router::PageMenu::from_json(value);
                return;
            }
            "agentSites" => {
                let sites = value.as_array().map(|sites| sites.iter().filter_map(|s| s.as_str()).map(str::to_owned).collect());
                let had = state.agent_sites.replace(sites);
                if let Some(web) = state.web().filter(|_| had.is_some()) {
                    agent_left(state, &web);
                }
                return;
            }
            "authRedirect" => {
                *state.auth_redirect.borrow_mut() = value.as_str().map(str::to_owned);
                return;
            }
            "load" => {
                *state.load.borrow_mut() = value["url"].as_str().zip(value["seq"].as_u64()).map(|(u, s)| (u.to_owned(), s));
                if state.adopted.take() {
                    state.loaded_seq.set(state.load.borrow().as_ref().map(|(_, seq)| *seq));
                }
                state.load_link.set(value["link"].as_bool() == Some(true));
                *state.load_from.borrow_mut() = value["from"].as_str().and_then(|u| Url::parse(u).ok());
                state.load_file.set(value["file"].as_bool() == Some(true));
            }
            "active" => {
                let active = value.as_bool().unwrap_or(false);
                state.container().set_visible(active);
                return;
            }
            _ => return,
        }
        schedule(state);
    }

    pub fn command(&mut self, name: &str, args: &JsonValue) {
        if !self.owns() {
            return;
        }
        let state = &self.0;
        match name {
            "answer" => return answer(state, args),
            "files" => return state.files.answer(args),
            "find" => return find(state, args),
            "clearFind" => return clear_find(state),
            "dropped" => {
                let files = args["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(str::to_owned);
                state.dropped.replace(files.collect());
                return watch_drop(state);
            }
            "cover" => return state.waiting.borrow_mut().cover(args["on"].as_bool() == Some(true)),
            "toggleInspector" => return toggle_inspector(state),
            "downloadCancel" => return session::cancel(args["id"].as_str().unwrap_or_default()),
            "downloadKeep" => return session::keep(args["id"].as_str().unwrap_or_default(), args["keep"].as_bool() == Some(true)),
            "downloadPause" | "downloadResume" => return,
            "download" => return session::download_for_extension(state, args),
            _ if scripts::command(state, name, args) => return,
            _ => {}
        }
        let Some(web) = state.web() else { return };
        match name {
            "back" if web.can_go_back() => {
                state.user_step.set(true);
                web.go_back();
            }
            "forward" if web.can_go_forward() => {
                state.user_step.set(true);
                web.go_forward();
            }
            page_history::READ => {
                if let Some(back) = page_history::read_args(args) {
                    state.emit(page_history::LIST, page_history::event(back, &history_list(&web, back)));
                }
            }
            page_history::GO => {
                let target = page_history::go_args(args).and_then(|(offset, url)| Some((web.back_forward_list()?.nth_item(offset)?, url)));
                if let Some((item, _)) = target.filter(|(item, url)| item.uri().and_then(|u| Url::parse(&u).ok()).as_ref() == Some(url)) {
                    state.user_step.set(true);
                    web.go_to_back_forward_list_item(&item);
                }
            }
            "reload" if web.uri().is_some_and(|u| !u.is_empty()) => {
                state.user_step.set(true);
                web.reload();
            }
            "reloadFromOrigin" if web.uri().is_some_and(|u| !u.is_empty()) => {
                state.user_step.set(true);
                web.reload_bypass_cache();
            }
            "reloadFresh" if web.uri().is_some_and(|u| !u.is_empty()) => {
                state.user_step.set(true);
                web.terminate_web_process();
                web.reload();
            }
            "reload" | "reloadFromOrigin" | "reloadFresh" => {
                state.loaded_seq.set(None);
                load(state, None);
            }
            "back" | "forward" => {}
            "clearCache" => session::clear_cache(&web),
            "edit" => web.execute_editing_command(args["name"].as_str().unwrap_or_default()),
            "stop" => stop(state, &web),
            "focus" => {
                web.grab_focus();
            }
            "print" if args["portal"].as_bool() == Some(true) => print::run(state, &web, PrintOperation::new(&web), false),
            "print" => {
                glib::idle_add_local_once(move || {
                    PrintOperation::new(&web).run_dialog(web.root().and_downcast::<gtk::Window>().as_ref());
                });
            }
            "pdf" => save_pdf(state, &web, args),
            "snapshot" => snapshot(state, &web, args),
            "screenshot" => screenshot(state, &web, args),
            "snapshotRect" => snapshot_rect(state, &web, args),
            "zoom" => {
                let factor = policy::zoom_factor(args["factor"].as_f64().unwrap_or(1.0));
                state.zoom.set(factor);
                web.set_zoom_level(factor);
            }
            _ => eprintln!("tarn: unknown web view command {name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_pdf_viewers_own_save_counts_as_it() {
        let viewer = |u: &str| super::from_pdf_viewer(&url::Url::parse(u).unwrap());
        assert!(viewer("blob:webkit-pdfjs-viewer://pdfjs/223014b4-8977-4e33-9283-0c7"));
        assert!(!viewer("blob:https://example.test/223014b4"));
        assert!(!viewer("https://example.test/webkit-pdfjs-viewer:"));
    }

    #[test]
    fn a_load_error_carries_the_code_the_shared_words_read() {
        use super::{PolicyError, gio, glib::Error, load_code};
        for (error, code) in [
            (Error::new(gio::ResolverError::NotFound, ""), -1003),
            (Error::new(gio::IOErrorEnum::NetworkUnreachable, ""), -1009),
            (Error::new(gio::IOErrorEnum::ConnectionRefused, ""), -1004),
            (Error::new(gio::IOErrorEnum::PartialInput, ""), -1005),
            (Error::new(gio::TlsError::Handshake, ""), -1200),
            (Error::new(PolicyError::Failed, ""), 104),
            (Error::new(super::NetworkError::Failed, ""), -998),
        ] {
            assert_eq!(load_code(&error), code, "{error:?}");
        }
    }
}
