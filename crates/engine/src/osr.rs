// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Chromium for the Rune desktop shell (`desktop/`); the GPUI app keeps `chromium`. Pages are
//! shown in one of two ways, chosen once per launch (`Mode`):
//!
//! - `Mode::Native`: each page is Chromium's own view, a child of an `NSView` the shell places in
//!   its layout. Input, IME, drag and drop and `<select>` pop-ups are Chromium's. CEF makes such
//!   a view Alloy style on macOS; Chrome style needs a parent window (Windows) or a window of its
//!   own.
//! - `Mode::Offscreen`: each page paints into a buffer the shell draws in its own frame, and input
//!   reaches the page through the calls here. Chrome style cannot draw offscreen, so these pages
//!   are Alloy style.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use cef::*;
use url::Url;

use crate::chromium::{downloads, filter, location, view};
use crate::nav_policy::{self, Decision, GateAction, Source};
use crate::page::{POPUP_BURST, PROMPT_BURST, bounded, serialized_origin, within_burst};
use crate::{Event, Prompt, PromptKind, Protection};

mod dev;
mod ext;
mod page;
mod seats;
mod tools;
pub use crate::chromium::location::forget_locations;
pub use dev::close_key_inspector;
pub use ext::Extended;
pub use page::SwipePhase;
pub use seats::{
    Readiness, Seat, clear_cert_decisions, cookies, delete_cookie, forget, has_shield, import_cookies, readiness, set_cookie, set_extension_rules, set_shield,
    take_blocked,
};

/// What a page reports to the shell.
#[derive(Debug)]
pub enum OsrEvent {
    Title(String),
    Address(String),
    Loading {
        loading: bool,
        back: bool,
        forward: bool,
    },
    /// What every engine reports alike: prompts, blocked and failed loads, links for new tabs,
    /// downloads.
    Engine(Event),
    /// The site's icon as PNG bytes.
    Favicon(Vec<u8>),
    Cursor(Cursor),
    /// The link under the pointer, `None` when it leaves.
    Status(Option<String>),
    /// Matches of a find and the one selected, counted from 1.
    Found(usize, usize),
    /// The page asked for its menu (right click); Chromium's own stays closed.
    Menu(Box<Menu>),
    /// The page entered (`true`) or left full screen, as for a video.
    Fullscreen(bool),
    /// The fingers scroll over a native page, by points right and down.
    Swipe(SwipePhase, f32, f32),
}

/// Where the page's menu opened and what is under the pointer.
#[derive(Debug, Clone, Default)]
pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub link: Option<String>,
    pub image: Option<String>,
    pub selection: String,
    pub editable: bool,
    /// The same place as extensions are told it.
    pub context: crate::tarn_ext::MenuContext,
}

/// The pointer shape the page asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Pointer,
    Hand,
    Text,
    Wait,
    Progress,
    Crosshair,
    Move,
    NotAllowed,
    ResizeColumn,
    ResizeRow,
    Grab,
    Grabbing,
    Help,
}

impl Cursor {
    fn from_cef(t: CursorType) -> Cursor {
        match t {
            CursorType::HAND => Cursor::Hand,
            CursorType::IBEAM | CursorType::VERTICALTEXT => Cursor::Text,
            CursorType::WAIT => Cursor::Wait,
            CursorType::PROGRESS => Cursor::Progress,
            CursorType::CROSS | CursorType::CELL => Cursor::Crosshair,
            CursorType::MOVE => Cursor::Move,
            CursorType::NOTALLOWED | CursorType::NODROP => Cursor::NotAllowed,
            CursorType::EASTRESIZE | CursorType::WESTRESIZE | CursorType::EASTWESTRESIZE | CursorType::COLUMNRESIZE => Cursor::ResizeColumn,
            CursorType::NORTHRESIZE | CursorType::SOUTHRESIZE | CursorType::NORTHSOUTHRESIZE | CursorType::ROWRESIZE => Cursor::ResizeRow,
            CursorType::GRAB => Cursor::Grab,
            CursorType::GRABBING => Cursor::Grabbing,
            CursorType::HELP => Cursor::Help,
            _ => Cursor::Pointer,
        }
    }
}

/// A frame: RGBA pixels at the device scale, `width` × `height`.
pub struct PageFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

thread_local! {
    static WAKE: RefCell<Option<Wake>> = const { RefCell::new(None) };
    /// Every page's browser until it closes, so quit can close and wait for them.
    static LIVE: RefCell<HashMap<u64, Browser>> = RefCell::default();
    /// Pages' native views to take out of the window as Chromium shuts down.
    #[cfg(target_os = "macos")]
    static DETACHED: RefCell<Vec<objc2::rc::Retained<objc2_app_kit::NSView>>> = RefCell::default();
    static CLOSING: Cell<bool> = const { Cell::new(false) };
}

static STARTED: AtomicBool = AtomicBool::new(false);
static NATIVE: AtomicBool = AtomicBool::new(false);

/// How pages are shown; see the module's documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Native,
    Offscreen,
}

/// The mode Chromium started in.
pub fn mode() -> Mode {
    if NATIVE.load(Ordering::Relaxed) { Mode::Native } else { Mode::Offscreen }
}

/// In a Chromium helper process (`--type=` on the command line) runs it and returns its exit
/// code; `None` in the browser process. Call first thing in `main`.
pub fn subprocess() -> Option<i32> {
    if !std::env::args().any(|a| a.starts_with("--type=")) {
        return None;
    }
    let args = args::Args::new();
    let exe = std::env::current_exe().ok()?;
    let loader = library_loader::LibraryLoader::new(&exe, true);
    if !loader.load() {
        return Some(1);
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    drop(loader);
    Some(code)
}

wrap_browser_process_handler! {
    struct Pump;

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            schedule(delay_ms);
        }
    }
}

wrap_app! {
    struct OsrApp {
        root: String,
    }

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(line) = command_line else { return };
            if process_type.is_some_and(|p| !p.to_string().is_empty()) {
                return;
            }
            crate::chromium::runtime::quiet_command_line(line, &self.root);
            // An unsigned debug build is a new program to the Keychain after every build, so each
            // launch would wait on a Keychain prompt before any cookie loads; it keeps its cookie
            // key in memory instead. Release builds keep it in the Keychain as Tarn does.
            if cfg!(debug_assertions) {
                line.append_switch(Some(&CefString::from("use-mock-keychain")));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Pump::new())
        }
    }
}

/// Asks for `pump` after `delay_ms` through the shell's waker.
fn schedule(delay_ms: i64) {
    let Some(wake) = WAKE.with_borrow(Clone::clone) else { return };
    let delay = std::time::Duration::from_millis(delay_ms.clamp(0, 1000) as u64);
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        wake();
    });
}

