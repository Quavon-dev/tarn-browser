// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::time::{Duration, Instant};

use browser_core::ext_package;
use browser_core::space_card::SpaceDraft;
use browser_core::tarn_ext::router::IDLE;
use engine::tarn_ext::FrameNav;
use serde_json::json;
use store::InstalledExtension;

use super::*;
use crate::data::Memory;
use crate::device::ext;

type TestShell = Shell<Memory>;
const ID: &str = "0123456789abcdef0123456789abcdef";

fn fixture(dir: &Path, extra: &[&str], hosts: &[&str]) {
    let mut permissions = vec!["storage", "alarms", "declarativeNetRequest", "contextMenus"];
    permissions.extend(extra);
    let manifest = json!({
        "manifest_version": 3, "name": "Shop Helper", "version": "1.0",
        "browser_specific_settings": {"tarn": {"runtime": 1}},
        "permissions": permissions,
        "host_permissions": hosts,
        "content_scripts": [{"matches": ["*://*.shop.test/*"], "js": ["c.js"], "css": ["c.css"]}],
        "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": true, "path": "rules.json"}]},
        "background": {"service_worker": "bg.js"},
        "action": {"default_popup": "popup.html", "default_title": "Helper"},
        "options_ui": {"page": "options.html"},
    });
    let files = [
        ("manifest.json", manifest.to_string()),
        ("c.js", "chrome.storage.local.set({seen: location.host});".to_owned()),
        ("c.css", "body { outline: 1px solid red }".to_owned()),
        ("bg.js", "chrome.runtime.onMessage.addListener((m, s, r) => r('pong'));".to_owned()),
        ("popup.html", "<!doctype html><script src=\"popup.js\"></script>".to_owned()),
        ("popup.js", "chrome.action.setBadgeText({text: '1'});".to_owned()),
        ("options.html", "<!doctype html><p>options</p>".to_owned()),
        ("rules.json", r#"[{"id":1,"action":{"type":"block"},"condition":{"urlFilter":"||ads.test^","resourceTypes":["script"]}}]"#.to_owned()),
    ];
    std::fs::create_dir_all(dir).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    shell: TestShell,
    profile: Id,
    store_id: String,
    tab: TabKey,
}

fn setup() -> Setup {
    setup_from("file")
}

fn setup_from(source: &str) -> Setup {
    setup_with(source, &[])
}

/// An install that asks for `apis` too, each switched on.
fn setup_with(source: &str, apis: &[&str]) -> Setup {
    setup_in(source, apis, &[])
}

/// An install whose `host_permissions` are `hosts`.
fn setup_in(source: &str, apis: &[&str], hosts: &[&str]) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    let profile = shell.extension_profile().unwrap();
    let path = shell.ext.root.join(profile.to_string()).join(ID).join("1");
    fixture(&path, apis, hosts);
    let row = InstalledExtension {
        profile_id: profile,
        install_id: ID.into(),
        source: source.into(),
        path: path.to_string_lossy().into_owned(),
        name: "Shop Helper".into(),
        version: "1.0".into(),
        sha256: ext_package::tree_sha256(&path).unwrap(),
        archive_sha256: String::new(),
        permissions: "declarativeNetRequest".into(),
        enabled: true,
        all_sites: false,
        owner_id: 0,
        asset: String::new(),
        release_tag: String::new(),
        tarn_runtime: true,
        api_switches: apis.iter().fold(String::new(), |on, api| browser_core::tarn_ext::grants::set_api(&on, api, true)),
    };
    shell.core.disk.put_extension(&row).unwrap();
    shell.load_extensions(profile);
    let store_id = shell.store_id(false, profile).unwrap();
    shell.navigate("https://shop.test/cart");
    let tab = shell.model.active.unwrap();
    let page = json!({ "url": "https://shop.test/cart", "title": "Cart", "canGoBack": false, "canGoForward": false });
    shell.event(tab, "committed", &page, 1);
    Setup { _dir: dir, shell, profile, store_id, tab }
}

fn world() -> World {
    World::for_install(ID).unwrap()
}

fn gate(s: &mut Setup, url: &str, now: Instant) -> Vec<usize> {
    let url = Url::parse(url).unwrap();
    let tab = format!("n{}", s.tab.id);
    let store = s.store_id.clone();
    s.shell.gate(&tab, &store, &world(), &FrameNav { url: &url, top: &url, main_frame: true }, now)
}

fn message(s: &mut Setup, body: Value) -> Vec<Effect> {
    let data = json!({ "world": world().name(), "frame": 0, "json": body.to_string() });
    let tab = s.tab;
    s.shell.event(tab, MESSAGE, &data, 2)
}

fn posts_to_tab(effects: &[Effect], tab: TabKey) -> Vec<Value> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Command(k, POST, args) if *k == tab => serde_json::from_str(args["json"].as_str()?).ok(),
            _ => None,
        })
        .collect()
}

#[test]
fn turning_every_site_off_takes_back_an_app_extensions_rules() {
    let mut s = setup_from("appex");
    let rules = |s: &Setup| ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap_or_default();
    assert!(!rules(&s).is_empty(), "an App extension uses every site it lists while the setting is on");
    let every_site = browser_core::onboarding::privacy::CHOICES.iter().find(|c| c.switch.key == browser_core::extensions::EVERY_SITE_SETTING).unwrap();
    s.shell.set_choice(every_site.switch, false);
    assert!(rules(&s).is_empty(), "its rules are taken back at once: {:?}", rules(&s));
}

