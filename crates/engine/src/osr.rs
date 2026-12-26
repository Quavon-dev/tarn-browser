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
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, mpsc};
use std::time::{Duration, Instant};

use cef::*;
use url::Url;

use crate::chromium::{downloads, filter, location, shared, tarn};
use crate::handover::{self, Storage};
use crate::nav_policy::{self, Decision, GateAction, LinkOpen, Source};
use crate::page::{POPUP_BURST, PROMPT_BURST, bounded, serialized_origin, within_burst};
use crate::{Event, Prompt, PromptKind, Protection};

mod dev;
mod drag;
mod ext;
mod page;
#[cfg(target_os = "macos")]
mod platform;
#[cfg(not(target_os = "macos"))]
#[path = "osr/platform_offscreen.rs"]
mod platform;
mod playing;
mod rules;
mod seats;
mod told;
mod tools;
pub use crate::chromium::location::forget_locations;
pub use dev::close_key_inspector;
pub use drag::Carried;
pub use ext::{Extended, ExtensionPage};
pub use page::SwipePhase;
pub use rules::Rules;
pub use seats::{
    Readiness, Seat, clear_cache, clear_cert_decisions, clear_site, cookies, delete_cookie, forget, has_shield, import_cookies, readiness, set_cookie,
    set_extension_rules, set_page_script, set_shield, take_blocked,
};

/// What a page reports to the shell.
#[derive(Debug)]
pub enum OsrEvent {
    Title(String),
    /// A new document's address; a change within one is `Event::UrlChanged`.
    Address(String),
    /// Another site's page takes the place of the one painted last, whose picture is gone.
    Blank,
    Loading {
        loading: bool,
        back: bool,
        forward: bool,
    },
    /// The address the page has as its loading ends, sent ahead of that end.
    Shown(Url),
    /// Loading ended without a new document: the page changed its address itself, the load became a
    /// download, or it was stopped.
    Stayed {
        back: bool,
        forward: bool,
    },
    /// What every engine reports alike: prompts, blocked and failed loads, links for new tabs,
    /// downloads.
    Engine(Event),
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
    /// The page left a key press alone, by the code of its key (`Key::code`).
    KeyLeft(i32, Mods),
    /// The pointer drags something of the page; `None` once it let go.
    Carries(Option<Box<Carried>>),
    /// Files dropped on the page that it left alone.
    FilesLeft(Vec<PathBuf>),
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

impl std::fmt::Debug for PageFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "PageFrame({} x {})", self.width, self.height)
    }
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Asks the shell for a frame, at once or, through the sender, at a later time. Chromium asks on any
/// of its threads.
static WAKE: RwLock<Option<(Wake, mpsc::Sender<Instant>)>> = RwLock::new(None);

/// Held for as long as this process may touch the data, so that no second Tarn does.
static DATA_LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);

thread_local! {
    /// Every page's browser until it closes, so quit can close and wait for them, and the calls
    /// that end with it.
    static LIVE: RefCell<HashMap<u64, (Browser, Rc<Calls>)>> = RefCell::default();
    static CLOSING: Cell<bool> = const { Cell::new(false) };
}

/// How long another process may take to let go of the data.
const LET_GO_WITHIN: Duration = Duration::from_secs(2);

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
    // On Windows CEF needs the call in the browser process too.
    if !cfg!(windows) && !std::env::args().any(|a| a.starts_with("--type=")) {
        return None;
    }
    let args = args::Args::new();
    let Some(_chromium) = platform::load(Some(&args)) else { return Some(1) };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let code = execute_process(Some(args.as_main_args()), platform::child_app().as_mut(), platform::sandbox_info());
    (code >= 0).then_some(code)
}

wrap_browser_process_handler! {
    struct Pump;

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            schedule(delay_ms);
        }

        fn default_client(&self) -> Option<Client> {
            Some(shared::ChromeMadeClient::new())
        }

        fn on_already_running_app_relaunch(&self, _command_line: Option<&mut CommandLine>, _directory: Option<&CefString>) -> std::ffi::c_int {
            1
        }
    }
}

wrap_app! {
    struct OsrApp {
        root: String,
        installed: bool,
    }

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(line) = command_line else { return };
            if process_type.is_some_and(|p| !p.to_string().is_empty()) {
                return;
            }
            crate::chromium::launch::quiet_command_line(line, &self.root);
            // Where a graphics driver keeps Chromium's GPU process from its sandbox, that process
            // ends and Chromium draws in software, inside the sandbox.
            if cfg!(target_os = "linux") {
                line.append_switch(Some(&CefString::from("gpu-sandbox-failures-fatal")));
            }
            // Only the installed Tarn may use its Keychain entry. An unsigned debug build is also a
            // new program to the Keychain after every build, so each launch would wait on a prompt
            // before any cookie loads.
            if cfg!(debug_assertions) || !self.installed {
                line.append_switch(Some(&CefString::from("use-mock-keychain")));
            }
        }

        #[cfg(not(target_os = "macos"))]
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            tarn::declare_scheme(registrar);
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(Pump::new())
        }
    }
}

/// Asks for `pump` after `delay_ms` through the shell's waker.
fn schedule(delay_ms: i64) {
    match delay_ms {
        ..=0 => wake(),
        later => wake_after(Duration::from_millis(later.min(1000) as u64)),
    }
}

fn wake() {
    let wake = WAKE.read().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(wake, _)| wake.clone());
    if let Some(wake) = wake {
        wake();
    }
}

fn wake_after(delay: Duration) {
    if let Some((_, later)) = &*WAKE.read().unwrap_or_else(PoisonError::into_inner) {
        later.send(Instant::now() + delay).ok();
    }
}

/// One thread that runs `wake` at each time it is sent, until its sender is gone.
fn timer(wake: Wake) -> mpsc::Sender<Instant> {
    let (later, asked) = mpsc::channel();
    std::thread::spawn(move || {
        let mut due = BinaryHeap::new();
        loop {
            let next = match due.peek() {
                Some(&Reverse(at)) => asked.recv_timeout(Instant::saturating_duration_since(&at, Instant::now())),
                None => asked.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(at) => due.push(Reverse(at)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    while due.peek().is_some_and(|Reverse(at)| *at <= now) {
                        due.pop();
                    }
                    wake();
                }
            }
        }
    });
    later
}

/// Makes the folder Chromium's data lives in, keeps other processes from it and finishes earlier
/// wipes; `start` does so itself. A shell that may wipe a store before Chromium runs calls it first.
pub fn prepare(root: &Path) -> Result<PathBuf, NoStart> {
    seats::unprepared(root);
    // Chromium compares a store's folder with the canonical root.
    let root = std::fs::create_dir_all(root).and_then(|()| root.canonicalize()).map_err(|_| NoStart::NoData)?;
    // Chromium opens no cookie file under the `\\?\` form `canonicalize` gives on Windows.
    #[cfg(windows)]
    let root = root.to_str().and_then(|r| r.strip_prefix(r"\\?\")).filter(|r| r.as_bytes().get(1) == Some(&b':')).map(PathBuf::from).unwrap_or(root);
    let mut held = DATA_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        *held = Some(lock_data(&root)?);
    }
    crate::chromium::launch::drop_usage_records(&root);
    seats::prepare(&root);
    Ok(root)
}

/// Locks the data in `root` for this process, waiting a little for one that is quitting. Data that
/// cannot be locked, as on some network drives, stays closed: a second Tarn could damage it.
fn lock_data(root: &Path) -> Result<std::fs::File, NoStart> {
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(root.join("Lock")).map_err(|_| NoStart::NoData)?;
    let until = Instant::now() + LET_GO_WITHIN;
    loop {
        match file.try_lock().map_err(not_locked) {
            Err(NoStart::DataInUse) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            locked => return locked.map(|()| file),
        }
    }
}

fn not_locked(why: std::fs::TryLockError) -> NoStart {
    match why {
        std::fs::TryLockError::WouldBlock => NoStart::DataInUse,
        std::fs::TryLockError::Error(_) => NoStart::NoLock,
    }
}

/// Why Chromium did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStart {
    /// This system or account does not let Chromium's children into their sandbox.
    NoSandbox,
    /// Another running Tarn holds the same data.
    DataInUse,
    /// The data's file system cannot lock it against a second Tarn.
    NoLock,
    /// The data's folder cannot be made or written to.
    NoData,
    Failed,
}

/// Starts Chromium in this (bundled) app with its data under `root`, each store in a folder of its
/// own (`Seat`), showing pages as `mode`
/// says; `wake` asks the shell for a frame, in which it calls `pump`. Only an `installed` Tarn keeps
/// its cookie key in the Keychain.
pub fn start(root: &Path, mode: Mode, installed: bool, wake: Wake) -> Result<(), NoStart> {
    if STARTED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let root = prepare(root)?;
    if !platform::can_sandbox() {
        eprintln!("tarn: Chromium cannot run in its sandbox here, so it does not start.");
        return Err(NoStart::NoSandbox);
    }
    let chromium = platform::load(None).ok_or(NoStart::Failed)?;
    Box::leak(Box::new(chromium));
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    *WAKE.write().unwrap_or_else(PoisonError::into_inner) = Some((wake.clone(), timer(wake)));
    if !crate::chromium::launch::lock_profile(&root.join("Default")) {
        return Err(NoStart::Failed);
    }
    // Chromium's own views need the application object to say when it is inside `sendEvent:`.
    if mode == Mode::Native && !platform::prepare_native() {
        return Err(NoStart::Failed);
    }
    let args = args::Args::new();
    let settings = Settings {
        no_sandbox: 0,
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
    let mut app = OsrApp::new(root.to_string_lossy().into_owned(), installed);
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), platform::sandbox_info()) == 1;
    if !ok {
        let code = i64::from(get_exit_code());
        let in_use = [Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED, Resultcode::PROFILE_IN_USE].iter().any(|c| i64::from(c.get_raw()) == code);
        return Err(if in_use { NoStart::DataInUse } else { NoStart::Failed });
    }
    seats::filter_default_workers();
    STARTED.store(true, Ordering::Relaxed);
    NATIVE.store(mode == Mode::Native, Ordering::Relaxed);
    Ok(())
}

