// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::Instant;

use block2::{DynBlock, RcBlock};
use engine::downloads::{flagged_source, folder_for, free_path, sanitize_filename, sorted_dir};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSObject, NSOperationQueue, NSProgressReporting, NSString, NSTimer, NSURL, NSURLRequest, NSURLResponse,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKDownloadRedirectPolicy, WKWebViewConfiguration, WKWebpagePreferences};
use serde_json::{Value, json};
use url::Url;

use crate::component::{Inner, Props};
use crate::webkit::WebView;

const PROGRESS_SECONDS: f64 = 0.5;

/// A download's tab, and the number of the shell's load that became it, if one did.
type Origin = (Weak<Inner>, Option<u64>);

type DestinationHandler = DynBlock<dyn Fn(*mut NSURL)>;

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
    static TRANSFERS: RefCell<Vec<Transfer>> = const { RefCell::new(Vec::new()) };
    static ORIGINS: RefCell<Vec<(Retained<WKDownload>, Origin)>> = const { RefCell::new(Vec::new()) };
    static VIEWS: RefCell<Vec<Weak<Inner>>> = const { RefCell::new(Vec::new()) };
    static UNSENT: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    static DELEGATE: RefCell<Option<Retained<Downloads>>> = const { RefCell::new(None) };
    static TIMER: Cell<bool> = const { Cell::new(false) };
    static REQUESTED: RefCell<Vec<(Retained<WKDownload>, Requested)>> = const { RefCell::new(Vec::new()) };
}

/// A download the shell started for an extension (`start`): its request, the name it asked for
/// and whether its address had to stay on https.
#[derive(Clone)]
struct Requested {
    request: u64,
    name: Option<String>,
    https_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Saving,
    Pausing,
    Paused,
    Flagged,
    Cancelling,
    Ended,
}

pub struct Transfer {
    pub id: String,
    pub name: String,
    pub path: String,
    pub url: Option<Url>,
    pub download: Option<Retained<WKDownload>>,
    pub resume: Option<Retained<NSData>>,
    pub hold: Option<RcBlock<dyn Fn(*mut NSURL)>>,
    pub state: State,
    pub sent: u64,
    origin: Weak<Inner>,
    props: Props,
    resumer: Option<Retained<WebView>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnDownloads"]
    struct Downloads;

    unsafe impl NSObjectProtocol for Downloads {}

    unsafe impl WKDownloadDelegate for Downloads {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(&self, download: &WKDownload, response: &NSURLResponse, suggested: &NSString, handler: &DestinationHandler) {
            let response = response.URL().and_then(|u| u.absoluteString()).and_then(|s| Url::parse(&s.to_string()).ok());
            destination(download, response, &suggested.to_string(), handler);
        }

        /// A download the shell started follows only a redirect it could have been started at
        /// itself, never one into the private network, to a site at Lockdown or to a host on a
        /// domain set or the malware list (S10, S18); a page's follows every redirect.
        #[unsafe(method(download:willPerformHTTPRedirection:newRequest:decisionHandler:))]
        fn redirected(
            &self,
            download: &WKDownload,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            handler: &DynBlock<dyn Fn(WKDownloadRedirectPolicy)>,
        ) {
            let allowed = redirect_allowed(download, request);
            handler.call((if allowed { WKDownloadRedirectPolicy::Allow } else { WKDownloadRedirectPolicy::Cancel },));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn finished(&self, download: &WKDownload) {
            finished(download);
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn failed(&self, download: &WKDownload, error: &NSError, _resume: Option<&NSData>) {
            let domain = error.domain().to_string();
            let cancelled = crate::handler::CANCELLED.iter().any(|(d, c)| *d == domain && *c == error.code());
            failed(download, error.localizedDescription().to_string(), cancelled);
        }
    }
);

fn delegate(mtm: MainThreadMarker) -> Retained<Downloads> {
    DELEGATE.with(|d| {
        d.borrow_mut()
            .get_or_insert_with(|| {
                let this = Downloads::alloc(mtm).set_ivars(());
                // SAFETY: NSObject's designated initializer on a freshly allocated instance.
                unsafe { msg_send![super(this), init] }
            })
            .clone()
    })
}

pub fn next_id() -> String {
    NEXT_ID.with(|n| n.replace(n.get() + 1)).to_string()
}

fn same(download: &Option<Retained<WKDownload>>, other: &WKDownload) -> bool {
    download.as_ref().is_some_and(|d| std::ptr::eq(Retained::as_ptr(d), other))
}

fn file_url(path: &str) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(path))
}

