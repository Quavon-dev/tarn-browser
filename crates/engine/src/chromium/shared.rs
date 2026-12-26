// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What every Chromium page does alike, whichever view shows it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cef::*;
use url::Url;

use crate::Event;
use crate::tarn_ext::MenuContext;

pub(super) const ADD_SCRIPT: &str = "Page.addScriptToEvaluateOnNewDocument";

pub(crate) type CertFailure = (Url, crate::cert::Problem, Vec<Vec<u8>>);

/// The store, profile, host and port of each certificate Chromium was told to continue past.
/// Chromium remembers a Continue per store for the host and certificate on every port, so a page or
/// frame of that host on another port, or in another profile sharing the store, first makes it
/// forget, and the exception check decides there again.
type Continued = std::collections::BTreeSet<(String, String, String, u16)>;

static CONTINUED: std::sync::Mutex<Continued> = std::sync::Mutex::new(std::collections::BTreeSet::new());

fn continued() -> std::sync::MutexGuard<'static, Continued> {
    CONTINUED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn forget_other_ports(store: &str, profile: &str, url: &Url, browser: Option<&Browser>) {
    let Some((host, port)) = crate::cert::host_port(url).filter(|_| url.scheme() == "https") else { return };
    let mut continued = continued();
    if !continued_elsewhere(&continued, store, profile, &host, port) {
        return;
    }
    // Chromium forgets per store, not per host: every Continue of the store goes.
    if let Some(context) = browser.and_then(|b| b.host()).and_then(|h| h.request_context()) {
        context.clear_certificate_exceptions(None);
        context.close_all_connections(Some(&mut ignored()));
        continued.retain(|(s, ..)| s != store);
    }
}

/// Another port of the host, or another profile of the same store, was continued: that
/// certificate could pass here without the check.
fn continued_elsewhere(continued: &Continued, store: &str, profile: &str, host: &str, port: u16) -> bool {
    continued.iter().any(|(s, p, h, other)| s == store && h == host && (p != profile || *other != port))
}

/// A resource of a host continued elsewhere: Chromium would let its certificate through without
/// asking, as it never asks about resources, so the request is refused instead.
pub(crate) fn refused_elsewhere(store: &str, profile: &str, url: &Url) -> bool {
    crate::cert::host_port(url)
        .filter(|_| matches!(url.scheme(), "https" | "wss"))
        .is_some_and(|(host, port)| continued_elsewhere(&continued(), store, profile, &host, port))
}

/// Chromium forgot the store's remembered decisions; so does the record of them.
pub(crate) fn forget_continued(store: &str) {
    continued().retain(|(s, ..)| s != store);
}

/// Whether the user confirmed exactly this certificate for `url` (S7), never for a site at Lockdown;
/// records that Chromium goes on past it.
pub(crate) fn continues_past(store: &str, profile: &str, url: Option<&Url>, problem: crate::cert::Problem, chain: &[Vec<u8>]) -> bool {
    let Some((url, (host, port))) = url.and_then(|u| Some((u, crate::cert::host_port(u)?))) else { return false };
    let allowed = !lockdown(profile, url)
        && chain.first().is_some_and(|leaf| super::filter::cert_exceptions_for(profile).is_some_and(|e| e.allows(&host, port, leaf, problem)));
    if allowed {
        continued().insert((store.to_owned(), profile.to_owned(), host, port));
    }
    allowed
}

/// The certificate's DER bytes followed by its issuers bounded by `cert::bounded_chain`.
pub(crate) fn der_chain(cert: &X509Certificate) -> Vec<Vec<u8>> {
    let bytes = |value: Option<BinaryValue>| {
        let value = value?;
        let mut buffer = vec![0; value.size().min(crate::cert::MAX_CERT_BYTES + 1)];
        let read = value.data(Some(&mut buffer), 0);
        buffer.truncate(read);
        Some(buffer)
    };
    let mut issuers = vec![None; cert.issuer_chain_size().min(crate::cert::MAX_CHAIN)];
    cert.derencoded_issuer_chain(Some(&mut issuers));
    crate::cert::bounded_chain(std::iter::once(cert.derencoded()).chain(issuers).map(|value| bytes(value).unwrap_or_default()))
}

/// Whether the owning profile's choices put `url` at `lockdown`; before the first snapshot every
/// URL counts as one, as the request filter cancels everything until then.
pub(crate) fn lockdown(profile: &str, url: &Url) -> bool {
    super::filter::shield_for(profile).is_none_or(|s| (s.site_for)(url).level == shield::ShieldLevel::Lockdown)
}

/// Views rebuilt across the Lockdown boundary in the burst window, for all tabs: a page that keeps
/// switching, or a decision the shell does not share, cannot rebuild views forever.
const REBUILD_BURST: usize = 4;

