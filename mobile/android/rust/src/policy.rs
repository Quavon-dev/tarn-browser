// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::{OnceLock, RwLock};

use browser_core::site::{Sets, SiteRules};

use engine::content_rules::{self, Request, ResourceKind, RuleList, Verdict};
use engine::nav_policy::{self, Asked, Decision, GateAction, LevelAction, Site, Source};
use engine::view_policy;
use shield::matcher::Matcher;
use shield::{Category, ShieldLevel};
use url::Url;

pub const ALLOW: i32 = 0;
pub const PROMPT: i32 = 1;
pub const BLOCK: i32 = 2;

pub const REBUILD: i32 = 0;
pub const CONTINUE_JS: i32 = 1;
pub const CONTINUE_NO_JS: i32 = 2;
pub const BLOCK_INSECURE: i32 = 3;

pub const VERDICT_ALLOW: i32 = 0;
pub const VERDICT_BLOCK: i32 = 1;
pub const VERDICT_MAKE_HTTPS: i32 = 2;

const SOURCES: [Source; 4] = [Source::Typed, Source::Link, Source::Popup, Source::FileOpen];

const KINDS: [(ResourceKind, &str); 11] = [
    (ResourceKind::Document, "main_frame"),
    (ResourceKind::Subdocument, "sub_frame"),
    (ResourceKind::Image, "image"),
    (ResourceKind::StyleSheet, "stylesheet"),
    (ResourceKind::Script, "script"),
    (ResourceKind::Font, "font"),
    (ResourceKind::Media, "media"),
    (ResourceKind::Fetch, "xmlhttprequest"),
    (ResourceKind::WebSocket, "websocket"),
    (ResourceKind::Ping, "ping"),
    (ResourceKind::Other, "other"),
];

static FILTERS: RwLock<Option<Matcher>> = RwLock::new(None);
static SETS: RwLock<Option<Sets>> = RwLock::new(None);

pub fn level(index: i32) -> ShieldLevel {
    usize::try_from(index).ok().and_then(|i| ShieldLevel::ALL.get(i).copied()).unwrap_or(ShieldLevel::Lockdown)
}

fn builtin(level: ShieldLevel) -> &'static RuleList {
    static LISTS: [OnceLock<RuleList>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    LISTS[level as usize].get_or_init(|| RuleList::parse(&shield::rules::builtin_rules(&level.policy())).unwrap_or_default())
}

pub fn warm() -> usize {
    ShieldLevel::ALL.iter().map(|&l| builtin(l).len()).sum()
}

pub fn install_filters(matcher: Option<Matcher>) {
    *FILTERS.write().unwrap_or_else(|e| e.into_inner()) = matcher;
}

fn filters() -> Option<Matcher> {
    FILTERS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn install_sets(incoming: Sets, keep: &[Category]) {
    SETS.write().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().install(incoming, keep);
}

fn site(url: &Url) -> Site {
    site_in(url, &SiteRules::default())
}

fn site_in(url: &Url, rules: &SiteRules) -> Site {
    let sets = SETS.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    browser_core::site::site(ShieldLevel::Standard, rules, &RefCell::new(sets), url)
}

fn listed_category(url: &Url) -> Option<Category> {
    site(url).blocked
}

/// The listed host a download from `url` waits for Keep on (threat model S11).
pub fn malware(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !site(&url).malware {
        return None;
    }
    browser_core::site::site_host(&url).map(str::to_owned)
}

pub fn web_url(url: &str) -> Option<String> {
    Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https")).map(String::from)
}

pub fn url_host(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_owned)
}

/// The category whose switched-on domain set stops a page load of `url` (`nav_policy::gate`).
/// A window a page asks for is not `from_shell`: WebView does not say whether the page itself or a
/// frame in it asked, so a site's "Allow" lifts no list and only its "Block" adds to this
/// (`popup_allowed`).
/// `exceptions` is the tab's JSON list of malware hosts the user chose Visit Anyway for.
pub fn listed(url: &str, from_shell: bool, exceptions: &str) -> Option<Category> {
    let url = Url::parse(url).ok()?;
    let hosts = serde_json::from_str::<Vec<String>>(exceptions).unwrap_or_default().into_iter().collect();
    let rules = SiteRules { exceptions: std::rc::Rc::new(RefCell::new(hosts)), ..SiteRules::default() };
    match nav_policy::gate(site_in(&url, &rules).blocked, true, from_shell, false) {
        GateAction::Warn(category) | GateAction::Notice(category) => Some(category),
        GateAction::Allow | GateAction::Cancel => None,
    }
}

