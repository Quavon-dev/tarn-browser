// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use browser_core::site::{Sets, SiteRules};
use engine::cookies::{Cookie, SameSite};
use engine::downloads::{flagged_source, folder_for, free_path, sanitize_filename, sorted_dir};
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures_channel::oneshot;
use futures_util::StreamExt;
use serde_json::json;
use shield::ShieldLevel;
use shield::domains::DomainSet;
use url::Url;
use webkit6::glib;
use webkit6::prelude::*;
use webkit6::soup::{self, SameSitePolicy};
use webkit6::{CookiePersistentStorage, Download, NetworkSession, TLSErrorsPolicy, WebsiteData, WebsiteDataTypes, gio};

use crate::data::{self, StoreKey, Wipe};

pub const ORIGIN_XATTR: &str = "user.xdg.origin.url";

static ROUTE: Mutex<Option<UnboundedSender<(String, serde_json::Value)>>> = Mutex::new(None);

const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// The waits before each look for the processes closed private pages left behind.
const LEFT_BEHIND: [Duration; 3] = [Duration::from_millis(250), Duration::from_secs(1), Duration::from_secs(4)];

thread_local! {
    static SESSIONS: RefCell<HashMap<StoreKey, NetworkSession>> = RefCell::default();
    pub(super) static DOWNLOADS: RefCell<HashMap<String, Tracked>> = RefCell::default();
    static NEXT_DOWNLOAD: Cell<u64> = const { Cell::new(0) };
    /// The shell's request of each download an extension started, which its events carry.
    static ASKED: RefCell<HashMap<String, serde_json::Value>> = RefCell::default();
    /// The hidden views following an extension's download address, until it becomes a download.
    static FETCHES: RefCell<Vec<Fetch>> = RefCell::default();
}

/// A download the shell asked for: the extension's request or the failed entry it tries again,
/// which every report of it carries, and the name it asked for.
#[derive(Clone)]
pub struct Asked {
    marks: serde_json::Value,
    name: Option<String>,
}

struct Fetch {
    view: webkit6::WebView,
    tab: std::rc::Weak<super::State>,
    asked: Asked,
    https_only: bool,
}

pub(super) struct Tracked {
    download: Download,
    reported: Rc<Cell<bool>>,
    cancelling: Cell<bool>,
    held: Option<Held>,
}

struct Held {
    suggested: String,
    tab: Rc<str>,
    sort: bool,
}

pub fn cancel(id: &str) {
    if let Some(download) = DOWNLOADS.with_borrow(|d| d.get(id).filter(|t| !t.cancelling.replace(true)).map(|t| t.download.clone())) {
        download.cancel();
    }
}

pub fn keep(id: &str, keep: bool) {
    let held = DOWNLOADS.with_borrow_mut(|d| {
        let tracked = d.get_mut(id)?;
        if !keep {
            tracked.reported.set(true);
            let again = tracked.cancelling.replace(true);
            return d.remove(id).filter(|_| !again).map(|t| (t.download, None));
        }
        tracked.held.take().filter(|_| !tracked.cancelling.get()).map(|h| (tracked.download.clone(), Some(h)))
    });
    match held {
        Some((download, Some(held))) => place(&download, id, &held.tab, &held.suggested, held.sort),
        Some((download, None)) => download.cancel(),
        None => {}
    }
}

fn flagged(malware: Option<Arc<DomainSet>>, urls: [Option<Url>; 3]) -> Option<Url> {
    let sets = RefCell::new(Sets { malware: Some(malware?), ..Sets::default() });
    flagged_source(urls, |u| browser_core::site::site(ShieldLevel::Standard, &SiteRules::default(), &sets, u))
}

pub fn release(key: &StoreKey) {
    SESSIONS.with_borrow_mut(|sessions| sessions.remove(key));
}

pub fn acquire(key: &StoreKey) -> Option<NetworkSession> {
    if let Some(session) = SESSIONS.with_borrow(|sessions| sessions.get(key).cloned()) {
        return Some(session);
    }
    let session = open(key)?;
    SESSIONS.with_borrow_mut(|sessions| sessions.insert(key.clone(), session.clone()));
    Some(session)
}

pub fn clear(key: &StoreKey) {
    clear_then(key, || {});
}

pub fn wipe(wipe: Wipe) {
    wipe_then(wipe, || {});
}

pub fn wipe_then(wipe: Wipe, done: impl FnOnce() + Send + 'static) {
    let Wipe { key, remove } = wipe;
    let released = key.clone();
    clear_then(&key, move || {
        if let Some(uuid) = remove {
            release(&released);
            data::wipe(&data::root(), &uuid);
        }
        done();
    });
}