thread_local! {
    static REBUILDS: RefCell<std::collections::VecDeque<std::time::Instant>> = RefCell::default();
}

/// What a view says instead of loading `url`, whose site is at `level`, when only one of the two is
/// at Lockdown: a Lockdown site gets a view of its own without JavaScript, and leaving Lockdown a
/// normal one. The shell rebuilds the view and loads the URL again, as typed only when the user's
/// `own`, so the new view judges a page's navigation as the page's.
pub(crate) fn across_lockdown(url: &Url, level: shield::ShieldLevel, lockdown_view: bool, own: bool, redirect: bool) -> Option<Event> {
    if !matches!(url.scheme(), "http" | "https") || (level == shield::ShieldLevel::Lockdown) == lockdown_view {
        return None;
    }
    let url = url.clone();
    // The user's own first step is not counted; its redirect hops are, so a redirect loop
    // across the boundary cannot rebuild views forever.
    if !(own && !redirect) && !REBUILDS.with(|r| crate::page::within_burst(r, REBUILD_BURST)) {
        return Some(Event::Blocked { url, message: "This page keeps switching in and out of Lockdown, so Tarn stopped it.".into(), category: None });
    }
    Some(if own { Event::ShieldLevelChanged(url) } else { Event::RebuildForLink(url) })
}

pub(crate) fn string(s: Option<&CefString>) -> String {
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// The value at `path` as a copy of its own: CEF's nested values refer into their parents, which
/// are kept until it is copied.
pub(super) fn value_at(value: Option<Value>, path: &[&str]) -> Option<Value> {
    let mut chain = vec![value?];
    for key in path {
        let next = chain.last()?.dictionary()?.value(Some(&CefString::from(*key)))?;
        chain.push(next);
    }
    chain.last()?.copy()
}

/// The bytes of a base64 answer of DevTools.
pub(crate) fn decode(data: Option<String>) -> Option<Vec<u8>> {
    let binary = base64_decode(Some(&CefString::from(data?.as_str())))?;
    let mut bytes = vec![0; binary.size()];
    (binary.data(Some(&mut bytes), 0) == bytes.len() && !bytes.is_empty()).then_some(bytes)
}

pub(crate) fn string_at(value: Option<Value>, path: &[&str]) -> Option<String> {
    value_at(value, path).filter(|v| v.get_type() == ValueType::STRING).map(|v| CefString::from(&v.string()).to_string())
}

pub(super) type HistoryEntry = Option<(Url, String)>;

/// The method of an event, read without parsing the message: DevTools writes it first. `None`
/// for a reply or another layout, which is parsed.
pub(crate) fn event_method(message: &[u8]) -> Option<&str> {
    let rest = message.strip_prefix(b"{\"method\":\"")?;
    std::str::from_utf8(&rest[..rest.iter().position(|b| *b == b'"')?]).ok()
}

// A browser Chrome makes on its own (its new tab and new window commands, a second launch) has no
// Tarn host and would open as a Chrome window with Chrome's toolbar. It is closed as soon as it
// exists and loads nothing; it is not adopted into a tab, since no page and no user asked for it.
wrap_client! {
    pub(crate) struct ChromeMadeClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(CloseAtOnce::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(NoBrowsing::new())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(NoDownloads::new())
        }
    }
}

wrap_life_span_handler! {
    struct CloseAtOnce;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(host) = browser.and_then(|b| b.host()) {
                host.close_browser(1);
            }
        }
    }
}

wrap_request_handler! {
    struct NoBrowsing;

    impl RequestHandler {
        fn on_before_browse(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _request: Option<&mut Request>, _user_gesture: i32, _is_redirect: i32) -> i32 {
            1
        }
    }
}

pub(super) fn inspector_page(url: &str) -> bool {
    url.starts_with("devtools://") || url == "about:blank"
}

wrap_request_handler! {
    pub(crate) struct InspectorRequests {
        id: u64,
    }

    impl RequestHandler {
        fn on_before_browse(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _user_gesture: i32, _is_redirect: i32) -> i32 {
            i32::from(!request.is_some_and(|r| inspector_page(&CefString::from(&r.url()).to_string())))
        }

        fn on_open_urlfrom_tab(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, target_url: Option<&CefString>, _target_disposition: WindowOpenDisposition, user_gesture: i32) -> i32 {
            super::offer_from_inspector(self.id, target_url, user_gesture);
            1
        }

        fn resource_request_handler(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _request: Option<&mut Request>, _is_navigation: i32, _is_download: i32, _request_initiator: Option<&CefString>, _disable_default_handling: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            Some(InspectorNoWeb::new())
        }
    }
}