fn site_rules(json: &str) -> SiteRules {
    let rules = SiteRules::default();
    rules.set_from_json(&serde_json::from_str(json).unwrap_or_default());
    rules
}

/// Whether the filter lists apply to the page `url`: not on a site the user paused blocking for in
/// `rules`, the tab's `blocking` prop. The built-in rules and the domain sets always do.
pub fn filtered(url: &str, rules: &str) -> bool {
    Url::parse(url).map_or(true, |url| site_in(&url, &site_rules(rules)).filtered)
}

pub fn paused(rules: &str) -> Vec<String> {
    let mut hosts: Vec<String> = site_rules(rules).paused.take().into_iter().collect();
    hosts.sort();
    hosts
}

/// Whether the user lets the page `opener` open windows at all; `listed` judges where they lead.
pub fn popup_allowed(opener: &str, rules: &str) -> bool {
    Url::parse(opener).map_or(true, |url| nav_policy::popup_allowed(site_in(&url, &site_rules(rules)), None))
}

pub fn hiding_script(url: &str) -> Option<String> {
    let url = Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = browser_core::site::site_host(&url)?;
    let css = filters()?.hide_css(host);
    (!css.is_empty()).then(|| engine::page_scripts::frame_hiding_script(host, &css))
}

pub fn decide(url: &str, source: i32) -> i32 {
    let source = usize::try_from(source).ok().and_then(|i| SOURCES.get(i).copied()).unwrap_or(Source::Link);
    match Url::parse(url).map_or(Decision::Block, |url| nav_policy::decide(&url, source)) {
        Decision::Allow => ALLOW,
        Decision::Prompt => PROMPT,
        Decision::Block => BLOCK,
    }
}

pub fn level_action(url: &str, site: i32, view: i32, from_shell: bool) -> i32 {
    let Ok(url) = Url::parse(url) else {
        return BLOCK_INSECURE;
    };
    match nav_policy::level_action(Site::new(level(site)), level(view), true, from_shell, &url) {
        LevelAction::Rebuild => REBUILD,
        LevelAction::Continue { javascript: true } => CONTINUE_JS,
        LevelAction::Continue { javascript: false } => CONTINUE_NO_JS,
        LevelAction::BlockInsecure => BLOCK_INSECURE,
    }
}

pub fn remade_level(held: i32, before: i32, now: i32) -> i32 {
    nav_policy::remade_level(level(held), level(before), level(now)) as i32
}

/// Whether the load the user started with Open Anyway for `allowed` still goes there at `hop`.
pub fn opened_anyway(allowed: &str, hop: &str) -> bool {
    let (Ok(allowed), Ok(hop)) = (Url::parse(allowed), Url::parse(hop)) else {
        return false;
    };
    nav_policy::OpenedAnyway::new(allowed).covers(&hop)
}

pub fn asked(target: &str, get: bool, under_way: Option<(&str, bool)>, displaced: Option<&str>) -> i32 {
    match nav_policy::asked(target, get, under_way, displaced) {
        Asked::UnderWay => 0,
        Asked::Displaced => 1,
        Asked::Displacing => 2,
        Asked::Unannounced => 3,
    }
}

pub fn into_private_network(target: &str, from: Option<&str>, user_started: bool, level_index: i32) -> bool {
    let Ok(target) = Url::parse(target) else {
        return true;
    };
    let from = from.and_then(|f| Url::parse(f).ok());
    nav_policy::into_private_network(&target, from.as_ref(), user_started, level(level_index).policy().block_private_network)
}

pub fn may_ask_credentials(challenge: &str, page: Option<&str>, failures: i32) -> bool {
    let (Ok(challenge), Ok(failures)) = (Url::parse(challenge), u32::try_from(failures)) else {
        return false;
    };
    let page = page.and_then(|p| Url::parse(p).ok());
    view_policy::may_ask_credentials(&challenge, page.as_ref(), failures)
}

/// Whether a TLS failure on `url` is answered by a certificate the user confirmed in this profile
/// (threat model S7): never at Lockdown, and only for exactly this leaf certificate.
pub fn cert_allowed(url: &str, primary: i32, leaf: &[u8], exceptions: &str, level_index: i32) -> bool {
    let (Ok(url), Ok(list)) = (Url::parse(url), serde_json::from_str::<serde_json::Value>(exceptions)) else {
        return false;
    };
    let Some((host, port)) = engine::cert::host_port(&url).filter(|_| level(level_index) != ShieldLevel::Lockdown) else {
        return false;
    };
    let confirmed = engine::cert::Exceptions::default();
    confirmed.set(engine::cert::Exception::list_from_json(&list));
    confirmed.allows(&host, port, leaf, engine::cert::Problem::from_android(i64::from(primary)))
}