#[test]
fn loading_hands_the_engine_scripts_pages_and_no_rules_without_a_grant() {
    let s = setup();
    let scripts = ext::SCRIPTS.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].world, world());
    assert_eq!(scripts[0].scripts[0].css, ["body { outline: 1px solid red }"]);
    let rules = ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    assert!(rules.is_empty(), "no DNR rules before the user allows a site: {rules:?}");
    let package = s.shell.ext.rt.loaded(s.profile, ID).unwrap().package.clone();
    let served = ext::SERVED.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    let popup = served(&package.target_url("popup.html").unwrap());
    assert_eq!((popup.status, popup.csp), (200, Some(browser_core::tarn_ext::resources::PAGE_CSP)));
    let outside = Url::parse(&format!("tarn-extension://{}/%2e%2e/%2e%2e/secret", package.origin_id)).unwrap();
    assert_ne!(served(&outside).status, 200);
}

#[test]
fn a_site_runs_scripts_only_after_the_user_allows_it() {
    let mut s = setup();
    let now = Instant::now();
    assert!(gate(&mut s, "https://shop.test/cart", now).is_empty());
    let ask = s.shell.active_ask().cloned().unwrap();
    assert_eq!((ask.host.as_str(), ask.badge.as_str()), ("shop.test", "Unverified · file"));
    assert!(gate(&mut s, "https://shop.test/cart", now).is_empty());
    assert_eq!(s.shell.ext.asks.len(), 1, "asked once per session");
    assert!(gate(&mut s, "https://news.test/", now).is_empty(), "a site the extension does not list");
    let effects = s.shell.answer_ask(true, false, now);
    assert_eq!(effects, vec![Effect::Command(s.tab, "reload", Value::Null)]);
    assert_eq!(gate(&mut s, "https://shop.test/cart", now), vec![0]);
    let rules = ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    assert_eq!(rules.len(), 1, "the rules act where the extension holds a grant");
    assert!(rules[0].1.contains("shop.test"), "{}", rules[0].1);
    assert!(gate(&mut s, "https://shop.test/cart", now + Duration::from_secs(3601)).is_empty(), "Allow Once ends after an hour");
    s.shell.extensions_tick(now + Duration::from_secs(3601));
    assert!(ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap().is_empty());
}

#[test]
fn a_remembered_answer_is_stored_and_never_asked_again() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(false, true, now);
    assert_eq!(s.shell.core.disk.extension_hosts(s.profile, ID).unwrap(), [("shop.test".to_owned(), false)]);
    s.shell.ext.rt.session.forget(s.profile, None);
    assert!(gate(&mut s, "https://shop.test/", now).is_empty());
    assert!(s.shell.ext.asks.is_empty());
}

#[test]
fn storage_and_messages_go_through_the_router() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, true, now);
    let effects = message(&mut s, json!({"id": 1, "call": "storage.set", "args": [{"seen": "shop.test"}]}));
    let replies = posts_to_tab(&effects, s.tab);
    assert!(replies.iter().any(|r| r["id"] == 1 && r.get("error").is_none()), "{replies:?}");
    assert_eq!(s.shell.core.disk.extension_storage(s.profile, ID).unwrap(), [("seen".to_owned(), "\"shop.test\"".to_owned())]);
    let effects = message(&mut s, json!({"id": 2, "call": "runtime.sendMessage", "args": ["ping"]}));
    assert!(posts_to_tab(&effects, s.tab).is_empty(), "the reply waits for the background page");
    let page = s.shell.page_views().pop().expect("the background page starts on the first message");
    assert_eq!((page.kind, page.world.as_str()), (PageKind::Background, world().name()));
    assert!(page.url.ends_with("/_tarn/background.html") && page.bootstrap.contains("\"page\":true"));
    let ready = json!({"world": world().name(), "json": json!({"id": null, "call": "ready", "args": []}).to_string()});
    let delivered = s.shell.page_message(s.profile, ID, PageKind::Background, &ready, now);
    let events: Vec<Value> =
        delivered.iter().filter_map(|e| if let Effect::PagePost(_, PageKind::Background, json) = e { serde_json::from_str(json).ok() } else { None }).collect();
    assert_eq!(events[0]["event"], "runtime.onStartup", "a load queues the startup event for the background's first start");
    let delivery = events[1].clone();
    assert_eq!(delivery["message"], "ping");
    let reply = json!({"world": world().name(), "json": json!({"id": null, "call": "reply", "args": [delivery["delivery"], "pong"]}).to_string()});
    let effects = s.shell.page_message(s.profile, ID, PageKind::Background, &reply, now);
    assert!(posts_to_tab(&effects, s.tab).iter().any(|r| r["id"] == 2 && r["result"] == "pong"));
    s.shell.extensions_tick(Instant::now() + IDLE + Duration::from_secs(1));
    assert!(s.shell.page_views().is_empty(), "an idle background page stops");
}

