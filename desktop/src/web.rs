//! Pages in either engine behind one `Page`.
//!
//! - Chromium's own view (`View::ChromiumNative`, the default on macOS) is hosted above Rune's
//!   canvas (`El::native_view`): Rune cuts its popovers, menus, toasts and the find bar out of
//!   it, and hides it behind a modal.
//! - Chromium drawn offscreen (`View::Chromium`, `TARN_CHROMIUM_VIEW=offscreen`, and wherever
//!   the native view cannot be hosted): frames arrive as pixels the card draws like any image,
//!   and input goes back through `engine::osr`.
//! - WebKit's view is hosted beneath Rune's canvas (`El::native_view_under`): Rune leaves a clear
//!   hole where the page is and draws its menus, command bar and popovers over it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use browser_core::tabs::TabKey;
use engine::osr::{By, OsrEvent, OsrView};
use rune::{NativeView, Pixels, Waker};
use store::{Id, WebEngine};
use url::Url;

use crate::state::State;

/// What a page or a profile's store sent, in arrival order.
pub enum Msg {
    Osr(OsrEvent),
    Kit(engine::Event),
    IconLinks(Url, String),
    IconData(String, String),
    Found(usize, Option<usize>),
    /// Where a page's text holds what Find in Tabs asked for: the query, and the words around it.
    Text(String, Vec<String>),
    /// From a profile's store: the key's id is the profile's, not a tab's.
    Download(engine::Event),
    /// The page's answer to `media_state`: its audible media, or empty.
    Media(String),
    /// What a page tool asked for.
    Tool(crate::tools::Answer),
}

pub enum View {
    Chromium(Rc<OsrView>),
    ChromiumNative {
        slot: NativeView,
        view: RefCell<Option<Rc<OsrView>>>,
        /// The address the view loads once its slot is in the window and it exists.
        pending: RefCell<Option<String>>,
    },
    WebKit {
        slot: NativeView,
        view: RefCell<Option<Rc<engine::WebView>>>,
        /// What the view loads once it exists: an address, or a pop-up WebKit already made.
        pending: RefCell<Option<Pending>>,
    },
}

pub enum Pending {
    Load(String),
    Popup(engine::Popup),
}

/// One tab's page.
pub struct Page {
    pub view: View,
    /// Chromium's newest frame and the scale it was painted at.
    pub pixels: Option<Pixels>,
    pub scale: f32,
    /// The page's size in points, last laid out.
    pub size: Cell<(f32, f32)>,
}

impl Page {
    pub fn engine(&self) -> WebEngine {
        match self.view {
            View::Chromium(_) | View::ChromiumNative { .. } => WebEngine::Chromium,
            View::WebKit { .. } => WebEngine::WebKit,
        }
    }

    /// The Chromium page, offscreen or native, once it exists.
    pub fn osr(&self) -> Option<Rc<OsrView>> {
        match &self.view {
            View::Chromium(v) => Some(v.clone()),
            View::ChromiumNative { view, .. } => view.borrow().clone(),
            View::WebKit { .. } => None,
        }
    }

    pub fn webkit(&self) -> Option<Rc<engine::WebView>> {
        match &self.view {
            View::WebKit { view, .. } => view.borrow().clone(),
            _ => None,
        }
    }

    pub fn slot(&self) -> Option<&NativeView> {
        match &self.view {
            View::WebKit { slot, .. } | View::ChromiumNative { slot, .. } => Some(slot),
            View::Chromium(_) => None,
        }
    }

    pub fn load(&self, url: &str) {
        match &self.view {
            View::Chromium(v) => v.load(url),
            View::ChromiumNative { view, pending, .. } => match view.borrow().as_ref() {
                Some(v) => v.load(url),
                None => *pending.borrow_mut() = Some(url.to_owned()),
            },
            View::WebKit { view, pending, .. } => match (view.borrow().as_ref(), Url::parse(url)) {
                (Some(v), Ok(u)) => v.load(&u),
                (None, _) => *pending.borrow_mut() = Some(Pending::Load(url.to_owned())),
                _ => {}
            },
        }
    }

