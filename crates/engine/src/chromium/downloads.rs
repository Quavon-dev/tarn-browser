// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Downloads of Chromium tabs: saved to the user's Downloads folder under a cleaned, unused
//! name, marked as coming from the internet, never opened. Chromium pauses and resumes
//! them itself. One from a host on the malware list gets no path until the user keeps it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use cef::*;
use url::Url;

use crate::downloads::{Requested, flagged_source, folder_for, malware_warning, release, reserve, sanitize_filename, sorted_dir};
use crate::page::serialized_origin;
use crate::prompts::Answer;
use crate::{Event, Prompt, PromptKind};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

struct Download {
    id: u64,
    tab: u64,
    sink: Rc<dyn Fn(Event)>,
    path: PathBuf,
    url: Option<Url>,
    /// Where Try Again may load it from (`downloads::retry_url`).
    retry: Option<Url>,
    started: SystemTime,
    /// Chromium's handle for pausing, resuming and cancelling; known from its first report.
    control: Option<DownloadItemCallback>,
    /// Stopped by Tarn, maybe before there was a handle to do it with.
    cancelled: bool,
    done: u64,
    total: Option<u64>,
    paused: bool,
    reported: Instant,
}

impl Download {
    fn progress(&self) -> Event {
        Event::DownloadProgress { id: self.id, retry: self.retry.clone(), path: self.path.clone(), done: self.done, total: self.total, paused: self.paused }
    }
}

/// A download waiting at the malware prompt; dropping `callback` unanswered cancels it.
struct Held {
    tab: u64,
    sink: Rc<dyn Fn(Event)>,
    url: Option<Url>,
    retry: Option<Url>,
    name: String,
    callback: BeforeDownloadCallback,
    control: Option<DownloadItemCallback>,
    requested: Option<Requested>,
}

/// The tab a download starts in, which asks about one from a host on the malware list.
pub(crate) struct Asker {
    pub tab: u64,
    pub sink: Rc<dyn Fn(Event)>,
    pub silenced: Rc<Cell<bool>>,
    pub profile: String,
    pub page: Option<Url>,
    /// The method of the download's request, empty where Chromium did not say.
    pub method: &'static str,
}

/// The URLs frames inside each tab's pages navigated to or asked to download: CEF does not say
/// which frame a download came from, and only the main frame may start one (S11). Nothing is
/// evicted, so a page cannot push its own record out; a tab past `FRAME_LOADS_KEPT` URLs refuses
/// every download until it closes. URLs are kept as hashes so long ones cost no more memory; a
/// collision only refuses a main-frame download.
static FRAME_LOADS: Mutex<Option<HashMap<u64, FrameLoads>>> = Mutex::new(None);
const FRAME_LOADS_KEPT: usize = 4096;

#[derive(Default)]
struct FrameLoads {
    urls: HashSet<u64>,
    flooded: bool,
    keys: RandomState,
}

pub(crate) fn without_fragment(url: &str) -> &str {
    url.split_once('#').map_or(url, |(u, _)| u)
}

/// Notes a navigation or download request of a frame inside tab `tab`'s page, from any thread.
/// A later main-frame request for the URL does not clear it: the inner frame's own download may
/// still be waiting for its response, so the URL stays refused in that tab until it closes.
pub(crate) fn inner_frame_request(tab: u64, url: &str) {
    let url = without_fragment(url);
    let mut all = FRAME_LOADS.lock().unwrap_or_else(PoisonError::into_inner);
    let loads = all.get_or_insert_with(HashMap::new).entry(tab).or_default();
    if loads.urls.len() < FRAME_LOADS_KEPT {
        let hash = loads.keys.hash_one(url);
        loads.urls.insert(hash);
    } else {
        loads.flooded = true;
    }
}

/// For a closing tab.
pub(crate) fn forget_frames(tab: u64) {
    if let Some(all) = FRAME_LOADS.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        all.remove(&tab);
    }
    let running = SHELL_RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    if running.iter().any(|(t, _)| *t == tab) {
        SHELL_CLOSED.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashSet::new).insert(tab);
    } else {
        SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.tab != tab);
    }
}

/// A download the shell started (`WebView::download`): its tab, its URL as Chromium spells it
/// without a fragment, whether its profile asks for https there, whether the request filter saw
/// its request and whether Chromium began it. That request and each of its redirects must pass
/// `tarn_ext::download_hop_allowed` (S10, S18). It is kept, with a begun record for every
/// redirect it was let through, until its tab closes and none of the tab's shell downloads runs,
/// so a page download of the same URL that began in its place, or a request Chromium makes again
/// from a later URL of the chain, cannot go unchecked.
struct ShellStarted {
    tab: u64,
    url: String,
    https_only: bool,
    seen: bool,
    begun: bool,
}

static SHELL_STARTED: Mutex<Vec<ShellStarted>> = Mutex::new(Vec::new());

/// The shell downloads Chromium is running, by tab and item id.
static SHELL_RUNNING: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());

/// Closed tabs whose records stay until their last shell download ends.
static SHELL_CLOSED: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