/// Lets Chromium do its pending work; the shell calls it when woken.
pub fn pump() {
    if STARTED.load(Ordering::Relaxed) {
        do_message_loop_work();
        platform::turn_system_loop();
        seats::run_waiting();
    }
}

/// Pumps until `done`, for at most two seconds.
fn settle(done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !done() && Instant::now() < until {
        do_message_loop_work();
        platform::release_views();
        std::thread::sleep(Duration::from_millis(5));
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
    let open: Vec<Browser> = LIVE.with_borrow(|l| l.values().map(|(browser, _)| browser.clone()).chain(dev::inspectors()).collect());
    open.iter().filter_map(Browser::host).for_each(|h| h.close_browser(1));
    drop(open);
    settle(|| LIVE.with_borrow(HashMap::is_empty) && dev::inspectors().is_empty());
    LIVE.with_borrow_mut(HashMap::clear);
    PAGES.with_borrow_mut(|p| p.drain().for_each(|(_, page)| drop(page.browser.take())));
    seats::close();
    STARTED.store(false, Ordering::Relaxed);
    cef::shutdown();
    seats::sweep_at_quit();
    DATA_LOCK.lock().unwrap_or_else(PoisonError::into_inner).take();
}

/// Tells Chromium to put composed text at the caret; without it, it replaces characters 0 to 0.
const NO_RANGE: Range = Range { from: u32::MAX, to: u32::MAX };

/// The UTF-16 offset of byte `at` in `text`, as Chromium counts.
fn utf16(text: &str, at: usize) -> u32 {
    text.get(..at).unwrap_or(text).encode_utf16().count() as u32
}

/// The page's size in points and the device scale, read by Chromium when it lays out.
struct Shape {
    width: Cell<i32>,
    height: Cell<i32>,
    scale: Cell<f32>,
    /// The left button went down in the page and is still held.
    pressed: Cell<bool>,
    /// A field of the page that takes text has the keyboard.
    typing: Cell<bool>,
    /// The page has the shell's keyboard.
    focused: Cell<bool>,
    /// That field shows its text, so an input method may read along (`page_scripts::OPEN_FIELD`).
    open: Cell<bool>,
    /// When to look at the field again, and which look is the last.
    look_at: Cell<Option<Instant>>,
    looks: Cell<u32>,
    composing: Cell<bool>,
    /// Where the text goes, for the input method's list: the last click until it composes.
    caret: Cell<[f32; 4]>,
}

/// How long after a key or click the page's field is looked at, once the page has handled it.
const LOOK_AFTER: Duration = Duration::from_millis(60);

impl Shape {
    fn look_after(&self, delay: Duration) {
        if self.look_at.get().is_none_or(|at| at > Instant::now() + delay) {
            self.look_at.set(Some(Instant::now() + delay));
            wake_after(delay);
        }
    }

    /// The keyboard may be in another field now: an input method waits until that one was looked at.
    fn field_changed(&self, delay: Duration) {
        self.open.set(false);
        self.looks.set(self.looks.get().wrapping_add(1));
        self.look_after(delay);
    }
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
        id: u64,
        shape: Rc<Shape>,
        frame: Rc<RefCell<Option<PageFrame>>>,
        layers: Rc<RefCell<Layers>>,
        told: Rc<told::Told>,
    }

    impl RenderHandler {
        fn accessibility_handler(&self) -> Option<AccessibilityHandler> {
            Some(told::Reports::new(self.told.clone()))
        }

        fn on_scroll_offset_changed(&self, _browser: Option<&mut Browser>, x: f64, y: f64) {
            self.told.scrolled(x, y);
        }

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

        fn start_dragging(&self, _browser: Option<&mut Browser>, data: Option<&mut DragData>, allowed: DragOperationsMask, _x: i32, _y: i32) -> i32 {
            let started = page(self.id).zip(data).is_some_and(|(page, data)| page.drag_starts(data, allowed, self.shape.scale.get(), self.shape.pressed.get()));
            i32::from(started)
        }

        fn update_drag_cursor(&self, _browser: Option<&mut Browser>, operation: DragOperationsMask) {
            if let Some(page) = page(self.id) {
                page.drag_answered(operation);
            }
        }

        fn on_virtual_keyboard_requested(&self, _browser: Option<&mut Browser>, mode: TextInputMode) {
            self.shape.typing.set(mode != TextInputMode::NONE);
            self.shape.field_changed(Duration::ZERO);
        }

        fn on_ime_composition_range_changed(&self, _browser: Option<&mut Browser>, _selected: Option<&Range>, characters: Option<&[Rect]>) {
            if let Some(first) = characters.and_then(|c| c.first()) {
                self.shape.caret.set([first.x as f32, first.y as f32, first.width.max(1) as f32, first.height as f32]);
                wake();
            }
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
        wake();
    }
}

/// Who asked for a page's first load: the user, or a page through a link opened in a new tab, which
/// is judged as that page's (S10).
pub enum By {
    User,
    Page(Option<Url>),
    /// The user, as far as this goes.
    Anyway(nav_policy::OpenedAnyway),
}

/// What one page's handlers share. They carry only the page's id: CEF asks for some of them on its
/// IO thread, where an `Rc` must not be touched; the state is looked up on the UI thread.
struct PageState {
    seat: Seat,
    sink: Rc<dyn Fn(OsrEvent)>,
    /// The profile's, since a download outlives its page.
    downloads: Rc<dyn Fn(Event)>,
    browser: RefCell<Option<Browser>>,
    /// The newest frame the shell has yet to take, what it was composed of, and the site it shows.
    frame: Rc<RefCell<Option<PageFrame>>>,
    layers: Rc<RefCell<Layers>>,
    told: Rc<told::Told>,
    drag: drag::Drag,
    painted: RefCell<Option<String>>,
    fullscreen: Cell<bool>,
    /// The page has a load under way.
    loading: Cell<bool>,
    /// The load the shell just asked for, and whether it is a page's link.
    shell_load: RefCell<Option<Url>>,
    link_load: Cell<bool>,
    /// The page whose link opened this one, judged as the page left until this one shows a page.
    opener: RefCell<Option<Url>>,
    anyway: RefCell<Option<nav_policy::OpenedAnyway>>,
    /// Where a Back, Forward or Reload the shell asked for may go.
    history_step: RefCell<Vec<Url>>,
    /// The user started the main frame's navigation, or the shell did; its redirects keep both.
    user_started: Cell<bool>,
    shell_chain: Cell<bool>,
    recent_popups: RefCell<VecDeque<Instant>>,
    popup_notices: RefCell<VecDeque<Instant>>,
    refused_link: RefCell<Option<Url>>,
    popup_turn: Cell<crate::view_policy::PopupTurn>,
    recent_prompts: RefCell<VecDeque<Instant>>,
    recent_downloads: RefCell<VecDeque<Instant>>,
    /// The addresses of downloads the shell started (`download`) that Chromium has yet to begin.
    shell_downloads: RefCell<Vec<(String, crate::downloads::Requested)>>,
    downloads_asked: RefCell<downloads::Asked>,
    /// The address of the last download asked for with GET; empty for any other.
    last_get: RefCell<String>,
    silenced: Rc<Cell<bool>>,
    lockdown: bool,
    agent_gate: Option<crate::agent_scripts::Gate>,
    no_downloads: bool,
    /// Files this page showed through Open File; only they get its credit (S6).
    file: Option<Url>,
    /// The last refused certificate, for the load error that follows.
    cert_failure: RefCell<Option<shared::CertFailure>>,
    failed_load: RefCell<Option<Url>>,
    /// The origin of the navigation last let through, which may ask for credentials before it
    /// commits, and how often credentials were asked for since a page last finished.
    navigating: RefCell<Option<String>>,
    /// A new document came whose address, and whose end of loading, Chromium has yet to report.
    arrived: Cell<bool>,
    settling: Cell<bool>,
    auth_attempts: Cell<u32>,
    /// The origin and realm that last got a name and password; the same challenge again means the server refused them.
    auth_sent: RefCell<Option<(String, String)>>,
    calls: Rc<Calls>,
    media: playing::Media,
    tarn: RefCell<tarn::TarnTab>,
    /// Where the page goes, a page's link or the user's own, once its rules hold (`rules`); until
    /// then it is blank and the shell hears nothing of it.
    held: RefCell<Option<(String, bool)>>,
    unsafe_to_load: Cell<bool>,
    /// Blocking is not paused on the page's site.
    filtered: Cell<bool>,
    page_script: Rc<rules::Registered>,
    /// The lists' element hiding for the site the page goes to.
    hiding: Rc<rules::Registered>,
    /// Another engine's storage of the site the page first goes to (`hand_over`), and the script that
    /// writes it.
    handover: RefCell<Option<Storage>>,
    handover_script: Rc<rules::Registered>,
    /// The process the page runs in, as that reported itself.
    #[cfg(target_os = "macos")]
    renderer: Cell<Option<u32>>,
    /// The page has yet to show its first document.
    blank_start: Cell<bool>,
}

thread_local! {
    static PAGES: RefCell<HashMap<u64, Rc<PageState>>> = RefCell::default();
    static NEXT_PAGE: Cell<u64> = const { Cell::new(1) };
}

/// Whether `focused`, the view with the keyboard, is in a page.
#[cfg(target_os = "macos")]
pub fn holds(focused: &objc2_app_kit::NSView) -> bool {
    let pages: Vec<_> = PAGES.with_borrow(|pages| pages.values().cloned().collect());
    pages.iter().filter_map(|page| page.browser.borrow().as_ref()?.host()).any(|host| platform::holds(&host, focused))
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
    fn new(seat: Seat, by: By, rules: &Rules, url: Option<Url>, sink: Rc<dyn Fn(OsrEvent)>, downloads: Rc<dyn Fn(Event)>) -> Self {
        PageState {
            seat,
            sink,
            downloads,
            anyway: RefCell::new(if let By::Anyway(word) = &by { Some(word.clone()) } else { None }),
            browser: RefCell::default(),
            frame: Rc::default(),
            layers: Rc::default(),
            told: Rc::default(),
            drag: Default::default(),
            painted: RefCell::default(),
            fullscreen: Cell::default(),
            loading: Cell::default(),
            shell_load: RefCell::default(),
            link_load: Cell::default(),
            opener: RefCell::new(match by {
                By::User | By::Anyway(_) => None,
                By::Page(from) => from,
            }),
            history_step: RefCell::default(),
            user_started: Cell::default(),
            shell_chain: Cell::default(),
            recent_popups: RefCell::default(),
            popup_notices: RefCell::default(),
            refused_link: RefCell::default(),
            popup_turn: Cell::default(),
            recent_prompts: RefCell::default(),
            recent_downloads: RefCell::default(),
            shell_downloads: RefCell::default(),
            downloads_asked: RefCell::default(),
            last_get: RefCell::default(),
            silenced: Rc::default(),
            lockdown: rules.lockdown,
            agent_gate: rules.agent_gate.clone(),
            no_downloads: rules.refuse_downloads,
            file: url.filter(|u| rules.file && u.scheme() == "file"),
            cert_failure: RefCell::default(),
            failed_load: RefCell::default(),
            navigating: RefCell::default(),
            arrived: Cell::default(),
            settling: Cell::default(),
            auth_attempts: Cell::default(),
            auth_sent: RefCell::default(),
            calls: Rc::default(),
            media: Default::default(),
            tarn: RefCell::default(),
            held: RefCell::new(Some(Default::default())),
            unsafe_to_load: Cell::default(),
            filtered: Cell::default(),
            page_script: Rc::default(),
            hiding: Rc::default(),
            handover: RefCell::default(),
            handover_script: Rc::default(),
            #[cfg(target_os = "macos")]
            renderer: Cell::default(),
            blank_start: Cell::new(true),
        }
    }

    fn send(&self, event: OsrEvent) {
        let blank = matches!(&event, OsrEvent::Address(url) if self.blank_start.get() && url == "about:blank");
        if self.held.borrow().is_none() && !blank {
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
    /// into the local network. `clicked` is a link the user opened with a modifier or the middle button.
    fn open_link(&self, url: Url, main_frame: bool, user_gesture: bool, disposition: WindowOpenDisposition, clicked: Option<LinkOpen>) {
        if self.dropped_past(&url) {
            return;
        }
        if self.tarn.borrow().page.is_some() {
            return self.leave_own_page(url, user_gesture);
        }
        let from = self.url();
        if nav_policy::chromium_external(&url, Source::Popup) {
            if user_gesture && within_burst(&self.recent_prompts, PROMPT_BURST) {
                self.emit(Event::ExternalScheme { url, origin: from.filter(|_| main_frame).as_ref().and_then(serialized_origin) });
            }
            return;
        }
        if nav_policy::decide_chromium(&url, Source::Popup) != Decision::Allow {
            if user_gesture && within_burst(&self.recent_prompts, PROMPT_BURST) {
                self.emit(Event::Blocked { message: nav_policy::scheme_blocked_notice(&url), url, category: None });
            }
            return;
        }
        let Some(shield) = filter::shield_for(&self.seat.profile) else { return };
        let mut opener = from.as_ref().map_or(nav_policy::Site::new(shield::ShieldLevel::Standard), |p| (shield.site_for)(p));
        let burst_only = NATIVE.load(Ordering::Relaxed) || self.agent_gate.is_some() || self.lockdown || opener.level == shield::ShieldLevel::Lockdown;
        // A site's "Allow" covers its own pages, not the ad frames it embeds.
        if !main_frame && opener.popups == nav_policy::PopupRule::Allow {
            opener.popups = nav_policy::PopupRule::Default;
        }
        if user_gesture && nav_policy::into_private_network(&url, from.as_ref(), false, opener.level.policy().block_private_network) {
            if within_burst(&self.popup_notices, POPUP_BURST) {
                self.refused_link.replace(clicked.map(|_| url.clone()));
                self.emit(Event::Protected(Protection::LocalNetwork, None));
                self.emit(Event::PopupBlocked(Some(url)));
            }
        } else if user_gesture && !nav_policy::popup_allowed(opener, Some((shield.site_for)(&url))) {
            if within_burst(&self.popup_notices, POPUP_BURST) {
                self.emit(Event::PopupBlocked(Some(url)));
            }
        } else if user_gesture && self.popup_admitted(burst_only) {
            let background = disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
            self.emit(if clicked == Some(LinkOpen::Peek) { Event::PeekLink(url, from) } else { Event::OpenTab { url, from, background, split: false } });
        } else if within_burst(&self.popup_notices, 1) {
            self.emit(Event::PopupBlocked(Some(url)));
        }
    }

    /// A web page the user clicked in an extension's own page opens in a tab.
    fn leave_own_page(&self, url: Url, user_gesture: bool) {
        if user_gesture && crate::tarn_ext::opens_as_tab(&url) {
            self.emit(Event::OpenTab { url, from: None, background: false, split: false });
        }
    }

    /// Whether an extension's own page may load `url`; `None` for any other page.
    fn own_page_loads(&self, url: &Url, main_frame: bool) -> Option<bool> {
        let loads = tarn::page_allows(self, url, main_frame)?;
        let waits = self.unsafe_to_load.get() || self.held.borrow().is_some();
        Some(if main_frame && waits { url.as_str() == "about:blank" } else { loads })
    }

    fn popup_admitted(&self, burst_only: bool) -> bool {
        let mut turn = self.popup_turn.take();
        let admitted = turn.admit(burst_only, &mut self.recent_popups.borrow_mut(), Instant::now());
        self.popup_turn.set(turn);
        admitted
    }

    /// Judges a main-frame navigation as Tarn's Chromium tabs do; true cancels it.
    fn refuses(&self, browser: Option<&Browser>, transition: i64, url: Url, user_gesture: bool, redirect: bool) -> bool {
        if self.unsafe_to_load.get() || self.held.borrow().is_some() {
            return url.as_str() != "about:blank";
        }
        let blocked = |url: Url, message: &str| {
            self.emit(Event::Blocked { url, message: message.to_owned(), category: None });
            true
        };
        self.failed_load.take();
        if crate::chromium::outdated() {
            self.emit(Event::WebEngineOutdated);
            return true;
        }
        let elsewhere = redirect && self.anyway.borrow_mut().as_mut().is_some_and(|a| !a.follow(&url));
        if elsewhere {
            self.user_started.set(false);
            self.shell_chain.set(false);
        }
        let (shell, user_started, link, step) = if redirect {
            (false, self.user_started.get(), false, false)
        } else {
            // CEF reports the shell's own load as a gesture; a page's link stays the page's.
            let (asked, link) = (self.shell_load.take().is_some_and(|u| u == url), self.link_load.take());
            let step = self.history_step.take().contains(&url);
            (asked && !link, !link && (asked || user_gesture || step), link, step)
        };
        self.user_started.set(user_started);
        if nav_policy::chromium_store_link(redirect, shell, link, user_gesture)
            && let Some(id) = crate::tarn_ext::store_install(&url)
        {
            self.emit(Event::StoreInstall(id));
            return true;
        }
        if !shell && self.agent_gate.as_ref().is_some_and(|gate| !gate(&url)) {
            self.emit(Event::AgentHeld(url));
            return true;
        }
        let vouched = self.file.as_ref() == Some(&url) && (shell || step);
        let (source, decision) = nav_policy::decide_chromium_tab(&url, shell, vouched);
        match decision {
            // The macOS shell opens a site at Lockdown in WebKit.
            Decision::Allow if cfg!(target_os = "macos") && !self.lockdown && shared::lockdown(&self.seat.profile, &url) => {
                if within_burst(&self.recent_popups, POPUP_BURST) {
                    self.emit(Event::WebEngineRequired(url));
                }
                return true;
            }
            Decision::Allow => {}
            _ if nav_policy::chromium_external(&url, source) => {
                // Chromium does not say which frame or window started it, so the question names none.
                if shell || within_burst(&self.recent_prompts, PROMPT_BURST) {
                    self.emit(Event::ExternalScheme { url, origin: None });
                }
                return true;
            }
            _ => return blocked(url, "Chromium tabs open only web pages."),
        }
        if shell || !redirect {
            self.shell_chain.set(shell);
        }
        let reload = transition & 0xff == i64::from(TransitionType::RELOAD.get_raw());
        let history = !elsewhere && (transition & i64::from(TransitionType::FORWARD_BACK_FLAG.get_raw()) != 0 || reload);
        let from = self.left(browser).filter(|_| !elsewhere).or_else(|| elsewhere.then(|| Url::parse("about:blank").ok()).flatten());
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
        if let Some(event) = shared::across_lockdown(&url, site.level, self.lockdown, own, redirect) {
            self.emit(event);
            return true;
        }
        if !redirect && !history && nav_policy::upgrades_to_https(&url, site.level.policy().https_only || left_level.policy().https_only) {
            self.emit(Event::Protected(Protection::HttpsUpgrade, url.host_str().map(str::to_owned)));
        }
        self.filtered.set(site.filtered);
        self.sync_page_script();
        self.sync_hiding(&url);
        *self.navigating.borrow_mut() = serialized_origin(&url);
        false
    }
}

/// The name a page gives itself; the empty document of a tab whose page did not come has none.
fn page_title(title: &str) -> String {
    if title == "about:blank" { String::new() } else { bounded(title) }
}

wrap_display_handler! {
    struct Display {
        id: u64,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            send(self.id, OsrEvent::Title(page_title(&shared::string(title))));
        }

        fn on_address_change(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if let Some(page) = page(self.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) {
                page.stepped_within();
                let url = url.map(|u| u.to_string()).unwrap_or_default();
                if let Some(event) = page.address(url, || browser.map_or((false, false), |b| (b.can_go_back() == 1, b.can_go_forward() == 1))) {
                    page.send(event);
                }
            }
        }

        fn on_status_message(&self, _browser: Option<&mut Browser>, value: Option<&CefString>) {
            send(self.id, OsrEvent::Status(crate::view_policy::hovered_link(&shared::string(value))));
        }

        fn on_media_access_change(&self, _browser: Option<&mut Browser>, has_video_access: i32, has_audio_access: i32) {
            if let Some(page) = page(self.id) {
                page.media.capture(has_video_access == 1 || has_audio_access == 1);
            }
        }

        // A native page sets the pointer itself; an offscreen one asks the shell to.
        fn on_cursor_change(&self, _browser: Option<&mut Browser>, _cursor: platform::CursorHandle, type_: CursorType, _custom: Option<&CursorInfo>) -> i32 {
            if NATIVE.load(Ordering::Relaxed) {
                return 0;
            }
            if let Some(page) = page(self.id) {
                page.show_cursor(Cursor::from_cef(type_));
            }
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
            if let (Some(page), Ok(url)) = (page(self.id), Url::parse(&shared::string(target_url))) {
                page.open_link(url, frame.is_some_and(|f| f.is_main() == 1), user_gesture == 1, target_disposition, None);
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
            if let Some(host) = browser.and_then(|b| b.host()) {
                platform::detach(&host, CLOSING.get());
            }
            1
        }

        // The page closed itself; a page the shell let go is forgotten before it closes.
        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                tarn::page_closed(browser);
            }
            let live = LIVE.with_borrow_mut(|l| l.remove(&self.id));
            if let Some(page) = page(self.id) {
                page.browser.take();
                page.emit(Event::Closed);
            }
            if let Some((_, calls)) = live {
                calls.end();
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
                link: text(p.unfiltered_link_url()),
                image,
                selection: text(p.selection_text()).unwrap_or_default(),
                editable: p.is_editable() != 0,
                context: shared::menu_context(p),
            })));
        }
    }
}

