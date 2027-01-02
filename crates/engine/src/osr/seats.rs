// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One Chromium profile per Tarn data store. The store that had Chromium before there were several
//! keeps Chromium's global context and its `Default` folder; every other one gets a request
//! context of its own in a folder named after it. Shield, certificate exceptions and counters go
//! by profile, since profiles may share a store and still differ in all of them.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use super::plain::valid;
use super::*;
use crate::chromium::{jar, launch};
use crate::request_filter::Shield;

/// Folders whose data is to go, deleted at quit or before Chromium starts if they could not go at once.
const WIPED: &str = "Wiped";
/// Sites whose data is still to be cleared, a store's folder and an origin a line.
const OWED: &str = "Owed";
/// The same of a run that could not prepare the data, whose `OWED` another Tarn may be using.
const OWED_LATER: &str = "Owed later";
/// What a page can store, by its place in a Chromium profile; the cookies go through Chromium.
const STORAGE: [&str; 9] =
    ["Local Storage", "Session Storage", "IndexedDB", "Service Worker", "File System", "WebStorage", "databases", "blob_storage", "shared_proto_db"];
/// How long a new store may take to open before Tarn gives up on it for this run.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

fn folder(store: &str) -> &str {
    if store.is_empty() { "Default" } else { store }
}

/// What waits for a store to open; it gets nothing where the store never does.
type Job = Box<dyn FnOnce(Option<&RequestContext>)>;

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
    /// The YouTube script (S24) of each profile that has it on.
    static PAGE_SCRIPTS: RefCell<HashMap<String, String>> = RefCell::default();
    static ROOT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The same folder while it is not prepared: another Tarn may use it, so wipes are only noted.
    static UNPREPARED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// The stores and origins of `OWED`, and those of stores in memory.
    static OWES: RefCell<BTreeSet<(String, String)>> = RefCell::default();
    /// The stores being cleared, and what waits for its turn at each.
    static CLEARING: RefCell<HashMap<String, VecDeque<Turn>>> = RefCell::default();
}

wrap_request_context_handler! {
    struct StoreHandler {
        store: String,
        ready: Arc<AtomicBool>,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, context: Option<&mut RequestContext>) {
            self.ready.store(context.is_some_and(|c| launch::preferences_hold(c)), Ordering::Relaxed);
        }

        // Requests without a page, as a service worker's; on CEF's IO thread.
        fn resource_request_handler(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _is_navigation: i32, is_download: i32, _request_initiator: Option<&CefString>, _disable_default_handling: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            let profile = filter::workers_of(&self.store);
            Some(filter::TarnFilter::of(None, profile, self.store.clone(), (false, false), (is_download == 1).then_some(None), request.as_deref()))
        }
    }
}

fn listed(root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(root.join(WIPED)).unwrap_or_default();
    text.lines().filter(|l| *l == "Default" || valid(l)).map(str::to_owned).collect()
}

fn list(root: &Path, name: &str, lines: &[String]) -> bool {
    let file = root.join(name);
    let done = if lines.is_empty() { std::fs::remove_file(&file) } else { std::fs::write(&file, lines.join("\n") + "\n") };
    if let Err(e) = done
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("tarn: the list of Chromium data to delete could not be saved: {e}");
        return false;
    }
    true
}

/// Lists a store's folder for the next start to delete; whether it is listed.
fn mark(root: &Path, name: &str) -> bool {
    let mut folders = listed(root);
    folders.iter().any(|f| f == name) || {
        folders.push(name.to_owned());
        list(root, WIPED, &folders)
    }
}

fn gone(dir: &Path) -> bool {
    std::fs::remove_dir_all(dir).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |()| true)
}