    pub fn back(&self) {
        match self.osr() {
            Some(v) => v.back(),
            None => drop(self.webkit().map(|v| v.back())),
        }
    }

    pub fn forward(&self) {
        match self.osr() {
            Some(v) => v.forward(),
            None => drop(self.webkit().map(|v| v.forward())),
        }
    }

    pub fn reload(&self) {
        match self.osr() {
            Some(v) => v.reload(),
            None => drop(self.webkit().map(|v| v.reload())),
        }
    }

    pub fn stop(&self) {
        match self.osr() {
            Some(v) => v.stop(),
            None => drop(self.webkit().map(|v| v.stop())),
        }
    }

    pub fn url(&self) -> Option<Url> {
        match self.osr() {
            Some(v) => v.url(),
            None => self.webkit().and_then(|v| v.url()),
        }
    }

    pub fn exit_fullscreen(&self) {
        match self.osr() {
            Some(v) => v.exit_fullscreen(),
            None => drop(self.webkit().map(|v| v.exit_fullscreen())),
        }
    }

    pub fn zoom(&self) -> f64 {
        match self.osr() {
            Some(v) => v.zoom(),
            None => self.webkit().map_or(1.0, |v| v.zoom()),
        }
    }

    pub fn set_zoom(&self, zoom: f64) {
        let zoom = zoom.clamp(0.3, 5.0);
        match self.osr() {
            Some(v) => v.set_zoom(zoom),
            None => drop(self.webkit().map(|v| v.set_zoom(zoom))),
        }
    }

    /// Finds `text` in the page, the next match each time; counts arrive as `Msg::Found`.
    pub fn find(&self, engine: &Engine, key: TabKey, text: &str, forward: bool, next: bool) {
        if let Some(v) = self.osr() {
            return v.find(text, forward, next);
        }
        if let Some(v) = self.webkit() {
            let (events, waker) = (engine.events.clone(), engine.waker.clone());
            v.find(text, !forward, move |count, current| {
                events.borrow_mut().push((key, Msg::Found(count, current)));
                if let Some(w) = &waker {
                    w();
                }
            });
        }
    }

    pub fn clear_find(&self) {
        match self.osr() {
            Some(v) => v.stop_finding(),
            None => drop(self.webkit().map(|v| v.clear_find())),
        }
    }

    pub fn print(&self) {
        match self.osr() {
            Some(v) => v.print(),
            None => drop(self.webkit().map(|v| v.print())),
        }
    }

    pub fn is_muted(&self) -> bool {
        match self.osr() {
            Some(v) => v.is_muted(),
            None => self.webkit().is_some_and(|v| v.is_muted()),
        }
    }

    pub fn set_muted(&self, muted: bool) {
        match self.osr() {
            Some(v) => v.set_muted(muted),
            None => drop(self.webkit().map(|v| v.set_muted(muted))),
        }
    }

    /// Asks the page where its text holds `query`; the answer arrives as `Msg::Text`. Never asked of
    /// a page at Lockdown, where no script runs.
    pub fn find_text(&self, engine: &Engine, key: TabKey, query: &str) {
        let (events, waker, asked) = (engine.events.clone(), engine.waker.clone(), query.to_owned());
        let deliver = move |found: Vec<String>| {
            events.borrow_mut().push((key, Msg::Text(asked.clone(), found)));
            if let Some(w) = &waker {
                w();
            }
        };
        if let Some(v) = self.osr() {
            v.find_text(query, deliver);
        } else if let Some(v) = self.webkit() {
            v.find_text(query, deliver);
        }
    }