/// Starts Chromium in this (bundled) app with its data under `root`, each store in a folder of its
/// own (`Seat`), showing pages as `mode`
/// says; `wake` asks the shell for a frame, in which it calls `pump`. False when the framework
/// is missing or start failed.
pub fn start(root: &std::path::Path, mode: Mode, wake: Wake) -> bool {
    if STARTED.load(Ordering::Relaxed) {
        return true;
    }
    // Chromium compares a store's folder with the canonical root.
    let Ok(root) = std::fs::create_dir_all(root).and_then(|()| root.canonicalize()) else { return false };
    seats::prepare(&root);
    let Ok(exe) = std::env::current_exe() else { return false };
    // The loader panics on a path that is not there, as for a build outside its bundle.
    if !exe.parent().is_some_and(|d| d.join("../Frameworks/Chromium Embedded Framework.framework").exists()) {
        return false;
    }
    // The loader must outlive Chromium; it unloads the framework when dropped.
    let loader = Box::leak(Box::new(library_loader::LibraryLoader::new(&exe, false)));
    if !loader.load() {
        return false;
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    WAKE.with_borrow_mut(|w| *w = Some(wake));
    if !crate::chromium::runtime::lock_profile(&root.join("Default")) {
        return false;
    }
    // Chromium's own views need the application object to say when it is inside `sendEvent:`.
    if mode == Mode::Native && !crate::chromium::runtime::adopt_app_protocols() {
        return false;
    }
    let args = args::Args::new();
    let settings = Settings {
        no_sandbox: 1,
        command_line_args_disabled: 1,
        windowless_rendering_enabled: i32::from(mode == Mode::Offscreen),
        external_message_pump: 1,
        root_cache_path: CefString::from(root.to_string_lossy().as_ref()),
        cache_path: CefString::from(root.join("Default").to_string_lossy().as_ref()),
        keychain_service_name: CefString::from("Tarn Safe Storage"),
        keychain_account_name: CefString::from("Tarn"),
        persist_session_cookies: 0,
        log_severity: LogSeverity::ERROR,
        ..Default::default()
    };
    let mut app = OsrApp::new(root.to_string_lossy().into_owned());
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1;
    if ok {
        seats::filter_default_workers();
    }
    STARTED.store(ok, Ordering::Relaxed);
    NATIVE.store(ok && mode == Mode::Native, Ordering::Relaxed);
    ok
}

/// Lets Chromium do its pending work; the shell calls it when woken.
pub fn pump() {
    if STARTED.load(Ordering::Relaxed) {
        do_message_loop_work();
        seats::run_waiting();
    }
}

/// Pumps until `done`, for at most two seconds.
fn settle(done: impl Fn() -> bool) {
    let until = Instant::now() + std::time::Duration::from_secs(2);
    while !done() && Instant::now() < until {
        do_message_loop_work();
        // A page ends once its view is freed, which waits for the pool the run loop would drain.
        #[cfg(target_os = "macos")]
        objc2::rc::autoreleasepool(|_| {
            for view in DETACHED.with_borrow_mut(std::mem::take) {
                view.removeFromSuperview();
            }
        });
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// For quit, once the shell is done with its pages: cancels Chromium's downloads, which cannot go
/// on after a relaunch, writes every store's cookies, closes every page and DevTools window and
/// shuts Chromium down, then deletes the folders of stores wiped in this run; what is left of them
/// goes before the next start. Does nothing unless Chromium started.
pub fn shutdown() {
    if !STARTED.load(Ordering::Relaxed) {
        return;
    }
    downloads::quit_all();
    let left = seats::flush_cookies();
    settle(|| left.get() == 0);
    CLOSING.set(true);
    let open: Vec<Browser> = LIVE.with_borrow(|l| l.values().cloned().chain(dev::inspectors()).collect());
    open.iter().filter_map(Browser::host).for_each(|h| h.close_browser(1));
    drop(open);
    settle(|| LIVE.with_borrow(HashMap::is_empty) && dev::inspectors().is_empty());
    LIVE.with_borrow_mut(HashMap::clear);
    PAGES.with_borrow_mut(|p| p.drain().for_each(|(_, page)| drop(page.browser.take())));
    seats::close();
    STARTED.store(false, Ordering::Relaxed);
    cef::shutdown();
    seats::sweep_at_quit();
}

/// The page's size in points and the device scale, read by Chromium when it lays out.
struct Shape {
    width: Cell<i32>,
    height: Cell<i32>,
    scale: Cell<f32>,
}

/// The page's last full frame and the open `<select>` pop-up, composed into what the shell gets.
#[derive(Default)]
struct Layers {
    view: Option<PageFrame>,
    popup: Option<(Rect, PageFrame)>,
    popup_rect: Option<Rect>,
}

impl Layers {
    /// The view with the pop-up drawn over it at `scale`.
    fn composed(&self, scale: f32) -> Option<PageFrame> {
        let view = self.view.as_ref()?;
        let mut out = PageFrame { width: view.width, height: view.height, rgba: view.rgba.clone() };
        if let Some((rect, popup)) = &self.popup {
            let (x0, y0) = ((rect.x as f32 * scale).round() as i64, (rect.y as f32 * scale).round() as i64);
            for row in 0..popup.height as i64 {
                let y = y0 + row;
                if y < 0 || y >= out.height as i64 {
                    continue;
                }
                let x_start = x0.max(0);
                let x_end = (x0 + popup.width as i64).min(out.width as i64);
                if x_end <= x_start {
                    continue;
                }
                let src = ((row * popup.width as i64 + (x_start - x0)) * 4) as usize;
                let dst = ((y * out.width as i64 + x_start) * 4) as usize;
                let n = ((x_end - x_start) * 4) as usize;
                out.rgba[dst..dst + n].copy_from_slice(&popup.rgba[src..src + n]);
            }
        }
        Some(out)
    }
}

fn to_rgba(buffer: *const u8, width: i32, height: i32) -> Option<PageFrame> {
    if buffer.is_null() || width <= 0 || height <= 0 {
        return None;
    }
    let len = width as usize * height as usize * 4;
    // SAFETY: CEF hands a BGRA buffer of `width` × `height` pixels, valid for this call.
    let bgra = unsafe { std::slice::from_raw_parts(buffer, len) };
    let mut rgba = Vec::with_capacity(len);
    for px in bgra.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    Some(PageFrame { width: width as u32, height: height as u32, rgba })
}

wrap_render_handler! {
    struct Painter {
        shape: Rc<Shape>,
        frame: Rc<RefCell<Option<PageFrame>>>,
        layers: Rc<RefCell<Layers>>,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = Rect { x: 0, y: 0, width: self.shape.width.get().max(1), height: self.shape.height.get().max(1) };
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> i32 {
            let Some(info) = info else { return 0 };
            info.device_scale_factor = self.shape.scale.get();
            1
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: i32) {
            let mut layers = self.layers.borrow_mut();
            if show == 0 {
                layers.popup = None;
                layers.popup_rect = None;
                let composed = layers.composed(self.shape.scale.get());
                drop(layers);
                self.publish(composed);
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            self.layers.borrow_mut().popup_rect = rect.cloned();
        }

        fn on_paint(&self, _browser: Option<&mut Browser>, kind: PaintElementType, _dirty: Option<&[Rect]>, buffer: *const u8, width: i32, height: i32) {
            let Some(frame) = to_rgba(buffer, width, height) else { return };
            let mut layers = self.layers.borrow_mut();
            if kind == PaintElementType::VIEW {
                layers.view = Some(frame);
            } else if kind == PaintElementType::POPUP {
                let Some(rect) = layers.popup_rect.clone() else { return };
                layers.popup = Some((rect, frame));
            } else {
                return;
            }
            let composed = layers.composed(self.shape.scale.get());
            drop(layers);
            self.publish(composed);
        }
    }
}

impl Painter {
    fn publish(&self, frame: Option<PageFrame>) {
        let Some(frame) = frame else { return };
        *self.frame.borrow_mut() = Some(frame);
        if let Some(wake) = WAKE.with_borrow(Clone::clone) {
            wake();
        }
    }
}

/// Who asked for a page's first load: the user, or a page through a link opened in a new tab, which
/// is judged as that page's (S10).
pub enum By {
    User,
    Page(Option<Url>),
}

/// What one page's handlers share. They carry only the page's id: CEF asks for some of them on its
/// IO thread, where an `Rc` must not be touched; the state is looked up on the UI thread.
struct PageState {
    seat: Seat,
    sink: Rc<dyn Fn(OsrEvent)>,
    /// The profile's, since a download outlives its page.
    downloads: Rc<dyn Fn(Event)>,
    browser: RefCell<Option<Browser>>,
    fullscreen: Cell<bool>,
    /// The load the shell just asked for, and whether it is a page's link.
    shell_load: RefCell<Option<Url>>,
    link_load: Cell<bool>,
    /// The page whose link opened this one, judged as the page left until this one shows a page.
    opener: RefCell<Option<Url>>,
    /// Where a Back, Forward or Reload the shell asked for may go.
    history_step: RefCell<Vec<Url>>,
    /// The user started the main frame's navigation, or the shell did; its redirects keep both.
    user_started: Cell<bool>,
    shell_chain: Cell<bool>,
    recent_popups: RefCell<VecDeque<Instant>>,
    recent_prompts: RefCell<VecDeque<Instant>>,
    recent_downloads: RefCell<VecDeque<Instant>>,
    silenced: Rc<Cell<bool>>,
    /// The last refused certificate, for the load error that follows.
    cert_failure: RefCell<Option<view::CertFailure>>,
    failed_load: RefCell<Option<Url>>,
    /// The origin of the navigation last let through, which may ask for credentials before it
    /// commits, and how often credentials were asked for since a page last finished.
    navigating: RefCell<Option<String>>,
    auth_attempts: Cell<u32>,
    calls: Rc<Calls>,
    tarn: RefCell<view::tarn::TarnTab>,
    /// The blank page an extended page starts on is nothing the shell hears of.
    held: Cell<bool>,
    /// A page started that way has yet to show its first document.
    blank_start: Cell<bool>,
}

thread_local! {
    static PAGES: RefCell<HashMap<u64, Rc<PageState>>> = RefCell::default();
    static NEXT_PAGE: Cell<u64> = const { Cell::new(1) };
}

fn page(id: u64) -> Option<Rc<PageState>> {
    PAGES.with_borrow(|p| p.get(&id).cloned())
}

fn send(id: u64, event: OsrEvent) {
    if let Some(page) = page(id) {
        page.send(event);
    }
}

fn url_of(browser: Option<&Browser>) -> Option<Url> {
    Url::parse(&CefString::from(&browser?.main_frame()?.url()).to_string()).ok()
}

impl PageState {
    fn send(&self, event: OsrEvent) {
        let blank = matches!(&event, OsrEvent::Address(url) if self.blank_start.get() && url == "about:blank");
        if !self.held.get() && !blank {
            (self.sink)(event);
        }
    }

    fn emit(&self, event: Event) {
        self.send(OsrEvent::Engine(event));
    }

    fn url(&self) -> Option<Url> {
        url_of(self.browser.borrow().as_ref())
    }

    /// The page a request leaves: a new tab stands for the page whose link opened it.
    fn left(&self, browser: Option<&Browser>) -> Option<Url> {
        let shown = url_of(browser);
        match shown {
            Some(url) if url.as_str() != "about:blank" => Some(url),
            blank => self.opener.borrow().clone().or(blank),
        }
    }

    fn may_prompt(&self) -> bool {
        !self.silenced.get() && within_burst(&self.recent_prompts, PROMPT_BURST)
    }

    /// Asks the shell; `reply` gets the text and credentials of a yes, `None` for a no.
    fn ask(&self, origin: String, top_origin: Option<String>, message: String, kind: PromptKind, reply: crate::prompts::Answer) {
        let insecure = matches!(kind, PromptKind::Credentials { .. }) && !origin.starts_with("https:");
        self.emit(Event::Prompt(Prompt::answered(origin, top_origin, insecure, message, kind, reply, self.silenced.clone())));
    }

    /// Only the page's own origin, or the one its main frame is navigating to, may ask the user to
    /// identify themselves.
    fn may_identify(&self, challenge: &Url, failures: u32) -> bool {
        let navigating = self.navigating.borrow().as_deref().and_then(|o| Url::parse(o).ok());
        [self.url(), navigating].iter().any(|p| crate::view_policy::may_ask_credentials(challenge, p.as_ref(), failures)) && self.may_prompt()
    }

    /// A pop-up, a `target=_blank` link or a ⌘-click: opens in a tab of the shell's if the user
    /// clicked, the site's rule and the block lists allow it and it does not lead a public page
    /// into the local network.
    fn open_link(&self, url: Url, main_frame: bool, user_gesture: bool, disposition: WindowOpenDisposition, peek: bool) {
        if !user_gesture {
            return;
        }
        let from = self.url();
        if nav_policy::chromium_external(&url, Source::Popup) {
            if within_burst(&self.recent_prompts, PROMPT_BURST) {
                self.emit(Event::ExternalScheme { url, origin: from.as_ref().and_then(serialized_origin) });
            }
            return;
        }
        if nav_policy::decide_chromium(&url, Source::Popup) != Decision::Allow || !within_burst(&self.recent_popups, POPUP_BURST) {
            return;
        }
        let Some(shield) = filter::shield_for(&self.seat.profile) else { return };
        let mut opener = from.as_ref().map_or(nav_policy::Site::new(shield::ShieldLevel::Standard), |p| (shield.site_for)(p));
        // A site's "Allow" covers its own pages, not the ad frames it embeds.
        if !main_frame && opener.popups == nav_policy::PopupRule::Allow {
            opener.popups = nav_policy::PopupRule::Default;
        }
        if nav_policy::into_private_network(&url, from.as_ref(), false, opener.level.policy().block_private_network) {
            self.emit(Event::Protected(Protection::LocalNetwork, None));
            self.emit(Event::PopupBlocked(Some(url)));
        } else if nav_policy::popup_allowed(opener, Some((shield.site_for)(&url))) {
            let background = disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
            self.emit(if peek { Event::PeekLink(url, from) } else { Event::OpenTab { url, from, background, split: false } });
        } else {
            self.emit(Event::PopupBlocked(Some(url)));
        }
    }

    /// Judges a main-frame navigation as Tarn's Chromium tabs do; true cancels it.
    fn refuses(&self, browser: Option<&Browser>, request: &Request, url: Url, user_gesture: bool, redirect: bool) -> bool {
        let blocked = |url: Url, message: &str| {
            self.emit(Event::Blocked { url, message: message.to_owned(), category: None });
            true
        };
        self.failed_load.take();
        if crate::chromium::outdated() {
            self.emit(Event::WebEngineOutdated);
            return true;
        }
        let (shell, user_started, link) = if redirect {
            (false, self.user_started.get(), false)
        } else {
            // CEF reports the shell's own load as a gesture; a page's link stays the page's.
            let (asked, link) = (self.shell_load.take().is_some_and(|u| u == url), self.link_load.take());
            let step = self.history_step.take().contains(&url);
            (asked && !link, !link && (asked || user_gesture || step), link)
        };
        self.user_started.set(user_started);
        if nav_policy::chromium_store_link(redirect, shell, link, user_gesture)
            && let Some(id) = crate::tarn_ext::store_install(&url)
        {
            self.emit(Event::StoreInstall(id));
            return true;
        }
        let source = if shell { Source::Typed } else { Source::Link };
        match nav_policy::decide_chromium(&url, source) {
            Decision::Allow if view::lockdown(&self.seat.profile, &url) => {
                if within_burst(&self.recent_popups, POPUP_BURST) {
                    self.emit(Event::WebEngineRequired(url));
                }
                return true;
            }
            Decision::Allow => {}
            _ if nav_policy::chromium_external(&url, source) => {
                // A redirect's prompt names no page: the one being left did not ask for it.
                let origin = (!shell && !redirect).then(|| url_of(browser)).flatten().as_ref().and_then(serialized_origin);
                if shell || within_burst(&self.recent_prompts, PROMPT_BURST) {
                    self.emit(Event::ExternalScheme { url, origin });
                }
                return true;
            }
            _ => return blocked(url, "Chromium tabs open only web pages."),
        }
        if shell || !redirect {
            self.shell_chain.set(shell);
        }
        let transition = request.transition_type().get_raw();
        let reload = transition & 0xff == TransitionType::RELOAD.get_raw();
        let history = transition & TransitionType::FORWARD_BACK_FLAG.get_raw() != 0 || reload;
        let from = self.left(browser);
        // S10: a public page may not send the top frame to a private address; typed loads, their
        // redirects, Back, Forward and Reload are the user's own.
        let own = self.shell_chain.get() || history;
        if !own && from.as_ref().is_some_and(|f| !nav_policy::local_page(f)) && shield::rules::local_target(&url) {
            self.emit(Event::Protected(Protection::LocalNetwork, None));
            return blocked(url, nav_policy::LOCAL_NETWORK_BLOCKED);
        }
        let Some(shield) = filter::shield_for(&self.seat.profile) else { return true };
        let site = (shield.site_for)(&url);
        match nav_policy::gate(site.blocked, true, shell, false) {
            GateAction::Allow => {}
            GateAction::Warn(category) | GateAction::Notice(category) => {
                self.emit(Event::Blocked { message: crate::page::blocked_message(category, &url), url, category: Some(category) });
                return true;
            }
            GateAction::Cancel => return true,
        }
        let left = nav_policy::page_left(from, &url, reload, redirect);
        let left_level = left.clone().or_else(|| Url::parse("about:blank").ok()).map_or(site.level, |u| (shield.site_for)(&u).level);
        if nav_policy::into_private_network(&url, left.as_ref(), user_started, left_level.policy().block_private_network) {
            self.emit(Event::Protected(Protection::LocalNetwork, None));
            return blocked(url, nav_policy::LOCAL_NETWORK_BLOCKED);
        }
        // The request filter upgrades plain HTTP unless the URL names a port; that one is refused.
        if url.port().is_some() && nav_policy::level_action(site, left_level, site.filtered, shell, &url) == nav_policy::LevelAction::BlockInsecure {
            if user_started {
                self.emit(Event::HttpsRefused(url));
                return true;
            }
            return blocked(url, nav_policy::HTTPS_ONLY_BLOCKED);
        }
        if !redirect && !history && nav_policy::upgrades_to_https(&url, site.level.policy().https_only || left_level.policy().https_only) {
            self.emit(Event::Protected(Protection::HttpsUpgrade, url.host_str().map(str::to_owned)));
        }
        *self.navigating.borrow_mut() = serialized_origin(&url);
        false
    }
}

wrap_download_image_callback! {
    struct IconDone {
        id: u64,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _image_url: Option<&CefString>, _http_status_code: i32, image: Option<&mut Image>) {
            let Some(image) = image else { return };
            // CEF needs somewhere to write the size, or it returns nothing.
            let (mut w, mut h) = (0, 0);
            let Some(png) = image.as_png(2.0, 1, Some(&mut w), Some(&mut h)).or_else(|| image.as_png(1.0, 1, Some(&mut w), Some(&mut h))) else { return };
            let mut bytes = vec![0; png.size()];
            if png.data(Some(&mut bytes), 0) == bytes.len() && !bytes.is_empty() {
                send(self.id, OsrEvent::Favicon(bytes));
            }
        }
    }
}

wrap_display_handler! {
    struct Display {
        id: u64,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            send(self.id, OsrEvent::Title(title.map(|t| t.to_string()).unwrap_or_default()));
        }

        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                send(self.id, OsrEvent::Address(url.map(|u| u.to_string()).unwrap_or_default()));
            }
        }

        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            // `CefStringList::clone` drops the borrowed list it was handed; taking it keeps it readable.
            let all: Vec<String> = icon_urls.map(|l| std::mem::take(l).into_iter().collect()).unwrap_or_default();
            // Chromium does not decode SVG icons here, so a raster one comes first.
            let web = |u: &&String| u.starts_with("https://") || u.starts_with("http://") || u.starts_with("data:");
            let first = all.iter().filter(web).find(|u| !u.ends_with(".svg")).or_else(|| all.iter().find(web)).cloned();
            let (Some(url), Some(host)) = (first, browser.and_then(|b| b.host())) else { return };
            let mut done = IconDone::new(self.id);
            host.download_image(Some(&CefString::from(url.as_str())), 1, 64, 0, Some(&mut done));
        }

        fn on_status_message(&self, _browser: Option<&mut Browser>, value: Option<&CefString>) {
            send(self.id, OsrEvent::Status(value.map(|v| v.to_string()).filter(|v| !v.is_empty())));
        }

        // A native page sets the pointer itself; an offscreen one asks the shell to.
        fn on_cursor_change(&self, _browser: Option<&mut Browser>, _cursor: *mut u8, type_: CursorType, _custom: Option<&CursorInfo>) -> i32 {
            if NATIVE.load(Ordering::Relaxed) {
                return 0;
            }
            send(self.id, OsrEvent::Cursor(Cursor::from_cef(type_)));
            1
        }

        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: i32) {
            if let Some(page) = page(self.id) {
                page.fullscreen.set(fullscreen == 1);
            }
            send(self.id, OsrEvent::Fullscreen(fullscreen == 1));
        }
    }
}

