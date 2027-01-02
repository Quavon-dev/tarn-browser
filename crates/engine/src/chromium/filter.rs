// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use cef::*;
use url::Url;

use crate::content_rules::{self, ResourceKind, RuleList, Verdict};
use crate::request_filter::{self, RequestAction, Shield};

/// Each profile's choices, by Shield key: `DataStore::shield_key` on Windows, `osr::Seat` in the
/// Rune shell, and one empty key in the macOS GPUI app, where one profile owns Chromium.
static SHIELDS: RwLock<BTreeMap<String, Arc<Shield>>> = RwLock::new(BTreeMap::new());

/// Each profile's Tarn extension rules (`DataStore::set_extension_rules`), by Shield key.
static EXTENSION_RULES: RwLock<BTreeMap<String, Arc<Vec<RuleList>>>> = RwLock::new(BTreeMap::new());

/// Each profile's certificate exceptions (S7), by Shield key.
static CERT_EXCEPTIONS: RwLock<BTreeMap<String, crate::cert::Exceptions>> = RwLock::new(BTreeMap::new());

pub(crate) fn set_cert_exceptions_for(key: &str, exceptions: Option<crate::cert::Exceptions>) {
    let mut all = CERT_EXCEPTIONS.write().unwrap_or_else(PoisonError::into_inner);
    match exceptions {
        Some(exceptions) => all.insert(key.to_owned(), exceptions),
        None => all.remove(key),
    };
}

/// Hands Chromium the certificate exceptions of the profile that owns it on macOS.
#[cfg(target_os = "macos")]
pub fn set_cert_exceptions(exceptions: crate::cert::Exceptions) {
    set_cert_exceptions_for("", Some(exceptions));
}

pub(crate) fn cert_exceptions_for(profile: &str) -> Option<crate::cert::Exceptions> {
    CERT_EXCEPTIONS.read().unwrap_or_else(PoisonError::into_inner).get(profile).cloned()
}

/// Replaces the Tarn extension rules of the profile with this Shield key: content rule lists,
/// one per install, already limited to the hosts it holds grants for. A list that does not parse
/// is left out.
pub(crate) fn set_extension_rules_for(key: &str, lists: &[String]) {
    let parsed: Vec<RuleList> = lists.iter().filter_map(|json| RuleList::parse(json).ok()).collect();
    let mut rules = EXTENSION_RULES.write().unwrap_or_else(PoisonError::into_inner);
    if parsed.is_empty() {
        rules.remove(key);
    } else {
        rules.insert(key.to_owned(), Arc::new(parsed));
    }
}

/// Applies the Tarn extension rules of the profile that owns Chromium on macOS.
#[cfg(target_os = "macos")]
pub fn set_extension_rules(lists: &[String]) {
    set_extension_rules_for("", lists);
}

fn extension_verdict(profile: &str, url: &Url, kind: &str, top: Option<&Url>) -> Verdict {
    let Some(lists) = EXTENSION_RULES.read().unwrap_or_else(PoisonError::into_inner).get(profile).cloned() else { return Verdict::Allow };
    let kind = match kind {
        "main_frame" => ResourceKind::Document,
        "sub_frame" => ResourceKind::Subdocument,
        "stylesheet" => ResourceKind::StyleSheet,
        "script" => ResourceKind::Script,
        "image" => ResourceKind::Image,
        "font" => ResourceKind::Font,
        "media" => ResourceKind::Media,
        "xhr" => ResourceKind::Fetch,
        "websocket" => ResourceKind::WebSocket,
        "ping" | "csp_report" => ResourceKind::Ping,
        _ => ResourceKind::Other,
    };
    content_rules::evaluate(lists.iter(), &content_rules::Request::new(url, top, kind))
}

/// Requests other than page loads the filter cancelled, by Shield key and host of the page shown.
static BLOCKED: Mutex<BTreeMap<(String, String), i64>> = Mutex::new(BTreeMap::new());

/// Requests other than page loads the filter cancelled since the last call, per host of the page shown.
#[cfg(target_os = "macos")]
pub fn take_blocked() -> BTreeMap<String, i64> {
    let mut hosts = BTreeMap::new();
    for ((_, host), n) in take_blocked_by_profile() {
        *hosts.entry(host).or_default() += n;
    }
    hosts
}

/// As `take_blocked`, by Shield key and host.
pub(crate) fn take_blocked_by_profile() -> BTreeMap<(String, String), i64> {
    std::mem::take(&mut *BLOCKED.lock().unwrap_or_else(PoisonError::into_inner))
}

