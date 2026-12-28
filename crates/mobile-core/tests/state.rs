// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The state shells in other languages decode, one file per part. `TARN_WRITE_STATE=1` writes the
//! files anew; what changes in them changes for every such shell.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::backdrop::Input;
use browser_core::page_ops::MediaState;
use browser_core::theme::Tokens;
use mobile_core::data::Memory;
use mobile_core::device::ENDED_DOWNLOADS;
use mobile_core::extensions::{Ask, ServersAsk};
use mobile_core::session::Session;
use serde_json::{Value, json};

const GUARD: Duration = Duration::from_millis(700);

fn first_launch() -> (tempfile::TempDir, Session<Memory>) {
    let dir = tempfile::tempdir().unwrap();
    let session = Session::open(dir.path(), Arc::new(|| {}));
    (dir, session)
}

/// A session past its first-run setup.
fn open() -> (tempfile::TempDir, Session<Memory>) {
    let (dir, mut session) = first_launch();
    call(&mut session, json!({ "do": "setup", "act": "close" }));
    session.all();
    (dir, session)
}

fn front(session: &mut Session<Memory>, screen: &str) -> Value {
    call(session, json!({ "do": "front", "screen": screen, "page": screen == "page" }))
}

fn setup(session: &mut Session<Memory>, act: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("setup"), json!(act));
    call(session, fields)
}

fn call(session: &mut Session<Memory>, call: Value) -> Value {
    session.call(&call.to_string())
}

fn tab(session: &Session<Memory>) -> String {
    let key = session.shell.model.active.unwrap();
    format!("{}{}", if key.private { 'p' } else { 'n' }, key.id)
}

fn event(session: &mut Session<Memory>, name: &str, data: Value) -> Value {
    let view = tab(session);
    call(session, json!({ "do": "event", "view": view, "name": name, "data": data }))
}

#[test]
fn the_engines_own_error_page_never_shows() {
    let (_dir, mut session) = open();
    let url = "https://nowhere.test/";
    let page = json!({ "url": url, "title": "Webpage not available" });
    call(&mut session, json!({ "do": "open", "text": url }));
    event(&mut session, "failed", json!({ "url": url, "message": "host not found" }));
    for name in ["finished", "title", "committed"] {
        event(&mut session, name, page.clone());
    }
    event(&mut session, "tone", json!({ "rgb": [1.0, 1.0, 1.0] }));
    assert!(part(&mut session, "page")["tone"].is_null(), "the ground is the theme's, not that page's");
    let shown = |session: &mut Session<Memory>| {
        let all = session.all();
        let props = all["parts"]["views"][0]["props"].as_array().unwrap().clone();
        let shown = props.iter().find(|p| p[0] == "shown").unwrap()[1].clone();
        (shown, all["parts"]["page"]["title"].clone(), all["parts"]["page"]["error"].is_null())
    };
    assert_eq!(shown(&mut session), (json!(false), json!("nowhere.test"), false));
    call(&mut session, json!({ "do": "dismissError" }));
    assert_eq!(shown(&mut session), (json!(false), json!("nowhere.test"), true), "it stays away once the card is dismissed");
    event(&mut session, "started", json!({}));
    event(&mut session, "committed", page);
    event(&mut session, "title", json!({ "title": "Here" }));
    assert_eq!(shown(&mut session), (json!(true), json!("Here"), true));
    assert_eq!(part(&mut session, "page")["tone"], "#ffffffff");
}

fn load(session: &mut Session<Memory>, url: &str, title: &str) {
    call(session, json!({ "do": "open", "text": url }));
    for name in ["committed", "finished"] {
        event(session, name, json!({ "url": url, "title": title, "canGoBack": true, "canGoForward": false }));
    }
}

fn golden(name: &str, shown: &Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/state").join(format!("{name}.json"));
    if std::env::var_os("TARN_WRITE_STATE").is_some() {
        std::fs::write(&path, format!("{shown:#}\n")).unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(*shown, kept, "{}", path.display());
}

fn part(session: &mut Session<Memory>, name: &str) -> Value {
    session.all()["parts"][name].clone()
}

#[test]
fn the_tabs_part() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "newTab" }));
    load(&mut session, "https://b.test/x", "Beta");
    golden("tabs", &part(&mut session, "tabs"));
}

#[test]
fn the_spaces_part() {
    let (_dir, mut session) = open();
    golden("spaces", &part(&mut session, "spaces"));
}

#[test]
fn the_page_part() {
    let (_dir, mut session) = open();
    load(&mut session, "https://news.a.test/story", "A story");
    event(&mut session, "tone", json!({ "rgb": [1.0, 0.5, 0.0] }));
    golden("page", &part(&mut session, "page"));
}

#[test]
fn the_bar_part() {
    let (_dir, mut session) = open();
    load(&mut session, "https://news.a.test/story", "A story");
    golden("bar", &part(&mut session, "bar"));
}

#[test]
fn a_page_without_tls_carries_its_warning_beside_the_host() {
    let (_dir, mut session) = open();
    load(&mut session, "http://news.a.test/story", "A story");
    let bar = part(&mut session, "bar");
    assert_eq!((&bar["warning"], &bar["shortHost"], &bar["label"]), (&json!("Not Secure"), &json!("news.a.test"), &json!("Address: Not Secure, news.a.test")));
}

#[test]
fn only_a_secure_page_lets_the_address_lie_on_glass() {
    let (_dir, mut session) = open();
    let glass = |session: &mut Session<Memory>| part(session, "bar")["glass"].clone();
    let opaque = |session: &mut Session<Memory>| {
        let theme = part(session, "theme");
        let [drawn, system] = ["panels", "onGlass"].map(|on| theme[on]["address"].as_str().unwrap().ends_with("ff"));
        assert_eq!(drawn, system);
        drawn
    };
    load(&mut session, "https://a.test/", "Alpha");
    assert!(glass(&mut session) == false && opaque(&mut session), "no glass is drawn");
    call(&mut session, json!({ "do": "choose", "key": "glass", "on": true }));
    assert!(glass(&mut session) == true && !opaque(&mut session));
    assert_eq!(part(&mut session, "bar")["shield"]["tint"], "muted");
    for light in [true, false] {
        call(&mut session, json!({ "do": "appearance", "light": light, "opaque": true }));
        assert!(glass(&mut session) == false && opaque(&mut session), "the system asks for less transparency");
    }
    call(&mut session, json!({ "do": "appearance", "light": true }));
    assert_eq!(glass(&mut session), true);
    for (clear, frosts, lies) in [(true, false, false), (true, true, true), (false, true, true)] {
        call(&mut session, json!({ "do": "setting", "act": "switch", "key": "design.liquid.clear", "on": clear }));
        call(&mut session, json!({ "do": "appearance", "light": true, "frosts": frosts }));
        assert_eq!(glass(&mut session), lies, "clear {clear}, frosted {frosts}");
    }
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().set_cert_exception(profile, "b.test", 443, "aa").unwrap();
    session.shell.cert_exceptions();
    for url in ["http://a.test/", "https://b.test/", "blob:https://b.test/x"] {
        load(&mut session, url, "Beta");
        assert!(glass(&mut session) == false && opaque(&mut session) && part(&mut session, "bar")["warning"] == "Not Secure", "{url}");
        assert!(part(&mut session, "bar")["shield"]["label"].as_str().unwrap().starts_with("Not Secure, Shield"), "{url}");
        let theme = part(&mut session, "theme");
        assert_eq!(theme["panels"]["address"], theme["floating"]["raised"], "{url}: filled like the tab in front");
    }
    call(&mut session, json!({ "do": "private", "on": true }));
    load(&mut session, "https://a.test/", "Alpha");
    assert_eq!(part(&mut session, "bar")["shield"]["tint"], "muted", "a yellow shield means a page that is not secure");
}

#[test]
fn the_start_part() {
    let (_dir, mut session) = open();
    let profile = session.shell.model.profile();
    let link = browser_core::quick_links::Edit::Add { title: "Alpha".into(), url: "https://a.test/".into() };
    session.shell.core.edit_quick_links(profile, link).unwrap();
    golden("start", &part(&mut session, "start"));
}

#[test]
fn the_suggestions_part() {
    let (_dir, mut session) = open();
    for _ in 0..3 {
        load(&mut session, "https://example.test/", "Example");
    }
    assert_eq!(part(&mut session, "suggestions"), json!({ "open": false }));
    call(&mut session, json!({ "do": "field" }));
    golden("suggestions-blank", &part(&mut session, "suggestions"));
    call(&mut session, json!({ "do": "type", "text": "ex" }));
    let typed = call(&mut session, json!({ "do": "type", "text": "exa" }));
    golden("suggestions", &typed["parts"]["suggestions"]);
}

#[test]
fn the_theme_part() {
    let (_dir, mut session) = open();
    golden("theme", &part(&mut session, "theme"));
}

#[test]
fn the_settings_part() {
    let (_dir, mut session) = open();
    golden("settings", &part(&mut session, "settings"));
}

#[test]
fn the_prompts_part() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let asked = event(&mut session, "prompt", json!({ "id": 7, "kind": "camera", "origin": "https://a.test" }));
    golden("prompts", &asked["parts"]["prompts"]);
}

#[test]
fn an_answer_carries_only_what_changed() {
    let (_dir, mut session) = open();
    let first = session.all();
    let mut parts: Vec<_> = first["parts"].as_object().unwrap().keys().collect();
    parts.sort();
    assert_eq!(parts, ["bar", "calendar", "json", "media", "page", "prompts", "settings", "spaces", "start", "suggestions", "tabs", "theme", "views"]);
    let quiet = call(&mut session, json!({ "do": "front", "screen": "page", "page": true }));
    assert_eq!((&quiet["parts"], &quiet["rev"]), (&json!({}), &first["rev"]));
    let typed = call(&mut session, json!({ "do": "field" }));
    assert_eq!(typed["parts"].as_object().unwrap().keys().collect::<Vec<_>>(), ["suggestions"]);
    assert_eq!(typed["rev"], json!(first["rev"].as_u64().unwrap() + 1));
    assert_eq!(call(&mut session, json!({ "do": "nonsense" }))["result"], json!({ "unknown": "nonsense" }));
}

#[test]
fn a_view_gets_its_profile_and_level_before_its_load_and_then_only_changes() {
    let (_dir, mut session) = open();
    let opened = call(&mut session, json!({ "do": "open", "text": "https://a.test/" }));
    assert!(!opened["parts"]["views"].as_array().unwrap().is_empty());
    let all = session.all();
    let views = all["parts"]["views"].as_array().unwrap();
    let names: Vec<&str> = views[0]["props"].as_array().unwrap().iter().map(|p| p[0].as_str().unwrap()).collect();
    let at = |name: &str| names.iter().position(|n| *n == name).unwrap();
    assert!(at("profile") < at("load") && at("level") < at("load") && at("certExceptions") < at("load") && at("blocking") < at("load"), "{names:?}");
    let again = event(&mut session, "started", json!({ "url": "https://a.test/" }));
    assert_eq!(again["parts"].get("views"), None);
    let covered = call(&mut session, json!({ "do": "front", "screen": "settings", "page": false }));
    assert_eq!(covered["parts"]["views"][0]["props"], json!([["shown", false]]));
}

#[test]
fn a_question_is_not_answered_by_the_press_that_raised_it() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let asked = event(&mut session, "prompt", json!({ "id": 7, "kind": "camera", "origin": "https://a.test" }));
    let card = &asked["parts"]["prompts"]["card"];
    assert_eq!(card["buttons"][1]["waits"], 700);
    let active = |answer: &Value| answer["parts"]["views"][0]["props"].as_array().unwrap().iter().find(|p| p[0] == "active").unwrap()[1].clone();
    assert_eq!(active(&asked), false, "the page beneath a question takes no input");
    let allow = card["buttons"][1]["call"].clone();
    let now = Instant::now();
    assert_eq!(session.call_at(&allow, now)["effects"], json!([]), "too soon");
    assert_eq!(
        session.call_at(&json!({ "do": "answer", "accept": true, "id": "prompt:n1:8" }), now + GUARD)["effects"],
        json!([]),
        "another question's answer"
    );
    let answered = session.call_at(&allow, now + GUARD);
    assert_eq!(answered["effects"], json!([{ "do": "command", "view": tab(&session), "name": "answer", "args": { "id": 7, "accept": true } }]));
    assert_eq!(answered["parts"]["prompts"]["card"], Value::Null);
}

#[test]
fn a_question_beneath_a_screen_waits_and_its_guard_starts_anew() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let asked = event(&mut session, "prompt", json!({ "id": 7, "kind": "location", "origin": "https://a.test" }));
    let allow = asked["parts"]["prompts"]["card"]["buttons"][1]["call"].clone();
    assert_eq!(call(&mut session, json!({ "do": "back" }))["result"], "stay");
    let hidden = call(&mut session, json!({ "do": "front", "screen": "settings", "page": false }));
    assert_eq!(hidden["parts"]["prompts"]["card"], Value::Null);
    let later = Instant::now() + GUARD * 10;
    assert_eq!(session.call_at(&allow, later)["effects"], json!([]), "nobody sees it");
    session.call_at(&json!({ "do": "front", "screen": "page", "page": true }), later);
    assert_eq!(session.call_at(&allow, later)["effects"], json!([]));
    assert_eq!(session.call_at(&allow, later + GUARD)["effects"][0]["args"]["accept"], true);
}

#[test]
fn typing_completes_and_go_opens_the_address_it_completed() {
    let (_dir, mut session) = open();
    for _ in 0..3 {
        load(&mut session, "https://example.test/", "Example");
    }
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "ex" }));
    let typed = call(&mut session, json!({ "do": "type", "text": "exa" }));
    let field = &typed["parts"]["suggestions"];
    assert_eq!((&field["text"], &field["select"]), (&json!("example.test"), &json!([3, 12])));
    let gone = call(&mut session, json!({ "do": "go" }));
    assert_eq!(gone["parts"]["suggestions"], json!({ "open": false }));
    assert_eq!(session.shell.active_url(), "https://example.test/");
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "exam" }));
    assert_eq!(call(&mut session, json!({ "do": "pick", "id": "h0" }))["effects"], json!([{ "do": "show", "screen": "page" }]));
    call(&mut session, json!({ "do": "field" }));
    call(&mut session, json!({ "do": "type", "text": "javascript:alert(1)" }));
    let refused = call(&mut session, json!({ "do": "go" }));
    assert_eq!((&refused["parts"]["suggestions"]["rejected"], &refused["effects"][0]["kind"]), (&json!(1), &json!("error")));
}

#[test]
fn back_closes_the_field_then_the_screen_then_goes_back_in_the_page() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "front", "screen": "menu", "page": true }));
    call(&mut session, json!({ "do": "field" }));
    let closed = call(&mut session, json!({ "do": "back" }));
    assert_eq!((&closed["result"], &closed["parts"]["suggestions"]["open"]), (&json!("field"), &json!(false)));
    assert_eq!(call(&mut session, json!({ "do": "back" }))["result"], "screen");
    call(&mut session, json!({ "do": "front", "screen": "page", "page": true }));
    let back = call(&mut session, json!({ "do": "back" }));
    assert_eq!((&back["result"], &back["effects"][0]["name"]), (&json!("page"), &json!("back")));
}

#[test]
fn a_tab_menu_row_runs_by_its_id() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let id = tab(&session);
    let menu = call(&mut session, json!({ "do": "tabMenu", "tab": id }))["result"].clone();
    let row = |label: &str| menu.as_array().unwrap().iter().find(|i| i["label"] == label).unwrap()["id"].clone();
    call(&mut session, json!({ "do": "tabCommand", "tab": id, "id": row("Pin Tab") }));
    assert_eq!(part(&mut session, "tabs")["tabs"][0]["kind"], "pinned");
    let copied = call(&mut session, json!({ "do": "tabCommand", "tab": id, "id": row("Copy Link") }));
    assert_eq!(copied["effects"][0], json!({ "do": "copy", "text": "https://a.test/" }));
}