fn missing(dir: &Path) -> bool {
    dir.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// Deletes the folders wiped while Chromium was using them; before Chromium starts.
fn sweep(root: &Path) {
    let folders = listed(root);
    if !folders.is_empty() {
        list(root, WIPED, &folders.into_iter().filter(|f| !gone(&root.join(f))).collect::<Vec<_>>());
    }
}

/// Notes where Chromium's data would live, until `prepare` has it.
pub(super) fn unprepared(root: &Path) {
    UNPREPARED.set(Some(root.to_path_buf()));
    OWES.with_borrow_mut(|owes| owes.extend(owed(root, OWED_LATER)));
}

fn owed(root: &Path, name: &str) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(root.join(name)).unwrap_or_default();
    let store = |folder: &str| if folder == "Default" { String::new() } else { folder.to_owned() };
    text.lines().filter_map(|l| l.split_once(' ')).map(|(folder, origin)| (store(folder), origin.to_owned())).collect()
}

/// Notes where Chromium's data lives and finishes earlier wipes; call before Chromium starts.
pub(super) fn prepare(root: &Path) {
    sweep(root);
    ROOT.set(Some(root.to_path_buf()));
    UNPREPARED.take();
    OWES.set(owed(root, OWED).into_iter().collect());
    let later = owed(root, OWED_LATER);
    if !later.is_empty() && owe(|owes| owes.extend(later)) {
        list(root, OWED_LATER, &[]);
    }
}

/// Changes what is owed, and keeps it for the next run, except of stores in memory; whether it is kept.
fn owe(change: impl FnOnce(&mut BTreeSet<(String, String)>)) -> bool {
    let lines: Vec<String> = OWES.with_borrow_mut(|owes| {
        change(owes);
        owes.iter().filter(|(store, _)| !downloads::in_memory(store)).map(|(store, origin)| format!("{} {origin}", folder(store))).collect()
    });
    let ready = ROOT.with_borrow(Clone::clone).map(|root| (root, OWED));
    ready.or_else(|| Some((UNPREPARED.with_borrow(Clone::clone)?, OWED_LATER))).is_none_or(|(root, name)| list(&root, name, &lines))
}

type Turn = Box<dyn FnOnce(Rc<Finally>)>;

/// Runs `turn` once no other turn of the store is under way; one ends when it lets go of what it gets.
fn in_turn(store: &str, turn: Turn) {
    let now = CLEARING.with_borrow_mut(|c| match c.get_mut(store) {
        Some(waiting) => {
            waiting.push_back(turn);
            None
        }
        None => {
            c.insert(store.to_owned(), VecDeque::new());
            Some(turn)
        }
    });
    if let Some(turn) = now {
        take_turn(store.to_owned(), turn);
    }
}

fn take_turn(store: String, turn: Turn) {
    turn(Rc::new(Finally(Cell::new(Some(Box::new(move || {
        let next = CLEARING.with_borrow_mut(|c| {
            let next = c.get_mut(&store).and_then(VecDeque::pop_front);
            if next.is_none() {
                c.remove(&store);
            }
            next
        });
        if let Some(next) = next {
            take_turn(store, next);
        }
    }))))));
}

/// Clears the storage the page's store owes through the page's `host`, then calls `then`. Pages
/// that start together take turns, so none deletes what the one before it has stored since.
pub(super) fn pay(page: &Rc<PageState>, host: &BrowserHost, then: impl FnOnce() + 'static) {
    let (waiting, host) = (page.clone(), host.clone());
    in_turn(
        &page.seat.store,
        Box::new(move |turn| {
            if waiting.browser.borrow().is_some() {
                clear_owed(&waiting, &host, move || {
                    then();
                    drop(turn);
                });
            }
        }),
    );
}