/// As `take_blocked`, for the profile with this Shield key.
#[cfg(windows)]
pub(crate) fn take_blocked_for(key: &str) -> BTreeMap<String, i64> {
    let mut blocked = BLOCKED.lock().unwrap_or_else(PoisonError::into_inner);
    let mine: Vec<(String, String)> = blocked.keys().filter(|(k, _)| k == key).cloned().collect();
    mine.into_iter().filter_map(|k| blocked.remove(&k).map(|n| (k.1, n))).collect()
}

/// Drops the counts of a profile whose Shield key is gone.
pub(crate) fn forget_blocked(key: &str) {
    BLOCKED.lock().unwrap_or_else(PoisonError::into_inner).retain(|(k, _), _| k != key);
}

/// Replaces the Shield choices Chromium's requests are checked against. Until the first call
/// every request is cancelled.
#[cfg(target_os = "macos")]
pub fn set_shield(shield: Shield) {
    set_shield_for("", shield);
}

/// As `set_shield`, for the requests of the profile with this Shield key.
pub(crate) fn set_shield_for(key: &str, shield: Shield) {
    SHIELDS.write().unwrap_or_else(PoisonError::into_inner).insert(key.to_owned(), Arc::new(shield));
}

pub(crate) fn drop_shield(key: &str) {
    SHIELDS.write().unwrap_or_else(PoisonError::into_inner).remove(key);
    forget_blocked(key);
}

/// The choices for the requests of the profile with this Shield key; `None` refuses them all.
pub(crate) fn shield_for(profile: &str) -> Option<Arc<Shield>> {
    SHIELDS.read().unwrap_or_else(PoisonError::into_inner).get(profile).cloned()
}

/// The switched-on lists' element hiding for a frame showing `frame`, by the frame's host, while
/// the top document is on `top`; none where the profile's Shield pauses filtering for the top page.
pub(crate) fn frame_hiding_of(profile: &str, top: &Url, frame: &Url) -> Option<String> {
    let shield = shield_for(profile)?;
    let host = frame.host_str().filter(|_| matches!(frame.scheme(), "http" | "https") && (shield.site_for)(top).filtered)?;
    let css = shield.matcher.hide_css(host);
    (!css.is_empty()).then(|| crate::page_scripts::frame_hiding_script(host, &css))
}

const KINDS: [(ResourceType, &str); 19] = [
    (ResourceType::MAIN_FRAME, "main_frame"),
    (ResourceType::NAVIGATION_PRELOAD_MAIN_FRAME, "main_frame"),
    (ResourceType::SUB_FRAME, "sub_frame"),
    (ResourceType::NAVIGATION_PRELOAD_SUB_FRAME, "sub_frame"),
    (ResourceType::STYLESHEET, "stylesheet"),
    (ResourceType::SCRIPT, "script"),
    (ResourceType::WORKER, "script"),
    (ResourceType::SHARED_WORKER, "script"),
    (ResourceType::SERVICE_WORKER, "script"),
    (ResourceType::IMAGE, "image"),
    (ResourceType::FONT_RESOURCE, "font"),
    (ResourceType::OBJECT, "object"),
    (ResourceType::PLUGIN_RESOURCE, "object"),
    (ResourceType::MEDIA, "media"),
    (ResourceType::XHR, "xhr"),
    (ResourceType::PING, "ping"),
    (ResourceType::CSP_REPORT, "csp_report"),
    (ResourceType::PREFETCH, "other"),
    (ResourceType::SUB_RESOURCE, "other"),
];

fn parse(s: &CefStringUserfree) -> Option<Url> {
    Url::parse(&CefString::from(s).to_string()).ok()
}