#[test]
fn switches_the_shell_does_not_know_stay_as_they_are() {
    let (_dir, mut session) = open();
    let set = call(&mut session, json!({ "do": "set", "key": "phone_plus_bar", "on": false }));
    assert_eq!(set["parts"]["bar"]["plus"], false);
    assert_eq!(call(&mut session, json!({ "do": "set", "key": "block_ads", "on": false }))["parts"]["settings"]["filters"][0]["on"], false);
    assert_eq!(call(&mut session, json!({ "do": "set", "key": "agent_control", "on": true }))["parts"], json!({}));
}

#[test]
fn frames_and_images_come_as_bytes() {
    let (_dir, mut session) = open();
    assert!(!session.frame((400., 800.), 1., &Input::default(), false).is_empty());
    assert_eq!(session.frame((400., 800.), 1., &Input::default(), true), session.frame((400., 800.), 9., &Input::default(), true));
    assert!(session.image("icon:a.test#0").is_none() && session.image("letter:A:#ff9f0aff:#000000ff").is_none() && session.image("../x").is_none());
}

#[test]
fn only_a_web_address_from_another_app_opens_and_it_closes_the_field() {
    let (_dir, mut session) = open();
    let tabs = session.shell.tab_count();
    for url in ["javascript:alert(1)", "tarn://settings", "file:///etc/passwd", "about:blank", "--private-window", "news.test"] {
        assert!(call(&mut session, json!({ "do": "appLink", "url": url }))["effects"].as_array().is_none_or(Vec::is_empty), "{url}");
    }
    assert_eq!((session.shell.tab_count(), session.shell.model.private()), (tabs, false));
    call(&mut session, json!({ "do": "field", "new": true }));
    let answer = call(&mut session, json!({ "do": "appLink", "url": "https://news.test/a" }));
    assert_eq!((session.shell.tab_count(), session.shell.active_url()), (tabs + 1, "https://news.test/a".to_owned()));
    assert!(answer["effects"].as_array().unwrap().iter().any(|e| e["screen"] == "page"), "{}", answer["effects"]);
    assert_eq!(part(&mut session, "suggestions")["open"], false);
}

#[test]
fn a_link_that_waited_for_tarn_shows_its_page_over_what_was_open() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "field", "new": true }));
    session.shell.open_app_links(vec!["https://news.test/a".into()], Instant::now());
    let answer = call(&mut session, json!({ "do": "tick", "on": true }));
    assert!(answer["effects"].as_array().unwrap().iter().any(|e| e["screen"] == "page"), "{}", answer["effects"]);
    assert_eq!(part(&mut session, "suggestions")["open"], false);
    let answer = call(&mut session, json!({ "do": "tick", "on": true }));
    assert!(answer["effects"].as_array().unwrap().iter().all(|e| e["screen"] != "page"), "the page is shown once");

    let (_dir, mut session) = first_launch();
    session.shell.open_app_links(vec!["https://news.test/a".into()], Instant::now());
    let answer = call(&mut session, json!({ "do": "tick", "on": true }));
    assert!(answer["effects"].as_array().unwrap().iter().all(|e| e["screen"] != "page"), "the first-run setup stays in front");
}

#[test]
fn a_space_file_asks_before_it_adds_its_spaces() {
    let (dir, mut session) = open();
    let shared = browser_core::space_share::export_all(&session.shell.core.disk, &session.shell.model.spaces, session.shell.profile_id().unwrap()).unwrap();
    let file = dir.path().join("opened.tarnspace");
    let count = |s: &mut Session<Memory>| part(s, "spaces")["spaces"].as_array().unwrap().len();
    let before = count(&mut session);
    let ask = |s: &mut Session<Memory>| {
        std::fs::write(&file, &shared).unwrap();
        call(s, json!({ "do": "spaceFile", "path": file }))["parts"]["prompts"]["card"].clone()
    };
    let card = ask(&mut session);
    assert_eq!((&card["kind"], file.exists()), (&json!("spaces"), false), "the copy goes with the read");
    call(&mut session, card["buttons"][0]["call"].clone());
    assert_eq!((count(&mut session), &part(&mut session, "prompts")["card"]), (before, &Value::Null));
    ask(&mut session);
    assert_eq!(call(&mut session, json!({ "do": "back" }))["result"], "stay");
    assert_eq!(part(&mut session, "prompts")["card"], Value::Null);
    let card = ask(&mut session);
    call(&mut session, card["buttons"].as_array().unwrap().last().unwrap()["call"].clone());
    assert_eq!(count(&mut session), before + 1);
    std::fs::write(&file, "{").unwrap();
    let refused = call(&mut session, json!({ "do": "spaceFile", "path": file }));
    assert!(refused["parts"]["prompts"]["card"].is_null() && refused["parts"]["prompts"]["notice"]["text"].is_string());
}

#[test]
fn a_link_peek_is_named_and_back_closes_it() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let shown = event(&mut session, "popup", json!({ "url": "https://b.test/", "link": true, "peek": true }));
    assert_eq!(shown["parts"]["prompts"]["sheet"]["kind"], "peek");
    assert!(shown["parts"]["views"].as_array().unwrap().iter().any(|v| v["view"] == "peek"));
    let closed = call(&mut session, json!({ "do": "back" }));
    assert_eq!((&closed["result"], &closed["parts"]["prompts"]["sheet"]), (&json!("stay"), &Value::Null));
    event(&mut session, "popup", json!({ "url": "https://b.test/", "link": true, "peek": true }));
    call(&mut session, json!({ "do": "openSheet" }));
    assert_eq!(part(&mut session, "tabs")["count"], 2);
    assert_eq!(part(&mut session, "prompts")["sheet"], Value::Null);
}

#[test]
fn the_bar_folds_as_the_page_is_read_and_comes_back() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let scroll = |s: &mut Session<Memory>, y: f64, end: bool| event(s, "scrolled", json!({ "y": y, "end": end }))["parts"]["bar"].clone();
    scroll(&mut session, 10., false);
    assert_eq!(scroll(&mut session, 400., false)["folded"], true);
    let end = scroll(&mut session, 900., true);
    assert_eq!((&end["folded"], &end["atEnd"]), (&json!(false), &json!(true)));
    scroll(&mut session, 500., false);
    assert_eq!(scroll(&mut session, 800., false)["folded"], true);
    assert_eq!(call(&mut session, json!({ "do": "unfold" }))["parts"]["bar"]["folded"], false);
    scroll(&mut session, 1200., false);
    assert_eq!(scroll(&mut session, 1600., false)["folded"], true);
    assert_eq!(call(&mut session, json!({ "do": "field" }))["parts"]["bar"]["folded"], false, "typing brings the bar back");
    call(&mut session, json!({ "do": "cancel" }));
    call(&mut session, json!({ "do": "set", "key": "phone_shrink_bar", "on": false }));
    scroll(&mut session, 1700., false);
    assert_eq!(scroll(&mut session, 2300., false), Value::Null, "the switch keeps it whole");
}

#[test]
fn a_swipe_over_the_bar_leads_to_the_tab_beside() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let first = tab(&session);
    call(&mut session, json!({ "do": "newTab" }));
    load(&mut session, "https://b.test/", "Beta");
    let second = tab(&session);
    let beside = call(&mut session, json!({ "do": "beside" }))["result"].clone();
    let (way, back) = if beside["next"].is_null() { ("previous", 1.) } else { ("next", -1.) };
    assert_eq!(beside[way], json!({ "tab": first, "page": true }));
    let swipe =
        |session: &mut Session<Memory>, dx: f64| call(session, json!({ "do": "swipe", "address": false, "x": dx, "y": 0, "vx": 0, "vy": 0, "width": 400 }));
    assert_eq!(swipe(&mut session, back * 40.)["result"], Value::Null, "too short");
    assert_eq!(swipe(&mut session, back * -200.)["result"], Value::Null, "no tab on that side");
    assert_eq!(tab(&session), second);
    assert_eq!(swipe(&mut session, back * 200.)["result"], json!(first));
    call(&mut session, json!({ "do": "activate", "tab": first }));
    assert_eq!(tab(&session), first);
    call(&mut session, json!({ "do": "field", "new": false }));
    assert_eq!(swipe(&mut session, back * -200.)["result"], Value::Null, "the field is open");
    assert_eq!(tab(&session), first);
}

#[test]
fn quick_links_are_added_edited_and_removed_through_their_menu() {
    let (_dir, mut session) = open();
    let save = |s: &mut Session<Memory>, link: Value, name: &str, url: &str| call(s, json!({ "do": "saveLink", "link": link, "name": name, "url": url }));
    assert!(save(&mut session, Value::Null, "Bad", "not an address")["result"].is_string());
    assert_eq!(save(&mut session, Value::Null, "Alpha", "a.test")["result"], Value::Null);
    save(&mut session, Value::Null, "Beta", "b.test");
    let menu = call(&mut session, json!({ "do": "linkMenu", "link": 0 }))["result"].clone();
    let id = |label: &str| menu.as_array().unwrap().iter().find(|r| r["label"].as_str().is_some_and(|l| l.starts_with(label))).unwrap()["id"].clone();
    let run = |s: &mut Session<Memory>, id: Value| call(s, json!({ "do": "linkCommand", "link": 0, "id": id }));
    let form = run(&mut session, id("Edit"));
    assert_eq!(form["result"]["edit"], json!({ "link": 0, "name": "Alpha", "url": "https://a.test/" }));
    assert_eq!(run(&mut session, id("Add"))["result"]["edit"]["link"], Value::Null);
    let names =
        |answer: &Value| answer["parts"]["start"]["tiles"].as_array().unwrap().iter().map(|t| t["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&run(&mut session, id("Move Right"))), ["Beta", "Alpha"]);
    assert_eq!(names(&run(&mut session, id("Remove"))), ["Alpha"]);
    let blank = call(&mut session, json!({ "do": "field" }))["parts"]["suggestions"].clone();
    assert_eq!(blank["tiles"][0]["label"], "Alpha");
}

#[test]
fn a_command_that_deletes_asks_first_and_runs_once_confirmed() {
    let (_dir, mut session) = open();
    let choose = json!({ "do": "choose", "key": "level", "level": "lockdown" });
    let asked = call(&mut session, choose.clone());
    assert_eq!((&asked["parts"], &asked["result"]["confirm"]["act"]), (&json!({}), &json!("Use Lockdown")));
    let mut confirmed = choose.clone();
    confirmed["confirmed"] = json!("yes");
    assert_eq!(call(&mut session, confirmed.clone())["parts"], json!({}));
    confirmed["confirmed"] = json!(true);
    let settings = call(&mut session, confirmed)["parts"]["settings"].clone();
    assert_eq!(settings["level"], "lockdown");
    assert!(settings["sections"].as_array().unwrap().iter().all(|s| s["opens"] != "ai"), "no assistant at Lockdown");
}

#[test]
fn a_settings_page_is_sent_while_it_is_open() {
    let (_dir, mut session) = open();
    assert!(part(&mut session, "settingsPage").is_null());
    let page = |id: Value| json!({ "do": "settingsPage", "id": id });
    assert_eq!(call(&mut session, page(json!("tabs")))["parts"]["settingsPage"]["id"], "tabs");
    assert!(call(&mut session, json!({ "do": "settingsDraft", "key": "x", "name": "name", "text": "typed" }))["parts"]["settings"].is_null());
    assert_eq!(call(&mut session, page(Value::Null))["parts"], json!({}));
    assert_eq!(call(&mut session, page(json!("tabs")))["parts"]["settingsPage"]["id"], "tabs", "open again, sent again");
    assert!(call(&mut session, json!({ "do": "settingsSearch", "text": "tab" }))["result"].is_array());
}

#[test]
fn a_lake_is_drawn_for_any_theme_by_its_id() {
    let (_dir, mut session) = open();
    let lake = |s: &mut Session<Memory>, theme: Value| call(s, json!({ "do": "lake", "width": 400, "height": 800, "theme": theme }))["result"].clone();
    let (own, light) = (lake(&mut session, Value::Null), lake(&mut session, json!("builtin:tarn-light")));
    assert!(own.is_string() && light.is_string() && own != light);
    assert!(lake(&mut session, json!("theme:99")).is_null());
}

/// A certificate for `site`, whose key and signature nothing checks.
fn certificate(site: &str) -> String {
    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        out.extend(if content.len() < 0x80 { vec![content.len() as u8] } else { vec![0x81, content.len() as u8] });
        out.extend_from_slice(content);
        out
    }
    let seq = |parts: &[Vec<u8>]| der(0x30, &parts.concat());
    let name = |common: &str| seq(&[der(0x31, &seq(&[der(0x06, &[0x55, 0x04, 0x03]), der(0x0c, common.as_bytes())]))]);
    let algorithm = seq(&[der(0x06, &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02])]);
    let validity = seq(&[der(0x17, b"240101120000Z"), der(0x17, b"340101120000Z")]);
    let key = seq(&[seq(&[der(0x06, &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01])]), der(0x03, &[0, 4])]);
    let body = seq(&[der(0xa0, &der(0x02, &[2])), der(0x02, &[1]), algorithm.clone(), name("Home CA"), validity, name(site), key]);
    seq(&[body, algorithm, der(0x03, &[0])]).iter().map(|b| format!("{b:02x}")).collect()
}

fn card(session: &mut Session<Memory>) -> Value {
    part(session, "prompts")["card"].clone()
}