    /// Asks the page whether it plays sound; the answer arrives as `Msg::Media`. Read in an
    /// isolated world; nothing at Lockdown, where no script runs.
    fn ask_media(&self, engine: &Engine, key: TabKey) {
        let (events, waker) = (engine.events.clone(), engine.waker.clone());
        let deliver = move |raw: String| {
            events.borrow_mut().push((key, Msg::Media(raw)));
            if let Some(w) = &waker {
                w();
            }
        };
        if let Some(v) = self.osr() {
            return v.media_state(deliver);
        }
        if let Some(v) = self.webkit() {
            let once = RefCell::new(Some(deliver));
            v.media_state(move |raw| {
                if let Some(d) = once.borrow_mut().take() {
                    d(raw);
                }
            });
        }
    }

    pub fn set_dark(&self, dark: bool) {
        if let Some(v) = self.webkit() {
            v.set_dark(dark);
        }
    }
}

/// Chromium for the whole app, and the queue page events wait in.
#[derive(Default)]
pub struct Engine {
    started: bool,
    events: Rc<RefCell<Vec<(TabKey, Msg)>>>,
    pub waker: Option<Waker>,
    /// The page card's size in points and the display scale, for pages opened before layout.
    pub size: (f32, f32, f32),
    /// When the pages were last asked whether they play sound.
    media_asked: Option<std::time::Instant>,
    /// Chromium pages are its own views in the window rather than drawn offscreen.
    native: bool,
}

impl Engine {
    /// Starts Chromium with its data beside the profile store.
    pub fn start(&mut self, waker: Waker) {
        let root = browser_core::data_dir(None).unwrap_or_else(std::env::temp_dir).join("Chromium-OSR");
        let wake = waker.clone();
        let mode = chromium_mode();
        self.started = engine::osr::start(&root, mode, std::sync::Arc::new(move || wake()));
        self.native = self.started && mode == engine::osr::Mode::Native;
        if !self.started {
            eprintln!("tarn: Chromium did not start; run the bundled app (desktop/scripts/bundle.sh). Pages open in WebKit.");
        }
        self.waker = Some(waker);
        self.size = (1000.0, 700.0, 2.0);
    }

    pub fn running(&self) -> bool {
        self.started
    }

    pub fn sink<T: 'static>(&self, key: TabKey, wrap: fn(T) -> Msg) -> Rc<dyn Fn(T)> {
        let (events, waker) = (self.events.clone(), self.waker.clone());
        Rc::new(move |e| {
            events.borrow_mut().push((key, wrap(e)));
            if let Some(w) = &waker {
                w();
            }
        })
    }

    /// Opens a profile's runtime with its downloads reported here; true when it is open.
    pub fn open_profile(&self, core: &Rc<crate::state::Core>, private: bool, profile: Id) -> bool {
        let created = core.open_profile(private, profile, || self.sink(TabKey { private, id: profile }, Msg::Download));
        if created == Some(true)
            && let Some(rt) = core.profiles.borrow().get(&(private, profile))
        {
            crate::filters::apply_to(core, &rt.data);
            rt.data.cert_exceptions().set(if private { Vec::new() } else { browser_core::cert_error::exceptions(&core.disk, profile) });
            apply_styles(core, private, profile, &rt.data);
        }
        if created == Some(true) && !private {
            apply_hidden(core, profile);
        }
        created.is_some()
    }

    fn chromium(&self, core: &Rc<crate::state::Core>, key: TabKey, profile: Option<(bool, Id)>, url: &str, by: By) -> Option<Page> {
        let (private, profile) = profile?;
        if !self.started || private || !self.open_profile(core, false, profile) {
            return None;
        }
        if core.chromium_profile.get() != Some(profile) {
            sync_shield(core, false, profile);
        }
        let (w, h, scale) = self.size;
        if self.native {
            let view = View::ChromiumNative { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(Some(url.to_owned())) };
            return Some(Page { view, pixels: None, scale, size: Cell::new((w, h)) });
        }
        let view = OsrView::new(url, by, w, h, scale, self.sink(key, Msg::Osr))?;
        style(core, profile, &view);
        Some(Page { view: View::Chromium(Rc::new(view)), pixels: None, scale, size: Cell::new((w, h)) })
    }

    fn webkit(pending: Pending) -> Page {
        let view = View::WebKit { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(Some(pending)) };
        Page { view, pixels: None, scale: 2.0, size: Cell::new((0.0, 0.0)) }
    }
}

