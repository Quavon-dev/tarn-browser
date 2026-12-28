// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Instant;

use browser_core::tarn_ext::load_hold::{self, LoadHolds};
use engine::tarn_ext::{FrameId, MAX_MESSAGE_BYTES, Resources, RunAt, SCHEME, ScriptRun, World, WorldScripts, opens_as_tab, page_loads};
use engine::view_policy::PopupTurn;
use futures_channel::mpsc::UnboundedSender;
use serde_json::{Value as JsonValue, json};
use shield::ShieldLevel;
use url::Url;
use webkit6::prelude::*;
use webkit6::{
    NavigationPolicyDecision, PolicyDecision, PolicyDecisionType, ResponsePolicyDecision, URISchemeRequest, URISchemeResponse, UserContentFilter,
    UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebContext, WebView, gio, glib, gtk,
    soup,
};

use super::{State, VIEWS, filters};
use crate::data::StoreKey;

const PAGE_HANDLER: &str = "tarnExt";

/// What the views on the GTK thread tell the shell, whose thread runs the extension runtime.
pub enum Event {
    Frame(Box<Frame>),
    PageMessage {
        page: u64,
        json: String,
    },
    /// The page could not be made, closed itself or lost its process.
    PageFailed {
        page: u64,
    },
    /// The user clicked a link to a web page in the page.
    PageLink {
        page: u64,
        url: Url,
    },
    /// What the page asks of a shell that draws its pages, by a view's names for it: `files`,
    /// `notice` and `print`. A shell that does not take it leaves the page to GTK's own dialogs.
    PageAsks {
        page: u64,
        name: &'static str,
        data: JsonValue,
    },
    /// The answer to `run` for `request`: the last script's text, `None` when it did not run.
    ScriptDone {
        profile: store::Id,
        world: World,
        request: u64,
        result: Option<String>,
    },
}

/// A frame's document waits for the gate: which scripts of `worlds` may run at `url`.
pub struct Frame {
    pub request: u64,
    pub tab: String,
    pub store: String,
    pub worlds: Vec<World>,
    pub url: Url,
    pub top: Url,
    pub main: bool,
}

#[derive(Default)]
struct Store {
    worlds: Vec<Rc<WorldScripts>>,
    rules: Vec<(String, String)>,
}

type OnSize = Rc<dyn Fn(f64, f64)>;
/// Whether the shell still hears what it is told.
type Sink = Box<dyn Fn(Event) -> bool>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    static STORES: RefCell<HashMap<String, Store>> = RefCell::default();
    static HOLDS: RefCell<LoadHolds<String>> = RefCell::default();
    /// The stores' rules by id, ready for a new view before its first load.
    static COMPILED: RefCell<HashMap<String, UserContentFilter>> = RefCell::default();
    static PAGES: RefCell<HashMap<u64, Option<Rc<PageView>>>> = RefCell::default();
    static SHOWN: RefCell<HashMap<u64, glib::WeakRef<gtk::Box>>> = RefCell::default();
    static SIZED: RefCell<HashMap<u64, OnSize>> = RefCell::default();
    static NEXT_REQUEST: Cell<u64> = const { Cell::new(0) };
    static SCHEME_READY: Cell<bool> = const { Cell::new(false) };
}

pub(super) enum Added {
    Script(UserScript),
    Sheet(UserStyleSheet),
}

#[derive(Default)]
pub(super) struct Ext {
    pub(super) store: RefCell<Option<String>>,
    pub(super) worlds: RefCell<BTreeMap<World, Rc<WorldScripts>>>,
    pub(super) handlers: RefCell<Vec<World>>,
    signals: RefCell<Vec<(World, glib::SignalHandlerId)>>,
    main_worlds: RefCell<Vec<World>>,
    tokens: RefCell<HashMap<World, String>>,
    responded: Cell<bool>,
    item: RefCell<Option<webkit6::BackForwardListItem>>,
    kept: RefCell<Vec<(webkit6::BackForwardListItem, HashMap<World, String>)>>,
    pub(super) allowed: RefCell<BTreeMap<(World, usize), Vec<String>>>,
    /// Paths a script may not run at since the page loaded, whatever the query (`reached`).
    barred: RefCell<BTreeSet<((World, usize), String)>>,
    pub(super) added: RefCell<Vec<Added>>,
    held: RefCell<HashMap<u64, (PolicyDecision, Url, bool)>>,
    pub(super) filters: RefCell<Vec<String>>,
    pub(super) waiting_load: RefCell<Option<Option<String>>>,
}

/// Runs `work` on the GTK thread, which owns every web view; the shell calls from its own thread.
fn on_gtk(work: impl FnOnce() + Send + 'static) {
    drop(glib::MainContext::default().spawn(async move { work() }));
}

pub fn connect(sink: UnboundedSender<Event>) {
    listen(move |event| !matches!(event, Event::PageAsks { .. }) && sink.unbounded_send(event).is_ok());
}

pub fn listen(sink: impl Fn(Event) -> bool + Send + 'static) {
    on_gtk(move || SINK.with_borrow_mut(|s| *s = Some(Box::new(sink))));
}

fn tell(event: Event) -> bool {
    SINK.with_borrow(|s| s.as_ref().is_some_and(|sink| sink(event)))
}

/// The worlds of every view of the persistent store `store`, current and future.
pub fn set_scripts(store: String, worlds: Vec<WorldScripts>) {
    on_gtk(move || {
        STORES.with_borrow_mut(|s| s.entry(store.clone()).or_default().worlds = worlds.into_iter().map(Rc::new).collect());
        refresh(&store);
    });
}

/// The installs' network rules for the views of `store`, as `(filter id, content rule list)`.
pub fn set_rules(store: String, rules: Vec<(String, String)>) {
    on_gtk(move || {
        STORES.with_borrow_mut(|stores| {
            let old = std::mem::replace(&mut stores.entry(store.clone()).or_default().rules, rules);
            let unused = |id: &String| !stores.values().any(|s| s.rules.iter().any(|(i, _)| i == id));
            let gone: Vec<String> = old.into_iter().map(|(id, _)| id).filter(unused).collect();
            COMPILED.with_borrow_mut(|c| c.retain(|id, _| !gone.contains(id)));
        });
        refresh(&store);
    });
}