#[test]
fn every_question_and_warning_says_who_asks_what_and_offers_a_way_out() {
    let mut cards = serde_json::Map::new();
    let site = "https://a.test";
    let prompts = [
        ("alert", json!({ "message": "Saved." })),
        ("confirm", json!({ "message": "Leave without saving?" })),
        ("text", json!({ "message": "Your name?", "default": "Ada" })),
        ("credentials", json!({ "realm": "Staff" })),
        ("credentials insecure", json!({ "kind": "credentials", "origin": "http://a.test", "insecure": true })),
        ("camera", json!({})),
        ("microphone", json!({})),
        ("camera and microphone", json!({ "kind": "camera+microphone", "origin": "https://meet.test", "topOrigin": site })),
        ("location", json!({})),
        ("protected media", json!({})),
        ("resend form", json!({})),
    ];
    for (name, data) in prompts {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        let mut asked = json!({ "id": 1, "kind": name, "origin": site });
        asked.as_object_mut().unwrap().extend(data.as_object().unwrap().clone());
        event(&mut session, "prompt", asked);
        cards.insert(name.into(), card(&mut session));
    }
    let chain = json!([certificate("nas.test")]);
    let events = [
        ("external", "external", json!({ "url": "mailto:ada@a.test", "origin": site })),
        ("https", "blocked", json!({ "url": "http://plain.test/", "reason": "https_only", "user": true })),
        ("malware", "blocked", json!({ "url": "https://evil.test/", "reason": "listed", "category": "malware" })),
        ("adult", "blocked", json!({ "url": "https://adult.test/", "reason": "listed", "category": "adult" })),
        ("certificate", "certificate_error", json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": chain })),
        ("certificate revoked", "certificate_error", json!({ "url": "https://nas.test/", "problem": "revoked", "chain": chain })),
    ];
    for (name, kind, data) in events {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        if name == "https" {
            call(&mut session, json!({ "do": "choose", "key": "level", "level": "strict" }));
        }
        event(&mut session, kind, data);
        cards.insert(name.into(), card(&mut session));
        if name == "certificate" {
            for step in ["details", "confirm"] {
                let id = card(&mut session)["id"].clone();
                call(&mut session, json!({ "do": "cert", "step": step, "id": id }));
                cards.insert(format!("{name} {step}"), card(&mut session));
            }
        }
    }
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let (profile, tab) = (session.shell.profile_id().unwrap(), session.shell.model.active.unwrap());
    let ask = Ask { profile, tab, install_id: "x".into(), host: "a.test".into(), name: "Notes".into(), badge: String::new() };
    session.shell.ext.asks.push(ask);
    cards.insert("extension".into(), card(&mut session));
    session.shell.ext.asks.clear();
    let (title, detail) = ("Let Notes reach nas.test?".to_owned(), "It is on your own network.".to_owned());
    session.shell.ext.servers_asks.push(ServersAsk { profile, request: 1, title, detail });
    cards.insert("servers".into(), card(&mut session));
    for (name, card) in &cards {
        let buttons = card["buttons"].as_array().unwrap_or_else(|| panic!("{name} has no card"));
        let said = card["title"].as_str().is_some_and(|t| !t.is_empty()) && !card["lines"].as_array().unwrap().is_empty();
        assert!(said && !buttons.is_empty() && buttons.iter().any(|b| b["waits"] == 0), "{name}: {card:#}");
    }
    golden("cards", &json!(cards));
}

#[test]
fn a_page_that_did_not_open_is_named_without_a_mark_until_the_user_leaves_it() {
    let chain = json!([certificate("nas.test")]);
    let stopped = [
        ("nas.test", "certificate_error", json!({ "url": "https://nas.test/x", "problem": "untrusted", "chain": chain })),
        ("plain.test", "blocked", json!({ "url": "http://plain.test/", "reason": "https_only", "user": true })),
        ("evil.test", "blocked", json!({ "url": "https://evil.test/", "reason": "listed", "category": "malware" })),
    ];
    for (host, kind, data) in stopped {
        let (_dir, mut session) = open();
        call(&mut session, json!({ "do": "choose", "key": "level", "level": "strict" }));
        load(&mut session, "https://a.test/", "Alpha");
        call(&mut session, json!({ "do": "open", "text": data["url"] }));
        event(&mut session, kind, data);
        event(&mut session, "stopped", json!({}));
        let parts = session.all()["parts"].clone();
        let (bar, page) = (&parts["bar"], &parts["page"]);
        assert_eq!((&bar["host"], &bar["warning"], &bar["glass"]), (&json!(host), &Value::Null, &json!(false)));
        assert_eq!(bar["label"], format!("Address: {host}"));
        assert_eq!((&page["site"]["host"], &page["secure"], &page["warning"]), (&json!(host), &json!(false), &Value::Null));
        assert_eq!(page["site"]["connection"]["text"], "Not Secure", "{host}");
        call(&mut session, json!({ "do": "refuse" }));
        let parts = session.all()["parts"].clone();
        assert_eq!((&parts["bar"]["host"], &parts["bar"]["warning"], &parts["page"]["secure"]), (&json!("a.test"), &Value::Null, &json!(true)));
    }
    for (error_page, left) in [(false, "https://a.test/"), (true, "https://a.test/down")] {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        event(&mut session, "failed", json!({ "url": "https://a.test/down", "message": "offline", "errorPage": error_page }));
        let shown = |session: &mut Session<Memory>| {
            let parts = session.all()["parts"].clone();
            let props = parts["views"][0]["props"].as_array().unwrap().clone();
            let view = props.iter().find(|p| p[0] == "shown").unwrap()[1].clone();
            json!([parts["page"]["url"], parts["page"]["secure"], view])
        };
        assert_eq!(shown(&mut session), json!(["https://a.test/down", false, false]), "covered while the failure is named");
        call(&mut session, json!({ "do": "dismissError" }));
        assert_eq!(shown(&mut session), json!([left, !error_page, !error_page]), "then the page in the view is named");
    }
}

#[test]
fn a_load_that_ends_without_a_page_leaves_the_address_of_the_page_on_screen() {
    let there = "https://bank.test/";
    let ends = [
        ("stopped", json!({})),
        ("finished", json!({ "url": there })),
        ("blocked", json!({ "url": there, "reason": "local_network" })),
        ("blocked", json!({ "url": there, "reason": "listed", "category": "ads" })),
        ("external", json!({ "url": "tel:1", "origin": "" })),
        ("download", json!({ "id": "d1", "name": "a.zip", "state": "started", "url": there })),
    ];
    let named = |session: &mut Session<Memory>| {
        let parts = session.all()["parts"].clone();
        let (bar, page) = (&parts["bar"], &parts["page"]);
        (json!([bar["host"], bar["warning"], page["site"]["host"], page["url"], page["loading"]]), page["warning"].clone())
    };
    let kept = (json!(["evil.test", "Not Secure", "evil.test", "http://evil.test/", false]), json!("Not Secure"));
    for (kind, data) in ends {
        let (_dir, mut session) = open();
        load(&mut session, "http://evil.test/", "Evil");
        call(&mut session, json!({ "do": "open", "text": there }));
        assert_eq!(named(&mut session).0, json!(["bank.test", null, "bank.test", there, true]));
        event(&mut session, kind, data.clone());
        assert_eq!(named(&mut session), kept, "{kind} {data}");
    }
    let (_dir, mut session) = open();
    load(&mut session, "http://evil.test/", "Evil");
    call(&mut session, json!({ "do": "open", "text": there }));
    assert_eq!(call(&mut session, json!({ "do": "stop" }))["effects"][0]["name"], "stop");
    assert_eq!(named(&mut session), kept, "the user's own Stop");
    event(&mut session, "finished", json!({ "url": there, "title": "Evil" }));
    assert_eq!(named(&mut session), kept, "Android finishes what was stopped");
    call(&mut session, json!({ "do": "open", "text": there }));
    event(&mut session, "started", json!({}));
    event(&mut session, "blocked", json!({ "url": "http://evil.test/next", "reason": "local_network", "loading": true }));
    event(&mut session, "stopped", json!({ "loading": true }));
    event(&mut session, "finished", json!({ "url": "http://evil.test/" }));
    assert_eq!(session.shell.active_url(), there, "what ended is an earlier load");
    event(&mut session, "stopped", json!({}));
    assert_eq!(named(&mut session), kept);
    event(&mut session, "committed", json!({ "url": there }));
    assert_eq!(named(&mut session).0, json!(["bank.test", null, "bank.test", there, true]), "a page that came all the same");
}

#[test]
fn a_load_that_ends_in_a_view_without_a_page_brings_the_page_before_back() {
    let (before, there) = ("https://a.test/", "https://b.test/");
    let loads = |session: &mut Session<Memory>| {
        let props = part(session, "views")[0]["props"].as_array().unwrap().clone();
        let load = props.iter().find(|p| p[0] == "load").unwrap()[1].clone();
        (load["url"].clone(), load["seq"].as_u64().unwrap(), load["opener"].clone())
    };
    let shown = |session: &mut Session<Memory>| {
        let page = part(session, "page");
        (page["url"].clone(), page["loading"].clone())
    };
    let opens = || {
        let (dir, mut session) = open();
        load(&mut session, before, "Alpha");
        call(&mut session, json!({ "do": "open", "text": there }));
        event(&mut session, "emptied", json!({}));
        (dir, session)
    };
    let ends = [
        ("stop", Value::Null),
        ("stopped", json!({})),
        ("blocked", json!({ "url": there, "reason": "local_network" })),
        ("external", json!({ "url": "tel:1", "origin": "" })),
        ("download", json!({ "id": "d1", "name": "a.zip", "state": "started", "url": there })),
    ];
    for (kind, mut data) in ends {
        let (_dir, mut session) = opens();
        let first = loads(&mut session).1;
        if matches!(kind, "stopped" | "download") {
            data["load"] = json!(first);
        }
        if kind == "stop" {
            assert_eq!(call(&mut session, json!({ "do": "stop" }))["effects"].as_array().map_or(0, Vec::len), 0, "the page before replaces it");
        } else {
            event(&mut session, kind, data);
        }
        assert_eq!(loads(&mut session), (json!(before), first + 1, json!(before)), "{kind}: as the page's own load, not the user's");
        event(&mut session, "stopped", json!({ "load": first }));
        event(&mut session, "download", json!({ "id": "d2", "name": "b.zip", "state": "started", "url": there, "load": first }));
        for late in [json!({}), json!({ "load": null, "loading": false })] {
            event(&mut session, "stopped", late);
        }
        assert_eq!(loads(&mut session).1, first + 1, "{kind}: what else comes of the load that ended");
        assert_eq!(shown(&mut session), (json!(before), json!(true)), "{kind}");
        assert_eq!(call(&mut session, json!({ "do": "stop" }))["effects"][0]["name"], "stop");
        assert_eq!((loads(&mut session).1, shown(&mut session)), (first + 1, (json!(before), json!(false))), "{kind}: it ends too and starts nothing");
        let page = session.shell.active_page().unwrap();
        assert!(page.load_failed && page.error.is_some(), "{kind}: a card names it");
        call(&mut session, json!({ "do": "reload" }));
        assert_eq!(loads(&mut session), (json!(before), first + 2, json!(before)), "{kind}: Retry");
        event(&mut session, "started", json!({}));
        event(&mut session, "committed", json!({ "url": before, "title": "Alpha" }));
        call(&mut session, json!({ "do": "open", "text": there }));
        call(&mut session, json!({ "do": "stop" }));
        assert_eq!((loads(&mut session).1, shown(&mut session)), (first + 3, (json!(before), json!(false))), "{kind}: the view has its page again");
    }

    let (_dir, mut session) = opens();
    event(&mut session, "failed", json!({ "url": there, "message": "offline" }));
    let number = loads(&mut session).1;
    event(&mut session, "stopped", json!({ "load": number }));
    assert_eq!(loads(&mut session).0, there, "its card stays");
    call(&mut session, json!({ "do": "dismissError" }));
    assert_eq!(loads(&mut session).0, before);
    event(&mut session, "failed", json!({ "url": before, "message": "offline" }));
    let last = loads(&mut session).1;
    call(&mut session, json!({ "do": "dismissError" }));
    assert_eq!(loads(&mut session), (json!(before), last + 1, json!(before)), "nothing else is there to show");
}

/// The address and number of the load the view is given.
fn given(session: &mut Session<Memory>) -> (Value, Value) {
    let props = part(session, "views")[0]["props"].as_array().unwrap().clone();
    let load = props.iter().find(|p| p[0] == "load").unwrap()[1].clone();
    (load["url"].clone(), load["seq"].clone())
}

#[test]
fn only_what_the_awaited_load_became_ends_it() {
    let (before, there) = ("https://a.test/", "https://b.test/");
    for emptied in [true, false] {
        let (_dir, mut session) = open();
        load(&mut session, before, "Alpha");
        let first = given(&mut session).1;
        call(&mut session, json!({ "do": "open", "text": there }));
        event(&mut session, "started", json!({}));
        if emptied {
            event(&mut session, "emptied", json!({}));
        }
        let waits = given(&mut session);
        for (id, about) in [("clicked", Value::Null), ("late", first)] {
            event(&mut session, "download", json!({ "id": id, "name": "a.zip", "state": "started", "load": about }));
            assert_eq!((given(&mut session), part(&mut session, "page")["url"].clone()), (waits.clone(), json!(there)), "{id}, emptied: {emptied}");
            event(&mut session, "stopped", json!({ "load": about, "loading": !emptied && about.is_null() }));
            assert_eq!((given(&mut session), part(&mut session, "page")["loading"].clone()), (waits.clone(), json!(true)), "{id}, emptied: {emptied}");
        }
        event(&mut session, "download", json!({ "id": "own", "name": "b.zip", "state": "started", "load": waits.1 }));
        assert_eq!(part(&mut session, "page")["url"], before);
        assert_eq!(given(&mut session).0, if emptied { before } else { there });
    }
}

#[test]
fn a_page_loaded_again_in_a_new_view_can_end_without_a_page() {
    for (kind, mut data) in [("stopped", json!({ "loading": false })), ("download", json!({ "id": "d", "name": "a.zip", "state": "started" }))] {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        event(&mut session, "emptied", json!({}));
        event(&mut session, "started", json!({}));
        data["load"] = given(&mut session).1;
        event(&mut session, kind, data);
        let page = session.shell.active_page().unwrap();
        assert!(!page.loading && page.load_failed && page.error.is_some(), "{kind}: a card stands in the empty view");
    }
}

#[test]
fn open_anyway_stays_while_the_page_before_comes_back() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
    event(&mut session, "emptied", json!({}));
    event(&mut session, "blocked", json!({ "url": "http://192.168.1.9/", "reason": "local_network" }));
    event(&mut session, "started", json!({}));
    event(&mut session, "committed", json!({ "url": "https://a.test/", "title": "Alpha" }));
    assert!(session.shell.can_open_anyway());
    load(&mut session, "https://c.test/", "Gamma");
    assert!(!session.shell.can_open_anyway(), "another page takes it away");
}

#[test]
fn a_waiting_address_outlives_the_process_of_the_page_before() {
    let there = json!("https://b.test/");
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let ends = |session: &mut Session<Memory>| {
        event(session, "emptied", json!({}));
        event(session, "crashed", json!({}))["effects"].as_array().map_or(0, Vec::len)
    };
    assert_eq!(ends(&mut session), 1, "the page alone loads again");
    call(&mut session, json!({ "do": "open", "text": there }));
    let number = given(&mut session).1;
    assert_eq!(ends(&mut session), 0, "not the page before");
    let again = given(&mut session);
    assert!(again.0 == there && again.1 != number && part(&mut session, "page")["loading"] == true);
    ends(&mut session);
    assert!(given(&mut session) == again && session.shell.active_page().unwrap().error.is_some(), "once");
    let retry = call(&mut session, json!({ "do": "reload" }));
    assert!(retry["effects"].as_array().is_none_or(|effects| effects.iter().all(|effect| effect["name"] != "reload")), "Retry loads no page before");
    let retried = given(&mut session);
    assert!(retried.0 == there && retried.1 != again.1);
}

#[test]
fn a_card_for_an_address_outlives_the_process_of_the_page_before() {
    let there = "https://b.test/";
    for (kind, data) in [
        ("failed", json!({ "url": there, "message": "offline" })),
        ("certificate_error", json!({ "url": there, "host": "b.test", "message": "expired" })),
        ("blocked", json!({ "url": there, "reason": "listed", "category": "malware" })),
    ] {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        call(&mut session, json!({ "do": "open", "text": there }));
        event(&mut session, kind, data);
        let (waits, card) = (given(&mut session), session.shell.active_page().unwrap().clone());
        assert!(!card.loading && (card.error.is_some() || card.stopped()), "{kind}");
        event(&mut session, "emptied", json!({}));
        assert_eq!(event(&mut session, "crashed", json!({}))["effects"].as_array().map_or(0, Vec::len), 0, "{kind}");
        assert_eq!(given(&mut session), waits, "{kind}: nothing loads unasked");
        let page = session.shell.active_page().unwrap();
        assert!(!page.loading && page.error == card.error && page.stopped() == card.stopped(), "{kind}: the card stays");
        call(&mut session, json!({ "do": "dismissError" }));
        assert_eq!(given(&mut session).0, "https://a.test/", "{kind}");
    }
}

#[test]
fn leaving_a_warning_loads_the_page_before_only_into_a_view_that_lost_it() {
    let (before, there) = ("https://a.test/", "https://b.test/");
    for (kind, data) in [
        ("certificate_error", json!({ "url": there, "problem": "untrusted", "chain": [certificate("b.test")] })),
        ("blocked", json!({ "url": there, "reason": "listed", "category": "malware" })),
    ] {
        for emptied in [true, false] {
            let (_dir, mut session) = open();
            load(&mut session, before, "Alpha");
            call(&mut session, json!({ "do": "open", "text": there }));
            if emptied {
                event(&mut session, "emptied", json!({}));
            }
            let waits = given(&mut session);
            event(&mut session, kind, data.clone());
            let id = card(&mut session)["id"].clone();
            call(&mut session, json!({ "do": "leave", "id": id }));
            assert_eq!(part(&mut session, "page")["url"], before, "{kind}, emptied: {emptied}");
            assert_eq!(given(&mut session) == waits, !emptied, "{kind}, emptied: {emptied}");
            assert_eq!(given(&mut session).0, if emptied { before } else { there }, "{kind}, emptied: {emptied}");
        }
    }
}