/// How Chromium pages are shown: Chromium's own view where Rune can host it (macOS), unless
/// `TARN_CHROMIUM_VIEW=offscreen` asks for pages drawn offscreen, as on Linux.
fn chromium_mode() -> engine::osr::Mode {
    let offscreen = std::env::var("TARN_CHROMIUM_VIEW").is_ok_and(|v| v == "offscreen");
    if offscreen || !cfg!(target_os = "macos") { engine::osr::Mode::Offscreen } else { engine::osr::Mode::Native }
}

/// Who asked for a tab's first load: the page whose link opened it, else the user.
fn opened_by(s: &State, key: TabKey) -> By {
    s.live.get(&key).and_then(|l| l.safety.link.clone()).map_or(By::User, By::Page)
}

/// Gives a Chromium page the profile's site styles.
fn style(core: &crate::state::Core, profile: Id, view: &OsrView) {
    if let Some(script) = core.profiles.borrow().get(&(false, profile)).and_then(|rt| rt.data.styles_script()) {
        view.set_styles(&script);
    }
}

/// Hands a profile's store its forced dark sites and the user's own style sheets.
pub fn apply_styles(core: &crate::state::Core, private: bool, profile: Id, data: &engine::DataStore) {
    let store = core.store(private);
    data.set_site_styles(&engine::page_scripts::site_styles(store.site_css(profile).unwrap_or_default(), store.dark_sites(profile).unwrap_or_default()));
}

/// Puts the elements the user hid into the profile's WebKit pages, open ones included.
pub fn apply_hidden(core: &Rc<crate::state::Core>, profile: Id) {
    const GROUP: &str = "zaps";
    fn rules(core: &crate::state::Core, profile: Id) -> Option<(String, String)> {
        let hidden = core.disk.zapped_elements(profile).unwrap_or_default();
        let json = shield::lists::compile_zaps(hidden.iter().map(|(h, s)| (h.as_str(), s.as_str())))?;
        Some((shield::groups::hex(shield::lists::fingerprint(&[&json])), json))
    }
    let Some(group) = core.profiles.borrow().get(&(false, profile)).map(|rt| format!("zap.{}", rt.own_store)) else { return };
    let Some((id, json)) = rules(core, profile) else {
        if let Some(rt) = core.profiles.borrow().get(&(false, profile)) {
            rt.data.set_rule_lists(GROUP, None, false);
        }
        return engine::FilterLists::remove(&group);
    };
    let core = core.clone();
    engine::FilterLists::compile(&group, &id.clone(), vec![json], move |made| {
        // A later change may have finished first; only the rules of the stored rows apply.
        if let Ok(lists) = made
            && rules(&core, profile).is_some_and(|(now, _)| now == id)
            && let Some(rt) = core.profiles.borrow().get(&(false, profile))
        {
            rt.data.set_rule_lists(GROUP, Some(&lists), false);
        }
    });
}

/// Makes a native Chromium page's view once its slot is in the window.
fn attach_chromium(s: &State, key: TabKey, page: &Page) {
    let View::ChromiumNative { slot, view, pending } = &page.view else { return };
    if view.borrow().is_some() || !slot.in_window() {
        return;
    }
    let Some(host) = engine::Host::from_window(slot) else { return };
    let url = pending.borrow_mut().take().unwrap_or_else(|| "about:blank".into());
    let (w, h) = page.size.get();
    match OsrView::new_native(&host, &url, opened_by(s, key), w, h, s.engine.sink(key, Msg::Osr)) {
        Some(v) => {
            if let Some((false, profile)) = s.profile_of(key) {
                style(&s.core, profile, &v);
            }
            *view.borrow_mut() = Some(Rc::new(v));
        }
        None => *pending.borrow_mut() = Some(url),
    }
}