pub fn clear_then(key: &StoreKey, done: impl FnOnce() + Send + 'static) {
    let open = SESSIONS.with_borrow(|sessions| sessions.get(key).cloned());
    match (open.and_then(|s| s.website_data_manager()), key) {
        (Some(manager), _) => manager.clear(WebsiteDataTypes::all(), glib::TimeSpan::from_seconds(0), None::<&gio::Cancellable>, move |result| {
            if let Err(e) = result {
                eprintln!("tarn: website data was not cleared: {e}");
            }
            done();
        }),
        (None, StoreKey::Persistent(uuid)) => {
            data::wipe(&data::root(), uuid);
            done();
        }
        (None, StoreKey::Ephemeral(_) | StoreKey::Burner(_)) => done(),
    }
}

/// Removes every kind of stored data of `host` and the sites below it from the store, then reports
/// how many records went.
pub fn clear_site(key: &StoreKey, host: &str, done: impl FnOnce(usize) + 'static) {
    let Some(manager) = acquire(key).and_then(|s| s.website_data_manager()) else { return done(0) };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let remover = manager.clone();
    manager.fetch(WebsiteDataTypes::all(), None::<&gio::Cancellable>, move |records| {
        let records: Vec<WebsiteData> =
            records.unwrap_or_default().into_iter().filter(|r| r.name().is_some_and(|n| engine::view_policy::site_matches(&host, &n))).collect();
        if records.is_empty() {
            return done(0);
        }
        let (sender, removed) = futures_channel::oneshot::channel();
        let refs: Vec<&WebsiteData> = records.iter().collect();
        remover.remove(WebsiteDataTypes::all(), &refs, None::<&gio::Cancellable>, move |result| {
            if let Err(e) = result {
                eprintln!("tarn: site data was not cleared: {e}");
            }
            sender.send(()).ok();
        });
        let count = records.len();
        glib::MainContext::default().spawn_local(async move {
            removed.await.ok();
            done(count);
        });
    });
}

pub fn clear_cache(web: &webkit6::WebView) {
    clear_cache_in(webkit6::prelude::WebViewExt::network_session(web));
}

pub fn clear_cache_of(key: &StoreKey) {
    clear_cache_in(SESSIONS.with_borrow(|sessions| sessions.get(key).cloned()));
}

fn clear_cache_in(session: Option<NetworkSession>) {
    let Some(manager) = session.and_then(|s| s.website_data_manager()) else { return };
    manager.clear(WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE, glib::TimeSpan::from_seconds(0), None::<&gio::Cancellable>, |result| {
        if let Err(e) = result {
            eprintln!("tarn: the cache was not cleared: {e}");
        }
    });
}

/// Ends the processes of closed pages in a store kept in memory; its open pages and its data stay.
/// WebKitGTK would hold them for minutes, with what the pages left in them, for the next page of
/// their site. It takes a process in only some time after its page closed, so once is not enough,
/// and clearing the memory cache is what makes it let go of them.
pub fn end_closed_pages(session: NetworkSession) {
    if !session.is_ephemeral() {
        return;
    }
    glib::MainContext::default().spawn_local(async move {
        for wait in LEFT_BEHIND {
            glib::timeout_future(wait).await;
            if let Some(manager) = session.website_data_manager() {
                manager.clear(WebsiteDataTypes::MEMORY_CACHE, glib::TimeSpan::from_seconds(0), None::<&gio::Cancellable>, |_| {});
            }
        }
    });
}

fn open(key: &StoreKey) -> Option<NetworkSession> {
    let session = match key {
        StoreKey::Ephemeral(_) | StoreKey::Burner(_) => NetworkSession::new_ephemeral(),
        StoreKey::Persistent(uuid) => {
            let root = data::store_dir(&data::root(), uuid)?;
            let (data, cache) = (root.join("data"), root.join("cache"));
            if let Err(e) = create_private_dir(&data) {
                eprintln!("tarn: cannot create {}: {e}", data.display());
                return None;
            }
            let session = NetworkSession::new(data.to_str(), cache.to_str());
            if let Some(cookies) = session.cookie_manager() {
                cookies.set_persistent_storage(&data.join("cookies.sqlite").to_string_lossy(), CookiePersistentStorage::Sqlite);
            }
            session
        }
    };
    session.set_tls_errors_policy(TLSErrorsPolicy::Fail);
    session.set_persistent_credential_storage_enabled(false);
    session.connect_download_started(|_, download| super::adopt_download(download));
    Some(session)
}