#[test]
fn going_back_from_a_blocked_site_closes_a_tab_that_never_held_a_page() {
    let there = "https://evil.test/";
    let leave = |session: &mut Session<Memory>| {
        event(session, "blocked", json!({ "url": there, "reason": "listed", "category": "malware" }));
        let id = card(session)["id"].clone();
        let left = call(session, json!({ "do": "leave", "id": id }));
        left["effects"].as_array().unwrap().iter().filter_map(|e| e["name"].as_str().map(str::to_owned)).collect::<Vec<_>>()
    };
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let first = session.shell.model.active.unwrap();
    for pinned in [false, true] {
        call(&mut session, json!({ "do": "open", "text": there, "new": true }));
        let key = session.shell.model.active.unwrap();
        if pinned {
            let id = tab(&session);
            call(&mut session, json!({ "do": "drop", "tab": id, "kind": "pinned" }));
        }
        assert!(!leave(&mut session).iter().any(|name| name == "pageBefore"), "pinned: {pinned}");
        assert_eq!((session.shell.model.active, session.shell.model.tab(key).is_some()), (Some(first), pinned), "pinned: {pinned}");
    }
}

/// Opens a blocked site in a new tab from the one in front, by a link or typed.
fn blocked_in_a_new_tab(session: &mut Session<Memory>, link: bool) -> browser_core::tabs::TabKey {
    let there = "https://evil.test/";
    if link {
        event(session, "popup", json!({ "url": there, "link": true }));
    } else {
        call(session, json!({ "do": "open", "text": there, "new": true }));
    }
    event(session, "blocked", json!({ "url": there, "reason": "listed", "category": "malware" }));
    session.shell.model.active.unwrap()
}

#[test]
fn going_back_from_a_blocked_site_shows_the_tab_it_was_opened_from() {
    for (link, pinned) in [(false, false), (true, false), (false, true), (true, true)] {
        for opener_closed in [false, true] {
            let (_dir, mut session) = open();
            let mut tabs = Vec::new();
            for name in ["a", "b", "c", "d"] {
                call(&mut session, json!({ "do": "open", "text": format!("https://{name}.test/"), "new": name != "a" }));
                load(&mut session, &format!("https://{name}.test/"), name);
                tabs.push(session.shell.model.active.unwrap());
            }
            session.shell.activate(tabs[1]);
            let key = blocked_in_a_new_tab(&mut session, link);
            if pinned {
                let id = tab(&session);
                call(&mut session, json!({ "do": "drop", "tab": id, "kind": "pinned" }));
            }
            let from = if opener_closed || !link { tabs[2] } else { tabs[1] };
            session.shell.activate(tabs[2]);
            if opener_closed {
                session.shell.close_tab(tabs[1]);
            }
            session.shell.activate(key);
            let id = card(&mut session)["id"].clone();
            call(&mut session, json!({ "do": "leave", "id": id }));
            let shown = (session.shell.model.active, session.shell.model.tab(key).is_some());
            assert_eq!(shown, (Some(from), pinned), "link: {link}, pinned: {pinned}, opener closed: {opener_closed}");
        }
    }
}

#[test]
fn going_back_from_a_blocked_site_offers_no_undo_for_a_tab_without_an_address() {
    for link in [false, true] {
        let (_dir, mut session) = open();
        load(&mut session, "https://a.test/", "Alpha");
        let first = session.shell.model.active;
        session.shell.new_tab(Some("https://b.test/"));
        session.shell.close_tab(session.shell.model.active.unwrap());
        session.shell.notice = None;
        session.shell.activate(first.unwrap());
        blocked_in_a_new_tab(&mut session, link);
        let id = card(&mut session)["id"].clone();
        call(&mut session, json!({ "do": "leave", "id": id }));
        assert_eq!((session.shell.notice.as_deref(), session.shell.can_undo()), ((!link).then_some("Tab closed"), !link), "link: {link}");
        assert!(link || session.shell.undo_close());
        assert_eq!(session.shell.active_url(), if link { "https://a.test/" } else { "https://evil.test/" }, "link: {link}");
        assert!(session.shell.reopen_closed(), "the tab closed before it stays");
        assert_eq!(session.shell.active_url(), "https://b.test/", "link: {link}");
    }
}

#[test]
fn a_listed_redirect_refused_beside_the_users_load_leaves_that_load_alone() {
    let there = "https://bank.test/";
    for before in [false, true] {
        for (category, told) in [("malware", "Dangerous site blocked."), ("popups", "Stopped a redirect to evil.test")] {
            let (_dir, mut session) = open();
            if before {
                load(&mut session, "https://a.test/", "Alpha");
            }
            call(&mut session, json!({ "do": "open", "text": there }));
            event(&mut session, "blocked", json!({ "url": "https://evil.test/", "reason": "listed", "category": category, "loading": true }));
            let page = session.shell.active_page().unwrap();
            assert_eq!((page.url.as_str(), page.loading, page.blocked.is_some()), (there, true, false), "{category}, a page before: {before}");
            assert!(session.shell.notice.as_deref().is_some_and(|n| n.starts_with(told)), "{category}: {:?}", session.shell.notice);
            assert!(!session.shell.can_open_anyway(), "{category}: the page asked for it, not the user");
            event(&mut session, "committed", json!({ "url": there }));
            assert_eq!(session.shell.active_page().unwrap().committed.as_deref(), Some(there), "{category}, a page before: {before}");
        }
    }
}

#[test]
fn going_back_from_a_blocked_site_keeps_the_engines_error_page_before_it() {
    for behind in [true, false] {
        let (_dir, mut session) = open();
        if behind {
            load(&mut session, "https://a.test/", "Alpha");
        }
        call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
        event(&mut session, "failed", json!({ "url": "https://b.test/", "message": "offline", "errorPage": true }));
        let key = session.shell.model.active;
        call(&mut session, json!({ "do": "open", "text": "https://evil.test/" }));
        event(&mut session, "blocked", json!({ "url": "https://evil.test/", "reason": "listed", "category": "malware" }));
        let id = card(&mut session)["id"].clone();
        let left = call(&mut session, json!({ "do": "leave", "id": id }));
        assert_eq!((left["effects"].as_array().unwrap().len(), &left["effects"][0]["name"]), (1, &json!("pageBefore")), "a page behind it: {behind}");
        assert_eq!((session.shell.model.active, session.shell.active_url().as_str()), (key, "https://b.test/"), "a page behind it: {behind}");
    }
}

#[test]
fn back_while_an_address_waits_in_a_view_without_a_page_can_end_without_one() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
    event(&mut session, "emptied", json!({}));
    let number = given(&mut session).1;
    assert_eq!(call(&mut session, json!({ "do": "pageBack" }))["effects"][0]["name"], "back");
    event(&mut session, "stopped", json!({ "load": number, "loading": true }));
    event(&mut session, "started", json!({}));
    assert_eq!(given(&mut session).1, number, "the address that Back replaced");
    event(&mut session, "stopped", json!({ "load": number, "loading": false }));
    assert_eq!(given(&mut session).0, "https://a.test/", "the page before comes back");
}

#[test]
fn a_page_drawn_while_another_load_goes_on_is_on_screen_again() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
    event(&mut session, "emptied", json!({}));
    let waits = given(&mut session);
    event(&mut session, "committed", json!({ "url": "https://a.test/", "title": "Alpha", "loading": true }));
    assert_eq!(call(&mut session, json!({ "do": "stop" }))["effects"][0]["name"], "stop");
    let page = part(&mut session, "page");
    assert_eq!((given(&mut session), &page["url"], &page["loading"]), (waits, &json!("https://a.test/"), &json!(false)), "it needs no second load");
}

#[test]
fn a_download_beside_the_reload_after_a_crash_does_not_end_it() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "emptied", json!({}));
    event(&mut session, "crashed", json!({}));
    event(&mut session, "started", json!({}));
    event(&mut session, "download", json!({ "id": "d", "name": "a.zip", "state": "started", "load": null }));
    let page = session.shell.active_page().unwrap();
    assert!(page.loading && page.error.is_none());
}

#[test]
fn questions_go_with_the_page_that_asked() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "prompt", json!({ "id": 1, "kind": "camera", "origin": "https://a.test" }));
    event(&mut session, "external", json!({ "url": "tel:1", "origin": "https://a.test" }));
    assert!(session.shell.prompts.len() == 1 && session.shell.external.is_some());
    call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
    event(&mut session, "emptied", json!({}));
    assert!(session.shell.prompts.is_empty() && session.shell.external.is_none());
    event(&mut session, "external", json!({ "url": "tel:2", "origin": "" }));
    event(&mut session, "emptied", json!({}));
    assert!(session.shell.external.is_some(), "the load that ended asked, not the page that comes back");
    event(&mut session, "committed", json!({ "url": "https://a.test/", "title": "Alpha" }));
    event(&mut session, "prompt", json!({ "id": 2, "kind": "camera", "origin": "https://a.test" }));
    assert_eq!(session.shell.prompts.len(), 1, "no answer was remembered");
}

#[test]
fn stopping_the_reload_of_a_crashed_page_leaves_a_card() {
    let (_dir, mut session) = open();
    let shown = |session: &Session<Memory>| {
        let page = session.shell.active_page().unwrap();
        (page.url.clone(), page.loading, page.load_failed && page.error.is_some())
    };
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "emptied", json!({}));
    assert_eq!(event(&mut session, "crashed", json!({}))["effects"][0]["name"], "reload");
    event(&mut session, "started", json!({}));
    assert_eq!(shown(&session), ("https://a.test/".into(), true, false));
    call(&mut session, json!({ "do": "stop" }));
    assert_eq!(shown(&session), ("https://a.test/".into(), false, true), "nothing is on screen, so a card says so");
    call(&mut session, json!({ "do": "reload" }));
    assert_eq!(shown(&session), ("https://a.test/".into(), true, false), "Retry");
}

#[test]
fn a_load_that_ends_without_a_page_changes_nothing_where_none_is_on_screen() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "open", "text": "https://bank.test/" }));
    event(&mut session, "stopped", json!({}));
    let page = part(&mut session, "page");
    assert_eq!((&page["url"], &page["loading"], &page["secure"]), (&json!("https://bank.test/"), &json!(false), &json!(false)));
    for url in ["https://a.test/", "https://down.test/"] {
        load(&mut session, "https://a.test/", "Alpha");
        call(&mut session, json!({ "do": "open", "text": url }));
        event(&mut session, "failed", json!({ "url": url, "message": "offline" }));
        event(&mut session, "stopped", json!({}));
        let page = part(&mut session, "page");
        assert_eq!((&page["url"], &page["secure"]), (&json!(url), &json!(false)), "its card names it");
    }
}

#[test]
fn a_page_is_marked_as_not_secure_from_its_commit_whether_or_not_it_ever_finishes_loading() {
    let (_dir, mut session) = open();
    let marked = |session: &mut Session<Memory>| {
        let parts = session.all()["parts"].clone();
        let (bar, page) = (&parts["bar"], &parts["page"]);
        let marks = [bar["warning"] == "Not Secure", page["warning"] == "Not Secure", page["site"]["connection"]["text"] == "Not Secure"];
        assert!(marks.iter().all(|mark| *mark == marks[0]) && bar["glass"] == false && page["secure"] == false, "{bar:#}");
        marks[0]
    };
    load(&mut session, "http://plain.test/", "Plain");
    assert!(marked(&mut session));
    call(&mut session, json!({ "do": "open", "text": "http://slow.test/" }));
    assert!(!marked(&mut session), "not there yet");
    event(&mut session, "started", json!({ "url": "http://slow.test/" }));
    event(&mut session, "committed", json!({ "url": "http://slow.test/", "title": "" }));
    assert!(session.shell.active_page().is_some_and(|page| page.loading));
    assert!(marked(&mut session), "there, and still loading");
    call(&mut session, json!({ "do": "open", "text": "http://down.test/" }));
    event(&mut session, "failed", json!({ "url": "http://down.test/", "message": "offline" }));
    assert!(!marked(&mut session), "could not be loaded");
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().set_cert_exception(profile, "nas.test", 443, "aa").unwrap();
    session.shell.cert_exceptions();
    call(&mut session, json!({ "do": "open", "text": "https://nas.test/" }));
    assert!(!marked(&mut session), "a trusted certificate counts once its page is there");
    load(&mut session, "https://nas.test/", "Nas");
    assert!(marked(&mut session));
}

#[test]
fn a_swipe_between_a_warning_and_a_plain_page_takes_the_mark_along() {
    let (_dir, mut session) = open();
    load(&mut session, "http://plain.test/", "Plain");
    let plain = tab(&session);
    call(&mut session, json!({ "do": "open", "text": "https://nas.test/", "new": true }));
    let nas = tab(&session);
    assert_ne!(plain, nas);
    event(&mut session, "certificate_error", json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": [certificate("nas.test")] }));
    for (tab, host, warning, label) in [
        (&nas, "nas.test", Value::Null, "Address: nas.test"),
        (&plain, "plain.test", json!("Not Secure"), "Address: Not Secure, plain.test"),
        (&nas, "nas.test", Value::Null, "Address: nas.test"),
    ] {
        call(&mut session, json!({ "do": "activate", "tab": tab }));
        let bar = session.all()["parts"]["bar"].clone();
        assert_eq!((&bar["host"], &bar["warning"], &bar["glass"], &bar["label"]), (&json!(host), &warning, &json!(false), &json!(label)));
    }
}

#[test]
fn going_back_refuses_what_a_card_asks_and_steps_out_of_a_certificate() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "prompt", json!({ "id": 7, "kind": "camera", "origin": "https://a.test" }));
    let refused = call(&mut session, json!({ "do": "refuse" }));
    assert_eq!(refused["effects"][0]["args"], json!({ "id": 7, "accept": false }));
    let error = json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": [certificate("nas.test")] });
    event(&mut session, "certificate_error", error);
    let first = card(&mut session)["id"].clone();
    for step in ["details", "confirm"] {
        let id = card(&mut session)["id"].clone();
        call(&mut session, json!({ "do": "cert", "step": step, "id": id }));
    }
    let seen: Vec<bool> = (0..3)
        .map(|_| {
            call(&mut session, json!({ "do": "refuse" }));
            card(&mut session)["details"].is_object()
        })
        .collect();
    assert_eq!((seen, card(&mut session)), (vec![true, false, false], Value::Null));
    event(&mut session, "certificate_error", json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": [certificate("nas.test")] }));
    let id = card(&mut session)["id"].clone();
    let left = call(&mut session, json!({ "do": "leave", "id": id }));
    assert_eq!((left["effects"].as_array().unwrap().len(), &left["effects"][0]["name"]), (1, &json!("pageBefore")), "what still loads goes on");
    call(&mut session, json!({ "do": "open", "text": "https://nas.test/", "new": true }));
    event(&mut session, "certificate_error", json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": [certificate("nas.test")] }));
    let (tab, id) = (part(&mut session, "tabs")["active"].clone(), card(&mut session)["id"].clone());
    let closed = call(&mut session, json!({ "do": "leave", "id": id }));
    assert_ne!(part(&mut session, "tabs")["active"], tab);
    assert!(closed["effects"].as_array().unwrap().iter().all(|e| e["name"] != "pageBefore"), "another tab goes on");
    assert!(session.shell.cert_exceptions().is_empty());
    let error = json!({ "url": "https://nas.test/", "problem": "untrusted", "chain": [certificate("nas.test")] });
    event(&mut session, "certificate_error", error);
    assert_ne!(card(&mut session)["id"], first, "the same warning again is another card");
    assert_eq!(call(&mut session, json!({ "do": "copyFingerprint", "fingerprint": "00" }))["effects"], json!([]), "only what the page shows");
}

#[test]
fn a_notice_offers_to_open_only_after_the_wait() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let offered = event(&mut session, "blocked", json!({ "url": "https://popup.test/", "reason": "listed", "category": "popups" }));
    let notice = &offered["parts"]["prompts"]["notice"];
    assert_eq!((&notice["actions"][0]["label"], &notice["actions"][0]["waits"]), (&json!("Open Anyway"), &json!(700)));
    let (open, now) = (notice["actions"][0]["call"].clone(), Instant::now());
    session.call_at(&open, now);
    assert_eq!(session.shell.active_url(), "https://a.test/", "too soon");
    session.call_at(&open, now + GUARD);
    assert_eq!(session.shell.active_url(), "https://popup.test/");
}