fn clear_owed(page: &PageState, host: &BrowserHost, then: impl FnOnce() + 'static) {
    let store = page.seat.store.clone();
    let origins: Vec<String> = OWES.with_borrow(|o| o.iter().filter(|(s, _)| *s == store).map(|(_, origin)| origin.clone()).collect());
    let then = Rc::new(Finally(Cell::new(Some(Box::new(then)))));
    if let Some(context) = context(&store).filter(|_| !origins.is_empty()) {
        let hosts: BTreeSet<String> = origins.iter().filter_map(|o| Url::parse(o).ok()?.host_str().map(str::to_owned)).collect();
        hosts.iter().for_each(|site| clear_network(&context, site, then.clone()));
    }
    for origin in origins {
        let params = serde_json::json!({ "origin": origin, "storageTypes": "all" });
        let (store, then) = (store.clone(), then.clone());
        call(host, &page.calls, "Storage.clearDataForOrigin", params, move |cleared| {
            if cleared.is_some() {
                owe(|owes| {
                    owes.remove(&(store, origin));
                });
            }
            drop(then);
        });
    }
}

/// Runs what it holds once its last owner lets go of it.
struct Finally(Cell<Option<Box<dyn FnOnce()>>>);

impl Drop for Finally {
    fn drop(&mut self) {
        if let Some(then) = self.0.take() {
            then();
        }
    }
}

pub fn clear_cache(seat: &Seat) {
    if let Some(context) = context(&seat.store) {
        context.clear_http_cache(Some(&mut shared::ignored()));
    }
}

/// Removes the cookies of `host`, its parent domains and its subdomains, and the HTTP cache, which
/// Chromium cannot clear per site.
fn clear_network(context: &RequestContext, host: &str, then: Rc<Finally>) {
    context.clear_http_cache(Some(&mut shared::ignored()));
    let (jar, host) = (context.cookie_manager(None), host.to_owned());
    jar::visit(jar.clone(), HashSet::new(), move |all| {
        let of_site = |c: &crate::cookies::Cookie| crate::view_policy::site_matches(&host, &c.domain) || crate::view_policy::site_matches(&c.domain, &host);
        let gone = all.unwrap_or_default().iter().filter(|c| of_site(c)).map(crate::cookies::Cookie::key).collect();
        jar::visit(jar, gone, move |_| drop(then));
    });
}

/// Removes what the seat's store keeps of `host`: the cookies of it, its parent domains and its
/// subdomains, the HTTP cache, and the storage of its origins on the default ports and of open
/// pages. Storage goes through an open page of the store. Without one, or where the site is
/// `left` and its pages, which the shell closes next, could write once more, it goes before the
/// store's next page loads, in a later run if need be.
pub fn clear_site(seat: &Seat, host: &str, left: bool, done: impl FnOnce() + 'static) {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let pages: Vec<Rc<PageState>> = PAGES.with_borrow(|p| p.values().filter(|p| p.seat.store == seat.store).cloned().collect());
    let same = |url: &Url| url.host_str().is_some_and(|h| h.trim_end_matches('.').eq_ignore_ascii_case(&host));
    let mut origins: BTreeSet<String> = pages.iter().filter_map(|p| p.url()).filter(same).filter_map(|u| serialized_origin(&u)).collect();
    origins.extend(["https", "http"].map(|scheme| format!("{scheme}://{host}")));
    owe(|owes| owes.extend(origins.into_iter().map(|origin| (seat.store.clone(), origin))));
    let through = pages.iter().filter(|_| !left).find_map(|p| Some((p, p.browser.borrow().as_ref()?.host()?)));
    if let Some((page, browser)) = through {
        return pay(page, &browser, done);
    }
    let then = Rc::new(Finally(Cell::new(Some(Box::new(done)))));
    if let Some(context) = context(&seat.store) {
        clear_network(&context, &host, then);
    }
}

/// Hands the global context's service workers to Shield's filter, once Chromium runs.
pub(super) fn filter_default_workers() {
    if let Some(mut global) = request_context_get_global_context() {
        let mut handler = StoreHandler::new(String::new(), Arc::default());
        WORKER_FILTER.set(request_context_cef_create_context_shared(Some(&mut global), Some(&mut handler)));
    }
}

