// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use ai::{AiError, Secrets};
use browser_core::calendar::{Access, Event};
use browser_core::github::{FetchError, Hop, Reply};
use browser_core::site::Sets;
use browser_core::sync::{FsDir, SyncDir};
use browser_core::theme::Backing;
use engine::listen::Heard;
use engine::tarn_ext::{Resources, ScriptRun, WorldScripts};
use shield::Category;
use shield::matcher::Matcher;
use url::Url;

pub type Fetched = Result<(u16, Option<String>, Vec<u8>), String>;

/// The system services the shell calls.
pub trait Device: 'static {
    fn fetch(url: &str, max: u64) -> Fetched;

    /// Starts a page process for the store's pages ahead of its first tab; only Android's WebView offers it.
    fn warm_up(_store: String) {}

    /// Asks for the folder of a persistent store that nothing uses any more to be deleted.
    fn delete_store(uuid: &str);

    /// `None` while that deletion runs; then once whether the store is gone, or on the list of those the host
    /// deletes at the next launch.
    fn store_deleted(uuid: &str) -> Option<bool>;

    /// Shows the original icon in the launcher, or Tarn's own (`prefs::ORIGINAL_LOGO`); Android only until
    /// the iOS bundle can declare the alternate icon (`docs/port-backlog.md`).
    fn set_app_icon(_original: bool) {}

    /// The links other apps handed Tarn since the last call; only Android receives web links.
    fn take_links() -> Vec<String> {
        Vec::new()
    }

    /// Stops the download `id`, whose private space or burner tab closed, and deletes what it saved so far.
    fn end_download(_id: &str) {}

    /// Returns memory the process no longer uses to the system; only Android keeps it back.
    fn release_free() {}

    /// The tile of a brand in `crates/ui/brands` on `rgb` as a PNG, for a pinned app before its first
    /// visit; only the native shells draw it here.
    fn brand_tile(_slug: &str, _rgb: u32) -> Option<Vec<u8>> {
        None
    }

    /// What the system lets Tarn read of its calendar store (threat model S36).
    fn calendar_access() -> Access {
        Access::Unavailable
    }

    /// Shows the system's prompt for the calendar and waits for the answer. Blocks.
    fn ask_calendar() {}

    /// The events overlapping `[from, to)` in seconds since the epoch. Blocks.
    fn calendar_events(_from: i64, _to: i64) -> Vec<Event> {
        Vec::new()
    }

    /// Seconds the local clock is east of UTC at a moment.
    fn calendar_offset(_at: i64) -> i64 {
        0
    }

    /// Whether pages translate on this device: iOS 26 in builds with the `translation` feature, or
    /// Android 12 and later with the system's translator.
    fn translates() -> bool;

    /// The user's preferred languages, first the one pages are translated into.
    fn preferred_languages() -> Vec<String>;

    /// `code`'s name in the user's language, such as "German" for `de`.
    fn language_name(code: &str) -> String;

    /// A folder the user picked, reached through the platform's grant.
    type Folder: SyncDir;

    /// Reaches the folder `grant` names; where another app keeps it, this may block.
    fn open_folder(grant: &str) -> io::Result<Self::Folder>;
    fn folder_name(folder: &Self::Folder) -> io::Result<String>;

    /// The folder packed by `ext_package::zip_folder`, within its limits. Blocks.
    fn packed(folder: &Self::Folder) -> io::Result<Vec<u8>>;

    /// Gives up the lasting grant to a folder.
    fn release_folder(_grant: &str) {}

    /// The store that keeps keys on this device, never a plain file.
    fn secrets() -> &'static dyn Secrets;

    /// The network stack the assistant's requests go through.
    fn transport() -> Arc<dyn ai::Transport>;

    /// The system's own model and its name, which answers commands and summaries where it can; only iOS
    /// builds with the `foundation-models` feature have one.
    fn on_device() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
        None
    }

    /// Whether the device recognises speech by itself, for the voice question (threat model S41).
    const LISTENS: bool = false;

    /// Starts the recogniser, whose reports wait in `heard`.
    fn listen() {}

    fn stop_listening() {}

    fn heard() -> Vec<Heard> {
        Vec::new()
    }

    /// Whether extensions reach the `cookies` API through a tab's view.
    const EXTENSION_COOKIES: bool;

    fn worlds_supported() -> bool;
    fn hold_loads(store_id: &str, installs: HashSet<String>);
    fn release_loads(store_id: &str);
    fn serve(store_id: &str, resources: Resources);
    fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>);
    fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>);
    fn run_scripts(run: &ScriptRun) -> Vec<String>;
    fn subframe_scripts(sources: &[String]) -> Vec<String>;

    /// Whether the engine compiles rule lists itself: WebKit's. Android asks the matcher.
    const RULE_LISTS: bool = false;

    /// Stages `group`'s `count` lists compiled earlier under `key`. Blocks; never on the shell's thread.
    fn look_up_lists(_group: &str, _key: &str, _count: usize) -> Result<(), String> {
        Err("no rule lists here".into())
    }

    /// Compiles `chunks` as `group`'s lists and stages them. Blocks; never on the shell's thread.
    fn compile_lists(_group: &str, _key: &str, _chunks: Vec<String>) -> Result<(), String> {
        Err("no rule lists here".into())
    }

    /// Puts the staged lists to use.
    fn commit_lists() {}

    fn discard_lists() {}

    /// Returns once every domain set installed before the call is live. Blocks; never on the shell's thread.
    fn sets_live() -> Result<(), String> {
        Ok(())
    }

    fn install_matcher(matcher: Option<Matcher>);

    /// Takes the domain sets read so far and drops those of a category not in `keep`.
    fn install_sets(sets: Sets, keep: &[Category]);
}