/// Compiles rules `set_rules` will name by `id`, so that they are there for the next load; says
/// whether they compiled.
pub fn compile_rules(id: String, source: String, done: impl FnOnce(bool) + 'static) {
    filters::compile_one(id.clone(), source, move |filter| {
        let compiled = filter.is_some();
        COMPILED.with_borrow_mut(|c| c.extend(filter.map(|f| (id, f))));
        done(compiled);
    });
}

/// The loads of the views of `store` wait for `installs` and their rule lists, at most
/// `load_hold::LIMIT` from now.
pub fn hold_loads(store: String, installs: HashSet<String>) {
    on_gtk(move || {
        let Some(hold) = HOLDS.with_borrow_mut(|h| h.open(store.clone(), installs)) else { return };
        glib::timeout_add_local_once(load_hold::LIMIT, move || {
            if HOLDS.with_borrow_mut(|h| h.expire(&store, hold)) {
                resume(&store);
            }
        });
    });
}

/// The shell loaded the installs of `store` and handed over their rules.
pub fn release_loads(store: String) {
    on_gtk(move || {
        HOLDS.with_borrow_mut(|h| h.loaded(&store, |_| true));
        settle(&store);
    });
}

/// Lets the loads of the views of `store` go once nothing holds them.
fn settle(store: &str) {
    if HOLDS.with_borrow_mut(|h| h.ready(&store.to_owned(), |_| true)) {
        resume(store);
    }
}

fn view_store(state: &State) -> Option<String> {
    StoreKey::parse(&state.profile.borrow()).filter(|_| !state.no_extensions.get()).and_then(|key| store_of(&key, &state.tab.borrow(), state.level.get()))
}

/// Whether the view's load waits for its store's hold.
pub(super) fn waits(state: &State) -> bool {
    view_store(state).is_some_and(|id| HOLDS.with_borrow(|h| h.held(&id)))
}

fn resume(store: &str) {
    for state in live_views().into_iter().filter(|s| view_store(s).as_deref() == Some(store)) {
        if let Some(current) = state.ext.waiting_load.take() {
            super::load(&state, current);
        }
    }
}

/// The store whose extensions a view runs: a persistent store's tab below Lockdown. A shell that
/// names its views `page-` says by the `extensions` prop which of them are such tabs.
pub fn store_of(key: &StoreKey, tab: &str, level: ShieldLevel) -> Option<String> {
    match key {
        StoreKey::Persistent(id) if (tab.starts_with("false-") || tab.starts_with("page-")) && level != ShieldLevel::Lockdown => Some(id.clone()),
        _ => None,
    }
}

/// WebKit user-content patterns that match exactly `url`'s document, query included, with or
/// without a fragment (WebKit's patterns name no port); `None` where a `*` in the host or path would
/// widen the match. WebKit compares no query, so one in the query is as good as any other.
fn patterns(url: &Url) -> Option<Vec<String>> {
    let host = url.host_str()?;
    if !matches!(url.scheme(), "http" | "https") || host.contains('*') || url.path().contains('*') {
        return None;
    }
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    let base = format!("{}://{host}{}{query}", url.scheme(), url.path());
    Some(vec![format!("{base}#*"), base])
}

/// Adds or takes out one document's patterns for a script; an entry left empty goes, since an
/// empty allow-list would match every page. True when the entry changed.
fn allow(allowed: &mut BTreeMap<(World, usize), Vec<String>>, key: (World, usize), list: &[String], want: bool) -> bool {
    let entry = allowed.entry(key.clone()).or_default();
    let has = list.iter().all(|p| entry.contains(p));
    if want && !has {
        entry.extend(list.iter().cloned());
    } else if !want {
        entry.retain(|p| !list.contains(p));
    }
    if entry.is_empty() {
        allowed.remove(&key);
    }
    want != has
}

fn path(pattern: &str) -> &str {
    pattern.split(['?', '#']).next().unwrap_or_default()
}

/// WebKit compares no query with a pattern, so a script gets its documents' paths, less those the
/// gate refused it with another query.
fn reached<'a>(key: &(World, usize), list: &'a [String], barred: &BTreeSet<((World, usize), String)>) -> BTreeSet<&'a str> {
    list.iter().map(|p| path(p)).filter(|p| !barred.contains(&(key.clone(), (*p).to_owned()))).collect()
}

const TOKEN: usize = 32;

/// WebKitGTK names no frame for a script message, so the main frame's document draws a token,
/// says it first, and starts every message with it; a subframe never learns it.
fn transport(world: &World) -> String {
    let name = serde_json::to_string(world.name()).unwrap_or_default();
    format!(
        "(function () {{ const h = window.top === window && window.webkit && window.webkit.messageHandlers ? window.webkit.messageHandlers[{name}] : null; \
         let token = ''; if (h) {{ const b = new Uint8Array({half}); crypto.getRandomValues(b); token = Array.from(b, x => x.toString(16).padStart(2, '0')).join(''); h.postMessage(token); }} \
         globalThis.__tarnExtPost = s => {{ if (!h) throw new Error('unavailable'); h.postMessage(token + String(s)); }}; }})();\n",
        half = TOKEN / 2
    )
}

fn untoken(state: &State, world: &World, message: String) -> Option<String> {
    let mut tokens = state.ext.tokens.borrow_mut();
    if let Some(token) = tokens.get(world) {
        return message.strip_prefix(token.as_str()).map(str::to_owned);
    }
    if message.len() == TOKEN && message.bytes().all(|b| b.is_ascii_hexdigit()) && state.ext.main_worlds.borrow().contains(world) {
        tokens.insert(world.clone(), message);
    }
    None
}

fn time(run_at: RunAt) -> UserScriptInjectionTime {
    match run_at {
        RunAt::DocumentStart => UserScriptInjectionTime::Start,
        RunAt::DocumentEnd | RunAt::DocumentIdle => UserScriptInjectionTime::End,
    }
}