wrap_life_span_handler! {
    struct Life {
        id: u64,
    }

    impl LifeSpanHandler {
        // No pop-up gets a window: one the user asked for opens in a tab of the shell's.
        fn on_before_popup(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _popup_id: i32, target_url: Option<&CefString>, _target_frame_name: Option<&CefString>, target_disposition: WindowOpenDisposition, user_gesture: i32, _popup_features: Option<&PopupFeatures>, _window_info: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>, _settings: Option<&mut BrowserSettings>, _extra_info: Option<&mut Option<DictionaryValue>>, _no_javascript_access: Option<&mut i32>) -> i32 {
            if let (Some(page), Ok(url)) = (page(self.id), Url::parse(&view::string(target_url))) {
                page.open_link(url, frame.is_some_and(|f| f.is_main() == 1), user_gesture == 1, target_disposition, false);
            }
            1
        }

        // Answering 0 has CEF close the window the page's view sits in, which is the shell's own
        // and would quit Tarn. Taking the view out of it ends the page instead, on a later turn of
        // the main thread, since CEF is still inside its close here.
        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            if !NATIVE.load(Ordering::Relaxed) {
                return 0;
            }
            #[cfg(target_os = "macos")]
            if let Some(host) = browser.and_then(|b| b.host()) {
                let view = host.window_handle().cast::<objc2_app_kit::NSView>();
                // At quit the main thread's run loop no longer turns; `shutdown` takes it out.
                if CLOSING.get() {
                    // SAFETY: CEF gives the page's own `NSView`, or null, on the main thread, alive for
                    // this call; the retain keeps it until `shutdown` removes it, on this thread.
                    DETACHED.with_borrow_mut(|d| d.extend(unsafe { objc2::rc::Retained::retain(view) }));
                    return 1;
                }
                // SAFETY: CEF gives the page's own `NSView` here, on the main thread, alive for this
                // call; AppKit keeps it until the selector, which takes nothing, has run.
                unsafe {
                    if let Some(view) = view.as_ref() {
                        let none: Option<&objc2::runtime::AnyObject> = None;
                        let _: () = objc2::msg_send![view, performSelectorOnMainThread: objc2::sel!(removeFromSuperview), withObject: none, waitUntilDone: false];
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = browser;
            1
        }

        // The page closed itself; a page the shell let go is forgotten before it closes.
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            LIVE.with_borrow_mut(|l| l.remove(&self.id));
            if let Some(page) = page(self.id) {
                page.browser.take();
                page.emit(Event::Closed);
            }
        }
    }
}

wrap_find_handler! {
    struct Finder {
        id: u64,
    }

    impl FindHandler {
        fn on_find_result(&self, _browser: Option<&mut Browser>, _identifier: i32, count: i32, _selection_rect: Option<&Rect>, active_match_ordinal: i32, _final_update: i32) {
            send(self.id, OsrEvent::Found(count.max(0) as usize, active_match_ordinal.max(0) as usize));
        }
    }
}

wrap_context_menu_handler! {
    struct Menus {
        id: u64,
    }

    impl ContextMenuHandler {
        fn on_before_context_menu(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, params: Option<&mut ContextMenuParams>, model: Option<&mut MenuModel>) {
            if let Some(model) = model {
                model.clear();
            }
            let Some(p) = params else { return };
            let text = |s: CefStringUserfree| Some(CefString::from(&s).to_string()).filter(|t| !t.is_empty());
            let image = (p.media_type() == ContextMenuMediaType::IMAGE).then(|| text(p.source_url())).flatten();
            send(self.id, OsrEvent::Menu(Box::new(Menu {
                x: p.xcoord() as f32,
                y: p.ycoord() as f32,
                link: text(p.link_url()),
                image,
                selection: text(p.selection_text()).unwrap_or_default(),
                editable: p.is_editable() != 0,
                context: view::menu_context(p),
            })));
        }
    }
}

wrap_download_handler! {
    struct Downloads {
        id: u64,
        store: String,
    }

    impl DownloadHandler {
        // Without an answer the binding says 0, which refuses every download.
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> i32 {
            1
        }

        // Returning 1 without running the callback cancels. Tarn's own download code names, checks
        // and marks the file, as for its other Chromium tabs (S11).
        fn on_before_download(&self, browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, suggested_name: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>) -> i32 {
            let (Some(page), Some(item), Some(callback)) = (page(self.id), item, callback) else { return 1 };
            let shown = page.left(browser.as_deref());
            let refused = |message: &str| page.emit(Event::DownloadFailed { id: None, message: message.to_owned() });
            if !within_burst(&page.recent_downloads, crate::page::DOWNLOAD_BURST) {
                refused("Too many downloads from this page; blocked.");
            } else if downloads::from_inner_frame(self.id, &CefString::from(&item.original_url()).to_string(), shown.as_ref()) {
                refused("A frame inside this page loaded this file, so its download was blocked.");
            } else {
                let raw = page.sink.clone();
                let ask: Rc<dyn Fn(Event)> = Rc::new(move |e| raw(OsrEvent::Engine(e)));
                let asker = downloads::Asker { sink: ask, silenced: page.silenced.clone(), profile: page.seat.profile.clone(), page: shown };
                downloads::begin(page.downloads.clone(), &self.store, item, &view::string(suggested_name), callback, asker, None);
            }
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, callback: Option<&mut DownloadItemCallback>) {
            if let Some(item) = item {
                downloads::update(&self.store, item, callback);
            }
        }
    }
}

/// Pauses, resumes or cancels a download; `id` is from `Event::DownloadProgress`.
pub fn pause_download(id: u64) {
    if let Some(store) = downloads::store_of(id) {
        downloads::pause(&store, id);
    }
}

pub fn resume_download(id: u64) {
    if let Some(store) = downloads::store_of(id) {
        downloads::resume(&store, id);
    }
}

pub fn cancel_download(id: u64) {
    if let Some(store) = downloads::store_of(id) {
        downloads::cancel(&store, id);
    }
}

wrap_load_handler! {
    struct Load {
        id: u64,
    }

    impl LoadHandler {
        fn on_loading_state_change(&self, _browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32) {
            let back = back == 1 && page(self.id).is_none_or(|p| !p.blank_start.get());
            send(self.id, OsrEvent::Loading { loading: loading == 1, back, forward: forward == 1 });
        }

        // Every frame gets its host's element hiding from the switched-on lists as it starts.
        fn on_load_start(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            let Some(frame) = frame else { return };
            let Some(page) = page(self.id) else { return };
            if frame.is_main() == 1 {
                page.committed(self.id, &CefString::from(&frame.url()).to_string(), browser.as_deref());
            }
            let top = browser.as_deref().and_then(|b| b.main_frame()).and_then(|f| url::Url::parse(&CefString::from(&f.url()).to_string()).ok());
            if let (Some(top), Ok(url)) = (top, url::Url::parse(&CefString::from(&frame.url()).to_string()))
                && let Some(script) = crate::chromium::frame_hiding_of(&page.seat.profile, &top, &url)
            {
                frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
            }
        }

        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _http_status_code: i32) {
            if let Some(page) = page(self.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) {
                page.history_step.take();
                page.auth_attempts.set(0);
            }
        }

        fn on_load_error(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, error_code: Errorcode, error_text: Option<&CefString>, failed_url: Option<&CefString>) {
            let Some(page) = page(self.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) else { return };
            let url = Url::parse(&view::string(failed_url)).ok();
            // A cancelled certificate decision fails the load as aborted or as the certificate error.
            if let Some((url, problem, chain)) = page.cert_failure.take().filter(|f| url.as_ref().and_then(crate::cert::host_port) == crate::cert::host_port(&f.0)) {
                page.failed_load.replace(Some(url.clone()));
                return page.emit(Event::CertificateError { url, problem, chain });
            }
            if error_code == Errorcode::ABORTED {
                return;
            }
            page.failed_load.replace(url.clone());
            let code = sys::cef_errorcode_t::from(error_code) as isize;
            page.emit(Event::Failed { url, code, message: bounded(&view::string(error_text)) });
        }
    }
}

