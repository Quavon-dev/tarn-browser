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
use engine::osr::{By, Opening, OsrEvent, OsrView, Readiness, Seat};
use rune::{NativeView, Pixels, Waker};
use store::{Id, WebEngine};
use url::Url;

use crate::state::State;

/// What a page or a profile's store sent, in arrival order.
pub enum Msg {
    Osr(Box<OsrEvent>),
    Kit(engine::Event),
    IconLinks(Url, String),
    IconData(String, String),
    Found(usize, Option<usize>),
    /// Where a page's text holds what Find in Tabs asked for: the query, and the words around it.
    Text(String, Vec<String>),
    /// From a profile's store: the key's id is the profile's, not a tab's.
    Download(engine::Event),
    /// As `Download`, from the profile's Chromium pages.
    ChromiumDownload(engine::Event),
    /// The page's answer to `media_state`: its audible media, or empty.
    Media(String),
    /// The picture a clip for an easel asked for.
    Clip(browser_core::easel::PendingClip, Option<Vec<u8>>),
    /// The address and items of a live folder's source page.
    LiveItems(String, String),
    /// A tab's picture for its hover card, as PNG.
    Shot(Option<Vec<u8>>),
    /// What a page tool asked for.
    Tool(crate::tools::Answer),
    /// What a page answered for the assistant.
    Assistant(crate::state::assistant::Read),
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

/// Runs the same call on the view of whichever engine shows the page, once it exists.
macro_rules! on_view {
    ($page:expr, $v:ident => $call:expr) => {
        if let Some($v) = $page.osr() {
            $call
        } else if let Some($v) = $page.webkit() {
            $call
        }
    };
}
pub(crate) use on_view;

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

    /// Moves a playing video of a page that left the screen into Picture in Picture.
    pub fn enter_pip(&self, done: impl Fn(String) + 'static) {
        let mode = engine::page_scripts::PipMode::Enter;
        on_view!(self, v => v.picture_in_picture(mode, done));
    }

    /// The items of a live folder's source, with the address they were read at.
    pub fn live_items(&self, origin: &Url, done: impl Fn(String, String) + 'static) {
        if let Some(v) = self.osr() {
            v.live_items(origin, done);
        } else if let Some(v) = self.webkit() {
            v.live_items(origin, done);
        }
    }

    /// The page as it looks now, `width` points wide, as PNG.
    pub fn thumbnail(&self, width: f32, done: impl Fn(Option<Vec<u8>>) + 'static) {
        if let Some(v) = self.osr() {
            v.thumbnail(f64::from(width), done);
        } else if let Some(v) = self.webkit() {
            v.snapshot_png(Some(f64::from(width)), done);
        }
    }

    pub fn set_dark(&self, dark: bool) {
        if let Some(v) = self.webkit() {
            v.set_dark(dark);
        }
    }
}

type Events = Rc<RefCell<Vec<(TabKey, Msg)>>>;

/// The part of `Engine` each window has of its own, while another window has its turn.
pub struct Queue {
    events: Events,
    size: (f32, f32, f32),
    media_asked: Option<std::time::Instant>,
}

impl Default for Queue {
    fn default() -> Self {
        Queue { events: Events::default(), size: (1000.0, 700.0, 2.0), media_asked: None }
    }
}

impl Queue {
    pub fn waiting(&self) -> bool {
        !self.events.borrow().is_empty()
    }
}