fn progress(download: &WKDownload) -> (u64, Option<u64>) {
    let progress = download.progress();
    let (done, total) = (progress.completedUnitCount(), progress.totalUnitCount());
    (u64::try_from(done).unwrap_or(0), u64::try_from(total).ok().filter(|t| *t > 0))
}

pub(crate) fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| Path::new(&home).join("Documents/Downloads"))
}

fn download_url(download: &WKDownload) -> String {
    // SAFETY: WebKit hands over a live download on the main thread.
    let request = unsafe { download.originalRequest() };
    let raw = request.and_then(|r| r.URL()).and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default();
    engine::view_policy::without_credentials(&raw)
}

fn flagged(props: &Props, urls: [Option<Url>; 3]) -> Option<Url> {
    flagged_source(urls, |u| props.verdict(u))
}

fn live(view: &Weak<Inner>) -> Option<Rc<Inner>> {
    view.upgrade().filter(|v| !v.closed.get())
}

fn emit(origin: &Weak<Inner>, data: Value) {
    let target = live(origin).or_else(|| VIEWS.with(|v| v.borrow().iter().filter_map(live).find(|v| !v.props.borrow().browse)));
    match target {
        Some(view) => view.emit("download", data),
        None => UNSENT.with(|u| u.borrow_mut().push(data)),
    }
}

/// Whether a download of the store is still listed; resuming it opens the store.
pub(crate) fn uses(store: &str) -> bool {
    TRANSFERS.with_borrow(|t| t.iter().any(|t| t.props.profile == store))
}

fn with<T>(id: &str, f: impl FnOnce(&mut Transfer) -> T) -> Option<T> {
    TRANSFERS.with(|t| t.borrow_mut().iter_mut().find(|t| t.id == id).map(f))
}

fn remove(id: &str) {
    TRANSFERS.with(|t| t.borrow_mut().retain(|t| t.id != id));
}

fn take(download: &WKDownload) -> Option<Transfer> {
    TRANSFERS.with(|t| {
        let mut transfers = t.borrow_mut();
        let at = transfers.iter().position(|t| same(&t.download, download))?;
        Some(transfers.remove(at))
    })
}

pub(crate) fn register(view: &Rc<Inner>) {
    VIEWS.with(|v| {
        let mut views = v.borrow_mut();
        views.retain(|v| live(v).is_some());
        views.push(Rc::downgrade(view));
    });
}

pub(crate) fn flush(view: &Rc<Inner>) {
    if view.props.borrow().browse {
        return;
    }
    for data in UNSENT.with(|u| u.take()) {
        view.emit("download", data);
    }
}

pub(crate) fn adopt(download: &WKDownload, origin: Weak<Inner>, load: Option<u64>, mtm: MainThreadMarker) {
    ORIGINS.with(|o| o.borrow_mut().push((download.retain(), (origin, load))));
    let delegate = delegate(mtm);
    // SAFETY: main thread; the delegate lives for the app's run, so the download's weak reference stays valid.
    unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
}

fn requested(download: &WKDownload, keep: bool) -> Option<Requested> {
    REQUESTED.with(|r| {
        let mut list = r.borrow_mut();
        let at = list.iter().position(|(d, _)| std::ptr::eq(Retained::as_ptr(d), download))?;
        Some(if keep { list[at].1.clone() } else { list.remove(at).1 })
    })
}

fn redirect_allowed(download: &WKDownload, request: &NSURLRequest) -> bool {
    let Some(asked) = requested(download, true) else { return true };
    let origin = ORIGINS.with(|o| o.borrow().iter().find(|(d, _)| std::ptr::eq(Retained::as_ptr(d), download)).map(|(_, (v, _))| v.clone()));
    let url = request.URL().and_then(|u| u.absoluteString()).and_then(|s| Url::parse(&s.to_string()).ok());
    let props = origin.as_ref().and_then(live).map(|v| v.props.borrow().clone());
    url.zip(props).is_some_and(|(u, props)| engine::tarn_ext::download_hop_allowed(&u, asked.https_only, props.verdict(&u)))
}