#[test]
fn a_held_download_waits_with_its_two_buttons() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "download", json!({ "id": "7", "state": "started", "name": "a.zip" }));
    event(&mut session, "download", json!({ "id": "7", "state": "flagged", "name": "a.zip", "host": "bad.test" }));
    let held = part(&mut session, "prompts")["held"].clone();
    golden("held", &held);
    assert_eq!(call(&mut session, held[0]["buttons"][1]["call"].clone())["effects"], json!([]), "too soon to keep it");
    let deleted = call(&mut session, held[0]["buttons"][0]["call"].clone());
    assert_eq!(deleted["effects"][0]["args"], json!({ "id": "7", "keep": false }));
    assert_eq!(part(&mut session, "prompts")["held"], json!([]));
}

#[test]
fn the_site_card_names_the_connection_and_changes_only_the_answers_it_lists() {
    let (_dir, mut session) = open();
    load(&mut session, "http://a.test/", "Alpha");
    assert_eq!(part(&mut session, "page")["site"]["connection"]["text"], "Not Secure");
    load(&mut session, "https://a.test/", "Alpha");
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().set_permission(profile, "https://a.test", "camera", "allow").unwrap();
    let site = part(&mut session, "page")["site"].clone();
    golden("site", &site);
    let strict = call(&mut session, site["choices"][2]["call"].clone())["parts"]["page"]["site"].clone();
    assert_eq!((&strict["choices"][0]["chosen"], &strict["choices"][2]["chosen"]), (&json!(false), &json!(true)));
    let about = &site["about"];
    call(&mut session, json!({ "do": "sitePermission", "about": about, "origin": "https://b.test", "kind": "camera", "decision": "allow" }));
    call(&mut session, json!({ "do": "sitePermission", "about": about, "origin": "https://a.test", "kind": "camera", "decision": "always" }));
    assert_eq!(session.shell.store().permissions(profile).unwrap().len(), 1);
    assert_eq!(part(&mut session, "page")["site"]["permissions"][0]["options"][0]["chosen"], true);
    call(&mut session, site["permissions"][0]["remove"].clone());
    assert!(session.shell.store().permissions(profile).unwrap().is_empty());
}

#[test]
fn tarn_is_covered_in_the_app_switcher_while_anything_of_a_private_tab_shows() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let cover = |session: &mut Session<Memory>| part(session, "page")["cover"]["name"].clone();
    assert!(cover(&mut session).is_null());
    call(&mut session, json!({ "do": "private", "on": true }));
    load(&mut session, "https://music.test/", "Secret song");
    let view = tab(&session);
    let left = call(&mut session, json!({ "do": "open", "text": "https://b.test/", "new": true }));
    let asked = left["effects"].as_array().unwrap().iter().find(|e| e["name"] == "readMedia").unwrap();
    let playing = json!({ "seq": asked["args"]["seq"], "url": "https://music.test/", "text": r#"{"playing":true,"title":"","position":1}"# });
    call(&mut session, json!({ "do": "event", "view": view, "name": "mediaState", "data": playing }));
    let mut download = json!({ "id": "d1", "name": "secret.zip", "state": "started" });
    call(&mut session, json!({ "do": "event", "view": view, "name": "download", "data": download }));
    assert_eq!((&part(&mut session, "media")["title"], cover(&mut session)), (&json!("Secret song"), json!("Private")));
    let home = session.shell.model.spaces.iter().position(|s| !s.private).unwrap();
    session.shell.step(|s| {
        s.switch_space(home);
        Vec::new()
    });
    assert_eq!((&part(&mut session, "media")["shown"], &part(&mut session, "page")["mode"]), (&json!(false), &Value::Null));
    assert_eq!(cover(&mut session), "Private", "its download is still listed");
    let front = tab(&session);
    download["state"] = json!("finished");
    call(&mut session, json!({ "do": "event", "view": front, "name": "download", "data": download }));
    assert!(cover(&mut session).is_null());
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null, "whichever tab tells of its end");
    call(&mut session, json!({ "do": "private", "on": true }));
    assert!(part(&mut session, "prompts")["notice"]["text"].as_str().unwrap().contains("secret.zip"));
}

#[test]
fn a_call_left_keeps_its_chat_beside_what_plays() {
    let (_dir, mut session) = open();
    let url = "https://meet.google.com/abc-defg-hij";
    load(&mut session, url, "Meet");
    let view = tab(&session);
    let left = call(&mut session, json!({ "do": "open", "text": "https://b.test/", "new": true }));
    let ask = |answer: &Value, name: &str| answer["effects"].as_array().unwrap().iter().find(|e| e["name"] == name).map(|e| e["args"].clone());
    for (asked, name, said) in
        [("readMedia", "mediaState", r#"{"playing":true,"title":"Call"}"#), ("readMeet", "meetChat", r#"[["A","1"],["Ana","hi"],["","hello"],["B","2"]]"#)]
    {
        let seq = ask(&left, asked).unwrap()["seq"].clone();
        call(&mut session, json!({ "do": "event", "view": view, "name": name, "data": { "seq": seq, "url": url, "text": said } }));
    }
    let chat = part(&mut session, "media")["chat"].clone();
    assert_eq!((&chat["lines"], &chat["hint"]), (&json!(["Ana: hi", "hello", "B: 2"]), &json!("Message the call")));
    let mut say = chat["call"].clone();
    say["text"] = json!(" bye ");
    assert_eq!(ask(&call(&mut session, say.clone()), "sendMeet").unwrap()["text"], "bye");
    say["tab"] = json!(tab(&session));
    assert_eq!(ask(&call(&mut session, say), "sendMeet"), None, "only the call that is shown is spoken to");
}

#[test]
fn the_iphones_launch_screen_has_the_ground_of_the_page() {
    let set = include_str!("../../../mobile/ios/Tarn/Assets.xcassets/LaunchGround.colorset/Contents.json");
    let set: Value = serde_json::from_str(set).unwrap();
    for (color, tokens) in set["colors"].as_array().unwrap().iter().zip([Tokens::LIGHT, Tokens::DARK]) {
        let part = |name: &str| u32::from_str_radix(&color["color"]["components"][name].as_str().unwrap()[2..], 16).unwrap();
        assert_eq!(part("red") << 24 | part("green") << 16 | part("blue") << 8 | 0xff, tokens.page);
    }
}

#[test]
fn motion_is_reduced_where_the_system_or_the_user_asks_for_it() {
    let (_dir, mut session) = open();
    let mut still = |system: bool, own: bool| {
        call(&mut session, json!({ "do": "appearance", "light": false, "still": system }));
        session.shell.set_switch(browser_core::prefs::REDUCE_MOTION, own);
        session.shell.apply_theme();
        call(&mut session, json!({ "do": "front", "screen": "page", "page": true }));
        part(&mut session, "theme")["reduceMotion"].clone()
    };
    assert_eq!([(false, false), (true, false), (false, true), (true, true)].map(|(system, own)| still(system, own)), [false, true, true, true]);
}

#[test]
fn every_word_about_a_private_download_stays_in_the_private_space() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let home = session.shell.model.spaces.iter().position(|s| !s.private).unwrap();
    call(&mut session, json!({ "do": "private", "on": true }));
    load(&mut session, "https://b.test/", "Beta");
    let view = tab(&session);
    let told = |session: &mut Session<Memory>, id: &str, state: &str| {
        call(
            session,
            json!({ "do": "event", "view": view, "name": "download", "data": { "id": id, "name": "secret.zip", "state": state, "host": "bad.test", "message": "secret.zip" } }),
        );
        part(session, "prompts")["notice"].clone()
    };
    let leave = |session: &mut Session<Memory>| {
        session.shell.step(|s| {
            s.switch_space(home);
            Vec::new()
        })
    };
    for (id, state) in [("d1", "started"), ("d1", "flagged"), ("d1", "failed"), ("d2", "failed"), ("", "failed")] {
        leave(&mut session);
        assert_eq!(told(&mut session, id, state), Value::Null, "{id} {state}");
    }
    call(&mut session, json!({ "do": "private", "on": true }));
    assert!(part(&mut session, "prompts")["notice"]["text"].as_str().unwrap().contains("secret.zip"));
    call(&mut session, json!({ "do": "private", "on": false }));
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null, "it goes with the private space");
    told(&mut session, "d3", "failed");
    call(&mut session, json!({ "do": "private", "on": true }));
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null, "nor does it reach the next one");
    call(&mut session, json!({ "do": "private", "on": false }));

    call(&mut session, json!({ "do": "burner" }));
    load(&mut session, "https://c.test/", "Gamma");
    let view = tab(&session);
    call(
        &mut session,
        json!({ "do": "event", "view": view, "name": "download", "data": { "id": "d4", "name": "burnt.zip", "state": "failed", "message": "gone" } }),
    );
    assert!(part(&mut session, "prompts")["notice"]["text"].as_str().unwrap().contains("burnt.zip"));
    leave(&mut session);
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null, "nor does a burner leave one behind");
    call(&mut session, json!({ "do": "private", "on": true }));
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null);
}

#[test]
fn a_notice_stays_until_dismissed_while_a_screen_reader_is_on() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let view = tab(&session);
    let told = |session: &mut Session<Memory>, id: &str, state: &str| {
        let data = json!({ "id": id, "name": format!("{id}.zip"), "state": state, "message": "gone" });
        call(session, json!({ "do": "event", "view": view, "name": "download", "data": data }));
        part(session, "prompts")["notice"].clone()
    };
    assert_eq!(told(&mut session, "d0", "finished")["ms"], 5000);
    call(&mut session, json!({ "do": "appearance", "light": true, "reads": true }));
    assert_eq!(part(&mut session, "prompts")["notice"]["ms"], Value::Null, "also the one on screen");
    for n in 1..40 {
        let notice = told(&mut session, &format!("d{n}"), "finished");
        assert!(notice["text"].as_str().unwrap().contains(&format!("d{n}.zip")), "the newest, {notice}");
        assert_eq!((&notice["ms"], &notice["behind"]), (&Value::Null, &json!([])));
    }
    let text = part(&mut session, "prompts")["notice"]["text"].clone();
    call(&mut session, json!({ "do": "notice", "act": "dismiss", "text": text }));
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null, "none waits behind it");

    let failed = |session: &mut Session<Memory>, id: &str, reads: bool| {
        call(session, json!({ "do": "appearance", "light": true, "reads": reads }));
        let notice = told(session, id, "failed");
        call(session, json!({ "do": "notice", "act": "dismiss", "text": notice["text"] }));
        [&notice["tone"], &notice["ms"], &notice["actions"]].map(Value::clone)
    };
    assert_eq!(failed(&mut session, "e", true), failed(&mut session, "e", false), "a warning keeps its own rules");
    call(&mut session, json!({ "do": "appearance", "light": true }));
    assert_eq!(told(&mut session, "f", "finished")["ms"], 5000);
}

#[test]
fn the_site_card_acts_only_on_the_site_it_names() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let profile = session.shell.profile_id().unwrap();
    for host in ["a.test", "b.test"] {
        session.shell.store().set_cert_exception(profile, host, 443, "aa").unwrap();
        session.shell.store().set_permission(profile, &format!("https://{host}"), "camera", "allow").unwrap();
    }
    event(&mut session, "title", json!({ "title": "Alpha" }));
    call(&mut session, json!({ "do": "front", "screen": "menu", "page": false }));
    call(&mut session, json!({ "do": "panel", "id": "menu" }));
    let parts = session.all()["parts"].clone();
    let site = &parts["page"]["site"];
    let named = |name: &str, key: &str, value: Value| json!({ "do": name, "about": site["about"], key: value });
    let calls = [
        site["choices"][3]["call"].clone(),
        site["permissions"][0]["remove"].clone(),
        site["clear"]["call"].clone(),
        parts["panel"]["dark"]["call"].clone(),
        named("siteBlocking", "on", json!(false)),
        named("sitePopups", "rule", json!("Block")),
        named("siteMute", "on", json!(true)),
        named("forgetCertificate", "on", json!(true)),
    ];
    let kept = |session: &mut Session<Memory>| {
        let site = session.all()["parts"]["page"]["site"].clone();
        let store = session.shell.store();
        (site, store.permissions(profile).unwrap().len(), store.cert_exceptions(profile).unwrap().len(), session.shell.site_dark())
    };
    let elsewhere: [fn(&mut Session<Memory>); 3] = [
        |session| load(session, "https://b.test/", "Beta"),
        |session| load(session, "https://a.test:8443/", "Another server"),
        |session| {
            call(session, json!({ "do": "private", "on": true }));
            load(session, "https://a.test/", "Alpha in private");
        },
    ];
    for go in elsewhere {
        go(&mut session);
        let before = kept(&mut session);
        for named in &calls {
            let mut named = named.clone();
            assert!(call(&mut session, named.clone())["result"].is_null(), "asks nothing about another site: {named}");
            named["confirmed"] = json!(true);
            assert_eq!(call(&mut session, named.clone())["effects"], json!([]), "{named}");
            assert_eq!(kept(&mut session), before, "{named}");
        }
        assert_eq!(call(&mut session, json!({ "do": "siteBlocking", "on": false }))["effects"], json!([]), "a call has to name its site");
        assert_eq!(kept(&mut session), before);
    }
    call(&mut session, json!({ "do": "private", "on": false }));
    load(&mut session, "https://a.test/other", "Alpha");
    for named in calls {
        session.shell.store().set_cert_exception(profile, "a.test", 443, "aa").unwrap();
        let before = (kept(&mut session), session.shell.active_page().unwrap().muted_host.clone(), part(&mut session, "page")["muted"].clone());
        let mut named = named.clone();
        named["confirmed"] = json!(true);
        call(&mut session, named.clone());
        assert_ne!(
            (kept(&mut session), session.shell.active_page().unwrap().muted_host.clone(), part(&mut session, "page")["muted"].clone()),
            before,
            "{named}"
        );
    }
}

#[test]
fn clearing_a_site_asks_first_and_reloads_it_once_the_page_view_is_done() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let site = part(&mut session, "page")["site"].clone();
    assert_eq!(site["privacy"]["opens"], "settings:privacy");
    let profile = session.shell.profile_id().unwrap();
    for host in ["a.test", "b.test"] {
        session.shell.store().set_cert_exception(profile, host, 443, "aa").unwrap();
    }
    let mut clear = site["clear"]["call"].clone();
    let asked = call(&mut session, clear.clone());
    assert_eq!(asked["result"]["confirm"]["title"], "Clear what a.test stored?");
    assert_eq!(session.shell.store().cert_exceptions(profile).unwrap().len(), 2, "nothing goes before the answer");
    clear["confirmed"] = json!(true);
    let sent = call(&mut session, clear);
    let command = sent["effects"].as_array().unwrap().iter().find(|e| e["name"] == "clearSite").unwrap().clone();
    assert_eq!(command["args"], json!({ "host": "a.test" }));
    let left = session.shell.store().cert_exceptions(profile).unwrap();
    assert_eq!(left.iter().map(|(host, ..)| host.as_str()).collect::<Vec<_>>(), ["b.test"]);
    let cleared = event(&mut session, "siteCleared", json!({ "host": "a.test", "cleared": true }));
    let props = cleared["parts"]["views"][0]["props"].as_array().unwrap();
    assert!(props.iter().any(|p| p[0] == "load" && p[1]["url"] == "https://a.test/"), "the page loads again: {props:?}");
    assert_eq!(session.shell.notice.as_deref(), Some("Cleared stored data for a.test."));
}