/// Records a tab keeps; past it, its shell downloads follow no redirect to a new URL until it
/// closes, as no record may be evicted.
const SHELL_KEPT: usize = 1024;

/// Keeps `url` of `tab` as begun, in the one begun record of that URL, with the stricter https rule.
fn keep_begun(all: &mut Vec<ShellStarted>, tab: u64, url: &str, https_only: bool) {
    match all.iter_mut().find(|s| s.tab == tab && s.url == url && s.begun) {
        Some(kept) => kept.https_only |= https_only,
        None => all.push(ShellStarted { tab, url: url.to_owned(), https_only, seen: true, begun: true }),
    }
}

pub(crate) fn shell_started(tab: u64, url: &str, https_only: bool) {
    SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner).push(ShellStarted {
        tab,
        url: without_fragment(url).to_owned(),
        https_only,
        seen: false,
        begun: false,
    });
}

/// From any thread, for the request filter of a download request of tab `tab`, or of any tab for
/// one without a browser: the tab and https rule of the shell download whose request or redirect
/// is `url`, which the filter checks from then on, and whether this is the first request of a
/// download that has yet to begin.
pub(crate) fn shell_request(tab: Option<u64>, url: &str) -> Option<(u64, bool, bool)> {
    let url = without_fragment(url);
    let mut all = SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    let started = all.iter_mut().filter(|s| tab.is_none_or(|t| s.tab == t) && s.url == url).min_by_key(|s| (s.begun, s.seen))?;
    let first = !started.begun && !started.seen;
    started.seen = true;
    Some((started.tab, started.https_only, first))
}

/// From any thread, for the request filter: whether a shell download of `tab` may follow a
/// redirect to `url`, spelled `spelled` by Chromium, whose site the shell judged `site`; one it
/// may follow is kept, so a request Chromium makes again from there is checked as well.
pub(crate) fn shell_redirect(tab: u64, https_only: bool, spelled: &str, url: &Url, site: Option<crate::nav_policy::Site>) -> bool {
    if !site.is_some_and(|site| crate::tarn_ext::download_hop_allowed(url, https_only, site)) {
        return false;
    }
    let spelled = without_fragment(spelled);
    let mut all = SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = all.iter().any(|s| s.tab == tab && s.url == spelled && s.begun);
    if !kept && all.iter().filter(|s| s.tab == tab).count() >= SHELL_KEPT {
        return false;
    }
    keep_begun(&mut all, tab, spelled, https_only);
    true
}

/// Where a shell download's refused redirect is sent: not http or https, so no hop allows it.
pub(crate) const REFUSED_HOP: &str = "tarn-refused:redirect";

pub(crate) const REDIRECT_REFUSED: &str = "The download was redirected to an address it may not reach, so it was stopped.";

/// Why an interrupted download stopped, `url` being the last address it was sent to.
fn why_stopped(url: &str, reason: i32) -> &'static str {
    if url == REFUSED_HOP { REDIRECT_REFUSED } else { crate::downloads::interrupted(reason) }
}

/// From any thread, for the request filter: whether the shell download of `tab` that started at
/// `first` may load `spelled`, its request or a redirect, whose site the shell judged `site`.
pub(crate) fn shell_hop_allowed(tab: u64, https_only: bool, first: &str, spelled: &str, url: &Url, site: Option<crate::nav_policy::Site>) -> bool {
    without_fragment(spelled) == first || shell_redirect(tab, https_only, spelled, url, site)
}

/// From any thread: whether a shell download of tab `tab`, or of any tab, is running.
pub(crate) fn shell_running(tab: Option<u64>) -> bool {
    SHELL_RUNNING.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(t, _)| tab.is_none_or(|tab| *t == tab))
}

/// Chromium began item `item` of tab `tab` as a shell download.
pub(crate) fn shell_item_began(tab: u64, item: u32) {
    SHELL_RUNNING.lock().unwrap_or_else(PoisonError::into_inner).push((tab, item));
}

/// Item `item` of tab `tab` ended; whether it was a shell download. The last one of a closed tab
/// takes the tab's records with it.
pub(crate) fn shell_item_ended(tab: u64, item: u32) -> bool {
    let mut running = SHELL_RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = running.iter().position(|r| *r == (tab, item)) else { return false };
    running.remove(at);
    if !running.iter().any(|(t, _)| *t == tab) && SHELL_CLOSED.lock().unwrap_or_else(PoisonError::into_inner).as_mut().is_some_and(|c| c.remove(&tab)) {
        SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.tab != tab);
    }
    true
}

/// The items of one tab that reached `on_before_download`, until Chromium reports them final.
/// The last few final ones stay known, so a repeated final report is not taken for an item that
/// never got there.
#[derive(Default)]
pub(crate) struct Asked {
    live: HashSet<u32>,
    ended: VecDeque<u32>,
}

const ENDED_KEPT: usize = 16;

impl Asked {
    pub(crate) fn any(&self) -> bool {
        !(self.live.is_empty() && self.ended.is_empty())
    }

    pub(crate) fn insert(&mut self, item: u32) {
        self.live.insert(item);
    }

    pub(crate) fn contains(&self, item: u32) -> bool {
        self.live.contains(&item) || self.ended.contains(&item)
    }