/// Hands Chromium's request filter the profile's Shield choices; Chromium pages are filtered by
/// the profile that opened them last.
pub fn sync_shield(core: &crate::state::Core, private: bool, profile: Id) {
    let profiles = core.profiles.borrow();
    let Some(rt) = profiles.get(&(private, profile)) else { return };
    let on = |key| browser_core::site::blocks(&core.disk, key);
    let matcher = core.matcher.borrow().only(on("block_ads"), on("block_trackers"), on("block_annoyances"));
    engine::chromium::set_shield(browser_core::site::shield(&rt.profile, &rt.overrides, &rt.rules, &core.sets.borrow(), matcher));
    engine::chromium::set_cert_exceptions(rt.data.cert_exceptions());
    // A certificate Chromium was told to go on past is asked about again after every change, so a
    // site moved to Lockdown keeps no such connection.
    engine::osr::clear_cert_decisions();
    core.chromium_profile.set(Some(profile));
}

/// Sends Shield's snapshot again for the profile that owns Chromium, after its inputs changed.
pub fn resync_shield(core: &crate::state::Core) {
    if let Some(profile) = core.chromium_profile.get() {
        sync_shield(core, false, profile);
    }
}

/// Builds the WebKit view once its slot is in the window, with the Shield rules of its profile.
fn attach_webkit(s: &State, key: TabKey, page: &Page) {
    let View::WebKit { slot, view, pending } = &page.view else { return };
    if view.borrow().is_some() || !slot.in_window() {
        return;
    }
    let Some(host) = engine::Host::from_window(slot) else { return };
    let Some((private, profile)) = s.profile_of(key) else { return };
    if !s.engine.open_profile(&s.core, private, profile) {
        return;
    }
    let sink = s.engine.sink(key, Msg::Kit);
    let made = match pending.borrow_mut().take() {
        Some(Pending::Popup(popup)) => engine::WebView::adopt(popup, &host, false, sink),
        other => {
            let url = match other {
                Some(Pending::Load(u)) => u,
                _ => s.model.tab(key).map(|t| t.url.clone()).unwrap_or_default(),
            };
            let profiles = s.core.profiles.borrow();
            let Some(rt) = profiles.get(&(private, profile)) else { return };
            let site_for = browser_core::site::site_for(rt.profile.clone(), rt.overrides.clone(), rt.rules.clone(), s.core.sets.clone());
            let parsed = Url::parse(&url).ok();
            let site = parsed.as_ref().map_or(engine::nav_policy::Site::new(rt.profile.shield_level), |u| site_for(u));
            let features = engine::Features { filtered: site.filtered, extensions: false };
            let v = engine::WebView::new(&host, &rt.data, site.level, features, false, site_for, sink);
            if let Some(u) = parsed.as_ref().filter(|u| s.opened_file(key, u)) {
                v.load_file(u);
            } else if let Some(u) = parsed.filter(|u| matches!(u.scheme(), "http" | "https" | "about")) {
                match opened_by(s, key) {
                    By::Page(from) => v.load_link(&u, from.as_ref()),
                    By::User => v.load(&u),
                }
            }
            Some(v)
        }
    };
    let Some(v) = made else { return };
    let (w, h) = page.size.get();
    v.set_frame(0.0, 0.0, f64::from(w), f64::from(h));
    v.set_dark(s.page_dark);
    v.set_gestures(true);
    v.set_visible(true);
    *view.borrow_mut() = Some(Rc::new(v));
}

