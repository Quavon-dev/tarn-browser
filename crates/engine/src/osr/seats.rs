// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One Chromium profile per Tarn data store. The store that had Chromium before there were several
//! keeps Chromium's global context and its `Default` folder; every other one gets a request
//! context of its own in a folder named after it. Shield, certificate exceptions and counters go
//! by profile, since profiles may share a store and still differ in all of them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;
use crate::chromium::{jar, runtime};
use crate::request_filter::Shield;

/// Folders whose data is to go, deleted at quit or before Chromium starts if they could not go at once.
const WIPED: &str = "Wiped";
/// What a page can store, by its place in a Chromium profile; the cookies go through Chromium.
const STORAGE: [&str; 9] =
    ["Local Storage", "Session Storage", "IndexedDB", "Service Worker", "File System", "WebStorage", "databases", "blob_storage", "shared_proto_db"];
/// How long a new store may take to open before its pages open in WebKit instead.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// The profile a Chromium page belongs to and the data store it runs in, as the keys the request
/// filter, downloads and contexts know them by; empty for the one in `Default`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub(super) profile: String,
    pub(super) store: String,
}

fn valid(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn folder(store: &str) -> &str {
    if store.is_empty() { "Default" } else { store }
}

impl Seat {
    /// `own` is the profile's own store and `store` the one it uses (another's when shared);
    /// `default` is the store that lives in `Default`, empty when none does.
    pub fn new(own: &str, store: &str, default: &str) -> Option<Seat> {
        let key = |uuid: &str| if uuid == default { String::new() } else { uuid.to_owned() };
        (valid(own) && valid(store)).then(|| Seat { profile: key(own), store: key(store) })
    }

    /// The key `take_blocked` counts this profile's requests under.
    pub fn profile(&self) -> &str {
        &self.profile
    }
}

/// Whether pages of a seat can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Chromium is opening the store; ask again after the next `pump`.
    Opening,
    /// Not in this run: no Shield choices were set, the store was wiped or Chromium refused it.
    Unavailable,
}

type Job = Box<dyn FnOnce(&RequestContext)>;

struct Opened {
    context: RequestContext,
    since: Instant,
    ready: Arc<AtomicBool>,
    waiting: Vec<Job>,
}

thread_local! {
    static OPENED: RefCell<HashMap<String, Opened>> = RefCell::default();
    static WORKER_FILTER: RefCell<Option<RequestContext>> = const { RefCell::new(None) };
    /// Stores wiped while Chromium had them open: nothing opens them again in this run, so
    /// nothing is written back before quit or the next launch deletes the folder.
    static RETIRED: RefCell<HashSet<String>> = RefCell::default();
    static ROOT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

wrap_request_context_handler! {
    struct StoreHandler {
        store: String,
        ready: Arc<AtomicBool>,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, _context: Option<&mut RequestContext>) {
            self.ready.store(true, Ordering::Relaxed);
        }

        // Requests without a page, as a service worker's; on CEF's IO thread.
        fn resource_request_handler(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _is_navigation: i32, is_download: i32, _request_initiator: Option<&CefString>, _disable_default_handling: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            let profile = filter::workers_of(&self.store);
            Some(filter::TarnFilter::of(None, profile, self.store.clone(), false, (is_download == 1).then_some(None), request.as_deref()))
        }
    }
}

fn listed(root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(root.join(WIPED)).unwrap_or_default();
    text.lines().filter(|l| *l == "Default" || valid(l)).map(str::to_owned).collect()
}

fn list(root: &Path, folders: &[String]) {
    let file = root.join(WIPED);
    let done = if folders.is_empty() { std::fs::remove_file(&file) } else { std::fs::write(&file, folders.join("\n") + "\n") };
    if let Err(e) = done
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("tarn: the list of Chromium data to delete could not be saved: {e}");
    }
}

fn gone(dir: &Path) -> bool {
    std::fs::remove_dir_all(dir).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |()| true)
}

/// Deletes the folders wiped while Chromium was using them; before Chromium starts.
fn sweep(root: &Path) {
    let folders = listed(root);
    if !folders.is_empty() {
        list(root, &folders.into_iter().filter(|f| !gone(&root.join(f))).collect::<Vec<_>>());
    }
}