    /// Item `item` is final: complete, cancelled or interrupted, which Tarn cancels.
    pub(crate) fn end(&mut self, item: u32) {
        self.live.remove(&item);
        if !self.ended.contains(&item) {
            if self.ended.len() == ENDED_KEPT {
                self.ended.pop_front();
            }
            self.ended.push_back(item);
        }
    }
}

/// Marks begun the shell download of `tab` whose first URL is `url`; whether the request filter
/// checked its request and redirects.
pub(crate) fn shell_begun(tab: u64, url: &str) -> bool {
    let url = without_fragment(url);
    let mut all = SHELL_STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    let mine = |s: &ShellStarted| s.tab == tab && s.url == url;
    let Some(at) = all.iter().position(|s| mine(s) && !s.begun && s.seen).or_else(|| all.iter().position(|s| mine(s) && !s.begun)) else { return false };
    let ShellStarted { https_only, seen, .. } = all.remove(at);
    keep_begun(&mut all, tab, url, https_only);
    seen
}

/// Whether a download of tab `tab` whose first URL is `url` may have come from a frame inside
/// the page showing `page`. `blob:` and `filesystem:` downloads never reach CEF's request
/// handler, so they count as the main frame's only when they belong to the page's own origin.
pub(crate) fn from_inner_frame(tab: u64, url: &str, page: Option<&Url>) -> bool {
    let url = without_fragment(url);
    let all = FRAME_LOADS.lock().unwrap_or_else(PoisonError::into_inner);
    let loads = all.as_ref().and_then(|all| all.get(&tab));
    if loads.is_some_and(|loads| loads.flooded) {
        return true;
    }
    if let Some(inner) = url.strip_prefix("blob:").or_else(|| url.strip_prefix("filesystem:")) {
        return !Url::parse(inner).is_ok_and(|u| u.origin().is_tuple() && page.is_some_and(|p| p.origin() == u.origin()));
    }
    loads.is_some_and(|loads| loads.urls.contains(&loads.keys.hash_one(url)))
}

/// Chromium numbers downloads per profile, so a download is its store and its id.
type Key = (String, u32);

thread_local! {
    static DOWNLOADS: RefCell<HashMap<Key, Download>> = RefCell::new(HashMap::new());
    static HELD: RefCell<HashMap<Key, Held>> = RefCell::new(HashMap::new());
    static SORTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static SORT_ALL: Cell<bool> = const { Cell::new(false) };
}

/// Whether the store with this key, a private or Lockdown one, keeps nothing on disk.
pub(crate) fn in_memory(store: &str) -> bool {
    store.starts_with("e:")
}

/// Whether a download that began in tab `tab` is saved now, or paused, or about to be.
pub(crate) fn saving(tab: u64) -> bool {
    DOWNLOADS.with_borrow(|d| d.values().any(|d| d.tab == tab))
}

pub(crate) fn active(store: &str) -> usize {
    DOWNLOADS.with_borrow(|d| d.keys().filter(|(s, _)| s == store).count())
}

fn report(sink: &Rc<dyn Fn(Event)>, store: &str) {
    sink(Event::DownloadsActive(active(store)));
}

/// New downloads of `store` go into a Downloads subfolder by type.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn set_sort(store: &str, on: bool) {
    SORTED.with_borrow_mut(|s| if on { s.insert(store.to_owned()) } else { s.remove(store) });
}

/// As `set_sort`, for the stores of every profile.
pub(crate) fn set_sort_all(on: bool) {
    SORT_ALL.set(on);
}

fn save_dir(store: &str, name: &str, downloads: PathBuf) -> PathBuf {
    let sort = SORT_ALL.get() || SORTED.with_borrow(|s| s.contains(store));
    sort.then(|| folder_for(name)).flatten().and_then(|f| sorted_dir(&downloads, f)).unwrap_or(downloads)
}

/// Chooses where a new download goes and starts it there without a dialog, sorted by type when the
/// store asks for it. One whose URL, first URL or page is on the malware list first waits for the
/// user to keep it. Returning without continuing `callback` cancels it. One the shell started
/// takes the name it asked for, and learns its id once it saves.
pub(crate) fn begin(
    sink: Rc<dyn Fn(Event)>,
    store: &str,
    item: &DownloadItem,
    suggested: &str,
    callback: &BeforeDownloadCallback,
    tab: Asker,
    requested: Option<Requested>,
) {
    let name = sanitize_filename(requested.as_ref().and_then(Requested::name).unwrap_or(suggested));
    let parse = |s: CefStringUserfree| Url::parse(&CefString::from(&s).to_string()).ok();
    let url = parse(item.url());
    let Some(shield) = super::filter::shield_for(&tab.profile) else { return };
    let flagged = flagged_source([parse(item.original_url()), url.clone(), tab.page], &*shield.site_for);
    let url = url.map(|mut u| {
        let _ = u.set_username("");
        let _ = u.set_password(None);
        u
    });
    let retry = crate::downloads::retry_url(tab.method, url.as_ref());
    let key = (store.to_owned(), item.id());
    let Some(from) = flagged else { return start(sink, (key, tab.tab), (url, retry), &name, callback, None, requested) };
    let Some(origin) = serialized_origin(&from).filter(|_| !tab.silenced.get()) else { return };
    HELD.with_borrow_mut(|h| {
        h.insert(key.clone(), Held { tab: tab.tab, sink, url, retry, name: name.clone(), callback: callback.clone(), control: None, requested })
    });
    let reply: Answer = Box::new(move |answer: Option<_>| decide(key, answer.is_some()));
    let kind = PromptKind::MaliciousDownload { file: name };
    (tab.sink)(Event::Prompt(Prompt::answered(origin, None, false, malware_warning(&from), kind, reply, tab.silenced)));
}