wrap_resource_request_handler! {
    struct InspectorNoWeb;

    impl ResourceRequestHandler {
        // CEF's IO thread.
        fn on_before_resource_load(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _callback: Option<&mut Callback>) -> ReturnValue {
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
            if matches!(scheme.as_str(), "devtools" | "data" | "blob") { ReturnValue::CONTINUE } else { ReturnValue::CANCEL }
        }
    }
}

wrap_download_handler! {
    pub(crate) struct NoDownloads;

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> i32 {
            0
        }

        // Returning 1 without running the callback cancels.
        fn on_before_download(&self, _browser: Option<&mut Browser>, _download_item: Option<&mut DownloadItem>, _suggested_name: Option<&CefString>, _callback: Option<&mut BeforeDownloadCallback>) -> i32 {
            1
        }
    }
}

/// Camera and microphone requests become Tarn's own prompt, as in WebKit tabs, and Chromium keeps
/// no grant of its own; screen capture and every other permission Chrome would ask for is
/// dismissed. DISMISS, unlike DENY, writes no content setting; Chromium only counts dismissals per
/// origin.
fn media_kind(camera: bool, microphone: bool) -> Option<crate::PromptKind> {
    match (camera, microphone) {
        (true, true) => Some(crate::PromptKind::CameraAndMicrophone),
        (true, false) => Some(crate::PromptKind::Camera),
        (false, true) => Some(crate::PromptKind::Microphone),
        (false, false) => None,
    }
}

/// The prompt for CEF's media access flags; `None` for screen capture and anything else.
pub(crate) fn media_kind_of(requested: u32) -> Option<crate::PromptKind> {
    use sys::cef_media_access_permission_types_t as P;
    let (audio, video) = (P::CEF_MEDIA_PERMISSION_DEVICE_AUDIO_CAPTURE as u32, P::CEF_MEDIA_PERMISSION_DEVICE_VIDEO_CAPTURE as u32);
    (requested & !(audio | video) == 0).then(|| media_kind(requested & video != 0, requested & audio != 0)).flatten()
}

/// Chrome commands that act on the page only and draw no Chrome UI; every other one is refused.
pub(crate) const PAGE_COMMANDS: [i32; 8] =
    [sys::IDC_BACK, sys::IDC_FORWARD, sys::IDC_RELOAD, sys::IDC_RELOAD_BYPASSING_CACHE, sys::IDC_STOP, sys::IDC_CUT, sys::IDC_COPY, sys::IDC_PASTE];

wrap_navigation_entry_visitor! {
    struct HistoryUrls {
        entries: Rc<RefCell<Vec<HistoryEntry>>>,
        current: Rc<Cell<Option<usize>>>,
    }

    impl NavigationEntryVisitor {
        fn visit(&self, entry: Option<&mut NavigationEntry>, current: i32, _index: i32, _total: i32) -> i32 {
            if current == 1 {
                self.current.set(Some(self.entries.borrow().len()));
            }
            let read = |e: &mut NavigationEntry| Some((Url::parse(&CefString::from(&e.url()).to_string()).ok()?, CefString::from(&e.title()).to_string()));
            self.entries.borrow_mut().push(entry.and_then(read));
            1
        }
    }
}

/// Chromium's own history list, each entry's address and title, and the index of the current one.
pub(super) fn history_entries(browser: &Browser) -> (Vec<HistoryEntry>, Option<usize>) {
    let (entries, current) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(None)));
    if let Some(host) = browser.host() {
        host.navigation_entries(Some(&mut HistoryUrls::new(entries.clone(), current.clone())), 0);
    }
    (entries.take(), current.get())
}

/// The URLs of the history entries whose index `side` picks against the current one: where the
/// shell's step may go, since Chromium's back skips entries a page added without a gesture. A step
/// to any other URL, a same-document one included, is not the user's.
pub(crate) fn history_urls(browser: &Browser, side: impl Fn(usize, usize) -> bool) -> Vec<Url> {
    let (entries, Some(current)) = history_entries(browser) else { return Vec::new() };
    entries.into_iter().enumerate().filter(|(i, _)| side(*i, current)).filter_map(|(_, entry)| entry.map(|(url, _)| url)).collect()
}