/// A page told to refuse downloads starts none.
fn may_download(id: u64) -> bool {
    page(id).is_none_or(|p| !p.no_downloads)
}

wrap_download_handler! {
    struct Downloads {
        id: u64,
        store: String,
    }

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, url: Option<&CefString>, request_method: Option<&CefString>) -> i32 {
            if let Some(page) = page(self.id) {
                page.last_get.replace(if shared::string(request_method) == "GET" { shared::string(url) } else { String::new() });
            }
            i32::from(may_download(self.id))
        }

        // Returning 1 without running the callback cancels. Tarn's own download code names, checks
        // and marks the file, as for its other Chromium tabs (S11).
        fn on_before_download(&self, browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, suggested_name: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>) -> i32 {
            let (Some(page), Some(item), Some(callback)) = (page(self.id).filter(|_| may_download(self.id)), item, callback) else { return 1 };
            let shown = page.left(browser.as_deref());
            page.downloads_asked.borrow_mut().insert(item.id());
            let first = CefString::from(&item.original_url()).to_string();
            let last_get = page.last_get.take();
            let requested = page.take_shell_download(&first);
            let unchecked = if requested.is_some() { !downloads::shell_begun(self.id, &first) } else { !page.shell_downloads.borrow().is_empty() };
            if unchecked {
                page.download_refused("Tarn could not check where this download led, so it did not start.");
            } else if !within_burst(&page.recent_downloads, crate::page::DOWNLOAD_BURST) {
                page.download_refused(crate::downloads::TOO_MANY);
            } else if downloads::from_inner_frame(self.id, &first, shown.as_ref()) {
                page.download_refused(nav_policy::FRAME_DOWNLOAD_BLOCKED);
            } else {
                if requested.is_some() {
                    downloads::shell_item_began(self.id, item.id());
                }
                let get = requested.is_some() || (!last_get.is_empty() && [first, CefString::from(&item.url()).to_string()].contains(&last_get));
                let method = if get { "GET" } else { "" };
                let raw = page.sink.clone();
                let ask: Rc<dyn Fn(Event)> = Rc::new(move |e| raw(OsrEvent::Engine(e)));
                let asker = downloads::Asker { sink: ask, silenced: page.silenced.clone(), profile: page.seat.profile.clone(), page: shown, method };
                downloads::begin(page.downloads.clone(), &self.store, item, &shared::string(suggested_name), callback, asker, requested);
            }
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, callback: Option<&mut DownloadItemCallback>) {
            if let Some(item) = item {
                let stopped = item.is_interrupted() == 1 || item.is_canceled() == 1;
                let page = page(self.id);
                if let Some(page) = page.as_ref().filter(|p| stopped && !p.downloads_asked.borrow().contains(item.id())) {
                    let first = CefString::from(&item.original_url()).to_string();
                    downloads::shell_begun(self.id, &first);
                    if page.take_shell_download(&first).is_some() {
                        page.download_refused("The download did not start.");
                    }
                }
                if stopped || item.is_complete() == 1 {
                    downloads::shell_item_ended(self.id, item.id());
                    if let Some(page) = page {
                        page.downloads_asked.borrow_mut().end(item.id());
                    }
                }
                downloads::update(&self.store, item, callback);
            }
        }
    }
}