/// Runs what waited for a store that has opened, or took too long to.
pub(super) fn run_waiting() {
    let over: Vec<(Option<RequestContext>, Vec<Job>)> = OPENED.with_borrow_mut(|o| {
        o.values_mut()
            .filter(|s| !s.waiting.is_empty() && (s.ready.load(Ordering::Relaxed) || s.since.elapsed() >= OPENS_WITHIN))
            .map(|s| (s.ready.load(Ordering::Relaxed).then(|| s.context.clone()), std::mem::take(&mut s.waiting)))
            .collect()
    });
    for (context, jobs) in over {
        jobs.into_iter().for_each(|job| job(context.as_ref()));
    }
}

/// Answers what still waits for stores nothing opens any more.
fn give_up(stores: impl IntoIterator<Item = Opened>) {
    stores.into_iter().flat_map(|s| s.waiting).for_each(|job| job(None));
}

/// Where Chromium keeps the store, empty for one in memory; `None` before Chromium started.
fn cache_path(store: &str) -> Option<PathBuf> {
    if downloads::in_memory(store) { Some(PathBuf::new()) } else { ROOT.with_borrow(|r| r.as_ref().map(|r| r.join(store))) }
}

/// Opens the store unless it is open; Chromium reports it ready in a later `pump`.
fn open(store: &str) -> Readiness {
    if !STARTED.load(Ordering::Relaxed) || RETIRED.with_borrow(|r| r.contains(store)) {
        return Readiness::Unavailable;
    }
    if store.is_empty() {
        let held = request_context_get_global_context().is_some_and(|c| launch::preferences_hold(&c));
        return if held { Readiness::Ready } else { Readiness::Unavailable };
    }
    let known = OPENED.with_borrow(|o| o.get(store).map(|s| (s.ready.load(Ordering::Relaxed), s.since)));
    if let Some((ready, since)) = known {
        return match ready {
            true => Readiness::Ready,
            false if since.elapsed() < OPENS_WITHIN => Readiness::Opening,
            false => Readiness::Unavailable,
        };
    }
    let Some(cache) = cache_path(store).filter(|dir| dir.as_os_str().is_empty() || launch::lock_profile(dir)) else { return Readiness::Unavailable };
    let ready = Arc::new(AtomicBool::new(false));
    let settings = RequestContextSettings { cache_path: CefString::from(cache.to_string_lossy().as_ref()), persist_session_cookies: 0, ..Default::default() };
    let mut handler = StoreHandler::new(store.to_owned(), ready.clone());
    let Some(context) = request_context_create_context(Some(&settings), Some(&mut handler)) else { return Readiness::Unavailable };
    OPENED.with_borrow_mut(|o| o.insert(store.to_owned(), Opened { context, since: Instant::now(), ready, waiting: Vec::new() }));
    wake_after(OPENS_WITHIN);
    Readiness::Opening
}

/// The live context of a store Chromium has open.
pub(super) fn context(store: &str) -> Option<RequestContext> {
    if !STARTED.load(Ordering::Relaxed) {
        return None;
    }
    if store.is_empty() { request_context_get_global_context() } else { OPENED.with_borrow(|o| o.get(store).map(|s| s.context.clone())) }
}

/// Gives the profile's pages, open ones from their next document on, the YouTube script (S24), or
/// takes it from them.
pub fn set_page_script(seat: &Seat, script: Option<&str>) {
    PAGE_SCRIPTS.with_borrow_mut(|s| match script {
        Some(script) => s.insert(seat.profile.clone(), script.to_owned()),
        None => s.remove(&seat.profile),
    });
    let pages: Vec<Rc<PageState>> = PAGES.with_borrow(|p| p.values().filter(|p| p.seat.profile == seat.profile).cloned().collect());
    pages.iter().for_each(|page| page.sync_page_script());
}

pub(super) fn page_script(profile: &str) -> Option<String> {
    PAGE_SCRIPTS.with_borrow(|s| s.get(profile).cloned())
}

/// Whether pages of `seat` can open now, opening its store if needed. Never before `set_shield`,
/// nor while the filter lists of this start are still being read.
pub fn readiness(seat: &Seat) -> Readiness {
    with_lists(if has_shield(seat) { open(&seat.store) } else { Readiness::Unavailable })
}