wrap_resource_request_handler! {
    pub struct TarnFilter {
        hold: Option<String>,
        profile: String,
        store: String,
        lockdown_view: bool,
        stays_closed: bool,
        shell_download: Option<(u64, bool, String, bool)>,
        refused: bool,
    }

    impl ResourceRequestHandler {
        // On CEF's IO thread. A shell download's refused redirect goes to an address no request may
        // load instead, which `on_before_resource_load` then cancels.
        fn on_resource_redirect(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _request: Option<&mut Request>, _response: Option<&mut Response>, new_url: Option<&mut CefString>) {
            let (Some((tab, https_only, first, _)), Some(new_url)) = (&self.shell_download, new_url) else { return };
            let spelled = new_url.to_string();
            let site = |url: &Url| shield_for(&self.profile).map(|shield| (shield.site_for)(url));
            let allowed = Url::parse(&spelled).is_ok_and(|url| super::downloads::shell_hop_allowed(*tab, *https_only, first, &spelled, &url, site(&url)));
            if !allowed {
                new_url.try_set(super::downloads::REFUSED_HOP);
            }
        }

        // Runs on CEF's IO thread: reads only the snapshot and CEF's own thread-safe objects.
        fn on_before_resource_load(&self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, callback: Option<&mut Callback>) -> ReturnValue {
            if super::outdated(&self.store, self.lockdown_view || self.stays_closed) {
                return ReturnValue::CANCEL;
            }
            let (Some(request), Some(shield)) = (request, shield_for(&self.profile)) else { return ReturnValue::CANCEL };
            let Some(url) = parse(&request.url()) else { return ReturnValue::CANCEL };
            // The shell fetches a site's icon by its own rules (`favicon`); Chromium asks for it as well.
            if self.refused || request.resource_type() == ResourceType::FAVICON {
                return ReturnValue::CANCEL;
            }
            // Runs again for each redirect, and for a URL `on_resource_redirect` replaced, so every
            // hop of a shell download is checked; the shell chose its first URL.
            let spelled = CefString::from(&request.url()).to_string();
            if let Some((tab, https_only, first, waiting)) = &self.shell_download
                && !super::downloads::shell_hop_allowed(*tab, *https_only, first, &spelled, &url, Some((shield.site_for)(&url)))
            {
                if *waiting {
                    super::refuse_shell_download(*tab, first);
                }
                return ReturnValue::CANCEL;
            }
            let kind = if matches!(url.scheme(), "ws" | "wss") {
                "websocket"
            } else {
                let resource = request.resource_type();
                KINDS.iter().find(|(t, _)| *t == resource).map_or("other", |(_, k)| k)
            };
            let first_party = parse(&request.first_party_for_cookies());
            let top = browser.and_then(|b| b.main_frame()).and_then(|f| parse(&f.url())).or_else(|| first_party.clone());
            if kind != "main_frame" && !crate::nav_policy::file_subresource_allowed(&url, top.as_ref()) {
                return ReturnValue::CANCEL;
            }
            if !matches!(kind, "main_frame" | "sub_frame") && super::shared::refused_elsewhere(&self.store, &self.profile, &url) {
                return ReturnValue::CANCEL;
            }
            let referrer = parse(&request.referrer_url());
            let decided = request_filter::decide(&shield, &url, kind, top.as_ref(), first_party.as_ref(), referrer.as_ref(), self.lockdown_view);
            let extensions_act = !self.lockdown_view && matches!(url.scheme(), "http" | "https" | "ws" | "wss");
            let decided = match (&decided, extensions_act) {
                (RequestAction::Continue { upgrade, strip_referrer }, true) => match extension_verdict(&self.profile, upgrade.as_ref().unwrap_or(&url), kind, top.as_ref()) {
                    Verdict::Block => RequestAction::Cancel,
                    Verdict::MakeHttps if upgrade.is_none() && matches!(url.scheme(), "http" | "ws") => {
                        let mut secure = url.clone();
                        let scheme = if url.scheme() == "http" { "https" } else { "wss" };
                        RequestAction::Continue { upgrade: secure.set_scheme(scheme).ok().map(|_| secure), strip_referrer: *strip_referrer }
                    }
                    _ => decided,
                },
                _ => decided,
            };
            match decided {
                RequestAction::Cancel => {
                    if let Some(host) = top.as_ref().and_then(Url::host_str).filter(|_| kind != "main_frame") {
                        *BLOCKED.lock().unwrap_or_else(PoisonError::into_inner).entry((self.profile.clone(), host.to_owned())).or_default() += 1;
                    }
                    ReturnValue::CANCEL
                }
                RequestAction::Continue { upgrade, strip_referrer } => {
                    if strip_referrer {
                        request.set_referrer(None, ReferrerPolicy::NO_REFERRER);
                    }
                    if let Some(upgrade) = upgrade {
                        request.set_url(Some(&CefString::from(upgrade.as_str())));
                    }
                    self.hold.as_deref().map_or(ReturnValue::CONTINUE, |site| super::cookies::hold(site, callback))
                }
            }
        }
    }
}

wrap_request_context_handler! {
    pub(crate) struct TarnContextFilter {
        profile: String,
        store: String,
    }

    impl RequestContextHandler {
        fn resource_request_handler(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _is_navigation: i32, is_download: i32, _request_initiator: Option<&CefString>, _disable_default_handling: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            Some(TarnFilter::of(None, self.profile.clone(), self.store.clone(), (false, false), (is_download == 1).then_some(None), request.as_deref()))
        }
    }
}

