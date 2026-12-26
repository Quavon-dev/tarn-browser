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
use std::ops::Range;
use std::rc::Rc;

use browser_core::page_history::{committed_title, names_tab};
use browser_core::tabs::TabKey;
use engine::osr::{By, NoStart, Opening, OsrEvent, OsrView, Readiness, Rules, Seat};
use rune::{NativeView, Pixels, Waker};
use store::{Id, WebEngine};
use url::Url;

use crate::state::State;

pub const MIN_ZOOM: f64 = 0.3;

/// What a page or a profile's store sent, in arrival order.
pub enum Msg {
    Osr(Box<OsrEvent>),
    Kit(engine::Event),
    IconLinks(Url, String),
    IconData(Url, String),
    Found(usize, Option<usize>),
    /// Where a page's text holds what Find in Tabs asked for: the query, and the words around it.
    Text(String, Vec<String>),
    /// What a visited page said, for its visit: the profile, the visit, its address and the text.
    PageText(Id, Id, String, String),
    /// From a profile's store: the key's id is the profile's, not a tab's.
    Download(engine::Event),
    /// As `Download`, from the profile's Chromium pages.
    ChromiumDownload(engine::Event),
    /// The page's answer to `media_state`: its audible media, or empty.
    Media(String),
    /// Whether the page plays any media or uses the camera or microphone.
    MediaUsed(bool),
    /// The page answered a ping.
    Alive,
    /// The page's answer to `page_keep`; `None` when it could not say.
    Keep(Option<engine::page_scripts::PageKeep>),
    /// The page's answer to `read_storage`, for the other engine; `None` when there is nothing to carry over.
    Storage(Option<engine::handover::Storage>),
    /// The picture a clip for an easel asked for.
    Clip(browser_core::easel::PendingClip, Option<Vec<u8>>),
    LiveClip(crate::library::easel::LiveClip),
    /// The address and items of a live folder's source page.
    LiveItems(String, String),
    /// A tab's picture for its hover card, as PNG.
    Shot(Option<Vec<u8>>),
    /// The same for the deck.
    Picture(Option<Vec<u8>>),
    /// The page keeps back the address the user waits for.
    KeptBack(Url),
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
        view: RefCell<Option<Rc<crate::native::WebView>>>,
        /// What the view loads once it exists: an address, or a pop-up WebKit already made.
        pending: RefCell<Option<Pending>>,
    },
}

pub enum Pending {
    Load(String),
    #[cfg(target_os = "macos")]
    Popup(crate::native::Popup),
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

/// What Tarn does with a key press an offscreen page got first and left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUse {
    Command(crate::keys::Command),
    /// The editing command of a letter (`OsrView::edit`).
    Edit(char),
}

/// One tab's page.
pub struct Page {
    pub view: View,
    /// Chromium's newest frame and the scale it was painted at.
    pub pixels: Option<Pixels>,
    pub scale: f32,
    /// `pixels` going on beside and above the page (`beyond`), for the glass there to blur.
    pub echo: Vec<Pixels>,
    /// The page's size in points, last laid out.
    pub size: Cell<(f32, f32)>,
    /// Where the page starts in its slot, when the slot is the whole window; in the window, for one
    /// drawn offscreen.
    pub within: Cell<Option<(f32, f32)>>,
    /// How far into that view the sidebar begins.
    pub sheet: Cell<f32>,
    /// The pointer's shape over an offscreen page, and the link under it.
    pub cursor: engine::osr::Cursor,
    pub hover_link: Option<String>,
    /// The picture of what is dragged in an offscreen page, its scale and the point under the pointer.
    pub carried: Option<(Pixels, f32, (f32, f32))>,
    /// The page's colour at its left edge beside the address field.
    pub edge: Option<u32>,
    /// The same of an offscreen page as its frames show it.
    beside: engine::page_edge::Beside,
    /// What a screen reader finds in an offscreen page.
    pub told: crate::told::Told,
    /// Where the page last asked for its menu, which stays anchored there.
    pub menu_at: (f32, f32),
    /// What the keys sent to an offscreen page do if it leaves them alone, by key code.
    pub keys_sent: Vec<(i32, engine::osr::Mods, KeyUse)>,
    /// The user cleared the history the page's Back list is part of, so it is not stored again.
    pub cleared: Cell<bool>,
    /// What the tab's page in the other engine stored, for a view that has yet to be made.
    handover: RefCell<Option<engine::handover::Storage>>,
    /// Set while the user's address is loaded in place of a page that kept it back: that page's Back list.
    pub apart: RefCell<Option<crate::state::BackList>>,
    /// Gone with the page, so that no later answer of it counts for the next one.
    pub here: Rc<()>,
    /// Where its events go: the queue of the window it is in.
    route: Route,
    /// Hears the clicks in a WebKit page, which the shell's canvas does not.
    press: RefCell<Option<crate::native::EventMonitor>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(v) = self.webkit() {
            crate::native::page_left(&v);
        }
    }
}

impl Page {
    fn new(view: View, size: (f32, f32), scale: f32) -> Page {
        let (size, within) = (Cell::new(size), Cell::new(None));
        Page {
            view,
            pixels: None,
            scale,
            echo: Vec::new(),
            size,
            within,
            sheet: Cell::new(crate::design::size::INSET),
            cursor: Default::default(),
            hover_link: None,
            carried: None,
            edge: None,
            beside: Default::default(),
            told: Default::default(),
            menu_at: (0.0, 0.0),
            keys_sent: Vec::new(),
            cleared: Cell::new(false),
            handover: RefCell::default(),
            apart: RefCell::default(),
            here: Rc::default(),
            route: Route::default(),
            press: RefCell::default(),
        }
    }

    pub fn engine(&self) -> WebEngine {
        match self.view {
            View::Chromium(_) | View::ChromiumNative { .. } => WebEngine::Chromium,
            View::WebKit { .. } => WebEngine::WebKit,
        }
    }

    /// Lays the WebKit view out where the window left room for the page.
    pub fn place(&self, v: &crate::native::WebView) {
        let (w, h) = self.size.get();
        let (w, h) = (f64::from(w), f64::from(h));
        match self.within.get() {
            Some((x, y)) => v.set_frame_within(f64::from(x), f64::from(y), w, h, (self.sheet.get().into(), crate::design::radius::float().into())),
            None => v.set_frame(0.0, 0.0, w, h),
        }
    }

    pub fn opened(&self) -> bool {
        self.osr().is_some() || self.webkit().is_some()
    }

    /// The Chromium page, offscreen or native, once it exists.
    pub fn osr(&self) -> Option<Rc<OsrView>> {
        match &self.view {
            View::Chromium(v) => Some(v.clone()),
            View::ChromiumNative { view, .. } => view.borrow().clone(),
            View::WebKit { .. } => None,
        }
    }

    pub fn webkit(&self) -> Option<Rc<crate::native::WebView>> {
        match &self.view {
            View::WebKit { view, .. } => view.borrow().clone(),
            _ => None,
        }
    }

    /// Downloads `url` through the page's own download checks; `started` gets the download's id once
    /// it saves, or why it did not.
    pub fn download(&self, url: &Url, name: Option<&str>, started: impl FnOnce(Result<u64, String>) + 'static) {
        if let Some(view) = self.webkit() {
            view.download(url, name, started);
        } else if let Some(view) = self.osr() {
            view.download(url, name, started);
        } else {
            started(Err("The tab is not ready to download.".to_owned()));
        }
    }

    /// Downloads `url`, or says why the page refused outright; a later failure reports itself.
    pub fn save(&self, url: &Url) -> Result<(), String> {
        let refused = Rc::new(RefCell::new(None));
        let why = refused.clone();
        self.download(url, None, move |started| *why.borrow_mut() = started.err());
        refused.take().map_or(Ok(()), Err)
    }

    /// Undoes typing if a field of the page has the keyboard; false when none has.
    pub fn undo_typing(&self) -> bool {
        self.osr().is_some_and(|v| v.undo_typing()) || self.webkit().is_some_and(|v| v.undo_typing())
    }