/// How often pages are asked whether they play sound.
const MEDIA_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Runs Chromium's pending work, applies page events and new frames, and opens the active tab's
/// page if it has none. True when anything changed.
pub fn poll(s: &mut State) -> bool {
    if s.engine.started {
        engine::osr::pump();
    }
    let mut changed = false;
    let events = std::mem::take(&mut *s.engine.events.borrow_mut());
    for (key, msg) in events {
        if std::env::var_os("TARN_DEBUG").is_some()
            && let Msg::Osr(e) = &msg
        {
            eprintln!("osr {key:?} {e:?}");
        }
        changed = true;
        apply(s, key, msg);
    }
    if s.engine.started {
        let blocked = engine::osr::take_blocked();
        if !blocked.is_empty() {
            for (key, page) in &s.pages {
                if page.engine() != WebEngine::Chromium {
                    continue;
                }
                let host = s.model.tab(*key).and_then(|t| Url::parse(&t.url).ok()).and_then(|u| u.host_str().map(str::to_owned));
                if let Some(n) = host.and_then(|h| blocked.get(&h)) {
                    let l = s.live.entry(*key).or_default();
                    l.blocked += *n as u32;
                    s.count_requests(*key, *n);
                    changed = true;
                }
            }
            if changed {
                s.sync();
            }
        }
    }
    // Every page is asked now and then whether it plays sound, for the speaker on its tab.
    let now = std::time::Instant::now();
    if s.engine.media_asked.is_none_or(|t| now.duration_since(t) >= MEDIA_EVERY) {
        s.engine.media_asked = Some(now);
        for (key, page) in &s.pages {
            page.ask_media(&s.engine, *key);
        }
    }
    let shown = s.on_screen();
    let mut framed = false;
    for (key, page) in &mut s.pages {
        if let View::Chromium(v) = &page.view {
            v.set_hidden(!shown.contains(key));
            if let Some(f) = v.take_frame() {
                page.pixels = Some(Pixels::from_rgba(f.width, f.height, f.rgba));
                page.scale = s.engine.size.2;
                framed = true;
            }
        }
    }
    let unattached: Vec<TabKey> = s
        .pages
        .iter()
        .filter(|(_, p)| match &p.view {
            View::WebKit { view, .. } => view.borrow().is_none(),
            View::ChromiumNative { view, .. } => view.borrow().is_none(),
            View::Chromium(_) => false,
        })
        .map(|(k, _)| *k)
        .collect();
    for key in unattached {
        if let Some(page) = s.pages.get(&key) {
            attach_webkit(s, key, page);
            attach_chromium(s, key, page);
        }
    }
    for key in shown {
        let Some(url) = s.model.tab(key).filter(|_| !s.pages.contains_key(&key)).map(|t| t.url.clone()) else { continue };
        let page = match s.engine_for(key, &url) {
            WebEngine::Chromium => s.engine.chromium(&s.core, key, s.profile_of(key), if url.is_empty() { "about:blank" } else { &url }, opened_by(s, key)),
            WebEngine::WebKit => None,
        };
        if std::env::var_os("TARN_DEBUG").is_some() {
            eprintln!("page for {key:?} {url}: chromium={} started={}", page.is_some(), s.engine.started);
        }
        let page = page.unwrap_or_else(|| Engine::webkit(Pending::Load(url)));
        s.pages.insert(key, page);
        s.live_mut(key).loading = true;
        s.sync();
        changed = true;
    }
    changed || framed
}