/// `downloads.download` of an extension through `view`'s data store and the download checks of
/// a link the user saved; every `download` event before the transfer has its own id carries the
/// shell's `request`, a `failed` one when it never started.
pub(crate) fn start(view: &Rc<Inner>, args: &Value) {
    let request = args.get("request").and_then(Value::as_u64);
    let name = args.get("name").and_then(Value::as_str).map(sanitize_filename).filter(|n| !n.is_empty());
    let origin = Rc::downgrade(view);
    let fail = |message: &str| {
        emit(&origin, json!({ "id": next_id(), "state": "failed", "name": name.clone().unwrap_or_default(), "message": message, "request": request }))
    };
    let url = args.get("url").and_then(Value::as_str).and_then(|u| Url::parse(u).ok());
    let (Some(request), Some(mut url), Some(web)) = (request, url, view.web()) else { return fail("the tab cannot download now.") };
    let props = view.props.borrow().clone();
    let https_only = props.site(&url).policy().https_only;
    if engine::nav_policy::upgrades_to_https(&url, https_only) {
        let _ = url.set_scheme("https");
    }
    if !engine::tarn_ext::download_hop_allowed(&url, https_only, props.verdict(&url)) {
        return fail("this address cannot be downloaded.");
    }
    let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url.as_str())) else { return fail("this address cannot be downloaded.") };
    let (mtm, asked) = (view.mtm, Requested { request, name: name.clone(), https_only });
    let adopted = RcBlock::new(move |download: NonNull<WKDownload>| {
        // SAFETY: WebKit passes a live download on the main thread for the duration of the call.
        let download = unsafe { download.as_ref() };
        REQUESTED.with(|r| r.borrow_mut().push((download.retain(), asked.clone())));
        adopt(download, origin.clone(), None, mtm);
    });
    web.start_download(&NSURLRequest::requestWithURL(&ns_url), &adopted);
}

fn origin_of(download: &WKDownload) -> Origin {
    ORIGINS.with(|o| {
        let mut origins = o.borrow_mut();
        let at = origins.iter().position(|(d, _)| std::ptr::eq(Retained::as_ptr(d), download));
        at.map(|at| origins.remove(at).1).unwrap_or_default()
    })
}

fn refuse(download: &WKDownload, origin: Weak<Inner>, name: &str, message: &str, request: Option<u64>) {
    let id = next_id();
    TRANSFERS.with(|t| {
        t.borrow_mut().push(Transfer {
            id: id.clone(),
            name: name.to_owned(),
            path: String::new(),
            url: None,
            download: Some(download.retain()),
            resume: None,
            hold: None,
            state: State::Ended,
            sent: 0,
            origin: origin.clone(),
            props: Props::default(),
            resumer: None,
        })
    });
    emit(&origin, json!({ "id": id, "state": "failed", "name": name, "message": message, "request": request }));
    left_blank(&origin, request);
}

/// Told after the download's own event, so the shell has recorded it before it closes the tab.
fn left_blank(origin: &Weak<Inner>, asked: Option<u64>) {
    if let Some(view) = live(origin).filter(|v| asked.is_none() && !v.showed_page.get()) {
        view.emit("onlyDownloaded", json!({}));
    }
}