fn with_lists(store: Readiness) -> Readiness {
    match store {
        Readiness::Ready if crate::filter_matcher_held() => Readiness::Opening,
        readiness => readiness,
    }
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
        context.close_all_connections(Some(&mut shared::ignored()));
        shared::forget_continued(&seat.store);
    }
}

/// Runs `job` with the seat's cookie jar once its store is open, or with `None` at once where the
/// store cannot open in this run.
fn with_jar(seat: &Seat, job: impl FnOnce(Option<CookieManager>) + 'static) {
    match open(&seat.store) {
        Readiness::Ready => job(context(&seat.store).and_then(|c| c.cookie_manager(None))),
        Readiness::Opening => OPENED.with_borrow_mut(|o| {
            if let Some(opened) = o.get_mut(&seat.store) {
                opened.waiting.push(Box::new(move |context: Option<&RequestContext>| job(context.and_then(|c| c.cookie_manager(None)))));
            }
        }),
        Readiness::Unavailable => job(None),
    }
}

/// The cookies of the seat's jar, for an extension's `cookies` calls; none where it cannot be read.
pub fn cookies(seat: &Seat, done: impl FnOnce(Vec<crate::cookies::Cookie>) + 'static) {
    with_jar(seat, |jar| jar::visit(jar, HashSet::new(), |found| done(found.unwrap_or_default())));
}

/// `done` gets whether Chromium took the cookie.
pub fn set_cookie(seat: &Seat, cookie: crate::cookies::Cookie, done: impl FnOnce(bool) + 'static) {
    with_jar(seat, move |jar| done(jar.is_some_and(|jar| jar.set_cookie(Some(&jar::url(&cookie)), Some(&jar::to_cef(&cookie)), None) == 1)));
}

pub fn delete_cookie(seat: &Seat, cookie: &crate::cookies::Cookie, done: impl FnOnce() + 'static) {
    let gone = HashSet::from([cookie.key()]);
    with_jar(seat, |jar| jar::visit(jar, gone, |_| done()));
}

/// Writes cookies from another browser into the seat's jar under the same rules as
/// `DataStore::import_cookies`: what Tarn already holds wins. `done` gets how many were written and
/// how many refused.
pub fn import_cookies(seat: &Seat, cookies: Vec<crate::cookies::Cookie>, now: i64, done: impl FnOnce(usize, usize) + 'static) {
    with_jar(seat, move |manager| {
        jar::visit(manager.clone(), HashSet::new(), move |existing| {
            let (Some(existing), Some(manager)) = (existing, manager) else { return done(0, cookies.len()) };
            let (admitted, refused) = crate::cookies::admit_imported(cookies, &existing, now);
            let written = |cookie: &&crate::cookies::Cookie| manager.set_cookie(Some(&jar::url(cookie)), Some(&jar::to_cef(cookie)), None) == 1;
            let count = admitted.iter().filter(written).count();
            done(count, refused + admitted.len() - count);
        });
    });
}

/// Forgets a profile that was deleted, reset or moved to Lockdown: its Shield choices, so its
/// requests are refused, and with `wipe` everything its store keeps. The shell drops the store's
/// pages first. A store Chromium has not opened loses its folder now; an open one is emptied, stays
/// closed for the rest of the run, and its folder goes once Chromium has shut down at quit, or else
/// before it next starts. So does one whose data could not be prepared in this run. False where
/// what the store keeps could be neither deleted nor noted for the next start.
pub fn forget(seat: &Seat, wipe: bool) -> bool {
    PAGE_SCRIPTS.with_borrow_mut(|s| s.remove(&seat.profile));
    filter::drop_shield(&seat.profile);
    filter::set_cert_exceptions_for(&seat.profile, None);
    filter::set_extension_rules_for(&seat.profile, &[]);
    filter::release_workers(&seat.profile);
    if !wipe {
        return true;
    }
    let name = folder(&seat.store);
    let Some(root) = ROOT.with_borrow(Clone::clone) else {
        let kept = UNPREPARED.with_borrow(Clone::clone).filter(|root| !downloads::in_memory(&seat.store) && !missing(&root.join(name)));
        return kept.is_none_or(|root| mark(&root, name));
    };
    if downloads::in_memory(&seat.store) {
        owe(|owes| owes.retain(|(store, _)| *store != seat.store));
        empty(seat, context(&seat.store));
        return true;
    }
    let dir = root.join(name);
    let live = context(&seat.store);
    owe(|owes| owes.retain(|(store, _)| *store != seat.store));
    if live.is_none() && gone(&dir) {
        return true;
    }
    let marked = mark(&root, name);
    empty(seat, live);
    for kept in STORAGE {
        gone(&dir.join(kept));
    }
    marked
}