/// Chromium for the whole app, and the queue the shown window's page events wait in.
#[derive(Default)]
pub struct Engine {
    started: bool,
    events: Events,
    /// Where the profiles' stores report downloads, whichever window opened them.
    downloads: Events,
    /// Queues of closed windows, whose pages' downloads go on.
    closed: Vec<Events>,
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
    pub fn start(&mut self, waker: Waker, passkeys: bool) {
        let root = browser_core::data_dir(None).unwrap_or_else(std::env::temp_dir).join("Chromium-OSR");
        let wake = waker.clone();
        let mode = chromium_mode();
        engine::chromium::set_passkeys_at_start(passkeys);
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

    /// For quit; see `engine::osr::shutdown`.
    pub fn shutdown(&mut self) {
        self.started = false;
        engine::osr::shutdown();
    }

    pub fn swap_queue(&mut self, other: &mut Queue) {
        std::mem::swap(&mut self.events, &mut other.events);
        std::mem::swap(&mut self.size, &mut other.size);
        std::mem::swap(&mut self.media_asked, &mut other.media_asked);
    }

    /// The shown window closes: its pages' downloads are still followed, by any other window.
    pub fn keep_downloads(&mut self) {
        // Only a page's sink holds a queue besides the engine; without one nothing more arrives.
        self.closed.retain(|q| Rc::strong_count(q) > 1);
        self.closed.push(self.events.clone());
    }

    /// What arrived for the shown window, and the downloads any window may take.
    fn take_events(&self) -> Vec<(TabKey, Msg)> {
        let mut all = std::mem::take(&mut *self.events.borrow_mut());
        all.append(&mut self.downloads.borrow_mut());
        for queue in &self.closed {
            all.extend(queue.take().into_iter().filter(|(_, msg)| match msg {
                Msg::Osr(e) => matches!(&**e, OsrEvent::Engine(e) if e.is_download()),
                Msg::Kit(e) => e.is_download(),
                _ => false,
            }));
        }
        all
    }

    pub fn sink<T: 'static>(&self, key: TabKey, wrap: fn(T) -> Msg) -> Rc<dyn Fn(T)> {
        self.sink_to(&self.events, key, wrap)
    }

    fn sink_to<T: 'static>(&self, events: &Events, key: TabKey, wrap: fn(T) -> Msg) -> Rc<dyn Fn(T)> {
        let (events, waker) = (events.clone(), self.waker.clone());
        Rc::new(move |e| {
            events.borrow_mut().push((key, wrap(e)));
            if let Some(w) = &waker {
                w();
            }
        })
    }

    /// Opens a profile's runtime with its downloads reported here; true when it is open.
    pub fn open_profile(&self, core: &Rc<crate::state::Core>, private: bool, profile: Id) -> bool {
        let created = core.open_profile(private, profile, || self.sink_to(&self.downloads, TabKey { private, id: profile }, Msg::Download));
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

    /// `Ok(None)` where the page opens in WebKit instead; `Err` while Chromium opens the profile's
    /// store, after which it is asked for again.
    fn chromium(&self, core: &Rc<crate::state::Core>, key: TabKey, profile: Option<(bool, Id)>, url: &str, by: By, ext: Option<engine::osr::Extended>) -> Result<Option<Page>, Readiness> {
        let Some((false, profile)) = profile.filter(|_| self.started) else { return Ok(None) };
        let Some(seat) = seat(core, profile).filter(|_| self.open_profile(core, false, profile)) else { return Ok(None) };
        if !engine::osr::has_shield(&seat) {
            sync_shield(core, profile);
        }
        match engine::osr::readiness(&seat) {
            Readiness::Ready => {}
            Readiness::Opening => return Err(Readiness::Opening),
            Readiness::Unavailable => return Ok(None),
        }
        let (w, h, scale) = self.size;
        if self.native {
            let view = View::ChromiumNative { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(Some(url.to_owned())) };
            return Ok(Some(Page { view, pixels: None, scale, size: Cell::new((w, h)) }));
        }
        let Some(view) = OsrView::new(Opening { ext, ..self.opening(seat, key, profile, url, by, (w, h)) }, scale) else { return Ok(None) };
        style(core, profile, &view);
        Ok(Some(Page { view: View::Chromium(Rc::new(view)), pixels: None, scale, size: Cell::new((w, h)) }))
    }

    fn opening<'a>(&self, seat: Seat, key: TabKey, profile: Id, url: &'a str, by: By, size: (f32, f32)) -> Opening<'a> {
        let downloads = self.sink_to(&self.downloads, TabKey { private: false, id: profile }, Msg::ChromiumDownload);
        Opening { seat, url, by, size, ext: None, sink: self.sink(key, |e| Msg::Osr(Box::new(e))), downloads }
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
pub fn style(core: &crate::state::Core, profile: Id, view: &OsrView) {
    let mut styles = page_styles(core, false, profile);
    // Chromium has no rule lists, so the elements the user hid go with the styles.
    let hidden = core.disk.zapped_elements(profile).unwrap_or_default();
    styles.extend(shield::lists::kept_zaps(hidden.iter().map(|(h, s)| (&**h, &**s))).filter_map(|(h, s)| Some((h.to_owned(), shield::lists::zap_css([s])?))));
    view.set_styles(engine::page_scripts::site_styles_script(&styles).as_deref());
}