/// The malware prompt's answer: a kept download starts, any other is cancelled without a notice.
fn decide(key: Key, keep: bool) {
    let Some(held) = HELD.with_borrow_mut(|h| h.remove(&key)) else { return };
    if keep {
        let control = held.control.clone();
        start(held.sink, (key, held.tab), (held.url, held.retry), &held.name, &held.callback, held.control, held.requested);
        if let Some(control) = control {
            control.resume();
        }
    } else if let Some(control) = held.control {
        control.cancel();
    }
}

fn start(
    sink: Rc<dyn Fn(Event)>,
    (key, tab): (Key, u64),
    (url, retry): (Option<Url>, Option<Url>),
    name: &str,
    callback: &BeforeDownloadCallback,
    control: Option<DownloadItemCallback>,
    requested: Option<Requested>,
) {
    let Some(downloads) = crate::downloads::default_folder() else {
        sink(Event::DownloadFailed { id: None, message: "Tarn could not find the Downloads folder.".into() });
        return;
    };
    let path = reserve(&save_dir(&key.0, name, downloads), name);
    let id = crate::downloads::next_id();
    let download = Download {
        id,
        tab,
        sink: sink.clone(),
        path: path.clone(),
        url,
        retry,
        started: SystemTime::now(),
        control,
        cancelled: false,
        done: 0,
        total: None,
        paused: false,
        reported: Instant::now(),
    };
    let event = download.progress();
    let store = key.0.clone();
    DOWNLOADS.with_borrow_mut(|d| d.insert(key, download));
    callback.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), 0);
    sink(event);
    report(&sink, &store);
    if let Some(requested) = requested {
        requested.saved(id);
    }
}

/// Follows a download Tarn started: its progress at most twice a second and whenever it pauses
/// or resumes, then its end once. CEF also reports downloads before `on_before_download`, so one
/// Tarn has not started yet is left alone. An interrupted download is cancelled, so Chromium
/// cannot resume it after Tarn stopped tracking it and leave it unmarked. One held at the malware
/// prompt only keeps its handle, and is forgotten when it ends before the answer.
pub(crate) fn update(store: &str, item: &DownloadItem, callback: Option<&mut DownloadItemCallback>) {
    let key = (store.to_owned(), item.id());
    let interrupted = item.is_interrupted() == 1;
    let held = HELD.with_borrow_mut(|h| {
        let held = h.get_mut(&key)?;
        let fresh = callback.as_deref().filter(|_| held.control.is_none()).cloned();
        held.control = held.control.take().or_else(|| fresh.clone());
        Some(fresh)
    });
    if let Some(fresh) = held {
        if let Some(control) = fresh {
            control.pause();
        }
        if interrupted || item.is_canceled() == 1 {
            let gone = HELD.with_borrow_mut(|h| h.remove(&key));
            if interrupted {
                if let Some(callback) = callback {
                    callback.cancel();
                }
                if let Some(held) = gone {
                    (held.sink)(Event::DownloadFailed {
                        id: None,
                        message: format!("{}: {}", held.name, why_stopped(&CefString::from(&item.url()).to_string(), item.interrupt_reason().get_raw() as _)),
                    });
                }
            }
        }
        return;
    }
    let progress = DOWNLOADS.with_borrow_mut(|d| {
        let download = d.get_mut(&key)?;
        if let Some(callback) = &callback {
            download.control = Some((**callback).clone());
        }
        let paused = item.is_paused() == 1;
        download.done = u64::try_from(item.received_bytes()).unwrap_or(0);
        download.total = u64::try_from(item.total_bytes()).ok().filter(|t| *t > 0);
        let due = paused != download.paused || download.reported.elapsed() >= PROGRESS_INTERVAL;
        download.paused = paused;
        due.then(|| {
            download.reported = Instant::now();
            (download.sink.clone(), download.progress())
        })
    });
    if interrupted && let Some(callback) = callback {
        callback.cancel();
    }
    let (complete, failed) = (item.is_complete() == 1, item.is_canceled() == 1 || interrupted);
    if !complete && !failed {
        if let Some((sink, event)) = progress {
            sink(event);
        }
        if let Some(id) = DOWNLOADS.with_borrow(|d| d.get(&key).filter(|d| d.cancelled).map(|d| d.id)) {
            cancel(store, id);
        }
        return;
    }
    let Some(download) = DOWNLOADS.with_borrow_mut(|d| d.remove(&key)) else { return };
    let Download { id, sink, url, started, .. } = download;
    release(&download.path);
    if complete {
        let path = Some(PathBuf::from(CefString::from(&item.full_path()).to_string())).filter(|p| !p.as_os_str().is_empty()).unwrap_or(download.path);
        let quarantined = mark_of_the_web(&path, url.as_ref().filter(|_| !in_memory(store)));
        sink(Event::DownloadFinished { id, url, path, started, quarantined });
    } else if item.is_canceled() == 1 && !interrupted {
        sink(Event::DownloadCancelled(id));
    } else {
        sink(Event::DownloadFailed {
            id: Some(id),
            message: why_stopped(&CefString::from(&item.url()).to_string(), item.interrupt_reason().get_raw() as _).into(),
        });
    }
    report(&sink, store);
}