fn destination(download: &WKDownload, response: Option<Url>, suggested: &str, handler: &DestinationHandler) {
    let (origin, load) = origin_of(download);
    let asked = requested(download, false);
    let ext_request = asked.as_ref().map(|a| a.request);
    let name = asked.and_then(|a| a.name).unwrap_or_else(|| sanitize_filename(suggested));
    let Some(view) = live(&origin) else { return handler.call((std::ptr::null_mut(),)) };
    if view.props.borrow().auth_redirect.is_some() {
        refuse(download, origin, &name, "A sign-in window does not download.", ext_request);
        return handler.call((std::ptr::null_mut(),));
    }
    if !view.admit_download(Instant::now()) {
        refuse(download, origin, &name, "Too many downloads at once.", ext_request);
        return handler.call((std::ptr::null_mut(),));
    }
    let Some(path) = downloads_dir().filter(|dir| std::fs::create_dir_all(dir).is_ok()).map(|dir| free_path(&dir, &name, saving)) else {
        refuse(download, origin, &name, "The Downloads folder could not be created.", ext_request);
        return handler.call((std::ptr::null_mut(),));
    };
    let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
    let id = next_id();
    // SAFETY: WebKit hands over a live download on the main thread.
    let request = unsafe { download.originalRequest() };
    let url = request.and_then(|r| r.URL()).and_then(|u| u.absoluteString()).and_then(|s| Url::parse(&s.to_string()).ok());
    let page = view.web().and_then(|w| view.page_shown(&w));
    let props = view.props.borrow().clone();
    let source = flagged(&props, [url.clone(), response, page]);
    let path_text = path.to_string_lossy().into_owned();
    emit(&origin, json!({ "id": id, "state": "started", "name": shown, "pausable": true, "request": ext_request, "load": load }));
    let hold = source.as_ref().map(|_| handler.copy());
    TRANSFERS.with(|t| {
        t.borrow_mut().push(Transfer {
            id: id.clone(),
            name: shown.clone(),
            path: path_text.clone(),
            url,
            download: Some(download.retain()),
            resume: None,
            hold,
            state: if source.is_some() { State::Flagged } else { State::Saving },
            sent: 0,
            origin: origin.clone(),
            props,
            resumer: None,
        })
    });
    match source {
        Some(source) => emit(&origin, json!({ "id": id, "state": "flagged", "name": shown, "host": source.host_str().unwrap_or_default() })),
        None => {
            handler.call((Retained::as_ptr(&file_url(&path_text)).cast_mut(),));
            watch_progress();
        }
    }
    left_blank(&origin, ext_request);
}

fn saving(path: &Path) -> bool {
    TRANSFERS.with_borrow(|t| t.iter().any(|t| t.state != State::Ended && Path::new(&t.path) == path))
}

fn cancelling(download: &WKDownload) -> bool {
    TRANSFERS.with_borrow(|t| t.iter().any(|t| same(&t.download, download) && t.state == State::Cancelling))
}

fn finished(download: &WKDownload) {
    let url = download_url(download);
    if cancelling(download) {
        return;
    }
    let Some(t) = take(download).filter(|t| t.state != State::Ended) else { return };
    let path = if t.props.sort_downloads { sort(Path::new(&t.path), &t.name) } else { PathBuf::from(&t.path) };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(t.name);
    emit(&t.origin, json!({ "id": t.id, "state": "finished", "name": name, "path": path.to_string_lossy(), "url": url, "quarantined": false }));
}

fn failed(download: &WKDownload, message: String, cancelled: bool) {
    let pausing = TRANSFERS.with(|t| t.borrow().iter().any(|t| same(&t.download, download) && t.state == State::Pausing));
    if pausing || cancelling(download) {
        return;
    }
    match take(download) {
        Some(t) if t.state == State::Ended => {}
        Some(t) => emit(&t.origin, json!({ "id": t.id, "state": "failed", "name": t.name, "message": message })),
        None if cancelled && requested(download, true).is_none() => {
            origin_of(download);
        }
        None => {
            let request = requested(download, false).map(|a| a.request);
            emit(&origin_of(download).0, json!({ "id": next_id(), "state": "failed", "name": "", "message": message, "request": request }));
        }
    }
}

fn watch_progress() {
    if TIMER.replace(true) {
        return;
    }
    let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
        let saving = report_progress();
        TIMER.set(saving);
        if !saving {
            // SAFETY: NSTimer passes itself, live on the main run loop, for the duration of the call.
            unsafe { timer.as_ref().invalidate() };
        }
    });
    // SAFETY: main thread; the timer runs on the main run loop, where the block's captures live.
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(PROGRESS_SECONDS, true, &block) };
}