fn frames(all: bool) -> UserContentInjectedFrames {
    if all { UserContentInjectedFrames::AllFrames } else { UserContentInjectedFrames::TopFrame }
}

fn sync(state: &State) {
    let Some(content) = state.content.borrow().clone() else { return };
    for added in state.ext.added.borrow_mut().drain(..) {
        match added {
            Added::Script(s) => content.remove_script(&s),
            Added::Sheet(s) => content.remove_style_sheet(&s),
        }
    }
    let worlds = state.ext.worlds.borrow();
    let (allowed, barred) = (state.ext.allowed.borrow(), state.ext.barred.borrow());
    let mut added = Vec::new();
    for (world, scripts) in worlds.iter() {
        let mine: Vec<(&Rc<WorldScripts>, usize, Vec<&str>)> = allowed
            .range((world.clone(), 0)..=(world.clone(), usize::MAX))
            .map(|(key, list)| (scripts, key.1, reached(key, list, &barred).into_iter().collect::<Vec<_>>()))
            .filter(|(_, _, list)| !list.is_empty())
            .collect();
        if mine.is_empty() {
            continue;
        }
        let mut every: Vec<&str> = mine.iter().flat_map(|(_, _, l)| l.iter().copied()).collect();
        every.sort_unstable();
        every.dedup();
        let any_frame = mine.iter().any(|(s, ix, _)| s.scripts.get(*ix).is_some_and(|c| c.all_frames));
        let boot = format!("{}{}", transport(world), scripts.bootstrap);
        added.push(Added::Script(UserScript::for_world(&boot, frames(any_frame), UserScriptInjectionTime::Start, world.name(), &every, &[])));
        for (scripts, ix, list) in mine {
            let Some(script) = scripts.scripts.get(ix) else { continue };
            for css in &script.css {
                added.push(Added::Sheet(UserStyleSheet::for_world(css, frames(script.all_frames), UserStyleLevel::User, world.name(), &list, &[])));
            }
            for js in &script.js {
                added.push(Added::Script(UserScript::for_world(js, frames(script.all_frames), time(script.run_at), world.name(), &list, &[])));
            }
        }
    }
    for a in &added {
        match a {
            Added::Script(s) => content.add_script(s),
            Added::Sheet(s) => content.add_style_sheet(s),
        }
    }
    *state.ext.added.borrow_mut() = added;
}

/// Records the gate's answer for one document: each script of a world may run where it said so.
fn record(state: &State, url: &Url, main: bool, runs: &[(World, Vec<usize>)]) -> bool {
    let Some(list) = patterns(url) else { return false };
    let worlds = state.ext.worlds.borrow();
    let (mut allowed, mut barred) = (state.ext.allowed.borrow_mut(), state.ext.barred.borrow_mut());
    let mut changed = false;
    if main {
        *state.ext.main_worlds.borrow_mut() = runs.iter().filter(|(_, r)| !r.is_empty()).map(|(w, _)| w.clone()).collect();
    }
    for (world, scripts) in worlds.iter() {
        let run = runs.iter().find(|(w, _)| w == world).map(|(_, r)| r.as_slice()).unwrap_or_default();
        for (ix, _) in scripts.scripts.iter().enumerate().filter(|(_, s)| main || s.all_frames) {
            let (key, runs) = ((world.clone(), ix), run.contains(&ix));
            changed |= allow(&mut allowed, key.clone(), &list, runs);
            if let Some(p) = list.first().filter(|_| !runs) {
                changed |= barred.insert((key.clone(), path(p).to_owned())) && allowed.contains_key(&key);
            }
        }
    }
    changed
}

pub(super) fn started(state: &State) {
    state.ext.responded.set(false);
    for (_, (decision, _, _)) in state.ext.held.borrow_mut().drain() {
        decision.ignore();
    }
    state.ext.main_worlds.borrow_mut().clear();
    state.ext.barred.borrow_mut().clear();
    let had = !state.ext.allowed.borrow().is_empty();
    state.ext.allowed.borrow_mut().clear();
    if had {
        sync(state);
    }
}

pub(super) fn moved(state: &State, web: &WebView) {
    *state.ext.item.borrow_mut() = web.back_forward_list().and_then(|l| l.current_item());
}

pub(super) fn committed(state: &State, web: &WebView) {
    let list = web.back_forward_list();
    let item = list.as_ref().and_then(|l| l.current_item());
    let outgoing = state.ext.tokens.take();
    let mut kept = state.ext.kept.borrow_mut();
    if let Some(left) = state.ext.item.replace(item.clone())
        && !outgoing.is_empty()
    {
        kept.retain(|(i, _)| *i != left);
        kept.push((left, outgoing));
    }
    let listed: Vec<webkit6::BackForwardListItem> = list.map(|l| l.back_list().into_iter().chain(l.forward_list()).collect()).unwrap_or_default();
    let restored = item.filter(|_| !state.ext.responded.replace(false));
    if let Some(ix) = restored.and_then(|item| kept.iter().position(|(i, _)| *i == item)) {
        *state.ext.tokens.borrow_mut() = kept.remove(ix).1;
    }
    kept.retain(|(i, _)| listed.contains(i));
}

/// Holds a frame's document, which the view would show, until the shell's gate has said which
/// scripts may run in it; false when the view runs no extension, the address takes none, or the
/// shell cannot be asked or a subframe has no committed top page, when no script may run at the
/// address. A subframe is gated against the page committed in the main frame, which is still the
/// one it belongs to while a main-frame load is pending.
pub(super) fn hold(state: &State, response: &ResponsePolicyDecision) -> bool {
    if response.is_main_frame_main_resource() {
        state.ext.responded.set(true);
    }
    let Some(store) = state.ext.store.borrow().clone() else { return false };
    let worlds: Vec<World> = state.ext.worlds.borrow().keys().cloned().collect();
    let url = response.response().and_then(|r| r.uri()).and_then(|u| Url::parse(&u).ok());
    let Some(url) = url.filter(|u| !worlds.is_empty() && patterns(u).is_some()) else { return false };
    let main = response.is_main_frame_main_resource();
    let top = if main { Some(url.clone()) } else { state.page.borrow().clone() };
    let request = NEXT_REQUEST.replace(NEXT_REQUEST.get() + 1) + 1;
    let tab = state.tab.borrow().clone();
    let asked = top.is_some_and(|top| tell(Event::Frame(Box::new(Frame { request, tab, store, worlds, url: url.clone(), top, main }))));
    if !asked {
        if record(state, &url, main, &[]) {
            sync(state);
        }
        return false;
    }
    state.ext.held.borrow_mut().insert(request, (response.clone().upcast(), url, main));
    true
}