pub fn from_soup(c: &mut soup::Cookie) -> Option<Cookie> {
    let domain = c.domain()?.to_string();
    Some(Cookie {
        name: c.name()?.to_string(),
        value: c.value().map(|v| v.to_string()).unwrap_or_default(),
        host_only: !domain.starts_with('.'),
        domain: domain.trim_start_matches('.').to_ascii_lowercase(),
        path: c.path().map(|p| p.to_string()).unwrap_or_else(|| "/".into()),
        secure: c.is_secure(),
        http_only: c.is_http_only(),
        same_site: match c.same_site_policy() {
            SameSitePolicy::None => SameSite::None,
            SameSitePolicy::Strict => SameSite::Strict,
            _ => SameSite::Lax,
        },
        expires: c.expires().map(|d| d.to_unix()),
        partitioned: false,
    })
}

/// An imported cookie as libsoup holds it; `SameSite=None` is refused, as on macOS.
pub fn to_soup(c: &Cookie) -> Option<soup::Cookie> {
    (c.same_site != SameSite::None).then(|| soup_cookie(c)).flatten()
}

/// `c` as libsoup holds it, `SameSite=None` only with `Secure`, as Chrome asks; none when libsoup
/// would not keep every attribute.
fn soup_cookie(c: &Cookie) -> Option<soup::Cookie> {
    if c.partitioned || (c.same_site == SameSite::None && !c.secure) {
        return None;
    }
    let domain = if c.host_only { c.domain.clone() } else { format!(".{}", c.domain) };
    let mut out = soup::Cookie::new(&c.name, &c.value, &domain, &c.path, -1);
    out.set_secure(c.secure);
    out.set_http_only(c.http_only);
    out.set_same_site_policy(match c.same_site {
        SameSite::None => SameSitePolicy::None,
        SameSite::Lax => SameSitePolicy::Lax,
        SameSite::Strict => SameSitePolicy::Strict,
    });
    if let Some(at) = c.expires {
        out.set_expires(&glib::DateTime::from_unix_utc(at).ok()?);
    }
    from_soup(&mut out).filter(|back| back == c).map(|_| out)
}

/// The profile's WebKitGTK jar, for an extension's `cookies` calls; empty when it cannot be read.
pub fn cookies(key: &StoreKey, done: impl FnOnce(Vec<Cookie>) + 'static) {
    let Some(manager) = acquire(key).and_then(|s| s.cookie_manager()) else { return done(Vec::new()) };
    manager.all_cookies(None::<&gio::Cancellable>, move |all| done(all.unwrap_or_default().into_iter().filter_map(|mut c| from_soup(&mut c)).collect()));
}

/// Writes one cookie into the profile's jar; `done` learns whether WebKitGTK took it.
pub fn set_cookie(key: &StoreKey, cookie: &Cookie, done: impl FnOnce(bool) + 'static) {
    let (Some(manager), Some(soup)) = (acquire(key).and_then(|s| s.cookie_manager()), soup_cookie(cookie)) else { return done(false) };
    manager.add_cookie(&soup, None::<&gio::Cancellable>, move |written| done(written.is_ok()));
}

pub fn delete_cookie(key: &StoreKey, cookie: &Cookie, done: impl FnOnce() + 'static) {
    let Some(manager) = acquire(key).and_then(|s| s.cookie_manager()) else { return done() };
    let domain = if cookie.host_only { cookie.domain.clone() } else { format!(".{}", cookie.domain) };
    let soup = soup::Cookie::new(&cookie.name, &cookie.value, &domain, &cookie.path, -1);
    manager.delete_cookie(&soup, None::<&gio::Cancellable>, move |_| done());
}

struct Tally {
    pending: usize,
    written: usize,
    refused: usize,
    done: Option<oneshot::Sender<(usize, usize)>>,
}

impl Tally {
    fn settle(&mut self, written: Option<bool>) {
        if let Some(written) = written {
            self.pending -= 1;
            if written { self.written += 1 } else { self.refused += 1 }
        }
        if self.pending == 0
            && let Some(done) = self.done.take()
        {
            done.send((self.written, self.refused)).ok();
        }
    }
}