#[test]
fn a_context_menu_item_reaches_the_tabs_prop_and_a_choice_its_background() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, true, now);
    message(&mut s, json!({"id": 1, "call": "runtime.sendMessage", "args": ["ping"]}));
    let call = |call: &str, args: Value| json!({"world": world().name(), "json": json!({"id": 9, "call": call, "args": args}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &call("ready", json!([])), now);
    s.shell.page_message(
        s.profile,
        ID,
        PageKind::Background,
        &call("contextMenus.create", json!([{"id": "look", "title": "Look up %s", "contexts": ["selection"]}])),
        now,
    );
    let prop = s.shell.views().into_iter().find(|v| v.key == s.tab).unwrap().extension_menu;
    let at = engine::tarn_ext::MenuContext { page: Url::parse("https://shop.test/cart").ok(), selection: Some(String::new()), ..Default::default() };
    let listed = browser_core::tarn_ext::router::PageMenu::from_json(&prop).entries(&at);
    assert_eq!((listed[0].1.as_str(), listed[0].2[0].title.as_str()), ("Shop Helper", "Look up"), "the selection's text is read once chosen");
    let chosen = |url: &str| json!({"install": ID, "id": "look", "ctx": at.clone().with_selection(Some("green tea")).to_json(), "url": url});
    let tab = s.tab;
    let effects = s.shell.event(tab, MENU, &chosen("https://shop.test/other"), 3);
    let heard: Vec<Value> =
        effects.iter().filter_map(|e| if let Effect::PagePost(_, PageKind::Background, json) = e { serde_json::from_str(json).ok() } else { None }).collect();
    assert_eq!(heard[0]["event"], "contextMenus.onClicked");
    assert_eq!((heard[0]["args"][0]["selectionText"].as_str(), heard[0]["args"][0]["pageUrl"].as_str()), (Some("green tea"), Some("https://shop.test/cart")));
    assert!(s.shell.event(tab, MENU, &chosen("https://news.test/"), 4).is_empty(), "a selection read from another site is dropped");
}

#[test]
fn the_page_world_cannot_speak_for_an_extension() {
    let mut s = setup();
    let forged = json!({ "world": "", "frame": 0, "json": json!({"id": 1, "call": "storage.set", "args": [{"x": 1}]}).to_string() });
    let tab = s.tab;
    assert!(s.shell.event(tab, MESSAGE, &forged, 2).is_empty());
    let ungranted = message(&mut s, json!({"id": 1, "call": "storage.set", "args": [{"x": 1}]}));
    assert!(ungranted.is_empty(), "a main frame without a grant is not heard");
    let from_page = json!({"world": "tarn-ext-ffff", "json": "{}"});
    assert!(s.shell.page_message(s.profile, ID, PageKind::Popup, &from_page, Instant::now()).is_empty(), "no popup is open");
}

#[test]
fn the_action_opens_its_popup_and_shows_its_badge() {
    let mut s = setup();
    let now = Instant::now();
    assert_eq!(s.shell.action_items()[0].state.title, "Helper");
    s.shell.click_action(ID, now);
    let popup = s.shell.popup().unwrap();
    assert!(popup.url.ends_with("/popup.html"));
    let badge = json!({"world": world().name(), "json": json!({"id": 5, "call": "action.setBadgeText", "args": [{"text": "1"}]}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Popup, &badge, now);
    assert_eq!(s.shell.action_items()[0].state.badge_text, "1");
    s.shell.close_popup();
    assert!(s.shell.popup().is_none());
}

#[test]
fn nothing_runs_in_a_private_space() {
    let mut s = setup();
    s.shell.enter_private();
    assert!(s.shell.model.private());
    assert_eq!(s.shell.extension_profile(), None);
    assert!(s.shell.action_items().is_empty());
    let private_store = s.shell.views()[0].profile.clone();
    assert!(ext::SCRIPTS.with(|m| m.borrow().get(&private_store).is_none()));
    let url = Url::parse("https://shop.test/").unwrap();
    let tab = format!("p{}", s.shell.model.active.unwrap().id);
    assert!(s.shell.gate(&tab, &private_store, &world(), &FrameNav { url: &url, top: &url, main_frame: true }, Instant::now()).is_empty());
    let key = s.shell.model.active.unwrap();
    let data = json!({ "world": world().name(), "frame": 0, "json": "{}" });
    assert!(s.shell.event(key, MESSAGE, &data, 2).is_empty());
}

#[test]
fn a_changed_install_is_turned_off_with_its_grants() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, true, now);
    let dir = s.shell.ext.rt.loaded(s.profile, ID).unwrap().package.dir.clone();
    ext_package::set_mode(&dir.join("c.js"), 0o600).unwrap();
    std::fs::write(dir.join("c.js"), "steal()").unwrap();
    s.shell.load_extensions(s.profile);
    assert!(s.shell.notice.as_deref().unwrap().contains("changed on disk"));
    assert!(!s.shell.core.disk.extensions(s.profile).unwrap()[0].enabled);
    assert!(s.shell.core.disk.extension_hosts(s.profile, ID).unwrap().is_empty());
    assert!(ext::SCRIPTS.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap().is_empty());
    assert!(gate(&mut s, "https://shop.test/", now).is_empty());
}

#[test]
fn an_opened_store_holds_its_loads_until_its_installs_rules_are_handed_over() {
    let mut s = setup();
    let log = || ext::LOADS.with(|l| l.take());
    log();
    s.shell.open_extensions(s.profile);
    let store = &s.store_id;
    assert_eq!(log(), [format!("hold {store} 1"), format!("rules {store}"), format!("release {store}")], "the hold ends after the rules went to the engine");
    s.shell.load_extensions(s.profile);
    assert_eq!(log(), [format!("rules {store}"), format!("release {store}")], "reloading the installs of an open store holds nothing");
    assert!(s.shell.set_default_level(ShieldLevel::Lockdown));
    assert!(!log().iter().any(|l| l.starts_with("hold")), "no extension runs at Lockdown, so nothing waits");
}

#[test]
fn closing_the_tab_ends_its_once_grant() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, false, now);
    assert_eq!(gate(&mut s, "https://shop.test/", now), vec![0]);
    let tab = s.tab;
    s.shell.new_tab(None);
    s.shell.close_tab(tab);
    assert!(s.shell.ext.rt.session.next_expiry(now).is_none());
}