/// Ends the store for the rest of the run, with its downloads, cookies, cache and sign-ins.
fn empty(seat: &Seat, live: Option<RequestContext>) {
    RETIRED.with_borrow_mut(|r| r.insert(seat.store.clone()));
    downloads::quit(&seat.store);
    if let Some(context) = live {
        if let Some(cookies) = context.cookie_manager(None) {
            cookies.delete_cookies(None, None, None);
        }
        context.clear_http_cache(Some(&mut shared::ignored()));
        context.clear_http_auth_credentials(Some(&mut shared::ignored()));
        clear_cert_decisions(seat);
    }
    give_up(OPENED.with_borrow_mut(|o| o.remove(&seat.store)));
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
    give_up(OPENED.take().into_values());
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
    fn pages_no_one_sees_wait_for_the_filter_lists_too() {
        let _hold = crate::hold_for_filter_lists();
        assert_eq!(with_lists(Readiness::Ready), Readiness::Opening);
        assert_eq!(with_lists(Readiness::Unavailable), Readiness::Unavailable);
        crate::release_filter_matcher();
        assert_eq!(with_lists(Readiness::Ready), Readiness::Ready, "without the page being shown");
    }

    #[test]
    fn a_seat_in_memory_has_no_folder_and_stays_closed_once_forgotten() {
        let root = tempfile::tempdir().unwrap();
        prepare(root.path());
        let (seat, other) = (Seat::in_memory(), Seat::in_memory());
        assert!(seat.store != other.store && seat.profile == seat.store && downloads::in_memory(&seat.store));
        assert!(["", "aa-1", "p:aa-1"].iter().all(|kept| !downloads::in_memory(kept)));
        assert_eq!(cache_path(&seat.store), Some(PathBuf::new()));
        assert_eq!(cache_path("aa-1"), Some(root.path().join("aa-1")));
        assert_eq!(Seat::new(&seat.store, &seat.store, ""), None, "no profile on disk can name one");
        forget(&seat, true);
        assert!(RETIRED.with_borrow(|r| r.contains(&seat.store) && !r.contains(&other.store)));
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_site_cleared_without_a_page_is_owed_across_runs_and_never_named_for_a_store_in_memory() {
        let root = tempfile::tempdir().unwrap();
        prepare(root.path());
        let (kept, memory) = (Seat::new("aa-1", "aa-1", "").unwrap(), Seat::in_memory());
        let owed = |seat: &Seat| OWES.with_borrow(|o| o.iter().filter(|(s, _)| *s == seat.store).map(|(_, origin)| origin.clone()).collect::<Vec<_>>());
        let cleared = Rc::new(Cell::new(0));
        for seat in [&kept, &memory] {
            let cleared = cleared.clone();
            clear_site(seat, "Shop.Test.", true, move || cleared.set(cleared.get() + 1));
        }
        assert_eq!(cleared.get(), 2, "nothing is open, so nothing is waited for");
        assert_eq!(owed(&memory), ["http://shop.test", "https://shop.test"]);
        let file = std::fs::read_to_string(root.path().join(OWED)).unwrap();
        assert_eq!(file, "aa-1 http://shop.test\naa-1 https://shop.test\n");
        OWES.take();
        prepare(root.path());
        assert_eq!((owed(&kept).len(), owed(&memory).len()), (2, 0));
        forget(&kept, true);
        assert!(owed(&kept).is_empty() && !root.path().join(OWED).exists(), "a wiped store owes nothing");
    }

    #[test]
    fn a_site_cleared_while_the_data_is_not_ready_is_owed_at_the_next_start() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::create_dir_all(root.join("Lock")).unwrap();
        std::fs::write(root.join(OWED), "bb-2 https://old.test\n").unwrap();
        let clear = |host| {
            OWES.take();
            assert_eq!(super::super::prepare(root), Err(NoStart::NoData));
            clear_site(&Seat::new("aa-1", "aa-1", "").unwrap(), host, false, || {});
            clear_site(&Seat::in_memory(), host, false, || {});
        };
        clear("one.test");
        clear("two.test");
        assert_eq!(std::fs::read_to_string(root.join(OWED)).unwrap(), "bb-2 https://old.test\n", "another Tarn may be using it");
        OWES.take();
        prepare(root);
        let kept = std::fs::read_to_string(root.join(OWED)).unwrap();
        assert_eq!(kept, "aa-1 http://one.test\naa-1 http://two.test\naa-1 https://one.test\naa-1 https://two.test\nbb-2 https://old.test\n");
        assert!(OWES.with_borrow(BTreeSet::len) == 5 && !root.join(OWED_LATER).exists());
    }

    #[test]
    fn what_clears_one_store_takes_turns() {
        let ran = Rc::new(RefCell::new(Vec::new()));
        let turns = Rc::new(RefCell::new(Vec::new()));
        for (store, name) in [("a", 1), ("a", 2), ("a", 3), ("b", 4)] {
            let (ran, turns) = (ran.clone(), turns.clone());
            in_turn(
                store,
                Box::new(move |turn| {
                    ran.borrow_mut().push(name);
                    if name != 2 {
                        turns.borrow_mut().push(turn);
                    }
                }),
            );
        }
        assert_eq!(*ran.borrow(), [1, 4], "another store does not wait");
        let first = turns.borrow_mut().remove(0);
        drop(first);
        assert_eq!(*ran.borrow(), [1, 4, 2, 3], "a page that closed while it waited holds nobody up");
        turns.take();
        assert!(CLEARING.with_borrow(HashMap::is_empty));
    }

    #[test]
    fn a_store_forgotten_while_the_data_is_not_ready_goes_at_the_next_start() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for dir in ["Default/IndexedDB", "aa-1/Local Storage", "bb-2/Local Storage", "Lock"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        assert_eq!(super::super::prepare(root), Err(NoStart::NoData));
        let seat = |store| Seat::new(store, store, "cc-3").unwrap();
        assert!(forget(&seat("bb-2"), false) && forget(&seat("dd-4"), true) && forget(&Seat::in_memory(), true));
        assert!(listed(root).is_empty(), "shared, never used or kept in memory");
        for _ in 0..2 {
            assert!(forget(&seat("aa-1"), true) && forget(&seat("cc-3"), true));
        }
        assert_eq!(listed(root), ["aa-1", "Default"]);
        assert!(root.join("aa-1/Local Storage").exists(), "another Tarn may have it open");
        std::fs::remove_dir(root.join("Lock")).unwrap();
        prepare(root);
        assert!(!root.join("aa-1").exists() && !root.join("Default").exists() && root.join("bb-2/Local Storage").exists());
        assert!(!root.join(WIPED).exists());
    }

    #[test]
    fn a_store_that_can_be_neither_deleted_nor_listed_is_reported() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for dir in ["aa-1", "Lock", WIPED] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        assert!(super::super::prepare(root).is_err());
        assert!(!forget(&Seat::new("aa-1", "aa-1", "").unwrap(), true));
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