fn act(session: &mut Session<Memory>, name: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("panelAct"), json!(name));
    call(session, fields)
}

fn panel(session: &mut Session<Memory>, id: &str) -> Value {
    call(session, json!({ "do": "panel", "id": id }));
    part(session, "panel")
}

/// The names of every icon in `shown`, which the shells draw from the desktop's files.
fn glyphs(shown: &Value, found: &mut Vec<String>) {
    match shown {
        Value::Object(fields) => fields.iter().for_each(|(name, value)| match value.as_str() {
            Some(glyph) if name == "glyph" && !glyph.is_empty() => found.push(glyph.to_owned()),
            _ => glyphs(value, found),
        }),
        Value::Array(list) => list.iter().for_each(|value| glyphs(value, found)),
        _ => {}
    }
}

fn row_labels(panel: &Value) -> Vec<String> {
    let sections = panel["sections"].as_array().unwrap().iter();
    sections.flat_map(|s| s["rows"].as_array().unwrap()).map(|r| r["label"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn every_screen_over_the_page_has_its_words_and_its_calls() {
    let (_dir, mut session) = open();
    let mut shown = serde_json::Map::new();
    for id in ["tabs", "menu", "find", "findTabs", "reader", "downloads", "history", "bookmarks", "readingList", "qr"] {
        shown.insert(format!("{id}, empty"), panel(&mut session, id));
    }
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "later" }));
    call(&mut session, json!({ "do": "open", "text": "https://b.test/x", "new": true }));
    for name in ["committed", "finished"] {
        event(&mut session, name, json!({ "url": "https://b.test/x", "title": "Beta", "canGoBack": false, "canGoForward": true }));
    }
    call(&mut session, json!({ "do": "bookmark" }));
    let profile = session.shell.profile_id().unwrap();
    for (from, path, state) in [("https://b.test/files/7", "/tmp/report.pdf", "finished"), ("photo.png", "", "failed")] {
        session.shell.core.disk.add_download(profile, from, path, state, 1).unwrap();
    }
    event(&mut session, "download", json!({ "id": "d1", "state": "started", "name": "film.mp4", "total": 2_000_000, "pausable": true }));
    event(&mut session, "download", json!({ "id": "d1", "state": "progress", "received": 500_000, "total": 2_000_000 }));
    for id in ["tabs", "menu", "downloads", "history", "bookmarks", "readingList", "qr"] {
        shown.insert(id.to_owned(), panel(&mut session, id));
    }
    let mut shown = Value::Object(shown);
    let (mut named, icons) = (Vec::new(), Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/icons"));
    glyphs(&shown, &mut named);
    named.iter().for_each(|glyph| assert!(icons.join(format!("{glyph}.svg")).exists(), "{glyph}"));
    for day in shown["history"]["sections"].as_array_mut().unwrap() {
        for row in day["rows"].as_array_mut().unwrap() {
            row["detail"] = json!("now");
        }
    }
    shown["qr"]["modules"] = json!(shown["qr"]["modules"].as_array().unwrap().len());
    golden("panels", &shown);
    call(&mut session, json!({ "do": "panel", "id": null }));
    assert_eq!(part(&mut session, "panel"), Value::Null);
}

#[test]
fn find_searches_once_typing_pauses_and_follows_the_page_in_front() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let first = tab(&session);
    panel(&mut session, "find");
    let typed = call(&mut session, json!({ "do": "panelText", "text": "lake" }));
    let later = &typed["effects"][0];
    assert_eq!((&later["do"], &later["ms"]), (&json!("later"), &json!(150)));
    let old = later["call"].clone();
    let due = call(&mut session, json!({ "do": "panelText", "text": "lakes" }))["effects"][0]["call"].clone();
    assert_eq!(call(&mut session, old)["effects"], json!([]), "typing went on");
    assert_eq!(
        call(&mut session, due)["effects"][0],
        json!({ "do": "command", "view": first, "name": "find", "args": { "text": "lakes", "backwards": false } })
    );
    let found = event(&mut session, "found", json!({ "matched": 4, "current": 2 }));
    assert_eq!((&found["parts"]["panel"]["count"], &found["parts"]["panel"]["none"]), (&json!("2 of 4"), &json!(false)));
    let moved = call(&mut session, json!({ "do": "open", "text": "https://b.test/", "new": true }));
    assert!(moved["effects"].as_array().unwrap().contains(&json!({ "do": "command", "view": first, "name": "clearFind", "args": null })));
    assert_eq!(moved["parts"]["panel"]["count"], "");
    event(&mut session, "committed", json!({ "url": "https://b.test/", "title": "Beta" }));
    let loaded = event(&mut session, "finished", json!({ "url": "https://b.test/", "title": "Beta" }));
    let again = json!({ "do": "command", "view": tab(&session), "name": "find", "args": { "text": "lakes", "backwards": false } });
    assert!(loaded["effects"].as_array().unwrap().contains(&again), "{loaded}");
    let closed = call(&mut session, json!({ "do": "panel", "id": null }));
    assert_eq!(closed["effects"][0]["name"], "clearFind");
}

#[test]
fn a_tab_dropped_on_another_takes_its_place_and_kind() {
    let (_dir, mut session) = open();
    for (url, title) in [("https://a.test/", "Alpha"), ("https://b.test/", "Beta"), ("https://c.test/", "Gamma")] {
        call(&mut session, json!({ "do": "newTab" }));
        load(&mut session, url, title);
    }
    let order = |session: &mut Session<Memory>| {
        let tabs = part(session, "tabs")["tabs"].clone();
        tabs.as_array().unwrap().iter().map(|t| (t["title"].as_str().unwrap().to_owned(), t["id"].clone(), t["kind"].clone())).collect::<Vec<_>>()
    };
    let before = order(&mut session);
    call(&mut session, json!({ "do": "drop", "tab": before[2].1, "target": before[0].1 }));
    let after = order(&mut session);
    assert_eq!([&after[0].0, &after[1].0, &after[2].0], [&before[2].0, &before[0].0, &before[1].0]);
    call(&mut session, json!({ "do": "drop", "tab": after[1].1, "target": null, "kind": "pinned" }));
    let pinned = order(&mut session);
    assert_eq!((&pinned[0].1, &pinned[0].2), (&after[1].1, &json!("pinned")));
    assert_eq!(call(&mut session, json!({ "do": "drop", "tab": after[1].1, "target": "n999" }))["parts"], json!({}));
}

#[test]
fn bookmarks_are_made_named_moved_and_removed_by_their_rows() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let made = call(&mut session, json!({ "do": "bookmark" }));
    assert!(made["effects"].as_array().unwrap().contains(&json!({ "do": "show", "screen": "bookmarks" })), "{made}");
    let shown = panel(&mut session, "bookmarks").to_string();
    assert_eq!((shown.matches("\"renaming\":true").count(), session.shell.bookmarks().len()), (1, 1), "{shown}");
    act(&mut session, "newFolder", json!({}));
    let shown = part(&mut session, "panel");
    let own = |shown: &Value, label: &str| {
        let sections = shown["sections"].as_array().unwrap().iter();
        sections.flat_map(|s| s["rows"].as_array().unwrap()).find(|r| r["label"] == label && r["acts"] != json!([])).unwrap().clone()
    };
    let folder = own(&shown, "New Folder");
    assert_eq!(folder["renaming"], true);
    let mut rename = folder["acts"][0]["call"].clone();
    rename["text"] = json!("Trips");
    call(&mut session, rename);
    let page = own(&part(&mut session, "panel"), "Alpha");
    let to = page["acts"].as_array().unwrap().iter().find(|a| a["menu"]["title"] == "Move to").unwrap()["menu"]["acts"][0].clone();
    assert_eq!(to["label"], "Trips");
    call(&mut session, to["call"].clone());
    call(&mut session, folder["call"].clone());
    let inside = part(&mut session, "panel");
    assert_eq!((&inside["title"], row_labels(&inside)), (&json!("Trips"), vec!["Alpha".to_owned()]));
    act(&mut session, "moveBookmark", json!({ "id": folder["key"].as_str().unwrap().parse::<i64>().unwrap(), "folder": folder["call"]["folder"] }));
    call(&mut session, inside["up"].clone());
    assert!(row_labels(&part(&mut session, "panel")).contains(&"Trips".to_owned()), "a folder never moves into itself");
}

#[test]
fn a_bookmark_opened_with_a_held_key_gets_a_tab_and_keeps_the_list() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "bookmark" }));
    load(&mut session, "https://b.test/", "Beta");
    let row = panel(&mut session, "bookmarks")["sections"][0]["rows"][0].clone();
    let mut stays = row["call"].clone();
    stays["stays"] = json!(true);
    let effects = call(&mut session, stays)["effects"].to_string();
    assert_eq!(session.shell.model.tabs.len(), 2);
    assert!(!effects.contains("\"show\""), "{effects}");
    assert_ne!(part(&mut session, "panel"), Value::Null);
}

#[test]
fn clearing_history_and_the_reading_list_ask_first() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "later" }));
    let list = panel(&mut session, "readingList");
    let remove = list["sections"][0]["rows"][0]["acts"][0]["call"].clone();
    assert_eq!(call(&mut session, remove.clone())["result"]["confirm"]["title"], "Remove \u{201C}Alpha\u{201D} from the Reading List?");
    let mut sure = remove;
    sure["confirmed"] = json!(true);
    call(&mut session, sure);
    assert_eq!(part(&mut session, "panel")["sections"], json!([]));
    let shown = panel(&mut session, "history");
    assert_eq!(row_labels(&shown), ["Alpha"]);
    assert_eq!(act(&mut session, "clearHistory", json!({ "range": 2 }))["result"]["confirm"]["title"], "Clear history?");
    assert_eq!(row_labels(&part(&mut session, "panel")), ["Alpha"]);
    call(&mut session, shown["acts"][0]["menu"]["acts"][2]["call"].clone());
    assert_eq!(part(&mut session, "panel")["empty"], "No history yet");
}

#[test]
fn the_reader_opens_with_its_article_and_reads_it_aloud() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let asked = call(&mut session, json!({ "do": "reader" }));
    let seq = asked["effects"][0]["args"]["seq"].clone();
    let article = json!({ "t": "Alpha", "b": "A. Writer", "p": [["h", "One"], ["p", "Two"]] }).to_string();
    let read = event(&mut session, "article", json!({ "seq": seq, "url": "https://a.test/", "text": article }));
    assert_eq!(read["effects"], json!([{ "do": "show", "screen": "reader" }]), "{read}");
    golden("reader", &panel(&mut session, "reader"));
    let spoken = act(&mut session, "speak", json!({}));
    assert_eq!(spoken["effects"][0], json!({ "do": "speech", "act": "speak", "text": "Alpha\n\nOne\n\nTwo" }));
    assert_eq!(spoken["parts"]["panel"]["speech"][0]["label"], "Pause");
    let failed = call(&mut session, json!({ "do": "speech", "state": "failed" }));
    assert_eq!(failed["parts"]["panel"]["speech"][0]["label"], "Read Aloud");
    act(&mut session, "speak", json!({}));
    let closed = call(&mut session, json!({ "do": "panel", "id": null }));
    assert_eq!(closed["effects"], json!([{ "do": "speech", "act": "stop" }]));
    assert!(session.shell.reader.is_none());
}

#[test]
fn a_private_download_is_never_handed_to_another_app() {
    let (_dir, mut session) = open();
    let profile = session.shell.profile_id().unwrap();
    session.shell.core.disk.add_download(profile, "a.pdf", "/tmp/a.pdf", "finished", 1).unwrap();
    let share = panel(&mut session, "downloads")["sections"][0]["rows"][0]["acts"][0]["call"].clone();
    assert_eq!(call(&mut session, share)["effects"], json!([{ "do": "shareFile", "path": "/tmp/a.pdf" }]));
    call(&mut session, json!({ "do": "private", "on": true }));
    let (_, private) = session.shell.model.profile().unwrap();
    session.shell.core.store(true).add_download(private, "b.pdf", "/tmp/b.pdf", "finished", 1).unwrap();
    let rows = part(&mut session, "panel")["sections"][0]["rows"].clone();
    assert_eq!((&rows[0]["label"], &rows[0]["acts"]), (&json!("b.pdf"), &json!([])));
    assert_eq!(act(&mut session, "shareDownload", json!({ "id": rows[0]["key"].as_str().unwrap().parse::<i64>().unwrap() }))["effects"], json!([]));
}

#[test]
fn a_new_install_opens_on_its_setup_and_glides_once() {
    let (dir, mut session) = first_launch();
    let shown = session.all();
    assert_eq!(shown["effects"], json!([{ "do": "show", "screen": "setup" }]));
    let part = &shown["parts"]["setup"];
    assert_eq!((&part["scene"]["id"], &part["scene"]["primary"]["label"], &part["scene"]["dots"]), (&json!("hello"), &json!("Get Started"), &json!(null)));
    assert_eq!((&part["intro"]["name"], &part["intro"]["tagline"]), (&json!("Tarn"), &json!("The calm, private browser.")));
    front(&mut session, "setup");
    let glide = session.frame((390., 844.), 4., &Input::default(), false);
    assert!(glide.contains(&mobile_core::frame::TEXT));
    let landed = setup(&mut session, "introAt", json!({ "width": 390, "height": 844 }))["result"].clone();
    assert!(landed["button"].as_f64() > landed["tagline"]["top"].as_f64(), "the way on lies under the tagline");
    assert_eq!((&landed["icon"]["opacity"], &landed["name"]["opacity"], &landed["veil"]), (&json!(1.0), &json!(1.0), &json!(0.0)));
    assert_eq!(setup(&mut session, "introAt", json!({ "width": 390, "height": 844, "seconds": 0 }))["result"]["veil"], 1.0);
    let ended = call(&mut session, json!({ "do": "back" }));
    assert_eq!((&ended["result"], &ended["parts"]["setup"]["intro"]), (&json!("intro"), &json!(null)));
    assert_ne!(session.frame((390., 844.), 4., &Input::default(), false), glide);
    drop(session);
    let mut again = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
    let shown = again.all();
    assert_eq!(
        (&shown["effects"][0]["screen"], &shown["parts"]["setup"]["intro"]),
        (&json!("setup"), &json!(null)),
        "setup is still pending, its intro is not"
    );
}