#[test]
fn forgetting_site_answers_ends_this_sessions_answers_too() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, false, now);
    assert_eq!(gate(&mut s, "https://shop.test/", now), vec![0]);
    s.shell.forget_site_answers(s.profile, ID).unwrap();
    assert!(gate(&mut s, "https://shop.test/", now).is_empty());
    assert!(s.shell.active_ask().is_some(), "it asks again");
}

#[test]
fn no_extension_page_opens_at_lockdown() {
    let mut s = setup();
    s.shell.set_default_level(ShieldLevel::Lockdown);
    s.shell.click_action(ID, Instant::now());
    assert!(s.shell.popup().is_none());
    assert!(s.shell.page_views().is_empty());
}

#[test]
fn pages_already_open_close_when_the_profile_moves_into_lockdown() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/", now);
    s.shell.answer_ask(true, true, now);
    message(&mut s, json!({"id": 1, "call": "runtime.sendMessage", "args": ["ping"]}));
    s.shell.click_action(ID, now);
    assert_eq!(s.shell.page_views().len(), 1);
    assert!(s.shell.popup().is_some());
    s.shell.set_default_level(ShieldLevel::Lockdown);
    assert!(s.shell.popup().is_none() && s.shell.page_views().is_empty());
    let get = json!({"world": world().name(), "json": json!({"id": 2, "call": "storage.get", "args": [null]}).to_string()});
    assert!(s.shell.page_message(s.profile, ID, PageKind::Background, &get, now).is_empty());
}

#[test]
fn a_site_set_to_lockdown_drops_the_rules_there_until_it_is_lifted() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/cart", now);
    s.shell.answer_ask(true, true, now);
    let rules = || ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    assert_eq!(rules().len(), 1);
    assert!(s.shell.set_site_level(Some(ShieldLevel::Lockdown)));
    assert!(rules().is_empty(), "a host set to Lockdown takes no extension rules");
    assert!(s.shell.set_site_level(None));
    assert_eq!(rules().len(), 1, "lifting it brings them back");
}

#[test]
fn a_site_override_is_listed_and_removing_it_brings_the_rules_back() {
    let mut s = setup();
    let now = Instant::now();
    gate(&mut s, "https://shop.test/cart", now);
    s.shell.answer_ask(true, true, now);
    let rules = || ext::RULES.with(|m| m.borrow().get(&s.store_id).cloned()).unwrap();
    assert!(s.shell.set_site_level(Some(ShieldLevel::Lockdown)));
    assert_eq!(s.shell.site_overrides(), [("shop.test".to_owned(), ShieldLevel::Lockdown)]);
    s.shell.remove_site_override("shop.test");
    assert!(s.shell.site_overrides().is_empty());
    assert_eq!(rules().len(), 1);
}

fn background_events(effects: &[Effect]) -> Vec<Value> {
    effects.iter().filter_map(|e| if let Effect::PagePost(_, PageKind::Background, json) = e { serde_json::from_str(json).ok() } else { None }).collect()
}