/// Where the menu opened, as Chromium reports it; `frame_url` names a subframe only.
pub(crate) fn menu_context(p: &ContextMenuParams) -> MenuContext {
    let url = |s: CefStringUserfree| Url::parse(&CefString::from(&s).to_string()).ok();
    let page = url(p.page_url());
    let frame = url(p.frame_url()).filter(|f| Some(f) != page.as_ref());
    let kind = match p.media_type() {
        ContextMenuMediaType::IMAGE => Some("image"),
        ContextMenuMediaType::VIDEO => Some("video"),
        ContextMenuMediaType::AUDIO => Some("audio"),
        _ => None,
    };
    let editable = p.is_editable() != 0;
    // The text fills a title's `%s` only; never in an editable field, which may be a password's.
    let selection = CefString::from(&p.selection_text()).to_string();
    let selection = (!selection.is_empty()).then_some(if editable { "" } else { selection.as_str() });
    MenuContext { page, frame, link: url(p.link_url()), src: url(p.source_url()).zip(kind), selection: None, editable }.with_selection(selection)
}

/// Whether a key press with these CEF modifiers and Windows virtual-key code also goes to the shell:
/// on Windows Ctrl or Alt with a key, but not AltGr (Ctrl and Alt together types characters); on
/// macOS ⌘ or ⌃ with a key. Never a modifier alone, nor the editing and caret keys pages use with
/// the shortcut modifier.
#[cfg(not(target_os = "linux"))]
pub(crate) fn forwarded(modifiers: u32, key: i32) -> bool {
    use sys::cef_event_flags_t as F;
    let has = |flag: F| u64::from(modifiers) & flag.0 as u64 != 0;
    // F6 moves the keyboard out of the page.
    if key == 0x75 {
        return true;
    }
    // Shift, Ctrl, Alt, Caps Lock, the Windows and menu keys (Command and right Command on macOS),
    // Num Lock, Scroll Lock and their left and right codes.
    const MODIFIER_KEYS: [i32; 15] = [0x10, 0x11, 0x12, 0x14, 0x5b, 0x5c, 0x5d, 0x90, 0x91, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5];
    if MODIFIER_KEYS.contains(&key) {
        return false;
    }
    // Ctrl+Page Up and Page Down are next and previous tab; the plain Page keys stay with the page.
    if (key == 0x21 || key == 0x22)
        && has(F::EVENTFLAG_CONTROL_DOWN)
        && !has(F::EVENTFLAG_ALT_DOWN)
        && !has(F::EVENTFLAG_COMMAND_DOWN)
        && !has(F::EVENTFLAG_SHIFT_DOWN)
    {
        return true;
    }
    // Backspace, Enter, the caret keys and Delete.
    const PAGE_KEYS: [i32; 11] = [0x08, 0x0d, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2e];
    // Select all, copy, paste, cut, undo, redo (Ctrl+Y on Windows); with Shift only paste as text and redo.
    let letters: &[u8] = if has(F::EVENTFLAG_SHIFT_DOWN) {
        b"VZ"
    } else if cfg!(not(target_os = "macos")) {
        b"ACVXYZ"
    } else {
        b"ACVXZ"
    };
    let editing = u8::try_from(key).is_ok_and(|k| letters.contains(&k)) || PAGE_KEYS.contains(&key);
    #[cfg(not(target_os = "macos"))]
    return match (has(F::EVENTFLAG_CONTROL_DOWN), has(F::EVENTFLAG_ALT_DOWN)) {
        (true, true) | (false, false) => false,
        (true, false) => !editing,
        (false, true) => true,
    };
    #[cfg(target_os = "macos")]
    if has(F::EVENTFLAG_COMMAND_DOWN) { !editing } else { has(F::EVENTFLAG_CONTROL_DOWN) && !PAGE_KEYS.contains(&key) }
}

wrap_completion_callback! {
    struct Ignored;

    impl CompletionCallback {
        fn on_complete(&self) {}
    }
}

/// A completion callback for calls whose end Tarn does not wait for. CEF's `clear_http_cache`,
/// `clear_http_auth_credentials` and `close_all_connections` bind their callback into the network
/// service's reply without a null check, so `None` crashes the browser process once it arrives.
pub(crate) fn ignored() -> CompletionCallback {
    Ignored::new()
}

#[cfg(test)]
mod cert_tests {
    #[test]
    fn a_continue_counts_elsewhere_for_other_ports_and_profiles_of_its_store_only() {
        let continued: super::Continued = [("s1".to_owned(), "p1".to_owned(), "nas".to_owned(), 8006)].into();
        let elsewhere = |store, profile, host, port| super::continued_elsewhere(&continued, store, profile, host, port);
        assert!(!elsewhere("s1", "p1", "nas", 8006), "its own host and port");
        assert!(elsewhere("s1", "p1", "nas", 443), "another port of the host");
        assert!(elsewhere("s1", "p2", "nas", 8006), "another profile sharing the store");
        assert!(!elsewhere("s2", "p2", "nas", 8006), "another store remembers nothing of it");
        assert!(!elsewhere("s1", "p1", "other", 443), "another host");
    }
}