/// Whether Chromium asks again for a download that is being saved: it lost the connection and tries
/// by itself to go on. Taken as new, it would get a second file and its first entry would never end,
/// so it ends as failed and the caller refuses it.
pub(crate) fn resumed(store: &str, item: &DownloadItem) -> bool {
    let Some(download) = DOWNLOADS.with_borrow_mut(|d| d.remove(&(store.to_owned(), item.id()))) else { return false };
    lose(store, download);
    true
}

/// Fails the downloads of closed tab `tab`: Chromium ends them with the tab, without a word.
pub(crate) fn closed(tab: u64) {
    let lost: Vec<(Key, Download)> = DOWNLOADS.with_borrow_mut(|d| d.extract_if(|_, d| d.tab == tab).collect());
    for ((store, _), download) in lost {
        if let Some(control) = &download.control {
            control.cancel();
        }
        lose(&store, download);
    }
}

fn lose(store: &str, download: Download) {
    release(&download.path);
    let lost = DownloadInterruptReason::NETWORK_FAILED.get_raw() as _;
    (download.sink)(Event::DownloadFailed { id: Some(download.id), message: crate::downloads::interrupted(lost).into() });
    report(&download.sink, store);
}

fn control(store: &str, id: u64, act: impl FnOnce(&DownloadItemCallback)) {
    let found = DOWNLOADS.with_borrow(|d| d.iter().find(|((s, _), dl)| s == store && dl.id == id).and_then(|(_, dl)| dl.control.clone()));
    if let Some(control) = found {
        act(&control);
    }
}

/// The store of the running download `id`, which is unique across stores.
pub(crate) fn store_of(id: u64) -> Option<String> {
    DOWNLOADS.with_borrow(|d| d.iter().find(|(_, dl)| dl.id == id).map(|((store, _), _)| store.clone()))
}

/// `id` is from `Event::DownloadProgress`.
pub(crate) fn pause(store: &str, id: u64) {
    control(store, id, |c| c.pause());
}

pub(crate) fn resume(store: &str, id: u64) {
    control(store, id, |c| c.resume());
}

pub(crate) fn cancel(store: &str, id: u64) {
    DOWNLOADS.with_borrow_mut(|d| d.iter_mut().filter(|((s, _), dl)| s == store && dl.id == id).for_each(|(_, dl)| dl.cancelled = true));
    control(store, id, |c| c.cancel());
}

/// For quit: Chromium cannot continue a download after the next launch, so every one of `store`,
/// held at the malware prompt or not, is cancelled and Chromium removes its part.
pub(crate) fn quit(store: &str) {
    let held: Vec<Held> = HELD.with_borrow_mut(|h| h.extract_if(|(s, _), _| s == store).map(|(_, held)| held).collect());
    let mut controls: Vec<DownloadItemCallback> = held.into_iter().filter_map(|h| h.control).collect();
    DOWNLOADS.with_borrow_mut(|d| {
        for (_, download) in d.iter_mut().filter(|((s, _), _)| s == store) {
            download.cancelled = true;
            controls.extend(download.control.clone());
        }
    });
    for control in controls {
        control.cancel();
    }
}

/// `quit` for every store.
pub(crate) fn quit_all() {
    let mut stores: HashSet<String> = DOWNLOADS.with_borrow(|d| d.keys().map(|(s, _)| s.clone()).collect());
    stores.extend(HELD.with_borrow(|h| h.keys().map(|(s, _)| s.clone()).collect::<Vec<_>>()));
    stores.iter().for_each(|s| quit(s));
}

/// Quarantines the file as WebKit tabs do, and drops the `kMDItemWhereFroms` record Chromium
/// adds, which keeps the full page address and which WebKit tabs do not write.
#[cfg(target_os = "macos")]
fn mark_of_the_web(path: &Path, from: Option<&Url>) -> bool {
    unsafe extern "C" {
        fn removexattr(path: *const std::ffi::c_char, name: *const std::ffi::c_char, options: std::ffi::c_int) -> std::ffi::c_int;
    }
    if !path.is_file() {
        return false;
    }
    if let Ok(file) = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())) {
        // SAFETY: both arguments are NUL-terminated strings that outlive the call; a missing
        // attribute only makes it return an error.
        unsafe { removexattr(file.as_ptr(), c"com.apple.metadata:kMDItemWhereFroms".as_ptr(), 0) };
    }
    crate::delegates::quarantine(path, from.filter(|u| matches!(u.scheme(), "http" | "https")))
}