/// The theme's website styles, the profile's forced dark sites and the user's own style sheets.
fn page_styles(core: &crate::state::Core, private: bool, profile: Id) -> Vec<(String, String)> {
    let store = core.store(private);
    let mut styles = crate::themes::page_sheets(&core.disk, private, profile);
    styles.extend(engine::page_scripts::site_styles(store.site_css(profile).unwrap_or_default(), store.dark_sites(profile).unwrap_or_default()));
    styles
}

/// Hands a profile's store the theme's website styles, its forced dark sites and the user's own
/// style sheets, the user's last.
pub fn apply_styles(core: &crate::state::Core, private: bool, profile: Id, data: &engine::DataStore) {
    data.set_site_styles(&page_styles(core, private, profile));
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
    let Some((false, profile)) = s.profile_of(key) else { return };
    let Some(seat) = seat(&s.core, profile) else { return };
    let url = pending.borrow_mut().take().unwrap_or_else(|| "about:blank".into());
    match OsrView::new_native(&host, Opening { ext: s.extended(key), ..s.engine.opening(seat, key, profile, &url, opened_by(s, key), page.size.get()) }) {
        Some(v) => {
            style(&s.core, profile, &v);
            *view.borrow_mut() = Some(Rc::new(v));
        }
        None => *pending.borrow_mut() = Some(url),
    }
}

/// The website data store in Chromium's `Default` folder: the first profile's, which had Chromium
/// to itself before every profile did. Kept so that no other profile ever inherits its cookies;
/// empty once that store was wiped.
const DEFAULT_STORE: &str = "desktop.chromium_default_store";

/// The profile's own store and the one it uses, another profile's when they share.
fn stores(core: &crate::state::Core, profile: Id) -> Option<(String, String)> {
    let mut profile = core.disk.profile(profile).ok()?;
    let own = profile.data_store_uuid.clone();
    browser_core::share_store(&core.disk, &mut profile);
    Some((own, profile.data_store_uuid))
}

/// Read at every launch, so the choice is made while the first profile still exists.
pub fn default_store(core: &crate::state::Core) -> String {
    if let Some(store) = core.disk.setting(DEFAULT_STORE).ok().flatten() {
        return store;
    }
    let first = core.disk.profiles().ok().and_then(|p| stores(core, p.first()?.id)).map(|(_, used)| used).unwrap_or_default();
    core.disk.set_setting(DEFAULT_STORE, &first).ok();
    first
}

/// Where the profile's Chromium pages run and whose Shield they follow.
pub fn seat(core: &crate::state::Core, profile: Id) -> Option<Seat> {
    let (own, used) = stores(core, profile)?;
    Seat::new(&own, &used, &default_store(core))
}

/// What Chromium keeps for a profile. Taken before the profile is deleted, reset or moved to
/// Lockdown, since that changes which store is its own.
pub struct ChromiumData {
    seat: Seat,
    shared: bool,
    default: bool,
}

pub fn chromium_data(core: &crate::state::Core, profile: Id) -> Option<ChromiumData> {
    let (_, used) = stores(core, profile)?;
    let others = core.disk.profiles().unwrap_or_default();
    let shared = others.iter().any(|p| p.id != profile && stores(core, p.id).is_some_and(|(_, u)| u == used));
    Some(ChromiumData { seat: seat(core, profile)?, shared, default: used == default_store(core) })
}

/// Deletes it, after the profile's pages are gone: cookies, storage and cache go now, and a folder
/// Chromium still has open before its next start. What another profile shares stays.
pub fn forget_chromium(core: &crate::state::Core, data: &ChromiumData) {
    engine::osr::forget(&data.seat, !data.shared);
    if data.default && !data.shared {
        core.disk.set_setting(DEFAULT_STORE, "").ok();
    }
}

/// Hands Chromium's request filter the profile's Shield choices and certificate exceptions; until
/// then every request of its Chromium pages is refused.
pub fn sync_shield(core: &crate::state::Core, profile: Id) {
    let Some(seat) = seat(core, profile) else { return };
    let profiles = core.profiles.borrow();
    let Some(rt) = profiles.get(&(false, profile)) else { return };
    let on = |key| browser_core::site::blocks(&core.disk, key);
    let matcher = core.matcher.borrow().only(on("block_ads"), on("block_trackers"), on("block_annoyances"));
    let shield = browser_core::site::shield(&rt.profile, &rt.overrides, &rt.rules, &core.sets.borrow(), matcher);
    engine::osr::set_shield(&seat, shield, rt.data.cert_exceptions());
}