impl PageState {
    fn download_refused(&self, message: &str) {
        self.emit(Event::DownloadFailed { id: None, message: message.to_owned() });
    }

    /// The download the shell started whose first address is `first`, which it then no longer waits for.
    fn take_shell_download(&self, first: &str) -> Option<crate::downloads::Requested> {
        let mut pending = self.shell_downloads.borrow_mut();
        let at = pending.iter().position(|(url, _)| url == downloads::without_fragment(first))?;
        Some(pending.remove(at).1)
    }
}

/// The request filter refused a request of the shell download of page `id` that started at `first`.
pub(crate) fn shell_download_refused(id: u64, first: &str) {
    if let Some(page) = page(id).filter(|p| p.take_shell_download(first).is_some()) {
        page.download_refused(downloads::REDIRECT_REFUSED);
    }
}

/// New downloads of every profile's Chromium pages go into a Downloads subfolder by file type.
pub fn set_sort_downloads(on: bool) {
    downloads::set_sort_all(on);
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
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32) {
            let page = page(self.id);
            // A load that ends without a page (a download, a 204, a cancel) leaves no origin that may ask.
            if let Some(page) = &page {
                page.loading.set(loading == 1);
                if loading == 0 {
                    page.navigating.take();
                    page.history_step.take();
                }
            }
            // Chromium writes cookies only every 30 s, too late where the session ends without a quit.
            if loading == 0
                && let Some(cookies) = browser.and_then(|b| b.host()).and_then(|h| h.request_context()).and_then(|c| c.cookie_manager(None))
            {
                cookies.flush_store(None);
            }
            let back = back == 1 && page.as_ref().is_none_or(|p| !p.blank_start.get());
            let (loading, forward) = (loading == 1, forward == 1);
            if let Some(url) = page.as_ref().filter(|_| !loading).and_then(|p| p.url()).filter(|u| u.as_str() != "about:blank") {
                send(self.id, OsrEvent::Shown(url));
            }
            let stayed = !loading && page.is_some_and(|p| !p.settling.take());
            send(self.id, if stayed { OsrEvent::Stayed { back, forward } } else { OsrEvent::Loading { loading, back, forward } });
        }

        // A frame gets its host's element hiding from the switched-on lists as it starts; the page
        // itself should have it since before its first script (`sync_hiding`).
        fn on_load_start(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            let Some(frame) = frame else { return };
            let Some(page) = page(self.id) else { return };
            if frame.is_main() == 1 {
                page.committed(self.id, &CefString::from(&frame.url()).to_string(), browser.as_deref());
            }
            let top = browser.as_deref().and_then(|b| b.main_frame()).and_then(|f| url::Url::parse(&CefString::from(&f.url()).to_string()).ok());
            let url = url::Url::parse(&CefString::from(&frame.url()).to_string());
            if frame.is_main() == 1 {
                if let Ok(url) = url {
                    page.hide_now(&url);
                }
            } else if !page.lockdown
                && let (Some(top), Ok(url)) = (top, url)
                && let Some(script) = crate::chromium::frame_hiding_of(&page.seat.profile, &top, &url)
            {
                frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
            }
        }

        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _http_status_code: i32) {
            if let Some(page) = page(self.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) {
                page.auth_attempts.set(0);
                page.auth_sent.take();
            }
        }

        fn on_load_error(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, error_code: Errorcode, error_text: Option<&CefString>, failed_url: Option<&CefString>) {
            let Some(page) = page(self.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) else { return };
            let url = Url::parse(&shared::string(failed_url)).ok();
            if url.as_ref().is_none_or(|u| u.scheme() != "about") {
                page.end_handover();
            }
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
            page.emit(Event::Failed { url, code, message: bounded(&shared::string(error_text)) });
        }
    }
}