impl PageState {
    /// The main frame shows a new page: questions of the last one are over.
    fn committed(&self, id: u64, url: &str, browser: Option<&Browser>) {
        location::left(id);
        self.cert_failure.take();
        self.silenced.set(false);
        self.navigating.take();
        let Some(url) = Url::parse(url).ok().filter(|u| u.as_str() != "about:blank") else { return };
        self.opener.take();
        if self.blank_start.take()
            && let Some(host) = browser.and_then(|b| b.host())
        {
            call_raw(&host, &self.calls, None, "Page.resetNavigationHistory", "{}", |_| {});
            return self.emit(Event::Committed {
                url,
                title: String::new(),
                can_go_back: false,
                can_go_forward: false,
                error_page: self.failed_load.take().is_some(),
            });
        }
        let steps = browser.map_or((false, false), |b| (b.can_go_back() == 1, b.can_go_forward() == 1));
        let error_page = self.failed_load.take().is_some_and(|failed| failed == url);
        self.emit(Event::Committed { url, title: String::new(), can_go_back: steps.0, can_go_forward: steps.1, error_page });
    }
}

wrap_request_handler! {
    struct Gate {
        id: u64,
        seat: Seat,
    }

    impl RequestHandler {
        // Navigations are judged here; every request then passes Shield's filter
        // (`chromium::filter`), as in Tarn's Chromium tabs.
        fn on_before_browse(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, user_gesture: i32, is_redirect: i32) -> i32 {
            let (Some(page), Some(frame), Some(request)) = (page(self.id), frame, request) else { return 1 };
            let Ok(url) = Url::parse(&CefString::from(&request.url()).to_string()) else { return 1 };
            view::forget_other_ports(&self.seat.store, &self.seat.profile, &url, browser.as_deref());
            if frame.is_main() != 1 {
                let refused = !nav_policy::chromium_subframe_allowed(&url) || view::lockdown(&self.seat.profile, &url);
                if !refused {
                    view::tarn::before_browse(&page, &url, url_of(browser.as_deref()).as_ref(), false);
                }
                return i32::from(refused);
            }
            let refused = page.refuses(browser.as_deref(), request, url.clone(), user_gesture == 1, is_redirect == 1);
            if !refused {
                view::tarn::before_browse(&page, &url, None, true);
            }
            i32::from(refused)
        }

        // A ⌘-click or middle click, or a ⇧-click, which peeks; Chromium's own answer would load it
        // in this page.
        fn on_open_urlfrom_tab(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, target_url: Option<&CefString>, target_disposition: WindowOpenDisposition, user_gesture: i32) -> i32 {
            if target_disposition == WindowOpenDisposition::CURRENT_TAB {
                return 0;
            }
            if let (Some(page), Ok(url)) = (page(self.id), Url::parse(&view::string(target_url))) {
                let peek = target_disposition == WindowOpenDisposition::NEW_WINDOW;
                page.open_link(url, frame.is_some_and(|f| f.is_main() == 1), user_gesture == 1, target_disposition, peek);
            }
            1
        }

        // CEF's IO thread.
        fn resource_request_handler(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, is_navigation: i32, is_download: i32, _request_initiator: Option<&CefString>, _disable_default_handling: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            if let (Some(frame), Some(request)) = (frame, request.as_deref())
                && (is_navigation == 1 || is_download == 1)
                && frame.is_main() != 1
            {
                downloads::inner_frame_request(self.id, &CefString::from(&request.url()).to_string());
            }
            Some(filter::TarnFilter::of(None, self.seat.profile.clone(), self.seat.store.clone(), false, (is_download == 1).then_some(Some(self.id)), request.as_deref()))
        }

        // CEF's IO thread: the page answers on the UI thread. Only Basic and Digest are asked for,
        // as in WebKit tabs; proxies and integrated schemes are refused.
        fn auth_credentials(&self, _browser: Option<&mut Browser>, origin_url: Option<&CefString>, is_proxy: i32, _host: Option<&CefString>, _port: i32, realm: Option<&CefString>, scheme: Option<&CefString>, callback: Option<&mut AuthCallback>) -> i32 {
            let Some(callback) = callback else { return 0 };
            if is_proxy == 1 || !matches!(view::string(scheme).to_ascii_lowercase().as_str(), "basic" | "digest") {
                return 0;
            }
            let mut task = AskCredentials::new(self.id, view::string(origin_url), view::string(realm), callback.clone());
            i32::from(post_task(ThreadId::UI, Some(&mut task)) == 1)
        }

        // Left unanswered, Chromium would send the first certificate unasked; a request the page
        // may not make, and Cancel, go on without one.
        fn on_select_client_certificate(&self, _browser: Option<&mut Browser>, is_proxy: i32, host: Option<&CefString>, port: i32, certificates: Option<&[Option<X509Certificate>]>, callback: Option<&mut SelectClientCertificateCallback>) -> i32 {
            let Some(callback) = callback else { return 1 };
            let certificates: Vec<X509Certificate> = certificates.unwrap_or_default().iter().flatten().cloned().collect();
            let challenge = crate::view_policy::tls_challenge(&view::string(host), port).filter(|_| is_proxy != 1 && !certificates.is_empty());
            let origin = challenge.as_ref().and_then(serialized_origin);
            let (Some(page), Some(challenge), Some(origin)) = (page(self.id), challenge, origin) else {
                callback.select(None);
                return 1;
            };
            if !page.may_identify(&challenge, 0) {
                callback.select(None);
                return 1;
            }
            let names = certificates.iter().map(|c| c.subject().map(|s| CefString::from(&s.display_name()).to_string()).unwrap_or_default()).collect();
            let callback = callback.clone();
            let reply = Box::new(move |answer: Option<(String, Option<(String, String)>)>| {
                let mut chosen = answer.and_then(|(index, _)| index.parse::<usize>().ok()).and_then(|i| certificates.get(i).cloned());
                callback.select(chosen.as_mut());
            });
            page.ask(origin, None, String::new(), PromptKind::ClientCertificate { names }, reply);
            1
        }

        // Chromium's own verification failed; only a certificate the user confirmed goes on (S7).
        fn on_certificate_error(&self, _browser: Option<&mut Browser>, cert_error: Errorcode, request_url: Option<&CefString>, ssl_info: Option<&mut Sslinfo>, callback: Option<&mut Callback>) -> i32 {
            let problem = crate::cert::Problem::from_chromium(sys::cef_errorcode_t::from(cert_error) as i64).unwrap_or(crate::cert::Problem::Refused);
            let chain = ssl_info.and_then(|info| info.x509_certificate()).map(|c| view::der_chain(&c)).unwrap_or_default();
            let url = Url::parse(&view::string(request_url)).ok();
            let allowed = view::continues_past(&self.seat.store, &self.seat.profile, url.as_ref(), problem, &chain);
            if !allowed && let (Some(page), Some(url)) = (page(self.id), url) {
                *page.cert_failure.borrow_mut() = Some((url, problem, chain));
            }
            if let Some(callback) = callback {
                if allowed { callback.cont() } else { callback.cancel() }
            }
            1
        }

        fn on_render_process_terminated(&self, _browser: Option<&mut Browser>, _status: TerminationStatus, _error_code: i32, _error_string: Option<&CefString>) {
            if let Some(page) = page(self.id) {
                page.emit(Event::ContentProcessTerminated);
            }
        }
    }
}