pub fn import_cookies(key: &StoreKey, cookies: Vec<Cookie>, now: i64) -> oneshot::Receiver<(usize, usize)> {
    let (tx, rx) = oneshot::channel();
    let total = cookies.len();
    let manager = matches!(key, StoreKey::Persistent(_)).then(|| acquire(key)).flatten().and_then(|s| s.cookie_manager());
    let Some(manager) = manager else {
        tx.send((0, total)).ok();
        return rx;
    };
    let jar = manager.clone();
    manager.all_cookies(None::<&gio::Cancellable>, move |existing| {
        let Ok(existing) = existing else {
            tx.send((0, total)).ok();
            return;
        };
        let existing: Vec<Cookie> = existing.into_iter().filter_map(|mut c| from_soup(&mut c)).collect();
        let (valid, refused) = engine::cookies::admit_imported(cookies, &existing, now);
        let tally = Rc::new(RefCell::new(Tally { pending: valid.len(), written: 0, refused, done: Some(tx) }));
        tally.borrow_mut().settle(None);
        for cookie in &valid {
            let Some(soup) = to_soup(cookie) else {
                tally.borrow_mut().settle(Some(false));
                continue;
            };
            let tally = tally.clone();
            jar.add_cookie(&soup, None::<&gio::Cancellable>, move |result| tally.borrow_mut().settle(Some(result.is_ok())));
        }
    });
    rx
}

pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

pub fn downloads_dir() -> PathBuf {
    let platform = glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(|| glib::home_dir().join("Downloads"));
    engine::downloads::folder(Some(platform.clone())).unwrap_or(platform)
}

pub fn destination(dir: &Path, suggested: &str, sort: bool) -> PathBuf {
    let name = sanitize_filename(suggested);
    let dir = folder_for(&name).filter(|_| sort).and_then(|folder| sorted_dir(dir, folder)).unwrap_or_else(|| dir.to_owned());
    let saving: Vec<PathBuf> = DOWNLOADS.with_borrow(|d| d.values().filter_map(|t| t.download.destination()).map(|d| PathBuf::from(d.as_str())).collect());
    free_path(&dir, &name, |p| saving.iter().any(|s| s == p))
}

pub fn mark_origin(path: &Path, url: &str) -> bool {
    xattr::set(path, ORIGIN_XATTR, url.as_bytes()).is_ok()
}

pub trait DownloadSink {
    fn tab(&self) -> String;
    fn admit_download(&self, now: Instant) -> bool;
    fn showed_page(&self) -> bool;
    fn sort_downloads(&self) -> bool;
    fn page(&self) -> Option<Url>;
    fn malware(&self) -> Option<Arc<DomainSet>>;
}

fn place(download: &Download, id: &str, tab: &str, suggested: &str, sort: bool) {
    let dir = downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        report(tab, json!({ "id": id, "state": "failed", "name": suggested, "message": e.to_string() }));
        let pending = DOWNLOADS.with_borrow_mut(|d| d.remove(id)).map(|t| {
            t.reported.set(true);
            t.cancelling.get()
        });
        if pending != Some(true) {
            download.cancel();
        }
        return;
    }
    let path = destination(&dir, suggested, sort);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    download.set_destination(&path.to_string_lossy());
    let retry = retry(download).map(String::from);
    report(tab, json!({ "id": id, "state": "started", "name": name, "path": path, "pausable": false, "retry": retry }));
}

pub fn route() -> UnboundedReceiver<(String, serde_json::Value)> {
    let (sender, receiver) = futures_channel::mpsc::unbounded();
    *ROUTE.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
    receiver
}

/// As `route`, on GTK's thread.
pub fn listen(heard: impl Fn(String, serde_json::Value) + 'static) {
    let mut reports = route();
    glib::MainContext::default().spawn_local(async move {
        while let Some((tab, data)) = reports.next().await {
            heard(tab, data);
        }
    });
}

fn report(tab: &str, mut data: serde_json::Value) {
    let id = data["id"].as_str().unwrap_or_default().to_owned();
    let ended = matches!(data["state"].as_str(), Some("finished" | "failed"));
    let marks = ASKED.with_borrow_mut(|a| {
        let marks = if ended { a.remove(&id) } else { a.get(&id).cloned() };
        // Only the first report may close the tab: the store gives a later tab the same id.
        if let Some(kept) = a.get_mut(&id).and_then(|m| m.as_object_mut()) {
            kept.remove("only");
        }
        marks
    });
    if let Some(marks) = marks {
        mark(&mut data, &marks);
    }
    if let Some(route) = ROUTE.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        route.unbounded_send((tab.to_owned(), data)).ok();
    }
}

fn mark(data: &mut serde_json::Value, marks: &serde_json::Value) {
    for (key, value) in marks.as_object().into_iter().flatten() {
        data[key] = value.clone();
    }
}

/// Reports a page's download that was refused before it had an id, which no list shows.
/// `only`: the load of a tab that never showed a page.
pub fn refuse(tab: &str, message: &str, only: bool) {
    report(tab, json!({ "id": "", "state": "failed", "message": message, "only": only }));
}