/// Notes where Chromium's data lives and finishes earlier wipes; call before Chromium starts.
pub(super) fn prepare(root: &Path) {
    sweep(root);
    ROOT.set(Some(root.to_path_buf()));
}

/// Hands the global context's service workers to Shield's filter, once Chromium runs.
pub(super) fn filter_default_workers() {
    if let Some(mut global) = request_context_get_global_context() {
        let mut handler = StoreHandler::new(String::new(), Arc::default());
        WORKER_FILTER.set(request_context_cef_create_context_shared(Some(&mut global), Some(&mut handler)));
    }
}

/// Runs what waited for a store that has opened.
pub(super) fn run_waiting() {
    let ready: Vec<(RequestContext, Vec<Job>)> = OPENED.with_borrow_mut(|o| {
        o.values_mut()
            .filter(|s| !s.waiting.is_empty() && s.ready.load(Ordering::Relaxed))
            .map(|s| (s.context.clone(), std::mem::take(&mut s.waiting)))
            .collect()
    });
    for (context, jobs) in ready {
        jobs.into_iter().for_each(|job| job(&context));
    }
}

/// Opens the store unless it is open; Chromium reports it ready in a later `pump`.
fn open(store: &str) -> Readiness {
    if !STARTED.load(Ordering::Relaxed) || RETIRED.with_borrow(|r| r.contains(store)) {
        return Readiness::Unavailable;
    }
    if store.is_empty() {
        return Readiness::Ready;
    }
    let known = OPENED.with_borrow(|o| o.get(store).map(|s| (s.ready.load(Ordering::Relaxed), s.since)));
    if let Some((ready, since)) = known {
        return match ready {
            true => Readiness::Ready,
            false if since.elapsed() < OPENS_WITHIN => Readiness::Opening,
            false => Readiness::Unavailable,
        };
    }
    let Some(dir) = ROOT.with_borrow(|r| r.as_ref().map(|r| r.join(store))).filter(|dir| runtime::lock_profile(dir)) else { return Readiness::Unavailable };
    let ready = Arc::new(AtomicBool::new(false));
    let settings = RequestContextSettings { cache_path: CefString::from(dir.to_string_lossy().as_ref()), persist_session_cookies: 0, ..Default::default() };
    let mut handler = StoreHandler::new(store.to_owned(), ready.clone());
    let Some(context) = request_context_create_context(Some(&settings), Some(&mut handler)) else { return Readiness::Unavailable };
    OPENED.with_borrow_mut(|o| o.insert(store.to_owned(), Opened { context, since: Instant::now(), ready, waiting: Vec::new() }));
    Readiness::Opening
}

/// The live context of a store Chromium has open.
pub(super) fn context(store: &str) -> Option<RequestContext> {
    if !STARTED.load(Ordering::Relaxed) {
        return None;
    }
    if store.is_empty() { request_context_get_global_context() } else { OPENED.with_borrow(|o| o.get(store).map(|s| s.context.clone())) }
}

/// Whether pages of `seat` can open now, opening its store if needed. Never before `set_shield`.
pub fn readiness(seat: &Seat) -> Readiness {
    if has_shield(seat) { open(&seat.store) } else { Readiness::Unavailable }
}

/// Gives the profile's Chromium requests its Shield choices and certificate exceptions; every one
/// is refused until the first call. Chromium forgets the certificates it was told to continue
/// past, so a site moved to Lockdown keeps no such connection.
pub fn set_shield(seat: &Seat, shield: Shield, exceptions: crate::cert::Exceptions) {
    filter::set_shield_for(&seat.profile, shield);
    filter::set_cert_exceptions_for(&seat.profile, Some(exceptions));
    filter::claim_workers(&seat.store, &seat.profile);
    clear_cert_decisions(seat);
}

/// The network rules of the profile's Tarn extensions, one list per install, already limited to the
/// hosts each holds grants for.
pub fn set_extension_rules(seat: &Seat, lists: &[String]) {
    filter::set_extension_rules_for(&seat.profile, lists);
}

/// Whether the profile has used Chromium in this run, so changes to its Shield must reach it.
pub fn has_shield(seat: &Seat) -> bool {
    filter::shield_for(&seat.profile).is_some()
}