wrap_task! {
    struct AskCredentials {
        id: u64,
        origin: String,
        realm: String,
        callback: AuthCallback,
    }

    impl Task {
        fn execute(&self) {
            let challenge = Url::parse(&self.origin).ok();
            let origin = challenge.as_ref().and_then(serialized_origin);
            let (Some(page), Some(challenge), Some(origin)) = (page(self.id), challenge, origin) else { return self.callback.cancel() };
            if !page.may_identify(&challenge, page.auth_attempts.get()) {
                return self.callback.cancel();
            }
            page.auth_attempts.set(page.auth_attempts.get() + 1);
            let callback = self.callback.clone();
            let reply = Box::new(move |answer: Option<(String, Option<(String, String)>)>| match answer {
                Some((_, Some((user, password)))) => callback.cont(Some(&CefString::from(user.as_str())), Some(&CefString::from(password.as_str()))),
                _ => callback.cancel(),
            });
            page.ask(origin, None, String::new(), PromptKind::Credentials { realm: bounded(&self.realm) }, reply);
        }
    }
}

wrap_jsdialog_handler! {
    struct Dialogs {
        id: u64,
    }

    impl JsdialogHandler {
        fn on_jsdialog(&self, browser: Option<&mut Browser>, origin_url: Option<&CefString>, dialog_type: JsdialogType, message_text: Option<&CefString>, default_prompt_text: Option<&CefString>, callback: Option<&mut JsdialogCallback>, suppress_message: Option<&mut i32>) -> i32 {
            let Some(callback) = callback else {
                if let Some(suppress) = suppress_message {
                    *suppress = 1;
                }
                return 0;
            };
            let origin = Url::parse(&view::string(origin_url)).ok().as_ref().and_then(serialized_origin);
            let top = url_of(browser.as_deref()).as_ref().and_then(serialized_origin);
            let (Some(page), Some(origin), Some(top)) = (page(self.id).filter(|p| p.may_prompt()), origin, top) else {
                callback.cont(0, None);
                return 1;
            };
            let kind = if dialog_type == JsdialogType::CONFIRM {
                PromptKind::Confirm
            } else if dialog_type == JsdialogType::PROMPT {
                PromptKind::Text { default: bounded(&view::string(default_prompt_text)) }
            } else {
                PromptKind::Alert
            };
            let callback = callback.clone();
            let reply = Box::new(move |answer: Option<(String, Option<(String, String)>)>| match answer {
                Some((text, _)) => callback.cont(1, Some(&CefString::from(text.as_str()))),
                None => callback.cont(0, None),
            });
            page.ask(origin.clone(), (top != origin).then_some(top), bounded(&view::string(message_text)), kind, reply);
            1
        }

        // Leaving a page is never held up by it, as in WebKit tabs.
        fn on_before_unload_dialog(&self, _browser: Option<&mut Browser>, _message_text: Option<&CefString>, _is_reload: i32, callback: Option<&mut JsdialogCallback>) -> i32 {
            if let Some(callback) = callback {
                callback.cont(1, None);
            }
            1
        }
    }
}