#[test]
fn the_setup_tour_writes_what_was_picked_and_asks_before_lockdown() {
    let (_dir, mut session) = first_launch();
    session.all();
    front(&mut session, "setup");
    setup(&mut session, "introDone", json!({}));
    let bring = setup(&mut session, "next", json!({}))["parts"]["setup"]["scene"].clone();
    assert_eq!((&bring["id"], &bring["secondary"]["label"]), (&json!("bring"), &json!("Start fresh instead")));
    let chrome = bring["sources"].as_array().unwrap().iter().find(|s| s["label"] == "Chrome").unwrap().clone();
    assert_eq!((&chrome["logo"]["brand"], &chrome["logo"]["letter"]), (&json!("googlechrome"), &json!("C")));
    let picked = call(&mut session, chrome["call"].clone());
    assert!(picked["parts"]["setup"]["scene"]["sources"].as_array().unwrap().iter().any(|s| s["label"] == "Chrome" && s["chosen"] == true));
    let look = setup(&mut session, "next", json!({}))["parts"]["setup"].clone();
    assert!(look["scene"]["tabs"].is_null(), "a phone has one place for its tabs");
    golden("setup-look", &look);
    let day = call(&mut session, look["scene"]["looks"][1]["call"].clone());
    assert_eq!((&day["parts"]["theme"]["light"], &day["parts"]["setup"]["scene"]["looks"][1]["chosen"]), (&json!(true), &json!(true)));
    let lake = setup(&mut session, "preview", json!({ "ix": 0, "width": 280, "height": 176, "columns": 70 }))["result"].clone();
    assert!(lake.as_array().unwrap().len() > 20 && lake[0]["text"].is_string());
    let shield = setup(&mut session, "next", json!({}))["parts"]["setup"]["scene"].clone();
    assert_eq!((&shield["sample"]["stopped"], &shield["levels"][0]["chosen"]), (&json!(47), &json!(true)));
    let strict = call(&mut session, shield["levels"][1]["call"].clone());
    assert_eq!((&strict["parts"]["settings"]["level"], &strict["parts"]["setup"]["scene"]["sample"]["stopped"]), (&json!("strict"), &json!(61)));
    let mut lockdown = shield["levels"][2]["call"].clone();
    let asked = call(&mut session, lockdown.clone());
    assert_eq!((&asked["result"]["confirm"]["act"], &asked["parts"]), (&json!("Use Lockdown"), &json!({})));
    assert_eq!(part(&mut session, "settings")["level"], "strict");
    lockdown["confirmed"] = json!(true);
    assert_eq!(call(&mut session, lockdown)["parts"]["settings"]["level"], "lockdown");
    let card = setup(&mut session, "next", json!({}))["parts"]["setup"]["scene"].clone();
    assert_eq!((&card["id"], &card["primary"]["label"], &card["note"]), (&json!("card"), &json!("Start Browsing"), &json!("Tap the card to turn it over.")));
    assert!(card["card"]["front"]["labels"].as_array().is_some_and(|l| !l.is_empty()) && card["card"]["back"]["labels"].is_array());
    let done = setup(&mut session, "next", json!({}));
    assert_eq!(done["effects"], json!([{ "do": "show", "screen": "page" }]));
    front(&mut session, "page");
    assert!(session.all()["parts"].get("setup").is_none());
}

#[test]
fn every_detail_of_the_setup_step_by_step() {
    let (_dir, mut session) = first_launch();
    session.all();
    front(&mut session, "setup");
    setup(&mut session, "introDone", json!({}));
    let step = |answer: Value| answer["parts"]["setup"]["step"].clone();
    let mut shown = step(setup(&mut session, "detail", json!({})));
    let mut steps = Vec::new();
    while !shown["skip"].is_null() {
        let id = shown["id"].as_str().unwrap().to_owned();
        match id.as_str() {
            "colour" => {
                let swatch = shown["colour"]["swatches"][3]["call"].clone();
                shown = step(call(&mut session, swatch));
                let mut hue = shown["colour"]["sliders"][0]["call"].clone();
                hue["value"] = json!(0.5);
                call(&mut session, hue);
                shown = step(call(&mut session, shown["colour"]["change"]["call"].clone()));
                assert_eq!((&shown["colour"]["title"], &shown["preview"]), (&json!("Colour 2 of 2"), &json!("Your Colours")));
            }
            "search" | "newtab" => {
                call(&mut session, shown["groups"][0]["rows"][1]["call"].clone());
                shown = part(&mut session, "setup")["step"].clone();
                assert_eq!(shown["groups"][0]["rows"][1]["chosen"], true);
            }
            "privacy" => {
                let row = shown["groups"][0]["rows"][0].clone();
                shown = step(call(&mut session, row["call"].clone()));
                assert_ne!(shown["groups"][0]["rows"][0]["chosen"], row["chosen"]);
            }
            "apps" => {
                assert_eq!(shown["primary"]["label"], "Continue");
                assert_eq!(shown["stage"]["pins"].as_array().map(Vec::len), Some(3), "a few apps stand in until some are picked");
                shown = step(call(&mut session, shown["groups"][0]["rows"][5]["call"].clone()));
                assert_eq!(shown["primary"]["label"], "Pin 1 Tab");
                assert_eq!(shown["stage"]["pins"].as_array().map(Vec::len), Some(1));
            }
            _ => {}
        }
        golden(&format!("setup-{id}"), &shown);
        steps.push(id);
        shown = step(setup(&mut session, "next", json!({})));
    }
    assert_eq!(steps, ["newtab", "colour", "design", "search", "privacy", "apps"]);
    assert_eq!((&shown["id"], &shown["primary"]["label"]), (&json!("ready"), &json!("Start Browsing")));
    assert!(shown["groups"][0]["rows"].as_array().unwrap().iter().any(|r| r["label"] == "Apps" && r["note"] == "GitHub"));
    let tabs = part(&mut session, "tabs");
    assert_eq!((&tabs["tiles"][0]["title"], &tabs["tiles"][0]["kind"], &tabs["tiles"][0]["asleep"]), (&json!("GitHub"), &json!("tile"), &json!(true)));
    assert_eq!(setup(&mut session, "next", json!({}))["effects"], json!([{ "do": "show", "screen": "page" }]));
}

#[test]
fn a_window_with_room_for_a_sidebar_chooses_its_tabs_and_frame_in_setup() {
    let (_dir, mut session) = first_launch();
    call(&mut session, json!({ "do": "size", "width": 1280, "height": 800 }));
    front(&mut session, "setup");
    setup(&mut session, "introDone", json!({}));
    let look = setup(&mut session, "scene", json!({ "ix": 2 }))["parts"]["setup"]["scene"].clone();
    assert_eq!((&look["tabs"][0]["chosen"], &look["tabs"][1]["label"]), (&json!(true), &json!("Tabs on top")));
    let top = call(&mut session, look["tabs"][1]["call"].clone());
    assert_eq!((&top["parts"]["setup"]["scene"]["tabs"][1]["chosen"], &top["parts"]["tablet"]["tabs"]), (&json!(true), &json!("top")));
    let mut shown = setup(&mut session, "detail", json!({}))["parts"]["setup"]["step"].clone();
    while shown["id"] != "frame" {
        assert_eq!(shown["thickness"], json!(null));
        shown = setup(&mut session, "next", json!({}))["parts"]["setup"]["step"].clone();
    }
    assert_eq!((&shown["stage"]["top"], &shown["next"]["title"]), (&json!(true), &json!("Search with")));
    let framed = call(&mut session, shown["groups"][0]["rows"][1]["call"].clone())["parts"]["setup"]["step"].clone();
    let colors = part(&mut session, "theme")["colors"].clone();
    assert_eq!(framed["thickness"]["colors"], json!([colors["control"], colors["accent"]]));
    let mut thick = framed["thickness"]["call"].clone();
    thick["value"] = json!(1.0);
    let thick = call(&mut session, thick)["parts"]["setup"]["step"].clone();
    assert_eq!((&thick["thickness"]["label"], &thick["stage"]["margin"]), (&json!("Thickness · 12 pt"), &json!(12)));
}

#[test]
fn a_setup_left_open_returns_with_the_start_page_and_never_shows_in_private() {
    let (_dir, mut session) = first_launch();
    session.all();
    front(&mut session, "setup");
    setup(&mut session, "introDone", json!({}));
    let away = call(&mut session, json!({ "do": "private", "on": true }));
    assert!(away["effects"].as_array().is_some_and(|e| !e.is_empty() && e.iter().all(|e| *e == json!({ "do": "show", "screen": "page" }))), "{away}");
    front(&mut session, "page");
    assert_eq!(setup(&mut session, "next", json!({}))["parts"], json!({}), "nothing is written from another space");
    assert!(session.all()["parts"].get("setup").is_none());
    let back = call(&mut session, json!({ "do": "private", "on": false }));
    assert_eq!(back["effects"].as_array().and_then(|e| e.last()), Some(&json!({ "do": "show", "screen": "setup" })));
    front(&mut session, "setup");
    load(&mut session, "https://a.test/", "Alpha");
    assert_eq!(front(&mut session, "page")["effects"], json!([]), "a page is in front");
    front(&mut session, "setup");
    let closed = call(&mut session, json!({ "do": "back" }));
    assert_eq!((&closed["result"], &closed["effects"]), (&json!("setup"), &json!([{ "do": "show", "screen": "page" }])));
    front(&mut session, "page");
    assert_eq!(call(&mut session, json!({ "do": "newTab" }))["effects"].as_array().unwrap().iter().filter(|e| e["screen"] == "setup").count(), 0);
    let again = setup(&mut session, "open", json!({}));
    assert_eq!(again["effects"], json!([{ "do": "show", "screen": "setup" }]));
    assert_eq!(again["parts"]["setup"]["intro"], json!(null));
    setup(&mut session, "close", json!({}));
    let shown = front(&mut session, "setup");
    assert_eq!((&shown["effects"], shown["parts"]["setup"]["scene"].is_object()), (&json!([]), true), "a settings row only names the screen");
    assert_eq!(front(&mut session, "page")["effects"], json!([]), "it does not come back by itself");
    setup(&mut session, "close", json!({}));
    call(&mut session, json!({ "do": "private", "on": true }));
    assert_eq!(front(&mut session, "setup")["effects"], json!([{ "do": "show", "screen": "page" }]), "there is none in private");
    call(&mut session, json!({ "do": "private", "on": false }));
    front(&mut session, "page");
    setup(&mut session, "open", json!({}));
    front(&mut session, "setup");
    for (way, there) in [("private", json!({ "do": "private", "on": true })), ("burner", json!({ "do": "burner" }))] {
        call(&mut session, there);
        front(&mut session, "page");
        let asked = front(&mut session, "setup");
        let shown = asked["effects"].as_array().unwrap();
        assert!(!shown.is_empty() && shown.iter().all(|e| *e == json!({ "do": "show", "screen": "page" })), "{way}: one waits in the other space, {asked}");
        assert!(session.all()["parts"].get("setup").is_none(), "{way}");
        front(&mut session, "page");
        let back = if way == "burner" { json!({ "do": "close", "tab": tab(&session) }) } else { json!({ "do": "private", "on": false }) };
        call(&mut session, back);
        assert_eq!(front(&mut session, "setup")["effects"], json!([]), "{way}");
        assert!(session.all()["parts"]["setup"]["scene"].is_object(), "{way}: it still waits there");
    }
}

#[test]
fn the_page_panel_pins_a_tab_and_makes_it_a_favourite() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let id = tab(&session);
    let favourite = panel(&mut session, "menu")["favorite"].clone();
    assert_eq!((&favourite["on"], &favourite["enabled"]), (&json!(false), &json!(true)));
    call(&mut session, favourite["call"].clone());
    let kept = panel(&mut session, "menu");
    assert_eq!((&kept["favorite"]["on"], &kept["favorite"]["call"]["kind"]), (&json!(true), &json!("tab")));
    let menu = call(&mut session, json!({ "do": "tabMenu", "tab": id }))["result"].clone();
    assert!(menu.as_array().unwrap().iter().any(|row| row["label"] == "Remove from Favorites"));
    call(&mut session, json!({ "do": "burner" }));
    let burner = panel(&mut session, "menu");
    assert_eq!([&burner["pin"]["enabled"], &burner["favorite"]["enabled"]], [&json!(false); 2]);
}

#[test]
fn the_start_page_lists_an_address_once() {
    let (_dir, mut session) = open();
    for (url, kind) in [("https://a.test/", "tile"), ("https://b.test/", "tile"), ("https://b.test/", "pinned"), ("https://c.test/", "pinned")] {
        call(&mut session, json!({ "do": "newTab" }));
        load(&mut session, url, url);
        let id = tab(&session);
        call(&mut session, json!({ "do": "drop", "tab": id, "kind": kind }));
    }
    call(&mut session, json!({ "do": "saveLink", "link": null, "name": "Alpha", "url": "a.test" }));
    let tiles = call(&mut session, json!({ "do": "field" }))["parts"]["suggestions"]["tiles"].clone();
    let hosts = tiles.as_array().unwrap().iter().map(|t| t["host"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(hosts, ["a.test", "b.test", "c.test"]);
}

#[test]
fn a_tile_in_the_address_field_opens_and_closes_the_field() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "saveLink", "link": null, "name": "Beta", "url": "b.test" }));
    let first = tab(&session);
    for (new, count) in [(true, 2), (false, 2)] {
        let field = call(&mut session, json!({ "do": "field", "new": new }));
        call(&mut session, field["parts"]["suggestions"]["tiles"][0]["call"].clone());
        assert_eq!((&part(&mut session, "suggestions")["open"], &part(&mut session, "tabs")["count"]), (&json!(false), &json!(count)));
        assert_ne!(json!(tab(&session)), json!(first), "the page before stays in its tab");
    }
    call(&mut session, json!({ "do": "field", "new": true }));
    call(&mut session, json!({ "do": "activate", "tab": first }));
    assert_eq!((&part(&mut session, "suggestions")["open"], json!(tab(&session))), (&json!(false), json!(first)));
}

#[test]
fn a_page_is_pictured_from_the_screen_only_while_nothing_covers_it() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let id = tab(&session);
    let still = |s: &mut Session<Memory>| call(s, json!({ "do": "still", "tab": id, "width": 390, "height": 700 }))["effects"][0]["args"]["uncovered"].clone();
    assert_eq!(still(&mut session), true);
    front(&mut session, "tabs");
    assert_eq!(still(&mut session), false);
    front(&mut session, "page");
    call(&mut session, json!({ "do": "field" }));
    assert_eq!(still(&mut session), false);
    call(&mut session, json!({ "do": "back" }));
    assert_eq!(still(&mut session), true);
    event(&mut session, "prompt", json!({ "id": 7, "kind": "location", "origin": "https://a.test" }));
    assert_eq!(still(&mut session), false, "a question lies over the page");
}

#[test]
fn picking_an_element_says_what_to_do_and_stops_by_button_and_back() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    assert_eq!(part(&mut session, "page")["picking"], Value::Null);
    for stop in [Value::Null, json!({ "do": "back" })] {
        panel(&mut session, "menu");
        act(&mut session, "zap", json!({}));
        front(&mut session, "page");
        let picking = part(&mut session, "page")["picking"].clone();
        assert_eq!(picking["label"], "Tap an element to hide it on this site.");
        let answer = call(&mut session, if stop.is_null() { picking["stop"]["call"].clone() } else { stop });
        assert_eq!(answer["effects"][0]["name"], "pickCancel");
        assert_eq!(answer["parts"]["page"]["picking"], Value::Null);
    }
}

#[test]
fn a_held_links_menu_is_drawn_by_the_shell_and_run_by_its_view() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let view = tab(&session);
    let items = json!([
        { "at": 1, "label": "Open Link in New Tab", "enabled": true },
        { "label": "Notes", "items": [{ "at": 3, "label": "Keep\u{202e} it", "enabled": true, "on": true }, { "label": "Deeper", "items": [] }] },
        { "label": "No number" },
    ]);
    let menu = json!({ "id": 7, "x": 12.5, "y": 40, "link": "https://b.test/", "items": items });
    let shown = event(&mut session, "heldMenu", menu.clone());
    assert_eq!(shown["effects"][0]["do"], "haptic");
    let held = shown["parts"]["page"]["held"].clone();
    golden("menu-held", &held);
    let mut other = held["acts"][0]["call"].clone();
    other["id"] = json!(6);
    assert_eq!(call(&mut session, other)["effects"], json!([]), "an entry of an earlier menu");
    let picked = call(&mut session, held["acts"][1]["acts"][0]["call"].clone());
    assert_eq!(picked["effects"], json!([{ "do": "command", "view": view, "name": "heldPick", "args": { "id": 7, "at": 3 } }]));
    assert!(picked["parts"]["page"]["held"].is_null());
    let gone = |session: &mut Session<Memory>, how: Value| {
        event(session, "heldMenu", menu.clone());
        assert!(part(session, "page")["held"].is_object());
        call(session, how);
        assert!(part(session, "page")["held"].is_null());
    };
    gone(&mut session, held["close"].clone());
    gone(&mut session, json!({ "do": "back" }));
    let mut posing = menu.clone();
    posing["link"] = json!("https://bank.test@evil.test/login");
    let shown = event(&mut session, "heldMenu", posing)["parts"]["page"]["held"].clone();
    assert_eq!((&shown["link"], &shown["host"]), (&json!("https://evil.test/login"), &json!("https://evil.test")), "where it really leads");
    call(&mut session, shown["close"].clone());
    assert_eq!(part(&mut session, "page")["url"], "https://a.test/", "Back closed only the menu");
    gone(&mut session, json!({ "do": "event", "view": view, "name": "committed", "data": { "url": "https://a.test/2", "title": "Two" } }));
    gone(&mut session, json!({ "do": "open", "text": "https://c.test/", "new": true }));
}

