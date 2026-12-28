// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::calendar::{Access, Event};
use mobile_core::data::Memory;
use mobile_core::device::CALENDAR;
use mobile_core::session::Session;
use serde_json::{Value, json};

const PHONE: (u32, u32) = (411, 891);
const TABLET: (u32, u32) = (1280, 800);

fn call(session: &mut Session<Memory>, call: Value) -> Value {
    session.call(&call.to_string())
}

fn open(size: (u32, u32)) -> (tempfile::TempDir, Session<Memory>) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::open(dir.path(), Arc::new(|| {}));
    call(&mut session, json!({ "do": "setup", "act": "close" }));
    call(&mut session, json!({ "do": "size", "width": size.0, "height": size.1 }));
    (dir, session)
}

fn part(session: &mut Session<Memory>, name: &str) -> Value {
    session.all()["parts"][name].clone()
}

fn event(session: &mut Session<Memory>, tab: &str, name: &str, data: Value) -> Value {
    call(session, json!({ "do": "event", "view": tab, "name": name, "data": data }))
}

fn load(session: &mut Session<Memory>, url: &str, title: &str) -> String {
    call(session, json!({ "do": "open", "text": url, "new": true }));
    let tab = active(session);
    for name in ["committed", "finished"] {
        event(session, &tab, name, json!({ "url": url, "title": title }));
    }
    tab
}

fn active(session: &mut Session<Memory>) -> String {
    part(session, "tabs")["active"].as_str().unwrap().to_owned()
}

fn asked(answer: &Value, name: &str) -> Option<Value> {
    answer["effects"].as_array().unwrap().iter().find(|e| e["name"] == name).map(|e| e["args"].clone())
}

fn swipe(session: &mut Session<Memory>, address: bool, (x, y): (i32, i32)) -> Value {
    call(session, json!({ "do": "swipe", "address": address, "x": x, "y": y, "vx": 0, "vy": 0, "width": PHONE.0 }))
}