thread_local! {
    pub static LINKS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    pub static FREED: Cell<usize> = const { Cell::new(0) };
    /// The stores asked to be deleted, and whether they can be.
    pub static DELETED_STORES: RefCell<(Vec<String>, Option<bool>)> = const { RefCell::new((Vec::new(), Some(true))) };
    pub static ENDED_DOWNLOADS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Whether the recogniser of this test runs, and what it has yet to report.
    pub static LISTENED: RefCell<(bool, Vec<Heard>)> = const { RefCell::new((false, Vec::new())) };
    /// The provider and the keys a test puts in place of none.
    pub static PROVIDER: RefCell<Option<(Arc<dyn ai::Transport>, &'static Kept)>> = const { RefCell::new(None) };
    /// The system's model a test puts in place of none.
    pub static ON_DEVICE: Cell<Option<(&'static dyn ai::LocalModel, &'static str)>> = const { Cell::new(None) };
}

/// Keys kept in memory, and the grants given up.
#[derive(Default)]
pub struct Kept(pub Mutex<HashMap<String, String>>);

pub static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);
pub static RELEASED: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl Secrets for Kept {
    fn get(&self, _: &str, account: &str) -> Result<Option<String>, AiError> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }

    fn set(&self, _: &str, account: &str, secret: &str) -> Result<(), AiError> {
        self.0.lock().unwrap().insert(account.into(), secret.into());
        Ok(())
    }

    fn delete(&self, _: &str, account: &str) -> Result<(), AiError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[derive(Debug)]
struct NoNetwork;

impl ai::Transport for NoNetwork {
    fn post<'a>(&self, _: &str, _: &[(&str, &str)], _: &[u8], _: u64, _: &'a std::sync::atomic::AtomicBool) -> Result<ai::transport::Response<'a>, AiError> {
        Err(AiError::Network("This build has no network transport.".into()))
    }
}

/// The device of a build for no phone: no network, and calls recorded here and in `ext`.
pub struct Recorder;

/// The calendar store of a build for no phone: what it lets Tarn read, what the user answers and its events.
pub static CALENDAR: Mutex<(Access, Access, Vec<Event>)> = Mutex::new((Access::Unavailable, Access::Denied, Vec::new()));

impl Device for Recorder {
    fn calendar_access() -> Access {
        CALENDAR.lock().unwrap().0
    }

    fn ask_calendar() {
        let mut calendar = CALENDAR.lock().unwrap();
        calendar.0 = calendar.1;
    }