wrap_permission_handler! {
    struct Permissions {
        id: u64,
    }

    // Camera, microphone and location are asked for by Tarn, which keeps the answer; screen capture and every
    // other permission is dismissed. DISMISS, unlike DENY, writes no content setting.
    impl PermissionHandler {
        fn on_request_media_access_permission(&self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>, requesting_origin: Option<&CefString>, requested_permissions: u32, callback: Option<&mut MediaAccessCallback>) -> i32 {
            let Some(callback) = callback else { return 1 };
            let origin = Url::parse(&view::string(requesting_origin)).ok().as_ref().and_then(serialized_origin);
            let top = url_of(browser.as_deref()).as_ref().and_then(serialized_origin);
            let asked = view::media_kind_of(requested_permissions).zip(page(self.id).filter(|p| p.may_prompt()));
            let (Some((kind, page)), Some(origin), Some(top)) = (asked, origin, top) else {
                callback.cancel();
                return 1;
            };
            let callback = callback.clone();
            let reply = Box::new(move |answer: Option<_>| if answer.is_some() { callback.cont(requested_permissions) } else { callback.cancel() });
            page.ask(origin.clone(), (top != origin).then_some(top), String::new(), kind, reply);
            1
        }

        fn on_show_permission_prompt(&self, browser: Option<&mut Browser>, _prompt_id: u64, requesting_origin: Option<&CefString>, requested_permissions: u32, callback: Option<&mut PermissionPromptCallback>) -> i32 {
            let Some(callback) = callback else { return 1 };
            let origin = Url::parse(&view::string(requesting_origin)).ok().as_ref().and_then(serialized_origin);
            let top = url_of(browser.as_deref()).as_ref().and_then(serialized_origin);
            let asked = page(self.id).filter(|p| location::asked(requested_permissions) && p.may_prompt());
            let (Some(page), Some(origin), Some(top)) = (asked, origin, top) else {
                callback.cont(PermissionRequestResult::DISMISS);
                return 1;
            };
            let (id, browser, callback, site) = (self.id, browser.as_deref().cloned(), callback.clone(), (origin.clone(), top.clone()));
            let reply = Box::new(move |answer: Option<_>| location::answer(id, browser.as_ref(), site, answer.is_some(), &callback));
            page.ask(origin.clone(), (top != origin).then_some(top), String::new(), PromptKind::Location, reply);
            1
        }
    }
}

/// Every handler of one page.
struct Handlers {
    /// Only for an offscreen page.
    painter: Option<RenderHandler>,
    display: DisplayHandler,
    load: LoadHandler,
    life: LifeSpanHandler,
    finder: FindHandler,
    menus: ContextMenuHandler,
    downloads: DownloadHandler,
    gate: RequestHandler,
    keys: KeyboardHandler,
    commands: CommandHandler,
    dialogs: JsdialogHandler,
    permissions: PermissionHandler,
}

wrap_client! {
    struct OsrClient {
        h: Arc<Handlers>,
    }

    impl Client {
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.h.gate.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.h.life.clone())
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(self.h.finder.clone())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.h.menus.clone())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.h.downloads.clone())
        }

        fn render_handler(&self) -> Option<RenderHandler> {
            self.h.painter.clone()
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.h.keys.clone())
        }

        fn command_handler(&self) -> Option<CommandHandler> {
            Some(self.h.commands.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.h.display.clone())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(self.h.dialogs.clone())
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(self.h.permissions.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.h.load.clone())
        }
    }
}

wrap_keyboard_handler! {
    struct Keys {
        id: u64,
    }

    impl KeyboardHandler {
        // Esc ends a page's full screen, which Alloy style leaves to the client. A native page
        // has the keyboard itself: a key press with ⌘ or ⌃ that the shell has a shortcut for
        // runs it, and the page never sees it. Editing keys stay the page's.
        fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, os_event: *mut u8, _is_keyboard_shortcut: Option<&mut i32>) -> i32 {
            if page(self.id).is_some_and(|p| p.fullscreen.get()) && event.is_some_and(|e| e.type_ == KeyEventType::RAWKEYDOWN && e.windows_key_code == 0x1B) {
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.exit_fullscreen(1);
                }
                return 1;
            }
            if !event.is_some_and(|e| e.type_ == KeyEventType::RAWKEYDOWN && crate::chromium::view::forwarded(e.modifiers, e.windows_key_code)) {
                return 0;
            }
            // SAFETY: on macOS CEF passes the NSEvent of this key press, or null.
            let Some(native) = (unsafe { os_event.cast::<objc2_app_kit::NSEvent>().as_ref() }) else { return 0 };
            i32::from(to_shell(native))
        }
    }
}

wrap_command_handler! {
    struct Commands;

    impl CommandHandler {
        // Chrome runs the shortcuts it reserves (close tab, new tab, ...) before any key handler;
        // they open no Chrome UI here, and a key press that asked for one goes to the shell.
        fn on_chrome_command(&self, _browser: Option<&mut Browser>, command_id: i32, _disposition: WindowOpenDisposition) -> i32 {
            if crate::chromium::view::PAGE_COMMANDS.contains(&command_id) {
                return 0;
            }
            if let Some(event) = objc2::MainThreadMarker::new()
                .filter(|_| crate::chromium::runtime::in_send_event())
                .and_then(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).currentEvent())
            {
                to_shell(&event);
            }
            1
        }
    }
}

/// Runs the shell's shortcut for a key press in a native page: a menu bar item's (every command
/// has one), or, for keys the shell handles without a menu item (⌘ and ⌃ with a digit), the
/// shell's own view gets the key press. True when the shell took it.
fn to_shell(event: &objc2_app_kit::NSEvent) -> bool {
    use objc2_app_kit::NSEventModifierFlags as Flags;
    let Some(mtm) = objc2::MainThreadMarker::new() else { return false };
    crate::chromium::view::once_per_key_press(event, || {
        // AppKit offers a key press without ⌘ to the menu bar before the page, so only one with
        // ⌘, which Chromium takes first, is offered again.
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        if event.modifierFlags().contains(Flags::Command) && app.mainMenu().is_some_and(|m| m.performKeyEquivalent(event)) {
            return true;
        }
        let digit = event.charactersIgnoringModifiers().is_some_and(|c| c.to_string().chars().next().is_some_and(|c| c.is_ascii_digit() && c != '0'));
        let Some(view) = digit.then(|| event.window(mtm).and_then(|w| w.contentView())).flatten() else { return false };
        view.keyDown(event);
        true
    })
}

/// A mouse button, as the shell reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// Modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

impl Mods {
    fn flags(self) -> u32 {
        let mut f = 0;
        if self.shift {
            f |= 1 << 1;
        }
        if self.ctrl {
            f |= 1 << 2;
        }
        if self.alt {
            f |= 1 << 3;
        }
        if self.cmd {
            f |= 1 << 7;
        }
        f
    }
}

/// A key the page gets: text it types, or a named key.
#[derive(Clone, Debug)]
pub enum Key {
    Text(String),
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Key {
    /// macOS virtual key code and Windows key code of a named key.
    fn codes(&self) -> Option<(i32, i32)> {
        Some(match self {
            Key::Enter => (36, 0x0D),
            Key::Backspace => (51, 0x08),
            Key::Delete => (117, 0x2E),
            Key::Tab => (48, 0x09),
            Key::Escape => (53, 0x1B),
            Key::Left => (123, 0x25),
            Key::Right => (124, 0x27),
            Key::Down => (125, 0x28),
            Key::Up => (126, 0x26),
            Key::Home => (115, 0x24),
            Key::End => (119, 0x23),
            Key::PageUp => (116, 0x21),
            Key::PageDown => (121, 0x22),
            Key::Text(_) => return None,
        })
    }

    fn character(&self) -> Option<u16> {
        match self {
            Key::Enter => Some(13),
            Key::Backspace => Some(8),
            Key::Tab => Some(9),
            Key::Escape => Some(27),
            _ => None,
        }
    }
}

type Reply = Box<dyn FnOnce(Option<&[u8]>)>;

/// DevTools methods sent to one page, waiting for their results by id.
#[derive(Default)]
struct Calls {
    next: Cell<i32>,
    waiting: RefCell<HashMap<i32, Reply>>,
}

wrap_dev_tools_message_observer! {
    struct Tools {
        id: u64,
        calls: Rc<Calls>,
    }

    impl DevToolsMessageObserver {
        // Only messages of frames in other processes, which extensions run in as well.
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> i32 {
            let Some(message) = message.filter(|m| m.windows(11).any(|w| w == b"\"sessionId\"")) else { return 0 };
            if view::event_method(message).is_some_and(|m| !view::tarn::EVENTS.contains(&m)) {
                return 1;
            }
            let Some(parsed) = serde_json::from_slice::<serde_json::Value>(message).ok().filter(|m| m["sessionId"].is_string()) else { return 0 };
            match parsed["id"].as_i64() {
                Some(id) => {
                    let reply = i32::try_from(id).ok().and_then(|id| self.calls.waiting.borrow_mut().remove(&id));
                    if let Some(reply) = reply {
                        reply(parsed.get("result").and_then(|r| serde_json::to_vec(r).ok()).as_deref());
                    }
                }
                None => {
                    if let (Some(page), Some(event)) = (page(self.id), parse_json_buffer(Some(message), JsonParserOptions::default())) {
                        view::tarn::session_event(&page, event);
                    }
                }
            }
            1
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let method = view::string(method);
            if let Some(page) = page(self.id).filter(|_| view::tarn::EVENTS.contains(&method.as_str())) {
                view::tarn::devtools_event(&page, &method, params.and_then(|p| parse_json_buffer(Some(p), JsonParserOptions::default())));
            }
        }

        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            let reply = self.calls.waiting.borrow_mut().remove(&message_id);
            if let Some(reply) = reply {
                reply(result.filter(|_| success == 1));
            }
        }
    }
}