/// Requests blocked since the last call, by `Seat::profile` and the host of the page that made them.
pub fn take_blocked() -> BTreeMap<(String, String), i64> {
    filter::take_blocked_by_profile()
}

/// Chromium forgets every certificate it was told to continue past in the seat's store, and the
/// connections made with them, so an exception the user removed, or a site moved to Lockdown,
/// asks again.
pub fn clear_cert_decisions(seat: &Seat) {
    if let Some(context) = context(&seat.store) {
        context.clear_certificate_exceptions(None);
        context.close_all_connections(Some(&mut runtime::ignored()));
        view::forget_continued(&seat.store);
    }
}

/// Runs `job` with the seat's cookie jar once its store is open, or with `None` at once where the
/// store cannot open in this run.
fn with_jar(seat: &Seat, job: impl FnOnce(Option<CookieManager>) + 'static) {
    match open(&seat.store) {
        Readiness::Ready => job(context(&seat.store).and_then(|c| c.cookie_manager(None))),
        Readiness::Opening => OPENED.with_borrow_mut(|o| {
            if let Some(opened) = o.get_mut(&seat.store) {
                opened.waiting.push(Box::new(move |context: &RequestContext| job(context.cookie_manager(None))));
            }
        }),
        Readiness::Unavailable => job(None),
    }
}

/// The cookies of the seat's jar, for an extension's `cookies` calls; none where it cannot be read.
pub fn cookies(seat: &Seat, done: impl FnOnce(Vec<crate::cookies::Cookie>) + 'static) {
    with_jar(seat, |jar| jar::visit(jar, HashSet::new(), |found| done(found.unwrap_or_default())));
}

pub fn set_cookie(seat: &Seat, cookie: crate::cookies::Cookie) {
    with_jar(seat, move |jar| {
        if let Some(jar) = jar {
            jar.set_cookie(Some(&jar::url(&cookie)), Some(&jar::to_cef(&cookie)), None);
        }
    });
}

pub fn delete_cookie(seat: &Seat, cookie: &crate::cookies::Cookie) {
    let gone = HashSet::from([cookie.key()]);
    with_jar(seat, |jar| jar::visit(jar, gone, |_| {}));
}

/// Writes cookies from another browser into the seat's jar under the same rules as
/// `DataStore::import_cookies`: what Tarn already holds wins.
pub fn import_cookies(seat: &Seat, cookies: Vec<crate::cookies::Cookie>, now: i64) {
    with_jar(seat, move |manager| {
        jar::visit(manager.clone(), HashSet::new(), move |existing| {
            let (Some(existing), Some(manager)) = (existing, manager) else { return };
            for cookie in crate::cookies::admit_imported(cookies, &existing, now).0 {
                manager.set_cookie(Some(&jar::url(&cookie)), Some(&jar::to_cef(&cookie)), None);
            }
        });
    });
}

/// Forgets a profile that was deleted, reset or moved to Lockdown: its Shield choices, so its
/// requests are refused, and with `wipe` everything its store keeps. The shell drops the store's
/// pages first. A store Chromium has not opened loses its folder now; an open one is emptied, stays
/// closed for the rest of the run, and its folder goes once Chromium has shut down at quit, or else
/// before it next starts.
pub fn forget(seat: &Seat, wipe: bool) {
    filter::drop_shield(&seat.profile);
    filter::set_cert_exceptions_for(&seat.profile, None);
    filter::set_extension_rules_for(&seat.profile, &[]);
    filter::release_workers(&seat.profile);
    let Some(root) = ROOT.with_borrow(Clone::clone).filter(|_| wipe) else { return };
    let name = folder(&seat.store).to_owned();
    let dir = root.join(&name);
    let live = context(&seat.store);
    if live.is_none() && gone(&dir) {
        return;
    }
    let mut folders = listed(&root);
    if !folders.contains(&name) {
        folders.push(name);
        list(&root, &folders);
    }
    RETIRED.with_borrow_mut(|r| r.insert(seat.store.clone()));
    downloads::quit(&seat.store);
    if let Some(context) = live {
        if let Some(cookies) = context.cookie_manager(None) {
            cookies.delete_cookies(None, None, None);
        }
        context.clear_http_cache(Some(&mut runtime::ignored()));
        context.clear_http_auth_credentials(Some(&mut runtime::ignored()));
        clear_cert_decisions(seat);
    }
    OPENED.with_borrow_mut(|o| o.remove(&seat.store));
    for kept in STORAGE {
        gone(&dir.join(kept));
    }
}