/// The gate's answer to a held document: what it allowed may run there, then the document loads.
pub fn answer(request: u64, runs: Vec<(World, Vec<usize>)>) {
    on_gtk(move || {
        for state in live_views() {
            let Some((decision, url, main)) = state.ext.held.borrow_mut().remove(&request) else { continue };
            if record(&state, &url, main, &runs) {
                sync(&state);
            }
            return decision.use_();
        }
    });
}

fn register(state: &Rc<State>, content: &UserContentManager, world: &World) {
    if state.ext.handlers.borrow().contains(world) {
        return;
    }
    content.register_script_message_handler(world.name(), Some(world.name()));
    let weak = Rc::downgrade(state);
    let (name, from) = (world.name().to_owned(), world.clone());
    let signal = content.connect_script_message_received(Some(world.name()), move |_, value| {
        let Some(state) = weak.upgrade() else { return };
        if !value.is_string() {
            return;
        }
        let Some(mut json) = untoken(&state, &from, value.to_str().to_string()) else { return };
        if json.len() > MAX_MESSAGE_BYTES {
            let cut = (MAX_MESSAGE_BYTES + 1..=json.len()).find(|i| json.is_char_boundary(*i)).unwrap_or(json.len());
            json.truncate(cut);
        }
        state.emit("extensionMessage", json!({ "world": name, "frame": FrameId::MAIN.0, "json": json }));
    });
    state.ext.handlers.borrow_mut().push(world.clone());
    state.ext.signals.borrow_mut().push((world.clone(), signal));
}

fn remove_world(state: &State, content: &UserContentManager, world: &World) {
    state.ext.worlds.borrow_mut().remove(world);
    state.ext.allowed.borrow_mut().retain(|(w, _), _| w != world);
    if state.ext.handlers.borrow().contains(world) {
        content.unregister_script_message_handler(world.name(), Some(world.name()));
    }
    state.ext.handlers.borrow_mut().retain(|w| w != world);
    let (gone, kept): (Vec<_>, Vec<_>) = state.ext.signals.take().into_iter().partition(|(w, _)| w == world);
    *state.ext.signals.borrow_mut() = kept;
    gone.into_iter().for_each(|(_, id)| content.disconnect(id));
    state.ext.tokens.borrow_mut().remove(world);
}

pub(super) fn attach(state: &Rc<State>) {
    let Some(content) = state.content.borrow().clone() else { return };
    let store = view_store(state);
    let (worlds, rules) = store
        .as_ref()
        .and_then(|id| STORES.with_borrow(|s| s.get(id).map(|s| (s.worlds.clone(), s.rules.clone()))))
        .filter(|(w, _)| !w.is_empty())
        .unwrap_or_default();
    *state.ext.store.borrow_mut() = store.filter(|_| !worlds.is_empty());
    let keep: Vec<World> = worlds.iter().map(|w| w.world.clone()).collect();
    let gone: Vec<World> = state.ext.worlds.borrow().keys().filter(|w| !keep.contains(w)).cloned().collect();
    gone.iter().for_each(|w| remove_world(state, &content, w));
    for scripts in worlds {
        register(state, &content, &scripts.world);
        state.ext.worlds.borrow_mut().insert(scripts.world.clone(), scripts);
    }
    let wanted: Vec<String> = rules.iter().map(|(id, _)| id.clone()).collect();
    let old: Vec<String> = state.ext.filters.borrow().iter().filter(|id| !wanted.contains(id)).cloned().collect();
    old.iter().for_each(|id| content.remove_filter_by_id(id));
    state.ext.filters.borrow_mut().retain(|id| wanted.contains(id));
    for (id, source) in rules {
        if state.ext.filters.borrow().contains(&id) {
            continue;
        }
        state.ext.filters.borrow_mut().push(id.clone());
        if let Some(filter) = COMPILED.with_borrow(|c| c.get(&id).cloned()) {
            content.add_filter(&filter);
            continue;
        }
        let weak = Rc::downgrade(state);
        let wanted = id.clone();
        let held = view_store(state).map(|store| {
            let token = HOLDS.with_borrow_mut(|h| h.compiling(&store));
            (store, token)
        });
        filters::compile_one(id, source, move |filter| {
            if let Some(state) = weak.upgrade()
                && let Some(filter) = filter
                && state.ext.filters.borrow().contains(&wanted)
                && let Some(content) = state.content.borrow().as_ref()
            {
                content.add_filter(&filter);
            }
            if let Some((store, token)) = held {
                HOLDS.with_borrow_mut(|h| h.compiled(&store, token));
                settle(&store);
            }
        });
    }
    sync(state);
}

pub(super) fn detach(state: &State) {
    for (_, (decision, _, _)) in state.ext.held.borrow_mut().drain() {
        decision.ignore();
    }
    state.ext.handlers.borrow_mut().clear();
    state.ext.signals.borrow_mut().clear();
    state.ext.tokens.borrow_mut().clear();
    state.ext.main_worlds.borrow_mut().clear();
    state.ext.added.borrow_mut().clear();
    state.ext.filters.borrow_mut().clear();
    state.ext.allowed.borrow_mut().clear();
    state.ext.barred.borrow_mut().clear();
}

fn live_views() -> Vec<Rc<State>> {
    VIEWS.with_borrow(|views| views.iter().filter_map(std::rc::Weak::upgrade).collect())
}