fn apply(s: &mut State, key: TabKey, msg: Msg) {
    match msg {
        Msg::Osr(e) => osr_event(s, key, e),
        Msg::Kit(e) => kit_event(s, key, e),
        Msg::Download(e) => s.download_event((key.private, key.id), false, e),
        Msg::Tool(answer) => s.tool_answer(key, answer),
        Msg::IconLinks(page, links) => {
            let urls = engine::favicon::candidates(&page, &links);
            let Some(v) = s.pages.get(&key).and_then(Page::webkit) else { return };
            if urls.is_empty() || v.url().is_none_or(|u| u.origin() != page.origin()) {
                return;
            }
            let Some(host) = engine::favicon::icon_host(&page, false) else { return };
            let (events, waker) = (s.engine.events.clone(), s.engine.waker.clone());
            v.fetch_icon(&page, &urls, engine::favicon::MAX_BYTES, move |data| {
                events.borrow_mut().push((key, Msg::IconData(host.clone(), data)));
                if let Some(w) = &waker {
                    w();
                }
            });
        }
        Msg::IconData(host, data) => {
            if let Some(png) = engine::favicon::normalize(&data) {
                s.set_icon(key, &host, &png);
            }
        }
        Msg::Text(query, found) => s.found_in_tab(key, &query, found),
        Msg::Found(count, current) => s.find_count = Some((count, current)),
        Msg::Media(raw) => {
            let playing = browser_core::page_ops::MediaState::parse(&raw).is_some_and(|m| m.playing);
            if s.pages.contains_key(&key) && s.live_mut(key).playing != playing {
                s.live_mut(key).playing = playing;
                s.sync();
            }
        }
    }
}

/// Keeps the stored tab's address and title in step with its page.
fn note_page(s: &mut State, key: TabKey, url: &str, title: Option<&str>) {
    let store = s.core.store(key.private);
    let Some(t) = s.model.tabs.iter_mut().find(|t| t.id == key.id) else { return };
    if t.url != url || title.is_some_and(|ti| ti != t.title) {
        t.url = url.to_owned();
        if let Some(title) = title {
            t.title = title.to_owned();
        }
        store.update_tab_page(key.id, &t.url, &t.title).ok();
    }
}

fn set_title(s: &mut State, key: TabKey, title: &str) {
    if title.is_empty() {
        return;
    }
    let store = s.core.store(key.private);
    let Some(t) = s.model.tabs.iter_mut().find(|t| t.id == key.id) else { return };
    if t.title != title {
        let old = std::mem::replace(&mut t.title, title.to_owned());
        store.set_tab_title(key.id, title).ok();
        let loading = s.live.get(&key).is_some_and(|l| l.loading);
        s.model.note_title(key, &old, title, loading);
        let Some(t) = s.model.tab(key) else { return };
        let url = t.url.clone();
        s.retitle_visit(key, &url, title);
    }
}

fn osr_event(s: &mut State, key: TabKey, e: OsrEvent) {
    match e {
        OsrEvent::Title(t) => set_title(s, key, &t),
        OsrEvent::Address(url) => note_page(s, key, &url, None),
        OsrEvent::Loading { loading, back, forward } => {
            let was = s.live.get(&key).is_some_and(|l| l.loading);
            let l = s.live_mut(key);
            (l.loading, l.back, l.forward) = (loading, back, forward);
            if was
                && !loading
                && s.live.get(&key).is_some_and(|l| l.failed.is_none() && l.safety.stopped.is_none())
                && let Some(t) = s.model.tab(key).cloned()
            {
                s.record_visit(key, &t.url, &t.title);
            }
        }
        OsrEvent::Engine(e) => return kit_event(s, key, e),
        OsrEvent::Favicon(png) => {
            if let Some(url) = s.model.tab(key).and_then(|t| Url::parse(&t.url).ok())
                && let Some(host) = engine::favicon::icon_host(&url, false)
            {
                s.set_icon(key, &host, &png);
            }
        }
        OsrEvent::Cursor(c) => s.cursor = c,
        OsrEvent::Fullscreen(on) => s.page_fullscreen = on.then_some(key),
        OsrEvent::Status(text) => s.hover_link = text,
        OsrEvent::Found(count, current) => s.find_count = Some((count, Some(current))),
        OsrEvent::Menu(menu) => s.page_menu = Some((key, menu)),
    }
    s.sync();
}