/// Sends one DevTools method to the page; `reply` gets its result, or `None`.
fn call(host: &BrowserHost, calls: &Rc<Calls>, method: &str, params: serde_json::Value, reply: impl FnOnce(Option<serde_json::Value>) + 'static) {
    call_raw(host, calls, None, method, &params.to_string(), move |raw| reply(raw.and_then(|r| serde_json::from_slice(r).ok())));
}

/// As `call`, to the frame attached as `session` or, without one, the page, with JSON as text.
fn call_raw(host: &BrowserHost, calls: &Rc<Calls>, session: Option<&str>, method: &str, params: &str, reply: impl FnOnce(Option<&[u8]>) + 'static) {
    let id = calls.next.get() + 1;
    calls.next.set(id);
    calls.waiting.borrow_mut().insert(id, Box::new(reply));
    let session = session.map(|s| format!(",\"sessionId\":{}", serde_json::Value::from(s))).unwrap_or_default();
    let message = format!("{{\"id\":{id},\"method\":{},\"params\":{params}{session}}}", serde_json::Value::from(method));
    if host.send_dev_tools_message(Some(message.as_bytes())) != 1 {
        let failed = calls.waiting.borrow_mut().remove(&id);
        if let Some(reply) = failed {
            reply(None);
        }
    }
}

/// A page to open: whose it is, what it loads first and for whom, its size in points, its
/// extensions, and where its events and its downloads' go.
pub struct Opening<'a> {
    pub seat: Seat,
    pub url: &'a str,
    pub by: By,
    pub size: (f32, f32),
    pub ext: Option<Extended>,
    pub sink: Rc<dyn Fn(OsrEvent)>,
    pub downloads: Rc<dyn Fn(Event)>,
}

/// One Chromium page.
pub struct OsrView {
    id: u64,
    page: Rc<PageState>,
    browser: Browser,
    shape: Rc<Shape>,
    frame: Rc<RefCell<Option<PageFrame>>>,
    calls: Rc<Calls>,
    /// Keeps `Tools` receiving this page's DevTools results.
    _tools: Option<Registration>,
    styles: Rc<page::Styles>,
    _swipes: Option<crate::menu::EventMonitor>,
}

impl OsrView {
    /// A page drawn offscreen at `scale`; `None` before `start` or while its seat is not ready.
    pub fn new(opening: Opening, scale: f32) -> Option<Self> {
        if !STARTED.load(Ordering::Relaxed) || NATIVE.load(Ordering::Relaxed) {
            return None;
        }
        let info = WindowInfo { windowless_rendering_enabled: 1, ..Default::default() };
        Self::create(opening, scale, info)
    }

    /// A page as a child view of `host`, which sizes it to its own bounds; `None` unless Chromium
    /// started in `Mode::Native` and the seat is ready.
    pub fn new_native(host: &crate::Host, opening: Opening) -> Option<Self> {
        if !NATIVE.load(Ordering::Relaxed) {
            return None;
        }
        let (width, height) = opening.size;
        let bounds = Rect { x: 0, y: 0, width: width.max(1.0) as i32, height: height.max(1.0) as i32 };
        let parent = objc2::rc::Retained::as_ptr(&host.view).cast_mut().cast();
        // CEF makes a view with a parent `NSView` Alloy style on macOS; Chrome style there needs a
        // window of its own, which Rune cannot place under its overlays. Windows takes Chrome
        // style in a parent window.
        let style = if cfg!(target_os = "macos") { RuntimeStyle::ALLOY } else { RuntimeStyle::CHROME };
        let info = WindowInfo { runtime_style: style, ..Default::default() }.set_as_child(parent, &bounds);
        let sink = opening.sink.clone();
        let mut view = Self::create(opening, 1.0, info)?;
        view._swipes = page::watch_swipes(host, sink);
        Some(view)
    }

    fn create(opening: Opening, scale: f32, info: WindowInfo) -> Option<Self> {
        let Opening { seat, url, by, size: (width, height), ext, sink, downloads } = opening;
        if readiness(&seat) != Readiness::Ready {
            return None;
        }
        let mut context = seats::context(&seat.store)?;
        let extended = ext.as_ref().is_some_and(|e| !e.scripts.is_empty());
        let shape = Rc::new(Shape { width: Cell::new(width as i32), height: Cell::new(height as i32), scale: Cell::new(scale) });
        let frame = Rc::new(RefCell::new(None));
        let offscreen = info.windowless_rendering_enabled == 1;
        let id = NEXT_PAGE.get();
        NEXT_PAGE.set(id + 1);
        let page = Rc::new(PageState {
            seat: seat.clone(),
            sink,
            downloads,
            browser: RefCell::default(),
            fullscreen: Cell::default(),
            shell_load: RefCell::new(Url::parse(url).ok()),
            link_load: Cell::new(matches!(by, By::Page(_))),
            opener: RefCell::new(match by {
                By::User => None,
                By::Page(from) => from,
            }),
            history_step: RefCell::default(),
            user_started: Cell::default(),
            shell_chain: Cell::default(),
            recent_popups: RefCell::default(),
            recent_prompts: RefCell::default(),
            recent_downloads: RefCell::default(),
            silenced: Rc::default(),
            cert_failure: RefCell::default(),
            failed_load: RefCell::default(),
            navigating: RefCell::default(),
            auth_attempts: Cell::default(),
            calls: Rc::default(),
            tarn: RefCell::default(),
            held: Cell::new(extended),
            blank_start: Cell::new(extended),
        });
        PAGES.with_borrow_mut(|p| p.insert(id, page.clone()));
        let mut client = OsrClient::new(Arc::new(Handlers {
            painter: offscreen.then(|| Painter::new(shape.clone(), frame.clone(), Rc::default())),
            display: Display::new(id),
            load: Load::new(id),
            life: Life::new(id),
            finder: Finder::new(id),
            menus: Menus::new(id),
            downloads: Downloads::new(id, seat.store.clone()),
            gate: Gate::new(id, seat),
            keys: Keys::new(id),
            commands: Commands::new(),
            dialogs: Dialogs::new(id),
            permissions: Permissions::new(id),
        }));
        let settings = BrowserSettings { windowless_frame_rate: if offscreen { 60 } else { 0 }, ..Default::default() };
        let browser = browser_host_create_browser_sync(
            Some(&info),
            Some(&mut client),
            Some(&CefString::from(if extended { "about:blank" } else { url })),
            Some(&settings),
            None,
            Some(&mut context),
        );
        let Some(browser) = browser else {
            PAGES.with_borrow_mut(|p| p.remove(&id));
            return None;
        };
        *page.browser.borrow_mut() = Some(browser.clone());
        LIVE.with_borrow_mut(|l| l.insert(id, browser.clone()));
        let calls = page.calls.clone();
        let tools = browser.host().and_then(|h| h.add_dev_tools_message_observer(Some(&mut Tools::new(id, calls.clone()))));
        let view = OsrView { id, page, browser, shape, frame, calls, _tools: tools, styles: Rc::default(), _swipes: None };
        match ext {
            Some(ext) if extended => view.load_extended(ext, url),
            Some(ext) => view::tarn::set_gate(&*view.page, ext.gate),
            None => {}
        }
        Some(view)
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser.host()
    }

    /// The newest frame since the last call.
    pub fn take_frame(&self) -> Option<PageFrame> {
        self.frame.borrow_mut().take()
    }

    pub fn resize(&self, width: f32, height: f32, scale: f32) {
        let (w, h) = (width.round() as i32, height.round() as i32);
        if (w, h, scale) == (self.shape.width.get(), self.shape.height.get(), self.shape.scale.get()) {
            return;
        }
        self.shape.width.set(w);
        self.shape.height.set(h);
        let rescaled = scale != self.shape.scale.get();
        self.shape.scale.set(scale);
        if let Some(host) = self.host() {
            if rescaled {
                host.notify_screen_info_changed();
            }
            host.was_resized();
        }
    }

    /// Loads `url` as the user's own navigation.
    pub fn load(&self, url: &str) {
        *self.page.shell_load.borrow_mut() = Url::parse(url).ok();
        self.page.link_load.set(false);
        if let Some(frame) = self.browser.main_frame() {
            frame.load_url(Some(&CefString::from(url)));
        }
    }

    /// The shell asks for a step in the page's history, to an entry `side` picks against the
    /// current one; Chromium's back may skip entries, and a step anywhere else is not the user's.
    fn stepping(&self, side: impl Fn(usize, usize) -> bool) {
        *self.page.history_step.borrow_mut() = view::history_urls(&self.browser, side);
    }