fn refresh(store: &str) {
    for state in live_views() {
        let key = StoreKey::parse(&state.profile.borrow());
        if matches!(key, Some(StoreKey::Persistent(id)) if id == store) {
            attach(&state);
        }
    }
}

fn receive(json: &str) -> String {
    engine::tarn_ext::receive(json)
}

/// Calls `__tarnExtReceive(json)` in `world` of the main frame of the views of `tab` (every
/// view for `None`); a subframe or a world the view does not run is dropped.
pub fn post(tab: Option<String>, world: World, frame: Option<FrameId>, json: String) {
    on_gtk(move || {
        if frame.is_some_and(|f| f != FrameId::MAIN) {
            return;
        }
        let script = receive(&json);
        for state in live_views().into_iter().filter(|s| tab.as_ref().is_none_or(|t| *s.tab.borrow() == *t)) {
            if let Some(web) = state.web().filter(|_| state.ext.worlds.borrow().contains_key(&world)) {
                web.evaluate_javascript(&script, Some(world.name()), None, None::<&gio::Cancellable>, |_| {});
            }
        }
    });
}

/// Runs `run` (`engine::tarn_ext::run_scripts`) in `world` of the top frame of the view of `tab`,
/// answered once with `Event::ScriptDone`: the last script's text, empty for another value, and
/// `None` when one threw, the page changed, no view of the tab with a page runs the world, or
/// `run` names only subframes, which WebKitGTK cannot address (`docs/nsh-plan.md`).
pub fn run(profile: store::Id, tab: String, world: World, run: ScriptRun, request: u64) {
    let from = world.clone();
    run_then(tab, world, run, move |result| {
        tell(Event::ScriptDone { profile, world: from, request, result });
    });
}

/// As `run`, with the answer to `answer` instead.
pub fn run_then(tab: String, world: World, run: ScriptRun, answer: impl FnOnce(Option<String>) + Send + 'static) {
    on_gtk(move || {
        let view = live_views().into_iter().find(|s| *s.tab.borrow() == tab && s.ext.worlds.borrow().contains_key(&world));
        let web = view.and_then(|s| s.web()).filter(|w| w.uri().is_some_and(|u| !u.is_empty()));
        let top = run.frames.reaches(FrameId::MAIN);
        let scripts = if top { engine::tarn_ext::run_scripts(&run, &transport(&world)) } else { Vec::new() };
        let (Some(web), Some(last)) = (web, scripts.len().checked_sub(1)) else { return answer(None) };
        let mut answer = Some(answer);
        for (ix, script) in scripts.iter().enumerate() {
            let done = answer.take_if(|_| ix == last);
            web.evaluate_javascript(script, Some(world.name()), None, None::<&gio::Cancellable>, move |result| {
                if let Some(answer) = done {
                    answer(result.ok().map(|v| if v.is_string() { v.to_str().to_string() } else { String::new() }));
                }
            });
        }
    });
}

/// A shell-owned view of an extension's own page (`tarn-extension://<origin>/`): hidden for the
/// background, shown for the popup. The shim runs in its main world, which only the
/// extension's own documents reach.
pub struct PageView {
    web: WebView,
    origin: String,
    resources: Resources,
    content: UserContentManager,
    filters: RefCell<Vec<String>>,
    /// Counts `attach` calls, so rules compiled for an older change never replace newer ones.
    changes: Cell<u64>,
    /// The change whose rules are attached; the page loads only while it is the latest.
    attached: Cell<u64>,
    pending: RefCell<Option<Url>>,
    /// Messages for the page held until the latest change's rules are attached, in order; they
    /// belong to the document that is showing, so a new document drops them when it commits.
    held: RefCell<Vec<String>>,
    servers: RefCell<(Option<String>, Vec<String>)>,
    /// What the user last did in the page, which may open one tab. WebKit takes a script of the shell's,
    /// such as an answer to the page, for the user's as well.
    turn: Cell<PopupTurn>,
    key_down: Cell<bool>,
    opened: RefCell<VecDeque<Instant>>,
    files: super::fields::Files,
}

impl PageView {
    fn replace_filters(&self, filters: &[UserContentFilter]) {
        let ids: Vec<String> = filters.iter().filter_map(|f| f.identifier().map(|i| i.to_string())).collect();
        filters.iter().for_each(|f| self.content.add_filter(f));
        self.filters.borrow().iter().filter(|old| !ids.contains(old)).for_each(|old| self.content.remove_filter_by_id(old));
        *self.filters.borrow_mut() = ids;
    }

    /// Whether a link may open a tab, which uses the user's click or key up.
    fn opens_tab(&self) -> bool {
        self.turn.take().admit(false, &mut self.opened.borrow_mut(), Instant::now())
    }
}

impl Drop for PageView {
    fn drop(&mut self) {
        self.web.stop_loading();
        if let Some(parent) = self.web.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) {
            parent.remove(&self.web);
        }
        self.web.try_close();
    }
}

/// Calls `__tarnExtReceive(json)` in the main world of page `page`; while its rules change, once
/// the new ones are attached.
pub fn post_page(page: u64, json: String) {
    on_gtk(move || {
        let Some(view) = PAGES.with_borrow(|p| p.get(&page).cloned().flatten()) else { return };
        if view.attached.get() != view.changes.get() {
            return view.held.borrow_mut().push(json);
        }
        evaluate(&view.web, &json);
    });
}

/// Runs an editing command (`Copy`, `Paste` and so on) in page `page`.
pub fn edit_page(page: u64, name: &'static str) {
    on_gtk(move || live_page(page).iter().for_each(|view| view.web.execute_editing_command(name)));
}

fn evaluate(web: &WebView, json: &str) {
    web.evaluate_javascript(&receive(json), None, None, None::<&gio::Cancellable>, |_| {});
}

/// The user's pick for a file field of page `page` (`Event::PageAsks`).
pub fn answer_files(page: u64, args: JsonValue) {
    on_gtk(move || {
        if let Some(page) = live_page(page) {
            page.files.answer(&args);
        }
    });
}