fn kind_names(kind: i32) -> (ResourceKind, &'static str) {
    usize::try_from(kind).ok().and_then(|i| KINDS.get(i).copied()).unwrap_or((ResourceKind::Other, "other"))
}

pub(crate) fn resource_kind(kind: i32) -> ResourceKind {
    kind_names(kind).0
}

/// `filtered`: the filter lists apply to the page (`filtered`).
pub fn verdict(url: &str, top: Option<&str>, kind: i32, level_index: i32, filtered: bool) -> i32 {
    verdict_with(builtin(level(level_index)), url, top, kind, filtered)
}

/// `verdict` with `list` in place of the built-in rules of a level.
pub fn verdict_with(list: &RuleList, url: &str, top: Option<&str>, kind: i32, filtered: bool) -> i32 {
    let Ok(parsed) = Url::parse(url) else {
        return VERDICT_BLOCK;
    };
    let top_url = top.and_then(|t| Url::parse(t).ok());
    let (kind, adblock_kind) = kind_names(kind);
    let request = Request { url: &parsed, top: top_url.as_ref(), kind };
    let verdict = content_rules::evaluate([list], &request);
    if verdict == Verdict::Block {
        return VERDICT_BLOCK;
    }
    if kind == ResourceKind::Subdocument && nav_policy::gate(listed_category(&parsed), false, false, false) == GateAction::Cancel {
        return VERDICT_BLOCK;
    }
    if filtered && adblock_kind != "main_frame" && filters().is_some_and(|m| m.blocks(url, top.unwrap_or_default(), adblock_kind)) {
        return VERDICT_BLOCK;
    }
    match verdict {
        Verdict::Allow => VERDICT_ALLOW,
        Verdict::Block => VERDICT_BLOCK,
        Verdict::MakeHttps => VERDICT_MAKE_HTTPS,
    }
}

/// The address an extension's download starts at: on https where its site's level asks for it;
/// `None` where `engine::tarn_ext::download_hop_allowed` refuses it (S10, S18).
pub fn extension_download_url(url: &str, site: i32) -> Option<String> {
    let (mut url, level) = (Url::parse(url).ok()?, level(site));
    let https_only = level.policy().https_only;
    if nav_policy::upgrades_to_https(&url, https_only) {
        url.set_scheme("https").ok()?;
    }
    hop_allowed(&url, https_only, level).then(|| url.to_string())
}

/// Whether an extension's download that started at a site of level `start` may go on to `url`, whose site is at `site`.
pub fn extension_download_allowed(url: &str, start: i32, site: i32) -> bool {
    Url::parse(url).is_ok_and(|u| hop_allowed(&u, level(start).policy().https_only, level(site)))
}