impl PageState {
    /// The address changed: while nothing loads, by a step within the document, which used none of
    /// its credit.
    fn stepped_within(&self) {
        if !self.loading.get() {
            self.history_step.take();
        }
    }

    /// What the shell hears of the page's new address. While the user's own load is on its way, the
    /// page it leaves no longer names the tab.
    fn address(&self, url: String, steps: impl FnOnce() -> (bool, bool)) -> Option<OsrEvent> {
        let arrived = self.arrived.take();
        match Url::parse(&url) {
            Ok(url) if !arrived => {
                let leaving = self.shell_chain.get() && self.navigating.borrow().is_some();
                let (can_go_back, can_go_forward) = steps();
                (!leaving).then_some(OsrEvent::Engine(Event::UrlChanged { url, can_go_back, can_go_forward }))
            }
            _ => Some(OsrEvent::Address(url)),
        }
    }

    /// Drops the last picture once a page of another site than the one it shows takes its place.
    fn wipe_painted(&self, url: &str) {
        let site = Url::parse(url).ok().map(|u| serialized_origin(&u).unwrap_or(u.into()));
        if self.painted.replace(site.clone()) != site {
            self.layers.take();
            self.frame.take();
            self.send(OsrEvent::Blank);
        }
    }

    /// `OsrView::run_isolated`.
    fn run_isolated(&self, body: &str, gesture: bool, done: impl FnOnce(String) + 'static) {
        let host = self.browser.borrow().as_ref().and_then(|b| b.host()).filter(|_| !self.lockdown);
        let Some(host) = host else { return done(String::new()) };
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

    /// The main frame shows a new page: questions of the last one are over.
    fn committed(&self, id: u64, url: &str, browser: Option<&Browser>) {
        location::left(id);
        self.arrived.set(true);
        self.settling.set(true);
        self.media.committed();
        self.cert_failure.take();
        self.popup_turn.take();
        self.silenced.set(false);
        self.navigating.take();
        self.wipe_painted(url);
        let Some(url) = Url::parse(url).ok().filter(|u| u.as_str() != "about:blank") else { return };
        self.opener.take();
        self.anyway.take();
        self.end_handover();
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
        lockdown: bool,
    }

    impl RequestHandler {
        // Navigations are judged here; every request then passes Shield's filter
        // (`chromium::filter`), as in Tarn's Chromium tabs.
        fn on_before_browse(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, user_gesture: i32, is_redirect: i32) -> i32 {
            let (Some(page), Some(frame), Some(request)) = (page(self.id), frame, request) else { return 1 };
            let Ok(url) = Url::parse(&CefString::from(&request.url()).to_string()) else { return 1 };
            if page.dropped_past(&url) {
                return 1;
            }
            shared::forget_other_ports(&self.seat.store, &self.seat.profile, &url, browser.as_deref());
            if let Some(loads) = page.own_page_loads(&url, frame.is_main() == 1) {
                if !loads && frame.is_main() == 1 {
                    page.leave_own_page(url, user_gesture == 1);
                }
                return i32::from(!loads);
            }
            if frame.is_main() != 1 {
                let refused = !nav_policy::chromium_frame_allowed(&url, url_of(browser.as_deref()).as_ref()) || (!self.lockdown && shared::lockdown(&self.seat.profile, &url));
                if !refused {
                    tarn::before_browse(&page, &url, url_of(browser.as_deref()).as_ref(), false);
                }
                return i32::from(refused);
            }
            let refused = page.refuses(browser.as_deref(), request.transition_type().get_raw().into(), url.clone(), user_gesture == 1, is_redirect == 1);
            if !refused {
                tarn::before_browse(&page, &url, None, true);
            }
            i32::from(refused)
        }

        // A ⌘-click or middle click, or a ⇧-click, which peeks; Chromium's own answer would load it
        // in this page.
        fn on_open_urlfrom_tab(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, target_url: Option<&CefString>, target_disposition: WindowOpenDisposition, user_gesture: i32) -> i32 {
            if target_disposition == WindowOpenDisposition::CURRENT_TAB {
                return 0;
            }
            if let (Some(page), Ok(url)) = (page(self.id), Url::parse(&shared::string(target_url))) {
                let background = target_disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB;
                let open = if target_disposition == WindowOpenDisposition::NEW_WINDOW { LinkOpen::Peek } else { LinkOpen::NewTab { background } };
                page.open_link(url, frame.is_some_and(|f| f.is_main() == 1), user_gesture == 1, target_disposition, Some(open));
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
            Some(filter::TarnFilter::of(None, self.seat.profile.clone(), self.seat.store.clone(), self.lockdown, (is_download == 1).then_some(Some(self.id)), request.as_deref()))
        }

        // CEF's IO thread: the page answers on the UI thread. Only Basic and Digest are asked for,
        // as in WebKit tabs; proxies and integrated schemes are refused.
        fn auth_credentials(&self, _browser: Option<&mut Browser>, origin_url: Option<&CefString>, is_proxy: i32, _host: Option<&CefString>, _port: i32, realm: Option<&CefString>, scheme: Option<&CefString>, callback: Option<&mut AuthCallback>) -> i32 {
            let Some(callback) = callback else { return 0 };
            if is_proxy == 1 || !matches!(shared::string(scheme).to_ascii_lowercase().as_str(), "basic" | "digest") {
                return 0;
            }
            let mut task = AskCredentials::new(self.id, shared::string(origin_url), shared::string(realm), callback.clone());
            i32::from(post_task(ThreadId::UI, Some(&mut task)) == 1)
        }

        // Left unanswered, Chromium would send the first certificate unasked; a request the page
        // may not make, and Cancel, go on without one.
        fn on_select_client_certificate(&self, _browser: Option<&mut Browser>, is_proxy: i32, host: Option<&CefString>, port: i32, certificates: Option<&[Option<X509Certificate>]>, callback: Option<&mut SelectClientCertificateCallback>) -> i32 {
            let Some(callback) = callback else { return 1 };
            let certificates: Vec<X509Certificate> = certificates.unwrap_or_default().iter().flatten().cloned().collect();
            let challenge = crate::view_policy::tls_challenge(&shared::string(host), port).filter(|_| is_proxy != 1 && !certificates.is_empty());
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
            let chain = ssl_info.and_then(|info| info.x509_certificate()).map(|c| shared::der_chain(&c)).unwrap_or_default();
            let url = Url::parse(&shared::string(request_url)).ok();
            let allowed = shared::continues_past(&self.seat.store, &self.seat.profile, url.as_ref(), problem, &chain);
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
                page.media.ended();
                // A page that was yet to load has lost what was put in place for it and stays blank.
                page.held.take();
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
                if page.auth_attempts.get() > 0 && page.may_identify(&challenge, 0) {
                    page.emit(Event::Blocked { url: challenge, message: crate::view_policy::SIGN_IN_STOPPED.to_owned(), category: None });
                }
                return self.callback.cancel();
            }
            page.auth_attempts.set(page.auth_attempts.get() + 1);
            let (callback, sent, weak) = (self.callback.clone(), (origin.clone(), self.realm.clone()), Rc::downgrade(&page));
            let failed = page.auth_sent.borrow().as_ref() == Some(&sent);
            let reply = Box::new(move |answer: Option<(String, Option<(String, String)>)>| match answer {
                Some((_, Some((user, password)))) => {
                    if let Some(page) = weak.upgrade() {
                        page.auth_sent.replace(Some(sent));
                    }
                    callback.cont(Some(&CefString::from(user.as_str())), Some(&CefString::from(password.as_str())));
                }
                _ => callback.cancel(),
            });
            page.ask(origin, None, String::new(), PromptKind::Credentials { realm: bounded(&self.realm), failed }, reply);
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
            let origin = Url::parse(&shared::string(origin_url)).ok().as_ref().and_then(serialized_origin);
            let top = url_of(browser.as_deref()).as_ref().and_then(serialized_origin);
            let (Some(page), Some(origin), Some(top)) = (page(self.id).filter(|p| p.may_prompt()), origin, top) else {
                callback.cont(0, None);
                return 1;
            };
            let kind = if dialog_type == JsdialogType::CONFIRM {
                PromptKind::Confirm
            } else if dialog_type == JsdialogType::PROMPT {
                PromptKind::Text { default: bounded(&shared::string(default_prompt_text)) }
            } else {
                PromptKind::Alert
            };
            let callback = callback.clone();
            let reply = Box::new(move |answer: Option<(String, Option<(String, String)>)>| match answer {
                Some((text, _)) => callback.cont(1, Some(&CefString::from(text.as_str()))),
                None => callback.cont(0, None),
            });
            page.ask(origin.clone(), (top != origin).then_some(top), bounded(&shared::string(message_text)), kind, reply);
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
            let origin = Url::parse(&shared::string(requesting_origin)).ok().as_ref().and_then(serialized_origin);
            let top = url_of(browser.as_deref()).as_ref().and_then(serialized_origin);
            let asked = shared::media_kind_of(requested_permissions).zip(page(self.id).filter(|p| p.may_prompt()));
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
            let origin = Url::parse(&shared::string(requesting_origin)).ok().as_ref().and_then(serialized_origin);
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
    #[cfg(target_os = "macos")]
    id: u64,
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

        #[cfg(target_os = "macos")]
        fn on_process_message_received(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _source: ProcessId, message: Option<&mut ProcessMessage>) -> i32 {
            let Some(pid) = message.and_then(crate::chromium::runtime::reported_renderer) else { return 0 };
            if let Some(page) = page(self.h.id).filter(|_| frame.is_some_and(|f| f.is_main() == 1)) {
                page.renderer.set(Some(pid));
            }
            1
        }
    }
}

wrap_keyboard_handler! {
    struct Keys {
        id: u64,
    }

    impl KeyboardHandler {
        // Esc ends a page's full screen, which Alloy style leaves to the client.
        fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: platform::KeyPress, _is_keyboard_shortcut: Option<&mut i32>) -> i32 {
            if page(self.id).is_some_and(|p| p.fullscreen.get()) && event.is_some_and(|e| e.type_ == KeyEventType::RAWKEYDOWN && e.windows_key_code == 0x1B) {
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.exit_fullscreen(1);
                }
                return 1;
            }
            0
        }

        // What the page left alone is the shell's.
        #[cfg(target_os = "macos")]
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, os_event: platform::KeyPress) -> i32 {
            if !event.is_some_and(|e| e.type_ == KeyEventType::RAWKEYDOWN && crate::chromium::shared::forwarded(e.modifiers, e.windows_key_code)) {
                return 0;
            }
            i32::from(platform::key_to_shell(os_event))
        }