pub fn close_page(page: u64) {
    on_gtk(move || {
        SHOWN.with_borrow_mut(|s| s.remove(&page));
        SIZED.with_borrow_mut(|s| s.remove(&page));
        drop(PAGES.with_borrow_mut(|p| p.remove(&page)));
    });
}

fn place(page: u64, view: &PageView) {
    let Some(container) = SHOWN.with_borrow_mut(|s| s.remove(&page)).and_then(|c| c.upgrade()) else { return };
    if view.web.parent().is_none() {
        view.web.set_hexpand(true);
        view.web.set_vexpand(true);
        container.append(&view.web);
    }
}

/// Tells `sized` the width and height page `page` asks for (`page_scripts::popup_size`) each time
/// it has loaded.
pub fn on_size(page: u64, sized: impl Fn(f64, f64) + 'static) {
    SIZED.with_borrow_mut(|s| s.insert(page, Rc::new(sized)));
}

fn measure(id: u64, web: &WebView) {
    // A second look catches a popup whose script fills it in just after the load.
    for delay in [0, 300] {
        let web = web.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
            let Some(web) = web.upgrade() else { return };
            web.call_async_javascript_function(
                engine::page_scripts::POPUP_SIZE_SCRIPT,
                None,
                Some(super::scripts::WORLD),
                None,
                None::<&gio::Cancellable>,
                move |result| {
                    let answer = result.ok().filter(|v| v.is_string()).map(|v| v.to_str().to_string()).unwrap_or_default();
                    let sized = SIZED.with_borrow(|s| s.get(&id).cloned());
                    if let (Some((width, height)), Some(sized)) = (engine::page_scripts::popup_size(&answer), sized) {
                        sized(width, height);
                    }
                },
            );
        });
    }
}

/// Shows page `page` in `container` now, or once it is made.
pub fn show_page(page: u64, container: &gtk::Box) {
    SHOWN.with_borrow_mut(|s| s.insert(page, container.downgrade()));
    if let Some(view) = PAGES.with_borrow(|p| p.get(&page).cloned().flatten()) {
        place(page, &view);
    }
}

fn loads(url: &str, origin: &str, main_frame: bool) -> bool {
    Url::parse(url).is_ok_and(|u| page_loads(&u, origin, main_frame))
}

fn respond(request: &URISchemeRequest, status: u16, mime: &str, csp: Option<&str>, body: Vec<u8>) {
    let length = body.len() as i64;
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(body));
    let response = URISchemeResponse::new(&stream, length);
    response.set_status(u32::from(status), None);
    response.set_content_type(mime);
    let headers = soup::MessageHeaders::new(soup::MessageHeadersType::Response);
    headers.append("Content-Type", mime);
    if let Some(csp) = csp {
        headers.append("Content-Security-Policy", csp);
    }
    headers.append("X-Content-Type-Options", "nosniff");
    response.set_http_headers(headers);
    request.finish_with_response(&response);
}

fn serve(request: &URISchemeRequest) {
    let url = request.uri().and_then(|u| Url::parse(&u).ok());
    let viewer = request.web_view();
    let page = PAGES.with_borrow(|pages| {
        pages.values().flatten().find(|p| Some(&p.web) == viewer.as_ref() && url.as_ref().and_then(Url::host_str) == Some(p.origin.as_str())).cloned()
    });
    match (page, url) {
        (Some(page), Some(url)) => {
            let r = (page.resources)(&url);
            respond(request, r.status, r.mime, r.csp, r.body);
        }
        _ => respond(request, 403, "text/plain", Some(browser_core::tarn_ext::resources::PAGE_CSP), Vec::new()),
    }
}

fn register_scheme() {
    if SCHEME_READY.replace(true) {
        return;
    }
    let Some(context) = WebContext::default() else { return };
    if let Some(security) = context.security_manager() {
        security.register_uri_scheme_as_secure(SCHEME);
        security.register_uri_scheme_as_display_isolated(SCHEME);
    }
    context.register_uri_scheme(SCHEME, serve);
}

fn page_transport() -> String {
    format!(
        "(function () {{ const h = window.top === window && window.webkit && window.webkit.messageHandlers ? window.webkit.messageHandlers.{PAGE_HANDLER} : null; \
         globalThis.__tarnExtPost = s => {{ if (!h) throw new Error('unavailable'); h.postMessage(String(s)); }}; }})();\n"
    )
}

pub struct PageSpec {
    pub key: StoreKey,
    pub level: ShieldLevel,
    pub lists: Vec<String>,
    pub origin: String,
    pub url: Url,
    pub bootstrap: String,
    pub resources: Resources,
    /// The page's own content rules in place of the built-in list (`Servers::rules`).
    pub rules: Option<String>,
    pub cors: Vec<String>,
}

/// Makes page `page` from `spec`; its messages go to the shell as `Event::PageMessage`.
pub fn open_page(page: u64, spec: PageSpec) {
    on_gtk(move || make_page(page, spec));
}

/// The page could not be made or ended: it goes, and the shell hears so.
fn failed(id: u64) {
    SHOWN.with_borrow_mut(|s| s.remove(&id));
    SIZED.with_borrow_mut(|s| s.remove(&id));
    drop(PAGES.with_borrow_mut(|p| p.remove(&id)));
    tell(Event::PageFailed { page: id });
}

fn ended(id: u64) {
    on_gtk(move || {
        if live_page(id).is_some() {
            failed(id);
        }
    });
}

#[cfg(test)]
pub(super) fn clicked(page: u64) {
    live_page(page).iter().for_each(|page| page.turn.set(PopupTurn::Click));
}

fn live_page(id: u64) -> Option<Rc<PageView>> {
    PAGES.with_borrow(|p| p.get(&id).cloned().flatten())
}