fn report_progress() -> bool {
    let mut events = Vec::new();
    let mut saving = false;
    TRANSFERS.with(|t| {
        for t in t.borrow_mut().iter_mut().filter(|t| t.state == State::Saving) {
            let Some(download) = &t.download else { continue };
            saving = true;
            let (done, total) = progress(download);
            if done != t.sent {
                t.sent = done;
                events.push((t.origin.clone(), json!({ "id": t.id, "state": "progress", "done": done, "total": total })));
            }
        }
    });
    for (origin, event) in events {
        emit(&origin, event);
    }
    saving
}

pub(crate) fn command(name: &str, args: &Value, mtm: MainThreadMarker) -> bool {
    let id = args.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    match name {
        "downloadPause" => pause(&id),
        "downloadResume" => resume(&id, mtm),
        "downloadCancel" => cancel(&id),
        "downloadKeep" => keep(&id, args.get("keep").and_then(Value::as_bool).unwrap_or(false), mtm),
        _ => return false,
    }
    true
}

fn pause(id: &str) {
    let Some(download) = with(id, |t| (t.state == State::Saving).then(|| t.download.clone()).flatten()).flatten() else { return };
    let bytes = progress(&download).0;
    with(id, |t| t.state = State::Pausing);
    let id = id.to_owned();
    let done = RcBlock::new(move |data: *mut NSData| {
        // SAFETY: WebKit passes the resume data or null for the duration of the call.
        let data = unsafe { Retained::retain(data) };
        let paused = data.is_some();
        if let Some(path) = with(&id, |t| (t.state == State::Cancelling).then(|| t.path.clone())).flatten() {
            return ended(&id, &path);
        }
        let Some((origin, name)) = with(&id, |t| {
            t.resume = data;
            t.download = None;
            t.resumer = None;
            t.state = if paused { State::Paused } else { State::Ended };
            (t.origin.clone(), t.name.clone())
        }) else {
            return;
        };
        if paused {
            emit(&origin, json!({ "id": id, "state": "paused", "done": bytes }));
        } else {
            remove(&id);
            emit(&origin, json!({ "id": id, "state": "failed", "name": name, "message": "This download cannot be resumed." }));
        }
    });
    // SAFETY: main thread; WebKit copies the block and calls it once with the resume data.
    unsafe { download.cancel(Some(&done)) };
}

fn resume(id: &str, mtm: MainThreadMarker) {
    let Some((data, url, origin, props)) = with(id, |t| {
        (t.state == State::Paused && t.resumer.is_none()).then(|| t.resume.clone().map(|d| (d, t.url.clone(), t.origin.clone(), t.props.clone()))).flatten()
    })
    .flatten() else {
        return;
    };
    let page = live(&origin).and_then(|v| v.web().and_then(|w| v.page_shown(&w)));
    if let Some(source) = flagged(&props, [url, None, page]) {
        let name = with(id, |t| {
            t.state = State::Flagged;
            t.name.clone()
        })
        .unwrap_or_default();
        return emit(&origin, json!({ "id": id, "state": "flagged", "name": name, "host": source.host_str().unwrap_or_default() }));
    }
    resume_now(id, &data, mtm);
}

fn resumer(profile: &str, mtm: MainThreadMarker) -> Retained<WebView> {
    let store = crate::stores::live_store(profile, mtm);
    // SAFETY: plain allocations and setters on the main thread; the web view copies the configuration.
    let configuration = unsafe {
        let preferences = WKWebpagePreferences::new(mtm);
        preferences.setAllowsContentJavaScript(false);
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setWebsiteDataStore(&store);
        configuration.setDefaultWebpagePreferences(Some(&preferences));
        configuration.setApplicationNameForUserAgent(Some(&crate::webkit::safari_application_name(mtm)));
        configuration
    };
    WebView::init_with(WebView::alloc(mtm), CGRect::default(), &configuration)
}