        #[cfg(not(target_os = "macos"))]
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: platform::KeyPress) -> i32 {
            let Some(event) = event.filter(|e| e.type_ == KeyEventType::RAWKEYDOWN) else { return 0 };
            let mods = Mods::of(event.modifiers);
            let Some(page) = page(self.id).filter(|_| comes_back(event.windows_key_code, mods)) else { return 0 };
            page.send(OsrEvent::KeyLeft(event.windows_key_code, mods));
            1
        }
    }
}

wrap_command_handler! {
    struct Commands;

    impl CommandHandler {
        // Chrome runs the shortcuts it reserves (close tab, new tab, ...) before any key handler;
        // they open no Chrome UI here, and a key press that asked for one goes to the shell.
        fn on_chrome_command(&self, _browser: Option<&mut Browser>, command_id: i32, _disposition: WindowOpenDisposition) -> i32 {
            if crate::chromium::shared::PAGE_COMMANDS.contains(&command_id) {
                return 0;
            }
            platform::command_to_shell();
            1
        }
    }
}

/// A mouse button, as the shell reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// Whether a key press the page left alone comes back (`OsrEvent::KeyLeft`): one with Ctrl or Alt, or a
/// key that types nothing (Escape, paging, Home, End and the arrows). `key` is its `Key::code`.
pub fn comes_back(key: i32, mods: Mods) -> bool {
    mods.ctrl || mods.alt || matches!(key, 0x1B | 0x21..=0x28)
}

/// Modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

    #[cfg(not(target_os = "macos"))]
    fn of(flags: u32) -> Self {
        let has = |bit: u32| flags >> bit & 1 == 1;
        Mods { shift: has(1), ctrl: has(2), alt: has(3), cmd: has(7) }
    }
}

/// A key the page gets: text it types, a character pressed as a shortcut, or a named key.
#[derive(Clone, Debug)]
pub enum Key {
    Text(String),
    Shortcut(char),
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
    /// The system's own code of a named key and its Windows key code.
    fn codes(&self) -> Option<(i32, i32)> {
        // macOS virtual key code, X11 key code, Windows scan code.
        let (codes, windows) = match self {
            Key::Enter => ((36, 36, 0x1C), 0x0D),
            Key::Backspace => ((51, 22, 0x0E), 0x08),
            Key::Delete => ((117, 119, 0x153), 0x2E),
            Key::Tab => ((48, 23, 0x0F), 0x09),
            Key::Escape => ((53, 9, 0x01), 0x1B),
            Key::Left => ((123, 113, 0x14B), 0x25),
            Key::Right => ((124, 114, 0x14D), 0x27),
            Key::Down => ((125, 116, 0x150), 0x28),
            Key::Up => ((126, 111, 0x148), 0x26),
            Key::Home => ((115, 110, 0x147), 0x24),
            Key::End => ((119, 115, 0x14F), 0x23),
            Key::PageUp => ((116, 112, 0x149), 0x21),
            Key::PageDown => ((121, 117, 0x151), 0x22),
            Key::Text(_) | Key::Shortcut(_) => return None,
        };
        let native = if cfg!(target_os = "macos") {
            codes.0
        } else if cfg!(windows) {
            // As in a key message's parameter.
            codes.2 << 16
        } else {
            codes.1
        };
        Some((native, windows))
    }

    /// The Windows key code of the key that types `c`, on Windows on the user's keyboard and elsewhere
    /// on a US one; 0 for any other character.
    #[cfg(windows)]
    fn windows_code(c: char) -> i32 {
        // SAFETY: takes a character by value and only reads the thread's keyboard layout.
        let key = u16::try_from(u32::from(c)).map_or(-1, |c| unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW(c) });
        if key == -1 { 0 } else { i32::from(key & 0xFF) }
    }

    #[cfg(not(windows))]
    fn windows_code(c: char) -> i32 {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | ' ' => c.to_ascii_uppercase() as i32,
            ';' | ':' => 0xBA,
            '=' | '+' => 0xBB,
            ',' | '<' => 0xBC,
            '-' | '_' => 0xBD,
            '.' | '>' => 0xBE,
            '/' | '?' => 0xBF,
            '`' | '~' => 0xC0,
            '[' | '{' => 0xDB,
            '\\' | '|' => 0xDC,
            ']' | '}' => 0xDD,
            '\'' | '"' => 0xDE,
            _ => 0,
        }
    }

    /// The Windows key code the page gets for a press of this key; 0 where it has none.
    pub fn code(&self) -> i32 {
        match self {
            Key::Shortcut(c) => Key::windows_code(*c),
            Key::Text(t) => t.chars().next().map_or(0, Key::windows_code),
            named => named.codes().map_or(0, |(_, windows)| windows),
        }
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
    waiting: RefCell<HashMap<i32, (Option<String>, Reply)>>,
}

impl Calls {
    /// The page closed: what still waits gets no answer.
    fn end(&self) {
        for (_, reply) in self.waiting.take().into_values() {
            reply(None);
        }
    }

    /// These frames' sessions ended: what still waits for them gets no answer.
    fn end_sessions(&self, gone: &[Option<String>]) {
        let over: Vec<_> = self.waiting.borrow_mut().extract_if(|_, (session, _)| session.is_some() && gone.contains(session)).collect();
        for (_, (_, reply)) in over {
            reply(None);
        }
    }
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
            if shared::event_method(message).is_some_and(|m| m != playing::PLAYER_LOG && !tarn::EVENTS.contains(&m)) {
                return 1;
            }
            let Some(parsed) = serde_json::from_slice::<serde_json::Value>(message).ok().filter(|m| m["sessionId"].is_string()) else { return 0 };
            match parsed["id"].as_i64() {
                Some(id) => {
                    let reply = i32::try_from(id).ok().and_then(|id| self.calls.waiting.borrow_mut().remove(&id));
                    if let Some((_, reply)) = reply {
                        reply(parsed.get("result").and_then(|r| serde_json::to_vec(r).ok()).as_deref());
                    }
                }
                None if parsed["method"] == playing::PLAYER_LOG => {
                    if let Some(page) = page(self.id) {
                        page.media.player(&parsed["params"]);
                    }
                }
                None => {
                    if let (Some(page), Some(event)) = (page(self.id), parse_json_buffer(Some(message), JsonParserOptions::default())) {
                        tarn::session_event(&page, event);
                    }
                }
            }
            1
        }

        fn on_dev_tools_event(&self, _browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let method = shared::string(method);
            if method == playing::PLAYER_LOG
                && let (Some(page), Some(params)) = (page(self.id), params.and_then(|p| serde_json::from_slice(p).ok()))
            {
                page.media.player(&params);
            } else if let Some(page) = page(self.id).filter(|_| tarn::EVENTS.contains(&method.as_str())) {
                tarn::devtools_event(&page, &method, params.and_then(|p| parse_json_buffer(Some(p), JsonParserOptions::default())));
            }
        }

        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            let reply = self.calls.waiting.borrow_mut().remove(&message_id);
            if let Some((_, reply)) = reply {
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
    calls.waiting.borrow_mut().insert(id, (session.map(str::to_owned), Box::new(reply)));
    let session = session.map(|s| format!(",\"sessionId\":{}", serde_json::Value::from(s))).unwrap_or_default();
    let message = format!("{{\"id\":{id},\"method\":{},\"params\":{params}{session}}}", serde_json::Value::from(method));
    if host.send_dev_tools_message(Some(message.as_bytes())) != 1 {
        let failed = calls.waiting.borrow_mut().remove(&id);
        if let Some((_, reply)) = failed {
            reply(None);
        }
    }
}

/// The address of the entry `id` in what `Page.getNavigationHistory` answered.
fn history_entry(list: Option<&serde_json::Value>, id: i32) -> Option<Url> {
    let entry = list?["entries"].as_array()?.iter().find(|e| e["id"] == id)?;
    Url::parse(entry["url"].as_str()?).ok()
}