/// Sends the profile's Shield choices again after they changed, if its pages use Chromium.
pub fn resync_profile(core: &crate::state::Core, profile: Id) {
    if seat(core, profile).is_some_and(|seat| engine::osr::has_shield(&seat)) {
        sync_shield(core, profile);
    }
}

/// As `resync_profile`, for every open profile, after what they all share changed.
pub fn resync_shield(core: &crate::state::Core) {
    let open: Vec<Id> = core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
    open.into_iter().for_each(|profile| resync_profile(core, profile));
}

/// Counts what Shield blocked on the pages of every window, once per profile and site.
fn count_blocked(s: &mut State, blocked: &std::collections::BTreeMap<(String, String), i64>) {
    let mut counted = std::collections::HashSet::new();
    let mut seats: std::collections::HashMap<Id, Option<String>> = std::collections::HashMap::new();
    s.each_window(|s| {
        let mut found = Vec::new();
        for (key, _) in s.pages.iter().filter(|(_, p)| p.engine() == WebEngine::Chromium) {
            let Some((false, profile)) = s.profile_of(*key) else { continue };
            let seat = seats.entry(profile).or_insert_with(|| seat(&s.core, profile).map(|seat| seat.profile().to_owned())).clone();
            let host = s.model.tab(*key).and_then(|t| Url::parse(&t.url).ok()).and_then(|u| u.host_str().map(str::to_owned));
            let Some(site) = seat.zip(host) else { continue };
            if let Some(n) = blocked.get(&site) {
                found.push((*key, *n, counted.insert(site)));
            }
        }
        for (key, n, first) in &found {
            s.live_mut(*key).blocked += *n as u32;
            if *first {
                s.count_requests(*key, *n);
            }
        }
        if !found.is_empty() {
            s.sync();
        }
    });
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
        Some(Pending::Popup(popup)) => {
            let made = engine::WebView::adopt(popup, &host, false, sink);
            if let Some(v) = &made {
                s.attach_extensions(key, v, s.core.level(private, profile, v.url().as_ref()).unwrap_or(shield::ShieldLevel::Lockdown));
            }
            made
        }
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
            let features = engine::Features { filtered: site.filtered, extensions: s.runs_classic(private, profile) };
            let v = engine::WebView::new(&host, &rt.data, site.level, features, false, site_for, sink);
            s.attach_extensions(key, &v, site.level);
            s.gate_page(key, &v);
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
    s.gate_page(key, &v);
    v.set_assistant_menu(s.selection_commands(key));
    let (w, h) = page.size.get();
    v.set_frame(0.0, 0.0, f64::from(w), f64::from(h));
    v.set_dark(s.page_dark);
    v.set_gestures(browser_core::prefs::GESTURES.on(&s.core.disk));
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
    let events = s.engine.take_events();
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
            count_blocked(s, &blocked);
            changed = true;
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
        if s.extensions_wait(key) {
            continue;
        }
        let page = match s.engine_for(key, &url) {
            WebEngine::Chromium => {
                match s.engine.chromium(&s.core, key, s.profile_of(key), if url.is_empty() { "about:blank" } else { &url }, opened_by(s, key), s.extended(key)) {
                    Ok(page) => page,
                    Err(_) => continue,
                }
            }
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
        Msg::Osr(e) => osr_event(s, key, *e),
        Msg::Kit(e) => kit_event(s, key, e),
        Msg::Download(e) => s.download_event((key.private, key.id), false, e),
        Msg::ChromiumDownload(e) => s.download_event((key.private, key.id), true, e),
        Msg::Clip(clip, png) => s.clip_taken(key, &clip, png),
        Msg::Tool(answer) => s.tool_answer(key, answer),
        Msg::Assistant(read) => s.assistant_read(key, read),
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
        Msg::LiveItems(page, items) => s.fill_live_folders(key, &page, &items),
        Msg::Shot(png) => s.took_shot(key, png),
        Msg::Found(count, current) => s.find_count = Some((count, current)),
        Msg::Media(raw) => s.heard_media(key, browser_core::page_ops::MediaState::parse(&raw)),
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
                s.page_loaded(key, &t.url);
                s.offer_translation(key, &t.url);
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
        OsrEvent::Menu(menu) => s.page_menu = Some((key, *menu)),
        OsrEvent::Swipe(phase, dx, dy) => return s.page_swipe(key, phase, dx, dy),
    }
    s.sync();
}