/// Names the address the file came from as Linux's freedesktop attribute, which file managers show;
/// nothing on Linux warns before such a file opens. A private store or a page's own data has no
/// address to name, so nothing is missing then.
#[cfg(target_os = "linux")]
fn mark_of_the_web(path: &Path, from: Option<&Url>) -> bool {
    use std::ffi::{CString, c_char, c_int, c_void};
    unsafe extern "C" {
        fn setxattr(path: *const c_char, name: *const c_char, value: *const c_void, size: usize, flags: c_int) -> c_int;
    }
    let Some(source) = from.filter(|u| matches!(u.scheme(), "http" | "https")) else { return true };
    let Ok(file) = CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())) else { return false };
    let source = crate::view_policy::without_credentials(source.as_str());
    // SAFETY: both names are NUL-terminated and `source` holds `len` bytes; all outlive the call.
    unsafe { setxattr(file.as_ptr(), c"user.xdg.origin.url".as_ptr(), source.as_ptr().cast(), source.len(), 0) == 0 }
}

/// Writes the `Zone.Identifier` stream that makes Windows and SmartScreen treat the file as
/// downloaded from the internet. Only a web source is named; private stores and other sources
/// say `about:internet`, as Chromium does.
#[cfg(windows)]
fn mark_of_the_web(path: &Path, from: Option<&Url>) -> bool {
    if !path.is_file() {
        return false;
    }
    let source = from.filter(|u| matches!(u.scheme(), "http" | "https")).map_or_else(|| "about:internet".to_owned(), Url::to_string);
    let stream = PathBuf::from(format!("{}:Zone.Identifier", path.display()));
    std::fs::write(stream, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={source}\r\n")).is_ok()
}

#[cfg(test)]
mod frame_tests {
    use super::{
        Asked, ENDED_KEPT, FRAME_LOADS_KEPT, REDIRECT_REFUSED, REFUSED_HOP, SHELL_KEPT, forget_frames, from_inner_frame, inner_frame_request, shell_begun,
        shell_hop_allowed, shell_item_began, shell_item_ended, shell_redirect, shell_request, shell_running, shell_started, why_stopped,
    };
    use crate::nav_policy::Site;
    use url::Url;

    #[test]
    fn a_download_is_sorted_by_type_only_while_the_setting_is_on() {
        let root = tempfile::tempdir().unwrap();
        let dir = |name| super::save_dir("p:sorted", name, root.path().to_owned());
        assert_eq!(dir("a.png"), root.path());
        super::set_sort_all(true);
        assert_eq!(dir("a.png"), root.path().join("Images"));
        assert_eq!(dir("a.unknown"), root.path(), "other types stay at the top");
        super::set_sort_all(false);
        assert_eq!(dir("a.png"), root.path());
    }

    #[test]
    fn a_download_counts_and_can_be_cancelled_before_chromiums_first_report() {
        let (tab, store) = (u64::MAX - 10, "p:unreported");
        let failed = std::rc::Rc::new(super::Cell::new(0));
        let told = failed.clone();
        let sink: std::rc::Rc<dyn Fn(super::Event)> =
            std::rc::Rc::new(move |e| told.set(told.get() + u32::from(matches!(e, super::Event::DownloadFailed { .. }))));
        let download = |id| super::Download {
            id,
            tab,
            sink: sink.clone(),
            path: "/tmp/1.zip".into(),
            url: None,
            retry: None,
            started: std::time::SystemTime::now(),
            control: None,
            cancelled: false,
            done: 0,
            total: None,
            paused: false,
            reported: std::time::Instant::now(),
        };
        let cancelled = |item| super::DOWNLOADS.with_borrow(|d| d[&(store.to_owned(), item)].cancelled);
        assert!(!super::saving(tab));
        super::DOWNLOADS.with_borrow_mut(|d| (1..=2).for_each(|item| drop(d.insert((store.to_owned(), item), download(u64::MAX - u64::from(item))))));
        assert!(super::saving(tab), "its closed page stays for it");
        super::cancel(store, u64::MAX - 1);
        assert_eq!((cancelled(1), cancelled(2)), (true, false), "stopped at its first report");
        super::quit(store);
        assert!(cancelled(2), "as is every one of a store that ends");
        super::closed(tab);
        assert_eq!((super::saving(tab), super::active(store), failed.get()), (false, 0, 2), "none outlives its page");
    }

    #[test]
    fn a_shell_download_begins_only_once_the_filter_checked_it() {
        let (tab, other) = (u64::MAX - 4, u64::MAX - 5);
        let (checked, unchecked) = ("https://files.test/checked.zip", "https://files.test/unchecked.zip");
        shell_started(tab, checked, true);
        shell_started(tab, unchecked, false);
        assert_eq!(shell_request(Some(other), checked), None, "another tab's download request");
        assert_eq!(shell_request(Some(tab), "https://files.test/checked.zip#part"), Some((tab, true, true)), "without its fragment");
        assert_eq!(shell_request(Some(tab), "https://files.test/page.zip"), None, "a page's own download");
        assert!(!shell_begun(other, checked), "another tab's download");
        assert!(shell_begun(tab, checked));
        assert!(!shell_begun(tab, checked), "once");
        assert_eq!(shell_request(Some(tab), checked), Some((tab, true, false)), "a later request of a URL whose download began is still checked");
        assert!(!shell_begun(tab, unchecked), "a request the filter never saw does not begin");
        shell_started(tab, checked, false);
        forget_frames(tab);
        assert_eq!(shell_request(Some(tab), checked), None, "a closed tab's downloads are forgotten");
    }

    #[test]
    fn a_request_made_again_from_a_redirect_is_checked() {
        let tab = u64::MAX - 7;
        let (first, hop) = ("https://files.test/get", "https://cdn.test/file.zip");
        let public = Some(Site::new(shield::ShieldLevel::Standard));
        shell_started(tab, first, false);
        assert_eq!(shell_request(Some(tab), first), Some((tab, false, true)));
        assert!(shell_redirect(tab, false, hop, &Url::parse(hop).unwrap(), public));
        assert!(shell_begun(tab, first));
        shell_item_began(tab, 7);
        assert!(shell_running(Some(tab)) && shell_running(None));
        assert_eq!(shell_request(Some(tab), hop), Some((tab, false, false)), "a retry from the redirect is the shell's");
        assert_eq!(shell_request(None, hop), Some((tab, false, false)), "also without a browser");
        let local = Url::parse("http://127.0.0.1/file.zip").unwrap();
        assert!(!shell_redirect(tab, false, local.as_str(), &local, public), "its new redirect into the private network is refused");
        assert_eq!(shell_request(Some(tab), local.as_str()), None, "and not kept");
        forget_frames(tab);
        assert_eq!(shell_request(Some(tab), hop), Some((tab, false, false)), "kept while the download runs after its tab closed");
        assert!(shell_item_ended(tab, 7) && !shell_item_ended(tab, 7));
        assert!(!shell_running(Some(tab)));
        assert_eq!(shell_request(Some(tab), hop), None, "the closed tab's last shell download takes its records");
    }

    #[test]
    fn every_hop_of_a_shell_download_is_judged_and_a_refused_one_goes_nowhere() {
        let tab = u64::MAX - 8;
        let first = "https://files.test/get";
        let public = Some(Site::new(shield::ShieldLevel::Standard));
        let hop = |spelled: &str, level| Url::parse(spelled).is_ok_and(|u| shell_hop_allowed(tab, true, first, spelled, &u, level));
        shell_started(tab, first, true);
        assert!(hop("https://files.test/get#part", None), "its first URL, which the shell chose");
        assert!(hop("https://cdn.test/a.zip", public));
        assert!(!hop("http://cdn.test/a.zip", public), "plain http where its profile asks for https");
        assert!(!hop("https://192.168.1.1/a.zip", public), "the private network");
        assert!(!hop("https://locked.test/a.zip", Some(Site::new(shield::ShieldLevel::Lockdown))));
        assert!(!hop("https://cdn.test/a.zip", Some(Site { malware: true, ..Site::new(shield::ShieldLevel::Standard) })), "the malware list");
        assert!(!hop(REFUSED_HOP, public), "where a refused redirect is sent");
        assert_eq!(why_stopped(REFUSED_HOP, 20), REDIRECT_REFUSED);
        assert_eq!(why_stopped("https://a.test/x", 20), crate::downloads::interrupted(20));
        forget_frames(tab);
    }

    #[test]
    fn a_tab_keeps_a_bounded_number_of_hops() {
        let tab = u64::MAX - 9;
        let public = Some(Site::new(shield::ShieldLevel::Standard));
        let mut redirect = |n: usize| {
            let spelled = format!("https://cdn.test/{n}");
            shell_redirect(tab, false, &spelled, &Url::parse(&spelled).unwrap(), public)
        };
        assert!((0..SHELL_KEPT).all(&mut redirect));
        assert!(!redirect(SHELL_KEPT), "a new hop past the bound is refused");
        assert!(redirect(0), "a kept one is still followed");
        forget_frames(tab);
        assert!(redirect(SHELL_KEPT), "a closed tab's bound goes with it");
        forget_frames(tab);
    }

    #[test]
    fn a_final_download_leaves_the_asked_items_once_and_its_repeats_stay_known() {
        let mut asked = Asked::default();
        asked.insert(1);
        assert!(asked.contains(1));
        asked.end(1);
        asked.end(1);
        assert!(asked.contains(1) && asked.live.is_empty(), "a repeated cancel is not taken for an item that never got there");
        assert!(!asked.contains(2));
        asked.end(2);
        assert!(asked.contains(2), "nor is a repeat of one that never got there");
        (3..3 + ENDED_KEPT as u32).for_each(|item| asked.end(item));
        assert_eq!(asked.ended.len(), ENDED_KEPT);
        assert!(!asked.contains(1), "only the last few stay");
    }

    #[test]
    fn two_shell_downloads_of_one_url_are_each_checked() {
        let tab = u64::MAX - 6;
        let url = "https://files.test/twice.zip";
        shell_started(tab, url, true);
        shell_started(tab, url, false);
        assert_eq!(shell_request(Some(tab), url), Some((tab, true, true)));
        assert_eq!(shell_request(Some(tab), url), Some((tab, false, true)), "the second request takes the download not yet seen");
        assert_eq!(shell_request(Some(tab), url), Some((tab, true, false)), "a third request of the URL is checked but cannot refuse a waiting download");
        assert!(shell_begun(tab, url) && shell_begun(tab, url), "both begin");
        assert_eq!(shell_request(Some(tab), url), Some((tab, true, false)), "begun downloads of one URL are kept once, with the stricter https rule");
        shell_started(tab, url, false);
        shell_started(tab, url, false);
        assert_eq!(shell_request(Some(tab), url), Some((tab, false, true)));
        assert!(shell_begun(tab, url), "the one the filter saw begins first");
        assert!(!shell_begun(tab, url), "the other was never requested");
        assert_eq!(shell_request(Some(tab), url), Some((tab, true, false)));
        forget_frames(tab);
    }

    #[test]
    fn only_main_frame_downloads_are_let_through() {
        let (tab, other) = (u64::MAX - 1, u64::MAX - 2);
        inner_frame_request(tab, "https://ads.test/a.zip#x");
        assert!(from_inner_frame(tab, "https://ads.test/a.zip", None));
        assert!(!from_inner_frame(other, "https://ads.test/a.zip", None));
        assert!(!from_inner_frame(tab, "https://site.test/b.zip", None));
        forget_frames(tab);
        assert!(!from_inner_frame(tab, "https://ads.test/a.zip", None));
    }

    #[test]
    fn a_page_cannot_flood_its_record_away() {
        let tab = u64::MAX - 3;
        inner_frame_request(tab, "https://ads.test/held.zip");
        for ix in 0..FRAME_LOADS_KEPT + 1 {
            inner_frame_request(tab, &format!("https://ads.test/{ix}"));
        }
        let page = url::Url::parse("https://site.test/").unwrap();
        assert!(from_inner_frame(tab, "https://ads.test/held.zip", None));
        assert!(from_inner_frame(tab, "https://site.test/main.zip", None), "a flooded tab refuses every download");
        assert!(from_inner_frame(tab, "blob:https://site.test/0b1c", Some(&page)), "also its own blobs");
        forget_frames(tab);
        assert!(!from_inner_frame(tab, "https://site.test/main.zip", None));
    }

    #[test]
    fn blob_downloads_must_belong_to_the_page() {
        let page = Url::parse("https://site.test/app").unwrap();
        assert!(!from_inner_frame(1, "blob:https://site.test/0b1c", Some(&page)));
        assert!(from_inner_frame(1, "blob:https://ads.test/0b1c", Some(&page)));
        assert!(from_inner_frame(1, "blob:null/0b1c", Some(&page)));
        assert!(from_inner_frame(1, "blob:null/0b1c", None));
        assert!(from_inner_frame(1, "blob:https://site.test/0b1c", None));
        assert!(!from_inner_frame(1, "filesystem:https://site.test/temporary/a.zip", Some(&page)));
        assert!(from_inner_frame(1, "filesystem:https://ads.test/temporary/a.zip", Some(&page)));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn finished_downloads_are_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.zip");
        std::fs::write(&file, b"x").unwrap();
        let attribute = || std::process::Command::new("xattr").arg("-p").arg("com.apple.quarantine").arg(&file).output().unwrap();
        let from = url::Url::parse("https://example.com/a.zip").unwrap();
        assert!(super::mark_of_the_web(&file, Some(&from)));
        let set = attribute();
        assert!(set.status.success() && !set.stdout.is_empty(), "{set:?}");
        assert!(
            std::process::Command::new("xattr")
                .args(["-w", "com.apple.metadata:kMDItemWhereFroms", "https://example.com/page"])
                .arg(&file)
                .status()
                .unwrap()
                .success()
        );
        assert!(super::mark_of_the_web(&file, Some(&from)));
        let listed = std::process::Command::new("xattr").arg(&file).output().unwrap();
        assert!(!String::from_utf8_lossy(&listed.stdout).contains("kMDItemWhereFroms"), "{listed:?}");
        assert!(!super::mark_of_the_web(&dir.path().join("missing.zip"), Some(&from)));
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn downloads_are_marked_with_web_sources_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.zip");
        std::fs::write(&file, b"x").unwrap();
        let stream = || std::fs::read_to_string(format!("{}:Zone.Identifier", file.display())).unwrap();
        let from = url::Url::parse("https://example.com/a.zip").unwrap();
        assert!(super::mark_of_the_web(&file, Some(&from)));
        assert!(stream().contains("ZoneId=3") && stream().contains("HostUrl=https://example.com/a.zip"), "{}", stream());
        let data = url::Url::parse("data:text/plain,secret").unwrap();
        assert!(super::mark_of_the_web(&file, Some(&data)) && stream().contains("HostUrl=about:internet"));
        assert!(!super::mark_of_the_web(&dir.path().join("missing.zip"), None));
    }
}