/// A page to open: whose it is, what it loads first and for whom, its size in points, its
/// extensions, what holds in it from the start, and where its events and its downloads' go.
pub struct Opening<'a> {
    pub seat: Seat,
    pub url: &'a str,
    pub by: By,
    pub size: (f32, f32),
    pub ext: Option<Extended>,
    pub rules: Rules,
    pub sink: Rc<dyn Fn(OsrEvent)>,
    pub downloads: Rc<dyn Fn(Event)>,
}

/// The left button in the modifiers of a pointer event.
const LEFT_HELD: u32 = 1 << 4;

fn click(page: &PageState, shape: &Shape, (x, y): (f32, f32), button: Button, up: bool, clicks: u32, mods: Mods) {
    let kind = match button {
        Button::Left => MouseButtonType::LEFT,
        Button::Middle => MouseButtonType::MIDDLE,
        Button::Right => MouseButtonType::RIGHT,
    };
    if matches!(button, Button::Left) {
        shape.pressed.set(!up);
        shape.caret.set([x, y - 9.0, 1.0, 18.0]);
    }
    shape.field_changed(LOOK_AFTER);
    if up && matches!(button, Button::Left) && page.drag_let_go(x, y, mods, (shape.width.get(), shape.height.get())) {
        return;
    }
    if !up && !matches!(button, Button::Right) {
        page.popup_turn.set(crate::view_policy::PopupTurn::Click);
    }
    if let Some(host) = page.browser.borrow().as_ref().and_then(|b| b.host()) {
        host.send_mouse_click_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }), kind, i32::from(up), clicks.max(1) as i32);
    }
}

/// One Chromium page.
pub struct OsrView {
    id: u64,
    page: Rc<PageState>,
    browser: Browser,
    shape: Rc<Shape>,
    calls: Rc<Calls>,
    /// Keeps `Tools` receiving this page's DevTools results.
    _tools: Option<Registration>,
    styles: Rc<rules::Registered>,
    #[cfg(target_os = "macos")]
    _swipes: Option<platform::Swipes>,
}

impl OsrView {
    /// A page drawn offscreen at `scale`; `None` before `start` or while its seat is not ready.
    pub fn new(opening: Opening, scale: f32) -> Option<Self> {
        if !STARTED.load(Ordering::Relaxed) || NATIVE.load(Ordering::Relaxed) {
            return None;
        }
        let info = WindowInfo { windowless_rendering_enabled: 1, ..Default::default() };
        Self::create(opening, scale, info, None)
    }

    /// A page as a child view of `host`, which sizes it to its own bounds; `None` unless Chromium
    /// started in `Mode::Native` and the seat is ready.
    #[cfg(target_os = "macos")]
    pub fn new_native(host: &crate::Host, opening: Opening) -> Option<Self> {
        if !NATIVE.load(Ordering::Relaxed) {
            return None;
        }
        let (width, height) = opening.size;
        let bounds = Rect { x: 0, y: 0, width: width.max(1.0) as i32, height: height.max(1.0) as i32 };
        let sink = opening.sink.clone();
        let mut view = Self::create(opening, 1.0, platform::child_of(host, &bounds), None)?;
        view._swipes = platform::watch_swipes(host, sink);
        Some(view)
    }

    /// One of an install's own pages, drawn offscreen.
    fn own_page(opening: Opening, spec: crate::tarn_ext::PageSpec) -> Option<Self> {
        if !STARTED.load(Ordering::Relaxed) || NATIVE.load(Ordering::Relaxed) {
            return None;
        }
        Self::create(opening, 1.0, WindowInfo { windowless_rendering_enabled: 1, ..Default::default() }, Some(spec))
    }

    /// `own` makes it one of an install's own pages (`tarn_ext::PageKind`).
    fn create(opening: Opening, scale: f32, info: WindowInfo, own: Option<crate::tarn_ext::PageSpec>) -> Option<Self> {
        let Opening { seat, url, by, size: (width, height), ext, rules, sink, downloads } = opening;
        if readiness(&seat) != Readiness::Ready {
            return None;
        }
        let mut context = seats::context(&seat.store)?;
        let shape = Rc::new(Shape {
            width: Cell::new(width as i32),
            height: Cell::new(height as i32),
            scale: Cell::new(scale),
            pressed: Cell::default(),
            typing: Cell::default(),
            focused: Cell::default(),
            open: Cell::default(),
            look_at: Cell::default(),
            looks: Cell::default(),
            composing: Cell::default(),
            caret: Cell::default(),
        });
        let offscreen = info.windowless_rendering_enabled == 1;
        let id = NEXT_PAGE.get();
        NEXT_PAGE.set(id + 1);
        let link = matches!(by, By::Page(_));
        let page = Rc::new(PageState::new(seat.clone(), by, &rules, Url::parse(url).ok(), sink, downloads));
        if let Some(spec) = &own {
            tarn::register_scheme(&mut context, spec);
        }
        page.tarn.borrow_mut().page = own;
        PAGES.with_borrow_mut(|p| p.insert(id, page.clone()));
        let mut client = OsrClient::new(Arc::new(Handlers {
            #[cfg(target_os = "macos")]
            id,
            painter: offscreen.then(|| Painter::new(id, shape.clone(), page.frame.clone(), page.layers.clone(), page.told.clone())),
            display: Display::new(id),
            load: Load::new(id),
            life: Life::new(id),
            finder: Finder::new(id),
            menus: Menus::new(id),
            downloads: Downloads::new(id, seat.store.clone()),
            gate: Gate::new(id, seat, rules.lockdown),
            keys: Keys::new(id),
            commands: Commands::new(),
            dialogs: Dialogs::new(id),
            permissions: Permissions::new(id),
        }));
        let javascript = if rules.lockdown { State::DISABLED } else { State::DEFAULT };
        let settings = BrowserSettings { windowless_frame_rate: if offscreen { 60 } else { 0 }, javascript, ..Default::default() };
        let browser =
            browser_host_create_browser_sync(Some(&info), Some(&mut client), Some(&CefString::from("about:blank")), Some(&settings), None, Some(&mut context));
        let Some(browser) = browser else {
            PAGES.with_borrow_mut(|p| p.remove(&id));
            return None;
        };
        tarn::page_created(&*page, &browser);
        *page.browser.borrow_mut() = Some(browser.clone());
        let calls = page.calls.clone();
        LIVE.with_borrow_mut(|l| l.insert(id, (browser.clone(), calls.clone())));
        let tools = browser.host().and_then(|h| h.add_dev_tools_message_observer(Some(&mut Tools::new(id, calls.clone()))));
        let view = OsrView {
            id,
            page,
            browser,
            shape,
            calls,
            _tools: tools,
            styles: Rc::default(),
            #[cfg(target_os = "macos")]
            _swipes: None,
        };
        view.begin(&rules, ext, url, link);
        Some(view)
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser.host()
    }

    /// The newest frame since the last call.
    pub fn take_frame(&self) -> Option<PageFrame> {
        self.page.frame.take()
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
        self.page.anyway.take();
        self.page.go(url, false);
    }

    /// Loads `url`, which `word` lets through.
    pub fn load_anyway(&self, url: &Url, word: &nav_policy::OpenedAnyway) {
        self.page.anyway.replace(Some(word.clone()));
        self.page.go(url.as_str(), false);
    }

    /// Loads `url` as a page's link, which may go fewer places than the user.
    pub fn load_link(&self, url: &Url) {
        self.page.anyway.take();
        self.page.go(url.as_str(), true);
    }

    /// The shell asks for a step in the page's history, to an entry `side` picks against the
    /// current one; Chromium's back may skip entries, and a step anywhere else is not the user's.
    fn stepping(&self, side: impl Fn(usize, usize) -> bool) {
        *self.page.history_step.borrow_mut() = shared::history_urls(&self.browser, side);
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
        let page = Rc::downgrade(&self.page);
        call(&host.clone(), &self.calls, "Page.getNavigationHistory", serde_json::json!({}), move |list| {
            let (Some(id), Some(page)) = (select(list.as_ref()), page.upgrade()) else { return };
            page.history_step.replace(history_entry(list.as_ref(), id).into_iter().collect());
            let stepping = Rc::downgrade(&page);
            call(&host, &page.calls, "Page.navigateToHistoryEntry", serde_json::json!({"entryId":id}), move |went| {
                if let Some(page) = stepping.upgrade().filter(|_| went.is_none()) {
                    page.history_step.take();
                }
            });
        });
    }

    pub fn reload_from_origin(&self) {
        self.stepping(|i, current| i == current);
        self.browser.reload_ignore_cache();
    }

    pub fn stop(&self) {
        self.browser.stop_load();
    }

    /// The title of the page it shows.
    pub fn title(&self) -> String {
        let entry = self.host().and_then(|h| h.visible_navigation_entry());
        entry.map(|e| page_title(&CefString::from(&e.title()).to_string())).unwrap_or_default()
    }

    /// As `webview::WebView::take_refused_link`.
    pub fn take_refused_link(&self, url: &Url) -> bool {
        self.page.refused_link.borrow_mut().take_if(|u| u == url).is_some()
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
        self.shape.pressed.set(on && self.shape.pressed.get());
        self.shape.focused.set(on);
        self.shape.field_changed(Duration::ZERO);
        if let Some(host) = self.host() {
            if !on && self.shape.composing.take() {
                host.ime_finish_composing_text(0);
            }
            host.set_focus(i32::from(on));
        }
    }

    /// Hides a page that is not shown, so it stops painting.
    pub fn set_hidden(&self, hidden: bool) {
        self.shape.pressed.set(!hidden && self.shape.pressed.get());
        if hidden {
            self.page.drag_ends();
        }
        if let Some(host) = self.host() {
            host.was_hidden(i32::from(hidden));
        }
    }