#[test]
fn media_in_a_tab_off_screen_shows_its_controls_and_the_way_back() {
    let (_dir, mut session) = open(PHONE);
    let music = load(&mut session, "https://music.test/", "Music");
    assert_eq!(part(&mut session, "media"), json!({ "shown": false }));
    let left = call(&mut session, json!({ "do": "open", "text": "https://b.test/", "new": true }));
    let seq = asked(&left, "readMedia").expect("the tab left is asked for its media")["seq"].clone();
    let state = json!({ "seq": seq, "url": "https://music.test/", "text": r#"{"playing":true,"title":"Song"}"# });
    let playing = event(&mut session, &music, "mediaState", state)["parts"]["media"].clone();
    let labels: Vec<_> = playing["acts"].as_array().unwrap().iter().map(|act| (act["label"].clone(), act["glyph"].clone())).collect();
    assert_eq!((&playing["title"], &playing["label"], &playing["private"]), (&json!("Song"), &json!("Show Song"), &json!(false)));
    assert_eq!((labels.len(), &labels[1]), (3, &(json!("Pause"), json!("pause"))));

    let paused = call(&mut session, playing["acts"][1]["call"].clone());
    assert_eq!(asked(&paused, "media"), Some(json!({ "action": "pause" })));
    assert_eq!(paused["parts"]["media"]["acts"][1]["glyph"], "play", "the button answers at once");
    assert_eq!(asked(&call(&mut session, json!({ "do": "media", "act": "eject" })), "media"), None);

    let back = call(&mut session, playing["call"].clone());
    assert_eq!((active(&mut session), &back["parts"]["media"]), (music, &json!({ "shown": false })));
}

#[test]
fn swiping_beside_the_address_names_the_tab_next_to_it() {
    let (_dir, mut session) = open(PHONE);
    let (a, b) = (load(&mut session, "https://a.test/", "A"), load(&mut session, "https://b.test/", "B"));
    let order = |session: &mut Session<Memory>| part(session, "bar")["beside"].clone();
    let (previous, next) = (order(&mut session)["previous"].clone(), order(&mut session)["next"].clone());
    let (toward, away, to) = if previous == a.as_str() { (200, -200, previous) } else { (-200, 200, next) };
    assert_eq!(to, json!(a));
    assert_eq!(swipe(&mut session, false, (toward / 10, 2))["result"], Value::Null, "too short");
    assert_eq!(swipe(&mut session, false, (away, 2))["result"], Value::Null, "no tab there");
    let answer = swipe(&mut session, false, (toward, 2));
    assert_eq!((&answer["result"], active(&mut session)), (&to, b), "the shell goes there once its page has slid away");
    call(&mut session, json!({ "do": "activate", "tab": to }));
    assert_eq!(active(&mut session), a);
}

#[test]
fn swiping_the_address_goes_back_and_up_opens_the_tabs_and_down_folds_the_bar() {
    let (_dir, mut session) = open(PHONE);
    let tab = load(&mut session, "https://a.test/", "A");
    let sent = |answer: &Value| answer["effects"].as_array().unwrap().iter().filter(|e| e["do"] == "command").map(|e| e["name"].clone()).collect::<Vec<_>>();
    assert!(sent(&swipe(&mut session, true, (60, 0))).is_empty(), "nothing to go back to");
    event(&mut session, &tab, "history", json!({ "canGoBack": true, "canGoForward": false }));
    assert_eq!(sent(&swipe(&mut session, true, (60, 0))), [json!("back")]);
    assert!(sent(&swipe(&mut session, true, (-60, 0))).is_empty(), "nothing to go forward to");

    let up = swipe(&mut session, false, (0, -60));
    assert!(up["effects"].as_array().unwrap().contains(&json!({ "do": "show", "screen": "tabs" })));
    assert_eq!(swipe(&mut session, true, (0, 40))["parts"]["bar"]["folded"], true);
    assert_eq!(swipe(&mut session, false, (300, 0))["result"], Value::Null, "a folded bar has no ends to swipe");
    assert_eq!(swipe(&mut session, true, (0, -60))["parts"]["bar"]["folded"], false);
}

#[test]
fn a_tip_teaches_the_swipes_once_and_goes_when_pressed_or_learned() {
    let (_dir, mut session) = open(PHONE);
    call(&mut session, json!({ "do": "open", "text": "https://a.test/", "new": true }));
    let tab = active(&mut session);
    event(&mut session, &tab, "started", json!({}));
    assert_eq!(part(&mut session, "bar")["tip"], Value::Null, "it waits for the page");
    event(&mut session, &tab, "failed", json!({ "url": "https://a.test/", "message": "offline" }));
    assert_eq!(part(&mut session, "bar")["tip"], Value::Null, "a page that did not load says so in its place");
    load(&mut session, "https://b.test/", "B");
    let tip = part(&mut session, "bar")["tip"].clone();
    assert!(tip["text"].as_str().is_some_and(|text| text.contains("switch tabs")), "{tip}");
    assert_eq!(call(&mut session, tip["call"].clone())["parts"]["bar"]["tip"], Value::Null);
    load(&mut session, "https://c.test/", "C");
    assert_eq!(part(&mut session, "bar")["tip"], Value::Null, "once each, and never two in a row");
}

#[test]
fn no_tip_shows_while_they_are_off_and_the_swipe_it_teaches_ends_it() {
    let (_dir, mut session) = open(PHONE);
    call(&mut session, json!({ "do": "setting", "act": "switch", "key": browser_core::prefs::FEATURE_HINTS.key, "on": false }));
    load(&mut session, "https://a.test/", "A");
    load(&mut session, "https://a.test/", "B");
    assert_eq!(part(&mut session, "bar")["tip"], Value::Null);

    call(&mut session, json!({ "do": "setting", "act": "switch", "key": browser_core::prefs::FEATURE_HINTS.key, "on": true }));
    load(&mut session, "https://c.test/", "C");
    let bar = part(&mut session, "bar");
    assert!(bar["tip"]["text"].as_str().is_some_and(|text| text.contains("switch tabs")), "{bar}");
    let answer = swipe(&mut session, false, (if bar["beside"]["previous"].is_string() { 300 } else { -300 }, 0));
    assert_eq!(answer["parts"]["bar"]["tip"], Value::Null);
}

#[test]
fn a_window_with_a_sidebar_takes_no_swipes_and_shows_no_gesture_tip() {
    let (_dir, mut session) = open(TABLET);
    load(&mut session, "https://a.test/", "A");
    load(&mut session, "https://a.test/", "B");
    let bar = part(&mut session, "bar");
    assert_eq!((&bar["swipes"], &bar["tip"]), (&json!(false), &Value::Null));
    assert_eq!(swipe(&mut session, false, (300, 0))["result"], Value::Null);
}

fn until(session: &mut Session<Memory>, holds: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        call(session, json!({ "do": "wake" }));
        let calendar = part(session, "calendar");
        if holds(&calendar) {
            return calendar;
        }
        assert!(Instant::now() < end, "still {calendar}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_calendar_is_off_until_turned_on_asks_then_and_opens_only_what_it_lists() {
    let now = browser_core::now() / 1000;
    let events = vec![Event { title: "Standup".into(), start: now - 60, end: now + 3600, url: "https://meet.test/a".into(), ..Event::default() }];
    *CALENDAR.lock().unwrap() = (Access::Unasked, Access::Granted, events);
    let hidden = json!({ "shown": false });
    let (_dir, mut session) = open(PHONE);
    assert_eq!(part(&mut session, "calendar"), hidden);
    assert_eq!(CALENDAR.lock().unwrap().0, Access::Unasked, "nothing asks before it is turned on");

    let turn = |on: bool| json!({ "do": "setting", "act": "calendar", "on": on });
    call(&mut session, turn(true));
    let shown = until(&mut session, |calendar| calendar["rows"].as_array().is_some_and(|rows| !rows.is_empty()));
    let row = &shown["rows"][0];
    assert_eq!((&shown["title"], &row["title"], &row["now"], &row["join"]["label"]), (&json!("Today"), &json!("Standup"), &json!(true), &json!("Join")));

    let tabs = part(&mut session, "bar")["tabs"].clone();
    call(&mut session, json!({ "do": "calendar", "act": "join", "url": "https://evil.test/" }));
    assert_eq!(part(&mut session, "bar")["tabs"], tabs, "only a listed link opens");

    call(&mut session, json!({ "do": "private", "on": true }));
    assert_eq!(part(&mut session, "calendar"), hidden, "never in a private space");
    call(&mut session, json!({ "do": "private", "on": false }));

    call(&mut session, turn(false));
    assert_eq!(part(&mut session, "calendar"), hidden);
    call(&mut session, turn(true));
    let join = until(&mut session, |calendar| calendar["rows"].as_array().is_some_and(|rows| !rows.is_empty()))["rows"][0]["join"]["call"].clone();
    call(&mut session, join);
    assert_eq!(part(&mut session, "page")["url"], "https://meet.test/a");
    assert_eq!(part(&mut session, "calendar"), hidden, "a page has no place for it");

    *CALENDAR.lock().unwrap() = (Access::Denied, Access::Denied, Vec::new());
    let (_dir, mut session) = open(TABLET);
    call(&mut session, turn(true));
    let denied = until(&mut session, |calendar| calendar["shown"] == true);
    assert!(denied["note"].as_str().is_some_and(|note| note.contains("Permissions")));
    assert_eq!(denied["ask"], Value::Null);
}

#[test]
fn a_tip_stays_until_pressed_while_a_screen_reader_is_on() {
    for reads in [false, true] {
        let (_dir, mut session) = open(PHONE);
        call(&mut session, json!({ "do": "appearance", "light": false, "reads": reads }));
        call(&mut session, json!({ "do": "open", "text": "https://a.test/", "new": true }));
        let tab = active(&mut session);
        let page = json!({ "url": "https://a.test/", "title": "A" });
        let answers = ["committed", "finished"].map(|name| event(&mut session, &tab, name, page.clone()));
        assert!(part(&mut session, "bar")["tip"]["text"].is_string());
        let ends = answers.iter().flat_map(|a| a["effects"].as_array().unwrap()).any(|e| e["do"] == "later" && e["call"]["do"] == "tip");
        assert_eq!(ends, !reads);
    }
}

#[test]
fn retry_loads_the_address_that_failed_and_keeps_the_page_that_led_to_it() {
    let loads = |session: &mut Session<Memory>, tab: &str| {
        let views = part(session, "views");
        let view = views.as_array().unwrap().iter().find(|v| v["view"] == tab).unwrap();
        let load = view["props"].as_array().unwrap().iter().find(|p| p[0] == "load").unwrap()[1].clone();
        (load["url"].clone(), load["opener"].clone(), load["seq"].as_u64())
    };
    let down = |error_page: bool| json!({ "url": "https://b.test/x", "message": "offline", "errorPage": error_page });
    let (b, a) = (json!("https://b.test/x"), json!("https://a.test/"));
    for error_page in [false, true] {
        let (_dir, mut session) = open(PHONE);
        let tab = load(&mut session, "https://a.test/", "A");
        assert!(asked_view(&call(&mut session, json!({ "do": "reload" })), "reload"), "a page that shows reloads itself");
        for _ in 0..2 {
            event(&mut session, &tab, "failed", down(error_page));
            let before = loads(&mut session, &tab).2;
            let retry = part(&mut session, "page")["error"]["buttons"][0]["call"].clone();
            assert!(!asked_view(&call(&mut session, retry), "reload"));
            let (url, opener, seq) = loads(&mut session, &tab);
            assert_eq!((url, opener, seq > before), (b.clone(), a.clone(), true), "a link that failed, and failed again");
        }
        call(&mut session, json!({ "do": "open", "text": "https://b.test/x" }));
        event(&mut session, &tab, "failed", down(error_page));
        event(&mut session, &tab, "pullReload", json!({}));
        assert_eq!(loads(&mut session, &tab).1, Value::Null, "an address the user typed stays the user's own");
        event(&mut session, &tab, "failed", down(false));
        call(&mut session, json!({ "do": "dismissError" }));
        if !error_page {
            assert!(asked_view(&call(&mut session, json!({ "do": "reload" })), "reload"), "the page before it is back");
        }
    }
}

#[test]
fn open_anyway_holds_for_its_host_until_the_tab_shows_a_page() {
    const ALLOWED: &str = "http://192.168.1.1/admin";
    let (_dir, mut session) = open(PHONE);
    let now = |session: &mut Session<Memory>, tab: &str| {
        let views = part(session, "views");
        let view = views.as_array().unwrap().iter().find(|v| v["view"] == tab).unwrap();
        let load = view["props"].as_array().unwrap().iter().find(|p| p[0] == "load").unwrap()[1].clone();
        (load["url"].as_str().unwrap().to_owned(), load["opener"].clone(), load["anyway"] == true)
    };
    let allow = |session: &mut Session<Memory>, tab: &str| {
        event(session, tab, "blocked", json!({ "url": ALLOWED, "reason": "local_network" }));
        press_open(session);
        assert_eq!(now(session, tab), (ALLOWED.to_owned(), Value::Null, true));
    };
    let retry = |session: &mut Session<Memory>, tab: &str, url: &str| {
        event(session, tab, "failed", json!({ "url": url, "message": "offline" }));
        call(session, json!({ "do": "reload" }));
        now(session, tab)
    };
    let tab = load(&mut session, "https://a.test/", "A");
    allow(&mut session, &tab);
    let same = "https://192.168.1.1/login";
    assert_eq!(retry(&mut session, &tab, same), (same.to_owned(), Value::Null, true));
    assert_eq!(retry(&mut session, &tab, same), (same.to_owned(), Value::Null, true), "and again");
    for other in ["http://192.168.1.2/", "https://b.test/"] {
        assert_eq!(retry(&mut session, &tab, other), (other.to_owned(), json!("https://a.test/"), false), "a link of the page before");
        allow(&mut session, &tab);
    }
    call(&mut session, json!({ "do": "open", "text": "https://c.test/" }));
    assert_eq!(retry(&mut session, &tab, ALLOWED), (ALLOWED.to_owned(), json!("https://c.test/"), false), "a newer load ends it");
    allow(&mut session, &tab);
    event(&mut session, &tab, "committed", json!({ "url": ALLOWED, "title": "" }));
    event(&mut session, &tab, "finished", json!({ "url": ALLOWED, "title": "Router" }));
    assert_eq!(retry(&mut session, &tab, same), (same.to_owned(), json!(ALLOWED), false), "and so does the page it shows");
}

#[test]
fn a_page_that_comes_while_another_loads_leaves_that_load_alone() {
    let (_dir, mut session) = open(PHONE);
    let tab = load(&mut session, "https://a.test/", "A");
    call(&mut session, json!({ "do": "open", "text": "https://b.test/" }));
    let page = |session: &Session<Memory>| {
        let page = &session.shell.pages[&session.shell.model.active.unwrap()];
        (page.url.clone(), page.committed.clone().unwrap(), page.loading, page.awaiting_commit)
    };
    let came = |url: &str, loading: bool| json!({ "url": url, "title": "Came", "canGoBack": true, "canGoForward": false, "loading": loading });
    for name in ["committed", "finished"] {
        event(&mut session, &tab, name, came("https://c.test/", true));
        assert_eq!(page(&session), ("https://b.test/".into(), "https://c.test/".into(), true, true), "{name}");
    }
    event(&mut session, &tab, "committed", came("https://b.test/", false));
    assert_eq!(page(&session), ("https://b.test/".into(), "https://b.test/".into(), true, false));
    event(&mut session, &tab, "finished", came("https://b.test/", false));
    event(&mut session, &tab, "started", json!({}));
    event(&mut session, &tab, "committed", came("https://d.test/", true));
    assert_eq!(page(&session), ("https://d.test/".into(), "https://d.test/".into(), true, false), "a page's own load names no address yet");
}

#[test]
fn a_refused_sign_in_opens_in_a_new_tab_from_the_page_that_led_there() {
    const NAS: &str = "https://nas.test:8443/";
    let (_dir, mut session) = open(PHONE);
    for typed in [true, false] {
        let tab = load(&mut session, "https://a.test/", "A");
        if typed {
            call(&mut session, json!({ "do": "open", "text": NAS }));
        }
        event(&mut session, &tab, "signInRefused", json!({ "url": NAS }));
        let notice = part(&mut session, "prompts")["notice"].clone();
        assert!(notice["text"].as_str().unwrap().contains("nas.test:8443"), "{notice}");
        assert_eq!((&notice["actions"][0]["label"], &notice["secure"]), (&json!("Open in New Tab"), &json!(true)));
        event(&mut session, &tab, "committed", json!({ "url": NAS, "title": "" }));
        press_open(&mut session);
        let fresh = part(&mut session, "tabs")["active"].as_str().unwrap().to_owned();
        assert_ne!(fresh, tab);
        let views = part(&mut session, "views");
        let view = views.as_array().unwrap().iter().find(|v| v["view"] == fresh).unwrap();
        let load = &view["props"].as_array().unwrap().iter().find(|p| p[0] == "load").unwrap()[1];
        assert_eq!((&load["url"], &load["opener"]), (&json!(NAS), &if typed { Value::Null } else { json!("https://a.test/") }));
        assert_eq!(part(&mut session, "prompts")["notice"], Value::Null);
    }
}

#[test]
fn a_refused_sign_in_is_said_by_its_own_tab() {
    const NAS: &str = "https://nas.test:8443/";
    let (_dir, mut session) = open(PHONE);
    let work = session.shell.core.disk.create_profile("Work", "0b0f5f5e-0000-4000-8000-000000000001", false).unwrap();
    session.shell.core.disk.create_space(work.id, "Office", "").unwrap();
    session.shell.model.reload_spaces(&session.shell.core);
    let ix = |session: &Session<Memory>, name: &str| session.shell.model.spaces.iter().position(|s| s.space.name == name).unwrap();
    let home = session.shell.model.space_ix;
    let notice = |session: &mut Session<Memory>| part(session, "prompts")["notice"]["text"].clone();

    let refused = load(&mut session, "https://a.test/", "A");
    let other = load(&mut session, "https://b.test/", "B");
    event(&mut session, &refused, "signInRefused", json!({ "url": NAS }));
    assert_eq!(notice(&mut session), Value::Null, "another tab is shown");
    call(&mut session, json!({ "do": "activate", "tab": refused }));
    assert!(notice(&mut session).as_str().unwrap().contains("nas.test:8443"));
    call(&mut session, json!({ "do": "activate", "tab": other }));
    assert_eq!(notice(&mut session), Value::Null);
    call(&mut session, json!({ "do": "activate", "tab": refused }));
    call(&mut session, json!({ "do": "notice", "act": "dismiss" }));
    call(&mut session, json!({ "do": "activate", "tab": other }));
    call(&mut session, json!({ "do": "activate", "tab": refused }));
    assert_eq!(notice(&mut session), Value::Null, "it was answered");

    event(&mut session, &refused, "signInRefused", json!({ "url": NAS }));
    let office = ix(&session, "Office");
    call(&mut session, json!({ "do": "space", "ix": office }));
    assert_eq!(session.shell.model.profile().unwrap().1, work.id);
    let tabs = session.shell.tab_count();
    press_open(&mut session);
    assert_eq!((notice(&mut session), session.shell.tab_count()), (Value::Null, tabs), "nothing opens in another profile");

    call(&mut session, json!({ "do": "space", "ix": home }));
    call(&mut session, json!({ "do": "burner" }));
    let burner = load(&mut session, "https://c.test/", "C");
    event(&mut session, &burner, "signInRefused", json!({ "url": NAS }));
    let shown = part(&mut session, "prompts")["notice"].clone();
    assert!(shown["text"].as_str().unwrap().ends_with("is still shown in this tab."), "{shown}");
    assert_eq!(shown["actions"], json!([]), "a burner keeps its one tab");
}

fn press_open(session: &mut Session<Memory>) {
    session.call_at(&json!({ "do": "notice", "act": "open" }), Instant::now() + Duration::from_secs(5));
}

#[test]
fn an_address_opened_anyway_is_asked_about_again_in_a_reopened_tab() {
    let (_dir, mut session) = open(PHONE);
    let tab = load(&mut session, "https://a.test/", "A");
    event(&mut session, &tab, "blocked", json!({ "url": "http://192.168.1.1/", "reason": "local_network" }));
    press_open(&mut session);
    call(&mut session, json!({ "do": "close", "tab": tab }));
    call(&mut session, json!({ "do": "reopen" }));
    let views = part(&mut session, "views").to_string();
    assert!(views.contains("https://a.test/") && !views.contains("192.168.1.1"), "{views}");
}

fn asked_view(answer: &Value, name: &str) -> bool {
    answer["effects"].as_array().unwrap().iter().any(|e| e["name"] == name)
}

#[test]
fn selected_text_is_searched_in_a_new_tab_of_its_space() {
    let (_dir, mut session) = open(PHONE);
    let tab = load(&mut session, "https://a.test/", "A");
    let shown = |session: &mut Session<Memory>, tab: &str, name: &str| {
        let views = part(session, "views");
        let view = views.as_array().unwrap().iter().find(|v| v["view"] == tab).unwrap();
        view["props"].as_array().unwrap().iter().find(|p| p[0] == name).unwrap()[1].clone()
    };
    let search = |session: &mut Session<Memory>, tab: &str, url: &str, text: &str| event(session, tab, "searchSelection", json!({ "url": url, "text": text }));
    assert_eq!(shown(&mut session, &tab, "searchMenu"), "Search with DuckDuckGo");
    search(&mut session, &tab, "https://elsewhere.test/", "tides");
    assert_eq!(active(&mut session), tab, "the page has gone on since");
    search(&mut session, &tab, "https://a.test/", " \n");
    assert_eq!(active(&mut session), tab, "nothing to search for");
    search(&mut session, &tab, "https://a.test/", "bank.test/\n!g  tides");
    let found = active(&mut session);
    assert_eq!(shown(&mut session, &found, "load")["url"], "https://duckduckgo.com/?q=bank.test%2F+%21g+tides");
    search(&mut session, &tab, "https://a.test/", "tides");
    assert_eq!(active(&mut session), found, "a page off screen starts no search");
    call(&mut session, json!({ "do": "private", "on": true }));
    let hidden = load(&mut session, "https://b.test/", "B");
    search(&mut session, &hidden, "https://b.test/", "tides");
    let found = active(&mut session);
    assert!(found != hidden && found.starts_with('p'), "private stays private");
    call(&mut session, json!({ "do": "private", "on": false }));
    call(&mut session, json!({ "do": "burner" }));
    let burner = load(&mut session, "https://c.test/", "C");
    assert_eq!(shown(&mut session, &burner, "searchMenu"), Value::Null, "the search would take the place of a burner's one page");
    search(&mut session, &burner, "https://c.test/", "tides");
    assert_eq!(shown(&mut session, &burner, "load")["url"], "https://c.test/");
}

#[test]
fn a_page_tells_of_the_field_just_left_only_where_text_can_be_inserted() {
    let (_dir, mut session) = open(PHONE);
    let tab = load(&mut session, "https://a.test/", "A");
    let tells = |session: &mut Session<Memory>, tab: &str| {
        let views = part(session, "views");
        let view = views.as_array().unwrap().iter().find(|v| v["view"] == tab).unwrap();
        view["props"].as_array().unwrap().iter().find(|p| p[0] == "lastField").unwrap()[1] == true
    };
    assert!(!tells(&mut session, &tab));
    let (_, profile) = session.shell.model.profile().unwrap();
    session.shell.core.disk.save_snippet(profile, "sig", "Regards").unwrap();
    session.shell.snippets_changed();
    assert!(tells(&mut session, &tab), "a snippet can go there");
    call(&mut session, json!({ "do": "private", "on": true }));
    let hidden = load(&mut session, "https://b.test/", "B");
    assert!(!tells(&mut session, &hidden), "a private space has no snippets");
}