    pub fn back(&self) {
        self.stepping(|i, current| i < current);
        self.browser.go_back();
    }

    pub fn forward(&self) {
        self.stepping(|i, current| i > current);
        self.browser.go_forward();
    }

    pub fn reload(&self) {
        self.stepping(|i, current| i == current);
        self.browser.reload();
    }

    /// Reads Chromium's own list, optionally stepping to a verified id from this response.
    pub fn navigation_history(&self, select: impl FnOnce(Option<&serde_json::Value>) -> Option<i32> + 'static) {
        let Some(host) = self.host() else {
            select(None);
            return;
        };
        self.stepping(|_, _| true);
        let calls = Rc::downgrade(&self.calls);
        call(&host.clone(), &self.calls, "Page.getNavigationHistory", serde_json::json!({}), move |list| {
            if let (Some(id), Some(calls)) = (select(list.as_ref()), calls.upgrade()) {
                call(&host, &calls, "Page.navigateToHistoryEntry", serde_json::json!({"entryId":id}), |_| {});
            }
        });
    }

    pub fn clear_origin(&self, url: &url::Url, done: impl FnOnce(bool) + 'static) {
        let (Some(host), Some(origin)) = (self.host(), crate::page::serialized_origin(url)) else { return done(false) };
        let params = serde_json::json!({ "origin": origin, "storageTypes": "all" });
        call(&host, &self.calls, "Storage.clearDataForOrigin", params, move |result| done(result.is_some()));
    }

    pub fn reload_from_origin(&self) {
        self.stepping(|i, current| i == current);
        self.browser.reload_ignore_cache();
    }

    pub fn stop(&self) {
        self.browser.stop_load();
    }

    /// The address the page shows.
    pub fn url(&self) -> Option<Url> {
        self.page.url()
    }

    /// Ends an element's full screen, so what the shell asks is seen with the page's origin.
    pub fn exit_fullscreen(&self) {
        if self.page.fullscreen.get()
            && let Some(host) = self.host()
        {
            host.exit_fullscreen(1);
        }
    }

    pub fn set_focus(&self, on: bool) {
        if let Some(host) = self.host() {
            host.set_focus(i32::from(on));
        }
    }

    /// Hides a page that is not shown, so it stops painting.
    pub fn set_hidden(&self, hidden: bool) {
        if let Some(host) = self.host() {
            host.was_hidden(i32::from(hidden));
        }
    }

    pub fn mouse_move(&self, x: f32, y: f32, mods: Mods, leave: bool) {
        if let Some(host) = self.host() {
            host.send_mouse_move_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }), i32::from(leave));
        }
    }

    pub fn mouse_button(&self, x: f32, y: f32, button: Button, up: bool, clicks: u32, mods: Mods) {
        let kind = match button {
            Button::Left => MouseButtonType::LEFT,
            Button::Middle => MouseButtonType::MIDDLE,
            Button::Right => MouseButtonType::RIGHT,
        };
        if let Some(host) = self.host() {
            host.send_mouse_click_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }), kind, i32::from(up), clicks.max(1) as i32);
        }
    }

    pub fn wheel(&self, x: f32, y: f32, dx: f32, dy: f32, mods: Mods) {
        if let Some(host) = self.host() {
            host.send_mouse_wheel_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }), dx as i32, dy as i32);
        }
    }

    /// A key press: a named key goes down and up, text is typed character by character.
    pub fn key(&self, key: &Key, mods: Mods) {
        let Some(host) = self.host() else { return };
        let modifiers = mods.flags();
        match key {
            Key::Text(text) => {
                for unit in text.encode_utf16() {
                    let ev = KeyEvent { type_: KeyEventType::CHAR, modifiers, character: unit, unmodified_character: unit, ..Default::default() };
                    host.send_key_event(Some(&ev));
                }
            }
            named => {
                let Some((native, windows)) = named.codes() else { return };
                let character = named.character().unwrap_or(0);
                let base = KeyEvent {
                    modifiers,
                    native_key_code: native,
                    windows_key_code: windows,
                    character,
                    unmodified_character: character,
                    ..Default::default()
                };
                host.send_key_event(Some(&KeyEvent { type_: KeyEventType::RAWKEYDOWN, ..base.clone() }));
                if character != 0 {
                    host.send_key_event(Some(&KeyEvent { type_: KeyEventType::CHAR, ..base.clone() }));
                }
                host.send_key_event(Some(&KeyEvent { type_: KeyEventType::KEYUP, ..base }));
            }
        }
    }

    /// The page zoom as a factor; Chromium keeps it as a level, 1.2 to the power of it.
    pub fn zoom(&self) -> f64 {
        self.host().map_or(1.0, |h| 1.2f64.powf(h.zoom_level()))
    }

    pub fn set_zoom(&self, zoom: f64) {
        if let Some(host) = self.host() {
            host.set_zoom_level(zoom.max(0.25).ln() / 1.2f64.ln());
        }
    }

    /// Finds `text`, the next match on each call with the same text; results arrive as `Found`.
    pub fn find(&self, text: &str, forward: bool, next: bool) {
        if let Some(host) = self.host() {
            host.find(Some(&CefString::from(text)), i32::from(forward), 0, i32::from(next));
        }
    }

    pub fn stop_finding(&self) {
        if let Some(host) = self.host() {
            host.stop_finding(1);
        }
    }

    pub fn print(&self) {
        if let Some(host) = self.host() {
            host.print();
        }
    }

    /// Runs `body` as an async function in an isolated world of the top frame, where the page's
    /// own script cannot see or change it; `done` gets the string it returns, or an empty one.
    /// `gesture` lends the page the user's action, only for what they just asked for.
    fn run_isolated(&self, body: &str, gesture: bool, done: impl FnOnce(String) + 'static) {
        let Some(host) = self.host() else { return done(String::new()) };
        let calls = self.calls.clone();
        let expression = format!("(async () => {{ {body} }})()");
        call(&host.clone(), &calls.clone(), "Page.getFrameTree", serde_json::json!({}), move |tree| {
            let Some(frame) = tree.as_ref().and_then(|t| t["frameTree"]["frame"]["id"].as_str()).map(str::to_owned) else { return done(String::new()) };
            let params = serde_json::json!({ "frameId": frame, "worldName": "tarn", "grantUniveralAccess": false });
            call(&host.clone(), &calls.clone(), "Page.createIsolatedWorld", params, move |world| {
                let Some(context) = world.as_ref().and_then(|w| w["executionContextId"].as_i64()) else { return done(String::new()) };
                let params =
                    serde_json::json!({ "expression": expression, "contextId": context, "awaitPromise": true, "returnByValue": true, "userGesture": gesture });
                call(&host, &calls, "Runtime.evaluate", params, move |result| {
                    done(result.as_ref().and_then(|r| r["result"]["value"].as_str()).unwrap_or_default().to_owned())
                });
            });
        });
    }

    /// Snippets of the page's text around each match of `query` (`page_scripts::find_text_script`).
    pub fn find_text(&self, query: &str, done: impl FnOnce(Vec<String>) + 'static) {
        self.run_isolated(&crate::page_scripts::find_text_script(query), false, move |found| done(crate::page_scripts::find_snippets(&found)));
    }

    /// The page's first audible media element, as `page_scripts::media_state_script` answers;
    /// empty when there is none.
    pub fn media_state(&self, done: impl FnOnce(String) + 'static) {
        self.run_isolated(&crate::page_scripts::media_state_script(), false, done);
    }

    /// The items a live folder's source page lists and the address they were read at, both empty
    /// on another origin than `origin`.
    pub fn live_items(&self, origin: &Url, done: impl Fn(String, String) + 'static) {
        match crate::page_scripts::live_items_script(origin) {
            Some(script) => self.run_isolated(&crate::page_scripts::with_address(&script), false, crate::page_scripts::split_address(done)),
            None => done(String::new(), String::new()),
        }
    }

    pub fn is_muted(&self) -> bool {
        self.host().is_some_and(|h| h.is_audio_muted() == 1)
    }

    pub fn set_muted(&self, muted: bool) {
        if let Some(host) = self.host() {
            host.set_audio_muted(i32::from(muted));
        }
    }

    /// Text typed through an input method, replacing what was being composed.
    pub fn commit_text(&self, text: &str) {
        if let Some(host) = self.host() {
            host.ime_commit_text(Some(&CefString::from(text)), None, 0);
        }
    }

    /// Edit commands with ⌘ (copy, paste, select all, undo) the page handles itself.
    pub fn edit(&self, command: char) {
        let Some(frame) = self.browser.main_frame() else { return };
        match command {
            'c' => frame.copy(),
            'v' => frame.paste(),
            'x' => frame.cut(),
            'a' => frame.select_all(),
            'z' => frame.undo(),
            _ => {}
        }
    }
}

impl Drop for OsrView {
    fn drop(&mut self) {
        PAGES.with_borrow_mut(|p| p.remove(&self.id));
        self.page.browser.take();
        downloads::forget_frames(self.id);
        location::left(self.id);
        if let Some(host) = self.host().filter(|_| STARTED.load(Ordering::Relaxed)) {
            host.close_browser(1);
        }
    }
}