/// The built-in list at `level`, or the page's own `rules` in its place, and the switched-on `lists`.
fn page_filters(level: ShieldLevel, lists: Vec<String>, origin: String, rules: Option<String>, then: impl FnOnce(Option<Vec<UserContentFilter>>) + 'static) {
    filters::with_filters(level, lists, move |result| {
        let Ok(all) = result else { return then(None) };
        let Some(json) = rules else { return then(Some(all)) };
        let hash = shield::groups::hex(shield::lists::fingerprint(&[json.as_str()]));
        filters::compile_one(format!("tarn-page-{origin}-{}", &hash[..16]), json, move |own| {
            then(own.map(|own| std::iter::once(own).chain(all.into_iter().skip(1)).collect()));
        });
    });
}

/// Puts the rules of a new change in place once compiled, unless a later change came first; with
/// `cors`, the change's own rules, it then sets them and loads what waits. A failure closes the page.
fn attach_rules(id: u64, page: &PageView, level: ShieldLevel, lists: Vec<String>, rules: Option<String>, cors: Option<Vec<String>>) {
    let change = page.changes.get() + 1;
    page.changes.set(change);
    page_filters(level, lists, page.origin.clone(), rules, move |found| {
        let Some(page) = live_page(id) else { return };
        let stale = if cors.is_some() { page.changes.get() != change } else { page.attached.get() > change };
        if stale {
            return;
        }
        let Some(found) = found else {
            page.web.stop_loading();
            page.held.take();
            return failed(id);
        };
        page.replace_filters(&found);
        page.attached.set(change);
        if let Some(cors) = cors {
            set_cors(&page.web, &cors);
            page.held.take().iter().for_each(|json| evaluate(&page.web, json));
            if let Some(url) = page.pending.take() {
                page.web.load_uri(url.as_str());
            }
        }
    });
}

fn set_cors(web: &WebView, cors: &[String]) {
    web.set_cors_allowlist(&cors.iter().map(String::as_str).collect::<Vec<_>>());
}

/// Gives open page `page` new rules and CORS patterns (`PageSpec::rules`, `cors`). Until its new
/// rules are attached it reads nothing across origins and keeps at least the built-in rules.
pub fn set_servers(page: u64, level: ShieldLevel, lists: Vec<String>, rules: Option<String>, cors: Vec<String>) {
    on_gtk(move || {
        let Some(view) = live_page(page) else { return };
        let given = (rules.clone(), cors.clone());
        if *view.servers.borrow() == given && rules.is_some() {
            return;
        }
        *view.servers.borrow_mut() = given;
        set_cors(&view.web, &[]);
        if let Some(builtin) = filters::ready_filters(level, &lists) {
            view.replace_filters(&builtin);
        }
        if rules.is_some() {
            attach_rules(page, &view, level, lists.clone(), None, None);
        }
        attach_rules(page, &view, level, lists, rules, Some(cors));
    });
}