    /// The page's background, where its view tells.
    pub fn colour(&self) -> Option<u32> {
        match &self.view {
            View::WebKit { view, .. } => view.borrow().as_ref()?.page_colour(),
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

    /// Loads `url` as the link of the page `from` names.
    pub fn load_link(&self, url: &Url, from: Option<&Url>) {
        match (self.osr(), self.webkit()) {
            (Some(v), _) => v.load_link(url),
            (_, Some(v)) => v.load_link(url, from),
            // Its first load asks whose it is.
            _ => self.load(url.as_str()),
        }
    }

    /// Loads `url`, which `word` lets through.
    pub fn load_anyway(&self, url: &Url, word: &engine::nav_policy::OpenedAnyway) {
        match (self.osr(), self.webkit()) {
            (Some(v), _) => v.load_anyway(url, word),
            (_, Some(v)) => v.load_anyway(url, word),
            _ => self.load(url.as_str()),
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

    pub fn reload_from_origin(&self) {
        match self.osr() {
            Some(v) => v.reload_from_origin(),
            None => drop(self.webkit().map(|v| v.reload_from_origin())),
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

    /// What the page shown calls itself.
    fn title(&self) -> Option<String> {
        let title = self.osr().map(|v| v.title()).or_else(|| self.webkit().map(|v| v.title()));
        title.filter(|t| !t.is_empty())
    }

    /// The page the view last committed, never one still loading. Chromium reports no other.
    pub fn committed_url(&self) -> Option<Url> {
        match self.osr() {
            Some(v) => v.url(),
            None => self.webkit().and_then(|v| v.committed_url()),
        }
    }

    /// Whether the pop-up just refused was a link into the local network the user clicked; says so once.
    pub fn take_refused_link(&self, url: &Url) -> bool {
        match self.osr() {
            Some(v) => v.take_refused_link(url),
            None => self.webkit().is_some_and(|v| v.take_refused_link(url)),
        }
    }

    /// Whether WebKit has a load under way.
    fn is_loading(&self) -> bool {
        self.webkit().is_some_and(|v| v.is_loading())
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
        let zoom = zoom.clamp(MIN_ZOOM, 5.0);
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

    /// Hands the page's answer to a question over as a message, while the page is there.
    fn answer<T: 'static>(&self, engine: &Engine, key: TabKey, wrap: fn(T) -> Msg) -> impl Fn(T) + 'static {
        let (send, here) = (engine.sink(key, wrap), Rc::downgrade(&self.here));
        move |answer| {
            if here.strong_count() > 0 {
                send(answer);
            }
        }
    }

    /// Asks the page whether it plays sound; the answer arrives as `Msg::Media`. Read in an
    /// isolated world; nothing at Lockdown, where no script runs.
    fn ask_media(&self, engine: &Engine, key: TabKey) {
        let deliver = self.answer(engine, key, Msg::Media);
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

    /// Asks the page whether it plays any media, muted media included, or uses the camera or
    /// microphone; the answer arrives as `Msg::MediaUsed`.
    pub fn ask_media_use(&self, engine: &Engine, key: TabKey) {
        let deliver = self.answer(engine, key, Msg::MediaUsed);
        if let Some(v) = self.osr() {
            // A page that hangs answers nothing here, but counts as playing below.
            v.clone().media_state(move |raw| match browser_core::page_ops::MediaState::parse(&raw) {
                Some(m) if m.playing => deliver(true),
                _ => v.media_playing(deliver),
            });
        } else if let Some(v) = self.webkit() {
            v.media_playing(deliver);
        }
    }

    /// Asks the page for an answer, `Msg::Alive`, which waits until its main thread is free.
    pub fn ping(&self, engine: &Engine, key: TabKey) {
        let answer = self.answer(engine, key, |()| Msg::Alive);
        let deliver = move || answer(());
        if let Some(v) = self.osr() {
            v.media_state(move |_| deliver());
        } else if let Some(v) = self.webkit() {
            v.ping(deliver);
        } else {
            deliver();
        }
    }

    /// Asks the page what sleeping would lose; the answer arrives as `Msg::Keep`. False when there
    /// is no page to ask yet.
    pub fn ask_keep(&self, engine: &Engine, key: TabKey) -> bool {
        let deliver = self.answer(engine, key, Msg::Keep);
        if let Some(v) = self.osr() {
            v.page_keep(deliver);
        } else if let Some(v) = self.webkit() {
            v.page_keep(deliver);
        } else {
            return false;
        }
        true
    }

    /// Asks the page for its site's storage; the answer arrives as `Msg::Storage`. False when there
    /// is no page to ask yet.
    pub fn ask_storage(&self, engine: &Engine, key: TabKey) -> bool {
        let deliver = self.answer(engine, key, Msg::Storage);
        if let Some(v) = self.osr() {
            v.read_storage(deliver);
        } else if let Some(v) = self.webkit() {
            v.read_storage(deliver);
        } else {
            return false;
        }
        true
    }

    /// Gives a page that has yet to load what its site stored in the other engine.
    fn hand_over(&self, storage: engine::handover::Storage) {
        match self.osr() {
            Some(v) => v.hand_over(storage),
            None => drop(self.handover.replace(Some(storage))),
        }
    }

    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        self.webkit()?.interaction_state()
    }

    /// Scrolls back to where a page was before it slept.
    pub fn scroll_to(&self, offset: (f64, f64)) {
        on_view!(self, v => v.scroll_to(offset));
    }

    /// Moves a playing video of a page that left the screen into Picture in Picture.
    pub fn enter_pip(&self, done: impl Fn(String) + 'static) {
        let mode = engine::page_scripts::PipMode::Enter;
        on_view!(self, v => v.picture_in_picture(mode, done));
    }

    fn icon_links(&self, origin: &Url, done: impl Fn(String) + 'static) {
        if let Some(v) = self.osr() {
            v.icon_links(origin, done);
        } else if let Some(v) = self.webkit() {
            v.icon_links(origin, done);
        }
    }

    fn fetch_icon(&self, origin: &Url, urls: &[Url], done: impl Fn(String) + 'static) {
        if let Some(v) = self.osr() {
            v.fetch_icon(origin, urls, engine::favicon::MAX_BYTES, done);
        } else if let Some(v) = self.webkit() {
            v.fetch_icon(origin, urls, engine::favicon::MAX_BYTES, done);
        }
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
type Route = Rc<RefCell<Events>>;

/// Events of a page on its way to another window.
pub struct Unread(Vec<(TabKey, Msg)>);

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

/// Where Chromium keeps its data, beside the profile store.
pub fn data_root() -> std::path::PathBuf {
    let folder = if cfg!(target_os = "macos") { "Chromium-OSR" } else { "Chromium" };
    crate::own::data_dir().unwrap_or_else(std::env::temp_dir).join(folder)
}

/// Set for a profile once its downloads tell nothing more.
type Ended = RefCell<std::collections::HashMap<(bool, Id), Rc<Cell<bool>>>>;

/// Chromium for the whole app, and the queue the shown window's page events wait in.
#[derive(Default)]
pub struct Engine {
    started: bool,
    refused: Option<NoStart>,
    /// The user was told that a tab opened in WebKit because of it.
    told: bool,
    events: Events,
    /// What `poll` took and has not applied yet.
    taken: Vec<(TabKey, Msg)>,
    /// Where the profiles' stores report downloads, whichever window opened them.
    downloads: Events,
    downloads_ended: Ended,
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
    pub fn start(&mut self, waker: Waker, passkeys: bool) {
        let wake = waker.clone();
        let mode = chromium_mode();
        engine::chromium::set_passkeys_at_start(passkeys);
        self.refused = engine::osr::start(&data_root(), mode, crate::own::installed(), std::sync::Arc::new(move || wake())).err();
        self.started = self.refused.is_none();
        self.native = self.started && mode == engine::osr::Mode::Native;
        if let Some(why) = self.refused {
            let instead = if cfg!(target_os = "macos") { "Pages open in WebKit." } else { "No page can open." };
            eprintln!("tarn: {} {instead}", not_started(why));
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

    /// Where the downloads of a profile report, from its stores that are open now, until `end_downloads`.
    pub fn download_sink<T: 'static>(&self, (private, id): (bool, Id), wrap: fn(T) -> Msg) -> Rc<dyn Fn(T)> {
        let ended = self.downloads_ended.borrow_mut().entry((private, id)).or_default().clone();
        let tell = self.sink_to(&self.downloads, TabKey { private, id }, wrap);
        Rc::new(move |e| {
            if !ended.get() {
                tell(e);
            }
        })
    }

    /// From here on the downloads the profiles `of` names have tell nothing: the next profile may get the same id.
    pub fn end_downloads(&self, of: impl Fn((bool, Id)) -> bool) {
        self.downloads_ended.borrow_mut().extract_if(|profile, _| of(*profile)).for_each(|(_, ended)| ended.set(true));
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

    /// As `sink`, for all a page reports while it lives, also from the window it moves to.
    fn page_sink<T: 'static>(&self, route: &Route, key: TabKey, wrap: fn(T) -> Msg) -> Rc<dyn Fn(T)> {
        route.replace(self.events.clone());
        let (route, waker) = (route.clone(), self.waker.clone());
        Rc::new(move |e| {
            let events = route.borrow().clone();
            events.borrow_mut().push((key, wrap(e)));
            if let Some(w) = &waker {
                w();
            }
        })
    }

    /// Takes what the tab's page sent this window and it has not read yet.
    pub fn take_unread(&self, key: TabKey) -> Unread {
        let (mine, rest) = self.events.take().into_iter().partition(|(k, _)| *k == key);
        self.events.replace(rest);
        Unread(mine)
    }

    /// From here on the page's events reach the shown window, `unread` first.
    pub fn receive(&self, page: &Page, unread: Unread) {
        page.route.replace(self.events.clone());
        self.events.borrow_mut().extend(unread.0);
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
        let created = core.open_profile(private, profile, || self.download_sink((private, profile), Msg::Download));
        if created == Some(true)
            && let Some(rt) = core.profiles.borrow().get(&(private, profile))
        {
            crate::filters::apply_to(core, &rt.data);
            sort_downloads(core);
            rt.data.cert_exceptions().set(if private { Vec::new() } else { browser_core::cert_error::exceptions(&core.disk, profile) });
            apply_styles(core, private, profile, &rt.data);
            rt.data.set_site_scripts(&browser_core::settings::runnable_site_scripts(&core.disk, core.store(private), profile, private));
        }
        if created == Some(true) && !private {
            apply_hidden(core, profile);
        }
        created.is_some()
    }

    fn webkit(pending: Pending) -> Page {
        let view = View::WebKit { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(Some(pending)) };
        Page::new(view, (0.0, 0.0), 2.0)
    }
}

/// Opens `url` in Chromium. `Ok(None)` where Chromium cannot show it, which on the Mac leaves it to
/// WebKit; `Err` while Chromium opens the profile's store, after which it is asked for again.
fn chromium(s: &State, key: TabKey, url: &str) -> Result<Option<Page>, Readiness> {
    let Some(profile) = s.profile_of(key).filter(|_| s.engine.started && !stale(&s.core)) else { return Ok(None) };
    if !s.engine.open_profile(&s.core, profile.0, profile.1) {
        return Ok(None);
    }
    let Some(seat) = seat(&s.core, profile) else { return Ok(None) };
    if !engine::osr::has_shield(&seat) {
        sync_shield(&s.core, profile);
    }
    match engine::osr::readiness(&seat) {
        Readiness::Ready => {}
        Readiness::Opening => return Err(Readiness::Opening),
        Readiness::Unavailable => return Ok(None),
    }
    let (w, h, scale) = s.engine.size;
    if s.engine.native {
        let view = View::ChromiumNative { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(Some(url.to_owned())) };
        return Ok(Some(Page::new(view, (w, h), scale)));
    }
    let route = Route::default();
    let Some(view) = OsrView::new(opening(s, key, profile, seat, url, (w, h), &route), scale) else { return Ok(None) };
    style(&s.core, profile, &view);
    let mut page = Page::new(View::Chromium(Rc::new(view)), (w, h), scale);
    page.route = route;
    Ok(Some(page))
}

fn opening<'a>(s: &State, key: TabKey, profile: (bool, Id), seat: Seat, url: &'a str, size: (f32, f32), route: &Route) -> Opening<'a> {
    let engine = &s.engine;
    let rules = rules(s, key, profile, url);
    let downloads = engine.download_sink(profile, Msg::ChromiumDownload);
    // No extension runs in a Lockdown page.
    let ext = s.extended(key).filter(|_| !rules.lockdown);
    Opening { seat, url, by: opened_by(s, key), size, ext, rules, sink: engine.page_sink(route, key, |e| Msg::Osr(Box::new(e))), downloads }
}

fn stale(core: &crate::state::Core) -> bool {
    matches!(core.chromium_staleness.get(), browser_core::staleness::Staleness::Unavailable(_))
}

/// Why no page can open where Chromium is the only engine.
fn unavailable(s: &State) -> String {
    if stale(&s.core) {
        s.core.chromium_staleness.get().message().to_owned()
    } else if let Some(why) = s.engine.refused {
        not_started(why).to_owned()
    } else {
        "Tarn could not open this profile's data. Restart Tarn to try again.".to_owned()
    }
}

pub fn not_started(why: NoStart) -> &'static str {
    match why {
        NoStart::NoSandbox => "This system does not let Chromium start in its sandbox.",
        NoStart::DataInUse => "Tarn is already open with this data. Use that window, or close it and open Tarn again.",
        NoStart::NoLock => "The drive with Tarn's data cannot lock files, so another Tarn could damage the data. Move the data to a drive on this computer.",
        NoStart::NoData => "Tarn cannot write to the folder of its data. Check its permissions and the space left on the drive.",
        NoStart::Failed => "Chromium did not start. Restart Tarn to try again.",
    }
}

/// How Chromium pages are shown: Chromium's own view where Rune can host it (macOS), unless
/// `TARN_CHROMIUM_VIEW=offscreen` asks for pages drawn offscreen, as on Linux.
fn chromium_mode() -> engine::osr::Mode {
    let offscreen = std::env::var("TARN_CHROMIUM_VIEW").is_ok_and(|v| v == "offscreen");
    if offscreen || !cfg!(target_os = "macos") { engine::osr::Mode::Offscreen } else { engine::osr::Mode::Native }
}

/// Who asked for a tab's first load: the user as far as `State::word` goes, the page whose link opened it, else the user.
fn opened_by(s: &State, key: TabKey) -> By {
    if let Some(word) = s.model.tab(key).and_then(|t| s.word(key, &Url::parse(&t.url).ok()?)) {
        return By::Anyway(word);
    }
    browser_core::tabs::link_opener(&s.core, key).map_or(By::User, By::Page)
}

/// What holds in a tab's Chromium page from its first load on.
fn rules(s: &State, key: TabKey, (private, profile): (bool, Id), url: &str) -> Rules {
    let scripts = browser_core::settings::runnable_site_scripts(&s.core.disk, s.core.store(private), profile, private);
    let parsed = Url::parse(url).ok();
    let agents = s.model.agent_profile.is_some();
    // A page of an agent's window goes nowhere unless a session says where.
    let agent_gate = s.agent_gate(key).or_else(|| agents.then(|| Rc::new(|_: &Url| false) as _));
    Rules {
        lockdown: s.core.level(private, profile, parsed.as_ref()).is_none_or(|level| level == shield::ShieldLevel::Lockdown),
        file: parsed.is_some_and(|url| s.opened_file(key, &url)),
        refuse_passkeys: agent_gate.is_some(),
        agent_gate: agent_gate.or_else(|| s.auth_gate(key)),
        refuse_downloads: false,
        site_scripts: scripts.iter().map(|(host, js)| engine::page_scripts::site_script(host, js)).collect(),
    }
}

/// Gives a Chromium page the profile's site styles.
pub fn style(core: &crate::state::Core, (private, profile): (bool, Id), view: &OsrView) {
    let mut styles = page_styles(core, private, profile);
    // Chromium has no rule lists, so the elements the user hid go with the styles.
    let hidden = if private { Vec::new() } else { core.disk.zapped_elements(profile).unwrap_or_default() };
    styles.extend(shield::lists::kept_zaps(hidden.iter().map(|(h, s)| (&**h, &**s))).filter_map(|(h, s)| Some((h.to_owned(), shield::lists::zap_css([s])?))));
    view.set_styles(engine::page_scripts::site_styles_script(&styles).as_deref());
}

/// Has both engines save new downloads as the setting says.
pub fn sort_downloads(core: &crate::state::Core) {
    let on = browser_core::prefs::SORT_DOWNLOADS.on(&core.disk);
    core.profiles.borrow().values().for_each(|rt| rt.data.set_sort_downloads(on));
    engine::osr::set_sort_downloads(on);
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
pub fn apply_styles(core: &crate::state::Core, private: bool, profile: Id, data: &crate::native::DataStore) {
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
        return crate::native::FilterLists::remove(&group);
    };
    let core = core.clone();
    crate::native::FilterLists::compile(&group, &id.clone(), vec![json], move |made| {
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
    let Some(host) = crate::native::Host::from_window(slot) else { return };
    let Some(profile) = s.profile_of(key) else { return };
    let Some(seat) = seat(&s.core, profile) else { return };
    let url = pending.borrow_mut().take().unwrap_or_else(|| "about:blank".into());
    match crate::native::native_page(&host, opening(s, key, profile, seat, &url, page.size.get(), &page.route)) {
        Some(v) => {
            style(&s.core, profile, &v);
            if let Some(storage) = page.handover.take() {
                v.hand_over(storage);
            }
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

/// Read at every launch, so the choice is made while the first profile still exists. Only the Mac
/// has such a store.
pub fn default_store(core: &crate::state::Core) -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    if let Some(store) = core.disk.setting(DEFAULT_STORE).ok().flatten() {
        return store;
    }
    let first = core.disk.profiles().ok().and_then(|p| stores(core, p.first()?.id)).map(|(_, used)| used).unwrap_or_default();
    core.disk.set_setting(DEFAULT_STORE, &first).ok();
    first
}

/// Where the profile's Chromium pages run and whose Shield they follow: on the Mac beside its
/// WebKit data and not for a private profile, elsewhere the data the open profile has.
pub fn seat(core: &crate::state::Core, (private, profile): (bool, Id)) -> Option<Seat> {
    if cfg!(target_os = "macos") {
        return if private { None } else { stored_seat(core, profile) };
    }
    core.profiles.borrow().get(&(private, profile)).and_then(|rt| crate::native::seat(&rt.data))
}

/// The seat of what Chromium keeps on disk for a profile.
fn stored_seat(core: &crate::state::Core, profile: Id) -> Option<Seat> {
    let (own, used) = stores(core, profile)?;
    Seat::new(&own, &used, &default_store(core))
}

/// Removes what a profile keeps of a site, in WebKit too on the Mac; its other pages stay.
pub fn clear_site(core: &crate::state::Core, profile: (bool, Id), host: &str, done: impl FnOnce() + 'static) {
    if cfg!(target_os = "macos")
        && let Some(seat) = seat(core, profile)
    {
        engine::osr::clear_site(&seat, host, false, || {});
    }
    if let Some(rt) = core.profiles.borrow().get(&profile) {
        rt.data.clear_site_data(host, move |_| done());
    }
}

/// What Chromium keeps for a profile. Taken before the profile is deleted, reset or moved to
/// Lockdown, since that changes which store is its own.
pub struct ChromiumData {
    seat: Seat,
    used: String,
    shared: bool,
    default: bool,
}

pub fn chromium_data(core: &crate::state::Core, profile: Id) -> Option<ChromiumData> {
    let (_, used) = stores(core, profile)?;
    let others = core.disk.profiles().unwrap_or_default();
    let shared = others.iter().any(|p| p.id != profile && stores(core, p.id).is_some_and(|(_, u)| u == used));
    Some(ChromiumData { seat: stored_seat(core, profile)?, shared, default: used == default_store(core), used })
}

impl ChromiumData {
    /// Gives the profile an empty store in place of the one `forget_chromium` wiped, which Chromium
    /// does not open again in this run.
    pub fn renew(&self, core: &crate::state::Core) {
        if !self.shared {
            core.renew_store(&self.used);
        }
    }

    /// The store the profile uses, another profile's when they share.
    pub fn store(&self) -> &str {
        &self.used
    }
}

pub const DATA_LEFT: &str = "Cookies and site data of Chromium pages could not be deleted. Tarn cannot write to the folder they are in.";

/// Deletes it, after the profile's pages are gone: cookies, storage and cache go now, and a folder
/// Chromium still has open before its next start. What another profile shares stays. False where
/// it stays on disk.
pub fn forget_chromium(core: &crate::state::Core, data: &ChromiumData) -> bool {
    let gone = engine::osr::forget(&data.seat, !data.shared);
    if data.default && !data.shared {
        core.disk.set_setting(DEFAULT_STORE, "").ok();
    }
    gone
}

/// Hands Chromium's request filter the profile's Shield choices and certificate exceptions; until
/// then every request of its Chromium pages is refused.
pub fn sync_shield(core: &crate::state::Core, profile: (bool, Id)) {
    let Some(seat) = seat(core, profile) else { return };
    let exceptions = core.profiles.borrow().get(&profile).map(|rt| rt.data.cert_exceptions());
    give_shield(core, profile, &seat, exceptions.unwrap_or_default());
}

/// Has the pages of `seat` follow the profile's Shield choices, with these certificate exceptions.
pub fn give_shield(core: &crate::state::Core, profile: (bool, Id), seat: &Seat, exceptions: engine::cert::Exceptions) {
    let profiles = core.profiles.borrow();
    let Some(rt) = profiles.get(&profile) else { return };
    let on = |key| browser_core::site::blocks(&core.disk, key);
    let matcher = core.matcher.borrow().only(on("block_ads"), on("block_trackers"), on("block_annoyances"));
    let shield = browser_core::site::shield(&rt.profile, &rt.overrides, &rt.rules, &core.sets.borrow(), matcher);
    engine::osr::set_shield(seat, shield, exceptions);
    engine::osr::set_page_script(seat, on(shield::groups::YOUTUBE_SETTING).then_some(core.youtube_script.borrow().as_str()));
}

/// Sends the profile's Shield choices again after they changed, if its pages use Chromium.
pub fn resync_profile(core: &crate::state::Core, profile: (bool, Id)) {
    if seat(core, profile).is_some_and(|seat| engine::osr::has_shield(&seat)) {
        sync_shield(core, profile);
    }
}

/// As `resync_profile`, for every open profile, after what they all share changed.
pub fn resync_shield(core: &crate::state::Core) {
    let open: Vec<(bool, Id)> = core.profiles.borrow().keys().copied().collect();
    open.into_iter().for_each(|profile| resync_profile(core, profile));
}

/// Counts what Shield blocked on the pages of every window, once per profile and site.
fn count_blocked(s: &mut State, blocked: &std::collections::BTreeMap<(String, String), i64>) {
    let mut counted = std::collections::HashSet::new();
    let mut seats: std::collections::HashMap<(bool, Id), Option<String>> = std::collections::HashMap::new();
    s.each_window(|s| {
        let mut found = Vec::new();
        for (key, _) in s.pages.iter().filter(|(_, p)| p.engine() == WebEngine::Chromium) {
            let Some(profile) = s.profile_of(*key) else { continue };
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

/// Builds the WebKit view once its slot is in the window, or at once for a page not on screen, with the Shield rules of its profile.
fn attach_webkit(s: &State, key: TabKey, page: &Page) {
    let View::WebKit { slot, view, pending } = &page.view else { return };
    if view.borrow().is_some() || !slot.in_window() && s.on_screen().contains(&key) {
        return;
    }
    let Some(host) = crate::native::Host::from_window(slot) else { return };
    let Some((private, profile)) = s.profile_of(key) else { return };
    if !s.engine.open_profile(&s.core, private, profile) {
        return;
    }
    let sink = s.engine.page_sink(&page.route, key, Msg::Kit);
    let made = match pending.borrow_mut().take() {
        #[cfg(target_os = "macos")]
        Some(Pending::Popup(popup)) => {
            let made = crate::native::WebView::adopt(popup, &host, false, sink);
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
            let Some(v) = crate::native::web_view(&host, &rt.data, site.level, features, site_for, sink) else { return };
            s.attach_extensions(key, &v, site.level);
            s.gate_page(key, &v);
            if let Some(storage) = page.handover.take() {
                v.hand_over(storage);
            }
            if let Some(u) = parsed.as_ref().filter(|u| s.opened_file(key, u)) {
                v.load_file(u);
            } else if let Some((u, history)) = parsed.as_ref().filter(|_| !matches!(opened_by(s, key), By::Page(_))).zip(page.apart.take()) {
                v.load_apart(u, history.as_deref(), s.word(key, u).as_ref());
            } else if let Some(state) = browser_core::tabs::kept_page_state(&s.core, key, site.level) {
                v.restore_interaction_state(&state, parsed.as_ref());
            } else if let Some(u) = parsed.filter(|u| matches!(u.scheme(), "http" | "https" | "about")) {
                match opened_by(s, key) {
                    By::Page(from) => v.load_link(&u, from.as_ref()),
                    By::Anyway(word) => v.load_anyway(&u, &word),
                    By::User => v.load(&u),
                }
            }
            Some(v)
        }
    };
    let Some(v) = made else { return };
    s.gate_page(key, &v);
    s.name_page_menu(key, &v);
    if s.auth_gate(key).is_some() {
        v.set_plain_menu();
    }
    page.place(&v);
    v.set_dark(s.page_dark);
    v.set_gestures(browser_core::prefs::GESTURES.on(&s.core.disk));
    v.set_visible(true);
    let pressed = s.engine.page_sink(&page.route, key, Msg::Tool);
    *page.press.borrow_mut() = v.on_press(move || pressed(crate::tools::Answer::Pressed));
    let kept_back = s.engine.page_sink(&page.route, key, Msg::KeptBack);
    v.on_kept_back(move |url| kept_back(url));
    let v = Rc::new(v);
    crate::native::page_opened(&v);
    *view.borrow_mut() = Some(v);
}

/// Counts what Shield blocked in Chromium since the last time; true if anything.
pub fn poll_blocked(s: &mut State) -> bool {
    if !s.engine.started {
        return false;
    }
    let blocked = engine::osr::take_blocked();
    count_blocked(s, &blocked);
    !blocked.is_empty()
}

/// How often pages are asked whether they play sound.
const MEDIA_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Whether page events are printed, which name what private pages show: never in a release build.
fn debugging() -> bool {
    cfg!(debug_assertions) && std::env::var_os("TARN_DEBUG").is_some()
}

/// Runs Chromium's pending work, applies page events and new frames, and opens the active tab's
/// page if it has none. True when anything changed.
pub fn poll(s: &mut State) -> bool {
    if s.engine.started {
        engine::osr::pump();
    }
    let mut changed = false;
    let events = s.engine.take_events();
    s.engine.taken.extend(events);
    while !s.engine.taken.is_empty() {
        let (key, msg) = s.engine.taken.remove(0);
        if debugging()
            && let Msg::Osr(e) = &msg
        {
            eprintln!("osr {key:?} {e:?}");
        }
        changed |= match &msg {
            Msg::Kit(engine::Event::EdgeColourChanged(_)) => false,
            // WebKit says it again with each step of a scroll.
            Msg::Kit(engine::Event::LinkHovered(link)) => s.pages.get(&key).is_some_and(|page| page.hover_link != *link),
            Msg::Media(raw) => !s.stays_silent(key, raw),
            _ => true,
        };
        apply(s, key, msg);
    }
    changed |= poll_blocked(s);
    // Every page is asked now and then whether it plays sound, for the speaker on its tab.
    let now = std::time::Instant::now();
    if s.engine.media_asked.is_none_or(|t| now.duration_since(t) >= MEDIA_EVERY) {
        s.engine.media_asked = Some(now);
        for (key, page) in &s.pages {
            page.ask_media(&s.engine, *key);
        }
    }
    let shown = s.on_screen();
    let bar_below = s.layout == crate::state::Layout::Gestures;
    let sheet = s.docked().then_some(s.sidebar_width);
    let (mut framed, mut recoloured) = (false, Vec::new());
    for (key, page) in &mut s.pages {
        if !shown.contains(key) {
            page.hover_link = None;
        }
        if let View::Chromium(v) = &page.view {
            v.set_hidden(!shown.contains(key));
            v.look_at_field();
            changed |= page.told.follow(v, s.heard.get() && shown.contains(key));
            if let Some(f) = v.take_frame() {
                page.scale = s.engine.size.2;
                page.beside.look(&f.rgba, f.width as usize, page.within.get().map_or(0.0, |(left, _)| left), page.scale, now);
                let (left, top) = page.within.get().map_or((0, 0), |(x, y)| ((x * page.scale).round() as i32, (y * page.scale).round() as i32));
                let (w, h) = (f.width as i32, f.height as i32);
                let above = undithered(&f.rgba[..w.max(0) as usize * 4]);
                page.echo = vec![beside(&f.rgba, (w, h), (left, top), sheet, page.scale), pixels(beyond(&above, (w, 1), 0..w, -top..0), w, top)];
                if bar_below {
                    let last = undithered(&f.rgba[(h - 1).max(0) as usize * w.max(0) as usize * 4..]);
                    let below = (crate::design::size::HEADER * page.scale).ceil() as i32;
                    page.echo.push(pixels(beyond(&last, (w, 1), 0..w, 0..below), w, below));
                }
                page.pixels = Some(Pixels::from_rgba(f.width, f.height, f.rgba));
                framed = true;
            }
            if let Some(colour) = page.beside.tell(now) {
                page.edge = Some(colour);
                recoloured.push(*key);
            }
        }
    }
    s.themes.edge_moved |= s.page_beside().is_some_and(|key| recoloured.contains(&key));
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
            if page.opened() && s.page_in_front() == Some(key) {
                s.want_page_keys();
            }
        }
    }
    let behind = std::mem::take(&mut s.rest.behind);
    s.rest.behind = behind.into_iter().filter(|key| !s.lives_elsewhere(key)).collect();
    let size = s.model.active.and_then(|k| s.pages.get(&k)).map(|page| page.size.get());
    for key in shown.iter().copied().chain(s.rest.behind.clone()) {
        let Some(url) = s.model.tab(key).filter(|_| !s.pages.contains_key(&key)).map(|t| t.url.clone()) else { continue };
        if s.adopt_page(key) {
            changed = true;
            continue;
        }
        let failed = s.live.get(&key).is_some_and(|l| l.failed.is_some());
        if s.extensions_wait(key) || !cfg!(target_os = "macos") && failed {
            continue;
        }
        let refused = s.refused(key, &url);
        let page = match s.engine_for(key, &url) {
            _ if refused.is_some() => None,
            WebEngine::Chromium => match chromium(s, key, if url.is_empty() { "about:blank" } else { &url }) {
                Ok(None) if !cfg!(target_os = "macos") => {
                    s.live_mut(key).failed = Some(unavailable(s));
                    s.sync();
                    changed = true;
                    continue;
                }
                Ok(page) => page,
                Err(_) => continue,
            },
            WebEngine::WebKit => None,
        };
        if debugging() {
            eprintln!("page for {key:?} {url}: chromium={} started={}", page.is_some(), s.engine.started);
        }
        let page = page.unwrap_or_else(|| Engine::webkit(Pending::Load(url.clone())));
        let fell_back = refused.is_none() && page.engine() == WebEngine::WebKit && s.engine.refused.is_some() && s.engine_for(key, &url) == WebEngine::Chromium;
        if let Some(storage) = s.take_handover(key) {
            page.hand_over(storage);
        }
        if let Some(size) = size.filter(|_| !shown.contains(&key)) {
            page.size.set(size);
        }
        page.apart.replace(s.take_apart(key));
        s.pages.insert(key, page);
        s.live_mut(key).loading = refused.is_none();
        if fell_back && !std::mem::replace(&mut s.engine.told, true) {
            s.notify_ahead(key, "Chromium could not start, so this tab is open in WebKit.");
        }
        if let Some(message) = refused {
            s.notify(key, message, None);
        }
        s.sync();
        changed = true;
    }
    let pages = &s.pages;
    s.rest.behind.retain(|key| !pages.contains_key(key));
    changed || framed
}

/// A page may start loads again once no card stands over it.
pub fn cover(s: &State, key: TabKey) {
    if let Some(v) = s.pages.get(&key).and_then(Page::webkit) {
        v.cover(s.stands_in(key));
    }
}

fn apply(s: &mut State, key: TabKey, msg: Msg) {
    match msg {
        Msg::Osr(e) => osr_event(s, key, *e),
        Msg::Kit(e) => {
            let covers = e.covers();
            kit_event(s, key, e);
            if covers {
                cover(s, key);
            }
        }
        Msg::Download(e) => s.download_event((key.private, key.id), false, e),
        Msg::ChromiumDownload(e) => s.download_event((key.private, key.id), true, e),
        Msg::Clip(clip, png) => s.clip_taken(key, &clip, png),
        Msg::LiveClip(what) => s.live_clip(what),
        Msg::KeptBack(url) => s.leave_page_for(key, &url),
        Msg::Tool(answer) => s.tool_answer(key, answer),
        Msg::Assistant(read) => s.assistant_read(key, read),
        Msg::IconLinks(asked, links) => {
            let urls = engine::favicon::candidates(&asked, &links);
            let Some(page) = s.pages.get(&key).filter(|_| !urls.is_empty()) else { return };
            if icon_host(s, key, page.committed_url(), &asked).is_some() {
                let (send, from) = (s.engine.sink(key, |(asked, data)| Msg::IconData(asked, data)), asked.clone());
                page.fetch_icon(&asked, &urls, move |data| send((from.clone(), data)));
            }
        }
        Msg::IconData(asked, data) => {
            let shown = s.pages.get(&key).and_then(Page::committed_url);
            if let Some(host) = icon_host(s, key, shown, &asked)
                && let Some(png) = engine::favicon::normalize(&data)
            {
                s.set_icon(key, &host, &png);
            }
        }
        Msg::Text(query, found) => s.found_in_tab(key, &query, found),
        Msg::PageText(profile, visit, url, text) => s.store_page_text(profile, visit, &url, &text),
        Msg::LiveItems(page, items) => s.fill_live_folders(key, &page, &items),
        Msg::Shot(png) => s.took_shot(key, png),
        Msg::Picture(png) => s.took_picture(key, png),
        Msg::Found(count, current) => found(s, key, count, current),
        Msg::Keep(keep) => s.keep_answered(key, keep),
        Msg::Storage(storage) => s.finish_switch(key, storage),
        Msg::Alive => s.page_answered(key),
        Msg::MediaUsed(used) => s.media_answered(key, used),
        Msg::Media(raw) => s.heard_media(key, browser_core::page_ops::MediaState::parse(&raw)),
    }
}

/// Keeps the stored tab's address and title in step with its page.
fn note_page(s: &mut State, key: TabKey, url: &str, title: Option<&str>) {
    let Some(was) = s.model.stored_tab(&s.core, key) else { return };
    let title = title.unwrap_or(&was.title);
    if was.url != url || title != was.title {
        s.core.store(key.private).update_tab_page(key.id, url, title).ok();
        if let Some(t) = s.model.tab_mut(key) {
            (t.url, t.title) = (url.to_owned(), title.to_owned());
        }
    }
}

/// As `note_page` for a page that just came, whose title may still be on its way.
fn note_committed(s: &mut State, key: TabKey, url: &Url, title: &str) {
    let Some(was) = s.model.stored_tab(&s.core, key).map(|t| t.url) else { return };
    note_page(s, key, url.as_str(), committed_title(&was, url, title));
}

/// The page changed its address without loading.
fn page_moved(s: &mut State, key: TabKey, url: &Url) {
    let Some(old) = s.model.stored_tab(&s.core, key) else { return };
    note_page(s, key, url.as_str(), None);
    s.rest.moved(key);
    // Once a load is called off WebKit names the page still there, which was not visited again.
    let live = s.live_mut(key);
    if !std::mem::take(&mut live.expected) && live.same_document.visit(&old.url, url, std::time::Instant::now()) {
        s.record_visit(key, url.as_str(), &old.title);
    }
}

/// The host a page's icon is kept under, while the tab shows `shown` from the origin that was asked.
/// None for a page over http, at Lockdown, under a certificate exception or behind a card of Tarn's.
fn icon_host(s: &State, key: TabKey, shown: Option<Url>, asked: &Url) -> Option<String> {
    let shown = shown.filter(|u| u.origin() == asked.origin() && !s.stands_in(key))?;
    let profile = s.profile_of(key).filter(|p| !s.cert_excepted(*p, &shown))?;
    let lockdown = s.core.level(profile.0, profile.1, Some(&shown)).is_none_or(|level| level == shield::ShieldLevel::Lockdown);
    engine::favicon::icon_host(&shown, lockdown)
}

fn ask_icon(s: &State, key: TabKey) {
    let Some(page) = s.pages.get(&key) else { return };
    let Some(shown) = page.committed_url().filter(|u| icon_host(s, key, Some(u.clone()), u).is_some()) else { return };
    let (send, from) = (s.engine.sink(key, |(page, links)| Msg::IconLinks(page, links)), shown.clone());
    page.icon_links(&shown, move |links| send((from.clone(), links)));
}

fn set_title(s: &mut State, key: TabKey, title: &str) {
    let leaving = s.stands_in(key) || s.live.get(&key).is_some_and(|l| l.loading);
    let shown = s.pages.get(&key).and_then(Page::committed_url);
    let was = s.model.stored_tab(&s.core, key).filter(|t| t.title != title && names_tab(shown.as_ref(), leaving, &t.url));
    let Some(was) = was.filter(|_| !title.is_empty()) else { return };
    s.core.store(key.private).set_tab_title(key.id, title).ok();
    if let Some(t) = s.model.tab_mut(key) {
        t.title = title.to_owned();
        let loading = s.live.get(&key).is_some_and(|l| l.loading);
        s.model.note_title(key, &was.title, title, loading);
    }
    s.retitle_visit(key, &was.url, title);
}

/// The find bar counts the active tab's matches only.
fn found(s: &mut State, key: TabKey, count: usize, current: Option<usize>) {
    if s.model.active == Some(key) {
        s.find_count = Some((count, current));
    }
}

fn hovered(s: &mut State, key: TabKey, link: Option<String>) {
    if let Some(page) = s.pages.get_mut(&key) {
        page.hover_link = link;
    }
}

/// A load that ended without a page, such as a download, leaves the one before it, so its tab goes
/// back to that one's address. Whether it did.
fn back_to_shown(s: &mut State, key: TabKey) -> bool {
    let shown = s.pages.get(&key).and_then(Page::committed_url).filter(|u| u.as_str() != "about:blank");
    shown.is_some_and(|shown| goes_back_to(s, key, shown))
}

pub fn goes_back_to(s: &mut State, key: TabKey, shown: Url) -> bool {
    if s.stands_in(key) {
        return false;
    }
    let title = s.pages.get(&key).and_then(Page::title);
    // WebKit may have named the address again already, but not the title.
    if s.model.stored_tab(&s.core, key).is_none_or(|t| Url::parse(&t.url).ok().as_ref() == Some(&shown) && (title.is_none() || !t.title.is_empty())) {
        return false;
    }
    note_page(s, key, shown.as_str(), title.as_deref());
    true
}

/// Applies what the tab's page already said about the load it is in, before the tab starts another:
/// afterwards it would speak for the new one.
pub fn settle_load(s: &mut State, key: TabKey) {
    use engine::Event as E;
    let page = |e: &E| {
        matches!(e, E::Loading(_) | E::Committed { .. } | E::Finished { .. } | E::TitleChanged(_) | E::UrlChanged { .. })
            || matches!(e, E::Failed { .. } | E::CertificateError { .. } | E::HttpsRefused(_) | E::Blocked { .. })
    };
    let of_load = |msg: &Msg| match msg {
        Msg::Osr(e) => {
            matches!(**e, OsrEvent::Loading { .. } | OsrEvent::Address(_) | OsrEvent::Title(_) | OsrEvent::Shown(_) | OsrEvent::Stayed { .. })
                || matches!(&**e, OsrEvent::Engine(e) if page(e))
        }
        Msg::Kit(e) => page(e),
        _ => false,
    };
    let mine = |(k, msg): &mut (TabKey, Msg)| *k == key && of_load(msg);
    let mut said: Vec<_> = s.engine.taken.extract_if(.., mine).collect();
    said.extend(s.engine.events.borrow_mut().extract_if(.., mine));
    for (key, msg) in said {
        apply(s, key, msg);
    }
}

/// Reads what the downloads of the profiles `of` names have reported.
pub fn settle_downloads(s: &mut State, of: impl Fn((bool, Id)) -> bool) {
    let mine = |(key, msg): &mut (TabKey, Msg)| matches!(msg, Msg::Download(_) | Msg::ChromiumDownload(_)) && of((key.private, key.id));
    let mut said: Vec<_> = s.engine.taken.extract_if(.., mine).collect();
    said.extend(s.engine.downloads.borrow_mut().extract_if(.., mine));
    for (key, msg) in said {
        apply(s, key, msg);
    }
}

/// Ends the tab's load, one that has yet to start included, and shows what it had before.
pub fn stop(s: &mut State, key: TabKey) {
    let Some(page) = s.pages.get(&key) else { return };
    page.stop();
    cover(s, key);
    s.live_mut(key).loading = false;
    back_to_shown(s, key);
    s.sync();
}

fn osr_event(s: &mut State, key: TabKey, e: OsrEvent) {
    match e {
        OsrEvent::Blank => {
            if let Some(page) = s.pages.get_mut(&key) {
                page.pixels = None;
                page.echo.clear();
            }
        }
        OsrEvent::Title(t) => set_title(s, key, &t),
        OsrEvent::Address(url) => match Url::parse(&url) {
            // Between load start and end the address belongs to that load.
            Ok(url) if s.live.get(&key).is_some_and(|l| !l.loading) => page_moved(s, key, &url),
            Ok(url) => note_committed(s, key, &url, ""),
            Err(_) => note_page(s, key, &url, None),
        },
        OsrEvent::Loading { loading, back, forward } => {
            let was = s.live.get(&key).is_some_and(|l| l.loading);
            let l = s.live_mut(key);
            (l.loading, l.back, l.forward) = (loading, back, forward);
            l.expected &= loading;
            if was
                && !loading
                && !s.stands_in(key)
                && let Some(mut t) = s.model.stored_tab(&s.core, key)
            {
                s.live_mut(key).crashed = false;
                // Its title came while the tab still counted as on its way here.
                if t.title.is_empty()
                    && let Some(title) = s.pages.get(&key).and_then(Page::title)
                {
                    set_title(s, key, &title);
                    t.title = title;
                }
                s.record_visit(key, &t.url, &t.title);
                s.keep_page_text(key, &t.url);
                s.page_loaded(key, &t.url);
                s.offer_translation(key, &t.url);
                ask_icon(s, key);
            }
        }
        OsrEvent::Shown(url) => drop(goes_back_to(s, key, url)),
        OsrEvent::Stayed { back, forward } => {
            let l = s.live_mut(key);
            (l.loading, l.expected, l.back, l.forward) = (false, false, back, forward);
        }
        OsrEvent::Engine(e) => return kit_event(s, key, e),
        OsrEvent::Cursor(c) => {
            if let Some(page) = s.pages.get_mut(&key) {
                page.cursor = c;
            }
        }
        OsrEvent::Carries(carried) => {
            if let Some(page) = s.pages.get_mut(&key) {
                page.carried = carried.map(|c| (Pixels::from_rgba(c.picture.width, c.picture.height, c.picture.rgba), page.scale, c.hotspot));
            }
        }
        OsrEvent::FilesLeft(files) => return s.drop_files(&files),
        OsrEvent::Fullscreen(on) => s.page_full_screen(key, on),
        OsrEvent::Status(text) => hovered(s, key, text),
        OsrEvent::Found(count, current) => found(s, key, count, Some(current)),
        OsrEvent::Menu(menu) => {
            if s.on_screen().contains(&key)
                && s.page_usable(key)
                && let Some(page) = s.pages.get_mut(&key)
            {
                page.menu_at = (menu.x, menu.y);
                s.page_menu = Some((key, *menu));
            }
        }
        OsrEvent::Swipe(phase, dx, dy) => return s.page_swipe(key, phase, dx, dy),
        OsrEvent::KeyLeft(code, mods) => return key_left(s, key, code, mods),
    }
    s.sync();
}

fn ask_command(s: &mut State, c: crate::keys::Command) {
    s.asked.push((s.focused.clone(), std::sync::Arc::new(move |s: &mut State, tx: &mut crate::Tx| crate::views::run_command(s, c, tx))));
}

fn key_left(s: &mut State, key: TabKey, code: i32, mods: engine::osr::Mods) {
    let Some(page) = s.pages.get(&key).filter(|_| s.model.active == Some(key)) else { return };
    match page.keys_sent.iter().find(|(c, m, _)| (*c, *m) == (code, mods)).map(|(.., then)| *then) {
        Some(KeyUse::Command(c)) => ask_command(s, c),
        Some(KeyUse::Edit(c)) => {
            if let Some(v) = page.osr() {
                v.edit(c);
            }
        }
        None => {}
    }
}

/// The event of a link WebKit made a pop-up for, where a rule sends its address to another space: a
/// tab there, without the page that opened it. A script's `window.open` keeps its opener, which
/// sign-in and payment pop-ups need.
#[cfg(target_os = "macos")]
fn routed_link(s: &State, key: TabKey, url: Option<&Url>, link: bool) -> Option<engine::Event> {
    let url = url.filter(|u| link && s.agent_gate(key).is_none() && s.routed_space(u.as_str()).is_some_and(|ix| ix != s.model.space_ix))?;
    let from = s.pages.get(&key).and_then(Page::committed_url).and_then(|page| page.join("/").ok());
    Some(engine::Event::OpenTab { url: url.clone(), from, background: false, split: false })
}

pub fn kit_event(s: &mut State, key: TabKey, e: engine::Event) {
    use engine::Event as E;
    if s.model.agent_profile.is_some()
        && let E::Prompt(prompt) = &e
        && (prompt.kind.is_permission() || matches!(prompt.kind, engine::PromptKind::ClientCertificate { .. }))
    {
        // Nobody answers these for an agent; dropping the question declines it.
        return;
    }
    // The engine names the page still there before it says that the load of another one failed.
    let failed = match &e {
        E::CertificateError { url, .. } => Some(url),
        E::Failed { url, code, .. } if !matches!(code, -999 | 102) => url.as_ref(),
        _ => None,
    };
    if let Some(url) = failed {
        s.keep_link(key, url);
        note_page(s, key, url.as_str(), Some(""));
    }
    if matches!(e, E::Blocked { .. } | E::HttpsRefused(_))
        && let Some(live) = s.live.get_mut(&key)
    {
        live.typed = None;
    }
    let Some(e) = s.extension_event(key, e) else { return };
    let Some(e) = s.auth_event(key, e) else { return s.sync() };
    let Some(e) = s.mini_event(key, e) else { return s.sync() };
    let Some(e) = s.safety_event(key, e) else { return s.sync() };
    let opens = matches!(e, E::OpenTab { .. } | E::PeekLink(..));
    #[cfg(target_os = "macos")]
    let opens = opens || matches!(e, E::Popup(_));
    // A page opens nothing once its tab is gone or in another space than the one shown.
    if opens && s.model.tab(key).is_none() {
        return;
    }
    // The page behind a card goes on, but no longer speaks for the tab.
    let behind = match &e {
        E::Finished { url, .. } | E::UrlChanged { url, .. } => s.under(key, Some(url.clone())),
        E::Loading(true) => s.page_under(key),
        _ => None,
    }
    .is_some();
    #[cfg(target_os = "macos")]
    let e = match e {
        E::Popup(popup) => routed_link(s, key, popup.url.as_ref(), popup.link).unwrap_or(E::Popup(popup)),
        e => e,
    };
    match e {
        E::Loading(true) if behind => {}
        E::Loading(on) => s.live_mut(key).loading = on,
        E::Committed { url, title, can_go_back, can_go_forward, error_page } => {
            engine::startup::mark("first page commit");
            let l = s.live_mut(key);
            (l.committed, l.expected, l.back, l.forward) = (true, false, can_go_back, can_go_forward);
            s.load_starts(key);
            hovered(s, key, None);
            let l = s.live_mut(key);
            if !error_page {
                l.failed = None;
            }
            note_committed(s, key, &url, &title);
            if let Some(v) = s.pages.get(&key).and_then(Page::webkit) {
                s.name_page_menu(key, &v);
                if !v.filtered() {
                    s.note_unfiltered(key, &url);
                }
            }
            s.ask_extension_sites(key, &url);
        }
        E::Finished { url, title, can_go_back, can_go_forward } => {
            let l = s.live_mut(key);
            (l.loading, l.back, l.forward, l.crashed) = (false, can_go_back, can_go_forward, false);
            if !behind {
                note_committed(s, key, &url, &title);
            }
            // WebKit may name a page after it finished; one loaded again keeps the name it had.
            let title = s.model.stored_tab(&s.core, key).filter(|_| !behind).map_or(title, |t| t.title);
            s.record_visit(key, url.as_str(), &title);
            s.keep_page_text(key, url.as_str());
            s.keep_page_state(key);
            s.page_loaded(key, url.as_str());
            s.offer_translation(key, url.as_str());
            ask_icon(s, key);
        }
        E::TitleChanged(t) => set_title(s, key, &t),
        E::EdgeColourChanged(colour) => {
            if let Some(page) = s.pages.get_mut(&key) {
                page.edge = Some(colour);
            }
            s.themes.edge_moved |= s.page_beside() == Some(key);
        }
        E::UrlChanged { url, can_go_back, can_go_forward } => {
            let l = s.live_mut(key);
            (l.back, l.forward) = (can_go_back, can_go_forward);
            if !behind {
                page_moved(s, key, &url);
            }
        }
        // A load the user or a download ended is no failure of the page's.
        E::Failed { code: -999 | 102, .. } => {
            // One that another load replaced leaves the address to that load.
            let replaced = s.pages.get(&key).is_some_and(Page::is_loading);
            s.live_mut(key).loading = replaced;
            if !replaced {
                back_to_shown(s, key);
            }
        }
        E::Failed { message, .. } => {
            let l = s.live_mut(key);
            (l.loading, l.failed) = (false, Some(message));
        }
        #[cfg(target_os = "macos")]
        E::Popup(popup) if s.model.burner_shown() || !s.agent_admits(key, popup.url.as_ref()) => drop(popup),
        #[cfg(target_os = "macos")]
        E::Popup(popup) => {
            if let Some(new) =
                s.model.open_tab(&s.core, "", Some(WebEngine::WebKit), browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top)
            {
                s.model.reload_space(&s.core);
                s.agent_follow(key, new);
                s.pages.insert(new, popup_page(popup));
                s.select_key(new);
            }
        }
        // As a pop-up's tab: its first load is the page's link, so S10 judges every hop.
        E::OpenTab { url, .. } if !s.agent_admits(key, Some(&url)) => {}
        // The burner keeps its one tab, which follows the link itself.
        E::OpenTab { url, from, .. } if s.model.burner_shown() => s.follow_here(key, url.as_str(), Some(from)),
        E::OpenTab { url, from, background, split } => {
            // A tab an agent uses leads to one beside it, never into another space.
            let gated = s.agent_gate(key).is_some();
            let routed = !gated && s.follow_route(url.as_str());
            if let Some(new) =
                s.model.open_tab(&s.core, url.as_str(), s.window.web_engine, browser_core::tabs::Opened::Link(key), browser_core::layout::TabPlacement::Top)
            {
                s.model.reload_space(&s.core);
                s.agent_follow(key, new);
                s.set_link(new, Some(from));
                if split && !routed {
                    s.split_link(key, new);
                } else if !background || routed {
                    s.select_key(new);
                } else {
                    s.rest.behind.push(new);
                }
            }
        }
        // No peek from a tab an agent uses, or over another tab's page.
        E::PeekLink(..) if !s.agent_admits(key, None) || !s.on_screen().contains(&key) => {}
        E::PeekLink(url, from) if s.peeks(key) => s.follow_here(key, url.as_str(), Some(from)),
        E::PeekLink(url, from) => s.open_peek(Some(key), url.as_str(), Some(from)),
        E::ShieldLevelChanged(url) => {
            s.drop_page(key);
            if s.opened_anyway(key, &url) { s.load_past(key, &url) } else { s.load_in(key, url.as_str()) }
        }
        E::RebuildForLink(url) => {
            // Not where the load it was part of started, which may be on the local network.
            let from = s.pages.get(&key).and_then(Page::committed_url);
            s.follow_here(key, url.as_str(), Some(from));
        }
        E::WebEngineOutdated => {
            crate::state::check_chromium(&s.core);
            s.drop_page(key);
            if cfg!(target_os = "macos") {
                s.hold_warning("This version of Chromium is too old to use safely, so the page opens in WebKit.");
            }
        }
        E::ContentProcessTerminated => {
            let again = std::mem::replace(&mut s.live_mut(key).crashed, true);
            s.drop_page(key);
            if again {
                s.live_mut(key).failed = Some("The page crashed again and was not reloaded.".into());
            }
        }
        E::OnlyDownloaded => drop(s.close_popup(key)),
        E::Closed => {
            if !s.close_popup(key) {
                s.close_tab(key);
            }
        }
        E::LinkHovered(link) => hovered(s, key, link),
        E::FullScreen(on) => s.page_full_screen(key, on),
        E::AgentHeld(url) => s.agent_held(key, url),
        E::SearchSelection(text) => s.search_selection(key, &text),
        E::InsertSnippet if s.model.active == Some(key) => ask_command(s, crate::keys::Command::InsertSnippet),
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

/// The part `x` by `y` of an image of `size` that goes on past its left edge as its own mirror image
/// and above its top edge as its first row. Empty for an empty part.
fn beyond(rgba: &[u8], (w, h): (i32, i32), x: Range<i32>, y: Range<i32>) -> Vec<u8> {
    let at = |i: i32| if i < 0 { (-1 - i).min(w - 1) } else { i } as usize;
    let mut out = Vec::with_capacity(x.len() * y.len() * 4);
    for row in y.clone() {
        let line = &rgba[row.clamp(0, h - 1) as usize * w as usize * 4..][..w as usize * 4];
        for column in x.clone() {
            out.extend_from_slice(&line[at(column) * 4..][..4]);
        }
    }
    out
}

fn pixels(rgba: Vec<u8>, w: i32, h: i32) -> Pixels {
    Pixels::from_rgba(w.max(0) as u32, h.max(0) as u32, rgba)
}

/// What is `left` of a page and beside what is `top` above it: under the sidebar the page's mirror
/// image, for the glass to blur, and in the strip around a docked one, `sheet` points wide, the
/// colours of the page's edge.
fn beside(rgba: &[u8], (w, h): (i32, i32), (left, top): (i32, i32), sheet: Option<f32>, scale: f32) -> Pixels {
    const EDGE: f32 = 12.0;
    let mut out = beyond(rgba, (w, h), -left..0, -top..h);
    let looked_at = ((EDGE * scale) as usize).min(w as usize);
    if let Some(sheet) = sheet.filter(|_| left > 0) {
        let edge = engine::page_edge::down_the_left(rgba, w as usize * 4, looked_at);
        let (inset, round) = (crate::design::size::INSET * scale, crate::design::radius::float() * scale);
        let ends = (top + h) as f32 - inset;
        for (y, row) in out.as_chunks_mut::<4>().0.chunks_exact_mut(left as usize).enumerate() {
            let middle = y as f32 + 0.5;
            let colour = edge[(y as i32 - top).max(0) as usize];
            let deep = (round - (middle - inset).min(ends - middle)).max(0.0);
            let bend = round - (round * round - deep * deep).max(0.0).sqrt();
            let under = if (inset..ends).contains(&middle) { inset + bend..inset + sheet * scale - bend } else { 0.0..0.0 };
            row.iter_mut().enumerate().filter(|(x, _)| !under.contains(&(*x as f32 + 0.5))).for_each(|(_, pixel)| *pixel = colour);
        }
    }
    pixels(out, left, top + h)
}

/// A row of pixels without Chromium's dithering, which would show as lines where the row repeats:
/// each pixel becomes the mean of those around it that differ from it no more than dithering does.
fn undithered(row: &[u8]) -> Vec<u8> {
    let pixels = row.as_chunks::<4>().0;
    let near = |a: &[u8; 4], b: &[u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1);
    let mean = |(i, own): (usize, &[u8; 4])| {
        let (mut sum, mut count) = ([0u32; 4], 0);
        for p in pixels[i.saturating_sub(DITHER / 2)..pixels.len().min(i + DITHER / 2)].iter().filter(|p| near(own, p)) {
            count += 1;
            (0..4).for_each(|c| sum[c] += u32::from(p[c]));
        }
        sum.map(|c| ((c + count / 2) / count) as u8)
    };
    pixels.iter().enumerate().flat_map(mean).collect()
}

/// How many pixels Chromium's dithering takes to repeat.
const DITHER: usize = 8;

#[cfg(test)]
pub fn tests_commit(s: &mut State, key: TabKey, url: &str) {
    let url = Url::parse(url).unwrap();
    kit_event(s, key, engine::Event::Committed { url, title: String::new(), can_go_back: true, can_go_forward: false, error_page: false });
}

/// The page of a window WebKit made for a page.
#[cfg(target_os = "macos")]
pub fn popup_page(popup: crate::native::Popup) -> Page {
    Engine::webkit(Pending::Popup(popup))
}

#[cfg(test)]
pub fn tests_page() -> Page {
    Engine::webkit(Pending::Load(String::new()))
}

#[cfg(test)]
pub fn tests_chromium_page() -> Page {
    let view = View::ChromiumNative { slot: NativeView::new(), view: RefCell::new(None), pending: RefCell::new(None) };
    Page::new(view, (0.0, 0.0), 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page of the tab, known by its own mark, and a way to report as it does.
    fn live_page(s: &mut State, key: TabKey) -> (Rc<()>, Rc<dyn Fn(engine::Event)>) {
        let page = tests_page();
        let known = (page.here.clone(), s.engine.page_sink(&page.route, key, Msg::Kit));
        s.pages.insert(key, page);
        known
    }

    fn holds(s: &State, key: TabKey, mark: &Rc<()>) -> bool {
        s.pages.get(&key).is_some_and(|p| Rc::ptr_eq(&p.here, mark))
    }

    #[test]
    fn a_link_told_again_while_the_page_scrolls_draws_nothing_anew() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let (_page, report) = live_page(&mut s, key);
        poll(&mut s);
        for (link, changes) in [(None, false), (Some("https://b.test/"), true), (Some("https://b.test/"), false), (None, true), (None, false)] {
            report(engine::Event::LinkHovered(link.map(Into::into)));
            assert_eq!(poll(&mut s), changes, "{link:?}");
        }
    }

    #[test]
    fn a_pages_snippet_entry_runs_the_command() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        kit_event(&mut s, key, engine::Event::InsertSnippet);
        assert_eq!(s.asked.len(), 1);
    }

    #[test]
    fn a_torn_off_tab_keeps_its_page_and_what_it_reports_follows() {
        use crate::state::windows::{MAIN, enter};
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let (mark, report) = live_page(&mut s, key);
        (s.live_mut(key).back, s.live_mut(key).blocked) = (true, 3);
        report(engine::Event::TitleChanged("Unread".into()));
        s.tear_off(key, None, &mut rune::Tx::default());
        assert!(s.pages.is_empty() && s.engine.take_events().is_empty());
        let torn = s.front.clone();
        enter(&mut s, Some(&torn));
        assert!(holds(&s, key, &mark) && s.live[&key].back && s.live[&key].blocked == 3);
        enter(&mut s, Some(MAIN));
        report(engine::Event::TitleChanged("Later".into()));
        assert!(s.engine.take_events().is_empty());
        enter(&mut s, Some(&torn));
        let titles: Vec<_> =
            s.engine.take_events().into_iter().filter_map(|(_, m)| if let Msg::Kit(engine::Event::TitleChanged(t)) = m { Some(t) } else { None }).collect();
        assert_eq!(titles, ["Unread", "Later"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn tabs_the_user_opened_load_behind_the_shown_one_and_restored_ones_do_not() {
        let url = |u: &str| Url::parse(u).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::open(dir.path());
        for u in ["https://a.test/", "https://b.test/", "https://c.test/"] {
            s.new_tab(u);
        }
        let shown = s.model.active.unwrap();
        poll(&mut s);
        assert_eq!(s.pages.len(), 3);
        let from = Some(url("https://c.test/"));
        kit_event(&mut s, shown, engine::Event::OpenTab { url: url("https://d.test/"), from: from.clone(), background: true, split: false });
        poll(&mut s);
        assert_eq!((s.pages.len(), s.model.active), (4, Some(shown)));
        let link = s.current().tabs.iter().find(|t| t.host == "d.test").unwrap().key;
        assert!(matches!(opened_by(&s, link), By::Page(f) if f == from), "it loads as its page's link");
        s.drop_page(link);
        poll(&mut s);
        assert!(!s.pages.contains_key(&link), "a page put to sleep stays asleep");
        drop(s);
        let mut s = State::open(dir.path());
        assert_eq!(s.current().tabs.len(), 4);
        poll(&mut s);
        assert_eq!(s.pages.keys().copied().collect::<Vec<_>>(), s.on_screen(), "of the last session only the shown tab loads");
    }

    #[test]
    fn a_chromium_page_in_a_mini_window_is_held_to_a_links_rules_and_moves_without_loading_again() {
        use crate::keys::Command;
        use crate::state::windows::{MAIN, enter, mini};
        let url = |u: &str| Url::parse(u).unwrap();
        let mail = || OsrEvent::Engine(engine::Event::ExternalScheme { url: url("mailto:a@b.test"), origin: None });
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let profile = s.model.profile();
        assert!(s.open_mini("https://b.test/", false, &mut rune::Tx::default()));
        let window = s.mini_window().unwrap().to_owned();
        enter(&mut s, Some(&window));
        let key = s.mini_tab().unwrap();
        assert!(matches!(opened_by(&s, key), By::Page(None)), "every hop is judged as a link's of no known page");
        assert_eq!(s.profile_of(key), profile, "in the profile of the space it would open in");

        let page = tests_chromium_page();
        let (mark, report) = (page.here.clone(), s.engine.page_sink(&page.route, key, |e| Msg::Osr(Box::new(e))));
        s.pages.insert(key, page);
        osr_event(&mut s, key, mail());
        assert!(s.live.get(&key).is_none_or(|l| l.safety.external.is_none()), "no other app opens from here");
        let from = Some(url("https://b.test/"));
        let link = engine::Event::OpenTab { url: url("https://c.test/"), from: from.clone(), background: false, split: false };
        osr_event(&mut s, key, OsrEvent::Engine(link));
        s.live_mut(key).back = true;
        report(OsrEvent::Title("Later".into()));

        mini::command(&mut s, Command::OpenInTarn, &mut rune::Tx::default());
        assert_eq!((s.at.as_str(), s.model.active, s.model.profile()), (MAIN, Some(key), profile));
        assert!(holds(&s, key, &mark) && s.live[&key].back, "the same page, with its history");
        assert!(matches!(&s.pages[&key].view, View::ChromiumNative { pending, .. } if pending.borrow().is_none()), "nothing is loaded again");
        let told = |(k, m): &(TabKey, Msg)| *k == key && matches!(m, Msg::Osr(e) if matches!(&**e, OsrEvent::Title(t) if t == "Later"));
        assert!(s.engine.take_events().iter().any(told), "and what it reports follows");
        let opened = s.current().tabs.iter().find(|t| t.host == "c.test").unwrap().key;
        assert!(matches!(opened_by(&s, opened), By::Page(f) if f == from), "its link is its page's");
        osr_event(&mut s, key, mail());
        assert!(s.live[&key].safety.external.is_some(), "a tab asks before another app opens");
    }

    #[test]
    fn a_tab_shown_in_another_window_takes_its_page_along() {
        use crate::state::windows::{MAIN, Start, enter};
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let a = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        let b = s.model.active.unwrap();
        let (mark, _) = live_page(&mut s, b);
        s.open_window(Start::New, &mut rune::Tx::default());
        let second = s.front.clone();
        enter(&mut s, Some(&second));
        s.follow_others();
        s.select_key(b);
        poll(&mut s);
        assert!(holds(&s, b, &mark) && s.model.active == Some(b));
        enter(&mut s, Some(MAIN));
        poll(&mut s);
        assert!(!s.pages.contains_key(&b) && s.model.active == Some(a), "one page per tab: the window it left shows another");
        enter(&mut s, Some(&second));
        poll(&mut s);
        assert!(holds(&s, b, &mark), "it stays where it went");
    }

    /// `on_mac`, or elsewhere, where a load ends at once as Chromium does not run in tests, whether
    /// the tab says just that.
    fn or_not_started(s: &State, key: TabKey, on_mac: bool) -> bool {
        let live = &s.live[&key];
        if cfg!(target_os = "macos") { on_mac } else { live.failed == Some(unavailable(s)) && live.safety.stopped.is_none() }
    }

    #[test]
    fn a_tab_of_a_kind_that_never_opens_says_so_and_loads_nothing() {
        for (url, says) in [("data:text/html,bank.test", "“data:”"), ("file:///etc/passwd", "Open File"), ("https://a.test/", "")] {
            let mut s = crate::state::tests::fresh();
            s.new_tab(url);
            let key = s.model.active.unwrap();
            poll(&mut s);
            let said = s.tab_safety().and_then(|t| t.notice.as_ref()).map(|n| n.text.clone()).unwrap_or_default();
            assert!(said.contains(says) && said.is_empty() == says.is_empty(), "{url}: {said}");
            let live = &s.live[&key];
            // Chromium does not run here, and elsewhere than on the Mac nothing stands in for it.
            let opens = if cfg!(target_os = "macos") { live.loading } else { live.failed.is_some() };
            assert_eq!(opens, says.is_empty(), "{url}");
            assert_eq!(s.model.tab(key).unwrap().url, url);
        }
        let mut s = crate::state::tests::fresh();
        s.set_default_engine(WebEngine::WebKit);
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        poll(&mut s);
        s.load_in(key, "data:text/html,bank.test");
        poll(&mut s);
        assert!(s.tab_safety().is_some_and(|t| t.notice.is_some()) && !s.live[&key].loading, "in a tab that shows a page");
    }

    #[test]
    fn a_key_the_page_leaves_does_what_it_was_sent_with_in_the_tab_shown() {
        use engine::osr::Mods;
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        let mut page = tests_chromium_page();
        page.keys_sent.push((0x46, ctrl, KeyUse::Command(crate::keys::Command::Find)));
        s.pages.insert(key, page);
        osr_event(&mut s, key, OsrEvent::KeyLeft(0x46, Mods { shift: true, ..ctrl }));
        osr_event(&mut s, key, OsrEvent::KeyLeft(0x53, ctrl));
        assert!(s.asked.is_empty(), "another key");
        osr_event(&mut s, key, OsrEvent::KeyLeft(0x46, ctrl));
        assert!(matches!(&std::mem::take(&mut s.asked)[..], [(window, _)] if *window == s.focused));
        s.new_tab("https://b.test/");
        osr_event(&mut s, key, OsrEvent::KeyLeft(0x46, ctrl));
        assert!(s.asked.is_empty(), "a tab out of sight");
    }

    #[test]
    fn what_ended_a_load_does_not_stand_in_for_the_next_one() {
        use engine::Event as E;
        let bad = Url::parse("https://bad.test/").unwrap();
        for event in [
            E::CertificateError { url: bad.clone(), problem: engine::cert::Problem::Untrusted, chain: Vec::new() },
            E::HttpsRefused(bad.clone()),
            E::Blocked { url: bad.clone(), message: String::new(), category: Some(shield::Category::Malware) },
            E::Failed { url: Some(bad.clone()), code: -1004, message: "It failed.".into() },
        ] {
            let mut s = crate::state::tests::fresh();
            s.new_tab("https://bad.test/");
            let key = s.model.active.unwrap();
            let name = format!("{event:?}");
            s.engine.events.borrow_mut().push((key, Msg::Kit(event)));
            s.load_in(key, "https://good.test/");
            poll(&mut s);
            assert!(or_not_started(&s, key, !s.stands_in(key)), "{name}");
        }
    }

    #[test]
    fn an_address_that_needs_other_page_rules_opens_in_a_new_page() {
        use engine::Event as E;
        let (shown, typed) = (Url::parse("https://a.test/").unwrap(), Url::parse("https://b.test/").unwrap());
        for event in [E::ShieldLevelChanged(typed.clone()), E::RebuildForLink(typed.clone())] {
            let mut s = crate::state::tests::fresh();
            s.new_tab(shown.as_str());
            let key = s.model.active.unwrap();
            s.load_in(key, typed.as_str());
            let (old, report) = live_page(&mut s, key);
            let name = format!("{event:?}");
            report(event);
            // WebKit names the page still there once the load is called off.
            report(E::UrlChanged { url: shown.clone(), can_go_back: false, can_go_forward: false });
            poll(&mut s);
            assert!(!holds(&s, key, &old), "{name}");
            assert_eq!(s.core.disk.tab(key.id).unwrap().url, typed.as_str(), "{name}");
            assert!(s.history().is_empty(), "{name}: the page it left was not visited again");
        }
    }

    #[test]
    fn a_back_list_goes_only_to_the_next_page_of_the_same_tab_and_profile() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let profile = s.profile_of(key).unwrap();
        let (page, _) = live_page(&mut s, key);
        s.leave_page_for(key, &Url::parse("https://b.test/").unwrap());
        assert!(holds(&s, key, &page), "a page that keeps nothing back stays");
        s.set_apart(key, profile, Some(vec![7]));
        assert_eq!(s.take_apart(key), Some(Some(vec![7])));
        assert_eq!(s.take_apart(key), None, "once");
        s.set_apart(key, (!profile.0, profile.1), Some(vec![7]));
        assert_eq!(s.take_apart(key), None, "never in another profile");
        for ends in [State::drop_handovers as fn(&mut State, (bool, store::Id)), |s, _| s.drop_page(s.model.active.unwrap())] {
            s.set_apart(key, profile, Some(vec![7]));
            ends(&mut s, profile);
            assert_eq!(s.take_apart(key), None, "gone with the profile's data and with the page");
        }
    }

    #[test]
    fn a_page_loaded_again_keeps_its_name_in_the_history() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let finished = |title: &str| engine::Event::Finished {
            url: Url::parse("https://a.test/").unwrap(),
            title: title.into(),
            can_go_back: false,
            can_go_forward: false,
        };
        for title in ["A", ""] {
            kit_event(&mut s, key, finished(title));
        }
        let listed = |s: &State| s.history().iter().map(|h| (h.title.clone(), h.visits)).collect::<Vec<_>>();
        assert_eq!(listed(&s), [("A".to_owned(), 2)]);
        kit_event(&mut s, key, engine::Event::TitleChanged("New".into()));
        assert_eq!(listed(&s), [("New".to_owned(), 2)]);
    }

    #[test]
    fn a_load_that_failed_keeps_its_address_while_its_card_stands() {
        use engine::Event as E;
        let (shown, typed) = (Url::parse("https://a.test/").unwrap(), Url::parse("https://b.test/").unwrap());
        for event in [
            E::CertificateError { url: typed.clone(), problem: engine::cert::Problem::Untrusted, chain: Vec::new() },
            E::Failed { url: Some(typed.clone()), code: -1004, message: "It failed.".into() },
            E::Failed { url: Some(typed.clone()), code: -1, message: "It was kept from loading.".into() },
        ] {
            let mut s = crate::state::tests::fresh();
            s.new_tab(shown.as_str());
            let key = s.model.active.unwrap();
            s.load_in(key, typed.as_str());
            let name = format!("{event:?}");
            // WebKit names the page still there before it says why the load ended.
            kit_event(&mut s, key, E::UrlChanged { url: shown.clone(), can_go_back: false, can_go_forward: false });
            kit_event(&mut s, key, event);
            assert!(s.stands_in(key), "{name}");
            assert_eq!(s.model.tab(key).unwrap().url, typed.as_str(), "{name}");
            // The page behind the card goes on.
            live_page(&mut s, key);
            let moved = Url::parse("https://a.test/#on").unwrap();
            for event in [
                E::UrlChanged { url: moved.clone(), can_go_back: true, can_go_forward: false },
                E::Finished { url: moved, title: "A".into(), can_go_back: true, can_go_forward: false },
            ] {
                kit_event(&mut s, key, event);
                let t = s.core.disk.tab(key.id).unwrap();
                assert_eq!((t.url.as_str(), t.title.as_str()), (typed.as_str(), ""), "{name}");
                assert!(s.stands_in(key), "{name}");
            }
        }
    }

    #[test]
    fn a_load_that_was_ended_shows_no_error() {
        for code in [-999, 102] {
            let mut s = crate::state::tests::fresh();
            s.new_tab("https://a.test/");
            let key = s.model.active.unwrap();
            live_page(&mut s, key);
            let url = Url::parse("https://b.test/").ok();
            kit_event(&mut s, key, engine::Event::Failed { url, code, message: "It was cancelled.".into() });
            assert!(!s.stands_in(key) && s.live[&key].failed.is_none(), "{code}");
        }
    }

    #[test]
    fn a_tab_in_another_space_keeps_the_address_and_title_of_its_page() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.private_space();
        let url = Url::parse("https://b.test/").unwrap();
        kit_event(&mut s, key, engine::Event::Finished { url, title: "B".into(), can_go_back: false, can_go_forward: false });
        let t = s.core.disk.tab(key.id).unwrap();
        assert_eq!((t.url.as_str(), t.title.as_str()), ("https://b.test/", "B"));
        s.new_tab("https://private.test/");
        let shown = s.model.active.unwrap();
        assert_eq!(shown.id, key.id, "ids are counted per store");
        kit_event(&mut s, key, engine::Event::UrlChanged { url: Url::parse("https://b.test/c").unwrap(), can_go_back: true, can_go_forward: false });
        assert_eq!(s.core.disk.tab(key.id).unwrap().url, "https://b.test/c");
        assert_eq!(s.model.tab(shown).unwrap().url, "https://private.test/", "the other store's tab is another one");
    }

    #[test]
    fn an_answer_about_media_is_the_pages_that_was_asked() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.live.remove(&key);
        apply(&mut s, key, Msg::MediaUsed(true));
        assert!(!s.live.contains_key(&key), "the tab has no page");
    }

    #[test]
    fn an_answer_of_a_page_another_one_replaced_never_arrives() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let page = tests_page();
        let answer = page.answer(&s.engine, key, Msg::MediaUsed);
        s.pages.insert(key, page);
        s.engine.events.borrow_mut().clear();
        answer(true);
        assert_eq!(s.engine.events.borrow_mut().drain(..).count(), 1, "while it is there");
        s.pages.insert(key, tests_page());
        answer(true);
        assert!(s.engine.events.borrow().is_empty());
    }

    #[test]
    fn an_icon_is_asked_for_and_kept_only_for_the_https_page_shown() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let (_, profile) = s.model.profile().unwrap();
        let at = |u: &str| Url::parse(u).unwrap();
        let shown = |s: &State, page: &str| icon_host(s, key, Some(at(page)), &at("https://a.test/x"));
        // On the Mac a test has no WebKit to open a profile with, whose level is then unknown.
        if !s.engine.open_profile(&s.core, false, profile) {
            return assert_eq!(shown(&s, "https://a.test/y"), None, "at a level that is not known");
        }
        assert_eq!(shown(&s, "https://a.test/y").as_deref(), Some("a.test"));
        assert_eq!(shown(&s, "https://b.test/"), None, "an answer of the page before");
        assert_eq!(icon_host(&s, key, None, &at("https://a.test/")), None);
        assert_eq!(icon_host(&s, key, Some(at("http://a.test/")), &at("http://a.test/")), None, "over http");

        let excepted = engine::cert::Exception { host: "c.test".into(), port: 443, fingerprint: "00".into() };
        s.core.profiles.borrow()[&(false, profile)].data.cert_exceptions().set([excepted]);
        assert_eq!(icon_host(&s, key, Some(at("https://c.test/")), &at("https://c.test/")), None, "under a certificate exception");
        s.live_mut(key).failed = Some("It failed.".into());
        assert_eq!(shown(&s, "https://a.test/y"), None, "behind an error");
        s.live_mut(key).failed = None;
        assert!(shown(&s, "https://a.test/y").is_some());
        s.set_shield(shield::ShieldLevel::Lockdown);
        assert_eq!(shown(&s, "https://a.test/y"), None, "at Lockdown");
    }

    #[test]
    fn a_private_tabs_icon_stays_out_of_the_store_on_disk() {
        let mut s = crate::state::tests::fresh();
        let (_, profile) = s.model.profile().unwrap();
        s.private_space();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let png = engine::favicon::png_from_premultiplied(1, 1, vec![0, 0, 0, 255]).unwrap();
        s.set_icon(key, "a.test", &png);
        let private = s.profile_of(key).unwrap();
        assert!(private.0 && s.icons.contains_key(&(private, "a.test".into())));
        for id in [profile, private.1] {
            assert!(s.core.disk.favicons(id).unwrap().is_empty());
        }
    }

    #[test]
    fn a_page_goes_on_past_its_left_and_top_edges() {
        let image: Vec<u8> = (0..6).flat_map(|i| [i, i, i, 255]).collect();
        let part = |x, y| beyond(&image, (3, 2), x, y).chunks(4).map(|p| p[0]).collect::<Vec<_>>();
        assert_eq!(part(-2..0, -1..2), [1, 0, 1, 0, 4, 3]);
        assert_eq!(part(0..3, -2..0), [0, 1, 2, 0, 1, 2]);
        assert_eq!(part(-5..0, 0..1), [2, 2, 2, 1, 0], "past the far edge it repeats that edge");
        assert!(part(0..0, -1..2).is_empty());
    }

    #[test]
    fn the_strip_around_the_sidebar_has_the_colours_of_the_pages_edge() {
        let (w, h, left) = (40, 200, 47);
        let image: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [if y < 100 { 10 } else { 20 }, if x < 20 { 0 } else { 90 }, 0, 255])).collect();
        let around = |sheet| {
            let echo = beside(&image, (w, h), (left, 0), sheet, 1.0);
            assert_eq!(echo.size(), (left as u32, h as u32));
            move |x: usize, y: usize| <[u8; 2]>::try_from(&echo.rgba()[(y * left as usize + x) * 4..][..2]).unwrap()
        };
        let docked = around(Some(40.0));
        for (x, y) in [(0, 50), (20, 2), (7, 7)] {
            assert_eq!(docked(x, y), [10, 0], "{x} {y}");
        }
        assert_eq!([docked(0, 150), docked(20, 198), docked(7, 192)], [[20, 0]; 3]);
        assert_eq!([docked(12, 50), docked(40, 50)], [[10, 90], [10, 0]], "under the sidebar the page goes on as its mirror image");
        assert_eq!(around(None)(0, 50), [10, 90], "without a docked sidebar everywhere");
    }

    #[test]
    fn a_row_loses_its_dithering_and_keeps_its_edges() {
        let row = |values: &[u8]| values.iter().flat_map(|v| [*v, *v, *v, 255]).collect::<Vec<_>>();
        let dithered: Vec<u8> = (0..32).map(|i| 36 + u8::from(i % 4 == 0)).chain([200; 16]).collect();
        let plain: Vec<u8> = [36; 32].into_iter().chain([200; 16]).collect();
        assert_eq!(undithered(&row(&dithered))[16..], row(&plain)[16..]);
        assert!(undithered(&[]).is_empty());
    }

    #[test]
    fn a_new_page_never_shows_the_title_of_the_one_before() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        osr_event(&mut s, key, OsrEvent::Title("A".into()));
        s.live_mut(key).loading = true;
        osr_event(&mut s, key, OsrEvent::Address("https://b.test/".into()));
        assert_eq!(s.model.tab(key).map(|t| (t.url.as_str(), t.title.as_str())), Some(("https://b.test/", "")));
        osr_event(&mut s, key, OsrEvent::Loading { loading: false, back: true, forward: false });
        assert!(s.history().iter().any(|h| h.url == "https://b.test/" && h.title != "A"));
        osr_event(&mut s, key, OsrEvent::Title("B".into()));
        assert!(s.history().iter().any(|h| h.url == "https://b.test/" && h.title == "B"));
        let page = |s: &State| s.model.tab(key).map(|t| t.title.clone());
        kit_event(
            &mut s,
            key,
            engine::Event::Committed {
                url: Url::parse("https://c.test/").unwrap(),
                title: String::new(),
                can_go_back: true,
                can_go_forward: false,
                error_page: false,
            },
        );
        assert_eq!(page(&s).as_deref(), Some(""));
    }

    #[test]
    fn a_page_that_goes_leaves_no_full_screen_or_menu_behind() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, tests_page());
        (s.page_fullscreen, s.page_menu) = (Some(key), Some((key, Default::default())));
        s.drop_page(TabKey { private: false, id: 0 });
        assert!(s.page_fullscreen.is_some() && s.page_menu.is_some(), "another tab's page");
        s.drop_page(key);
        assert!(s.page_fullscreen.is_none() && s.page_menu.is_none());
    }

    #[test]
    fn a_window_in_full_screen_stays_there_when_a_page_ends_its_own() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let page = s.model.active;
        for (before, start, end) in [(false, Some(true), Some(false)), (true, None, None)] {
            (s.full_screen, s.page_fullscreen) = (before, page);
            assert_eq!(s.follow_page_fullscreen(), start);
            s.full_screen = true;
            assert_eq!(s.follow_page_fullscreen(), None, "nothing more to ask of the window");
            s.page_fullscreen = None;
            assert_eq!(s.follow_page_fullscreen(), end);
            assert_eq!(s.follow_page_fullscreen(), None);
        }
    }

    #[test]
    fn what_a_page_said_before_the_user_went_on_does_not_speak_for_the_next() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, tests_page());
        s.live_mut(key).loading = true;
        let ended = OsrEvent::Loading { loading: false, back: true, forward: false };
        s.engine.events.borrow_mut().push((key, Msg::Osr(Box::new(ended))));
        s.navigate("https://b.test/");
        poll(&mut s);
        assert!(or_not_started(&s, key, s.live[&key].loading), "the new load is not over");
        let visits = |url: &str| s.history().iter().filter(|h| h.url == url).count();
        assert_eq!((visits("https://a.test/"), visits("https://b.test/")), (1, 0));
    }

    #[test]
    fn a_page_that_stayed_does_not_speak_for_where_the_user_goes_next() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/file.zip");
        let key = s.model.active.unwrap();
        s.pages.insert(key, tests_page());
        s.live_mut(key).loading = true;
        let shown = OsrEvent::Shown(Url::parse("https://a.test/").unwrap());
        for e in [shown, OsrEvent::Stayed { back: true, forward: false }] {
            s.engine.events.borrow_mut().push((key, Msg::Osr(Box::new(e))));
        }
        s.navigate("https://b.test/");
        poll(&mut s);
        assert!(or_not_started(&s, key, s.live[&key].loading), "the new load is not over");
        assert_eq!(s.model.tab(key).unwrap().url, "https://b.test/");
    }

    #[test]
    fn a_page_out_of_sight_changes_nothing_in_the_window() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://hidden.test/");
        let hidden = s.model.active.unwrap();
        s.new_tab("https://shown.test/");
        let shown = s.model.active.unwrap();
        for e in [OsrEvent::Found(3, 1), OsrEvent::Menu(Default::default()), OsrEvent::Fullscreen(true)] {
            osr_event(&mut s, hidden, e);
        }
        assert!(s.find_count.is_none() && s.page_menu.is_none() && s.page_fullscreen.is_none());
        osr_event(&mut s, shown, OsrEvent::Found(3, 1));
        assert_eq!(s.find_count, Some((3, Some(1))));
        s.page_fullscreen = Some(shown);
        osr_event(&mut s, hidden, OsrEvent::Fullscreen(false));
        assert_eq!(s.page_fullscreen, Some(shown), "only its own page ends it");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_webkit_makes_a_pop_up_for_goes_where_its_rule_says() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let to = s.core.disk.create_space(s.model.profile().unwrap().1, "B", "").unwrap();
        s.core.disk.set_space_rule("b.test", to.id).unwrap();
        let core = s.core.clone();
        s.model.reload_spaces(&core);
        let (ruled, other) = (Url::parse("https://b.test/").unwrap(), Url::parse("https://c.test/").unwrap());
        assert!(routed_link(&s, key, Some(&ruled), false).is_none(), "a script's window");
        assert!(routed_link(&s, key, Some(&other), true).is_none() && routed_link(&s, key, None, true).is_none());
        let link = routed_link(&s, key, Some(&ruled), true).unwrap();
        kit_event(&mut s, key, link);
        let opened = s.model.active.unwrap();
        assert_eq!((s.model.spaces[s.model.space_ix].space.id, s.model.tab(opened).unwrap().url.as_str()), (to.id, "https://b.test/"));
        assert!(matches!(opened_by(&s, opened), By::Page(_)), "still its page's link");
        assert!(routed_link(&s, opened, Some(&ruled), true).is_none(), "already there");
        s.open_burner();
        s.new_tab("https://a.test/");
        assert!(routed_link(&s, s.model.active.unwrap(), Some(&ruled), true).is_none(), "the burner opens none");
    }

    /// A tab in front whose page is the one its address names.
    fn blank(s: &mut State, chromium: bool) -> TabKey {
        let opened = browser_core::tabs::Opened::Typed;
        let key = s.model.open_tab(&s.core, "", None, opened, browser_core::layout::TabPlacement::Top).unwrap();
        s.model.reload_space(&s.core);
        s.pages.insert(key, if chromium { tests_chromium_page() } else { tests_page() });
        s.select_key(key);
        key
    }

    #[test]
    fn a_page_fills_the_screen_only_as_the_active_tabs_with_nothing_waiting() {
        for chromium in [false, true] {
            let mut s = crate::state::tests::fresh();
            let (behind, key) = (blank(&mut s, chromium), blank(&mut s, chromium));
            let tell = |s: &mut State, key, on| {
                if chromium {
                    osr_event(s, key, OsrEvent::Fullscreen(on));
                } else {
                    kit_event(s, key, engine::Event::FullScreen(on));
                }
            };
            let long_ago = std::time::Instant::now() - browser_core::prompts::BYPASS_DELAY;
            let (starts, ends) = (chromium.then_some(true), chromium.then_some(false));

            tell(&mut s, behind, true);
            assert_eq!(s.page_fullscreen, None, "another tab's page");
            assert!(!s.waits(long_ago));
            tell(&mut s, key, true);
            assert_eq!((s.page_fullscreen, s.follow_page_fullscreen()), (Some(key), starts), "chromium: {chromium}");
            assert_eq!(crate::views::alone(&s), chromium, "WebKit has a window of its own for it");
            tell(&mut s, key, false);
            assert_eq!((s.page_fullscreen, s.follow_page_fullscreen()), (None, ends));
            assert!(s.waits(long_ago), "what comes back into sight takes no click at once");

            tell(&mut s, key, true);
            s.follow_page_fullscreen();
            s.notify(key, "Something to read", None);
            assert_eq!((s.follow_page_fullscreen(), s.page_fullscreen), (ends, None));
            tell(&mut s, key, true);
            assert_eq!(s.page_fullscreen, None, "not while it waits");
            s.dismiss_notice();
            tell(&mut s, key, true);
            s.follow_page_fullscreen();
            s.select_key(behind);
            assert_eq!((s.follow_page_fullscreen(), s.page_fullscreen), (ends, None), "the user went to another tab");
        }
    }

    #[test]
    fn a_page_drawn_here_keeps_the_keyboard_as_its_full_screen_starts_and_ends() {
        for chromium in [false, true] {
            let mut s = crate::state::tests::fresh();
            let key = blank(&mut s, chromium);
            for on in [true, false] {
                s.leave_page_keys();
                assert!(!s.page_takes_keys());
                s.page_full_screen(key, on);
                assert_eq!((s.page_fullscreen.is_some(), s.page_takes_keys()), (on, chromium), "{on}");
            }
            s.page_full_screen(key, true);
            s.follow_page_fullscreen();
            s.leave_page_keys();
            s.notify(key, "Something to answer", None);
            s.follow_page_fullscreen();
            s.page_full_screen(key, false);
            assert!(s.page_fullscreen.is_none() && !s.page_takes_keys(), "what ended it keeps the keyboard");
        }
    }

    #[test]
    fn what_only_tells_waits_until_the_page_leaves_full_screen_and_a_warning_ends_it() {
        use engine::Event::{Blocked, DownloadFailed, PopupBlocked};
        let url = |u: &str| Url::parse(u).unwrap();
        let blocked = |message: &str, category| Blocked { url: url("http://192.168.1.1/"), message: message.into(), category };
        for chromium in [false, true] {
            let mut s = crate::state::tests::fresh();
            let key = blank(&mut s, chromium);
            let shows = |s: &State| !crate::safety::layers(s).is_empty();
            for passive in [PopupBlocked(None), PopupBlocked(Some(url("https://ads.test/"))), blocked("Blocked.", Some(shield::Category::Ads))] {
                s.page_full_screen(key, true);
                s.follow_page_fullscreen();
                s.safety_event(key, passive);
                s.follow_page_fullscreen();
                assert_eq!(s.page_fullscreen, Some(key), "chromium: {chromium}");
                assert!(!chromium || !shows(&s), "it is not drawn over the video");
                s.page_full_screen(key, false);
                s.follow_page_fullscreen();
                assert!(shows(&s), "it is shown once the page left full screen");
                s.page_full_screen(key, true);
                assert_eq!(s.page_fullscreen, Some(key), "it does not keep the page from full screen either");
            }
            let profile = s.profile_of(key).unwrap();
            s.download_event(profile, chromium, DownloadFailed { id: None, message: "Refused.".into() });
            s.follow_page_fullscreen();
            assert!(s.page_fullscreen == Some(key) && s.toast.is_some(), "a refused download says so afterwards");
            s.safety_event(key, blocked(engine::nav_policy::LOCAL_NETWORK_BLOCKED, None));
            s.follow_page_fullscreen();
            assert!(s.page_fullscreen.is_none() && shows(&s), "a warning ends it");
        }
    }

    #[test]
    fn a_messages_time_stands_still_while_a_page_hides_it() {
        for chromium in [false, true] {
            let mut s = crate::state::tests::fresh();
            let key = blank(&mut s, chromium);
            s.page_full_screen(key, true);
            s.show_toast("Copied");
            for _ in 0..2 {
                assert!(s.expire_toast().is_none(), "nobody can see it");
            }
            s.page_full_screen(key, false);
            assert!(s.expire_toast().is_some_and(|left| !left.is_zero()));
        }
    }

    #[test]
    fn an_address_the_page_gives_itself_is_no_load() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.live_mut(key).loading = true;
        osr_event(&mut s, key, OsrEvent::Address("https://a.test/".into()));
        osr_event(&mut s, key, OsrEvent::Loading { loading: false, back: false, forward: false });
        for url in ["https://a.test/#x", "https://a.test/pushed", "https://a.test/pushed#y"] {
            osr_event(&mut s, key, OsrEvent::Loading { loading: true, back: false, forward: false });
            let url = Url::parse(url).unwrap();
            kit_event(&mut s, key, engine::Event::UrlChanged { url, can_go_back: true, can_go_forward: false });
            osr_event(&mut s, key, OsrEvent::Stayed { back: true, forward: false });
        }
        osr_event(&mut s, key, OsrEvent::Shown(Url::parse("https://a.test/pushed#y").unwrap()));
        let live = &s.live[&key];
        assert!(!live.loading && live.back && !live.forward);
        assert_eq!(s.model.tab(key).unwrap().url, "https://a.test/pushed#y");
        let mut visits: Vec<String> = s.history().iter().map(|h| h.url.clone()).collect();
        visits.sort();
        assert_eq!(visits, ["https://a.test/", "https://a.test/pushed"]);
    }