wrap_completion_callback! {
    struct Flushed {
        left: Rc<Cell<usize>>,
    }

    impl CompletionCallback {
        fn on_complete(&self) {
            self.left.set(self.left.get().saturating_sub(1));
        }
    }
}

/// For quit: every open store that was not wiped writes its cookies to disk; the count falls to 0
/// as they finish.
pub(super) fn flush_cookies() -> Rc<Cell<usize>> {
    let left = Rc::new(Cell::new(0));
    let default = request_context_get_global_context().filter(|_| !RETIRED.with_borrow(|r| r.contains("")));
    let opened: Vec<RequestContext> = OPENED.with_borrow(|o| o.values().filter(|s| s.ready.load(Ordering::Relaxed)).map(|s| s.context.clone()).collect());
    for jar in default.into_iter().chain(opened).filter_map(|c| c.cookie_manager(None)) {
        left.set(left.get() + 1);
        if jar.flush_store(Some(&mut Flushed::new(left.clone()))) == 0 {
            left.set(left.get() - 1);
        }
    }
    left
}

/// Once CEF has shut down, nothing writes to a wiped store's folder any more.
pub(super) fn sweep_at_quit() {
    if let Some(root) = ROOT.with_borrow(Clone::clone) {
        sweep(&root);
    }
}

/// Lets go of every store's context, before CEF shuts down.
pub(super) fn close() {
    OPENED.with_borrow_mut(HashMap::clear);
    WORKER_FILTER.take();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_is_empty_for_the_default_store_and_named_after_any_other() {
        let seat = |own, store, default| Seat::new(own, store, default).map(|s| (s.profile, s.store));
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(seat("aa-1", "aa-1", "aa-1"), pair("", ""));
        assert_eq!(seat("bb-2", "bb-2", "aa-1"), pair("bb-2", "bb-2"));
        assert_eq!(seat("bb-2", "aa-1", "aa-1"), pair("bb-2", ""), "sharing the store keeps the profile's own Shield");
        assert_eq!(seat("aa-1", "aa-1", ""), pair("aa-1", "aa-1"), "nobody has `Default` once it was wiped");
        for bad in ["", "..", "a/b", "Default"] {
            assert_eq!(seat("aa-1", bad, "aa-1"), None, "{bad}");
            assert_eq!(seat(bad, "aa-1", "aa-1"), None, "{bad}");
        }
    }

    #[test]
    fn nothing_opens_before_the_profiles_shield_is_set() {
        let seat = Seat::new("cc-3", "cc-3", "").unwrap();
        assert_eq!(readiness(&seat), Readiness::Unavailable);
        assert!(!has_shield(&seat));
        let shield = Shield { site_for: Box::new(|_| nav_policy::Site::new(shield::ShieldLevel::Standard)), matcher: Default::default() };
        set_shield(&seat, shield, Default::default());
        assert!(has_shield(&seat));
        forget(&seat, false);
        assert!(!has_shield(&seat), "a forgotten profile's requests are refused");
    }

    #[test]
    fn a_wipe_deletes_the_store_only_and_an_unfinished_one_is_swept_at_launch() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for dir in ["Default/IndexedDB", "aa-1/Local Storage", "bb-2/Local Storage"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        prepare(root);
        forget(&Seat::new("aa-1", "aa-1", "").unwrap(), false);
        assert!(root.join("aa-1").exists(), "another profile still uses it");
        forget(&Seat::new("aa-1", "aa-1", "").unwrap(), true);
        assert!(!root.join("aa-1").exists() && root.join("bb-2").exists() && root.join("Default").exists());
        std::fs::write(root.join(WIPED), "Default\n..\nmissing/x\n").unwrap();
        prepare(root);
        assert!(!root.join("Default").exists() && root.join("bb-2").exists() && !root.join(WIPED).exists());
    }
}