fn next_id() -> String {
    NEXT_DOWNLOAD.with(|n| {
        n.set(n.get() + 1);
        n.get().to_string()
    })
}

pub fn report_saved(tab: &str, url: &str, path: &Path, saved: Result<(), String>) {
    let (id, name) = (next_id(), path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    report(
        tab,
        match saved {
            Ok(()) => json!({ "id": id, "state": "finished", "name": name, "path": path, "url": url }),
            Err(message) => json!({ "id": id, "state": "failed", "name": name, "message": message }),
        },
    );
}

pub fn track(download: &Download, sink: &dyn DownloadSink, asked: Option<Asked>, name: Option<String>) {
    if !sink.admit_download(Instant::now()) {
        download.cancel();
        match asked {
            Some(asked) => fail_asked(&sink.tab(), &asked, "Too many downloads at once."),
            None => refuse(&sink.tab(), engine::downloads::TOO_MANY, !sink.showed_page()),
        }
        return;
    }
    download.set_allow_overwrite(false);
    let id = next_id();
    let name = name.or_else(|| asked.as_ref().and_then(|a| a.name.clone()));
    let marks = asked.map_or_else(|| json!({ "only": !sink.showed_page() }), |a| a.marks);
    ASKED.with_borrow_mut(|a| a.insert(id.clone(), marks));
    let reported = Rc::new(Cell::new(false));
    DOWNLOADS
        .with_borrow_mut(|d| d.insert(id.clone(), Tracked { download: download.clone(), reported: reported.clone(), cancelling: Cell::default(), held: None }));
    let tab: Rc<str> = sink.tab().into();
    let sort = sink.sort_downloads();
    let (page, malware) = (sink.page(), sink.malware());
    let (named, named_id) = (tab.clone(), id.clone());
    download.connect_decide_destination(move |download, suggested| {
        let id = &named_id;
        let suggested = name.as_deref().unwrap_or(suggested);
        let uri = |u: Option<glib::GString>| u.and_then(|u| Url::parse(&u).ok());
        let urls = [uri(download.request().and_then(|r| r.uri())), uri(download.response().and_then(|r| r.uri())), page.clone()];
        let Some(from) = flagged(malware.clone(), urls) else {
            place(download, id, &named, suggested, sort);
            return true;
        };
        let name = sanitize_filename(suggested);
        let held = Held { suggested: suggested.to_owned(), tab: named.clone(), sort };
        DOWNLOADS.with_borrow_mut(|d| d.get_mut(id).map(|t| t.held = Some(held)));
        report(&named, json!({ "id": id, "state": "started", "name": name, "pausable": false }));
        report(
            &named,
            json!({ "id": id, "state": "flagged", "name": name, "host": from.host_str().unwrap_or_default(), "origin": from.origin().ascii_serialization() }),
        );
        true
    });
    let (progress, progress_id) = (tab.clone(), id.clone());
    let last = Cell::new(None::<Instant>);
    download.connect_received_data(move |download, _| {
        let now = Instant::now();
        if last.get().is_some_and(|t| now.duration_since(t) < PROGRESS_EVERY) {
            return;
        }
        last.set(Some(now));
        let total = download.response().map(|r| r.content_length()).filter(|n| *n > 0);
        report(&progress, json!({ "id": progress_id, "state": "progress", "done": download.received_data_length(), "total": total }));
    });
    let (finished, finished_id) = (tab.clone(), id.clone());
    download.connect_finished(move |download| {
        let Some(tracked) = DOWNLOADS.with_borrow_mut(|d| d.remove(&finished_id)) else { return };
        let Some(path) = download.destination().map(|d| PathBuf::from(d.as_str())) else { return };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if tracked.cancelling.get() {
            tracked.reported.set(true);
            std::fs::remove_file(&path).ok();
            return report(
                &finished,
                json!({ "id": finished_id, "state": "failed", "cancelled": true, "name": name, "message": "The download was cancelled." }),
            );
        }
        let url = download.request().and_then(|r| r.uri()).map(|u| super::policy::without_credentials(&u)).unwrap_or_default();
        let quarantined = mark_origin(&path, &url);
        report(&finished, json!({ "id": finished_id, "state": "finished", "name": name, "path": path, "url": url, "quarantined": quarantined }));
    });
    download.connect_failed(move |download, error| {
        DOWNLOADS.with_borrow_mut(|d| d.remove(&id));
        if reported.replace(true) {
            return;
        }
        let name = download.destination().and_then(|d| Path::new(d.as_str()).file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        report(
            &tab,
            json!({ "id": id, "state": "failed", "name": name, "message": error.message(), "url": retry(download).map(String::from).unwrap_or_default() }),
        );
    });
}

/// Where Try Again may load a download from.
fn retry(download: &Download) -> Option<Url> {
    let request = download.request()?;
    let url = request.uri().and_then(|u| Url::parse(&u).ok());
    engine::downloads::retry_url(request.http_method().as_deref().unwrap_or_default(), url.as_ref())
}

fn fail_asked(tab: &str, asked: &Asked, message: &str) {
    let mut data = json!({ "id": next_id(), "state": "failed", "name": asked.name.clone().unwrap_or_default(), "message": message });
    mark(&mut data, &asked.marks);
    report(tab, data);
}

/// `downloads.download` of an extension, or Try Again, in `state`'s data store, with the download
/// checks of a link the user saved there: a hidden view follows the address and each redirect only where
/// `download_hop_allowed` lets it, so a refused one is never requested, and its response
/// becomes a download `track` takes up under the asked name. Every event before the transfer has
/// its own id carries the shell's `request` or `replaces`, a `failed` one when it never started.
pub(super) fn download_for_extension(state: &Rc<super::State>, args: &serde_json::Value) {
    let tab = state.tab.borrow().clone();
    let name = args["name"].as_str().map(sanitize_filename).filter(|n| !n.is_empty());
    let marks = match (args["request"].as_u64(), args["replaces"].as_i64()) {
        (Some(request), _) => json!({ "request": request }),
        (None, Some(entry)) => json!({ "replaces": entry }),
        (None, None) => return,
    };
    let asked = Asked { marks, name };
    let url = args["url"].as_str().and_then(|u| Url::parse(u).ok());
    let session = StoreKey::parse(&state.profile.borrow()).and_then(|key| acquire(&key));
    let (Some(mut url), Some(session)) = (url, session) else { return fail_asked(&tab, &asked, "the tab cannot download now.") };
    let level = state.site(&url).level;
    let https_only = level.policy().https_only;
    if engine::nav_policy::upgrades_to_https(&url, https_only) {
        let _ = url.set_scheme("https");
    }
    if !engine::tarn_ext::download_hop_allowed(&url, https_only, state.site(&url)) {
        return fail_asked(&tab, &asked, "this address cannot be downloaded.");
    }
    let view = webkit6::WebView::builder().network_session(&session).build();
    if let Some(settings) = WebViewExt::settings(&view) {
        settings.set_enable_javascript(false);
    }
    let answered = Rc::new(Cell::new(false));
    let decided = answered.clone();
    view.connect_decide_policy(move |view, decision, kind| {
        match kind {
            webkit6::PolicyDecisionType::NavigationAction if fetch_may_follow(view, decision) => decision.use_(),
            webkit6::PolicyDecisionType::Response => {
                decided.set(true);
                decision.download();
            }
            _ => {
                decision.ignore();
                end_fetch(view, "this address cannot be downloaded.");
            }
        }
        true
    });
    view.connect_authenticate(|_, request| {
        request.cancel();
        true
    });
    let loaded = answered;
    view.connect_load_failed(move |view, _, _, error| {
        if !loaded.get() {
            end_fetch(view, error.message());
        }
        true
    });
    FETCHES.with_borrow_mut(|f| f.push(Fetch { view: view.clone(), tab: Rc::downgrade(state), asked, https_only }));
    view.load_uri(url.as_str());
    let waiting = view.downgrade();
    glib::timeout_add_local_once(browser_core::tarn_ext::router::DOWNLOAD_START, move || {
        if let Some(view) = waiting.upgrade() {
            end_fetch(&view, "it did not start in time.");
        }
    });
}

/// A hidden view's navigation or redirect may be requested: an address the download could have
/// started at, judged at its own site's level in the tab's profile, and on no domain set or the
/// malware list.
fn fetch_may_follow(view: &webkit6::WebView, decision: &webkit6::PolicyDecision) -> bool {
    let url = super::navigation_uri(decision).and_then(|(_, uri)| Url::parse(&uri).ok());
    FETCHES.with_borrow(|f| {
        let fetch = f.iter().find(|f| f.view == *view)?;
        let (url, state) = (url?, fetch.tab.upgrade()?);
        Some(engine::tarn_ext::download_hop_allowed(&url, fetch.https_only, state.site(&url)))
    }) == Some(true)
}

fn end_fetch(view: &webkit6::WebView, message: &str) {
    let ended = FETCHES.with_borrow_mut(|f| f.iter().position(|f| f.view == *view).map(|at| f.remove(at)));
    if let Some(fetch) = ended {
        fetch.view.stop_loading();
        let tab = fetch.tab.upgrade().map(|s| s.tab.borrow().clone()).unwrap_or_default();
        fail_asked(&tab, &fetch.asked, message);
    }
}

/// The download a hidden view of an extension's download became: the tab it was asked in tracks
/// it, and the view stays until the download ends.
pub(super) fn adopt_fetched(download: &Download, view: &webkit6::WebView) -> bool {
    let Some(fetch) = FETCHES.with_borrow_mut(|f| f.iter().position(|f| f.view == *view).map(|at| f.remove(at))) else { return false };
    let url = download.request().and_then(|r| r.uri()).and_then(|u| Url::parse(&u).ok());
    match fetch.tab.upgrade() {
        Some(state) if !url.is_some_and(|u| super::refuses_download(&state, &u)) => {
            track(download, &*state, Some(fetch.asked), None);
            let kept = Rc::new(RefCell::new(Some(fetch.view)));
            let on_fail = kept.clone();
            download.connect_finished(move |_| drop(kept.take()));
            download.connect_failed(move |_, _| drop(on_fail.take()));
        }
        state => {
            download.cancel();
            let tab = state.map(|s| s.tab.borrow().clone()).unwrap_or_default();
            fail_asked(&tab, &fetch.asked, "this address cannot be downloaded.");
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(host_only: bool, expires: Option<i64>, same_site: SameSite) -> Cookie {
        Cookie {
            name: "sid".into(),
            value: "v".into(),
            domain: "a.test".into(),
            host_only,
            path: "/app".into(),
            secure: true,
            http_only: true,
            same_site,
            expires,
            partitioned: false,
        }
    }

    #[test]
    fn imported_cookies_keep_every_attribute_in_libsoup() {
        for c in [cookie(true, None, SameSite::Lax), cookie(false, Some(2_000_000_000), SameSite::Strict), cookie(true, Some(1_900_000_000), SameSite::Lax)] {
            let mut soup = to_soup(&c).unwrap_or_else(|| panic!("{c:?}"));
            assert_eq!(from_soup(&mut soup).as_ref(), Some(&c));
        }
        let mut none = soup::Cookie::new("sid", "v", "a.test", "/app", -1);
        none.set_same_site_policy(SameSitePolicy::None);
        assert_eq!(from_soup(&mut none).map(|c| c.same_site), Some(SameSite::None));
        assert!(to_soup(&cookie(true, None, SameSite::None)).is_none(), "SameSite=None is refused on import, as on macOS");
        let none = cookie(true, None, SameSite::None);
        assert_eq!(soup_cookie(&none).as_mut().and_then(from_soup), Some(none.clone()), "an extension sets it with Secure");
        assert!(soup_cookie(&Cookie { secure: false, ..none }).is_none(), "never without Secure");
        assert!(to_soup(&Cookie { partitioned: true, ..cookie(true, None, SameSite::Lax) }).is_none(), "a partitioned cookie is refused, not downgraded");
    }

    #[test]
    fn downloads_get_safe_unique_names_and_their_origin() {
        let dir = tempfile::tempdir().unwrap();
        let first = destination(dir.path(), "../../etc/passwd", true);
        assert_eq!(first, dir.path().join("passwd"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(destination(dir.path(), "passwd", false), dir.path().join("passwd (2)"));
        assert_eq!(destination(dir.path(), "\u{202e}gpj.exe", false), dir.path().join("gpj.exe"));
        assert_eq!(destination(dir.path(), "photo.JPG", false), dir.path().join("photo.JPG"));
        assert_eq!(destination(dir.path(), "photo.JPG", true), dir.path().join("Images/photo.JPG"));
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), dir.path().join("Archives")).unwrap();
        assert_eq!(destination(dir.path(), "a.zip", true), dir.path().join("a.zip"), "a link is never followed");
        if mark_origin(&first, "https://a.test/f") {
            assert_eq!(xattr::get(&first, ORIGIN_XATTR).unwrap().as_deref(), Some(&b"https://a.test/f"[..]));
        }
    }

    #[test]
    fn only_the_first_report_of_a_download_may_close_its_tab() {
        let mut route = route();
        for (id, states) in [("only-1", ["started", "progress", "started", "finished"].as_slice()), ("only-2", &["failed"])] {
            ASKED.with_borrow_mut(|a| a.insert(id.into(), json!({ "only": true })));
            for state in states {
                report("false-1", json!({ "id": id, "state": state }));
            }
        }
        let only: Vec<bool> = std::iter::from_fn(|| route.try_recv().ok()).map(|(_, data)| data["only"] == true).collect();
        assert_eq!(only, [true, false, false, false, true]);
    }

    #[test]
    fn data_dirs_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("a/b");
        create_private_dir(&d).unwrap();
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
    }
}

#[cfg(test)]
mod display_tests {
    use std::time::Duration;

    use webkit6::WebView;

    use super::*;

    fn spin_until(done: impl Fn() -> bool, secs: u64) -> bool {
        let context = glib::MainContext::default();
        let end = Instant::now() + Duration::from_secs(secs);
        while !done() && Instant::now() < end {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    }

    fn store_marker(session: &NetworkSession, marker: &str) -> bool {
        let web = WebView::builder().network_session(session).build();
        let page = format!(
            "<script>document.cookie='m={marker}; max-age=99999'; localStorage.setItem('m', '{marker}');
             const r = indexedDB.open('db'); r.onupgradeneeded = () => r.result.createObjectStore('s');
             r.onsuccess = () => {{ const t = r.result.transaction('s', 'readwrite'); t.objectStore('s').put('{marker}', 'k');
             t.oncomplete = () => document.title = 'done'; }};</script>"
        );
        web.load_html(&page, Some("http://marker.test/"));
        spin_until(|| web.title().is_some_and(|t| t == "done"), 30)
    }

    fn files_containing(dir: &Path, marker: &[u8], found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files_containing(&path, marker, found);
            } else if std::fs::read(&path).is_ok_and(|b| b.windows(marker.len()).any(|w| w == marker)) {
                found.push(path);
            }
        }
    }

    #[test]
    #[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
    fn the_ephemeral_store_writes_no_website_data_to_disk() {
        crate::display_tests::on_display_thread(the_ephemeral_store_writes_no_website_data_to_disk_in_a_view);
    }

    fn the_ephemeral_store_writes_no_website_data_to_disk_in_a_view() {
        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        let private = StoreKey::Ephemeral("display-test".into());
        let control = StoreKey::Persistent("display-control".into());
        let burner = StoreKey::parse("burner:0123456789abcdef0123456789abcdef").unwrap();
        let (eph, per, burn) = (acquire(&private).unwrap(), acquire(&control).unwrap(), acquire(&burner).unwrap());
        assert_ne!(eph, burn, "a burner has a store of its own");
        assert!(store_marker(&eph, "zqEPHEMERALzq"), "the private page stored its data");
        assert!(store_marker(&burn, "zqBURNERzq"), "the burner page stored its data");
        assert!(store_marker(&per, "zqPERSISTzq"), "the control page stored its data");
        release(&burner);
        drop((eph, per, burn));
        SESSIONS.with_borrow_mut(|sessions| sessions.clear());
        spin_until(|| false, 5);
        let (mut leaked, mut kept) = (Vec::new(), Vec::new());
        files_containing(&home, b"zqEPHEMERALzq", &mut leaked);
        files_containing(&home, b"zqBURNERzq", &mut leaked);
        files_containing(&home, b"zqPERSISTzq", &mut kept);
        assert!(!kept.is_empty(), "the scan finds the persistent control's data under {}", home.display());
        assert!(leaked.is_empty(), "private data reached disk: {leaked:?}");
        eprintln!("control data found in {kept:?}; no private data under {}", home.display());
    }

    #[test]
    #[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
    fn a_site_is_cleared_in_a_store_that_is_not_open() {
        crate::display_tests::on_display_thread(a_site_is_cleared_in_a_store_that_is_not_open_in_a_view);
    }

    fn a_site_is_cleared_in_a_store_that_is_not_open_in_a_view() {
        let (space, other) = (StoreKey::Persistent("clear-space".into()), StoreKey::Persistent("clear-other".into()));
        for key in [&space, &other] {
            assert!(store_marker(&acquire(key).unwrap(), "zqSITEzq"), "the page stored its data");
        }
        spin_until(|| false, 2);
        SESSIONS.with_borrow_mut(|sessions| sessions.clear());
        spin_until(|| false, 2);
        let cleared = |key: &StoreKey| {
            let count = Rc::new(Cell::new(None));
            let seen = count.clone();
            clear_site(key, "marker.test", move |n| seen.set(Some(n)));
            assert!(spin_until(|| count.get().is_some(), 30), "the store answers");
            count.get().unwrap()
        };
        assert!(cleared(&space) > 0, "the closed store had data of the site");
        assert_eq!(cleared(&space), 0, "none is left");
        assert!(cleared(&other) > 0, "another store keeps its own until it is cleared");
    }
}