    #[test]
    fn a_load_that_leaves_the_page_gives_its_tab_the_address_back() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/file.zip");
        let key = s.model.active.unwrap();
        osr_event(&mut s, key, OsrEvent::Loading { loading: true, back: false, forward: false });
        osr_event(&mut s, key, OsrEvent::Shown(Url::parse("https://a.test/").unwrap()));
        osr_event(&mut s, key, OsrEvent::Stayed { back: false, forward: false });
        assert_eq!(s.model.tab(key).unwrap().url, "https://a.test/");
        assert!(!s.live[&key].loading && s.history().is_empty());
    }

    #[test]
    fn a_page_takes_input_only_in_place_and_under_its_own_address() {
        let at = |u: &str| Url::parse(u).unwrap();
        assert!(browser_core::page_history::same_site(&at("https://a.test/x"), &at("https://a.test:443/y")));
        for other in ["http://a.test/x", "https://b.a.test/x", "https://a.test:8443/x", "about:blank"] {
            assert!(!browser_core::page_history::same_site(&at("https://a.test/x"), &at(other)), "{other}");
        }
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        assert!(!s.page_usable(key), "nothing is shown yet");
        s.live_mut(key).failed = Some("It failed.".into());
        assert!(s.stands_in(key) && !back_to_shown(&mut s, key));
    }

    /// A state with a second profile, shown; the two profiles' ids.
    fn two_profiles() -> (State, Id, Id) {
        let mut s = crate::state::tests::fresh();
        let first = s.model.profile().unwrap().1;
        crate::state::tests::new_profile(&mut s, "Work");
        let second = s.model.profile().unwrap().1;
        (s, first, second)
    }

    #[test]
    fn the_page_a_tab_leaves_is_covered_after_a_moment_and_a_card_stands_in_at_once() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        s.pages.insert(key, tests_page());
        assert!(!s.page_usable(key) && s.page_covered(key), "nothing is shown yet");
        assert!(!back_to_shown(&mut s, key), "there is no page to go back to");
        s.live_mut(key).failed = Some("It failed.".into());
        assert!(s.stands_in(key) && !s.page_usable(key));
    }

    #[test]
    fn each_profile_has_a_seat_of_its_own_and_default_stays_with_the_first() {
        let (s, first, second) = two_profiles();
        let (a, b) = (stored_seat(&s.core, first).unwrap(), stored_seat(&s.core, second).unwrap());
        assert_eq!(a.profile(), if cfg!(target_os = "macos") { String::new() } else { s.core.disk.profile(first).unwrap().data_store_uuid });
        assert_eq!(b.profile(), s.core.disk.profile(second).unwrap().data_store_uuid);
        let data = chromium_data(&s.core, first).unwrap();
        browser_core::profiles::delete(&s.core.disk, first).unwrap();
        forget_chromium(&s.core, &data);
        assert_eq!(stored_seat(&s.core, second), Some(b), "the next first profile never gets the deleted one's cookies");
    }

    #[test]
    fn a_shared_store_keeps_each_profiles_shield_and_outlives_one_of_them() {
        let (s, first, second) = two_profiles();
        let store = s.core.disk.profile(first).unwrap().data_store_uuid;
        s.core.disk.set_setting(&browser_core::shared_key(second), &store).unwrap();
        assert_ne!(stored_seat(&s.core, first), stored_seat(&s.core, second));
        let data = chromium_data(&s.core, second).unwrap();
        assert!(data.shared && data.default == cfg!(target_os = "macos"));
        forget_chromium(&s.core, &data);
        assert_eq!(default_store(&s.core), if cfg!(target_os = "macos") { &store } else { "" }, "the first profile still uses it");
    }

    #[test]
    fn a_lockdown_site_and_an_agents_page_are_held_from_their_first_load() {
        let mut s = crate::state::tests::fresh();
        s.new_tab("https://a.test/");
        let key = s.model.active.unwrap();
        let profile = s.profile_of(key).unwrap();
        s.core.profiles.borrow_mut().clear();
        let plain = rules(&s, key, profile, "https://a.test/");
        assert!(plain.lockdown, "the level of a profile that is not open is unknown");
        assert!(!plain.refuse_passkeys && !plain.file && plain.agent_gate.is_none());
        // On the Mac a test has no WebKit to open a profile with.
        if s.engine.open_profile(&s.core, profile.0, profile.1) {
            assert!(!rules(&s, key, profile, "https://a.test/").lockdown);
            s.site_shield(Some(shield::ShieldLevel::Lockdown));
            assert!(rules(&s, key, profile, "https://a.test/").lockdown && !rules(&s, key, profile, "https://b.test/").lockdown);
        }
        s.model.agent_profile = Some(profile.1);
        let held = rules(&s, key, profile, "https://b.test/");
        let gate = held.agent_gate.unwrap();
        assert!(held.refuse_passkeys && !gate(&Url::parse("https://b.test/").unwrap()), "without a session nothing passes");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn private_profiles_and_lockdown_keep_their_store_in_memory() {
        let mut s = crate::state::tests::fresh();
        let profile = s.model.profile().unwrap();
        s.engine.open_profile(&s.core, false, profile.1);
        let stored = s.core.disk.profile(profile.1).unwrap().data_store_uuid;
        assert_eq!(seat(&s.core, profile).unwrap().profile(), stored);
        s.set_shield(shield::ShieldLevel::Lockdown);
        assert!(seat(&s.core, profile).unwrap().profile().starts_with("e:"));
        s.set_shield(shield::ShieldLevel::Strict);
        let renewed = s.core.disk.profile(profile.1).unwrap().data_store_uuid;
        assert_ne!(renewed, stored, "Chromium does not open a wiped store again");
        assert_eq!(seat(&s.core, profile).unwrap().profile(), renewed);
        s.private_space();
        let private = s.model.profile().unwrap();
        s.engine.open_profile(&s.core, true, private.1);
        assert!(private.0 && seat(&s.core, private).unwrap().profile().starts_with("e:"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn deleting_a_shared_store_moves_every_profile_that_used_it() {
        let (mut s, first, second) = two_profiles();
        let store = s.core.disk.profile(first).unwrap().data_store_uuid;
        s.core.disk.set_setting(&browser_core::shared_key(second), &store).unwrap();
        s.engine.open_profile(&s.core, false, first);
        s.delete_profile_data();
        let used = |id| stores(&s.core, id).unwrap().1;
        assert_eq!(used(first), used(second), "they still share");
        assert_ne!(used(first), store);
        assert!(!s.core.profiles.borrow().contains_key(&(false, first)), "its pages start on the new store");
    }
}