impl TarnFilter {
    /// `stays_closed` as `osr::Rules` has it. For a download request of tab `download_of` (`Some(None)`: of no browser), with the shell
    /// download it belongs to (`downloads::shell_request`); one that belongs to none is refused
    /// while a shell download of its tab runs, as Chromium may make a running download's request
    /// again from a URL the shell download never had.
    pub(crate) fn of(
        hold: Option<String>,
        profile: String,
        store: String,
        (lockdown_view, stays_closed): (bool, bool),
        download_of: Option<Option<u64>>,
        request: Option<&Request>,
    ) -> ResourceRequestHandler {
        let shell_download = download_of.zip(request).and_then(|(tab, request)| {
            let first = CefString::from(&request.url()).to_string();
            let (tab, https_only, waiting) = super::downloads::shell_request(tab, &first)?;
            Some((tab, https_only, super::downloads::without_fragment(&first).to_owned(), waiting))
        });
        let refused = shell_download.is_none() && download_of.is_some_and(super::downloads::shell_running);
        Self::new(hold, profile, store, lockdown_view, stays_closed, shell_download, refused)
    }
}

/// The profile whose Shield the service workers of each Rune-shell store follow, by store: a worker
/// has no page to say which of the profiles sharing the store it runs for.
static WORKERS: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// The store's workers follow `profile` unless another profile was there first.
pub(crate) fn claim_workers(store: &str, profile: &str) {
    WORKERS.write().unwrap_or_else(PoisonError::into_inner).entry(store.to_owned()).or_insert_with(|| profile.to_owned());
}

/// Workers that followed `profile` are refused until another profile of their store claims them.
pub(crate) fn release_workers(profile: &str) {
    WORKERS.write().unwrap_or_else(PoisonError::into_inner).retain(|_, p| p != profile);
}

/// The Shield key the workers of `store` follow; one no profile has when nobody claimed them.
pub(crate) fn workers_of(store: &str) -> String {
    WORKERS.read().unwrap_or_else(PoisonError::into_inner).get(store).cloned().unwrap_or_else(|| "unclaimed".to_owned())
}

/// Requests of service workers have no browser, so CEF hands them to a handler of any request
/// context sharing the profile's storage; this context exists only to be that handler.
#[cfg(target_os = "macos")]
pub(crate) fn worker_filter(global: &mut RequestContext) -> Option<RequestContext> {
    request_context_cef_create_context_shared(Some(global), Some(&mut TarnContextFilter::new(String::new(), String::new())))
}

#[cfg(test)]
mod tests {
    use crate::nav_policy::{PopupRule, Site};

    #[test]
    fn each_profile_has_its_own_choices_and_none_until_they_are_set() {
        let at = |level| crate::request_filter::Shield { site_for: Box::new(move |_| Site::new(level)), matcher: Default::default() };
        let level = |key: &str| super::shield_for(key).map(|s| (s.site_for)(&url::Url::parse("https://a.test/").unwrap()).level);
        super::set_shield_for("filter-a", at(shield::ShieldLevel::Strict));
        super::set_shield_for("filter-b", at(shield::ShieldLevel::Standard));
        assert_eq!((level("filter-a"), level("filter-b")), (Some(shield::ShieldLevel::Strict), Some(shield::ShieldLevel::Standard)));
        super::drop_shield("filter-a");
        assert_eq!((level("filter-a"), level("filter-b")), (None, Some(shield::ShieldLevel::Standard)), "its requests are refused again");
    }

    #[test]
    fn a_stores_workers_follow_the_profile_that_came_first_until_it_goes() {
        super::claim_workers("filter-store", "first");
        super::claim_workers("filter-store", "second");
        assert_eq!(super::workers_of("filter-store"), "first");
        super::release_workers("first");
        assert!(super::shield_for(&super::workers_of("filter-store")).is_none(), "refused while nobody has them");
        super::claim_workers("filter-store", "second");
        assert_eq!(super::workers_of("filter-store"), "second");
    }

    #[test]
    fn every_frame_gets_its_host_hiding_unless_the_top_page_is_paused() {
        let site_for = |url: &url::Url| Site {
            level: shield::ShieldLevel::Standard,
            filtered: url.host_str() != Some("paused.test"),
            blocked: None,
            malware: false,
            popups: PopupRule::Default,
        };
        let matcher = shield::matcher::Matcher::new(&["##.ad\nnews.test##.promo\n"], &[], &[]);
        super::set_shield_for("", crate::request_filter::Shield { site_for: Box::new(site_for), matcher });
        let page = |u: &str| url::Url::parse(u).unwrap();
        let news = page("https://news.test/a");
        let top = super::frame_hiding_of("", &news, &news).unwrap();
        assert!(top.contains("\"news.test\"") && top.contains(".ad{") && top.contains(".promo{"), "{top}");
        let frame = super::frame_hiding_of("", &news, &page("https://ads.test/f")).unwrap();
        assert!(frame.contains(".ad{") && !frame.contains(".promo"), "{frame}");
        let paused = page("https://paused.test/");
        assert!(super::frame_hiding_of("", &paused, &paused).is_none());
        assert!(super::frame_hiding_of("", &news, &page("about:blank")).is_none());
    }
}