    fn calendar_events(_: i64, _: i64) -> Vec<Event> {
        CALENDAR.lock().unwrap().2.clone()
    }

    fn take_links() -> Vec<String> {
        LINKS.take()
    }

    fn delete_store(uuid: &str) {
        DELETED_STORES.with_borrow_mut(|(asked, _)| asked.push(uuid.to_owned()));
    }

    fn store_deleted(_: &str) -> Option<bool> {
        DELETED_STORES.with_borrow(|(_, answer)| *answer)
    }

    fn end_download(id: &str) {
        ENDED_DOWNLOADS.with_borrow_mut(|ended| ended.push(id.to_owned()));
    }

    fn release_free() {
        FREED.set(FREED.get() + 1);
    }

    fn fetch(_: &str, _: u64) -> Fetched {
        Err("This build has no network transport.".to_owned())
    }

    fn translates() -> bool {
        false
    }

    fn preferred_languages() -> Vec<String> {
        vec!["en".to_owned()]
    }

    fn language_name(code: &str) -> String {
        code.to_owned()
    }

    type Folder = FsDir;

    fn open_folder(grant: &str) -> io::Result<FsDir> {
        std::fs::create_dir_all(grant)?;
        Ok(FsDir(grant.into()))
    }

    fn folder_name(folder: &FsDir) -> io::Result<String> {
        Ok(folder.0.display().to_string())
    }

    fn packed(folder: &FsDir) -> io::Result<Vec<u8>> {
        browser_core::ext_package::zip_folder(&folder.0).map_err(io::Error::other)
    }

    fn release_folder(grant: &str) {
        RELEASED.lock().unwrap().push(grant.to_owned());
    }

    fn secrets() -> &'static dyn Secrets {
        PROVIDER.with_borrow(|p| p.as_ref().map(|(_, keys)| *keys)).unwrap_or(&*KEPT)
    }

    fn transport() -> Arc<dyn ai::Transport> {
        PROVIDER.with_borrow(|p| p.as_ref().map(|(net, _)| net.clone())).unwrap_or_else(|| Arc::new(NoNetwork))
    }

    fn on_device() -> Option<(&'static dyn ai::LocalModel, &'static str)> {
        ON_DEVICE.get()
    }

    const LISTENS: bool = true;

    fn listen() {
        LISTENED.with_borrow_mut(|(on, _)| *on = true);
    }

    fn stop_listening() {
        LISTENED.with_borrow_mut(|(on, _)| *on = false);
    }

    fn heard() -> Vec<Heard> {
        LISTENED.with_borrow_mut(|(_, heard)| std::mem::take(heard))
    }

    const EXTENSION_COOKIES: bool = ext::COOKIES;

    fn worlds_supported() -> bool {
        ext::worlds_supported()
    }

    fn hold_loads(store_id: &str, installs: HashSet<String>) {
        ext::hold_loads(store_id, installs);
    }

    fn release_loads(store_id: &str) {
        ext::release_loads(store_id);
    }

    fn serve(store_id: &str, resources: Resources) {
        ext::serve(store_id, resources);
    }

    fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>) {
        ext::set_scripts(store_id, worlds);
    }

    fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>) {
        ext::set_rule_lists(store_id, lists);
    }

    fn run_scripts(run: &ScriptRun) -> Vec<String> {
        ext::run_scripts(run)
    }

    fn subframe_scripts(sources: &[String]) -> Vec<String> {
        ext::subframe_scripts(sources)
    }

    fn install_matcher(matcher: Option<Matcher>) {
        lists::MATCHER.set(matcher);
    }

    fn install_sets(_: Sets, keep: &[Category]) {
        lists::KEPT.with_borrow_mut(|k| k.push(keep.to_vec()));
    }
}

/// Requests over HTTPS through the platform's own network stack.
pub struct Transport<D>(PhantomData<fn() -> D>);

impl<D> Default for Transport<D> {
    fn default() -> Self {
        Transport(PhantomData)
    }
}