fn make_page(id: u64, spec: PageSpec) {
    register_scheme();
    let PageSpec { key, level, lists, origin, url, bootstrap, resources, rules, cors } = spec;
    let Some(session) = super::session::acquire(&key) else { return failed(id) };
    let content = UserContentManager::new();
    let source = format!("{}{bootstrap}", page_transport());
    let own_pages = format!("{SCHEME}://{origin}/*");
    content.add_script(&UserScript::new(&source, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, &[own_pages.as_str()], &[]));
    content.register_script_message_handler(PAGE_HANDLER, None);
    let web = WebView::builder().network_session(&session).user_content_manager(&content).build();
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_javascript(true);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_enable_developer_extras(false);
    }
    let page = Rc::new(PageView {
        web: web.clone(),
        origin: origin.clone(),
        resources,
        content: content.clone(),
        filters: RefCell::default(),
        changes: Cell::new(0),
        attached: Cell::new(0),
        pending: RefCell::new(Some(url)),
        held: RefCell::default(),
        servers: RefCell::new((rules.clone(), cors.clone())),
        turn: Cell::default(),
        key_down: Cell::default(),
        opened: RefCell::default(),
        files: Default::default(),
    });
    PAGES.with_borrow_mut(|pages| pages.insert(id, Some(page.clone())));
    let input = gtk::EventControllerLegacy::new();
    input.set_propagation_phase(gtk::PropagationPhase::Capture);
    let used = Rc::downgrade(&page);
    input.connect_event(move |_, event| {
        if let Some(page) = used.upgrade()
            && let Some(turn) = super::turn_of(event, &page.key_down)
        {
            page.turn.set(turn);
        }
        glib::Propagation::Proceed
    });
    web.add_controller(input);
    let used = Rc::downgrade(&page);
    let base = origin.clone();
    web.connect_decide_policy(move |_, decision, kind| {
        let action = decision.downcast_ref::<NavigationPolicyDecision>().and_then(|d| d.navigation_action());
        let uri = action.as_ref().and_then(|a| a.request()).and_then(|r| r.uri()).map(|u| u.to_string());
        match kind {
            PolicyDecisionType::NavigationAction if uri.as_deref().is_some_and(|u| loads(u, &base, false)) => false,
            PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => {
                decision.ignore();
                let clicked = action.is_some_and(|a| a.is_user_gesture() && (kind == PolicyDecisionType::NewWindowAction || super::is_link(&a)))
                    && used.upgrade().is_some_and(|page| page.opens_tab());
                if let Some(url) = uri.filter(|_| clicked).and_then(|u| Url::parse(&u).ok()).filter(opens_as_tab) {
                    tell(Event::PageLink { page: id, url });
                }
                true
            }
            _ => false,
        }
    });
    web.connect_close(move |_| ended(id));
    let used = Rc::downgrade(&page);
    web.connect_run_file_chooser(move |_, request| {
        let Some(data) = used.upgrade().and_then(|page| page.files.ask(request)) else { return true };
        let taken = tell(Event::PageAsks { page: id, name: "files", data });
        if !taken && let Some(page) = used.upgrade() {
            page.files.leave();
        }
        taken
    });
    web.connect_run_color_chooser(move |web, _| {
        let taken = tell(Event::PageAsks { page: id, name: "notice", data: json!({ "message": super::fields::NO_COLOUR_HERE }) });
        if taken {
            super::fields::end_colour(web);
        }
        taken
    });
    web.connect_print(move |_, _| tell(Event::PageAsks { page: id, name: "print", data: JsonValue::Null }));
    web.connect_web_process_terminated(move |_, reason| {
        if reason != webkit6::WebProcessTerminationReason::TerminatedByApi {
            ended(id);
        }
    });
    let base = origin.clone();
    let shown = Rc::downgrade(&page);
    web.connect_load_changed(move |web, event| {
        if let Some(page) = shown.upgrade().filter(|_| event == webkit6::LoadEvent::Committed) {
            page.held.take();
            page.turn.take();
            page.files.decline();
        }
        if event == webkit6::LoadEvent::Committed && !web.uri().is_some_and(|u| loads(&u, &base, true)) {
            web.stop_loading();
            on_gtk(move || failed(id));
        }
        if event == webkit6::LoadEvent::Finished {
            measure(id, web);
        }
    });
    let viewer = web.downgrade();
    let base = origin;
    content.connect_script_message_received(Some(PAGE_HANDLER), move |_, value| {
        let on_own_page = viewer.upgrade().and_then(|w| w.uri()).is_some_and(|u| loads(&u, &base, true));
        if on_own_page && value.is_string() {
            tell(Event::PageMessage { page: id, json: value.to_str().to_string() });
        }
    });
    attach_rules(id, &page, level, lists, rules, Some(cors));
    place(id, &page);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_allowed_by_its_exact_address_until_the_gate_says_no() {
        let url = |s: &str| Url::parse(s).unwrap();
        let ok = patterns(&url("https://a.test:8443/p?ok=1#top")).unwrap();
        assert_eq!(ok, ["https://a.test/p?ok=1#*", "https://a.test/p?ok=1"]);
        assert!(["https://a.test/*x", "https://*.test/p", "https://*/p", "file:///p"].iter().all(|s| patterns(&url(s)).is_none()));
        let private = patterns(&url("https://a.test/p?private=1")).unwrap();
        let world = World::for_install("ab12").unwrap();
        let mut allowed = BTreeMap::new();
        assert!(allow(&mut allowed, (world.clone(), 0), &ok, true));
        assert!(!allow(&mut allowed, (world.clone(), 0), &private, false), "another query was never allowed");
        assert_eq!(allowed[&(world.clone(), 0)], ok);
        assert!(allow(&mut allowed, (world.clone(), 0), &ok, false));
        assert!(allowed.is_empty(), "no empty allow-list is left, which would match every page");
    }

    #[test]
    fn a_script_reaches_a_documents_path_unless_the_gate_refused_that_path_with_another_query() {
        let list = |s: &str| patterns(&Url::parse(s).unwrap()).unwrap();
        let key = (World::for_install("ab12").unwrap(), 0);
        let both = [list("https://a.test/p?ok=1"), list("https://a.test/q")].concat();
        let mut barred = BTreeSet::new();
        assert_eq!(Vec::from_iter(reached(&key, &both, &barred)), ["https://a.test/p", "https://a.test/q"]);
        barred.insert(((key.0.clone(), 1), "https://a.test/p".to_owned()));
        assert_eq!(reached(&key, &both, &barred).len(), 2, "another script's refusal is its own");
        barred.insert((key.clone(), path(&list("https://a.test/p?private=1")[0]).to_owned()));
        assert_eq!(Vec::from_iter(reached(&key, &both, &barred)), ["https://a.test/q"]);
        assert!(reached(&key, &list("https://a.test/p"), &barred).is_empty());
        for special in ["*", "?", "[a]", "\\", "%2A", "+.^$(|)"] {
            let refused = path(&list(&format!("https://a.test/p?x={special}"))[0]).to_owned();
            assert!(reached(&key, &both[..2], &BTreeSet::from([(key.clone(), refused)])).is_empty(), "a refusal counts whatever the query: {special}");
        }
    }

    #[test]
    #[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
    fn taking_back_an_extension_pages_servers_leaves_only_the_built_in_rules_on_the_next_turn() {
        crate::display_tests::on_display_thread(|| {
            let level = ShieldLevel::Standard;
            let context = glib::MainContext::default();
            let turn_until = |done: &dyn Fn() -> bool| {
                let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while !done() && std::time::Instant::now() < end {
                    context.iteration(false);
                }
                done()
            };
            let builtin: Rc<RefCell<Option<Vec<String>>>> = Rc::default();
            let found = builtin.clone();
            filters::with_filters(level, Vec::new(), move |f| {
                *found.borrow_mut() = f.ok().map(|f| f.iter().filter_map(|f| f.identifier()).map(|i| i.to_string()).collect());
            });
            let origin = "abcdefghijklmnopabcdefghijklmnop".to_owned();
            let url = Url::parse(&format!("{SCHEME}://{origin}/page.html")).unwrap();
            let resources: Resources =
                std::sync::Arc::new(|_: &Url| engine::tarn_ext::Resource { status: 200, mime: "text/html", csp: None, body: b"page".to_vec() });
            let every = shield::rules::extension_page_rules(&level.policy(), true, &[], &[]);
            let key = StoreKey::parse("private:ext-page-servers").unwrap();
            open_page(
                1,
                PageSpec {
                    key,
                    level,
                    lists: Vec::new(),
                    origin,
                    url,
                    bootstrap: String::new(),
                    resources,
                    rules: Some(every),
                    cors: vec!["<all_urls>".into()],
                },
            );
            let own_rules = || live_page(1).is_some_and(|p| p.filters.borrow().iter().any(|f| f.starts_with("tarn-page-")));
            assert!(turn_until(&|| builtin.borrow().is_some() && own_rules()), "the page's own rules are attached");
            set_servers(1, level, Vec::new(), None, Vec::new());
            assert!(turn_until(&|| live_page(1).is_some_and(|p| p.servers.borrow().0.is_none())), "set_servers ran");
            assert_eq!(live_page(1).unwrap().filters.borrow().clone(), builtin.take().unwrap(), "only the built-in rules, on the turn set_servers ran");
        });
    }
}