fn kit_event(s: &mut State, key: TabKey, e: engine::Event) {
    use engine::Event as E;
    if s.model.agent_profile.is_some()
        && let E::Prompt(prompt) = &e
        && (prompt.kind.is_permission() || matches!(prompt.kind, engine::PromptKind::ClientCertificate { .. }))
    {
        // Nobody answers these for an agent; dropping the question declines it.
        return;
    }
    let Some(e) = s.extension_event(key, e) else { return };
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
            s.page_loaded(key, url.as_str());
            s.offer_translation(key, url.as_str());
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
        E::Popup(popup) if !s.agent_admits(key, popup.url.as_ref()) => drop(popup),
        E::Popup(popup) => {
            if let Some(new) =
                s.model.open_tab(&s.core, "", Some(WebEngine::WebKit), browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top)
            {
                s.model.reload_space(&s.core);
                s.agent_follow(key, new);
                s.pages.insert(new, Engine::webkit(Pending::Popup(popup)));
                s.select_key(new);
            }
        }
        // As a pop-up's tab: its first load is the page's link, so S10 judges every hop.
        E::OpenTab { url, .. } if !s.agent_admits(key, Some(&url)) => {}
        E::OpenTab { url, from, background, .. } => {
            // A tab an agent uses leads to one beside it, never into another space.
            let gated = s.agent_gate(key).is_some();
            let routed = !gated && s.follow_route(url.as_str());
            if let Some(new) = s.model.open_tab(&s.core, url.as_str(), None, browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top) {
                s.model.reload_space(&s.core);
                s.agent_follow(key, new);
                s.live_mut(new).safety.link = Some(from);
                if !background || routed {
                    s.select_key(new);
                }
            }
        }
        E::PeekLink(url, _) if !s.agent_admits(key, Some(&url)) => {}
        E::PeekLink(url, from) if s.peeks(key) => {
            s.drop_page(key);
            s.load_in(key, url.as_str());
            s.live_mut(key).safety.link = Some(from);
        }
        E::PeekLink(url, from) => s.open_peek(Some(key), url.as_str(), Some(from)),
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
        E::AgentHeld(url) => s.agent_held(key, url),
        E::AssistantSelection(command) => s.ask_selection(key, command),
        e => {
            // What a page says of a download it could not start; one that runs reports to its profile.
            let chromium = s.pages.get(&key).is_some_and(|p| p.engine() == WebEngine::Chromium);
            if let Some(profile) = s.profile_of(key) {
                s.download_event(profile, chromium, e);
            }
        }
    }
    s.sync();
}

#[cfg(test)]
pub fn tests_page() -> Page {
    Engine::webkit(Pending::Load(String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state with a second profile, shown; the two profiles' ids.
    fn two_profiles() -> (State, Id, Id) {
        let mut s = crate::state::tests::fresh();
        let first = s.model.profile().unwrap().1;
        crate::state::tests::new_profile(&mut s, "Work");
        let second = s.model.profile().unwrap().1;
        (s, first, second)
    }

    #[test]
    fn each_profile_has_a_seat_of_its_own_and_default_stays_with_the_first() {
        let (s, first, second) = two_profiles();
        let (a, b) = (seat(&s.core, first).unwrap(), seat(&s.core, second).unwrap());
        assert_eq!(a.profile(), "");
        assert_eq!(b.profile(), s.core.disk.profile(second).unwrap().data_store_uuid);
        let data = chromium_data(&s.core, first).unwrap();
        browser_core::profiles::delete(&s.core.disk, first).unwrap();
        forget_chromium(&s.core, &data);
        assert_eq!(seat(&s.core, second), Some(b), "the next first profile never gets the deleted one's cookies");
    }

    #[test]
    fn a_shared_store_keeps_each_profiles_shield_and_outlives_one_of_them() {
        let (s, first, second) = two_profiles();
        let store = s.core.disk.profile(first).unwrap().data_store_uuid;
        s.core.disk.set_setting(&browser_core::shared_key(second), &store).unwrap();
        assert_ne!(seat(&s.core, first), seat(&s.core, second));
        let data = chromium_data(&s.core, second).unwrap();
        assert!(data.shared && data.default);
        forget_chromium(&s.core, &data);
        assert_eq!(default_store(&s.core), store, "the first profile still uses it");
    }
}