fn hop_allowed(url: &Url, https_only: bool, level: ShieldLevel) -> bool {
    engine::tarn_ext::download_hop_allowed(url, https_only, Site { level, ..site(url) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: i32 = 0;
    const SUB_FRAME: i32 = 1;
    const IMAGE: i32 = 2;
    const SCRIPT: i32 = 4;
    const FETCH: i32 = 7;

    #[test]
    fn only_a_confirmed_leaf_passes_a_tls_failure_and_never_at_lockdown() {
        let leaf = b"leaf";
        let list = serde_json::json!([{ "host": "nas.local", "port": 5001, "fingerprint": engine::cert::fingerprint(leaf) }]).to_string();
        let (untrusted, standard, lockdown) = (3, 0, 2);
        assert!(cert_allowed("https://NAS.local:5001/x", untrusted, leaf, &list, standard));
        assert!(!cert_allowed("https://nas.local:5001/", untrusted, leaf, &list, lockdown));
        assert!(!cert_allowed("https://nas.local:5001/", untrusted, b"other", &list, standard));
        assert!(!cert_allowed("https://nas.local/", untrusted, leaf, &list, standard));
        assert!(!cert_allowed("https://nas.local:5001/", untrusted, leaf, "not json", standard));
    }

    #[test]
    fn every_builtin_rule_is_understood() {
        for l in ShieldLevel::ALL {
            let json = shield::rules::builtin_rules(&l.policy());
            let rules: Vec<serde_json::Value> = serde_json::from_str(&json).expect("built-in rules are JSON");
            assert_eq!(builtin(l).len(), rules.len(), "{l:?}");
        }
        assert!(warm() > 0);
    }

    #[test]
    fn credentials_only_for_the_page_origin() {
        let page = Some("https://a.test/x");
        assert!(may_ask_credentials("https://a.test/", page, 0));
        assert!(!may_ask_credentials("https://a.test/", page, 3));
        assert!(!may_ask_credentials("https://b.test/", page, 0));
        assert!(!may_ask_credentials("https://a.test/", None, 0));
        assert!(!may_ask_credentials("https://a.test/", page, -1));
        assert!(!may_ask_credentials("not a url", page, 0));
    }

    #[test]
    fn navigation_codes() {
        assert_eq!(decide("https://example.com/", 1), ALLOW);
        assert_eq!(decide("mailto:a@example.com", 1), PROMPT);
        assert_eq!(decide("javascript:alert(1)", 1), BLOCK);
        assert_eq!(decide("data:text/html,x", 1), BLOCK);
        assert_eq!(decide("intent://x#Intent;end", 2), PROMPT);
        assert_eq!(decide("not a url", 1), BLOCK);
        assert_eq!(decide("https://example.com/", 99), ALLOW);
        assert_eq!(decide("file:///data/opened/0/a.html", 3), ALLOW);
        for source in [0, 1, 2, 99] {
            assert_eq!(decide("file:///data/opened/0/a.html", source), BLOCK);
        }
    }

    #[test]
    fn level_codes() {
        assert_eq!(level_action("https://a.test/", 0, 0, false), CONTINUE_JS);
        assert_eq!(level_action("https://a.test/", 2, 2, false), CONTINUE_NO_JS);
        assert_eq!(level_action("https://a.test/", 2, 0, false), CONTINUE_NO_JS, "a page-initiated load keeps the stricter level");
        assert_eq!(level_action("https://a.test/", 2, 0, true), REBUILD);
        assert_eq!(level_action("http://a.test/", 1, 0, false), BLOCK_INSECURE);
        assert_eq!(level_action("not a url", 0, 0, true), BLOCK_INSECURE);
        assert_eq!((remade_level(2, 0, 0), remade_level(2, 2, 0), remade_level(0, 0, 1)), (2, 0, 1));
        assert_eq!(level(-1), ShieldLevel::Lockdown, "an unknown level is the strictest");
        assert_eq!(level(7), ShieldLevel::Lockdown);
    }

    #[test]
    fn page_initiated_loads_cannot_enter_the_local_network() {
        assert!(into_private_network("http://192.168.1.1/", Some("https://public.test/"), false, 0));
        assert!(into_private_network("http://localhost:8771/", None, false, 0));
        assert!(!into_private_network("http://localhost:8771/", Some("https://public.test/"), true, 0), "the user may");
        assert!(!into_private_network("http://localhost:8771/b", Some("http://localhost:8771/a"), false, 0));
        assert!(!into_private_network("https://public.test/", Some("https://other.test/"), false, 0));
        assert!(into_private_network("not a url", None, true, 0));
    }

    #[test]
    fn open_anyway_holds_for_its_host_only() {
        assert!(opened_anyway("http://192.168.1.1/", "https://192.168.1.1:8443/login"));
        assert!(!opened_anyway("http://192.168.1.1/", "http://192.168.1.2/"));
        assert!(!opened_anyway("http://nas.local/", "https://public.test/"));
        assert!(!opened_anyway("http://nas.local/", "not a url"));
    }

    #[test]
    fn shield_codes() {
        let public = Some("https://public.test/");
        assert_eq!(verdict("http://127.0.0.1:8765/pixel", public, IMAGE, 0, true), VERDICT_BLOCK);
        assert_eq!(verdict("http://localhost:8765/pixel", public, IMAGE, 0, true), VERDICT_BLOCK);
        assert_eq!(verdict("http://localhost:8765/pixel", Some("http://localhost:8765/"), IMAGE, 0, true), VERDICT_ALLOW);
        assert_eq!(verdict("http://localhost:8765/", Some("http://localhost:8765/"), MAIN, 0, true), VERDICT_ALLOW);
        assert_eq!(verdict("http://example.com/", Some("http://example.com/"), MAIN, 1, true), VERDICT_MAKE_HTTPS);
        assert_eq!(verdict("http://example.com/", Some("http://example.com/"), MAIN, 0, true), VERDICT_ALLOW);
        assert_eq!(verdict("http://example.com/", None, SUB_FRAME, 7, true), VERDICT_MAKE_HTTPS);
        assert_eq!(verdict("not a url", public, IMAGE, 0, true), VERDICT_BLOCK);
    }

    #[test]
    fn filter_lists_block_subresources_but_not_pages() {
        install_filters(Some(Matcher::new(&["||ads.test^\n"], &[], &[])));
        let page = Some("http://public.test/filter");
        assert_eq!(verdict("http://ads.test/banner.js", page, SCRIPT, 0, true), VERDICT_BLOCK);
        assert_eq!(verdict("http://ads.test/", Some("http://ads.test/"), MAIN, 0, true), VERDICT_ALLOW, "the navigation gate judges pages");
        assert_eq!(verdict("http://ok.test/app.js", page, SCRIPT, 0, true), VERDICT_ALLOW);
        let paused = r#"{"paused":["public.test"]}"#;
        assert!(!filtered("http://public.test/filter", paused) && !filtered("https://PUBLIC.test./", paused));
        assert!(filtered("http://www.public.test/", paused) && filtered("http://ok.test/", paused));
        assert!(filtered("http://public.test/", "{}") && filtered("http://public.test/", "not json") && filtered("not a url", paused));
        assert_eq!(verdict("http://ads.test/banner.js", page, SCRIPT, 0, filtered("http://public.test/filter", paused)), VERDICT_ALLOW);
        assert_eq!(verdict("http://ads.test/banner.js", page, SCRIPT, 0, filtered("http://ok.test/", paused)), VERDICT_BLOCK);
        assert_eq!(verdict("http://127.0.0.1/pixel", page, IMAGE, 0, false), VERDICT_BLOCK, "a pause opens no private address");
        assert_eq!(verdict("http://ok.test/", Some("http://ok.test/"), MAIN, 1, false), VERDICT_MAKE_HTTPS, "nor plain HTTP");
        install_filters(Some(Matcher::new(&[], &["||tracker.test^$third-party\n"], &[])));
        assert_eq!(
            verdict("http://tracker.test/collect", None, FETCH, 0, true),
            VERDICT_BLOCK,
            "a service worker's request has no top page and counts as third-party"
        );
        install_filters(Some(Matcher::new(&["##.ad-slot\nexample.test##.promo\n"], &[], &[])));
        let script = hiding_script("https://www.example.test/a").unwrap();
        assert!(script.contains(".ad-slot") && script.contains(".promo") && script.contains("www.example.test"), "{script}");
        assert!(!hiding_script("https://other.test/").unwrap().contains(".promo"));
        assert_eq!(hiding_script("data:text/html,x"), None);
        install_filters(Some(Matcher::new(&["##.ad-slot\n"], &[], &[]).only(false, true, true)));
        assert_eq!(hiding_script("https://www.example.test/a"), None, "the ads switch turns element hiding off");
        install_filters(None);
        assert_eq!(verdict("http://ads.test/banner.js", page, SCRIPT, 0, true), VERDICT_ALLOW);
        assert_eq!(hiding_script("https://www.example.test/a"), None);
    }

    #[test]
    fn a_download_hop_is_read_once_and_compared_by_host() {
        assert_eq!(web_url("https://x.example\\@b.example/f").as_deref(), Some("https://x.example/@b.example/f"));
        assert_eq!(url_host("https://x.example\\@b.example/f").as_deref(), Some("x.example"));
        assert_eq!(web_url("https://a@b@c.example/f").as_deref(), Some("https://a%40b@c.example/f"));
        assert_eq!(url_host("https://user:pw@b.example/f").as_deref(), Some("b.example"));
        assert_eq!(web_url("https://B\u{fc}cher.example/").as_deref(), Some("https://xn--bcher-kva.example/"));
        assert_eq!(url_host("https://B\u{fc}cher.example/").as_deref(), Some("xn--bcher-kva.example"));
        assert_eq!(url_host("http://[::1]:8080/f").as_deref(), Some("[::1]"));
        assert_eq!(web_url("ftp://b.example/f"), None);
        assert_eq!(web_url("not a url"), None);
        assert_eq!(url_host("not a url"), None);
    }

    #[test]
    fn switched_on_domain_sets_stop_pages_and_frames() {
        let set = |host: &str| shield::domains::DomainSet::from_bytes(&shield::domains::DomainSet::encode([host])).map(std::sync::Arc::new);
        let sets = Sets { malware: set("evil.test"), adult: set("adult.test"), popups: set("popup.test"), ..Sets::default() };
        install_sets(sets.clone(), &[Category::Malware, Category::Popups]);
        assert_eq!(listed("https://evil.test/x", true, "[]"), Some(Category::Malware));
        assert_eq!(listed("https://adult.test/", true, "[]"), None, "a switched-off category stays empty");
        assert_eq!(listed("https://popup.test/", true, "[]"), None, "the user's own load skips the pop-up set");
        assert_eq!(listed("https://popup.test/", false, "[]"), Some(Category::Popups));
        assert_eq!(listed("https://ok.test/", false, "[]"), None);
        assert_eq!(listed("https://evil.test/frame", false, "[]"), Some(Category::Malware), "a frame redirected onto the list is cancelled");
        assert_eq!(listed("https://evil.test/x", true, r#"["evil.test"]"#), None, "Visit Anyway lets the host through");
        assert_eq!(listed("https://evil.test/x", true, r#"["other.test"]"#), Some(Category::Malware));
        assert_eq!(malware("https://evil.test/setup.exe").as_deref(), Some("evil.test"));
        assert_eq!(malware("https://EVIL.test./setup.exe").as_deref(), Some("evil.test"));
        assert_eq!(malware("https://evil.test\\@ok.test/f").as_deref(), Some("evil.test"));
        assert_eq!(malware("https://ok.test@evil.test/f").as_deref(), Some("evil.test"));
        assert_eq!(malware("https://popup.test/a.zip"), None);
        assert_eq!(malware("not a url"), None);
        assert_eq!(verdict("https://evil.test/frame", Some("https://ok.test/"), SUB_FRAME, 0, true), VERDICT_BLOCK);
        assert_eq!(verdict("https://evil.test/frame", Some("https://ok.test/"), SUB_FRAME, 0, false), VERDICT_BLOCK, "a pause keeps malware out");
        assert_eq!(verdict("https://evil.test/a.png", Some("https://ok.test/"), IMAGE, 0, true), VERDICT_ALLOW, "lists judge other requests");
        let standard = ShieldLevel::ALL.iter().position(|l| *l == ShieldLevel::Standard).unwrap() as i32;
        assert_eq!(extension_download_url("https://evil.test/a.zip", standard), None, "an extension's download never starts on a list");
        assert!(!extension_download_allowed("https://popup.test/a.zip", standard, standard), "nor follows a hop onto one");
        install_sets(sets, &[]);
        assert_eq!(listed("https://evil.test/x", true, "[]"), None);
    }

    #[test]
    fn a_site_the_user_blocks_opens_no_windows() {
        let rules = r#"{"popups":{"https://shop.test":"block","https://bank.test":"allow"}}"#;
        assert!(!popup_allowed("https://shop.test/a", rules) && !popup_allowed("https://shop.test./", rules));
        assert!(popup_allowed("https://shop.test:8443/", rules) && popup_allowed("http://shop.test/", rules), "a choice holds for one origin");
        assert!(popup_allowed("https://bank.test/", rules) && popup_allowed("https://other.test/", rules));
        assert!(popup_allowed("https://shop.test/", "{}") && popup_allowed("https://shop.test/", "not json"));
    }

    #[test]
    fn an_extensions_download_stays_off_the_local_network_lockdown_and_plain_http_where_asked() {
        let index = |l: ShieldLevel| ShieldLevel::ALL.iter().position(|x| *x == l).unwrap() as i32;
        let (standard, strict, lockdown) = (index(ShieldLevel::Standard), index(ShieldLevel::Strict), index(ShieldLevel::Lockdown));
        assert_eq!(extension_download_url("https://files.test/a.zip", standard).as_deref(), Some("https://files.test/a.zip"));
        assert_eq!(extension_download_url("http://files.test/a.zip", strict).as_deref(), Some("https://files.test/a.zip"), "Strict asks for https");
        assert_eq!(extension_download_url("http://files.test/a.zip", standard).as_deref(), Some("http://files.test/a.zip"));
        assert_eq!(extension_download_url("https://files.test/a.zip", lockdown), None);
        assert_eq!(extension_download_url("http://192.168.1.1/a.zip", standard), None, "never into the local network");
        assert!(extension_download_allowed("https://cdn.test/a.zip", standard, standard));
        assert!(!extension_download_allowed("http://cdn.test/a.zip", strict, standard), "a download started on https stays there");
        assert!(!extension_download_allowed("https://cdn.test/a.zip", standard, lockdown));
        assert!(!extension_download_allowed("http://10.0.0.1/a.zip", standard, standard));
    }
}