impl<D: Device> Hop for Transport<D> {
    fn request(&self, url: &Url, max: u64) -> Result<Reply, FetchError> {
        if url.scheme() != "https" {
            return Err(FetchError::Refused("only HTTPS is allowed".into()));
        }
        let (status, location, body) = D::fetch(url.as_str(), max).map_err(FetchError::Failed)?;
        if body.len() as u64 > max {
            return Err(FetchError::Failed("The answer is too large.".into()));
        }
        Ok(Reply { status, location, body })
    }
}

/// Whether a page saves straight to a PDF; Android's WebView prints only through the system dialog
/// (`docs/mobile-plan.md`).
pub const SAVES_PDF: bool = !cfg!(target_os = "android");

/// Whether a page's video can float in Picture in Picture; Android's WebView cannot (`docs/mobile-plan.md`).
pub const PICTURE_IN_PICTURE: bool = !cfg!(target_os = "android");

/// Whether Tarn's Meet script can read a call's chat (S37): it must run in an isolated world, and
/// Android's WebView runs no script there on demand (`docs/mobile-plan.md`).
pub const MEET_CHAT: bool = !cfg!(target_os = "android");

/// What may show behind the chrome: the wallpaper on Android (`ShellActivity`); nothing behind a
/// full-screen iOS app (`docs/mobile-plan.md`).
pub const BACKING: Backing = if cfg!(target_os = "android") { Backing::Clear } else { Backing::Opaque };

/// Whether the device recognises speech on the device for the voice question (S41): iOS only.
pub const LISTENS: bool = cfg!(target_os = "ios");

/// Whether other apps hand Tarn web links: only on Android.
pub const RECEIVES_LINKS: bool = cfg!(target_os = "android");

pub mod lists {
    use std::cell::RefCell;

    use shield::Category;
    use shield::matcher::Matcher;

    thread_local! {
        pub static MATCHER: RefCell<Option<Matcher>> = const { RefCell::new(None) };
        /// The categories each install kept.
        pub static KEPT: RefCell<Vec<Vec<Category>>> = const { RefCell::new(Vec::new()) };
    }
}

pub mod ext {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use engine::tarn_ext::{FrameNav, Resources, World, WorldScripts};

    pub type Gate = Rc<dyn Fn(&str, &str, &World, &FrameNav<'_>) -> Vec<usize>>;

    thread_local! {
        pub static GATE: RefCell<Option<Gate>> = RefCell::new(None);
        pub static SCRIPTS: RefCell<HashMap<String, Vec<Rc<WorldScripts>>>> = RefCell::new(HashMap::new());
        pub static RULES: RefCell<HashMap<String, Vec<(String, String)>>> = RefCell::new(HashMap::new());
        pub static SERVED: RefCell<HashMap<String, Resources>> = RefCell::new(HashMap::new());
        pub static LOADS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub fn set_gate(gate: Gate) {
        GATE.with(|g| *g.borrow_mut() = Some(gate));
    }

    pub fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>) {
        SCRIPTS.with(|s| s.borrow_mut().insert(store_id.to_owned(), worlds));
    }

    pub fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>) {
        LOADS.with(|l| l.borrow_mut().push(format!("rules {store_id}")));
        RULES.with(|r| r.borrow_mut().insert(store_id.to_owned(), lists));
    }

    pub fn hold_loads(store_id: &str, installs: std::collections::HashSet<String>) {
        LOADS.with(|l| l.borrow_mut().push(format!("hold {store_id} {}", installs.len())));
    }

    pub fn release_loads(store_id: &str) {
        LOADS.with(|l| l.borrow_mut().push(format!("release {store_id}")));
    }

    pub fn serve(store_id: &str, resources: Resources) {
        SERVED.with(|s| s.borrow_mut().insert(store_id.to_owned(), resources));
    }

    pub fn worlds_supported() -> bool {
        true
    }

    pub fn frame_event(_: &serde_json::Value) {}

    pub const COOKIES: bool = true;

    pub fn run_scripts(run: &engine::tarn_ext::ScriptRun) -> Vec<String> {
        engine::tarn_ext::run_scripts(run, "")
    }

    pub fn subframe_scripts(sources: &[String]) -> Vec<String> {
        engine::tarn_ext::subframe_scripts(sources, None)
    }
}