/// Answers from this process with one text, whatever is asked.
#[derive(Debug)]
struct Fake(&'static str);

impl ai::Transport for Fake {
    fn post<'a>(
        &self,
        _: &str,
        _: &[(&str, &str)],
        _: &[u8],
        _: u64,
        _: &'a std::sync::atomic::AtomicBool,
    ) -> Result<ai::transport::Response<'a>, ai::AiError> {
        let delta = json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": self.0 } });
        let reply = format!("data: {delta}\n\ndata: {{\"type\":\"message_stop\"}}\n\n");
        Ok(ai::transport::Response { status: 200, body: Box::new(std::io::BufReader::new(std::io::Cursor::new(reply.into_bytes()))) })
    }
}

#[test]
fn the_assistant_parts() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    call(&mut session, json!({ "do": "setting", "act": "ai", "on": true }));
    let keys: &'static mobile_core::device::Kept = Box::leak(Box::default());
    keys.0.lock().unwrap().insert("anthropic-api-token".into(), "test".into());
    let answer = "# Tides\n\nThe *moon* pulls, see [the guide](https://sea.test/guide).\n\n1. High\n2. Low\n\n> twice a day\n\n```\nh = 2\n```";
    mobile_core::device::PROVIDER.set(Some((Arc::new(Fake(answer)), keys)));
    let act = |session: &mut Session<Memory>, act: &str, more: Value| {
        let mut asked = json!({ "do": "assistant", "act": act });
        asked.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call(session, asked)
    };
    act(&mut session, "open", json!({}));
    golden("assistant", &part(&mut session, "assistant"));
    act(&mut session, "text", json!({ "text": "Why tides?" }));
    act(&mut session, "send", json!({}));
    let since = std::time::Instant::now();
    while part(&mut session, "assistant")["send"]["label"] == "Stop" {
        assert!(since.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(5));
        call(&mut session, json!({ "do": "wake" }));
    }
    act(&mut session, "pane", json!({ "id": "chats" }));
    act(&mut session, "text", json!({ "text": "/sum" }));
    let all = session.all()["parts"].clone();
    golden("assistant-chat", &json!({ "assistant": all["assistant"], "chat": all["chat"], "answer": all["answer"] }));
}

#[test]
fn elements_stay_hidden_when_the_web_view_could_not_clear_the_site() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().zap_element(profile, "a.test", "#ad").unwrap();
    let mut clear = part(&mut session, "page")["site"]["clear"]["call"].clone();
    clear["confirmed"] = json!(true);
    call(&mut session, clear);
    event(&mut session, "siteCleared", json!({ "host": "a.test", "cleared": false }));
    assert_eq!(session.shell.site_zaps(), 1, "nothing was cleared");
    event(&mut session, "siteCleared", json!({ "host": "a.test", "cleared": true }));
    assert_eq!(session.shell.site_zaps(), 0);
}

#[test]
fn a_tab_says_what_its_row_shows_and_does_what_a_drag_does() {
    let (_dir, mut session) = open();
    for (url, title) in [("https://a.test/", "Alpha"), ("https://b.test/", "Beta"), ("https://c.test/", "Gamma")] {
        call(&mut session, json!({ "do": "newTab" }));
        load(&mut session, url, title);
    }
    let find = |session: &mut Session<Memory>, list: &str, title: &str| {
        let rows = part(session, "tabs")[list].as_array().unwrap().clone();
        rows.into_iter().find(|t| t["title"] == title).unwrap()
    };
    let acts = |session: &mut Session<Memory>, row: &Value| call(session, json!({ "do": "tabActs", "tab": row["id"] }))["result"].as_array().unwrap().clone();
    let labels = |session: &mut Session<Memory>, row: &Value| acts(session, row).iter().map(|a| a["label"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let act = |session: &mut Session<Memory>, row: &Value, label: &str| {
        let act = acts(session, row).into_iter().find(|a| a["label"] == label).unwrap();
        call(session, act["call"].clone())
    };
    let beta = find(&mut session, "tabs", "Beta");
    assert_eq!((&beta["spoken"], &beta["closes"]), (&json!("Beta, b.test."), &json!("Close Beta")));
    assert_eq!(labels(&mut session, &beta), ["Close Tab", "Add to Favorites", "Pin Tab", "Move Back", "Move Forward"]);
    let place = |session: &mut Session<Memory>| part(session, "tabs")["tabs"].as_array().unwrap().iter().position(|t| t["title"] == "Beta").unwrap();
    let was = place(&mut session);
    act(&mut session, &beta, "Move Back");
    assert_eq!(place(&mut session), was - 1);
    let beta = find(&mut session, "tabs", "Beta");
    act(&mut session, &beta, "Move Forward");
    assert_eq!(place(&mut session), was);

    act(&mut session, &beta, "Pin Tab");
    let beta = find(&mut session, "tabs", "Beta");
    assert_eq!(beta["spoken"], "Beta, b.test. Pinned.");
    assert_eq!(labels(&mut session, &beta), ["Close Tab", "Add to Favorites", "Unpin Tab"], "the only pinned tab has no place to move to");
    act(&mut session, &beta, "Add to Favorites");
    let gamma = find(&mut session, "tabs", "Gamma");
    act(&mut session, &gamma, "Add to Favorites");
    let beta = find(&mut session, "tiles", "Beta");
    assert_eq!(beta["spoken"], "Beta, b.test. Favorite.");
    assert_eq!(labels(&mut session, &beta), ["Close Tab", "Remove from Favorites", "Pin Tab", "Move Forward"]);
    act(&mut session, &beta, "Move Forward");
    let tiles = part(&mut session, "tabs")["tiles"].as_array().unwrap().iter().map(|t| t["title"].clone()).collect::<Vec<_>>();
    assert_eq!(tiles, ["Gamma", "Beta"]);
}

#[test]
fn a_tab_says_that_it_plays_until_it_is_muted() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let spoken = |session: &mut Session<Memory>| part(session, "tabs")["tabs"][0]["spoken"].clone();
    let key = session.shell.model.active.unwrap();
    let media = |playing| Some(MediaState { playing, title: String::new(), duration: None, position: None, audible: true, pip: false, back: playing });
    session.shell.player.answer(key, media(true));
    assert_eq!(spoken(&mut session), "Alpha, a.test. Playing.");
    session.shell.toggle_site_muted(key);
    assert_eq!(spoken(&mut session), "Alpha, a.test. Muted.");
    session.shell.toggle_site_muted(key);
    session.shell.player.answer(key, media(false));
    assert_eq!(spoken(&mut session), "Alpha, a.test.");
}

#[test]
fn a_changed_tab_says_so_only_while_changed_tabs_are_marked() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let away = tab(&session);
    call(&mut session, json!({ "do": "newTab" }));
    call(&mut session, json!({ "do": "event", "view": away, "name": "title", "data": { "title": "Alpha (1)" } }));
    let row = |session: &mut Session<Memory>| part(session, "tabs")["tabs"].as_array().unwrap().iter().find(|t| t["id"] == away).unwrap().clone();
    let shown = row(&mut session);
    assert_eq!((&shown["unread"], &shown["spoken"]), (&json!(true), &json!("Alpha (1), a.test. Changed since you last saw it.")));
    session.shell.set_switch(browser_core::prefs::UNREAD_DOTS, false);
    let shown = row(&mut session);
    assert_eq!((&shown["unread"], &shown["spoken"]), (&json!(false), &json!("Alpha (1), a.test.")));
}

#[test]
fn a_tab_names_its_group_and_a_group_its_tabs() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    let key = session.shell.model.active;
    let group = browser_core::sidebar::new_group(&mut session.shell.model, &session.shell.core, key).unwrap();
    let tabs = part(&mut session, "tabs");
    let name = tabs["groups"][0]["name"].as_str().unwrap().to_owned();
    assert_eq!(tabs["tabs"][0]["spoken"], format!("Alpha, a.test. In the group {name}."));
    assert_eq!(tabs["groups"][0]["spoken"], format!("Group {name}, 1 tab."));
    call(&mut session, json!({ "do": "group", "id": group, "collapsed": true }));
    assert_eq!(part(&mut session, "tabs")["groups"][0]["spoken"], format!("Group {name}, 1 tab, collapsed."));
}

#[test]
fn a_question_is_read_in_full_and_a_waiting_answer_says_so() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    event(&mut session, "prompt", json!({ "id": 1, "kind": "confirm", "origin": "https://a.test", "message": "Leave now?" }));
    let prompts = part(&mut session, "prompts");
    let (card, spoken) = (&prompts["card"], prompts["card"]["spoken"].as_str().unwrap_or_default());
    for part in [&card["title"], &card["site"], &card["lines"][0]["text"]] {
        assert!(spoken.contains(part.as_str().unwrap()), "{prompts}");
    }
    assert!(prompts["waiting"].as_str().is_some_and(|text| !text.is_empty()));
}

#[test]
fn a_screen_reader_hears_the_results_and_a_closed_tab_once() {
    let (_dir, mut session) = open();
    for (url, title) in [("https://a.test/", "Alpha"), ("https://b.test/", "Beta")] {
        call(&mut session, json!({ "do": "newTab" }));
        load(&mut session, url, title);
    }
    let said = |answer: &Value| answer["effects"].as_array().unwrap().iter().filter(|e| e["do"] == "say").map(|e| e["text"].clone()).collect::<Vec<_>>();
    panel(&mut session, "tabs");
    assert!(said(&call(&mut session, json!({ "do": "panelText", "text": "alpha" }))).is_empty(), "no screen reader is on");
    call(&mut session, json!({ "do": "appearance", "light": false, "reads": true }));
    let mut typed = |text: &str| said(&call(&mut session, json!({ "do": "panelText", "text": text })));
    assert_eq!(typed("test"), ["2 results"]);
    assert!(typed("tes").is_empty(), "the same again is not news");
    assert_eq!([typed("beta"), typed("nowhere")], [["1 result"], ["No tabs match"]]);
    let id = tab(&session);
    let close = |session: &mut Session<Memory>, id: &str| said(&call(session, json!({ "do": "close", "tab": id })));
    assert!(close(&mut session, &id).is_empty(), "the notice that appears says it");
    assert_eq!(part(&mut session, "prompts")["notice"]["text"], "Tab closed");
    let id = tab(&session);
    assert_eq!(close(&mut session, &id), ["Tab closed"], "the notice was there already and is not read again");
    let keys: Vec<_> = (0..2).map(|_| session.shell.new_tab(None).unwrap()).collect();
    session.shell.close_many(&keys);
    assert!(said(&call(&mut session, json!({ "do": "tick", "on": true }))).is_empty(), "another text is a new notice");
    let group = session.shell.new_tab(None).unwrap();
    let group = browser_core::sidebar::new_group(&mut session.shell.model, &session.shell.core, Some(group)).unwrap();
    assert!(said(&call(&mut session, json!({ "do": "closeGroup", "id": group }))).is_empty(), "nor is a closed group said twice");
    assert_eq!(part(&mut session, "prompts")["notice"]["text"], "Group closed");
    call(&mut session, json!({ "do": "notice", "act": "dismiss" }));
    call(&mut session, json!({ "do": "burner" }));
    let id = tab(&session);
    assert_eq!(close(&mut session, &id), ["Tab closed"], "a burner leaves no notice");
    assert_eq!(part(&mut session, "prompts")["notice"], Value::Null);

    load(&mut session, "https://c.test/", "Gamma");
    panel(&mut session, "find");
    call(&mut session, json!({ "do": "panelText", "text": "lake" }));
    let found = |session: &mut Session<Memory>, matched: u64| event(session, "found", json!({ "matched": matched, "current": 1 }));
    assert_eq!(said(&found(&mut session, 4)), ["1 of 4"]);
    assert_eq!(said(&found(&mut session, 0)), ["No results"]);
}

#[test]
fn the_address_says_private_and_lockdown() {
    let (_dir, mut session) = open();
    load(&mut session, "https://a.test/", "Alpha");
    assert_eq!(part(&mut session, "bar")["label"], "Address: a.test");
    call(&mut session, json!({ "do": "private", "on": true }));
    load(&mut session, "https://b.test/", "Beta");
    let about = part(&mut session, "page")["site"]["about"].clone();
    call(&mut session, json!({ "do": "siteLevel", "about": about, "level": "lockdown" }));
    assert_eq!(part(&mut session, "bar")["label"], "Address: b.test, Private, Lockdown");
}

#[test]
fn only_a_burner_that_closes_ends_its_downloads() {
    let (_dir, mut session) = open();
    call(&mut session, json!({ "do": "private", "on": true }));
    event(&mut session, "download", json!({ "id": "1", "state": "started", "name": "kept.zip" }));
    session.shell.clear_data();
    call(&mut session, json!({ "do": "burner" }));
    event(&mut session, "download", json!({ "id": "2", "state": "started", "name": "burnt.zip" }));
    session.shell.clear_data();
    let named = |session: &Session<Memory>| session.shell.transfers.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    call(&mut session, json!({ "do": "front", "screen": "page", "page": true }));
    assert_eq!(named(&session), ["kept.zip", "burnt.zip"], "Clear Browsing Data stops neither");
    session.shell.burn();
    call(&mut session, json!({ "do": "front", "screen": "page", "page": true }));
    assert_eq!(named(&session), ["kept.zip"]);
    assert_eq!(ENDED_DOWNLOADS.take(), ["2"]);
}

#[test]
fn closing_the_private_space_asks_first_while_a_download_of_it_runs() {
    let (_dir, mut session) = open();
    let asked = |answer: &Value| answer["effects"].as_array().unwrap().iter().find(|e| e["do"] == "ask").cloned();
    call(&mut session, json!({ "do": "private", "on": true }));
    event(&mut session, "download", json!({ "id": "1", "state": "started", "name": "secret.zip" }));
    for close in [json!({ "do": "private", "on": false }), json!({ "do": "key", "keys": "ctrl+shift+n" })] {
        let ask = asked(&call(&mut session, close)).unwrap();
        assert_eq!(ask["question"]["detail"], "A download is still running. Closing the private space stops it.");
        assert_eq!(ask["call"], json!({ "do": "private", "on": false }));
        assert!(session.shell.model.private(), "nothing closes unasked");
    }
    assert_eq!(asked(&call(&mut session, json!({ "do": "private", "on": false, "confirmed": true }))), None);
    assert!(!session.shell.model.private() && session.shell.transfers.is_empty());
    assert_eq!(ENDED_DOWNLOADS.take(), ["1"], "the engine stops it");
    call(&mut session, json!({ "do": "private", "on": true }));
    for state in ["progress", "finished"] {
        event(&mut session, "download", json!({ "id": "1", "state": state, "name": "secret.zip", "path": "/secret.zip" }));
    }
    assert!(session.shell.downloads().is_empty() && session.shell.transfers.is_empty(), "what is told late leaves nothing");
    assert_eq!(asked(&call(&mut session, json!({ "do": "private", "on": false }))), None);
    assert!(!session.shell.model.private());
}