fn resume_now(id: &str, data: &NSData, mtm: MainThreadMarker) {
    let Some((origin, profile)) = with(id, |t| (t.origin.clone(), t.props.profile.clone())) else { return };
    let shown = live(&origin).and_then(|v| v.web()).filter(|_| live(&origin).is_some_and(|v| v.profile() == profile));
    let web = shown.unwrap_or_else(|| resumer(&profile, mtm));
    with(id, |t| t.resumer = Some(web.clone()));
    let id = id.to_owned();
    let done = RcBlock::new(move |download: NonNull<WKDownload>| {
        // SAFETY: WebKit passes the resumed download, live on the main thread, for the duration of the call.
        let download = unsafe { download.as_ref() };
        match with(&id, |t| (t.state == State::Cancelling).then(|| t.path.clone())) {
            Some(None) => {}
            Some(Some(path)) => return stop(download, id.clone(), path),
            // SAFETY: main thread; the transfer is gone, so its resumed download stops too.
            None => return unsafe { download.cancel(None) },
        }
        let delegate = delegate(mtm);
        // SAFETY: main thread; the delegate lives for the app's run.
        unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        let Some(origin) = with(&id, |t| {
            t.download = Some(download.retain());
            t.resume = None;
            t.state = State::Saving;
            t.origin.clone()
        }) else {
            return;
        };
        emit(&origin, json!({ "id": id, "state": "resumed" }));
        watch_progress();
    });
    web.resume_download(data, &done);
}

fn cancel(id: &str) {
    let Some((download, path, hold, resuming)) = with(id, |t| {
        if t.state == State::Cancelling {
            return None;
        }
        let resuming = t.download.is_none() && t.resumer.is_some();
        t.state = if (t.download.is_some() && t.hold.is_none()) || resuming { State::Cancelling } else { State::Ended };
        t.resume = None;
        if !resuming {
            t.resumer = None;
        }
        Some((t.download.clone(), t.path.clone(), t.hold.take(), resuming))
    })
    .flatten() else {
        return;
    };
    let held = hold.is_some();
    if let Some(hold) = hold {
        hold.call((std::ptr::null_mut(),));
    }
    match download {
        Some(download) if !held => stop(&download, id.to_owned(), path),
        None if resuming => {}
        download => {
            if let Some(download) = download {
                // SAFETY: main thread; a held download never received its destination, so nothing was written.
                unsafe { download.cancel(None) };
            }
            ended(id, &path);
        }
    }
}

/// Stops `id` once the shell, which calls this, is done with its command.
pub(crate) fn end(id: &str) {
    let id = id.to_owned();
    let block = RcBlock::new(move || cancel(&id));
    // SAFETY: the transfers live on the main thread, where the main queue runs the block; it captures only an owned string.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

fn stop(download: &WKDownload, id: String, path: String) {
    let done = RcBlock::new(move |_: *mut NSData| {
        if with(&id, |t| t.state == State::Cancelling) == Some(true) {
            ended(&id, &path);
        }
    });
    // SAFETY: main thread; WebKit copies the block and calls it once the download has stopped.
    unsafe { download.cancel(Some(&done)) };
}

fn ended(id: &str, path: &str) {
    remove(id);
    if !path.is_empty() {
        std::fs::remove_file(path).ok();
    }
}

fn keep(id: &str, keep: bool, mtm: MainThreadMarker) {
    if !keep {
        return cancel(id);
    }
    let Some((hold, resume, path)) = with(id, |t| (t.state == State::Flagged).then(|| (t.hold.take(), t.resume.clone(), t.path.clone()))).flatten() else {
        return;
    };
    match (hold, resume) {
        (Some(hold), _) => {
            with(id, |t| t.state = State::Saving);
            hold.call((Retained::as_ptr(&file_url(&path)).cast_mut(),));
            watch_progress();
        }
        (None, Some(data)) => {
            with(id, |t| t.state = State::Paused);
            resume_now(id, &data, mtm);
        }
        (None, None) => {}
    }
}

fn sort(path: &Path, name: &str) -> PathBuf {
    let (Some(folder), Some(dir)) = (folder_for(name), path.parent()) else { return path.to_path_buf() };
    let Some(target) = sorted_dir(dir, folder) else { return path.to_path_buf() };
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let moved = free_path(&target, &file, |_| false);
    match std::fs::rename(path, &moved) {
        Ok(()) => moved,
        Err(_) => path.to_path_buf(),
    }
}