    pub fn mouse_move(&self, x: f32, y: f32, mods: Mods, leave: bool) {
        if self.page.drag_moves(x, y, mods, (self.shape.width.get(), self.shape.height.get())) {
            return;
        }
        if let Some(host) = self.host() {
            // Chromium selects text and drags only while told that the button is held.
            let held = if self.shape.pressed.get() { LEFT_HELD } else { 0 };
            host.send_mouse_move_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() | held }), i32::from(leave));
        }
    }

    pub fn mouse_button(&self, x: f32, y: f32, button: Button, up: bool, clicks: u32, mods: Mods) {
        click(&self.page, &self.shape, (x, y), button, up, clicks, mods);
    }

    pub fn wheel(&self, x: f32, y: f32, dx: f32, dy: f32, mods: Mods) {
        if let Some(host) = self.host() {
            host.send_mouse_wheel_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: mods.flags() }), dx as i32, dy as i32);
        }
    }

    /// A key press: a named key goes down and up, text is typed character by character. Off the Mac,
    /// where every page is drawn offscreen, a character's key goes down and up around it too.
    /// `repeat` for one the user still holds.
    pub fn key(&self, key: &Key, mods: Mods, repeat: bool) {
        if matches!(key, Key::Escape) && self.page.drag_ends() {
            return;
        }
        let Some(host) = self.host() else { return };
        // Enter and Space press the link or button that has the keyboard, not a field.
        if !self.typing() && (matches!(key, Key::Enter) || matches!(key, Key::Text(t) if t == " ")) {
            self.page.popup_turn.set(crate::view_policy::PopupTurn::of_key(repeat));
        }
        if matches!(key, Key::Tab) {
            self.shape.field_changed(LOOK_AFTER);
        } else {
            self.shape.look_after(LOOK_AFTER);
        }
        let modifiers = mods.flags() | u32::from(repeat) << 13;
        match key {
            Key::Text(text) => {
                let mut chars = text.chars();
                let pressed = chars.next().filter(|_| chars.next().is_none() && !cfg!(target_os = "macos")).map_or(0, Key::windows_code);
                let edge = |type_| KeyEvent { type_, modifiers, windows_key_code: pressed, ..Default::default() };
                if pressed != 0 {
                    host.send_key_event(Some(&edge(KeyEventType::RAWKEYDOWN)));
                }
                for unit in text.encode_utf16() {
                    // Chromium on Windows takes the character from the key code, as WM_CHAR carries it.
                    let windows_key_code = if cfg!(windows) { i32::from(unit) } else { 0 };
                    let ev =
                        KeyEvent { type_: KeyEventType::CHAR, modifiers, windows_key_code, character: unit, unmodified_character: unit, ..Default::default() };
                    host.send_key_event(Some(&ev));
                }
                if pressed != 0 {
                    host.send_key_event(Some(&edge(KeyEventType::KEYUP)));
                }
            }
            Key::Shortcut(c) => {
                let character = u16::try_from(u32::from(*c)).unwrap_or(0);
                let base = KeyEvent { modifiers, windows_key_code: Key::windows_code(*c), character, unmodified_character: character, ..Default::default() };
                host.send_key_event(Some(&KeyEvent { type_: KeyEventType::RAWKEYDOWN, ..base.clone() }));
                host.send_key_event(Some(&KeyEvent { type_: KeyEventType::KEYUP, ..base }));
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
    /// `gesture` lends the page the user's action, only for what they just asked for. Nothing runs
    /// in a Lockdown page.
    fn run_isolated(&self, body: &str, gesture: bool, done: impl FnOnce(String) + 'static) {
        self.page.run_isolated(body, gesture, done);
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

    /// What sleeping would lose; nothing to read under Lockdown, where no script of Tarn's runs on
    /// the page, and `None` when the page closed or could not say.
    pub fn page_keep(&self, done: impl FnOnce(Option<crate::page_scripts::PageKeep>) + 'static) {
        if self.page.lockdown {
            return done(Some(Default::default()));
        }
        self.run_isolated(crate::page_scripts::PAGE_KEEP, false, move |answer| done(crate::page_scripts::kept(&answer)));
    }

    /// The storage of the top-level origin; `None` at Lockdown, for a page without a web origin, empty
    /// storage or more than `handover::MAX_BYTES`, and when the page closed. A page that is stuck
    /// answers when it closes.
    pub fn read_storage(&self, done: impl FnOnce(Option<Storage>) + 'static) {
        let Some(origin) = self.url().as_ref().and_then(serialized_origin) else { return done(None) };
        let script = format!("return {};", handover::read_script(&origin));
        self.run_isolated(&script, false, move |json| done(Storage::new(&origin, json)));
    }

    /// Writes `storage` into the first document the page loads, if it has that origin; call before
    /// the first load. Only for a switch the user started, in the same profile; never at Lockdown.
    pub fn hand_over(&self, storage: Storage) {
        self.page.hand_over(storage);
    }

    /// The process that shows the page, once it reported itself.
    #[cfg(target_os = "macos")]
    pub fn process_id(&self) -> Option<i32> {
        self.page.renderer.get().filter(|p| crate::chromium::runtime::tarn_process(*p)).and_then(|p| i32::try_from(p).ok())
    }

    pub fn scroll_to(&self, offset: (f64, f64)) {
        self.run_isolated(&crate::page_scripts::scroll_script(offset), false, |_| {});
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

    /// Shows what an input method composes at the caret, not yet part of the text, with its cursor
    /// or selection as bytes of `text`; empty text ends the composition.
    pub fn compose(&self, text: &str, cursor: Option<(usize, usize)>) {
        let Some(host) = self.host() else { return };
        self.shape.composing.set(!text.is_empty());
        if text.is_empty() {
            return host.ime_cancel_composition();
        }
        let line = CompositionUnderline { range: Range { from: 0, to: utf16(text, text.len()) }, ..Default::default() };
        let (from, to) = cursor.unwrap_or((text.len(), text.len()));
        let selection = Range { from: utf16(text, from), to: utf16(text, to) };
        host.ime_set_composition(Some(&CefString::from(text)), Some(&[line]), Some(&NO_RANGE), Some(&selection));
    }

    /// Text typed through an input method, replacing what was being composed.
    pub fn commit_text(&self, text: &str) {
        if let Some(host) = self.host() {
            self.shape.composing.set(false);
            host.ime_commit_text(Some(&CefString::from(text)), Some(&NO_RANGE), 0);
        }
    }

    /// Where an input method composes in the page, in its points; `None` while no field has the
    /// keyboard or what is typed must stay between the user and the page.
    pub fn ime_caret(&self) -> Option<[f32; 4]> {
        (self.shape.focused.get() && self.typing() && self.shape.open.get()).then(|| self.shape.caret.get())
    }

    /// Looks at the page's field again once that is due; the shell calls it with each pump.
    pub fn look_at_field(&self) {
        if self.shape.look_at.get().is_none_or(|at| at > Instant::now()) {
            return;
        }
        self.shape.look_at.take();
        let look = self.shape.looks.get().wrapping_add(1);
        self.shape.looks.set(look);
        if !self.shape.focused.get() || !self.typing() {
            return self.shape.open.set(false);
        }
        let shape = self.shape.clone();
        self.run_isolated(crate::page_scripts::OPEN_FIELD, false, move |answer| {
            if shape.looks.get() == look && shape.open.replace(answer == "open") != (answer == "open") {
                wake();
            }
        });
    }

    /// Whether what the user types goes into a field of the page; only known offscreen.
    pub fn typing(&self) -> bool {
        self.shape.typing.get()
    }

    /// Undoes typing if a field of this page has the keyboard; false when none has.
    pub fn undo_typing(&self) -> bool {
        #[cfg(target_os = "macos")]
        let typing = self.typing() || self.host().is_some_and(|h| platform::in_field(&h));
        #[cfg(not(target_os = "macos"))]
        let typing = self.typing();
        if typing {
            self.edit('z');
        }
        typing
    }

    /// Whether an input method has text in the page that it has yet to commit.
    pub fn composing(&self) -> bool {
        self.shape.composing.get()
    }

    /// Edit commands with ⌘ (copy, paste, select all, undo) the page handles itself; in capitals,
    /// those with ⇧ (paste as text, redo).
    pub fn edit(&self, command: char) {
        let Some(frame) = self.browser.main_frame() else { return };
        match command {
            'c' => frame.copy(),
            'v' => frame.paste(),
            'x' => frame.cut(),
            'a' => frame.select_all(),
            'V' => frame.paste_and_match_style(),
            'z' => frame.undo(),
            'Z' => frame.redo(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shortcut_comes_back_never_what_the_user_types() {
        let shift = Mods { shift: true, ..Mods::default() };
        for mods in [Mods::default(), shift] {
            let text = |t: String| Key::Text(t);
            let typed = (' '..='~').map(|c| text(c.into())).chain([text("é".into()), Key::Enter, Key::Backspace, Key::Delete, Key::Tab]);
            for key in typed {
                assert!(!comes_back(key.code(), mods), "{key:?}");
            }
            for key in [Key::Escape, Key::PageUp, Key::PageDown, Key::Home, Key::End, Key::Left, Key::Right, Key::Up, Key::Down] {
                assert!(comes_back(key.code(), mods), "{key:?}");
            }
        }
        for mods in [Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..shift }] {
            assert!(comes_back(Key::Shortcut('f').code(), mods));
        }
    }
}