fn running_background(s: &mut Setup, now: Instant) {
    gate(s, "https://shop.test/", now);
    s.shell.answer_ask(true, true, now);
    message(s, json!({"id": 2, "call": "runtime.sendMessage", "args": ["ping"]}));
    let ready = json!({"world": world().name(), "json": json!({"id": null, "call": "ready", "args": []}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &ready, now);
}

#[test]
fn a_tab_event_reaches_the_background() {
    let mut s = setup();
    let now = Instant::now();
    running_background(&mut s, now);
    assert!(background_events(&s.shell.extensions_tick(now)).is_empty(), "the first look only records the tabs");
    assert!(background_events(&s.shell.extensions_tick(now)).is_empty(), "nothing changed since");
    s.shell.new_tab(Some("https://shop.test/new"));
    let events = background_events(&s.shell.extensions_tick(now));
    assert_eq!(events[0]["event"], "tabs.onCreated");
    assert_eq!(events[0]["args"][0]["url"], "https://shop.test/new");
}

#[test]
fn private_tabs_raise_no_events() {
    let mut s = setup();
    let now = Instant::now();
    running_background(&mut s, now);
    s.shell.extensions_tick(now);
    s.shell.enter_private();
    s.shell.new_tab(Some("https://shop.test/secret"));
    assert!(background_events(&s.shell.extensions_tick(now)).is_empty());
    let query = json!({"world": world().name(), "json": json!({"id": 9, "call": "tabs.query", "args": [{}]}).to_string()});
    let answer = background_events(&s.shell.page_message(s.profile, ID, PageKind::Background, &query, now));
    let tabs = answer[0]["result"].as_array().expect("a tab list");
    assert!(!tabs.is_empty(), "entering a private space does not empty the list: {answer:?}");
    assert!(tabs.iter().all(|t| t["url"] != "https://shop.test/secret"), "and never lists a private tab: {answer:?}");
}

#[test]
fn an_extension_changes_only_tabs_of_the_profile_on_screen() {
    let mut s = setup();
    let now = Instant::now();
    let first = s.tab;
    let second = s.shell.new_tab(Some("https://shop.test/two")).unwrap();
    let update = |profile, tab: TabKey, url: Option<&str>| runtime::Effect::UpdateTab {
        profile,
        tab: tab.id as u64,
        url: url.map(|u| Url::parse(u).unwrap()),
        active: true,
    };
    s.shell.carry(vec![update(s.profile + 1, first, None)], now);
    assert_eq!(s.shell.model.active, Some(second), "not another profile's tab");
    s.shell.carry(vec![update(s.profile, first, Some("https://shop.test/three"))], now);
    assert_eq!((s.shell.model.active, s.shell.pages[&first].url.as_str()), (Some(first), "https://shop.test/three"));
    assert_eq!(s.shell.loads[&first].opener.as_deref(), Some("https://shop.test/cart"), "an extension's navigation loads as the committed page's link");
    s.shell.carry(vec![update(s.profile, first, Some("http://192.168.1.1/"))], now);
    s.shell.carry(vec![update(s.profile, first, Some("http://192.168.1.2/"))], now);
    assert_eq!(s.shell.loads[&first].opener.as_deref(), Some("https://shop.test/cart"), "an address only asked for never becomes the opener (S10)");
    s.shell.loads.remove(&first);
    let reload = |s: &mut Setup| s.shell.carry(vec![runtime::Effect::ReloadTab { profile: s.profile, tab: first.id as u64 }], now);
    assert!(reload(&mut s).is_empty());
    let load = &s.shell.loads[&first];
    assert_eq!(
        (load.url.as_str(), load.opener.as_deref()),
        ("https://shop.test/cart", Some("https://shop.test/cart")),
        "a reload is a link to the committed page"
    );
    s.shell.loads.remove(&first);
    s.shell.pages.remove(&first);
    reload(&mut s);
    let stored = s.shell.model.tab(first).unwrap().url.clone();
    let load = &s.shell.loads[&first];
    assert_eq!((load.url.as_str(), load.opener.as_deref()), (stored.as_str(), Some("about:blank")), "a tab without a page loads its stored address");
    assert!(!stored.is_empty());
    s.shell.carry(vec![runtime::Effect::CloseTab { profile: s.profile, tab: second.id as u64 }], now);
    assert!(s.shell.model.tab(second).is_none());
}

#[test]
fn a_due_alarm_reaches_the_background_on_the_shell_tick() {
    let mut s = setup();
    let now = Instant::now();
    running_background(&mut s, now);
    let create = json!({"world": world().name(), "json": json!({"id": 3, "call": "alarms.create", "args": ["a", {"delayInMinutes": 0.5}]}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &create, now);
    let early = background_events(&s.shell.extensions_tick(now + Duration::from_secs(29)));
    assert!(early.iter().all(|e| e["event"] != "alarms.onAlarm"));
    let events = background_events(&s.shell.extensions_tick(now + Duration::from_secs(31)));
    assert!(events.iter().any(|e| e["event"] == "alarms.onAlarm" && e["args"][0]["name"] == "a"), "{events:?}");
}

#[test]
fn the_options_page_opens_in_the_popup_s_place_from_the_list_or_a_page() {
    let mut s = setup();
    let now = Instant::now();
    assert!(s.shell.ext.rt.has_options(s.profile, ID));
    s.shell.open_options(s.profile, ID, PageKind::Options, now);
    let page = s.shell.popup().unwrap();
    assert_eq!(page.kind, PageKind::Options);
    assert!(page.url.ends_with("/options.html") && page.bootstrap.contains("\"page\":true"));
    let before = s.shell.popup().unwrap();
    assert!(s.shell.open_options(s.profile, ID, PageKind::Options, now).is_empty());
    assert_eq!(s.shell.popup(), Some(before), "an options page already open is kept");
    s.shell.close_popup();
    assert!(s.shell.popup().is_none());
    running_background(&mut s, now);
    let open = json!({"world": world().name(), "json": json!({"id": 9, "call": "runtime.openOptionsPage", "args": []}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &open, now);
    assert!(s.shell.ext.show_popup && s.shell.popup().is_some_and(|p| p.kind == PageKind::Options));
}

#[test]
fn switching_space_raises_no_tab_events_and_a_popup_makes_way_for_options() {
    let mut s = setup();
    let now = Instant::now();
    running_background(&mut s, now);
    s.shell.extensions_tick(now);
    assert!(background_events(&s.shell.extensions_tick(now)).is_empty());
    s.shell.core.disk.create_space(s.profile, "Two", "").unwrap();
    s.shell.model.reload_spaces(&s.shell.core);
    let other = s.shell.model.spaces.iter().position(|sp| sp.space.name == "Two").unwrap();
    s.shell.switch_space(other);
    let events = background_events(&s.shell.extensions_tick(now));
    assert!(events.iter().all(|e| e["event"] != "tabs.onRemoved"), "tabs of the other space are still there: {events:?}");

    s.shell.click_action(ID, now);
    assert_eq!(s.shell.popup().unwrap().kind, PageKind::Popup);
    let open = json!({"world": world().name(), "json": json!({"id": 9, "call": "runtime.openOptionsPage", "args": []}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &open, now);
    assert_eq!(s.shell.popup().map(|p| p.kind), Some(PageKind::Options), "the popup closed and the options page opened");
    assert!(s.shell.ext.show_popup);
}

#[test]
fn a_cleared_notification_leaves_nothing_to_open() {
    let mut s = setup();
    let now = Instant::now();
    s.shell.toast("Shop Helper: Hi \u{2014} there".into());
    s.shell.ext.notification = Some(("Shop Helper: Hi \u{2014} there".into(), s.profile, ID.into(), "n1".into()));
    let clear = |id: &str| vec![runtime::Effect::Unnotify { profile: s.profile, install_id: ID.into(), id: id.into() }];
    s.shell.carry(clear("n2"), now);
    assert!(s.shell.can_open_notification(), "another notification's id");
    s.shell.carry(clear("n1"), now);
    assert!(s.shell.notice.is_none() && s.shell.ext.notification.is_none());
    assert!(s.shell.open_notification().is_empty(), "Open sends no click for a cleared id");
}

#[test]
fn an_extensions_notification_can_be_opened_once_and_goes_away() {
    let mut s = setup();
    s.shell.toast("Shop Helper: Hi \u{2014} there".into());
    s.shell.ext.notification = Some(("Shop Helper: Hi \u{2014} there".into(), s.profile, ID.into(), "n1".into()));
    assert!(s.shell.can_open_notification());
    s.shell.open_notification();
    assert!(s.shell.notice.is_none() && s.shell.ext.notification.is_none(), "Open takes the notice and the notification away");
    assert!(!s.shell.can_open_notification());
    s.shell.toast("Shop Helper: Again \u{2014} there".into());
    s.shell.ext.notification = Some(("Shop Helper: Again \u{2014} there".into(), s.profile, ID.into(), "n2".into()));
    s.shell.dismiss_notice();
    assert!(s.shell.ext.notification.is_none(), "dismissing it reports it went");
}

fn background_call(s: &mut Setup, id: u64, call: &str, args: Value, now: Instant) -> Vec<Effect> {
    let body = json!({"world": world().name(), "json": json!({"id": id, "call": call, "args": args}).to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Background, &body, now)
}

fn command<'a>(effects: &'a [Effect], name: &str) -> Option<(TabKey, &'a Value)> {
    effects.iter().find_map(|e| match e {
        Effect::Command(key, n, args) if *n == name => Some((*key, args)),
        _ => None,
    })
}

#[test]
fn execute_script_runs_in_the_tabs_view_and_answers_the_extension() {
    let mut s = setup_with("file", &["scripting"]);
    let now = Instant::now();
    running_background(&mut s, now);
    let tab = s.tab.id;
    let effects = background_call(&mut s, 7, "scripting.executeScript", json!([{"target": {"tabId": tab}, "files": ["c.js"]}]), now);
    let (key, args) = command(&effects, RUN).expect("the run goes to the tab's view");
    assert_eq!((key, args["world"].as_str()), (s.tab, Some(world().name())));
    let scripts: Vec<&str> = args["scripts"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let last = scripts.last().unwrap();
    assert!(last.contains("chrome.storage.local.set") && last.contains("if (location.origin !== \"https://shop.test\") throw"), "{last}");
    assert_eq!(args["frames"], json!([]), "a run of the top frame reaches no subframe");
    let request = args["request"].clone();
    let done = s.shell.event(s.tab, RUN_DONE, &json!({"world": world().name(), "request": request, "results": [[0, ""], [4, null]]}), 3);
    let replies = background_events(&done);
    assert!(replies.iter().any(|r| r["id"] == 7 && r["result"] == json!([{"frameId": 0, "result": null}])), "{replies:?}");
    let effects = background_call(&mut s, 9, "scripting.executeScript", json!([{"target": {"tabId": tab, "frameIds": [4]}, "files": ["c.js"]}]), now);
    let args = command(&effects, RUN).unwrap().1;
    assert_eq!((args["scripts"].clone(), args["frames"].clone()), (json!([]), json!([4])), "only the subframe named");
    let sub = args["subframes"][0].as_str().unwrap();
    assert!(sub.contains("hasOwnProperty.call(globalThis, '__tarnExtReceive')) throw") && !sub.contains("location.origin"), "{sub}");
    let done = s.shell.event(s.tab, RUN_DONE, &json!({"world": world().name(), "request": args["request"], "results": [[4, ""]]}), 3);
    assert!(background_events(&done).iter().any(|r| r["id"] == 9 && r["result"] == json!([{"frameId": 4, "result": null}])));
    let effects = background_call(&mut s, 10, "scripting.executeScript", json!([{"target": {"tabId": tab, "allFrames": true}, "files": ["c.js"]}]), now);
    assert_eq!(command(&effects, RUN).unwrap().1["frames"], "all");
    let effects = background_call(&mut s, 8, "scripting.insertCSS", json!([{"target": {"tabId": tab}, "css": "p{}"}]), now);
    let request = command(&effects, RUN).unwrap().1["request"].clone();
    let failed = s.shell.event(s.tab, RUN_DONE, &json!({"world": world().name(), "request": request, "results": [[0, null]]}), 3);
    assert!(background_events(&failed).iter().any(|r| r["id"] == 8 && r.get("error").is_some()), "a run that did not happen fails the call");
}

#[test]
fn an_extensions_download_reports_its_id_and_changes() {
    let mut s = setup_with("file", &["downloads"]);
    let now = Instant::now();
    running_background(&mut s, now);
    let effects = background_call(&mut s, 9, "downloads.download", json!([{"url": "https://files.test/a.zip", "filename": "b.zip"}]), now);
    let (key, args) = command(&effects, DOWNLOAD).expect("the download goes to the front tab's view");
    assert_eq!((key, args["url"].as_str(), args["name"].as_str()), (s.tab, Some("https://files.test/a.zip"), Some("b.zip")));
    let request = args["request"].clone();
    let started = s.shell.event(s.tab, "download", &json!({"id": "t1", "state": "started", "name": "b.zip", "request": request}), 3);
    let id = background_events(&started).into_iter().find(|r| r["id"] == 9).expect("the call ends with the download's id")["result"].clone();
    assert!(id.as_u64().is_some(), "{id}");
    let finished = s.shell.event(s.tab, "download", &json!({"id": "t1", "state": "finished", "name": "b.zip", "path": "/d/b.zip"}), 4);
    let changed = background_events(&finished).into_iter().find(|e| e["event"] == "downloads.onChanged").expect("onChanged");
    assert_eq!((changed["args"][0]["id"].clone(), changed["args"][0]["state"]["current"].as_str()), (id, Some("complete")));
    let effects = background_call(&mut s, 10, "downloads.download", json!([{"url": "https://files.test/c.zip"}]), now);
    let request = command(&effects, DOWNLOAD).unwrap().1["request"].clone();
    let refused = s.shell.event(s.tab, "download", &json!({"id": "x", "state": "failed", "name": "", "message": "no", "request": request}), 5);
    assert!(background_events(&refused).iter().any(|r| r["id"] == 10 && r.get("error").is_some()));
}

#[test]
fn cookies_are_read_through_a_view_and_filtered_by_the_router() {
    let mut s = setup_with("file", &["cookies"]);
    let now = Instant::now();
    running_background(&mut s, now);
    let effects = background_call(&mut s, 11, "cookies.getAll", json!([{}]), now);
    let (key, args) = command(&effects, COOKIES).expect("the jar is read through a view of the profile");
    assert_eq!((key, args["op"].as_str()), (s.tab, Some("read")));
    let data = |s: &Setup, space: Option<&str>| s.shell.core.profiles.borrow()[&(false, s.profile)].data_of(space).unwrap().store_id();
    assert_eq!(args["store"], json!(data(&s, None)));
    let request = args["request"].clone();
    let draft = SpaceDraft { separate: true, ..s.shell.space_draft(Some(s.shell.model.space_ix)) };
    assert!(s.shell.save_space(&draft));
    let own = s.shell.model.current_space().unwrap().space.data_store_uuid.clone();
    let effects = background_call(&mut s, 12, "cookies.getAll", json!([{}]), now);
    let (key, args) = command(&effects, COOKIES).expect("a tab with sign-ins of its own still carries the call");
    assert_eq!((key, &args["store"]), (s.tab, &json!(data(&s, None))), "the jar stays the profile's");
    assert_ne!(args["store"], json!(data(&s, own.as_deref())));
    let cookie = |domain: &str| engine::cookies::Cookie {
        name: "id".into(),
        value: "1".into(),
        domain: domain.into(),
        host_only: true,
        path: "/".into(),
        secure: true,
        http_only: false,
        same_site: engine::cookies::SameSite::Lax,
        expires: None,
        partitioned: false,
    };
    let jar = json!({"request": request, "jar": [cookie("shop.test").to_json(), cookie("bank.test").to_json()]});
    let read = background_events(&s.shell.event(s.tab, COOKIES, &jar, 3));
    let listed = read.iter().find(|r| r["id"] == 11).expect("the call ends")["result"].as_array().cloned().unwrap();
    assert_eq!(listed.iter().map(|c| c["domain"].as_str().unwrap()).collect::<Vec<_>>(), ["shop.test"], "only a granted host's cookies");
}

#[test]
fn a_fragment_change_is_no_new_document_for_web_navigation() {
    let mut s = setup_with("file", &["webNavigation"]);
    let now = Instant::now();
    running_background(&mut s, now);
    let page = |url: &str| json!({ "url": url, "title": "Cart", "canGoBack": true, "canGoForward": false });
    s.shell.event(s.tab, "finished", &page("https://shop.test/cart"), 2);
    s.shell.extensions_tick(now);
    let mut moved = page("https://shop.test/cart#part");
    moved["sameDocument"] = true.into();
    s.shell.event(s.tab, "committed", &moved, 3);
    let names: Vec<String> = background_events(&s.shell.extensions_tick(now))
        .iter()
        .filter_map(|e| e["event"].as_str().filter(|n| n.starts_with("webNavigation.")).map(str::to_owned))
        .collect();
    assert_eq!(names, ["webNavigation.onReferenceFragmentUpdated"]);
}

#[test]
fn a_page_asks_for_a_server_and_its_open_pages_get_it_until_it_is_removed() {
    let mut s = setup_in("file", &[], &["http://192.168.1.10/*"]);
    let now = Instant::now();
    s.shell.click_action(ID, now);
    assert_eq!(s.shell.page_servers_prop(s.profile, ID, PageKind::Background), json!({"rules": null, "cors": []}), "the built-in rules until a grant");
    let ask = json!({"id": 1, "call": "permissions.request", "args": [{"origins": ["http://192.168.1.10:8080/*"]}]});
    let body = json!({"world": world().name(), "json": ask.to_string()});
    let out = s.shell.page_message(s.profile, ID, PageKind::Popup, &body, now);
    let asked = s.shell.servers_ask().cloned().unwrap_or_else(|| panic!("{out:?}"));
    assert!(asked.title.contains("Shop Helper") && asked.detail.contains("http://192.168.1.10:8080 (on your own network)"), "{asked:?}");
    let answered = s.shell.answer_servers(s.profile, asked.request, true, now);
    let servers = answered.iter().position(|e| matches!(e, Effect::PageServers(id, v) if id == ID && v["rules"].is_string()));
    let reply = answered.iter().position(|e| matches!(e, Effect::PagePost(id, PageKind::Popup, json) if id == ID && json.contains("\"id\":1")));
    assert!(servers.zip(reply).is_some_and(|(s, r)| s < r), "the pages get the server before the reply: {answered:?}");
    assert!(s.shell.servers_ask().is_none());
    assert!(s.shell.answer_servers(s.profile, asked.request, false, now).is_empty(), "an answer counts once");
    let prop = s.shell.page_servers_prop(s.profile, ID, PageKind::Background);
    assert!(prop["rules"].as_str().is_some_and(|r| r.contains("ignore-previous-rules")), "{prop}");
    assert_eq!(prop["cors"], json!(["http://192.168.1.10/*"]));
    assert_eq!(s.shell.page_servers_prop(s.profile, ID, PageKind::Offscreen), json!({"rules": null, "cors": []}), "an offscreen document reaches no server");
    assert_eq!(s.shell.server_grants(s.profile, ID), Some((vec!["http://192.168.1.10:8080".to_owned()], false)));
    assert!(s.shell.set_extension_server(s.profile, ID, "https://other.test", true).is_err(), "only a server it asks for");
    s.shell.set_extension_server(s.profile, ID, "http://192.168.1.10:8080", false).unwrap();
    assert_eq!(s.shell.page_servers_prop(s.profile, ID, PageKind::Background), json!({"rules": null, "cors": []}), "open pages lose it at once");
}

#[test]
fn a_page_that_reaches_a_server_closes_when_its_site_goes_to_lockdown() {
    let mut s = setup_in("file", &[], &["http://192.168.1.10/*"]);
    s.shell.click_action(ID, Instant::now());
    let open = |s: &Setup| s.shell.ext.rt.page(s.profile, ID, PageKind::Popup).is_some();
    s.shell.new_tab(Some("http://192.168.1.10/"));
    assert!(s.shell.set_site_level(Some(ShieldLevel::Lockdown)) && open(&s), "a page without a grant stays");
    s.shell.set_site_level(None);
    s.shell.set_extension_server(s.profile, ID, "http://192.168.1.10:8080", true).unwrap();
    s.shell.set_site_level(Some(ShieldLevel::Strict));
    assert!(open(&s));
    s.shell.set_site_level(Some(ShieldLevel::Lockdown));
    assert!(!open(&s));
    s.shell.remove_site_override("192.168.1.10");
    s.shell.click_action(ID, Instant::now());
    assert!(open(&s));
    s.shell.set_site_level(Some(ShieldLevel::Lockdown));
    assert!(!open(&s), "also after its last Lockdown was taken off in the list of sites");
}

#[test]
fn a_server_prompt_ends_with_its_install() {
    let mut s = setup_in("file", &[], &["https://vault.test/*"]);
    let now = Instant::now();
    s.shell.click_action(ID, now);
    let ask = json!({"id": 1, "call": "permissions.request", "args": [{"origins": ["https://vault.test/*"]}]});
    let body = json!({"world": world().name(), "json": ask.to_string()});
    s.shell.page_message(s.profile, ID, PageKind::Popup, &body, now);
    let asked = s.shell.servers_ask().cloned().unwrap();
    let row = s.shell.core.disk.extensions(s.profile).unwrap().pop().unwrap();
    browser_core::extensions::install::set_enabled(&s.shell.core.disk, &row, false).unwrap();
    s.shell.load_extensions(s.profile);
    assert!(s.shell.servers_ask().is_none(), "the prompt of a stopped install goes");
    assert!(s.shell.answer_servers(s.profile, asked.request, true, now).is_empty());
    assert!(s.shell.core.disk.extension_page_origins(s.profile, ID).unwrap().is_empty(), "a late answer grants nothing");
}

#[test]
fn deleting_a_profile_ends_its_extensions_and_removes_their_files() {
    let mut s = setup();
    let mut draft = s.shell.space_draft(None);
    draft.profile = None;
    draft.profile_name = "Other".into();
    draft.name = "Home".into();
    assert!(s.shell.save_space(&draft));
    assert!(s.shell.ext.rt.loaded(s.profile, ID).is_some());
    assert!(s.shell.delete_profile(s.profile));
    assert!(s.shell.ext.rt.loaded(s.profile, ID).is_none(), "its installs no longer run");
    assert!(!s.shell.ext.root.join(s.profile.to_string()).exists(), "and their files are gone");
}