fn kit_event(s: &mut State, key: TabKey, e: engine::Event) {
    use engine::Event as E;
    let Some(e) = s.safety_event(key, e) else { return s.sync() };
    match e {
        E::Loading(on) => s.live_mut(key).loading = on,
        E::Committed { url, title, can_go_back, can_go_forward, error_page } => {
            let l = s.live_mut(key);
            (l.back, l.forward) = (can_go_back, can_go_forward);
            if !error_page {
                l.failed = None;
            }
            note_page(s, key, url.as_str(), (!title.is_empty()).then_some(title.as_str()));
        }
        E::Finished { url, title, can_go_back, can_go_forward } => {
            let l = s.live_mut(key);
            (l.loading, l.back, l.forward) = (false, can_go_back, can_go_forward);
            note_page(s, key, url.as_str(), (!title.is_empty()).then_some(title.as_str()));
            s.record_visit(key, url.as_str(), &title);
            let lockdown = s.shield() == shield::ShieldLevel::Lockdown;
            if !lockdown && let Some(v) = s.pages.get(&key).and_then(Page::webkit) {
                let (events, waker, page) = (s.engine.events.clone(), s.engine.waker.clone(), url.clone());
                v.icon_links(&url, move |links| {
                    events.borrow_mut().push((key, Msg::IconLinks(page.clone(), links)));
                    if let Some(w) = &waker {
                        w();
                    }
                });
            }
        }
        E::TitleChanged(t) => set_title(s, key, &t),
        E::UrlChanged { url, can_go_back, can_go_forward } => {
            let l = s.live_mut(key);
            (l.back, l.forward) = (can_go_back, can_go_forward);
            note_page(s, key, url.as_str(), None);
        }
        // A load the user or a download ended is no failure of the page's.
        E::Failed { code: -999 | 102, .. } => s.live_mut(key).loading = false,
        E::Failed { message, .. } => {
            let l = s.live_mut(key);
            (l.loading, l.failed) = (false, Some(message));
        }
        E::Popup(popup) => {
            if let Some(new) =
                s.model.open_tab(&s.core, "", Some(WebEngine::WebKit), browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top)
            {
                s.model.reload_space(&s.core);
                s.pages.insert(new, Engine::webkit(Pending::Popup(popup)));
                s.select_key(new);
            }
        }
        // As a pop-up's tab: its first load is the page's link, so S10 judges every hop.
        E::OpenTab { url, from, background, .. } => {
            let routed = s.follow_route(url.as_str());
            if let Some(new) = s.model.open_tab(&s.core, url.as_str(), None, browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top) {
                s.model.reload_space(&s.core);
                s.live_mut(new).safety.link = Some(from);
                if !background || routed {
                    s.select_key(new);
                }
            }
        }
        E::ShieldLevelChanged(url) => {
            s.drop_page(key);
            s.load_in(key, url.as_str());
        }
        E::RebuildForLink(url) => {
            let from = s.pages.get(&key).and_then(Page::url);
            s.drop_page(key);
            s.load_in(key, url.as_str());
            s.live_mut(key).safety.link = Some(from);
        }
        E::WebEngineOutdated => {
            crate::state::check_chromium(&s.core);
            s.drop_page(key);
            s.show_toast("This version of Chromium is too old to use safely, so the page opens in WebKit.");
        }
        E::ContentProcessTerminated => {
            s.drop_page(key);
            s.live_mut(key).failed = Some("This page stopped working. Reload to try again.".into());
        }
        E::Closed => s.close_tab(key),
        E::LinkHovered(link) => s.hover_link = link,
        e => {
            // A download outlives its tab; Chromium then only ever runs the one profile.
            let chromium = s.pages.get(&key).is_none_or(|p| p.engine() == WebEngine::Chromium);
            if let Some(profile) = s.profile_of(key).or(s.chromium_owner.map(|id| (false, id))) {
                s.download_event(profile, chromium, e);
            }
        }
    }
    s.sync();
}
